//! The coordinated graceful-drop state machine of [`P2PSession`]: membership epochs, the prepare,
//! report, and commit handling, abort fencing, and the per-poll drive.
//!
//! `docs/specs/coordinated-removal.md` describes the protocol.

use super::*;

/// First journal index a bounded relay poll sends from.
///
/// The journal is rebuilt every poll, so the saved cursor can outlive a longer one. Clamp it rather
/// than reduce it with `%`, which would hide a stale cursor (#815).
#[must_use]
pub(super) fn coordinated_drop_relay_start(journal_cursor: usize, journal_len: usize) -> usize {
    if journal_cursor < journal_len {
        journal_cursor
    } else {
        journal_len.saturating_sub(1)
    }
}

impl<T: Config> P2PSession<T> {
    /// The current instant on the session's protocol clock: inside a session call, the call's one
    /// shared reading (#1036).
    pub(super) fn coordinated_drop_now(&self) -> web_time::Instant {
        crate::clock_lease::now(self.protocol_config.clock.as_ref())
    }

    pub(super) fn coordinated_drop_target_digest(targets: &[DropTarget]) -> u64 {
        let mut hasher = crate::hash::DeterministicHasher::new();
        for target in targets {
            hasher.write(&target.handle.to_le_bytes());
            hasher.write(&target.generation.to_le_bytes());
        }
        hasher.finish()
    }

    pub(super) fn coordinated_drop_participant_digest(participants: &[u16]) -> u64 {
        let mut hasher = crate::hash::DeterministicHasher::new();
        for participant in participants {
            hasher.write(&participant.to_le_bytes());
        }
        hasher.finish()
    }

    /// Certified-dropped handles in the wire form a hot-join snapshot carries.
    #[cfg(feature = "hot-join")]
    pub(super) fn certified_dropped_wire(&self) -> Vec<u16> {
        // alloc-bound: the exclusion set is bounded by `num_players`.
        self.coordinated_drop
            .certified_dropped
            .iter()
            .filter_map(|handle| u16::try_from(handle.as_usize()).ok())
            .collect()
    }

    /// Whether a wire certified-dropped list is bounded, strictly ascending, and in range.
    #[cfg(feature = "hot-join")]
    pub(super) fn certified_dropped_list_is_valid(list: &[u16], num_players: usize) -> bool {
        list.len() <= num_players
            && list.iter().all(|handle| usize::from(*handle) < num_players)
            && list
                .windows(2)
                .all(|pair| matches!(pair, [left, right] if left < right))
    }

    /// Whether this session's membership epoch already reflects the certified exclusions of its
    /// initial hot-join snapshot. Always true for a session that is not a joiner.
    ///
    /// Until the snapshot is applied, a joiner's epoch can contain a slot the survivors already
    /// certified as dropped. An operation started then names a participant set every survivor
    /// discards, and fails closed at its deadline (#749). The apply sets the joiner's
    /// `applied_frame` after it installs the exclusions, so that field is the exact gate.
    #[cfg_attr(not(feature = "hot-join"), allow(clippy::unused_self))]
    pub(super) fn coordinated_drop_epoch_is_imported(&self) -> bool {
        #[cfg(feature = "hot-join")]
        {
            self.hot_join
                .joiner
                .as_ref()
                .is_none_or(|joiner| joiner.applied_frame.is_some())
        }
        #[cfg(not(feature = "hot-join"))]
        {
            true
        }
    }

    /// Whether `handle` belongs to the peer that serves this joiner's initial snapshot. An
    /// automatic timeout of that peer keeps its fail-closed path even when an explicit request
    /// duplicates the intent.
    #[cfg_attr(not(feature = "hot-join"), allow(clippy::unused_self))]
    pub(super) fn coordinated_drop_handle_is_join_coordinator(&self, handle: PlayerHandle) -> bool {
        #[cfg(feature = "hot-join")]
        {
            let Some(joiner) = self.hot_join.joiner.as_ref() else {
                return false;
            };
            matches!(
                self.player_reg.handles.get(&handle),
                Some(PlayerType::Remote(addr)) if addr == &joiner.host_addr
            )
        }
        #[cfg(not(feature = "hot-join"))]
        {
            let _ = handle;
            false
        }
    }

    /// Whether a request that repeats an earlier one for the same target is automatic.
    ///
    /// Once the hot-join epoch is canonical, an explicit duplicate makes an automatic request
    /// explicit, and an automatic duplicate changes nothing. Before the import, an automatic
    /// duplicate makes an explicit request automatic, and an explicit duplicate makes an automatic
    /// one explicit unless the target is the join coordinator.
    fn coordinated_drop_merged_origin(
        &self,
        player_handle: PlayerHandle,
        earlier_automatic: bool,
        automatic: bool,
    ) -> bool {
        // Before the import, an explicit intent waits for a snapshot that may never arrive, so a
        // target already timing out must be automatic to keep its fail-closed path. For the same
        // reason the join coordinator's intent stays automatic. An explicit request for any other
        // target waits for the canonical epoch rather than start with a stale participant set.
        let imported = self.coordinated_drop_epoch_is_imported();
        if automatic {
            earlier_automatic || !imported
        } else {
            earlier_automatic
                && !imported
                && self.coordinated_drop_handle_is_join_coordinator(player_handle)
        }
    }

    /// Appends one removal intent to the queue that [`Self::drive_coordinated_drop`] drains once no
    /// operation is open. The queue holds at most `num_players` handles; a duplicate is idempotent.
    pub(super) fn queue_coordinated_drop_intent(
        &mut self,
        player_handle: PlayerHandle,
        automatic: bool,
    ) -> Result<(), FortressError> {
        if !self.coordinated_drop.queued.contains(&player_handle)
            && self.coordinated_drop.queued.len() >= self.num_players
        {
            return Err(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::Custom(
                    "coordinated drop intent queue reached the player bound",
                ),
            });
        }
        self.insert_coordinated_drop_intent(player_handle, automatic);
        Ok(())
    }

    /// Queues the removal of a registered player, which keeps the queue within `num_players`. A
    /// duplicate settles the origin by [`Self::coordinated_drop_merged_origin`].
    fn insert_coordinated_drop_intent(&mut self, player_handle: PlayerHandle, automatic: bool) {
        let duplicate = !self.coordinated_drop.queued.insert(player_handle);
        let earlier_automatic = self
            .coordinated_drop
            .queued_automatic
            .remove(&player_handle);
        let automatic = if duplicate {
            self.coordinated_drop_merged_origin(player_handle, earlier_automatic, automatic)
        } else {
            automatic
        };
        if automatic {
            self.coordinated_drop.queued_automatic.insert(player_handle);
        }
    }

    /// Whether `handle`'s queued intent must wait for the hot-join snapshot import.
    ///
    /// An explicit intent waits: its participant set needs the certified exclusions the snapshot
    /// carries. An automatic one does not, so the snapshot gate cannot delay the teardown after a
    /// coordinator loss, unless this joiner still waits for proof of its commit.
    pub(super) fn queued_intent_must_wait_for_snapshot(&self, handle: PlayerHandle) -> bool {
        self.coordinated_drop_must_wait_for_snapshot(
            self.coordinated_drop.queued_automatic.contains(&handle),
        )
    }

    /// Whether a removal must wait for the snapshot; see
    /// [`Self::queued_intent_must_wait_for_snapshot`]. A removal that starts without the snapshot
    /// reports an empty history, which no survivor can match.
    fn coordinated_drop_must_wait_for_snapshot(&self, automatic: bool) -> bool {
        #[cfg(feature = "hot-join")]
        if self.join_awaits_commit_without_host() {
            return true;
        }
        !automatic && !self.coordinated_drop_epoch_is_imported()
    }

    /// Whether an N-peer reactivation this peer takes part in can still widen its membership epoch:
    /// a survivor that reopened the slot but has not applied the commit, or a coordinator whose
    /// serve has not committed.
    ///
    /// Until then the other side may count three members where this peer counts two
    /// ([`Self::coordinated_drop_membership_epoch`]), so a one-member participant set must not
    /// certify alone. Each wait is bounded. A survivor's reopened attempt closes on
    /// `JoinCommitted`, `JoinAborted`, a newer directive, the joiner endpoint's death, or the
    /// coordinator's loss ([`Self::close_reopened_pending_after_coordinator_loss`]). A serve
    /// commits, or aborts at `serve_timeout_polls`.
    ///
    /// The gate matters for an explicit removal and a peer's goodbye, re-queued or not. An
    /// automatic timeout on a two-member view already fails closed before it starts, because one
    /// reachable member of two is not the strict majority
    /// [`Self::automatic_drop_survivor_quorum_met`] needs.
    ///
    /// A pending that has not reopened is excluded. The coordinator commits only after every
    /// survivor it still counts as live has reopened and acked, so it can commit without this one
    /// only after pruning it as dead: an ordinary two-member partition. Waiting could also wedge,
    /// because such a pending may never close once its coordinator is gone.
    #[cfg(feature = "hot-join")]
    pub(super) fn coordinated_drop_rejoin_may_widen_epoch(&self) -> bool {
        self.hot_join.npeer.is_some()
            || self
                .hot_join
                .pending_reactivation
                .as_ref()
                .is_some_and(|pending| pending.reopened)
    }

    /// Closes a reopened pending attempt whose coordinator endpoint has stopped running or reported
    /// a disconnect, as committed or aborted by [`Self::npeer_attempt_commit_evidence`].
    ///
    /// This survivor's lone removal of the coordinator waits for the attempt's outcome
    /// ([`Self::coordinated_drop_rejoin_may_widen_epoch`]). `JoinCommitted` can no longer arrive,
    /// and a joiner that committed stays alive, so without this close the removal would wait
    /// forever. A commit counts the joiner, so the removal then needs its vote. An abort restores
    /// the pre-reopen epoch and the joiner's frozen slot, so this peer certifies alone.
    ///
    /// Missing evidence does not prove an abort: the coordinator may have committed and left before
    /// this survivor confirmed frame `F`. The joiner then counts three members, ignores this lone
    /// certificate (it needs two sources), and fails closed when its own removal of the coordinator
    /// finds no matching participant set. That sacrifices the joiner instead of splitting the
    /// membership.
    #[cfg(feature = "hot-join")]
    pub(super) fn close_reopened_pending_after_coordinator_loss(&mut self) {
        let Some(pending) = &self.hot_join.pending_reactivation else {
            return;
        };
        if !pending.reopened {
            return;
        }
        let coordinator_reachable = self
            .player_reg
            .remotes
            .get(&pending.coordinator_addr)
            .is_some_and(|endpoint| endpoint.is_running() && !endpoint.has_reported_disconnect());
        if coordinator_reachable {
            return;
        }
        let committed = self.npeer_attempt_commit_evidence(pending.handle, pending.frame);
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::NetworkProtocol,
            "Coordinator endpoint at {:?} is gone while the reopened reactivation for slot {} frame {} was pending; closing the attempt locally as {}",
            pending.coordinator_addr,
            pending.handle,
            pending.frame,
            if committed { "committed" } else { "aborted" }
        );
        self.close_unheard_reopened_attempt(committed);
    }

    /// Holds a one-member participant set while a rejoin can still widen this peer's epoch (#1022),
    /// after closing a reopened attempt whose coordinator is gone. Returns the participants to
    /// certify with, or `None` when the removal must wait in the intent queue.
    #[cfg(feature = "hot-join")]
    fn coordinated_drop_hold_lone_certificate(
        &mut self,
        participants: Vec<u16>,
        targets: &[DropTarget],
    ) -> Option<Vec<u16>> {
        if participants.len() != 1 || !self.coordinated_drop_rejoin_may_widen_epoch() {
            return Some(participants);
        }
        self.close_reopened_pending_after_coordinator_loss();
        if self.coordinated_drop_rejoin_may_widen_epoch() {
            return None;
        }
        Some(self.coordinated_drop_participants(targets))
    }

    /// The agreed membership epoch for coordinated drops: one voter per endpoint (its lowest
    /// handle), without reserved and certified-dropped slots.
    ///
    /// Connectivity is deliberately **not** consulted. An unreachable slot stays in the
    /// denominator, so two sides of a partition cannot derive different quorums (#504);
    /// reachability only decides whether an operation reaches its quorum in time. The other inputs
    /// are shared: the roster and the build-time reservations are agreed configuration, and the
    /// certified exclusions travel in the hot-join snapshot and clear when a reactivation commits.
    /// A reserved slot is left out until its join commits. Serve progress is never consulted,
    /// because only some peers observe it.
    ///
    /// N-peer reactivation is the exception (#1006): each peer changes its epoch when it applies a
    /// step itself, so two peers can derive different epochs, normally for a few round trips. That
    /// cannot split the membership while both views have at least three members. A two-member epoch
    /// certifies alone, so a peer that may be in the window waits instead
    /// (`coordinated_drop_rejoin_may_widen_epoch`, #1022). "Membership epochs during a
    /// reactivation" in `docs/specs/coordinated-removal.md` has the argument.
    pub(super) fn coordinated_drop_membership_epoch(&self) -> Vec<u16> {
        // alloc-bound: at most one entry per configured player slot.
        let mut epoch = Vec::new();
        // One local voter, matching the identity every drop report uses.
        if let Some(local_participant) = self
            .player_reg
            .local_player_handles_iter()
            .filter_map(|handle| u16::try_from(handle.as_usize()).ok())
            .min()
        {
            epoch.push(local_participant);
        }
        // Reports are endpoint-scoped, so counting every handle would add voters that can never
        // report and make the quorum unreachable.
        for endpoint in self.player_reg.remotes.values() {
            // Do not consult serve progress here: peers observe a serve at different times and
            // would derive different quorums for one operation.
            #[cfg(feature = "hot-join")]
            {
                if self.hot_join.endpoint_is_reserved(endpoint)
                    || self.hot_join.endpoint_awaits_commit(endpoint)
                {
                    continue;
                }
            }
            if endpoint
                .handles()
                .iter()
                .any(|handle| self.coordinated_drop.certified_dropped.contains(handle))
            {
                continue;
            }
            if let Some(representative) = endpoint
                .handles()
                .iter()
                .filter_map(|handle| u16::try_from(handle.as_usize()).ok())
                .min()
            {
                epoch.push(representative);
            }
        }
        epoch.sort_unstable();
        epoch
    }

    /// Whether a report comes from the deterministic coordinator or the acting fallback.
    pub(super) fn report_has_authority(
        participant: u16,
        participants: &[u16],
        acting: Option<u16>,
    ) -> bool {
        participants.first().copied() == Some(participant) || acting == Some(participant)
    }

    /// Whether a transport source is a commit authority.
    pub(super) fn source_has_authority(
        source: Option<u16>,
        coordinator: u16,
        effective: Option<u16>,
    ) -> bool {
        source == Some(coordinator) || source == effective
    }

    /// Whether an endpoint's disconnect starts an automatic intent. A peer's goodbye is exempt from
    /// the automatic admission checks, so its intent is explicit.
    pub(super) fn timeout_drop_is_automatic(peer_sent_goodbye: bool) -> bool {
        !peer_sent_goodbye
    }

    /// Whether a status table is exactly roster-sized and fully connected.
    pub(super) fn status_table_is_clean(len_matches: bool, all_connected: bool) -> bool {
        len_matches && all_connected
    }

    /// Whether a remote endpoint requires the disconnect fold to run.
    pub(super) fn endpoint_requires_disconnect_fold(running: bool, has_disconnect: bool) -> bool {
        !running || has_disconnect
    }

    /// Whether no hot-join serve or reactivation is in flight.
    #[cfg(feature = "hot-join")]
    pub(super) fn no_hot_join_in_flight(
        reactivation_idle: bool,
        joining_idle: bool,
        serve_idle: bool,
    ) -> bool {
        reactivation_idle && joining_idle && serve_idle
    }

    /// Whether a hot-join serve/reactivation is in flight for `handle`.
    #[cfg(feature = "hot-join")]
    pub(super) fn coordinated_drop_slot_join_in_flight(&self, handle: PlayerHandle) -> bool {
        Self::hot_join_in_flight(
            self.hot_join.joining.contains_key(&handle),
            self.hot_join.npeer.as_ref().map(|serve| serve.handle),
            self.hot_join
                .pending_reactivation
                .as_ref()
                .map(|pending| pending.handle),
            handle,
        )
    }

    /// Pure membership check for the hot-join in-flight guard.
    #[cfg(feature = "hot-join")]
    pub(super) fn hot_join_in_flight(
        joining: bool,
        served: Option<PlayerHandle>,
        reactivating: Option<PlayerHandle>,
        handle: PlayerHandle,
    ) -> bool {
        joining || served == Some(handle) || reactivating == Some(handle)
    }

    /// Canonical participant set for dropping `targets`: the agreed membership epoch minus every
    /// target handle, in every session state.
    ///
    /// It must not depend on local reachability, even before the first `Running`: a peer that is
    /// already running validates a prepare against the epoch, so it would discard a set derived
    /// from the requester's reachable view and leave the requester waiting. A hot-join joiner's
    /// epoch is not canonical until its snapshot is imported, so
    /// [`Self::begin_coordinated_drop_with_origin`] queues an explicit intent until then (#749).
    pub(super) fn coordinated_drop_participants(&self, targets: &[DropTarget]) -> Vec<u16> {
        let mut participants = self.coordinated_drop_membership_epoch();
        participants.retain(|participant| {
            let handle = usize::from(*participant);
            !targets
                .iter()
                .any(|target| usize::from(target.handle) == handle)
        });
        participants.sort_unstable();
        participants.dedup();
        participants
    }

    /// The generation a drop certificate uses for one slot.
    ///
    /// `canonical` is preferred because every survivor advances it equally, once per committed drop
    /// and once per committed reactivation. [`ConnectionStatus::epoch`] also counts a survivor's
    /// own reopen and abort retries, so it can differ between survivors.
    pub(super) fn coordinated_drop_generation(
        status: ConnectionStatus,
        canonical: Option<u16>,
    ) -> u16 {
        canonical.unwrap_or(status.epoch)
    }

    /// Whether a prepare or commit target generation is acceptable here.
    ///
    /// A connected target may be one generation behind the sender's view, because the sender may
    /// have seen the disconnect first. A target already disconnected here must match exactly.
    pub(super) fn coordinated_drop_target_generation_acceptable(
        &self,
        handle: PlayerHandle,
        target_generation: u16,
    ) -> bool {
        let Some(status) = self.local_connect_status.get(handle.as_usize()) else {
            return false;
        };
        let Some(local_generation) = self.local_coordinated_drop_generation(handle) else {
            return false;
        };
        if status.disconnected {
            return local_generation == target_generation;
        }
        local_generation == target_generation
            || local_generation.wrapping_add(1) == target_generation
    }

    pub(super) fn local_coordinated_drop_generation(&self, handle: PlayerHandle) -> Option<u16> {
        let status = self.local_connect_status.get(handle.as_usize()).copied()?;
        #[cfg(feature = "hot-join")]
        if self
            .hot_join
            .pending_reactivation
            .as_ref()
            .is_some_and(|pending| pending.handle == handle && pending.reopened)
        {
            // A reopened survivor that missed `JoinCommitted` is provisionally in the next
            // connected era. A coordinated drop of that live endpoint is itself commit evidence, so
            // compare its prepare against the generation the reactivation would commit.
            if let Some(generation) = self.coordinated_drop.membership_generations.get(&handle) {
                return Some(generation.wrapping_add(2));
            }
        }
        Some(Self::coordinated_drop_generation(
            status,
            self.coordinated_drop
                .membership_generations
                .get(&handle)
                .copied(),
        ))
    }

    #[cfg(feature = "hot-join")]
    pub(super) fn record_committed_reactivation(
        &mut self,
        handle: PlayerHandle,
        activation_frame: Frame,
    ) {
        // The slot's real inputs from the activation frame on are a new history generation, so it
        // no longer adds a freeze term to the checksum basis.
        self.checksum_basis.release(handle, activation_frame);
        // Drop any intent queued against the slot's previous generation.
        self.coordinated_drop.queued.remove(&handle);
        self.coordinated_drop.queued_automatic.remove(&handle);
        self.coordinated_drop.local_requests.remove(&handle);
        let generation = self
            .coordinated_drop
            .committed
            .remove(&handle)
            .map(|fence| fence.target_generation.wrapping_add(2))
            .or_else(|| {
                self.coordinated_drop
                    .membership_generations
                    .get(&handle)
                    .map(|generation| generation.wrapping_add(2))
            });
        if let Some(generation) = generation {
            self.coordinated_drop
                .membership_generations
                .insert(handle, generation);
        }
    }

    #[cfg(feature = "hot-join")]
    pub(super) fn close_reactivation_for_drop_targets(&mut self, targets: &[DropTarget]) {
        // A committed drop supersedes ANY in-flight reactivation of its slot. One that has not
        // reopened must close too: left pending, it would keep the slot on the reserved-slot freeze
        // path and block another coordinator's directive.
        let closes_pending = self
            .hot_join
            .pending_reactivation
            .as_ref()
            .and_then(|pending| {
                targets
                    .iter()
                    .any(|target| usize::from(target.handle) == pending.handle.as_usize())
                    .then_some(pending.reopened)
            });
        if let Some(reopened) = closes_pending {
            // The drop proves that a reopened attempt committed. An attempt that never reopened did
            // not change the slot's frozen state, so clear it without a restore, which would
            // re-freeze the queue the drop is about to freeze at its own cut.
            if reopened {
                self.close_unheard_reopened_attempt(true);
            } else if let Some(pending) = self.hot_join.pending_reactivation.take() {
                self.record_closed_npeer_attempt(pending.handle, pending.frame);
            }
        }
    }

    #[cfg(feature = "hot-join")]
    pub(super) fn snapshot_connect_statuses(&self) -> Vec<ConnectionStatus> {
        let mut statuses = self.local_connect_status.clone(); // alloc-bound: exactly num_players connection-status entries.
        for (idx, status) in statuses.iter_mut().enumerate() {
            let handle = PlayerHandle::new(idx);
            if let Some(fence) = self.coordinated_drop.committed.get(&handle) {
                status.epoch = fence
                    .target_generation
                    .wrapping_add(u16::from(status.disconnected));
            } else if let Some(generation) =
                self.coordinated_drop.membership_generations.get(&handle)
            {
                status.epoch = generation.wrapping_add(u16::from(status.disconnected));
            }
        }
        statuses
    }

    /// Whether every participant that is `missing` is either the deterministic coordinator an
    /// acting one replaced, or locally unresponsive.
    pub(super) fn coordinated_drop_missing_witnesses_excused<A>(
        &self,
        attempt: &CoordinatedDropAttempt<A>,
        missing: impl Fn(u16) -> bool,
    ) -> bool {
        let coordinator = attempt.participants.first().copied();
        attempt.participants.iter().all(|participant| {
            !missing(*participant)
                || (attempt.acting_coordinator.is_some() && Some(*participant) == coordinator)
                || Self::coordinated_drop_participant_unresponsive(&self.player_reg, *participant)
        })
    }

    /// Records that the deterministic coordinator was heard for `operation`, which restarts the
    /// failover grace. A report can arrive before its prepare, so this does not need an active
    /// attempt.
    pub(super) fn coordinated_drop_record_coordinator_heard(&mut self, operation: DropOperationId) {
        let now = self.coordinated_drop_now();
        if let Some(heard) = self
            .coordinated_drop
            .coordinator_heard_operations
            .iter_mut()
            .find(|(existing, _heard_at)| *existing == operation)
        {
            heard.1 = now;
        } else {
            self.coordinated_drop
                .coordinator_heard_operations
                .push_back((operation, now));
            while self.coordinated_drop.coordinator_heard_operations.len() > self.num_players.max(1)
            {
                self.coordinated_drop
                    .coordinator_heard_operations
                    .pop_front();
            }
        }
        if let Some(active) = self
            .coordinated_drop
            .active
            .as_mut()
            .filter(|active| active.operation == operation)
        {
            active.coordinator_heard_at = Some(now);
        }
        if let Some(candidate) = self
            .coordinated_drop
            .fallback_prepare
            .as_mut()
            .filter(|candidate| candidate.prepare.operation == operation)
        {
            candidate.coordinator_heard_at = Some(now);
        }
    }

    /// When the coordinator was last heard for `operation`, if the bounded journal still holds it.
    /// Attempts and fallback candidates carry their own timestamp, so an eviction here never looks
    /// like silence.
    pub(super) fn coordinated_drop_last_coordinator_heard(
        &self,
        operation: DropOperationId,
    ) -> Option<web_time::Instant> {
        self.coordinated_drop
            .coordinator_heard_operations
            .iter()
            .find(|(existing, _heard_at)| *existing == operation)
            .map(|(_operation, heard_at)| *heard_at)
    }

    /// Whether the coordinator has been silent for at least the failover grace.
    pub(super) fn coordinated_drop_silent_since(
        heard_at: Option<web_time::Instant>,
        now: web_time::Instant,
    ) -> bool {
        heard_at.is_none_or(|heard_at| {
            now.saturating_duration_since(heard_at) >= COORDINATED_DROP_FALLBACK_GRACE
        })
    }

    /// Retains a non-coordinator prepare for the failover silence window. Only the lowest-sorting
    /// operation is kept.
    pub(super) fn coordinated_drop_note_fallback_prepare(&mut self, prepare: DropPrepare) {
        if self.coordinated_drop.active.is_some() {
            return;
        }
        let now = self.coordinated_drop_now();
        let coordinator_heard_at = self.coordinated_drop_last_coordinator_heard(prepare.operation);
        if let Some(existing) = self.coordinated_drop.fallback_prepare.as_mut() {
            // An equal operation also returns: a retransmission must not postpone the fallback.
            if Self::coordinated_drop_operation_cmp(prepare.operation, existing.prepare.operation)
                != std::cmp::Ordering::Less
            {
                return;
            }
        }
        self.coordinated_drop.fallback_prepare = Some(FallbackDropPrepare {
            prepare,
            first_seen_at: now,
            coordinator_heard_at,
        });
    }

    /// Identity shared by every attempt at one removal, whatever its sequence or terminal epoch.
    /// Keys the closed-cut watermarks.
    pub(super) fn coordinated_drop_operation_identity(
        operation: DropOperationId,
    ) -> (u16, u16, u64, u64) {
        (
            operation.coordinator,
            operation.coordinator_generation,
            operation.target_set_digest,
            operation.participant_set_digest,
        )
    }

    pub(super) fn coordinated_drop_operation_cmp(
        left: DropOperationId,
        right: DropOperationId,
    ) -> std::cmp::Ordering {
        (
            left.target_set_digest,
            left.coordinator,
            left.coordinator_generation,
            left.sequence,
            left.participant_set_digest,
        )
            .cmp(&(
                right.target_set_digest,
                right.coordinator,
                right.coordinator_generation,
                right.sequence,
                right.participant_set_digest,
            ))
    }

    /// Whether this endpoint has seen `operation` (active, deferred, rejected, or closed). A
    /// corroborated commit for an unseen operation removed or omitted this session; a seen one
    /// follows the ordering rules.
    pub(super) fn coordinated_drop_knows_operation(&self, operation: DropOperationId) -> bool {
        self.coordinated_drop
            .active
            .as_ref()
            .is_some_and(|attempt| attempt.operation == operation)
            || self
                .coordinated_drop
                .closed
                .iter()
                .any(|closed| *closed == operation)
            || self
                .coordinated_drop
                .rejected
                .iter()
                .any(|rejected| rejected.operation == operation)
            || self
                .coordinated_drop
                .deferred_prepares
                .iter()
                .any(|deferred| deferred.prepare.operation == operation)
    }

    /// Whether `operation` exactly matches a retained terminal identity of any of its targets.
    ///
    /// The match must be exact: a lower sequence can still be a live higher-priority attempt, and a
    /// rejoined coordinator's new generation must not be suppressed by its predecessor's history.
    pub(super) fn coordinated_drop_operation_is_terminal(
        &self,
        operation: DropOperationId,
        targets: &[DropTarget],
    ) -> bool {
        targets.iter().any(|target| {
            self.coordinated_drop
                .terminal_targets
                .get(&target.handle)
                .is_some_and(|history| {
                    history.iter().any(|watermark| {
                        watermark.target_set_digest == operation.target_set_digest
                            && watermark.participant_set_digest == operation.participant_set_digest
                            && watermark.coordinator_generation == operation.coordinator_generation
                            && watermark.generation == target.generation
                            && watermark.sequence == operation.sequence
                            && watermark.terminal_epoch == operation.terminal_epoch
                    })
                })
        })
    }

    /// Records a terminal operation's exact identity for every target handle. Each handle keeps the
    /// most recent `2 * num_players`.
    pub(super) fn coordinated_drop_record_terminal_targets(
        &mut self,
        operation: DropOperationId,
        targets: &[DropTarget],
    ) {
        for target in targets {
            if target.handle as usize >= self.num_players {
                continue;
            }
            let history = self
                .coordinated_drop
                .terminal_targets
                .entry(target.handle)
                .or_default();
            let existing = history.iter().position(|watermark| {
                watermark.target_set_digest == operation.target_set_digest
                    && watermark.participant_set_digest == operation.participant_set_digest
                    && watermark.coordinator_generation == operation.coordinator_generation
                    && watermark.generation == target.generation
                    && watermark.sequence == operation.sequence
                    && watermark.terminal_epoch == operation.terminal_epoch
            });
            if let Some(index) = existing {
                if let Some(watermark) = history.remove(index) {
                    history.push_back(watermark);
                }
                continue;
            }
            // alloc-bound: at most `num_players` valid handles, each trimmed to `2 * num_players`
            // identities below.
            history.push_back(TerminalTargetWatermark {
                target_set_digest: operation.target_set_digest,
                participant_set_digest: operation.participant_set_digest,
                coordinator_generation: operation.coordinator_generation,
                generation: target.generation,
                sequence: operation.sequence,
                terminal_epoch: operation.terminal_epoch,
            });
            // A replay older than this window is stopped by the terminal epoch (#516).
            let bound = self.num_players.saturating_mul(2).max(1);
            while history.len() > bound {
                history.pop_front();
            }
        }
    }

    /// Whether a stored epoch entry still names exactly the current handles of one remote endpoint.
    /// Any other entry can never pass prepare validation again, so it is safe to reclaim.
    /// Generations are not compared, because the epoch carries across them.
    pub(super) fn coordinated_drop_target_set_is_current(
        player_reg: &PlayerRegistry<T>,
        targets: &[DropTarget],
    ) -> bool {
        let Some(first) = targets.first() else {
            return false;
        };
        let first_handle = PlayerHandle::new(usize::from(first.handle));
        let Some(PlayerType::Remote(addr)) = player_reg.handles.get(&first_handle) else {
            return false;
        };
        let mut stored = targets.iter().map(|target| target.handle);
        for remote in player_reg.handles_by_address_iter(addr) {
            if !matches!(player_reg.handles.get(&remote), Some(PlayerType::Remote(_))) {
                continue;
            }
            let Ok(raw) = u16::try_from(remote.as_usize()) else {
                return false;
            };
            if stored.next() != Some(raw) {
                return false;
            }
        }
        stored.next().is_none()
    }

    /// The next acceptable terminal epoch for one authority generation and target set, or zero when
    /// this endpoint has no state for that exact space. Another generation is another epoch space,
    /// not a lower value in this one.
    pub(super) fn coordinated_drop_epoch_next(
        &self,
        coordinator: u16,
        coordinator_generation: u16,
        targets: &[DropTarget],
    ) -> u32 {
        self.coordinated_drop
            .terminal_epochs
            .next(coordinator, coordinator_generation, targets)
    }

    /// Whether this endpoint has recorded an epoch in that exact space.
    pub(super) fn coordinated_drop_epoch_has_state(
        &self,
        coordinator: u16,
        coordinator_generation: u16,
        targets: &[DropTarget],
    ) -> bool {
        self.coordinated_drop.terminal_epochs.has_state(
            coordinator,
            coordinator_generation,
            targets,
        )
    }

    /// Records that an admitted operation consumed an authority epoch, so the space accepts `next`
    /// from now on.
    ///
    /// Spaces are keyed by target handles, coordinator, and coordinator generation, so the current
    /// and the next era cannot swallow each other during a rejoin. Fails with
    /// [`DropAbortReason::ResourceLimit`] when the bounded table is full: refusing the operation is
    /// safer than reusing an epoch.
    pub(super) fn coordinated_drop_record_epoch(
        &mut self,
        operation: DropOperationId,
        targets: &[DropTarget],
        next: u32,
    ) -> Result<(), DropAbortReason> {
        // alloc-bound: the copied target list is bounded by `num_players`, and the table by
        // `capacity`.
        let mut copied = Vec::new();
        copied
            .try_reserve_exact(targets.len())
            .map_err(|_err| DropAbortReason::ResourceLimit)?;
        copied.extend_from_slice(targets);
        // A delayed artifact from a generation this endpoint has moved past must not create an
        // epoch space.
        let coordinator_handle = PlayerHandle::new(usize::from(operation.coordinator));
        let Some(local_generation) = self.local_coordinated_drop_generation(coordinator_handle)
        else {
            return Ok(());
        };
        if !self.coordinated_drop_target_generation_acceptable(
            coordinator_handle,
            operation.coordinator_generation,
        ) {
            return Ok(());
        }
        let capacity = self.num_players.saturating_mul(2).max(1);
        let player_reg = &self.player_reg;
        self.coordinated_drop
            .terminal_epochs
            .record(
                TerminalEpochRecord {
                    coordinator: operation.coordinator,
                    coordinator_generation: operation.coordinator_generation,
                    targets: copied,
                    next,
                    local_generation,
                    capacity,
                },
                |stored_targets| {
                    Self::coordinated_drop_target_set_is_current(player_reg, stored_targets)
                },
            )
            .map_err(|_err| DropAbortReason::ResourceLimit)
    }

    /// Whether a validated prepare may pass the terminal-epoch gate.
    ///
    /// The authority requires its exact next epoch and answers any other with a `Superseded` abort
    /// that carries it. A participant accepts any epoch at or above its next and discards an older
    /// one as a replay.
    ///
    /// One exception: an acting fallback that hot-joined after the coordinator's earlier operations
    /// has no state for that generation. It adopts the candidate's epoch, up to
    /// [`crate::sessions::terminal_epoch::MAX_ADOPTED_EPOCH`], rather than reject a legitimate
    /// retry forever.
    pub(super) fn coordinated_drop_admit_epoch(
        &mut self,
        prepare: &DropPrepare,
        local_participant: u16,
        coordinator: u16,
        acting: Option<u16>,
    ) -> bool {
        let local_is_authority =
            local_participant == coordinator || acting == Some(local_participant);
        let authority_next = self.coordinated_drop_epoch_next(
            prepare.operation.coordinator,
            prepare.operation.coordinator_generation,
            &prepare.targets,
        );
        let has_local_state = local_is_authority
            && self.coordinated_drop_epoch_has_state(
                prepare.operation.coordinator,
                prepare.operation.coordinator_generation,
                &prepare.targets,
            );
        match epoch_admission(
            local_is_authority,
            prepare.operation.terminal_epoch,
            authority_next,
            has_local_state,
            acting == Some(local_participant),
        ) {
            EpochAdmission::Admit | EpochAdmission::Adopt => true,
            EpochAdmission::Reject => {
                if local_is_authority {
                    self.coordinated_drop_note_rejected(prepare.operation, &prepare.targets);
                    self.coordinated_drop_broadcast(
                        DropControlMessage::Abort(DropAbort {
                            operation: prepare.operation,
                            reason: DropAbortReason::Superseded,
                            terminal_epoch: authority_next,
                            targets: prepare.targets.clone(),
                        }),
                        &prepare.targets,
                    );
                } else {
                    Self::coordinated_drop_discard_artifact(
                        "prepare",
                        DropAbortReason::GenerationChanged,
                    );
                }
                false
            },
        }
    }

    /// Records a terminal operation so its replayed control messages are ignored. Trimmed to one
    /// entry per player, because peers can drive the supersede and abort paths every poll.
    pub(super) fn coordinated_drop_close_operation(&mut self, operation: DropOperationId) {
        self.coordinated_drop.closed.push_back(operation);
        while self.coordinated_drop.closed.len() > self.num_players {
            self.coordinated_drop.closed.pop_front();
        }
    }

    /// Records a prepare that lost, so later retransmissions of it keep receiving a `Superseded`
    /// abort. Bounded to one entry per player.
    pub(super) fn coordinated_drop_note_rejected(
        &mut self,
        operation: DropOperationId,
        targets: &[DropTarget],
    ) {
        if self
            .coordinated_drop
            .rejected
            .iter()
            .any(|rejected| rejected.operation == operation)
        {
            return;
        }
        #[cfg(feature = "trace-validation")]
        if let Some(recorder) = self.coordinated_drop_trace.as_mut() {
            recorder.record_rejection(
                operation.into(),
                u16::try_from(targets.len()).unwrap_or(u16::MAX),
            );
        }
        // Allocate before trimming: a failed allocation must not evict an entry it cannot replace.
        let mut copied = Vec::new();
        if copied.try_reserve_exact(targets.len()).is_err() {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "coordinated drop could not retain a rejected operation for abort retransmission; the losing participant may only learn via its timeout"
            );
            return;
        }
        copied.extend_from_slice(targets);
        while self.coordinated_drop.rejected.len() >= self.num_players.max(1) {
            self.coordinated_drop.rejected.pop_front();
        }
        self.coordinated_drop_record_terminal_targets(operation, &copied);
        self.coordinated_drop
            .rejected
            .push_back(RejectedDropOperation {
                operation,
                targets: copied,
            });
    }

    pub(super) fn coordinated_drop_broadcast(
        &mut self,
        message: DropControlMessage,
        targets: &[DropTarget],
    ) {
        Self::coordinated_drop_broadcast_to(&mut self.player_reg.remotes, message, targets);
    }

    pub(super) fn coordinated_drop_broadcast_to(
        remotes: &mut BTreeMap<T::Address, UdpProtocol<T>>,
        message: DropControlMessage,
        targets: &[DropTarget],
    ) {
        for endpoint in remotes.values_mut() {
            let is_target = endpoint.handles().iter().any(|handle| {
                u16::try_from(handle.as_usize())
                    .is_ok_and(|raw| targets.iter().any(|target| target.handle == raw))
            });
            if !is_target && endpoint.is_running() {
                endpoint.send_drop_control_message(message.clone());
            }
        }
    }

    /// Sends a prepare to the operation's participants.
    ///
    /// The coordinator admits it. Any other participant admits only the coordinator's own copy and
    /// relays the rest to the coordinator, so a removal survives a lost link between requester and
    /// coordinator, and a requester's retransmissions cannot open a conflicting attempt.
    pub(super) fn coordinated_drop_send_prepare(
        &mut self,
        prepare: DropPrepare,
        targets: &[DropTarget],
    ) {
        let participants = prepare.participants.clone();
        for endpoint in self.player_reg.remotes.values_mut() {
            let is_target = endpoint.handles().iter().any(|handle| {
                u16::try_from(handle.as_usize())
                    .is_ok_and(|raw| targets.iter().any(|target| target.handle == raw))
            });
            let is_participant = endpoint.handles().iter().any(|handle| {
                u16::try_from(handle.as_usize()).is_ok_and(|raw| participants.contains(&raw))
            });
            if !is_target && is_participant && endpoint.is_running() {
                endpoint.send_drop_control_message(DropControlMessage::Prepare(prepare.clone()));
            }
        }
    }

    /// Relays one prepare to a participant without admitting it here.
    pub(super) fn coordinated_drop_send_prepare_direct(
        &mut self,
        prepare: DropPrepare,
        participant: u16,
    ) {
        self.coordinated_drop_send_control_to(participant, DropControlMessage::Prepare(prepare));
    }

    /// Sends one drop-control message to a single participant: a relayed prepare, or a closed
    /// certificate a participant asks for again.
    pub(super) fn coordinated_drop_send_control_to(
        &mut self,
        participant: u16,
        message: DropControlMessage,
    ) {
        let Some(PlayerType::Remote(participant_addr)) = self
            .player_reg
            .handles
            .get(&PlayerHandle::new(usize::from(participant)))
            .cloned()
        else {
            return;
        };
        if let Some(endpoint) = self.player_reg.remotes.get_mut(&participant_addr) {
            if endpoint.is_running() {
                endpoint.send_drop_control_message(message);
            }
        }
    }

    /// Answers a message for a rejected operation with another `Superseded` abort. Returns whether
    /// the operation was a rejected one.
    pub(super) fn coordinated_drop_reject_retransmission(
        &mut self,
        operation: DropOperationId,
    ) -> bool {
        let Some(rejected) = self
            .coordinated_drop
            .rejected
            .iter()
            .find(|rejected| rejected.operation == operation)
        else {
            return false;
        };
        let next = self.coordinated_drop_epoch_next(
            operation.coordinator,
            operation.coordinator_generation,
            &rejected.targets,
        );
        let message = DropControlMessage::Abort(DropAbort {
            operation,
            reason: DropAbortReason::Superseded,
            terminal_epoch: next,
            targets: rejected.targets.clone(),
        });
        Self::coordinated_drop_broadcast_to(
            &mut self.player_reg.remotes,
            message,
            &rejected.targets,
        );
        true
    }

    /// Broadcasts a commit to every running endpoint, the target included. A target that is still
    /// alive must learn that the majority froze its inputs, or it keeps running on a history the
    /// survivors dropped. It halts once enough members' copies agree
    /// ([`Self::coordinated_drop_unseen_commit_corroborated`]).
    pub(super) fn coordinated_drop_broadcast_commit(&mut self, message: DropControlMessage) {
        for endpoint in self.player_reg.remotes.values_mut() {
            if endpoint.is_running() {
                endpoint.send_drop_control_message(message.clone());
            }
        }
    }

    /// Retransmits a committed certificate to target endpoints that have not acknowledged it yet,
    /// until the retry deadline.
    ///
    /// It sends directly through the socket, because a disconnected endpoint drops control
    /// messages, and stamps the connection ID that endpoint used, which the target still accepts.
    ///
    /// It must stop as soon as the endpoint leaves its `Disconnected` window. A hot-join re-arm
    /// then expects a new peer at the address, which accepts any connection ID until its handshake
    /// locks one. The departed generation's certificate could fail that new session closed.
    pub(super) fn drive_target_commit_retries(&mut self) {
        if self.coordinated_drop.retiring.is_empty() {
            return;
        }
        let now = self.coordinated_drop_now();
        // alloc-bound: at most one finished handle per player.
        let mut finished = Vec::new();
        // alloc-bound: one delivered address per player.
        let mut delivered = std::collections::BTreeSet::new();
        for (handle, pending) in &mut self.coordinated_drop.retiring {
            if pending.acked || now >= pending.deadline {
                finished.push(*handle);
                continue;
            }
            // Re-armed, shut down, or gone: see above.
            if self
                .player_reg
                .remotes
                .get(&pending.addr)
                .is_none_or(|endpoint| !endpoint.is_disconnected())
            {
                finished.push(*handle);
                continue;
            }
            if !delivered.insert(pending.addr.clone()) {
                continue;
            }
            let message = Message {
                header: MessageHeader::new(pending.conn_id),
                body: MessageBody::DropCommit(pending.commit),
            };
            self.socket.send_to(&message, &pending.addr);
        }
        for handle in finished {
            self.coordinated_drop.retiring.remove(&handle);
        }
    }

    /// Records a target's acknowledgement of its own certificate. It only stops the retransmission:
    /// a stale or misattributed one can change no membership, cut, or confirmed frame.
    pub(super) fn coordinated_drop_accept_target_ack(
        &mut self,
        report: &DropReport,
        source: Option<u16>,
    ) -> bool {
        if report.stage != DropReportStage::TargetAck {
            return false;
        }
        // Only the removed endpoint may clear its own retry entries.
        let Some(source) = source else {
            return false;
        };
        if source != report.participant {
            return false;
        }
        // A multi-handle endpoint acknowledges with its smallest handle, which need not be the one
        // an entry is keyed by. Match by address instead, so one ack clears every entry for it.
        let Some(PlayerType::Remote(source_addr)) = self
            .player_reg
            .handles
            .get(&PlayerHandle::new(usize::from(source)))
        else {
            return false;
        };
        let source_addr = source_addr.clone();
        let matches = |entry: &PendingTargetCommit<T::Address>| {
            entry.addr == source_addr
                && entry.commit.operation == report.operation
                && entry.commit.cut == report.cut
                && entry.commit.cut_digest == report.cut_digest
        };
        if !self.coordinated_drop.retiring.values().any(matches) {
            return false;
        }
        for entry in self.coordinated_drop.retiring.values_mut() {
            if matches(entry) {
                entry.acked = true;
            }
        }
        true
    }

    /// Acknowledges a certificate for an operation this endpoint never saw, which is how a live
    /// removed target learns it left the match. Any one local handle identifies the endpoint, so it
    /// uses the smallest.
    pub(super) fn coordinated_drop_ack_unknown_commit(&mut self, commit: DropCommit) {
        let Some(participant) = self
            .player_reg
            .local_player_handles_iter()
            .filter_map(|handle| u16::try_from(handle.as_usize()).ok())
            .min()
        else {
            return;
        };
        self.coordinated_drop_broadcast(
            DropControlMessage::Report(DropReport {
                operation: commit.operation,
                participant,
                stage: DropReportStage::TargetAck,
                exposed_confirmed: Frame::NULL,
                cut: commit.cut,
                cut_digest: commit.cut_digest,
                receipts: Vec::new(),
            }),
            &[],
        );
    }

    pub(super) fn coordinated_drop_inventory(
        &mut self,
        operation: DropOperationId,
        participant: u16,
        targets: &[DropTarget],
        exposed_confirmed: Frame,
    ) -> Result<DropReport, FortressError> {
        let mut receipts = Vec::new();
        receipts
            .try_reserve_exact(targets.len())
            .map_err(|_error| allocation_failed("p2p.coordinated_drop.receipts", targets.len()))?;
        // `exposed_confirmed` clamps "nothing confirmed" to frame 0, so read the unclamped
        // high-water to tell it from a confirmed frame 0.
        let nothing_confirmed = std::cmp::max(
            self.confirmed_frame_fold(),
            Frame::new(self.exposed_confirmed_high_water.load(Ordering::Relaxed)),
        )
        .is_null();
        for target in targets {
            let handle = PlayerHandle::new(usize::from(target.handle));
            let mut range = self
                .sync_layer
                .retained_input_range(handle)
                .map_err(|_error| FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::Custom(
                        "coordinated drop could not inspect retained target history",
                    ),
                })?;
            // With nothing confirmed, missing target history reports an empty receipt
            // (`Frame::NULL` on both ends), and the backfill installs the real history from frame
            // 0. Only when nobody holds the target does everyone write a default frame 0 after the
            // cut (`coordinated_drop_install_pristine_stand_ins`, #947).
            //
            // If frame 0 was confirmed without target history, write that default now. Under a cut
            // above 0, `coordinated_drop_required_start` re-sends frame 0, so the overlap check
            // fails the attempt closed if the two differ (#945).
            //
            // A reactivated slot whose ring holds nothing reports the floor's `F - 1` as held.
            // Otherwise a slot that died before its input at `F` spread leaves only empty receipts
            // above frame 0, which the inventory rejects, and the drop fails closed (#964). Every
            // participant that reopened the slot armed the same floor, so the cut never falls below
            // `F - 1`, and backfill only asks for frames a retained `[F, ..]` holds.
            //
            // This is safe only when the floor serves `F - 1`: a cut there re-simulates that frame
            // and freezes at the floor's value (see `SyncLayer::freeze_players_at_cuts`). Inside a
            // non-empty window that is the frozen value (#964); in an empty one it is the slot's
            // last live frame, recorded when the floor was armed (#968).
            #[cfg(feature = "hot-join")]
            let floor_last = self.sync_layer.reactivation_floor_last_served(handle);
            #[cfg(not(feature = "hot-join"))]
            let floor_last: Option<Frame> = None;
            if floor_last.is_none()
                && range.is_none()
                && exposed_confirmed == Frame::new(0)
                && !nothing_confirmed
            {
                self.sync_layer
                    .install_missing_backfill(
                        handle,
                        &[PlayerInput::new(Frame::new(0), T::Input::default())],
                    )
                    .map_err(|_error| FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::Custom(
                            "coordinated drop could not materialize confirmed frame zero",
                        ),
                    })?;
                range = self
                    .sync_layer
                    .retained_input_range(handle)
                    .map_err(|_error| FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::Custom(
                            "coordinated drop could not re-read confirmed frame zero",
                        ),
                    })?;
            }
            let (available_from, contiguous_through) = match (range, floor_last) {
                (Some(retained), _) => (retained.first, retained.last),
                (None, Some(last)) => (last, last),
                (None, None) => (Frame::NULL, Frame::NULL),
            };
            receipts.push(DropReceipt {
                target: target.handle,
                available_from,
                contiguous_through,
            });
        }
        Ok(DropReport {
            operation,
            participant,
            stage: DropReportStage::Inventory,
            exposed_confirmed,
            cut: Frame::NULL,
            cut_digest: 0,
            receipts,
        })
    }

    /// Whether another live endpoint can witness an automatic drop of `target_addr`. Without one,
    /// isolated endpoints could each certify a different successor history. An explicit removal
    /// does not need this, so a two-player session can still remove its peer.
    pub(super) fn coordinated_drop_has_independent_witness(
        &self,
        target_addr: &T::Address,
    ) -> bool {
        self.player_reg
            .remotes
            .iter()
            .any(|(addr, endpoint)| addr != target_addr && endpoint.is_running())
    }

    /// Whether the locally reachable members form a strict majority of the current membership
    /// epoch, which an automatic timeout needs before it may start a drop.
    ///
    /// A witness alone is not enough: in a symmetric partition both sides have one, and each could
    /// certify the other as dropped and continue on its own history. At most one side can hold a
    /// strict majority.
    ///
    /// A silent peer stays in the epoch, so the denominator is the same on both sides. A remote
    /// member counts as reachable while its endpoint is `Running` and has not reported a
    /// disconnect. A timed-out endpoint may still deliver `NetworkResumed`, but it could not have
    /// answered the certificate being judged now.
    pub(super) fn automatic_drop_survivor_quorum_met(&self, target: PlayerHandle) -> bool {
        if u16::try_from(target.as_usize()).is_err() {
            return false;
        }
        // The target endpoint's voter may be another of its handles, so exclude the whole address.
        let target_addr = match self.player_reg.handles.get(&target) {
            Some(PlayerType::Remote(addr)) => Some(addr),
            Some(PlayerType::Local) | Some(PlayerType::Spectator(_)) | None => None,
        };
        // The target stays in the denominator: a symmetric 2/2 split must not become "2 of 3" and
        // certify itself.
        let epoch = self.coordinated_drop_membership_epoch();
        let survivors = epoch
            .iter()
            .filter(|participant| {
                let handle = PlayerHandle::new(usize::from(**participant));
                match self.player_reg.handles.get(&handle) {
                    Some(PlayerType::Local) => true,
                    Some(PlayerType::Remote(addr)) => {
                        if Some(addr) == target_addr {
                            return false;
                        }
                        self.player_reg.remotes.get(addr).is_some_and(|endpoint| {
                            endpoint.is_running() && !endpoint.has_reported_disconnect()
                        })
                    },
                    Some(PlayerType::Spectator(_)) | None => false,
                }
            })
            .count();
        survivors.saturating_mul(2) > epoch.len()
    }

    /// Witness threshold for a removal certificate: a strict majority of the PRE-removal epoch, the
    /// removed voter included ([`removal_certificate_quorum`], #980).
    ///
    /// A majority of the survivors alone (2 of 3, but 2 of 4 voters) would let both halves of an
    /// even split remove each other. Counting the target makes any two certificates over one epoch
    /// of three or more members share a voter. A two-member epoch's quorum is its one survivor.
    pub(super) fn coordinated_drop_quorum(participants_len: usize) -> usize {
        removal_certificate_quorum(participants_len)
    }

    /// The deterministic cut authority: the lowest participant handle, which every participant
    /// derives from the shared set without extra wire state.
    pub(super) fn coordinated_drop_coordinator(participants: &[u16]) -> Option<u16> {
        participants.first().copied()
    }

    /// Whether this session has concluded that `participant` cannot witness the certificate: its
    /// endpoint is missing, has stopped, or has reported a disconnect (a silence timeout or a
    /// goodbye). Only such a participant may be left out of a bare-quorum decision.
    ///
    /// An endpoint still initializing or synchronizing is slow, not gone, so it is awaited (#1128).
    /// Left out, its peer would hold no certificate for the drop, fail closed on the gossiped
    /// disconnect once its link synchronized, and leave the survivors waiting for the inputs of a
    /// member that never advances.
    pub(super) fn coordinated_drop_participant_unresponsive(
        player_reg: &PlayerRegistry<T>,
        participant: u16,
    ) -> bool {
        Self::coordinated_drop_remote_endpoint_is(player_reg, participant, |endpoint| {
            endpoint.has_stopped() || endpoint.has_reported_disconnect()
        })
    }

    /// Whether `donor` cannot send backfill chunks to this session now. Stricter than
    /// [`Self::coordinated_drop_participant_unresponsive`]: a donor that is still synchronizing is
    /// passed over for another one, while a participant is excused only when it is gone.
    pub(super) fn coordinated_drop_donor_unreachable(
        player_reg: &PlayerRegistry<T>,
        donor: u16,
    ) -> bool {
        Self::coordinated_drop_remote_endpoint_is(player_reg, donor, |endpoint| {
            !endpoint.is_running() || endpoint.has_reported_disconnect()
        })
    }

    /// Whether `participant` is a remote player whose endpoint is missing or matches `condition`.
    /// The local participant never counts; a handle that is not a player always does.
    fn coordinated_drop_remote_endpoint_is(
        player_reg: &PlayerRegistry<T>,
        participant: u16,
        condition: impl Fn(&UdpProtocol<T>) -> bool,
    ) -> bool {
        let handle = PlayerHandle::new(usize::from(participant));
        if player_reg.is_local_player(handle) {
            return false;
        }
        match player_reg.handles.get(&handle) {
            Some(PlayerType::Remote(addr)) => player_reg.remotes.get(addr).is_none_or(condition),
            _ => true,
        }
    }

    /// How long the active attempt may stay uncommitted before it fails closed: normally
    /// [`COORDINATED_DROP_OPERATION_DEADLINE`].
    ///
    /// A missing report or Ready is excused only once its participant is locally unresponsive
    /// ([`Self::coordinated_drop_participant_unresponsive`]). One that went silent shortly before
    /// the attempt could reach its `disconnect_timeout` verdict only after that deadline, and the
    /// whole reachable majority would fail closed (#984). So each running participant that has been
    /// silent for [`COORDINATED_DROP_FALLBACK_GRACE`] extends the deadline to its verdict plus that
    /// grace, which leaves the majority time to finish.
    ///
    /// The extension applies only when waiting can still produce a certificate: the participants
    /// that can answer (this session, those whose Ready counts, and those heard within the grace)
    /// must reach the quorum and include the coordinator or its fallback, which picks the cut.
    /// Otherwise, as in either half of an even split, the base deadline stands.
    ///
    /// The extension is capped at `disconnect_timeout` plus the grace after the attempt started,
    /// and [`CoordinatedDropState::latch_deadline`] keeps the largest one granted. "Waiting for a
    /// silent participant" in `docs/specs/coordinated-removal.md` explains both.
    ///
    /// The confirmed frontier is held while the attempt waits, so a long `disconnect_timeout` can
    /// mean an equally long stall. Safety does not depend on the deadline: it never creates a
    /// certificate or lowers the quorum.
    pub(super) fn coordinated_drop_deadline(
        &self,
        active: &CoordinatedDropAttempt<T::Address>,
        now: web_time::Instant,
    ) -> web_time::Duration {
        let mut deadline = COORDINATED_DROP_OPERATION_DEADLINE;
        let running_endpoint = |participant: u16| match self
            .player_reg
            .handles
            .get(&PlayerHandle::new(usize::from(participant)))
        {
            Some(PlayerType::Remote(addr)) => self
                .player_reg
                .remotes
                .get(addr)
                .filter(|endpoint| endpoint.is_running()),
            _ => None,
        };
        let can_answer = |participant: u16| {
            participant == active.local_participant
                || active.ready.is_counted(participant)
                || running_endpoint(participant).is_some_and(|endpoint| {
                    !endpoint.has_reported_disconnect()
                        && endpoint
                            .silence_verdict_due(now, COORDINATED_DROP_FALLBACK_GRACE)
                            .is_none()
                })
        };
        let answering = active
            .participants
            .iter()
            .filter(|participant| can_answer(**participant))
            .count();
        // Someone must still be able to pick the cut: the coordinator, or its fallback.
        let driver_answers = Self::coordinated_drop_coordinator(&active.participants)
            .into_iter()
            .chain(fallback_coordinator(&active.participants))
            .any(can_answer);
        if answering < active.quorum || !driver_answers {
            return deadline;
        }
        for participant in &active.participants {
            if *participant == active.local_participant {
                continue;
            }
            let Some(endpoint) = running_endpoint(*participant) else {
                continue;
            };
            let Some(verdict_due) =
                endpoint.silence_verdict_due(now, COORDINATED_DROP_FALLBACK_GRACE)
            else {
                continue;
            };
            let until_verdict = verdict_due
                .saturating_duration_since(active.started_at)
                .saturating_add(COORDINATED_DROP_FALLBACK_GRACE);
            let cap = endpoint
                .disconnect_timeout()
                .saturating_add(COORDINATED_DROP_FALLBACK_GRACE);
            deadline = deadline.max(until_verdict.min(cap));
        }
        deadline
    }

    /// Whether every participant missing from `have` is locally unresponsive, so the coordinator
    /// may pick a cut on a bare quorum.
    pub(super) fn coordinated_drop_missing_reports_are_unresponsive(
        &self,
        participants: &[u16],
        have: &BTreeMap<u16, DropReport>,
    ) -> bool {
        participants.iter().all(|participant| {
            have.contains_key(participant)
                || Self::coordinated_drop_participant_unresponsive(&self.player_reg, *participant)
        })
    }

    pub(super) fn coordinated_drop_missing_ready_are_unresponsive(
        &self,
        participants: &[u16],
        ready: &std::collections::BTreeSet<u16>,
    ) -> bool {
        participants.iter().all(|participant| {
            ready.contains(participant)
                || Self::coordinated_drop_participant_unresponsive(&self.player_reg, *participant)
        })
    }

    pub(super) fn begin_coordinated_drop(
        &mut self,
        player_handle: PlayerHandle,
    ) -> Result<(), FortressError> {
        self.begin_coordinated_drop_with_origin(player_handle, false)
    }

    /// Starts a coordinated drop, `automatic` if it came from the timeout path.
    ///
    /// Every caller is this peer asking for the removal itself: `remove_player`, its own disconnect
    /// verdict, or a queued intent. The request is recorded so it is re-queued if another operation
    /// supersedes its attempt (#1125), and forgotten if it cannot start. Its origin is recorded
    /// too, by the same rule as for a queued duplicate, so an automatic removal keeps its quorum
    /// check when it is re-queued (#1221).
    pub(super) fn begin_coordinated_drop_with_origin(
        &mut self,
        player_handle: PlayerHandle,
        automatic: bool,
    ) -> Result<(), FortressError> {
        // alloc-bound: one entry per player handle.
        let earlier = self
            .coordinated_drop
            .local_requests
            .get(&player_handle)
            .copied();
        let origin = earlier.map_or(automatic, |earlier_automatic| {
            self.coordinated_drop_merged_origin(player_handle, earlier_automatic, automatic)
        });
        self.coordinated_drop
            .local_requests
            .insert(player_handle, origin);
        let started = self.start_coordinated_drop(player_handle, origin);
        if started.is_err() {
            match earlier {
                Some(earlier_automatic) => self
                    .coordinated_drop
                    .local_requests
                    .insert(player_handle, earlier_automatic),
                None => self.coordinated_drop.local_requests.remove(&player_handle),
            };
        }
        started
    }

    fn start_coordinated_drop(
        &mut self,
        player_handle: PlayerHandle,
        automatic: bool,
    ) -> Result<(), FortressError> {
        if let Some(active) = self.coordinated_drop.active.as_ref() {
            if active
                .targets
                .iter()
                .any(|target| usize::from(target.handle) == player_handle.as_usize())
            {
                return Ok(());
            }
            return self.queue_coordinated_drop_intent(player_handle, automatic);
        }

        let target_addr = match self.player_reg.handles.get(&player_handle) {
            Some(PlayerType::Remote(addr)) => addr.clone(),
            _ => {
                return Err(InvalidRequestKind::DisconnectInvalidHandle {
                    handle: player_handle,
                }
                .into());
            },
        };

        let mut targets = Vec::new();
        targets
            .try_reserve_exact(self.num_players)
            .map_err(|_error| {
                allocation_failed("p2p.coordinated_drop.targets", self.num_players)
            })?;
        for handle in self.player_reg.handles_by_address_iter(&target_addr) {
            if !matches!(
                self.player_reg.handles.get(&handle),
                Some(PlayerType::Remote(_))
            ) {
                continue;
            }
            let raw = u16::try_from(handle.as_usize()).map_err(|_error| {
                FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::Custom(
                        "coordinated drop target handle exceeds protocol-v1 width",
                    ),
                }
            })?;
            let generation = self.local_coordinated_drop_generation(handle).ok_or(
                FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::DisconnectStatusNotFound {
                        player_handle: handle,
                    },
                },
            )?;
            targets.push(DropTarget {
                handle: raw,
                generation,
            });
        }
        targets.sort_unstable_by_key(|target| target.handle);
        if targets.is_empty() {
            return Err(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::Custom("coordinated drop target set is empty"),
            });
        }

        // A joiner's epoch is not canonical until its snapshot is imported, so an explicit intent
        // waits (#749). An automatic one does not: a coordinator loss must not wait for the
        // snapshot.
        if self.coordinated_drop_must_wait_for_snapshot(automatic) {
            return self.queue_coordinated_drop_intent(player_handle, automatic);
        }

        let local_participant = self
            .player_reg
            .local_player_handles_iter()
            .filter_map(|handle| u16::try_from(handle.as_usize()).ok())
            .min()
            .ok_or(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::Custom(
                    "coordinated drop requires a local participant handle",
                ),
            })?;
        let participants = self.coordinated_drop_participants(&targets);
        // A one-member participant set is a certificate no other peer checks, and a rejoin may mean
        // another peer already counts one more member (#1022). Wait until that attempt closes.
        #[cfg(feature = "hot-join")]
        let Some(participants) =
            self.coordinated_drop_hold_lone_certificate(participants, &targets)
        else {
            return self.queue_coordinated_drop_intent(player_handle, automatic);
        };

        let coordinator =
            participants
                .first()
                .copied()
                .ok_or(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::Custom("coordinated drop participant set is empty"),
                })?;
        // Every survivor derives the same coordinator and first sequence, so simultaneous requests
        // for one endpoint coalesce into one operation. A retry moves past closed identities below,
        // and the operation comparator orders it against a concurrent first attempt.
        let mut sequence = targets
            .iter()
            .map(|target| u32::from(target.generation))
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let coordinator_generation = self
            .local_coordinated_drop_generation(PlayerHandle::new(usize::from(coordinator)))
            .unwrap_or(0);
        let target_set_digest = Self::coordinated_drop_target_digest(&targets);
        let participant_set_digest = Self::coordinated_drop_participant_digest(&participants);
        let terminal_epoch =
            self.coordinated_drop_epoch_next(coordinator, coordinator_generation, &targets);
        // A retry re-derives the identity of its CLOSED attempt, which peers ignore and whose stale
        // aborts and reports would look like the retry's own. Advance the sequence past every
        // recently closed identity. The per-target history also covers identities that have already
        // left the bounded `closed` journal (#512).
        let operation = loop {
            let candidate = DropOperationId {
                coordinator,
                coordinator_generation,
                sequence,
                target_set_digest,
                participant_set_digest,
                terminal_epoch,
            };
            if !self.coordinated_drop_operation_is_terminal(candidate, &targets)
                && !self
                    .coordinated_drop
                    .closed
                    .iter()
                    .any(|closed| *closed == candidate)
            {
                break candidate;
            }
            sequence = sequence
                .checked_add(1)
                .ok_or(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::Custom(
                        "coordinated drop operation sequence exhausted",
                    ),
                })?;
        };
        if coordinator == local_participant {
            // The local endpoint is the authority, so proposing is admitting and consumes the epoch
            // here. Any other requester consumes it only on evidence from the authority, which
            // keeps the authority's own prepare acceptable.
            self.coordinated_drop_record_epoch(
                operation,
                &targets,
                operation
                    .terminal_epoch
                    .checked_add(1)
                    .ok_or(DropAbortReason::ResourceLimit)
                    .map_err(|_reason| FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::Custom(
                            "coordinated drop terminal epoch exhausted",
                        ),
                    })?,
            )
            .map_err(|_reason| FortressError::InternalErrorStructured {
                kind: InternalErrorKind::Custom(
                    "coordinated drop terminal epoch table is full or exhausted",
                ),
            })?;
        }
        let quorum = Self::coordinated_drop_quorum(participants.len());
        let held_at = self.confirmed_frame_fold();
        let held_at = std::cmp::max(
            held_at,
            Frame::new(self.exposed_confirmed_high_water.load(Ordering::Relaxed)),
        );
        let held_at = if held_at.is_null() {
            Frame::new(0)
        } else {
            held_at
        };
        let report =
            self.coordinated_drop_inventory(operation, local_participant, &targets, held_at)?;
        let prepare = DropPrepare {
            operation,
            targets: targets.clone(),
            participants: participants.clone(),
        };
        let now = self.coordinated_drop_now();
        // This session may have seen the prepare before it opened its own attempt. Do not restart
        // the failover grace: a valid takeover cut may already be in flight.
        let started_at = self
            .coordinated_drop
            .fallback_prepare
            .as_ref()
            .filter(|candidate| candidate.prepare.operation == operation)
            .map_or(now, |candidate| std::cmp::min(candidate.first_seen_at, now));
        let mut reports = BTreeMap::new();
        reports.insert(local_participant, report.clone());
        let coordinator_heard_at = self.coordinated_drop_last_coordinator_heard(prepare.operation);
        self.coordinated_drop.fallback_prepare = None;
        self.coordinated_drop.active = Some(CoordinatedDropAttempt {
            operation,
            target_addr,
            targets: targets.clone(),
            participants,
            quorum,
            local_participant,
            held_at,
            phase: CoordinatedDropPhase::Inventory,
            reports,
            ready: ReadyTranscripts::default(),
            committed_acks: std::collections::BTreeSet::new(),
            cut: None,
            pending_commit: None,
            backfill_chunks: BTreeMap::new(),
            relayed_backfill: BTreeMap::new(),
            next_backfill_chunk: 0,
            expected_backfill_chunks: None,
            expected_backfill_start: None,
            backfill_grid_source: None,
            backfill_donor: None,
            donor_announcements: BTreeMap::new(),
            acting_coordinator: None,
            coordinator_heard_at,
            started_at,
        });
        self.coordinated_drop_send_prepare(prepare, &targets);
        self.coordinated_drop_broadcast(DropControlMessage::Report(report), &targets);
        // A sole participant has no reports to wait for.
        if self
            .coordinated_drop
            .active
            .as_ref()
            .is_some_and(|attempt| attempt.participants.len() == 1)
        {
            self.drive_coordinated_drop();
        }
        #[cfg(feature = "trace-validation")]
        self.record_coordinated_drop_trace();
        Ok(())
    }

    /// Drops one peer-controlled coordinated-drop artifact.
    ///
    /// Ignoring a stale or conflicting artifact is always safe, because it can only fail to
    /// contribute to a certificate. Failing closed on it would let one faulty or hostile peer halt
    /// a live match (#505).
    pub(super) fn coordinated_drop_discard_artifact(artifact: &str, reason: DropAbortReason) {
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::NetworkProtocol,
            "Discarding peer-controlled coordinated-drop {} artifact: {:?}; the session keeps its local state",
            artifact,
            reason
        );
    }

    /// Caps confirmation at the cut of an `attempt` this halting session gives up (#1138).
    ///
    /// The survivors may still apply a cut below what this session confirmed. Its frames past that
    /// cut are not theirs, and it never re-simulates them.
    fn lose_refused_cut(&mut self, attempt: &CoordinatedDropAttempt<T::Address>) {
        let refused_cut = attempt
            .cut
            .into_iter()
            .chain(attempt.pending_commit.map(|commit| commit.cut))
            .min()
            .filter(|cut| *cut < attempt.held_at);
        if let Some(cut) = refused_cut {
            self.cap_halted_confirmation(cut);
        }
    }

    pub(super) fn coordinated_drop_fail_closed(&mut self, reason: DropAbortReason, relay: bool) {
        let Some(attempt) = self.coordinated_drop.active.take() else {
            return;
        };
        if relay {
            self.coordinated_drop_broadcast(
                DropControlMessage::Abort(DropAbort {
                    operation: attempt.operation,
                    reason,
                    terminal_epoch: attempt.operation.terminal_epoch.saturating_add(1),
                    targets: attempt.targets.clone(),
                }),
                &attempt.targets,
            );
        }
        self.coordinated_drop_record_terminal_targets(attempt.operation, &attempt.targets);
        self.coordinated_drop_close_operation(attempt.operation);
        self.lose_refused_cut(&attempt);
        self.enter_fail_closed_disconnect_state_at(attempt.held_at);
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::NetworkProtocol,
            "coordinated graceful drop {:?} failed closed: {:?}; phase={:?}, cut={:?}, digest={:?}, report_count={}, ready_count={}, committed_count={}, pending_commit={:?}",
            attempt.operation,
            reason,
            attempt.phase,
            attempt.cut,
            attempt.ready.digest(),
            attempt.reports.len(),
            attempt.ready.count(),
            attempt.committed_acks.len(),
            attempt.pending_commit
        );
    }

    /// Whether a removal of `target` that lost its attempt, superseded by another operation or
    /// rebased after a membership change, still has a reason to run here (#1125). Re-queueing makes
    /// it this peer's own removal, so it stands only while the target is connected here and either
    ///
    /// - this peer itself asked to remove any handle of the target's endpoint (recorded by
    ///   [`Self::begin_coordinated_drop_with_origin`]); or
    /// - this peer has its own evidence: the target's endpoint here is missing, has stopped, or has
    ///   reported a silence timeout or goodbye. One still initializing or synchronizing is no
    ///   evidence.
    ///
    /// An attempt can come from another peer's prepare, and that peer may be the one the
    /// superseding commit removed. Without this check, one link failing in both directions would
    /// remove both of its peers: each asks to drop the other, and a survivor that still hears both
    /// re-queues the losing request. A dead target is still removed, because every survivor times
    /// out on it and queues its own intent.
    pub(super) fn coordinated_drop_requeue_stands(&self, target: PlayerHandle) -> bool {
        if self
            .local_connect_status
            .get(target.as_usize())
            .is_none_or(|status| status.disconnected)
        {
            return false;
        }
        let Some(PlayerType::Remote(addr)) = self.player_reg.handles.get(&target) else {
            return false;
        };
        // An attempt names the endpoint by its first handle, so a request recorded for any of them
        // counts.
        if self
            .player_reg
            .handles_by_address_iter(addr)
            .any(|handle| self.coordinated_drop.local_requests.contains_key(&handle))
        {
            return true;
        }
        self.player_reg
            .remotes
            .get(addr)
            .is_none_or(|endpoint| endpoint.has_stopped() || endpoint.has_reported_disconnect())
    }

    /// Whether the requests recorded for `target`'s endpoint leave its removal automatic.
    ///
    /// An attempt names the endpoint by its first handle, but a timeout or the application may have
    /// named another one, so every handle of the endpoint counts. One explicit request makes the
    /// removal explicit. Before the hot-join import one automatic request keeps it automatic,
    /// because an explicit one waits for a snapshot that may never arrive. Without a recorded
    /// request, the removal stands on this peer's own evidence and is automatic.
    fn coordinated_drop_recorded_automatic(&self, target: PlayerHandle) -> bool {
        let Some(PlayerType::Remote(addr)) = self.player_reg.handles.get(&target) else {
            return true;
        };
        let mut timed_out = false;
        let mut explicit = false;
        for handle in self.player_reg.handles_by_address_iter(addr) {
            match self.coordinated_drop.local_requests.get(&handle) {
                Some(true) => timed_out = true,
                Some(false) => explicit = true,
                None => {},
            }
        }
        !explicit || (timed_out && !self.coordinated_drop_epoch_is_imported())
    }

    /// Queues a removal that lost its attempt again, if it still stands
    /// ([`Self::coordinated_drop_requeue_stands`]). `targets` is the lost attempt's target set.
    ///
    /// The membership may have shrunk since the request, so an automatic removal must stay
    /// automatic: one queued as explicit would skip the survivor-majority check, and the last of
    /// two members would certify the other's removal alone (#1221).
    pub(super) fn requeue_lost_coordinated_drop(&mut self, targets: &[DropTarget]) {
        let Some(target) = targets.first() else {
            return;
        };
        let handle = PlayerHandle::new(usize::from(target.handle));
        if !self.coordinated_drop_requeue_stands(handle) {
            return;
        }
        let automatic = self.coordinated_drop_recorded_automatic(handle);
        self.insert_coordinated_drop_intent(handle, automatic);
    }

    /// Whether a prepare names exactly one endpoint's handles and the current survivor set.
    ///
    /// An earlier commit can remove a peer that a deferred prepare names. Such a prepare must be
    /// re-derived, or it would wait for a participant that is gone.
    pub(super) fn coordinated_drop_prepare_matches_current_membership(
        &self,
        prepare: &DropPrepare,
    ) -> bool {
        self.coordinated_drop_targets_are_one_endpoint(&prepare.targets)
            && self.coordinated_drop_participants(&prepare.targets) == prepare.participants
    }

    /// Whether `targets` are exactly the handles of one remote endpoint.
    pub(super) fn coordinated_drop_targets_are_one_endpoint(&self, targets: &[DropTarget]) -> bool {
        let Some(first_target) = targets.first() else {
            return false;
        };
        let target_handle = PlayerHandle::new(usize::from(first_target.handle));
        let Some(PlayerType::Remote(target_addr)) = self.player_reg.handles.get(&target_handle)
        else {
            return false;
        };
        if targets.iter().any(|target| {
            !matches!(
                self.player_reg
                    .handles
                    .get(&PlayerHandle::new(usize::from(target.handle))),
                Some(PlayerType::Remote(addr)) if addr == target_addr
            )
        }) {
            return false;
        }
        // A subset of the endpoint's remote handles would open a second sequence space for one
        // handle.
        let canonical_targets = self
            .player_reg
            .handles_by_address_iter(target_addr)
            .filter(|handle| {
                matches!(
                    self.player_reg.handles.get(handle),
                    Some(PlayerType::Remote(_))
                )
            })
            .count();
        targets.len() == canonical_targets
    }

    /// Whether a prepare is well formed, whatever this session knows about the membership.
    pub(super) fn coordinated_drop_prepare_is_canonical(&self, prepare: &DropPrepare) -> bool {
        if prepare.targets.is_empty()
            || prepare.targets.len() > self.num_players
            || prepare.participants.is_empty()
            || prepare.participants.len() > self.num_players
            || prepare.operation.target_set_digest
                != Self::coordinated_drop_target_digest(&prepare.targets)
            || prepare.operation.participant_set_digest
                != Self::coordinated_drop_participant_digest(&prepare.participants)
        {
            return false;
        }
        if prepare
            .targets
            .windows(2)
            .any(|pair| matches!(pair, [left, right] if left.handle >= right.handle))
            || prepare
                .participants
                .windows(2)
                .any(|pair| matches!(pair, [left, right] if left >= right))
        {
            return false;
        }
        // A forged coordinator must not open a second authority for the same participant set.
        prepare.participants.first().copied() == Some(prepare.operation.coordinator)
    }

    pub(super) fn coordinated_drop_validate_prepare(&self, prepare: &DropPrepare) -> bool {
        if !self.coordinated_drop_prepare_is_canonical(prepare) {
            return false;
        }
        // A participant list that differs from the epoch would let one peer choose who certifies a
        // removal, and would admit prepares from an older membership era.
        if !self.coordinated_drop_prepare_matches_current_membership(prepare) {
            return false;
        }
        // The coordinator generation is part of the authority identity. An older one is a stale
        // replay, such as an operation from before the coordinator's rejoin. One ahead is
        // acceptable: the coordinator may have observed its own rejoin first.
        let coordinator_handle = PlayerHandle::new(usize::from(prepare.operation.coordinator));
        if !self.coordinated_drop_target_generation_acceptable(
            coordinator_handle,
            prepare.operation.coordinator_generation,
        ) {
            return false;
        }
        prepare.targets.iter().all(|target| {
            let handle = PlayerHandle::new(usize::from(target.handle));
            self.local_connect_status
                .get(handle.as_usize())
                .is_some_and(|status| !status.disconnected)
                && self.coordinated_drop_target_generation_acceptable(handle, target.generation)
        })
    }

    pub(super) fn coordinated_drop_accept_prepare(
        &mut self,
        prepare: DropPrepare,
        source: Option<u16>,
    ) -> Result<(), DropAbortReason> {
        self.coordinated_drop_accept_prepare_with_act(prepare, source, None)
    }

    /// Admission with an optional acting coordinator.
    ///
    /// `acting` is set only by [`Self::drive_coordinator_fallback`], after the deterministic
    /// coordinator has been silent for the failover grace. It must be the operation's fallback
    /// coordinator, and `source` must name it too.
    pub(super) fn coordinated_drop_accept_prepare_with_act(
        &mut self,
        prepare: DropPrepare,
        source: Option<u16>,
        acting: Option<u16>,
    ) -> Result<(), DropAbortReason> {
        // Consult the rejection journal before the terminal history: a superseded operation is in
        // both, and only the journal answers a retransmitted prepare with another abort when the
        // first one is lost.
        if self.coordinated_drop_reject_retransmission(prepare.operation) {
            return Ok(());
        }
        if self
            .coordinated_drop
            .closed
            .iter()
            .any(|closed| *closed == prepare.operation)
        {
            return Ok(());
        }
        // The per-target history outlives the `closed` journal, so a replay of an evicted operation
        // cannot reopen an attempt (#512). A different sequence, even a lower one, is left to the
        // comparator.
        if self.coordinated_drop_operation_is_terminal(prepare.operation, &prepare.targets) {
            return Ok(());
        }
        if source == Some(prepare.operation.coordinator) {
            self.coordinated_drop_record_coordinator_heard(prepare.operation);
        }
        if self
            .coordinated_drop
            .active
            .as_ref()
            .is_some_and(|active| active.operation == prepare.operation)
        {
            let retained_targets = self
                .coordinated_drop
                .active
                .as_ref()
                .map_or_else(Vec::new, |active| active.targets.clone());
            // A peer can copy the active operation's identity and name another target set. Reject
            // it, so it cannot fence other handles.
            if prepare.targets != retained_targets {
                Self::coordinated_drop_discard_artifact(
                    "prepare",
                    DropAbortReason::GenerationChanged,
                );
                return Ok(());
            }
            let now = self.coordinated_drop_now();
            let mut coordinator_heard = false;
            if let Some(active) = self.coordinated_drop.active.as_mut() {
                let coordinator_silent =
                    Self::coordinated_drop_silent_since(active.coordinator_heard_at, now);
                let fallback = fallback_coordinator(&active.participants);
                let adopt_fallback = acting.is_none()
                    && active.acting_coordinator.is_none()
                    && coordinator_silent
                    && source == fallback
                    && active.participants.len() >= 3
                    && now.saturating_duration_since(active.started_at)
                        >= COORDINATED_DROP_FALLBACK_GRACE;
                let acting = acting.or_else(|| adopt_fallback.then_some(fallback).flatten());
                let is_deterministic_coordinator =
                    active.participants.first().copied() == Some(active.local_participant);
                if acting.is_some() && !is_deterministic_coordinator && active.cut.is_none() {
                    active.acting_coordinator = acting;
                }
                if source == active.participants.first().copied() {
                    coordinator_heard = true;
                }
            }
            if coordinator_heard {
                self.coordinated_drop.fallback_prepare = None;
            }
            // Consume the epoch only on evidence from the coordinator: an echo from another
            // participant must not advance a requester's epoch before the authority admits the
            // operation.
            if source == Some(prepare.operation.coordinator) {
                if let Some(next) = prepare.operation.terminal_epoch.checked_add(1) {
                    if let Err(reason) = self.coordinated_drop_record_epoch(
                        prepare.operation,
                        &retained_targets,
                        next,
                    ) {
                        report_violation!(
                            ViolationSeverity::Warning,
                            ViolationKind::InternalError,
                            "could not retain admitted coordinated-drop epoch for {:?}: {:?}",
                            prepare.operation,
                            reason
                        );
                    }
                }
            }
            return Ok(());
        }
        if !self.coordinated_drop_validate_prepare(&prepare) {
            // A stale membership view, generation, or digest. Ignoring it only stops this endpoint
            // from taking part, while failing closed would let one faulty peer halt the session
            // (#505).
            Self::coordinated_drop_discard_artifact("prepare", DropAbortReason::GenerationChanged);
            return Ok(());
        }
        if prepare.targets.iter().any(|target| {
            self.player_reg
                .is_local_player(PlayerHandle::new(usize::from(target.handle)))
        }) {
            return Ok(());
        }
        let local_participant = self
            .player_reg
            .local_player_handles_iter()
            .filter_map(|handle| u16::try_from(handle.as_usize()).ok())
            .min()
            .ok_or(DropAbortReason::ResourceLimit)?;
        if !prepare.participants.contains(&local_participant)
            || prepare
                .targets
                .iter()
                .any(|target| prepare.participants.contains(&target.handle))
        {
            Self::coordinated_drop_discard_artifact("prepare", DropAbortReason::GenerationChanged);
            return Ok(());
        }
        // A participant admits a prepare only from the coordinator. Otherwise, under loss, disjoint
        // removals could win on different subsets, and a superseded attempt could reach `Ready`
        // before its abort arrives.
        let Some(coordinator) = Self::coordinated_drop_coordinator(&prepare.participants) else {
            Self::coordinated_drop_discard_artifact("prepare", DropAbortReason::GenerationChanged);
            return Ok(());
        };
        if let Some(acting) = acting {
            // The fallback may only replace the deterministic coordinator, which never yields to
            // it.
            if local_participant == coordinator {
                return Ok(());
            }
            if acting == coordinator
                || fallback_coordinator(&prepare.participants) != Some(acting)
                || source != Some(acting)
            {
                Self::coordinated_drop_discard_artifact(
                    "acting prepare",
                    DropAbortReason::GenerationChanged,
                );
                return Ok(());
            }
        } else if local_participant != coordinator && source != Some(coordinator) {
            // Retain the prepare for the failover silence window. The acting authority is the
            // fallback, not whoever sent this copy.
            if source.is_some_and(|source| prepare.participants.contains(&source)) {
                self.coordinated_drop_note_fallback_prepare(prepare.clone());
            }
            // Relay the prepare to the coordinator, which may have no direct link to the requester.
            // Relay it to the fallback too, so its silence window starts with the first copy even
            // if its own link to the requester is broken. Neither relay admits anything here.
            let fallback = fallback_coordinator(&prepare.participants);
            if let Some(fallback) = fallback {
                if fallback != coordinator
                    && Some(fallback) != source
                    && fallback != local_participant
                {
                    self.coordinated_drop_send_prepare_direct(prepare.clone(), fallback);
                }
            }
            self.coordinated_drop_send_prepare_direct(prepare, coordinator);
            return Ok(());
        } else {
            // Coordinator-sourced, or this endpoint is the coordinator.
            self.coordinated_drop.fallback_prepare = None;
        }

        // The authority admits only its next terminal epoch and answers any other with that epoch,
        // so a requester that missed a terminal close can retry. A participant discards a prepare
        // below its next epoch as a replay, even after the bounded exact history evicted it (#516).
        // Retransmissions of the active identity returned above, before this gate.
        if !self.coordinated_drop_admit_epoch(&prepare, local_participant, coordinator, acting) {
            return Ok(());
        }
        if let Some(active) = self.coordinated_drop.active.as_ref() {
            if active.phase == CoordinatedDropPhase::Committed {
                if !self
                    .coordinated_drop
                    .deferred_prepares
                    .iter()
                    .any(|pending| pending.prepare.operation == prepare.operation)
                {
                    if self.coordinated_drop.deferred_prepares.len() >= self.num_players {
                        // Failing the Committed attempt closed here would let a flooding peer halt
                        // the coordinator. Honest traffic can reach the bound too, because stale
                        // entries stay queued until the drain (#1034). Dropping a deferred copy
                        // equals losing it in transit: its requester resends every poll.
                        Self::coordinated_drop_discard_artifact(
                            "prepare",
                            DropAbortReason::ResourceLimit,
                        );
                        return Ok(());
                    }
                    self.coordinated_drop
                        .deferred_prepares
                        .push_back(DeferredDropPrepare { prepare, source });
                }
                return Ok(());
            }
            // A newer epoch from the authority proves the active operation is terminal, because the
            // authority admits one operation at a time and consumes an epoch for each. It therefore
            // wins even when the identity order prefers the local attempt. A peer's proposal names
            // the next epoch only speculatively, so it does not qualify.
            //
            // An acting fallback never gets here: it admits only a retained candidate, and no
            // candidate outlives the start of an attempt.
            let authority_source = source == Some(prepare.operation.coordinator);
            // An epoch says nothing about another target set or coordinator era; the identity order
            // decides those. Compare handles, not the digest, which also covers the target
            // generation that epochs carry across.
            let same_target_handles = prepare.targets.len() == active.targets.len()
                && prepare
                    .targets
                    .iter()
                    .zip(&active.targets)
                    .all(|(prepare, active)| prepare.handle == active.handle);
            let same_epoch_space = prepare.operation.coordinator == active.operation.coordinator
                && prepare.operation.coordinator_generation
                    == active.operation.coordinator_generation
                && same_target_handles;
            let newer_authority_epoch = authority_source
                && same_epoch_space
                && prepare.operation.terminal_epoch > active.operation.terminal_epoch;
            let incoming_wins = newer_authority_epoch
                || Self::coordinated_drop_operation_cmp(prepare.operation, active.operation)
                    == std::cmp::Ordering::Less;
            if !incoming_wins {
                // The proposal was never admitted, so it consumed no epoch. Send the authority's
                // CURRENT next epoch: one past the proposal's would fence the authority's own
                // queued retry for that target (#519).
                let next = self.coordinated_drop_epoch_next(
                    prepare.operation.coordinator,
                    prepare.operation.coordinator_generation,
                    &prepare.targets,
                );
                self.coordinated_drop_note_rejected(prepare.operation, &prepare.targets);
                self.coordinated_drop_broadcast(
                    DropControlMessage::Abort(DropAbort {
                        operation: prepare.operation,
                        reason: DropAbortReason::Superseded,
                        terminal_epoch: next,
                        targets: prepare.targets.clone(),
                    }),
                    &prepare.targets,
                );
                return Ok(());
            }
            if active.phase != CoordinatedDropPhase::Inventory {
                if authority_source {
                    return Err(DropAbortReason::ParticipantLost);
                }
                // A peer proposal cannot replace an attempt that already left inventory. Failing
                // closed here would let one peer halt a removal mid-backfill (#505); the requester
                // can retry.
                self.coordinated_drop_note_rejected(prepare.operation, &prepare.targets);
                Self::coordinated_drop_discard_artifact(
                    "prepare",
                    DropAbortReason::ParticipantLost,
                );
                return Ok(());
            }
            let superseded = self
                .coordinated_drop
                .active
                .take()
                .ok_or(DropAbortReason::ParticipantLost)?;
            self.coordinated_drop_note_rejected(superseded.operation, &superseded.targets);
            self.coordinated_drop_broadcast(
                DropControlMessage::Abort(DropAbort {
                    operation: superseded.operation,
                    reason: DropAbortReason::Superseded,
                    terminal_epoch: superseded.operation.terminal_epoch.saturating_add(1),
                    targets: superseded.targets.clone(),
                }),
                &superseded.targets,
            );
            self.requeue_lost_coordinated_drop(&superseded.targets);
            self.coordinated_drop_record_terminal_targets(
                superseded.operation,
                &superseded.targets,
            );
            self.coordinated_drop_close_operation(superseded.operation);
        }

        let Some(first_target) = prepare.targets.first() else {
            Self::coordinated_drop_discard_artifact("prepare", DropAbortReason::GenerationChanged);
            return Ok(());
        };
        let target_handle = PlayerHandle::new(usize::from(first_target.handle));
        let target_addr = match self.player_reg.handles.get(&target_handle) {
            Some(PlayerType::Remote(addr)) => addr.clone(),
            _ => {
                Self::coordinated_drop_discard_artifact(
                    "prepare",
                    DropAbortReason::GenerationChanged,
                );
                return Ok(());
            },
        };
        if prepare.targets.iter().any(|target| {
            !matches!(
                self.player_reg
                    .handles
                    .get(&PlayerHandle::new(usize::from(target.handle))),
                Some(PlayerType::Remote(addr)) if *addr == target_addr
            )
        }) {
            Self::coordinated_drop_discard_artifact("prepare", DropAbortReason::GenerationChanged);
            return Ok(());
        }

        // Consume the epoch before installing any attempt, so a failure leaves no open operation
        // with an unconsumed epoch.
        self.coordinated_drop_record_epoch(
            prepare.operation,
            &prepare.targets,
            prepare
                .operation
                .terminal_epoch
                .checked_add(1)
                .ok_or(DropAbortReason::ResourceLimit)?,
        )?;

        let held_at = self.confirmed_frame_fold();
        let held_at = std::cmp::max(
            held_at,
            Frame::new(self.exposed_confirmed_high_water.load(Ordering::Relaxed)),
        );
        let held_at = if held_at.is_null() {
            Frame::new(0)
        } else {
            held_at
        };
        let report = self
            .coordinated_drop_inventory(
                prepare.operation,
                local_participant,
                &prepare.targets,
                held_at,
            )
            .map_err(|_error| DropAbortReason::ResourceLimit)?;
        let now = self.coordinated_drop_now();
        let quorum = Self::coordinated_drop_quorum(prepare.participants.len());
        let mut reports = BTreeMap::new();
        reports.insert(local_participant, report.clone());
        let coordinator_heard_at = self.coordinated_drop_last_coordinator_heard(prepare.operation);
        self.coordinated_drop.active = Some(CoordinatedDropAttempt {
            operation: prepare.operation,
            target_addr,
            targets: prepare.targets.clone(),
            participants: prepare.participants,
            quorum,
            local_participant,
            held_at,
            phase: CoordinatedDropPhase::Inventory,
            reports,
            ready: ReadyTranscripts::default(),
            committed_acks: std::collections::BTreeSet::new(),
            cut: None,
            pending_commit: None,
            backfill_chunks: BTreeMap::new(),
            relayed_backfill: BTreeMap::new(),
            next_backfill_chunk: 0,
            expected_backfill_chunks: None,
            expected_backfill_start: None,
            backfill_grid_source: None,
            backfill_donor: None,
            donor_announcements: BTreeMap::new(),
            acting_coordinator: acting,
            coordinator_heard_at,
            started_at: now,
        });
        self.coordinated_drop_broadcast(DropControlMessage::Report(report), &prepare.targets);
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn coordinated_drop_accept_report(
        &mut self,
        report: DropReport,
    ) -> Result<(), DropAbortReason> {
        self.coordinated_drop_accept_report_from(report, None)
    }

    pub(super) fn coordinated_drop_accept_report_from(
        &mut self,
        report: DropReport,
        source: Option<u16>,
    ) -> Result<(), DropAbortReason> {
        // Handle every target acknowledgement before any journal or participant check. The
        // operation may also be in the rejected journal, and the sender can be a peer the
        // certificate omitted, which is neither a participant nor a target.
        if report.stage == DropReportStage::TargetAck {
            let _ = self.coordinated_drop_accept_target_ack(&report, source);
            return Ok(());
        }
        if self.coordinated_drop_reject_retransmission(report.operation) {
            return Ok(());
        }
        if source == Some(report.operation.coordinator) {
            self.coordinated_drop_record_coordinator_heard(report.operation);
            // A report for another operation proves the coordinator is alive but says nothing about
            // this operation's failover grace.
            let candidate_matches = self
                .coordinated_drop
                .fallback_prepare
                .as_ref()
                .is_some_and(|candidate| candidate.prepare.operation == report.operation);
            if candidate_matches {
                self.coordinated_drop.fallback_prepare = None;
            }
        }
        let relay_message = report.clone();
        // A participant that missed the commit keeps retransmitting its Ready after the others
        // closed the operation. Answer with the retained certificate for that exact cut and digest,
        // even while a later operation is active. Reply only to that endpoint: a broadcast could
        // reach a replacement generation that never saw the operation.
        let replays_closed_certificate = report.stage == DropReportStage::Ready
            && self
                .coordinated_drop
                .active
                .as_ref()
                .is_none_or(|active| active.operation != report.operation);
        if replays_closed_certificate {
            let commit = self
                .coordinated_drop
                .closed_commits
                .iter()
                .find(|commit| {
                    commit.operation == report.operation
                        && commit.cut == report.cut
                        && commit.cut_digest == report.cut_digest
                })
                .copied();
            if let Some(commit) = commit {
                let recipient = source.unwrap_or(report.participant);
                self.coordinated_drop_send_control_to(
                    recipient,
                    DropControlMessage::Commit(commit),
                );
                return Ok(());
            }
        }
        if self.coordinated_drop.active.is_none() {
            return Ok(());
        }
        let now = self.coordinated_drop_now();
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return Ok(());
        };
        if active.operation != report.operation {
            return Ok(());
        }
        let coordinator_silent =
            Self::coordinated_drop_silent_since(active.coordinator_heard_at, now);
        if !active.participants.contains(&report.participant) {
            Self::coordinated_drop_discard_artifact("report", DropAbortReason::GenerationChanged);
            return Ok(());
        }
        let targets = active.targets.clone();
        let mut relay = false;
        match report.stage {
            DropReportStage::Inventory => {
                // The coordinator's cut announcement: an Inventory report with a valid cut and no
                // receipts or digest. The coordinator may need a backfill before it can emit Ready,
                // and without the announcement the others would not know which cut to backfill
                // toward (deadlock).
                let coordinator_cut_announcement = report.cut.is_valid()
                    && report.cut_digest == 0
                    && report.receipts.is_empty()
                    && report.exposed_confirmed.is_null();
                if coordinator_cut_announcement {
                    let effective = active.effective_coordinator();
                    // A conflicting cut from either authority is a genuine conflict, even while the
                    // other one owns the locked cut. Check it before any discard branch.
                    if active.cut.is_some_and(|cut| cut != report.cut)
                        && Self::report_has_authority(
                            report.participant,
                            &active.participants,
                            active.acting_coordinator,
                        )
                    {
                        return Err(DropAbortReason::ConflictingHistory);
                    }
                    let mut coordinator = effective;
                    if Some(report.participant) != coordinator {
                        let fallback = fallback_coordinator(&active.participants);
                        // A commit can overtake the cut announcement and stage the certified cut
                        // first. An announcement that matches it does not compete, so adopt the
                        // fallback role instead of discarding the report.
                        let matching_staged_cut = active.cut == Some(report.cut);
                        let may_adopt = active.acting_coordinator.is_none()
                            && Some(report.participant) == fallback
                            && active.participants.first().copied()
                                != Some(active.local_participant)
                            && (matching_staged_cut
                                || (active.cut.is_none()
                                    && coordinator_silent
                                    && now.saturating_duration_since(active.started_at)
                                        >= COORDINATED_DROP_FALLBACK_GRACE));
                        if may_adopt {
                            active.acting_coordinator = fallback;
                            coordinator = fallback;
                        } else {
                            Self::coordinated_drop_discard_artifact(
                                "report",
                                DropAbortReason::GenerationChanged,
                            );
                            return Ok(());
                        }
                    }
                    if active.cut.is_some_and(|cut| cut != report.cut) {
                        // Guard: the authority check above already returned for a different cut,
                        // and only an authority reaches this point.
                        if active.participants.first().copied() == Some(report.participant) {
                            return Err(DropAbortReason::ConflictingHistory);
                        }
                        Self::coordinated_drop_discard_artifact(
                            "report",
                            DropAbortReason::ConflictingHistory,
                        );
                        return Ok(());
                    }
                    let first_cut = active.cut.is_none();
                    if first_cut {
                        active.cut = Some(report.cut);
                        active.phase = CoordinatedDropPhase::Backfill;
                    }
                    // Relay the announcement for participants without a direct link from the
                    // coordinator. A node relays its first copy and every direct retransmission, so
                    // retries still reach nodes that missed earlier relays. It never relays a
                    // repeat that itself arrived through a relay, which bounds propagation.
                    relay = first_cut || source == coordinator;
                } else {
                    if !report.exposed_confirmed.is_valid()
                        || !report.cut.is_null()
                        || report.cut_digest != 0
                        || report.receipts.len() != active.targets.len()
                        || report
                            .receipts
                            .iter()
                            .zip(&active.targets)
                            .any(|(receipt, target)| {
                                // Valid only while nothing is exposed (#947).
                                let empty = receipt.available_from.is_null()
                                    && receipt.contiguous_through.is_null()
                                    && report.exposed_confirmed == Frame::new(0);
                                let exposed_beyond_receipt =
                                    report.exposed_confirmed > receipt.contiguous_through;
                                receipt.target != target.handle
                                    || (!empty
                                        && (!receipt.contiguous_through.is_valid()
                                            || !receipt.available_from.is_valid()
                                            || receipt.available_from > receipt.contiguous_through
                                            || exposed_beyond_receipt))
                            })
                    {
                        Self::coordinated_drop_discard_artifact(
                            "report",
                            DropAbortReason::MissingHistory,
                        );
                        return Ok(());
                    }
                    if let Some(cut) = active.cut {
                        // A participant that admitted the prepare after the cut was locked can have
                        // confirmed past it. Counting its inventory would certify a cut that
                        // rewinds its own confirmed history, so discard the report rather than halt
                        // a healthy session (#542). That participant refuses the matching Ready and
                        // commit itself.
                        if report.exposed_confirmed > cut {
                            Self::coordinated_drop_discard_artifact(
                                "report",
                                DropAbortReason::ConflictingHistory,
                            );
                            return Ok(());
                        }
                    }
                    if let Some(existing) = active.reports.get(&report.participant) {
                        if existing != &report {
                            Self::coordinated_drop_discard_artifact(
                                "report",
                                DropAbortReason::ConflictingHistory,
                            );
                            return Ok(());
                        }
                    } else {
                        active.reports.insert(report.participant, report);
                        relay = true;
                    }
                }
            },
            DropReportStage::Ready => {
                if !report.cut.is_valid() || !report.receipts.is_empty() {
                    Self::coordinated_drop_discard_artifact(
                        "report",
                        DropAbortReason::ConflictingHistory,
                    );
                    return Ok(());
                }
                let coordinator = active.effective_coordinator();
                // Only the effective coordinator may originate the cut, so two nodes can never lock
                // different cuts for one operation.
                if active.cut.is_none() {
                    if Some(report.participant) != coordinator {
                        let fallback = fallback_coordinator(&active.participants);
                        let may_adopt = active.acting_coordinator.is_none()
                            && coordinator_silent
                            && Some(report.participant) == fallback
                            && active.participants.first().copied()
                                != Some(active.local_participant)
                            && now.saturating_duration_since(active.started_at)
                                >= COORDINATED_DROP_FALLBACK_GRACE;
                        if may_adopt {
                            active.acting_coordinator = fallback;
                        } else {
                            return Ok(());
                        }
                    }
                    active.cut = Some(report.cut);
                    // The effective coordinator's digest is authoritative, and it promotes matching
                    // provisional transcripts.
                    active
                        .ready
                        .admit(report.participant, report.cut, report.cut_digest, true)
                        .map_err(|_error| DropAbortReason::ConflictingHistory)?;
                    // Verify or backfill the local history before emitting Ready at this cut.
                    active.phase = CoordinatedDropPhase::Backfill;
                    relay = true;
                } else {
                    let conflicting_authority = Self::report_has_authority(
                        report.participant,
                        &active.participants,
                        active.acting_coordinator,
                    );
                    if active.cut != Some(report.cut) {
                        // An authority that disagrees with the locked cut is a genuine conflict;
                        // any other participant's claim is a peer artifact.
                        if !conflicting_authority {
                            Self::coordinated_drop_discard_artifact(
                                "report",
                                DropAbortReason::ConflictingHistory,
                            );
                            return Ok(());
                        }
                        return Err(DropAbortReason::ConflictingHistory);
                    }
                    // Agreement on the cut frame is not agreement on the history there. A
                    // non-authority report stays provisional until an authority or local
                    // verification locks the digest.
                    match active.ready.admit(
                        report.participant,
                        report.cut,
                        report.cut_digest,
                        conflicting_authority,
                    ) {
                        Ok(new_information) => relay |= new_information,
                        Err(_conflict) => {
                            if !conflicting_authority {
                                Self::coordinated_drop_discard_artifact(
                                    "report",
                                    DropAbortReason::ConflictingHistory,
                                );
                                return Ok(());
                            }
                            return Err(DropAbortReason::ConflictingHistory);
                        },
                    }
                }
            },
            DropReportStage::Committed => {
                if !report.receipts.is_empty() {
                    Self::coordinated_drop_discard_artifact(
                        "report",
                        DropAbortReason::ConflictingHistory,
                    );
                    return Ok(());
                }
                let conflicting_authority = Self::report_has_authority(
                    report.participant,
                    &active.participants,
                    active.acting_coordinator,
                );
                match Self::coordinated_drop_stage_commit_locked(
                    active,
                    DropCommit {
                        operation: report.operation,
                        cut: report.cut,
                        cut_digest: report.cut_digest,
                    },
                    Some(report.participant),
                ) {
                    Ok(relayed) => relay |= relayed,
                    Err(reason) if conflicting_authority => return Err(reason),
                    Err(reason) => {
                        Self::coordinated_drop_discard_artifact("committed report", reason);
                        return Ok(());
                    },
                }
                relay |= active.committed_acks.insert(report.participant);
            },
            DropReportStage::TargetAck => {
                // Handled at the top of this function.
                return Ok(());
            },
            DropReportStage::Donor => {
                // A donor announcement: `cut` is the earliest frame the donor can serve, and the
                // agreed cut ends the range. A copy that arrives before the cut is known is
                // dropped, because the donor retransmits every poll.
                let Some(cut) = active.cut else {
                    return Ok(());
                };
                if !report.receipts.is_empty() || !report.exposed_confirmed.is_null() {
                    Self::coordinated_drop_discard_artifact(
                        "report",
                        DropAbortReason::ConflictingHistory,
                    );
                    return Ok(());
                }
                if !report.cut.is_valid() || report.cut > cut {
                    Self::coordinated_drop_discard_artifact(
                        "report",
                        DropAbortReason::ConflictingHistory,
                    );
                    return Ok(());
                }
                if active
                    .ready
                    .digest()
                    .is_some_and(|digest| digest != report.cut_digest)
                {
                    Self::coordinated_drop_discard_artifact(
                        "report",
                        DropAbortReason::ConflictingHistory,
                    );
                    return Ok(());
                }
                let donor_authority = Self::report_has_authority(
                    report.participant,
                    &active.participants,
                    active.acting_coordinator,
                );
                let plan = match Self::coordinated_drop_backfill_plan(
                    active.targets.len(),
                    report.cut,
                    cut,
                ) {
                    Ok(plan) => plan,
                    Err(reason) if donor_authority => return Err(reason),
                    Err(reason) => {
                        Self::coordinated_drop_discard_artifact("report", reason);
                        return Ok(());
                    },
                };
                let announcement = DonorAnnouncement {
                    start_frame: report.cut,
                    chunk_count: plan.chunk_count,
                    cut_digest: report.cut_digest,
                };
                match active.donor_announcements.get(&report.participant) {
                    Some(existing) => {
                        // A donor may only change the start of its range; a changed digest is
                        // equivocation.
                        if report.cut_digest != existing.cut_digest {
                            Self::coordinated_drop_discard_artifact(
                                "report",
                                DropAbortReason::ConflictingHistory,
                            );
                            return Ok(());
                        }
                        if report.cut < existing.start_frame {
                            // The earliest range wins in any delivery order, so replace the
                            // announcement and reset the uninstalled grid. Relay it however it
                            // arrived: a node that learned start 8 through a relay must be able to
                            // pass on start 5.
                            active
                                .donor_announcements
                                .insert(report.participant, announcement);
                            reset_backfill_grid(active);
                            relay = true;
                        } else if report.cut == existing.start_frame {
                            // Relay only a DIRECT retransmission again. It repairs a lost relayed
                            // copy, while a duplicate that came through a relay would propagate
                            // without bound.
                            relay = source == Some(report.participant);
                        }
                        // A delayed copy with a later start is ignored.
                    },
                    None => {
                        if active.donor_announcements.len() >= self.num_players {
                            return Err(DropAbortReason::ResourceLimit);
                        }
                        let _ = Self::coordinated_drop_required_start(active, cut)?;
                        active
                            .donor_announcements
                            .insert(report.participant, announcement);
                        self.coordinated_drop_donor_announcements =
                            self.coordinated_drop_donor_announcements.saturating_add(1);
                        // The lowest announcer is the preferred announced donor, so a new one
                        // resets the uninstalled grid.
                        if active.donor_announcements.keys().next().copied()
                            == Some(report.participant)
                        {
                            reset_backfill_grid(active);
                        }
                        relay = true;
                    },
                }
            },
        }
        if relay {
            self.coordinated_drop_broadcast(DropControlMessage::Report(relay_message), &targets);
        }
        Ok(())
    }

    /// Whether an abort's target list is safe to use as an epoch key.
    ///
    /// An empty list is accepted, and the receiver uses the active attempt's targets. Any other
    /// list must be sorted, match the operation's digest, name remote slots, and derive the
    /// operation's coordinator.
    pub(super) fn coordinated_drop_abort_targets_are_valid(&self, abort: &DropAbort) -> bool {
        if abort.targets.is_empty() {
            return true;
        }
        if abort
            .targets
            .windows(2)
            .any(|pair| matches!(pair, [left, right] if left.handle >= right.handle))
            || abort.operation.target_set_digest
                != Self::coordinated_drop_target_digest(&abort.targets)
        {
            return false;
        }
        abort.targets.iter().all(|target| {
            matches!(
                self.player_reg
                    .handles
                    .get(&PlayerHandle::new(usize::from(target.handle))),
                Some(PlayerType::Remote(_))
            )
        }) && self
            .coordinated_drop_participants(&abort.targets)
            .first()
            .copied()
            == Some(abort.operation.coordinator)
    }

    pub(super) fn coordinated_drop_accept_abort(&mut self, abort: DropAbort, source: Option<u16>) {
        if !self.coordinated_drop_abort_targets_are_valid(&abort) {
            Self::coordinated_drop_discard_artifact("abort", abort.reason);
            return;
        }
        let active_matches = self
            .coordinated_drop
            .active
            .as_ref()
            .is_some_and(|active| active.operation == abort.operation);
        let now = self.coordinated_drop_now();
        // The named coordinator is authoritative for its own operations even when this endpoint
        // missed the prepare. Without a local attempt, the fallback is authoritative only while the
        // coordinator is silent; the target list derives the participants, and so the fallback.
        let fallback_authority = if abort.targets.is_empty() {
            false
        } else {
            let participants = self.coordinated_drop_participants(&abort.targets);
            // There is no `started_at` to compare, so require a recorded time that is past the
            // grace. Never having heard the coordinator is not evidence of silence, and a premature
            // fallback abort could carry an epoch that fences later valid prepares.
            self.coordinated_drop_last_coordinator_heard(abort.operation)
                .is_some_and(|heard_at| {
                    now.saturating_duration_since(heard_at) >= COORDINATED_DROP_FALLBACK_GRACE
                })
                && participants.len() >= 3
                && fallback_coordinator(&participants) == source
        };
        let fence_authority = source == Some(abort.operation.coordinator)
            || (active_matches && self.coordinated_drop_abort_source_is_authority(source))
            || (!active_matches && fallback_authority);
        if !fence_authority {
            // Letting any peer abort an attempt would let one faulty endpoint halt the session, or
            // poison an epoch through the abort's epoch field.
            Self::coordinated_drop_discard_artifact("abort", abort.reason);
            return;
        }
        // Keep the abort's epoch fence even without a matching attempt: the abort may have
        // overtaken its prepare, which must not reopen the operation when it arrives.
        let targets = if !abort.targets.is_empty() {
            abort.targets.clone()
        } else if active_matches {
            self.coordinated_drop
                .active
                .as_ref()
                .map_or_else(Vec::new, |active| active.targets.clone())
        } else {
            // This abort is for another operation, so it must not touch the active attempt's epoch
            // scope.
            Vec::new()
        };
        if !targets.is_empty() {
            // The sender's next acceptable epoch, taken verbatim. A rejected proposal consumed no
            // epoch, so raising this to the proposal's epoch plus one would walk the requester past
            // the authority on every rejected retry.
            let next = abort.terminal_epoch;
            if let Err(reason) = self.coordinated_drop_record_epoch(abort.operation, &targets, next)
            {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::InternalError,
                    "could not retain abort terminal epoch for {:?}: {:?}",
                    abort.operation,
                    reason
                );
            }
        }
        if !active_matches {
            return;
        }
        let active_phase = self
            .coordinated_drop
            .active
            .as_ref()
            .map(|active| active.phase);
        // A committed certificate is terminal. A delayed abort cannot undo a removal already
        // applied.
        if active_phase == Some(CoordinatedDropPhase::Committed) {
            return;
        }
        if abort.reason == DropAbortReason::Superseded
            && active_phase == Some(CoordinatedDropPhase::Inventory)
        {
            let attempt = self.coordinated_drop.active.take();
            if let Some(attempt) = attempt {
                self.requeue_lost_coordinated_drop(&attempt.targets);
                self.coordinated_drop_record_terminal_targets(attempt.operation, &attempt.targets);
                self.coordinated_drop_close_operation(attempt.operation);
            }
        } else {
            self.coordinated_drop_fail_closed(abort.reason, false);
        }
    }

    /// Whether `source` is an acting authority that may end the active attempt. The caller already
    /// accepts the operation's exact coordinator. The fallback qualifies only after this endpoint
    /// promoted it or saw the full failover silence window, as for prepares.
    ///
    /// Never at the deterministic coordinator itself (#1004). It never records hearing itself, so
    /// its `coordinator_heard_at` reads as silent. Its attempt may also be waiting on an extended
    /// deadline (#984) that the fallback's view does not share. Like the adoption rule, a
    /// coordinator never yields its attempt to the fallback.
    pub(super) fn coordinated_drop_abort_source_is_authority(&self, source: Option<u16>) -> bool {
        let Some(source) = source else {
            return false;
        };
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return false;
        };
        if active.acting_coordinator == Some(source) {
            return true;
        }
        let fallback = fallback_coordinator(&active.participants);
        if active.participants.len() < 3
            || fallback != Some(source)
            || active.participants.first() == Some(&active.local_participant)
        {
            return false;
        }
        let now = self.coordinated_drop_now();
        Self::coordinated_drop_silent_since(active.coordinator_heard_at, now)
            && now.saturating_duration_since(active.started_at) >= COORDINATED_DROP_FALLBACK_GRACE
    }

    /// Whether the locked cut is below this participant's admitted hold.
    ///
    /// This refusal must stay local: the certificate is unsafe for this endpoint, but the others
    /// may still apply it. So the session fails closed without relaying an abort, which could fence
    /// the healthy majority (#542).
    pub(super) fn coordinated_drop_local_hold_violation(&self) -> bool {
        self.coordinated_drop
            .active
            .as_ref()
            .is_some_and(|active| active.cut.is_some_and(|cut| cut < active.held_at))
    }

    /// Whether `commit` names a cut below the admitted hold, a refusal that stays local like
    /// [`Self::coordinated_drop_local_hold_violation`]. It tests the commit's own cut, because
    /// `active.cut` may not be locked yet.
    pub(super) fn coordinated_drop_commit_below_held_at(&self, commit: &DropCommit) -> bool {
        self.coordinated_drop
            .active
            .as_ref()
            .is_some_and(|active| commit.cut < active.held_at)
    }

    pub(super) fn coordinated_drop_mark_ready(&mut self) -> Result<(), DropAbortReason> {
        let (operation, participant, targets, cut, held_at) = {
            let active = self
                .coordinated_drop
                .active
                .as_ref()
                .ok_or(DropAbortReason::ParticipantLost)?;
            (
                active.operation,
                active.local_participant,
                active.targets.clone(),
                active.cut.ok_or(DropAbortReason::MissingHistory)?,
                active.held_at,
            )
        };
        // The cut may have been chosen before this participant admitted the prepare. Rewinding
        // below the confirmed high-water it held at admission would rewrite history it already
        // reported as final, so it must not become a Ready witness (#542).
        if cut < held_at {
            return Err(DropAbortReason::ConflictingHistory);
        }
        let digest = self.coordinated_drop_cut_digest(&targets, cut)?;
        let report = DropReport {
            operation,
            participant,
            stage: DropReportStage::Ready,
            exposed_confirmed: Frame::NULL,
            cut,
            cut_digest: digest,
            receipts: Vec::new(),
        };
        let active = self
            .coordinated_drop
            .active
            .as_mut()
            .ok_or(DropAbortReason::ParticipantLost)?;
        // A donor announced its own digest for this cut. If that disagrees with the installed
        // history, the announced range was not the certified one.
        if active
            .donor_announcements
            .values()
            .any(|announcement| announcement.cut_digest != digest)
        {
            return Err(DropAbortReason::ConflictingHistory);
        }
        // Verified local history is an authoritative digest source: lock it before counting any
        // provisional report.
        active
            .ready
            .admit(participant, cut, digest, true)
            .map_err(|_conflict| DropAbortReason::ConflictingHistory)?;
        active.phase = CoordinatedDropPhase::Ready;
        self.coordinated_drop_broadcast(DropControlMessage::Report(report), &targets);
        Ok(())
    }

    pub(super) fn coordinated_drop_apply_commit(
        &mut self,
        commit: DropCommit,
    ) -> Result<(), DropAbortReason> {
        let (target_addr, targets, local_participant) = {
            let active = self
                .coordinated_drop
                .active
                .as_ref()
                .ok_or(DropAbortReason::ParticipantLost)?;
            if active.participants.is_empty() {
                return Err(DropAbortReason::ConflictingHistory);
            }
            if active.operation != commit.operation
                || active.cut != Some(commit.cut)
                || active.ready.digest() != Some(commit.cut_digest)
                || !active.ready.is_counted(active.local_participant)
                || active.ready.count() < active.quorum
                || active.phase != CoordinatedDropPhase::Ready
            {
                return Err(DropAbortReason::ConflictingHistory);
            }
            // Applying this cut would rewind confirmed history this endpoint already exposed
            // (#542).
            if commit.cut < active.held_at {
                return Err(DropAbortReason::ConflictingHistory);
            }
            (
                active.target_addr.clone(),
                active.targets.clone(),
                active.local_participant,
            )
        };
        for target in &targets {
            let handle = PlayerHandle::new(usize::from(target.handle));
            // A target already disconnected here at the committed generation is valid: it may have
            // timed out while the removal was in flight, and the slot still needs its fence.
            if !self.coordinated_drop_target_generation_acceptable(handle, target.generation) {
                return Err(DropAbortReason::GenerationChanged);
            }
        }

        #[cfg(feature = "hot-join")]
        {
            // Close the older lifecycle before installing the new fence, or a delayed
            // `JoinCommitted` could take that fence for the old era's and remove it.
            self.close_reactivation_for_drop_targets(&targets);
        }

        // Record the epoch before installing the drop, so a late replay of this certificate can
        // never reopen an attempt on a reactivated slot.
        self.coordinated_drop_record_epoch(
            commit.operation,
            &targets,
            commit
                .operation
                .terminal_epoch
                .checked_add(1)
                .ok_or(DropAbortReason::ResourceLimit)?,
        )?;
        self.coordinated_drop_record_closed_cut(&commit);
        let mut cuts = Vec::new();
        cuts.try_reserve_exact(targets.len())
            .map_err(|_error| DropAbortReason::ResourceLimit)?;
        let mut overrides = BTreeMap::new();
        for target in &targets {
            let handle = PlayerHandle::new(usize::from(target.handle));
            cuts.push((handle, commit.cut));
            overrides.insert(handle, commit.cut);
        }
        self.sync_layer
            .freeze_players_at_cuts(&cuts)
            .map_err(|_error| DropAbortReason::MissingHistory)?;
        // Send the commit BEFORE the target endpoint is disconnected below, because only a running
        // endpoint sends control messages. A target that is still alive must receive it.
        self.coordinated_drop_broadcast_commit(DropControlMessage::Commit(commit));
        // Flush the target's queue now. A hot-join serving host re-arms the slot in this same call,
        // which replaces the queue before the next flush.
        if let Some(endpoint) = self.player_reg.remotes.get_mut(&target_addr) {
            endpoint.send_all_messages(&mut self.socket);
        }
        let target_conn_id = self
            .player_reg
            .remotes
            .get(&target_addr)
            .map_or(0, UdpProtocol::local_conn_id);
        let representative = cuts
            .first()
            .map(|(handle, _cut)| *handle)
            .ok_or(DropAbortReason::GenerationChanged)?;
        // Local bookkeeping must not wait for the network, so the endpoint is disconnected now and
        // the certificate is retransmitted directly until the target acknowledges it. Without the
        // retries, a live target that lost its copy keeps running on a dropped history until its
        // own peer timeout. A newer certificate for the same handle replaces the old entry.
        let retry_deadline = self
            .coordinated_drop_now()
            .checked_add(COORDINATED_DROP_COMMIT_RETRY_WINDOW)
            .unwrap_or_else(web_time::Instant::now);
        for target in &targets {
            let handle = PlayerHandle::new(usize::from(target.handle));
            self.coordinated_drop.retiring.insert(
                handle,
                PendingTargetCommit {
                    commit,
                    addr: target_addr.clone(),
                    conn_id: target_conn_id,
                    deadline: retry_deadline,
                    acked: false,
                },
            );
        }
        self.disconnect_player_at_frames(representative, commit.cut, Some(&overrides));

        // For a slot already disconnected, the call above keeps the lower of its old last frame and
        // the cut. Re-apply the cut, so status and frozen value both describe the certificate.
        for target in &targets {
            let handle = PlayerHandle::new(usize::from(target.handle));
            if let Some(status) = self.local_connect_status.get_mut(handle.as_usize()) {
                status.last_frame = commit.cut;
            }
            self.sync_layer.set_frozen_value_at(handle, commit.cut);
        }

        // The cut is the MAXIMUM target receipt across survivors, so this one may have simulated
        // frame `cut` from a prediction, and its saved state at `cut + 1` embeds that. Rolling back
        // only to `cut + 1` would keep the wrong state and split the survivors (#473). Re-simulate
        // `cut` itself, whether or not the local receipt covered it.
        self.arm_certified_cut_resimulation(self.sync_layer.current_frame(), commit.cut);

        for target in &targets {
            let handle = PlayerHandle::new(usize::from(target.handle));
            self.coordinated_drop
                .membership_generations
                .insert(handle, target.generation);
            self.coordinated_drop.certified_dropped.insert(handle);
            self.coordinated_drop.committed.insert(
                handle,
                CoordinatedDropFence {
                    operation: commit.operation,
                    target_generation: target.generation,
                    cut: commit.cut,
                },
            );
            self.enqueue_event(FortressEvent::PeerDropped {
                handle,
                addr: target_addr.clone(),
            });
        }
        #[cfg(feature = "hot-join")]
        let rejoin_addr = target_addr.clone();
        self.enqueue_event(FortressEvent::Disconnected { addr: target_addr });

        #[cfg(feature = "hot-join")]
        if self.hot_join.accept_hot_join {
            let handles: Vec<PlayerHandle> = targets
                .iter()
                .map(|target| PlayerHandle::new(usize::from(target.handle)))
                .collect();
            self.rearm_dropped_slot_for_rejoin(&rejoin_addr, &handles);
        }

        let committed_report = DropReport {
            operation: commit.operation,
            participant: local_participant,
            stage: DropReportStage::Committed,
            exposed_confirmed: Frame::NULL,
            cut: commit.cut,
            cut_digest: commit.cut_digest,
            receipts: Vec::new(),
        };
        self.coordinated_drop_broadcast(DropControlMessage::Report(committed_report), &targets);
        if let Some(active) = self.coordinated_drop.active.as_mut() {
            active.phase = CoordinatedDropPhase::Committed;
            active.pending_commit = Some(commit);
            active.committed_acks.insert(local_participant);
        }

        // Retain the certificate only after every fallible step: a failed application must never
        // answer a Ready retry with a certificate this session did not install.
        self.coordinated_drop_record_closed_commit(commit);

        Ok(())
    }

    /// Arms the next advance to re-simulate `cut` after a certified drop, because its certified
    /// value may replace a prediction. Checksums from `cut` on describe the old trajectory and are
    /// discarded. `disconnect_frame` only moves EARLIER.
    ///
    /// Returns `false` without touching state when `current <= cut`: the session has not simulated
    /// the cut frame yet, so its first simulation uses the certified value.
    pub(super) fn arm_certified_cut_resimulation(&mut self, current: Frame, cut: Frame) -> bool {
        if current <= cut {
            return false;
        }
        self.disconnect_frame = if self.disconnect_frame.is_null() {
            cut
        } else {
            std::cmp::min(self.disconnect_frame, cut)
        };
        self.local_checksum_history.retain(|&frame, _| frame < cut);
        self.invalidate_checksum_mismatch_from(cut);
        true
    }

    /// Admits the retained fallback prepare, or promotes this session in its active attempt, once
    /// the deterministic coordinator has been silent for the grace.
    ///
    /// The coordinator keeps priority: its prepares, reports, and staged commits for the operation
    /// restart the window. Every participant derives the same fallback. The acting role moves
    /// the authority to choose the cut and excuses the replaced coordinator from the
    /// missing-witness rules; quorum, cut, transcript, and commit checks do not change.
    pub(super) fn drive_coordinator_fallback(&mut self) {
        let now = self.coordinated_drop_now();
        if let Some(candidate) = self.coordinated_drop.fallback_prepare.clone() {
            let acting = fallback_coordinator(&candidate.prepare.participants);
            if Self::coordinated_drop_silent_since(candidate.coordinator_heard_at, now)
                && candidate.prepare.participants.len() >= 3
                && acting.is_some()
                && now.saturating_duration_since(candidate.first_seen_at)
                    >= COORDINATED_DROP_FALLBACK_GRACE
            {
                self.coordinated_drop.fallback_prepare = None;
                let first_seen_at = candidate.first_seen_at;
                let operation = candidate.prepare.operation;
                let acting_locally = |active: &CoordinatedDropAttempt<T::Address>| {
                    active.operation == operation
                        && active.acting_coordinator == Some(active.local_participant)
                };
                let already_acting = self
                    .coordinated_drop
                    .active
                    .as_ref()
                    .is_some_and(acting_locally);
                // Whoever sent the prepare, the acting authority is the fallback, so admit it under
                // that identity. A rejected candidate must not fail the session closed.
                if self
                    .coordinated_drop_accept_prepare_with_act(candidate.prepare, acting, acting)
                    .is_ok()
                {
                    // Count a takeover by this peer only when it is new.
                    if !already_acting
                        && self
                            .coordinated_drop
                            .active
                            .as_ref()
                            .is_some_and(acting_locally)
                    {
                        self.metrics.record_coordinated_drop_takeover();
                    }
                    // Admission must not restart the operation deadline, which runs from the first
                    // copy of the prepare. `Ok` also covers a prepare deferred behind or discarded
                    // by an active attempt, so rewind only the candidate's own operation (#1054).
                    if let Some(active) = self
                        .coordinated_drop
                        .active
                        .as_mut()
                        .filter(|active| active.operation == operation)
                    {
                        active.started_at = std::cmp::min(active.started_at, first_seen_at);
                    }
                }
            }
        }
        let promote = self.coordinated_drop.active.as_ref().is_some_and(|active| {
            active.acting_coordinator.is_none()
                && active.quorum < active.participants.len()
                && Self::coordinated_drop_silent_since(active.coordinator_heard_at, now)
                && fallback_coordinator(&active.participants) == Some(active.local_participant)
                && now.saturating_duration_since(active.started_at)
                    >= COORDINATED_DROP_FALLBACK_GRACE
        });
        if promote {
            let candidate = self
                .coordinated_drop
                .active
                .as_ref()
                .map(|active| (active.operation, active.targets.clone()));
            if let Some((operation, targets)) = candidate {
                // Consume the epoch BEFORE taking the role. A fallback's own request never passed
                // the authority admission that consumes it, so a retry after an abort would reuse
                // the old epoch and be rejected as stale. If the epoch cannot be retained, leave
                // the role unset and let the deadline decide.
                let recorded = operation.terminal_epoch.checked_add(1).is_some_and(|next| {
                    self.coordinated_drop_record_epoch(operation, &targets, next)
                        .is_ok()
                });
                if recorded {
                    if let Some(active) = self.coordinated_drop.active.as_mut() {
                        active.acting_coordinator = Some(active.local_participant);
                        self.metrics.record_coordinated_drop_takeover();
                    }
                } else {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::InternalError,
                        "could not retain the promoted fallback's terminal epoch for {:?}; leaving the role unset",
                        operation
                    );
                }
            }
        }
    }

    pub(super) fn drive_coordinated_drop(&mut self) {
        // A committed certificate outlives its attempt until the target acknowledges it or the
        // retry window closes.
        self.drive_target_commit_retries();
        // A halted session's confirmed frontier is frozen, so a Ready from it could let a healthy
        // coordinator apply a certificate this session can never apply. Close an uncertified
        // attempt and stop reporting. Do not broadcast an abort: another survivor may already have
        // applied the certificate.
        if self.halt_confirmed_ceiling.is_some() {
            if self
                .coordinated_drop
                .active
                .as_ref()
                .is_some_and(|attempt| attempt.phase != CoordinatedDropPhase::Committed)
            {
                if let Some(attempt) = self.coordinated_drop.active.take() {
                    self.lose_refused_cut(&attempt);
                    for target in &attempt.targets {
                        self.coordinated_drop
                            .halted_targets
                            .insert(PlayerHandle::new(usize::from(target.handle)));
                    }
                    self.coordinated_drop_close_operation(attempt.operation);
                }
            }
            return;
        }
        self.drive_coordinator_fallback();
        while self.coordinated_drop.active.is_none() {
            let Some(deferred) = self.coordinated_drop.deferred_prepares.pop_front() else {
                break;
            };
            let prepare = deferred.prepare;
            if !self.coordinated_drop_prepare_matches_current_membership(&prepare) {
                self.requeue_lost_coordinated_drop(&prepare.targets);
                self.coordinated_drop_record_terminal_targets(prepare.operation, &prepare.targets);
                self.coordinated_drop_close_operation(prepare.operation);
                continue;
            }
            if let Err(reason) = self.coordinated_drop_accept_prepare(prepare, deferred.source) {
                self.coordinated_drop_fail_closed(reason, true);
                return;
            }
        }
        if self.coordinated_drop.active.is_none() {
            // Before the snapshot import, an automatic intent goes first even if an explicit one
            // sorts before it, so the teardown after a coordinator loss does not wait for the
            // snapshot.
            let next = if self.coordinated_drop_epoch_is_imported() {
                self.coordinated_drop.queued.pop_first()
            } else {
                let automatic = self
                    .coordinated_drop
                    .queued
                    .iter()
                    .copied()
                    .find(|handle| !self.queued_intent_must_wait_for_snapshot(*handle));
                automatic.and_then(|handle| self.coordinated_drop.queued.take(&handle))
            };
            if let Some(handle) = next {
                // The application may have asked for another handle of the same endpoint since.
                let automatic = self.coordinated_drop.queued_automatic.remove(&handle)
                    && self.coordinated_drop_recorded_automatic(handle);
                // Another survivor's request may have committed while this intent was queued, or
                // the imported snapshot may already exclude the target. The removal is satisfied
                // either way, without a new `PeerDropped`.
                if self.coordinated_drop.certified_dropped.contains(&handle) {
                    return;
                }
                if automatic {
                    if self
                        .local_connect_status
                        .get(handle.as_usize())
                        .is_some_and(|status| status.disconnected)
                    {
                        return;
                    }
                    // A stale timeout intent must not fail the session closed while the slot is
                    // reserved or rejoining.
                    #[cfg(feature = "hot-join")]
                    if self.coordinated_drop_slot_join_in_flight(handle)
                        || self.hot_join.reserved_slots.contains(&handle)
                    {
                        return;
                    }
                    // Reachability may have changed since the intent was queued.
                    if !self.automatic_drop_survivor_quorum_met(handle) {
                        self.enter_fail_closed_disconnect_state_at(self.confirmed_frame_fold());
                        return;
                    }
                }
                if let Err(error) = self.begin_coordinated_drop_with_origin(handle, automatic) {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::InternalError,
                        "failed to start queued coordinated drop for {}: {}",
                        handle,
                        error
                    );
                    self.enter_fail_closed_disconnect_state_at(self.confirmed_frame_fold());
                }
            }
        }
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return;
        };
        let now = self.coordinated_drop_now();
        let operation = active.operation;
        let started_at = active.started_at;
        let committed = active.phase == CoordinatedDropPhase::Committed;
        let elapsed = now.saturating_duration_since(started_at);
        // A committed attempt has nobody left to wait for. It keeps only an extension already
        // latched.
        let computed = if committed {
            COORDINATED_DROP_OPERATION_DEADLINE
        } else {
            self.coordinated_drop_deadline(active, now)
        };
        let deadline = self
            .coordinated_drop
            .latch_deadline(operation, started_at, computed);
        if elapsed >= deadline {
            if committed {
                self.coordinated_drop_close_operation(operation);
                self.coordinated_drop.active = None;
            } else {
                self.coordinated_drop_fail_closed(DropAbortReason::Timeout, true);
            }
            return;
        }
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return;
        };
        let live_participants = active
            .participants
            .iter()
            .copied()
            .filter(|participant| {
                // A participant whose report or Ready reached us, even through a relay, still takes
                // part when our own link to it has timed out. At four players the quorum is every
                // participant (#980), so one lost link must not fail a removal the relay can
                // complete. A link still synchronizing has not stopped either (#1128). This only
                // delays the early abort; the certificate still needs `quorum` Ready transcripts.
                *participant == active.local_participant
                    || active.reports.contains_key(participant)
                    || active.ready.is_counted(*participant)
                    || match self
                        .player_reg
                        .handles
                        .get(&PlayerHandle::new(usize::from(*participant)))
                    {
                        Some(PlayerType::Remote(addr)) => self
                            .player_reg
                            .remotes
                            .get(addr)
                            .is_some_and(|endpoint| !endpoint.has_stopped()),
                        _ => false,
                    }
            })
            .count();
        let participant_lost =
            active.phase != CoordinatedDropPhase::Committed && live_participants < active.quorum;
        if participant_lost {
            self.coordinated_drop_fail_closed(DropAbortReason::ParticipantLost, true);
            return;
        }

        // The hold can consume the whole prediction window, so retransmission is driven by polls,
        // not frames. Local artifacts go out on every poll. Entries learned from others are relayed
        // in bounded slices, because sending the whole journal to every endpoint each poll grows
        // quadratically (#543). The rotating cursor still brings every entry to every endpoint
        // within a few polls.
        {
            let operation = active.operation;
            let targets = active.targets.clone();
            let participants = active.participants.clone();
            let phase = active.phase;
            let cut = active.cut;
            let cut_digest = active.ready.digest();
            let local_participant = active.local_participant;
            let coordinator = active.effective_coordinator().unwrap_or(local_participant);
            let is_coordinator = coordinator == local_participant;
            let inventory_reports: Vec<_> = active.reports.values().cloned().collect();
            let ready_reports: Vec<_> = active
                .ready
                .locked_transcripts()
                .map(|(participant, cut, cut_digest)| DropReport {
                    operation,
                    participant,
                    stage: DropReportStage::Ready,
                    exposed_confirmed: Frame::NULL,
                    cut,
                    cut_digest,
                    receipts: Vec::new(),
                })
                .collect();
            let relayed_backfills: Vec<_> = active.relayed_backfill.values().cloned().collect();
            let local_inventory = active.reports.get(&local_participant).cloned();
            let local_ready = active
                .ready
                .locked_transcripts()
                .find(|(participant, _, _)| *participant == local_participant)
                .map(|(participant, cut, cut_digest)| DropReport {
                    operation,
                    participant,
                    stage: DropReportStage::Ready,
                    exposed_confirmed: Frame::NULL,
                    cut,
                    cut_digest,
                    receipts: Vec::new(),
                });
            let mut relay_journal = Vec::new();
            relay_journal.extend(
                active
                    .reports
                    .values()
                    .filter(|report| report.participant != local_participant)
                    .map(|report| DropControlMessage::Report(report.clone())),
            );
            relay_journal.extend(
                active
                    .ready
                    .locked_transcripts()
                    .filter(|(participant, _, _)| *participant != local_participant)
                    .map(|(participant, cut, cut_digest)| {
                        DropControlMessage::Report(DropReport {
                            operation,
                            participant,
                            stage: DropReportStage::Ready,
                            exposed_confirmed: Frame::NULL,
                            cut,
                            cut_digest,
                            receipts: Vec::new(),
                        })
                    }),
            );
            relay_journal.extend(
                active
                    .relayed_backfill
                    .values()
                    .map(|backfill| DropControlMessage::Backfill(backfill.clone())),
            );
            let relay_start = self.coordinated_drop.journal_cursor;
            let participant_count = participants.len().max(1);
            let relay_budget = (COORDINATED_DROP_RELAY_BUDGET / participant_count).max(1);
            let full_journal_count = coordinated_drop_full_journal_count(
                phase,
                is_coordinator,
                cut.is_some(),
                inventory_reports.len(),
                ready_reports.len(),
                relayed_backfills.len(),
            );
            self.coordinated_drop_send_prepare(
                DropPrepare {
                    operation,
                    targets: targets.clone(),
                    participants,
                },
                &targets,
            );
            if full_journal_count <= relay_budget {
                // A journal within the budget goes out whole.
                for report in inventory_reports {
                    self.coordinated_drop_broadcast(DropControlMessage::Report(report), &targets);
                }
                if phase == CoordinatedDropPhase::Backfill && is_coordinator {
                    if let Some(cut) = cut {
                        self.coordinated_drop_broadcast(
                            DropControlMessage::Report(DropReport {
                                operation,
                                participant: local_participant,
                                stage: DropReportStage::Inventory,
                                exposed_confirmed: Frame::NULL,
                                cut,
                                cut_digest: 0,
                                receipts: Vec::new(),
                            }),
                            &targets,
                        );
                    }
                }
                for report in ready_reports {
                    self.coordinated_drop_broadcast(DropControlMessage::Report(report), &targets);
                }
                for backfill in relayed_backfills {
                    self.coordinated_drop_broadcast(
                        DropControlMessage::Backfill(backfill),
                        &targets,
                    );
                }
                if phase == CoordinatedDropPhase::Ready {
                    if let (Some(cut), Some(cut_digest)) = (cut, cut_digest) {
                        self.coordinated_drop_broadcast(
                            DropControlMessage::Report(DropReport {
                                operation,
                                participant: local_participant,
                                stage: DropReportStage::Ready,
                                exposed_confirmed: Frame::NULL,
                                cut,
                                cut_digest,
                                receipts: Vec::new(),
                            }),
                            &targets,
                        );
                    }
                }
                if phase == CoordinatedDropPhase::Committed {
                    if let (Some(cut), Some(cut_digest)) = (cut, cut_digest) {
                        let commit = DropCommit {
                            operation,
                            cut,
                            cut_digest,
                        };
                        self.coordinated_drop_broadcast(
                            DropControlMessage::Commit(commit),
                            &targets,
                        );
                        self.coordinated_drop_broadcast(
                            DropControlMessage::Report(DropReport {
                                operation,
                                participant: local_participant,
                                stage: DropReportStage::Committed,
                                exposed_confirmed: Frame::NULL,
                                cut,
                                cut_digest,
                                receipts: Vec::new(),
                            }),
                            &targets,
                        );
                    }
                }
                self.coordinated_drop.journal_cursor = 0;
            } else {
                if phase == CoordinatedDropPhase::Committed {
                    if let (Some(cut), Some(cut_digest)) = (cut, cut_digest) {
                        let commit = DropCommit {
                            operation,
                            cut,
                            cut_digest,
                        };
                        self.coordinated_drop_broadcast(
                            DropControlMessage::Commit(commit),
                            &targets,
                        );
                        self.coordinated_drop_broadcast(
                            DropControlMessage::Report(DropReport {
                                operation,
                                participant: local_participant,
                                stage: DropReportStage::Committed,
                                exposed_confirmed: Frame::NULL,
                                cut,
                                cut_digest,
                                receipts: Vec::new(),
                            }),
                            &targets,
                        );
                    }
                }
                if let Some(report) = local_inventory {
                    self.coordinated_drop_broadcast(DropControlMessage::Report(report), &targets);
                }
                if phase == CoordinatedDropPhase::Backfill && is_coordinator {
                    if let Some(cut) = cut {
                        self.coordinated_drop_broadcast(
                            DropControlMessage::Report(DropReport {
                                operation,
                                participant: local_participant,
                                stage: DropReportStage::Inventory,
                                exposed_confirmed: Frame::NULL,
                                cut,
                                cut_digest: 0,
                                receipts: Vec::new(),
                            }),
                            &targets,
                        );
                    }
                }
                if phase == CoordinatedDropPhase::Ready {
                    if let (Some(cut), Some(cut_digest)) = (cut, cut_digest) {
                        self.coordinated_drop_broadcast(
                            DropControlMessage::Report(DropReport {
                                operation,
                                participant: local_participant,
                                stage: DropReportStage::Ready,
                                exposed_confirmed: Frame::NULL,
                                cut,
                                cut_digest,
                                receipts: Vec::new(),
                            }),
                            &targets,
                        );
                    }
                } else if let Some(report) = local_ready {
                    self.coordinated_drop_broadcast(DropControlMessage::Report(report), &targets);
                }
                let relay_count = relay_journal.len();
                if relay_count > 0 {
                    let budget = relay_budget.min(relay_count);
                    let start = coordinated_drop_relay_start(relay_start, relay_count);
                    for offset in 0..budget {
                        let index = (start + offset) % relay_count;
                        if let Some(message) = relay_journal.get(index).cloned() {
                            self.coordinated_drop_broadcast(message, &targets);
                        }
                    }
                    self.coordinated_drop.journal_cursor =
                        start.saturating_add(budget) % relay_count;
                }
            }
        }

        let committed_resolution = self.coordinated_drop.active.as_ref().and_then(|active| {
            (active.phase == CoordinatedDropPhase::Committed).then_some((
                active.committed_acks.len() >= active.quorum,
                active.operation,
            ))
        });
        if let Some((complete, operation)) = committed_resolution {
            if complete {
                self.coordinated_drop_close_operation(operation);
                self.coordinated_drop.active = None;
            }
            return;
        }

        let choose_cut = self
            .coordinated_drop
            .active
            .as_ref()
            .is_some_and(|attempt| {
                if attempt.cut.is_some()
                    || attempt.reports.len() < attempt.quorum
                    || attempt.effective_coordinator() != Some(attempt.local_participant)
                {
                    return false;
                }
                let missing_ok = if attempt.acting_coordinator.is_some() {
                    self.coordinated_drop_missing_witnesses_excused(attempt, |participant| {
                        !attempt.reports.contains_key(&participant)
                    })
                } else {
                    self.coordinated_drop_missing_reports_are_unresponsive(
                        &attempt.participants,
                        &attempt.reports,
                    )
                };
                attempt.reports.len() == attempt.participants.len() || missing_ok
            });
        if choose_cut {
            let cut = self.coordinated_drop.active.as_ref().and_then(|attempt| {
                attempt.reports.values().fold(None, |maximum, report| {
                    let report_high = report
                        .receipts
                        .iter()
                        .map(|receipt| receipt.contiguous_through)
                        .fold(report.exposed_confirmed, std::cmp::max);
                    Some(maximum.map_or(report_high, |current| std::cmp::max(current, report_high)))
                })
            });
            if let (Some(active), Some(cut)) = (self.coordinated_drop.active.as_mut(), cut) {
                active.cut = Some(cut);
                active.phase = CoordinatedDropPhase::Backfill;
            }
        }

        let deferred_ready_error = self.coordinated_drop.active.as_mut().and_then(|active| {
            let cut = active.cut?;
            // Only transcripts that match the established digest count toward the quorum.
            active
                .ready
                .resync_counted(cut)
                .err()
                .map(|_conflict| DropAbortReason::ConflictingHistory)
        });
        if let Some(reason) = deferred_ready_error {
            self.coordinated_drop_fail_closed(reason, true);
            return;
        }

        let (operation, targets, cut, local_participant, inventory_donor, donor, required_start) = {
            let Some(active) = self.coordinated_drop.active.as_ref() else {
                return;
            };
            let Some(cut) = active.cut else {
                return;
            };
            let required_start = match Self::coordinated_drop_required_start(active, cut) {
                Ok(start) => start,
                Err(reason) => {
                    self.coordinated_drop_fail_closed(reason, true);
                    return;
                },
            };
            let inventory_donor = required_start.and_then(|start| {
                Self::coordinated_drop_selected_donor(active, start, cut).filter(|donor| {
                    !Self::coordinated_drop_donor_unreachable(&self.player_reg, *donor)
                })
            });
            let donor = inventory_donor.or_else(|| {
                required_start.and_then(|start| {
                    self.coordinated_drop_local_can_donate(&active.targets, start, cut)
                        .then_some(active.local_participant)
                })
            });
            (
                active.operation,
                active.targets.clone(),
                cut,
                active.local_participant,
                inventory_donor,
                donor,
                required_start,
            )
        };
        if cut == Frame::new(0) {
            if let Err(reason) = self.coordinated_drop_install_pristine_stand_ins(&targets) {
                self.coordinated_drop_fail_closed(reason, true);
                return;
            }
        }
        if let (Some(_), None) = (required_start, donor) {
            // The reports show what peers retained when they took inventory. One can still receive
            // the missing inputs and announce itself, so a missing donor alone never fails the
            // attempt before its deadline (`coordinated_drop_deadline`).
            if self.coordinated_drop_local_history_complete(&targets, cut) {
                // Received chunks already completed the local history: go on to the Ready check.
            } else {
                return;
            }
        }
        if let (Some(start), Some(donor)) = (required_start, donor) {
            // Announce first, so receivers can attribute the chunks. Both are resent every poll,
            // the only reliability drop-control traffic has. A donor selected from the inventory
            // reports needs no announcement, because receivers qualify its chunks from those
            // reports.
            if donor == local_participant {
                if inventory_donor.is_none() {
                    let cut_digest = match self.coordinated_drop_cut_digest(&targets, cut) {
                        Ok(digest) => digest,
                        Err(reason) => {
                            self.coordinated_drop_fail_closed(reason, true);
                            return;
                        },
                    };
                    self.coordinated_drop_broadcast(
                        DropControlMessage::Report(DropReport {
                            operation,
                            participant: local_participant,
                            stage: DropReportStage::Donor,
                            exposed_confirmed: Frame::NULL,
                            cut: start,
                            cut_digest,
                            receipts: Vec::new(),
                        }),
                        &targets,
                    );
                }
                if let Err(reason) = self.coordinated_drop_send_backfill(start, cut) {
                    self.coordinated_drop_fail_closed(reason, true);
                    return;
                }
            }
        }
        let should_ready = self.coordinated_drop.active.as_ref().is_some_and(|active| {
            active.phase == CoordinatedDropPhase::Backfill
                && self.coordinated_drop_local_history_complete(&targets, cut)
        });
        if should_ready {
            if let Err(reason) = self.coordinated_drop_mark_ready() {
                let relay = !self.coordinated_drop_local_hold_violation();
                self.coordinated_drop_fail_closed(reason, relay);
                return;
            }
        }

        let commit_ready = self.coordinated_drop.active.as_ref().is_some_and(|active| {
            active.phase == CoordinatedDropPhase::Ready && active.ready.count() >= active.quorum
        });
        let commit = if commit_ready {
            self.coordinated_drop.active.as_ref().and_then(|active| {
                if let Some(pending) = active.pending_commit {
                    // Applied only now that this node has its own Ready at the same cut and has
                    // seen the Ready quorum.
                    return Some(pending);
                }
                let is_coordinator =
                    active.effective_coordinator() == Some(active.local_participant);
                let may_commit = if active.ready.count() == active.participants.len() {
                    true
                } else if active.acting_coordinator.is_some() {
                    self.coordinated_drop_missing_witnesses_excused(active, |participant| {
                        !active.ready.is_counted(participant)
                    })
                } else {
                    self.coordinated_drop_missing_ready_are_unresponsive(
                        &active.participants,
                        active.ready.counted(),
                    )
                };
                if !is_coordinator || !may_commit {
                    return None;
                }
                Some(DropCommit {
                    operation: active.operation,
                    cut: active.cut?,
                    cut_digest: active.ready.digest()?,
                })
            })
        } else {
            None
        };
        if let Some(commit) = commit {
            // A halted session owns no authoritative membership view, so it must not certify a
            // removal: a poisoned hot-join joiner could otherwise remove a live peer alone. The
            // halt check at the top of the next drive closes the attempt.
            if self.halt_confirmed_ceiling.is_some() {
                return;
            }
            let commit_below_hold = self.coordinated_drop_commit_below_held_at(&commit);
            if let Err(reason) = self.coordinated_drop_apply_commit(commit) {
                self.coordinated_drop_fail_closed(reason, !commit_below_hold);
            }
        }
    }

    pub(super) fn poll_coordinated_drop(&mut self) {
        let Some(received_count) = self
            .player_reg
            .remotes
            .values()
            .try_fold(0_usize, |count, endpoint| {
                count.checked_add(endpoint.received_drop_message_count())
            })
        else {
            self.coordinated_drop_fail_closed(DropAbortReason::ResourceLimit, true);
            return;
        };

        let mut received = Vec::new();
        if received_count > 0 && received.try_reserve_exact(received_count).is_err() {
            self.coordinated_drop_fail_closed(DropAbortReason::ResourceLimit, true);
            return;
        }
        for (addr, endpoint) in &mut self.player_reg.remotes {
            // Usually empty: skip the handle walk.
            if endpoint.received_drop_message_count() == 0 {
                continue;
            }
            let source = endpoint
                .handles()
                .iter()
                .filter_map(|handle| u16::try_from(handle.as_usize()).ok())
                .min();
            if let Some(source) = source {
                for message in endpoint.take_received_drop_messages() {
                    received.push((addr.clone(), source, message));
                }
            }
        }

        // A halted session admits no new work. It still hears certificates, for the cut they name
        // and for the acknowledgement that stops the survivors' retries. The drive below still runs
        // its commit retries and cleanup.
        for (_addr, source, message) in received {
            let commit = match &message {
                DropControlMessage::Commit(commit) => Some(*commit),
                _ => None,
            };
            if self.halt_confirmed_ceiling.is_some() {
                if let Some(commit) = commit {
                    self.coordinated_drop_hear_commit_while_halted(commit, source);
                }
                continue;
            }
            let result = match message {
                DropControlMessage::Prepare(prepare) => {
                    #[cfg(feature = "hot-join")]
                    self.join_on_survivor_evidence(&prepare, source);
                    self.coordinated_drop_accept_prepare(prepare, Some(source))
                },
                DropControlMessage::Report(report) => {
                    self.coordinated_drop_accept_report_from(report, Some(source))
                },
                DropControlMessage::Backfill(backfill) => {
                    self.coordinated_drop_accept_backfill(source, backfill)
                },
                DropControlMessage::Commit(commit) => {
                    self.coordinated_drop_accept_commit(commit, Some(source))
                },
                DropControlMessage::Abort(abort) => {
                    self.coordinated_drop_accept_abort(abort, Some(source));
                    Ok(())
                },
            };
            if let Err(reason) = result {
                self.coordinated_drop_fail_closed(reason, true);
                if self.halt_confirmed_ceiling.is_none() {
                    break;
                }
                // The commit that halted the session may name a cut the others apply.
                if let Some(commit) = commit {
                    self.coordinated_drop_hear_commit_while_halted(commit, source);
                }
            }
        }
        self.drive_coordinated_drop();
    }
}
