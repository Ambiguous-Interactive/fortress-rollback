//! Coordinated graceful-drop state machine for [`P2PSession`].
//!
//! Extracted from `p2p_session.rs` as a behavior-preserving module split
//! (#593). This module owns the coordinated-drop responsibility: membership
//! epochs, prepare/report/backfill/commit handling, abort fencing, and the
//! drive/poll path. It is an inherent-method module, so the public API does
//! not change.

use super::*;

impl<T: Config> P2PSession<T> {
    pub(super) fn coordinated_drop_now(&self) -> web_time::Instant {
        self.protocol_config
            .clock
            .as_ref()
            .map_or_else(web_time::Instant::now, |clock| clock())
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

    /// Certified-dropped handles in the wire form carried by a hot-join
    /// snapshot. Bounded by `num_players`.
    #[cfg(feature = "hot-join")]
    pub(super) fn certified_dropped_wire(&self) -> Vec<u16> {
        // alloc-bound: the exclusion set is bounded by `num_players`.
        self.coordinated_drop
            .certified_dropped
            .iter()
            .filter_map(|handle| u16::try_from(handle.as_usize()).ok())
            .collect()
    }

    /// Whether a wire certified-dropped handle list is bounded, sorted, and
    /// range-valid.
    #[cfg(feature = "hot-join")]
    pub(super) fn certified_dropped_list_is_valid(list: &[u16], num_players: usize) -> bool {
        list.len() <= num_players
            && list.iter().all(|handle| usize::from(*handle) < num_players)
            && list
                .windows(2)
                .all(|pair| matches!(pair, [left, right] if left < right))
    }

    /// Whether this session's coordinated-drop epoch reflects the initial
    /// hot-join snapshot's certified membership exclusions.
    ///
    /// A hot-join joiner starts with an empty `certified_dropped` set; the
    /// snapshot's list is imported only when the snapshot is applied. Until
    /// then the derived epoch can contain a slot the survivors already
    /// certified as dropped, so an operation started here sends a participant
    /// set every survivor discards and the requester fails closed at the
    /// operation deadline (issue #749). The joiner's `applied_frame` is set
    /// during the snapshot apply after the snapshot's exclusions are installed,
    /// so it is the exact gate: when it is `Some`, the epoch is canonical.
    /// Every non-joiner has no pending import.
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

    /// Whether `handle` is the hot-join joiner's coordinator endpoint (the
    /// peer that serves its initial snapshot). Such a target's automatic
    /// timeout keeps the fail-closed teardown path even when an explicit
    /// request duplicates the intent.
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

    /// Appends one removal intent to the bounded queue that
    /// [`Self::drive_coordinated_drop`] drains once no operation is open.
    ///
    /// The queue is bounded by `num_players`; a duplicate handle is idempotent.
    /// Once the hot-join epoch is canonical, an explicit intent supersedes an
    /// earlier automatic one for the same handle and an automatic
    /// retransmission never overrides it. Before the import the automatic
    /// classification is retained, an automatic timeout upgrades an
    /// already-queued explicit intent, and an explicit duplicate supersedes an
    /// automatic intent unless the target is the join coordinator (whose
    /// fail-closed path must survive until the snapshot arrives).
    pub(super) fn queue_coordinated_drop_intent(
        &mut self,
        player_handle: PlayerHandle,
        automatic: bool,
    ) -> Result<(), FortressError> {
        if self.coordinated_drop.queued.contains(&player_handle) {
            // An automatic timeout upgrades an already-queued explicit intent
            // before the snapshot import: the target is already timing out,
            // and its fail-closed path must not wait for a snapshot that may
            // never arrive. An explicit request supersedes an automatic one
            // after the import, and also before it unless the target is the
            // join coordinator: a queued coordinator-loss intent must keep its
            // automatic fail-closed path, while a non-coordinator explicit
            // request waits for the canonical epoch instead of draining a
            // stale participant set.
            if automatic && !self.coordinated_drop_epoch_is_imported() {
                self.coordinated_drop.queued_automatic.insert(player_handle);
            } else if !automatic
                && (self.coordinated_drop_epoch_is_imported()
                    || !self.coordinated_drop_handle_is_join_coordinator(player_handle))
            {
                self.coordinated_drop
                    .queued_automatic
                    .remove(&player_handle);
            }
            return Ok(());
        }
        if self.coordinated_drop.queued.len() >= self.num_players {
            return Err(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::Custom(
                    "coordinated drop intent queue reached the player bound",
                ),
            });
        }
        if automatic {
            self.coordinated_drop.queued_automatic.insert(player_handle);
        }
        self.coordinated_drop.queued.insert(player_handle);
        Ok(())
    }

    /// Whether `handle`'s queued intent must wait for the hot-join snapshot
    /// import before it may start.
    ///
    /// Only an explicit intent waits: its participant set depends on the
    /// survivors' certified exclusions, which the snapshot carries. An
    /// automatic timeout intent keeps the pre-existing drain behavior so a
    /// coordinator loss during a buffered join is never delayed behind the
    /// snapshot gate.
    pub(super) fn queued_intent_must_wait_for_snapshot(&self, handle: PlayerHandle) -> bool {
        !self.coordinated_drop.queued_automatic.contains(&handle)
            && !self.coordinated_drop_epoch_is_imported()
    }

    /// The agreed membership epoch for coordinated drops.
    ///
    /// The epoch is the configured roster reduced to one canonical voter per
    /// endpoint (the lowest local handle and the lowest handle of each remote
    /// endpoint), minus certified-dropped slots. Connectivity is deliberately
    /// **not** consulted: a merely unreachable slot keeps the denominator
    /// fixed, so two views cannot derive different quorums after a partition
    /// (issue #504). Reachability only decides whether the operation can reach
    /// quorum in time; it never changes the participant set. The certified
    /// exclusion is a shared fact: it travels in the hot-join snapshot and is
    /// cleared by the lifecycle commit on every peer. The roster and reserved
    /// flags are part of the agreed configuration on every peer. A reserved
    /// slot is omitted until the join or reactivation commit activates it;
    /// local in-flight state is never consulted, so one peer observing a
    /// serve cannot derive a different quorum from another.
    pub(super) fn coordinated_drop_membership_epoch(&self) -> Vec<u16> {
        // alloc-bound: at most one entry per configured player slot.
        let mut epoch = Vec::new();
        // One canonical local participant, matching the report identity used by
        // every drop message. A multi-handle local endpoint reports once.
        if let Some(local_participant) = self
            .player_reg
            .local_player_handles_iter()
            .filter_map(|handle| u16::try_from(handle.as_usize()).ok())
            .min()
        {
            epoch.push(local_participant);
        }
        // One representative (the lowest handle) per remote endpoint. Report
        // identities are endpoint-scoped, so counting every handle would create
        // voters that can never report and make quorum unreachable (PR #508
        // review).
        for endpoint in self.player_reg.remotes.values() {
            // A reserved slot is not a voter until the join/reactivation
            // commit activates it. This is a configuration fact on every peer,
            // not a local in-flight view: including a slot merely because one
            // peer already observed a serve would let peers derive different
            // quorums for the same operation.
            #[cfg(feature = "hot-join")]
            {
                if self.hot_join.endpoint_is_reserved(endpoint) {
                    continue;
                }
            }
            // A certified-dropped slot is not part of the era.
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

    /// Whether a report participant is a coordinator authority: the
    /// deterministic coordinator or the acting fallback.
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

    /// Whether an endpoint-timeout removal is an automatic intent. A peer
    /// Goodbye carries an explicit admission exemption and stays explicit when
    /// queued.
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

    /// Canonical participant set for dropping `targets`.
    ///
    /// This is always the agreed membership epoch minus every target handle:
    /// every endpoint computes the same set for the same epoch, independent of
    /// its local endpoint reachability and session state. The epoch is also
    /// required before the first `Running` transition, because a peer that has
    /// already reached `Running` validates a prepare against the same epoch and
    /// discards a participant set derived from the requester's reachable view.
    /// Deriving one set in every state keeps a `remove_player` request issued
    /// during ordinary initial synchronization from wedging its requester,
    /// while an operation that cannot reach the epoch's strict majority still
    /// fails closed as documented. A hot-join joiner is the exception: until
    /// its initial snapshot imports the survivors' certified exclusions the
    /// epoch is not yet canonical, so [`Self::begin_coordinated_drop_with_origin`]
    /// queues the intent instead of deriving from the incomplete epoch (issue
    /// #749).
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

    /// Returns the generation used by D14's drop certificate for one slot.
    ///
    /// A successful rejoin can include survivor-local reopen/abort retries,
    /// and those transitions legitimately advance the spectator-facing
    /// [`ConnectionStatus::epoch`] by different amounts. The prior committed
    /// drop fence is shared by every survivor, so its connected generation
    /// plus the committed drop and reactivation transitions is the canonical
    /// next membership generation. Initial slots and fresh joiners without a
    /// retained fence use the carried status epoch directly.
    pub(super) fn coordinated_drop_generation(
        status: ConnectionStatus,
        canonical: Option<u16>,
    ) -> u16 {
        canonical.unwrap_or(status.epoch)
    }

    /// Whether a prepare/commit target generation is acceptable for this
    /// session's view. A connected target may be one generation behind the
    /// coordinator's just-disconnected view: only the coordinator lost the
    /// peer, so its status epoch advanced first. The commit's disconnect
    /// application bumps this session's epoch to the target generation, while
    /// an already-disconnected or reconnected-era view must match exactly.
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
            // A reopened survivor that missed JoinCommitted is provisionally
            // in the next connected era already. A coordinated drop of that
            // live endpoint is itself valid commit evidence, so its prepare
            // must compare against the candidate reactivation generation.
            // This preserves the pre-D17 fail-closed path without consulting
            // retry-skewed spectator epochs.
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
        // A reactivated slot is live again: its real inputs from the activation
        // frame onward are a new history generation, so it no longer
        // contributes a converged freeze term to the checksum basis.
        self.checksum_basis.release(handle, activation_frame);
        // A reactivated slot is live again: discard any stale automatic-timeout
        // intent queued for its previous generation.
        self.coordinated_drop.queued.remove(&handle);
        self.coordinated_drop.queued_automatic.remove(&handle);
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
        // A committed drop for the slot supersedes ANY in-flight reactivation
        // for it. Closing only a REOPENED attempt left a not-yet-reopened
        // pending alive: its shield permanently exempts the slot from the
        // disconnect-convergence fold and reopened attempts are never
        // superseded, so the next removal's `ReactivateSlot` was rejected
        // forever and the periodic-hot-join soak wedged after ~35 cycles.
        // The drop is authoritative, so close the attempt as ABORTED (restore
        // the pre-reopen freeze); the drop's own freeze/disconnect follows in
        // this same apply.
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
            // A reopen the drop can prove was heard is closed as the committed
            // reactivation it is (the pre-existing D17 behavior); an attempt
            // that never reopened carries no commit evidence and never changed
            // the slot's frozen state, so clearing it must not restore (and
            // re-freeze) the queue the drop is about to freeze at its own cut.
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

    /// Whether every participant missing from `have` is either the
    /// deterministic coordinator replaced by an acting coordinator or a
    /// participant whose endpoint is already unresponsive.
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

    /// Records that the deterministic coordinator was heard for `operation`.
    /// A report can arrive before its prepare; the timestamp then suppresses a
    /// fallback takeover only until the coordinator has been silent for the
    /// full grace. A retransmission refreshes the timestamp, so an alive
    /// coordinator always keeps priority.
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

    /// Most recent coordinator message for `operation`, if the bounded journal
    /// still retains it. Live attempts and candidates also carry their own
    /// timestamp so eviction from this journal can never be mistaken for
    /// silence.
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

    /// Retains a non-coordinator prepare for the failover silence window. Only
    /// the lowest-sorting operation is kept, and the first-seen time is never
    /// reset, so a retransmission cannot indefinitely postpone the fallback.
    pub(super) fn coordinated_drop_note_fallback_prepare(&mut self, prepare: DropPrepare) {
        if self.coordinated_drop.active.is_some() {
            return;
        }
        let now = self.coordinated_drop_now();
        let coordinator_heard_at = self.coordinated_drop_last_coordinator_heard(prepare.operation);
        if let Some(existing) = self.coordinated_drop.fallback_prepare.as_mut() {
            // Equal operations also return here: a retransmission must keep the
            // original first-seen deadline.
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

    /// Identity shared by every artifact of one operation, independent of its
    /// sequence. Used by the terminal-history and closed-cut watermarks.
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

    /// Whether this endpoint has ever seen `operation` (active, deferred,
    /// rejected, or closed). An unseen committed operation identifying this
    /// endpoint is either its own removal certificate or an omission verdict;
    /// a seen one is a concurrent participant role governed by the ordering
    /// rules.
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

    /// Whether `operation` exactly matches a retained terminal identity on any
    /// of its targets.
    ///
    /// Exact matching (including sequence and coordinator generation) is
    /// required: a lower sequence can still be a live higher-priority attempt,
    /// and a rejoined coordinator starts a new generation that must not be
    /// suppressed by its predecessor's history.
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

    /// Records a terminal operation's exact identity for every target handle.
    ///
    /// Each handle retains the most recent `2 * num_players` exact identities,
    /// so the total is bounded by the roster squared. Exact matching keeps a
    /// lower live sequence and a new coordinator generation admissible.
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
            // alloc-bound: every valid handle keeps at most
            // `2 * num_players` identities, and there are at most
            // `num_players` handles.
            history.push_back(TerminalTargetWatermark {
                target_set_digest: operation.target_set_digest,
                participant_set_digest: operation.participant_set_digest,
                coordinator_generation: operation.coordinator_generation,
                generation: target.generation,
                sequence: operation.sequence,
                terminal_epoch: operation.terminal_epoch,
            });
            // Bounded by policy: a replay older than this window needs a
            // protocol-level terminal epoch (#516). Exact matching above keeps
            // a different live sequence admissible.
            let bound = self.num_players.saturating_mul(2).max(1);
            while history.len() > bound {
                history.pop_front();
            }
        }
    }

    /// Whether a stored epoch entry still names the current canonical handle set
    /// of one remote endpoint.
    ///
    /// A removed endpoint, a partial-roster era, or a stale handle subset can
    /// never pass the current prepare validation again, so its epoch entry is
    /// safe to reclaim. The comparison is handle-only because target-generation
    /// changes carry the epoch forward for the same handle set.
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

    /// The next acceptable terminal epoch for one authority generation and
    /// target set.
    ///
    /// Returns zero when this endpoint has no epoch state for the exact
    /// authority generation: a fresh coordinator generation, a new coordinator
    /// after a removal, or a first operation in the era. A different
    /// generation is a different epoch space, not a lower value for this one.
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

    /// Whether this endpoint has ever recorded an epoch in the exact authority
    /// generation's space.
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

    /// Records that an authority epoch was consumed by an admitted operation.
    ///
    /// Epoch spaces are keyed by the exact `(target handles, coordinator,
    /// coordinator generation)`, so a current-era entry and the next-era entry
    /// observed during a rejoin window cannot swallow each other. The same
    /// space only advances `next`, and the target generations are refreshed so
    /// a reactivated slot carries the epoch forward. Fails with
    /// [`DropAbortReason::ResourceLimit`] on epoch exhaustion or when the
    /// bounded entry set cannot grow: refusing the operation is safer than
    /// reusing an epoch.
    pub(super) fn coordinated_drop_record_epoch(
        &mut self,
        operation: DropOperationId,
        targets: &[DropTarget],
        next: u32,
    ) -> Result<(), DropAbortReason> {
        // alloc-bound: the copied target list is bounded by `num_players`, and
        // the entry table holds at most two generations per canonical target
        // handle set, which is itself bounded by the roster.
        let mut copied = Vec::new();
        copied
            .try_reserve_exact(targets.len())
            .map_err(|_err| DropAbortReason::ResourceLimit)?;
        copied.extend_from_slice(targets);
        // A delayed artifact from a generation this endpoint has moved past
        // must not create a new epoch space. The coordinator may be one
        // generation ahead (it observed its own rejoin first), so both the
        // local and local+1 generations remain acceptable.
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

    /// Whether a validated prepare may proceed past the terminal-epoch gate.
    ///
    /// The authority requires its exact next epoch and answers a stale or
    /// future proposal with a `Superseded` abort carrying that next epoch. A
    /// participant accepts any authority epoch at or above its next and
    /// silently discards an older one as a terminal replay.
    ///
    /// A fresh acting fallback has one exception: it may have hot-joined after
    /// the coordinator's earlier operations, so it has no local state for that
    /// generation. The retained candidate is the only epoch evidence it has.
    /// Adopt a bounded first epoch rather than rejecting a legitimate retry
    /// forever; a value above
    /// [`crate::sessions::terminal_epoch::MAX_ADOPTED_EPOCH`] is still a
    /// hostile future proposal.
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

    /// Records a terminal coordinated-drop operation so replayed control
    /// messages for it are ignored. The history is bounded to one entry per
    /// player: the supersede/abort paths are peer-driven and may run every
    /// poll, so an untrimmed deque would grow without bound.
    pub(super) fn coordinated_drop_close_operation(&mut self, operation: DropOperationId) {
        self.coordinated_drop.closed.push_back(operation);
        while self.coordinated_drop.closed.len() > self.num_players {
            self.coordinated_drop.closed.pop_front();
        }
    }

    /// Records a prepare that lost against the active operation so later
    /// retransmissions (reports or repeated prepares) keep receiving a
    /// `Superseded` abort. Bounded to one entry per player.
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
        // Build the replacement payload first, then trim immediately before
        // insertion. A failed allocation must not evict a journal entry whose
        // replacement cannot be recorded.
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

    /// Broadcasts a prepare to the operation's participants. The coordinator
    /// admits it; every other participant instead forwards it to the
    /// coordinator without admitting it locally. Broadcasting preserves
    /// reachability through a relay when the requester's direct link to the
    /// coordinator is down, while admission stays restricted to the
    /// deterministic coordinator so a participant's retransmissions cannot open
    /// a conflicting attempt. Non-participants are never sent a prepare: their
    /// exact-membership validation would otherwise fail closed on a legitimate
    /// asymmetric-timeout view.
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

    /// Forwards one prepare to a designated participant without admitting it
    /// locally. A participant that cannot admit an operation may still relay a
    /// peer's request to the deterministic coordinator or the failover
    /// candidate, so a lost direct link does not stall the removal while a
    /// relay path exists.
    pub(super) fn coordinated_drop_send_prepare_direct(
        &mut self,
        prepare: DropPrepare,
        participant: u16,
    ) {
        self.coordinated_drop_send_control_to(participant, DropControlMessage::Prepare(prepare));
    }

    /// Sends one drop-control message directly to a designated participant.
    /// Used only for relay paths; admission and validation stay at the
    /// coordinator.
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

    /// Answers a retransmission for a rejected operation with another
    /// `Superseded` abort, using the target set captured at rejection time.
    /// Returns `true` when the message was for a rejected operation.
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

    /// Commit-only fan-out that ALSO reaches the target endpoint. A target
    /// process that is still alive (concurrent removals, a healed partition, or
    /// a removal initiated by its peers) must learn that the majority froze its
    /// inputs; otherwise it keeps Running on a history the survivors dropped.
    /// A target without a matching active attempt fails closed on receipt.
    pub(super) fn coordinated_drop_broadcast_commit(&mut self, message: DropControlMessage) {
        for endpoint in self.player_reg.remotes.values_mut() {
            if endpoint.is_running() {
                endpoint.send_drop_control_message(message.clone());
            }
        }
    }

    /// Retransmits a committed certificate to target endpoints that have not
    /// acknowledged it yet.
    ///
    /// Runs every poll while at least one retirement is pending. The retry
    /// window bounds the work; an acknowledgement only ends the retransmission,
    /// it never extends any survivor's confirmed frontier or keeps the target
    /// in the participant set (both already happened at commit time).
    ///
    /// Retransmissions go DIRECTLY through the socket with the connection id
    /// learned before the endpoint was disconnected, and only while the endpoint
    /// remains in that departed generation's `Disconnected` shutdown window.
    /// A hot-join rearm replaces the endpoint with a fresh generation whose
    /// handshake has not learned a connection id yet, so the retry stops as soon
    /// as the endpoint leaves `Disconnected`; otherwise the replacement could
    /// accept the departed generation's certificate and fail the new session
    /// closed. The window is bounded by the target's acknowledgement, the retry
    /// deadline, and the endpoint's shutdown transition.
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
            // Retransmit only while the endpoint is in the departed
            // generation's `Disconnected` shutdown window. A hot-join rearm
            // rebuilds the endpoint immediately, and a replacement generation
            // accepts the old connection id while its handshake is unlearned;
            // sending the departed certificate to it would fail the new session
            // closed. A shut-down or missing endpoint has nothing to deliver to.
            // One delivery per addressed endpoint is enough for a multi-handle
            // target.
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

    /// Records a target's acknowledgement of its own committed certificate.
    ///
    /// Acknowledgements are advisory: they only stop retransmission. A
    /// misattributed or stale ack can shorten delivery of the certificate but
    /// cannot change any membership, cut, or confirmed-frontier state.
    pub(super) fn coordinated_drop_accept_target_ack(
        &mut self,
        report: &DropReport,
        source: Option<u16>,
    ) -> bool {
        if report.stage != DropReportStage::TargetAck {
            return false;
        }
        // Only the removed endpoint's own endpoint may clear its fence. An
        // unattributed (test-internal) copy or a different endpoint claiming the
        // handle is advisory only and changes no retry state.
        let Some(source) = source else {
            return false;
        };
        if source != report.participant {
            return false;
        }
        // A multi-handle endpoint acknowledges with its SMALLEST local handle,
        // which need not be the removed handle the fence is keyed by. Attribute
        // the ack by the sender's endpoint address instead: every fence at that
        // address with the acknowledged commit belongs to the same departing
        // process, so one ack clears them all.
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
            // No fence for this endpoint and commit exists: a stale or
            // misattributed ack is consumed without changing retry state.
            return false;
        }
        for entry in self.coordinated_drop.retiring.values_mut() {
            if matches(entry) {
                entry.acked = true;
            }
        }
        true
    }

    /// Acknowledges a committed certificate for an operation this endpoint never
    /// opened, which is how a live removed target learns it left the match.
    ///
    /// The report is sent from the endpoint's own smallest local handle. The
    /// survivor only needs one handle of the removed endpoint to attribute the
    /// ack; every handle in that target set belongs to the same departing
    /// process.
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
            // Before the first gameplay input, `confirmed_frame()` exposes the
            // documented frame-0 fallback and every peer's canonical target
            // value is `Input::default()`. Materialize that one value so the
            // same transactional cut path handles a pristine removal; this is
            // not fabricated mid-session history.
            if range.is_none() && exposed_confirmed == Frame::new(0) {
                self.sync_layer
                    .install_missing_backfill(
                        handle,
                        &[PlayerInput::new(Frame::new(0), T::Input::default())],
                    )
                    .map_err(|_error| FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::Custom(
                            "coordinated drop could not materialize pristine frame zero",
                        ),
                    })?;
                range = self
                    .sync_layer
                    .retained_input_range(handle)
                    .map_err(|_error| FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::Custom(
                            "coordinated drop could not re-read pristine history",
                        ),
                    })?;
            }
            let (available_from, contiguous_through) = range
                .map_or((Frame::NULL, Frame::NULL), |retained| {
                    (retained.first, retained.last)
                });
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

    /// Whether another live endpoint can independently witness an automatic
    /// graceful-drop certificate for `target_addr`.
    ///
    /// Explicit application removal admits the operation with the agreed
    /// membership epoch's participant set (targets excluded), so a two-player
    /// session still has a one-member survivor certificate while a larger
    /// session's isolated minority fails closed instead of certifying a
    /// split-view cut. An automatic timeout additionally requires another live
    /// witness: without one, isolated endpoints could each certify a different
    /// successor history.
    pub(super) fn coordinated_drop_has_independent_witness(
        &self,
        target_addr: &T::Address,
    ) -> bool {
        self.player_reg
            .remotes
            .iter()
            .any(|(addr, endpoint)| addr != target_addr && endpoint.is_running())
    }

    /// Whether the locally reachable player handles form a strict majority of
    /// the current membership epoch.
    ///
    /// An automatic timeout may only start a graceful-drop certificate when
    /// this holds. A witness alone is not sufficient: in a symmetric partition
    /// both components have a witness, and each one could certify the other as
    /// dropped, then continue on its own divergent confirmed history after the
    /// link heals. Requiring a strict majority of the agreed epoch means at
    /// most one component can produce a certificate.
    ///
    /// The epoch is every player slot that has not been certified dropped and
    /// was not born disconnected (a reserved hot-join slot). A slot stays in
    /// the epoch while its status is connected even if its endpoint currently
    /// looks silent, so a partitioned peer keeps the denominator fixed for
    /// both sides. Reachable survivors are the local handles plus remote
    /// handles whose endpoint is currently `Running` and has not already
    /// emitted its silence-timeout verdict. A timed-out endpoint may later
    /// deliver `NetworkResumed`, but it could not have answered the
    /// certificate that is being judged now, so it must not count as a
    /// witness.
    pub(super) fn automatic_drop_survivor_quorum_met(&self, target: PlayerHandle) -> bool {
        if u16::try_from(target.as_usize()).is_err() {
            return false;
        }
        // A remote endpoint can own several handles. The target endpoint's
        // canonical voter may be a different handle than the target itself, so
        // exclude the whole target address, not just the timed-out handle.
        let target_addr = match self.player_reg.handles.get(&target) {
            Some(PlayerType::Remote(addr)) => Some(addr),
            Some(PlayerType::Local) | Some(PlayerType::Spectator(_)) | None => None,
        };
        // The target stays in the denominator: a symmetric 2/2 split must not
        // become "2 of 3" and certify itself. Only a component holding a strict
        // majority of the whole agreed membership may start an automatic drop.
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

    /// Strict-majority threshold over the shared participant set. At least one
    /// participant, and strictly more than half, so two disjoint certificates
    /// for the same operation can never both complete.
    pub(super) fn coordinated_drop_quorum(participants_len: usize) -> usize {
        participants_len / 2 + 1
    }

    /// The deterministic cut authority: the lowest participant handle. The
    /// exact shared participant set is reconstructed identically by every
    /// preparer, so every participant agrees on this handle without extra wire
    /// state. If the coordinator is unreachable the operation fails closed.
    pub(super) fn coordinated_drop_coordinator(participants: &[u16]) -> Option<u16> {
        participants.first().copied()
    }

    /// Whether this session has locally concluded that `participant` cannot
    /// witness the certificate: its endpoint is pruned or it has emitted its
    /// silence-timeout verdict. The coordinator may omit only such
    /// participants from a bare-quorum decision; a reachable-but-slow peer is
    /// still awaited on the ordinary path.
    pub(super) fn coordinated_drop_participant_unresponsive(
        player_reg: &PlayerRegistry<T>,
        participant: u16,
    ) -> bool {
        let handle = PlayerHandle::new(usize::from(participant));
        if player_reg.is_local_player(handle) {
            return false;
        }
        match player_reg.handles.get(&handle) {
            Some(PlayerType::Remote(addr)) => player_reg.remotes.get(addr).is_none_or(|endpoint| {
                !endpoint.is_running() || endpoint.has_reported_disconnect()
            }),
            _ => true,
        }
    }

    /// Whether every participant missing from `have` is locally unresponsive,
    /// so the coordinator may pick a cut / a node may commit on a bare quorum.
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

    /// Starts a coordinated drop and records whether it came from the
    /// automatic timeout path.
    pub(super) fn begin_coordinated_drop_with_origin(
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

        // A hot-join joiner's epoch is not canonical until its initial snapshot
        // imports the survivors' certified-dropped slots. Queue an explicit
        // intent after validating the target; the import releases it and the
        // next drive derives the survivors' exact participant set from the
        // imported epoch (issue #749). An automatic timeout keeps its existing
        // fail-closed path: a buffered coordinator-loss teardown must not be
        // delayed by a queued removal.
        if !automatic && !self.coordinated_drop_epoch_is_imported() {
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

        let coordinator =
            participants
                .first()
                .copied()
                .ok_or(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::Custom("coordinated drop participant set is empty"),
                })?;
        // Every survivor independently derives the same logical sequencer and
        // generation-local sequence for a FIRST attempt. Therefore simultaneous
        // user requests for the same endpoint coalesce into one operation
        // instead of racing two certificates; a sole non-sequencer caller may
        // still submit it. A retry deliberately advances past this session's
        // closed history below, so a retry racing a concurrent first attempt is
        // ordered by the operation comparator.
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
        // A retry of the same target after an abort/supersede re-derives the
        // generation-local sequence, i.e. the identity of the CLOSED attempt.
        // Peers ignore a closed identity's `Prepare`, and a stale artifact from
        // the old attempt (a `Superseded` abort, an old inventory report) would
        // otherwise be indistinguishable from the retry's. Advance the
        // coordinator-local sequence past every recently closed identity so the
        // retry opens a genuinely fresh attempt. The per-target terminal
        // watermark also covers identities that have already left the bounded
        // `closed` journal (issue #512).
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
            // The local endpoint is the authority: proposing is admitting, so
            // the epoch is consumed here. A non-authority requester consumes
            // its epoch only when it admits the authority's prepare, which
            // also keeps a delayed duplicate of that prepare acceptable.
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
        let held_at = self.confirmed_frame();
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
        // A repeated local request for the same operation must not restart its
        // failover grace: the prepare may have been seen before this session
        // opened its own attempt, and a valid takeover cut may already be in
        // flight.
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
        // A two-endpoint session has a one-member survivor certificate and no
        // network round-trip to wait for. Drive that fast path immediately;
        // larger meshes remain asynchronous until their reports arrive.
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
    /// A syntactically valid but stale or conflicting artifact is a peer-scoped
    /// problem. Safety never depends on accepting it: the strict-majority ready
    /// quorum and the shared participant set decide the certificate, so a bad
    /// message can only decline to contribute. Failing the whole session closed
    /// on it would let one faulty or hostile peer halt a live match (issue
    /// #505); only local invariant or allocation failures, or a cut/digest
    /// conflict from the deterministic coordinator or acting fallback, take
    /// that path.
    pub(super) fn coordinated_drop_discard_artifact(artifact: &str, reason: DropAbortReason) {
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::NetworkProtocol,
            "Discarding peer-controlled coordinated-drop {} artifact: {:?}; the session keeps its local state",
            artifact,
            reason
        );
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

    /// Whether a deferred prepare still names exactly the current survivor set.
    ///
    /// A serialized earlier commit can remove one of the peers named by a
    /// prepare that was received while that commit was still closing. Such a
    /// prepare belongs to the old membership era and must be re-derived rather
    /// than allowed to time out waiting for a participant that is now fenced.
    pub(super) fn coordinated_drop_prepare_matches_current_membership(
        &self,
        prepare: &DropPrepare,
    ) -> bool {
        let Some(first_target) = prepare.targets.first() else {
            return false;
        };
        let target_handle = PlayerHandle::new(usize::from(first_target.handle));
        let Some(PlayerType::Remote(target_addr)) = self.player_reg.handles.get(&target_handle)
        else {
            return false;
        };
        if prepare.targets.iter().any(|target| {
            !matches!(
                self.player_reg
                    .handles
                    .get(&PlayerHandle::new(usize::from(target.handle))),
                Some(PlayerType::Remote(addr)) if addr == target_addr
            )
        }) {
            return false;
        }
        // The target set is canonical: every remote handle of the target
        // endpoint. A subset would create a second sequence space for one
        // handle, and `begin_coordinated_drop` never produces one.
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
        if prepare.targets.len() != canonical_targets {
            return false;
        }
        // The participant set is the agreed membership epoch minus the target
        // handles. It deliberately ignores which endpoints look reachable right
        // now: a split view must not shrink the quorum denominator (issue #504).
        self.coordinated_drop_participants(&prepare.targets) == prepare.participants
    }

    pub(super) fn coordinated_drop_validate_prepare(&self, prepare: &DropPrepare) -> bool {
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
        // The operation's coordinator identity is the canonical first
        // participant. A forged handle must not open a second authority for the
        // same participant set.
        if prepare.participants.first().copied() != Some(prepare.operation.coordinator) {
            return false;
        }
        // A prepare is a survivor-quorum certificate. Accepting a participant
        // list that omits (or invents) a currently running survivor would let a
        // single peer mint a certificate for an uninvolved third slot, and
        // would also accept stale-era prepares after membership changed.
        if !self.coordinated_drop_prepare_matches_current_membership(prepare) {
            return false;
        }
        // The coordinator generation is part of the authority identity. A
        // prepare from a coordinator generation this endpoint has moved past is
        // a stale replay (for example, an operation from before the
        // coordinator's rejoin) and must not reopen an attempt. A generation one
        // ahead is still acceptable: the coordinator may have observed its own
        // rejoin first.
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
    /// `acting` is set only by [`Self::drive_coordinator_fallback`] after the
    /// deterministic coordinator has been silent for the failover grace. It
    /// must name the deterministic lowest remaining participant and the sender
    /// must be that participant's forwarded prepare.
    pub(super) fn coordinated_drop_accept_prepare_with_act(
        &mut self,
        prepare: DropPrepare,
        source: Option<u16>,
        acting: Option<u16>,
    ) -> Result<(), DropAbortReason> {
        // The rejection journal must be consulted before the terminal-history
        // check: an operation that was superseded during Inventory lives in
        // BOTH collections, and only the journal can answer a retransmitted
        // prepare with another abort after the first one is lost. Closed
        // operations without a journal entry still fall through as no-ops.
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
        // The per-operation journal is bounded; the per-target history
        // outlives it so an exact replay of an evicted aborted or superseded
        // operation cannot reopen an Inventory attempt (issue #512). A
        // different (including lower) sequence is left to the comparator.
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
            // The identity match is not a target-set match: a peer can copy the
            // active operation and name a subset. Reject the mismatch so it
            // cannot fence a different handle set.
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
            // Consume the epoch only with authority evidence. A matching echo
            // from another participant must not advance a speculative
            // requester's epoch before the authority admits it. The authority's
            // own attempt already consumed it at admission/promotion, so only a
            // coordinator-sourced retransmission adds evidence here.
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
            // A peer-scoped artifact: a stale membership view, target
            // generation, or participant digest. Ignoring it can only stop
            // this endpoint from participating; it cannot fork history, and a
            // single faulty peer must not be able to halt the session (issue
            // #505).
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
        // Only the deterministic coordinator admits an operation. Non-target
        // participants ignore a prepare that did not come from that coordinator
        // so a requester's retransmissions cannot open a second, conflicting
        // attempt before the coordinator has ordered it. Without this, lossy
        // delivery lets disjoint removals win on different subsets and a
        // superseded attempt can reach `Ready` before its abort arrives.
        let Some(coordinator) = Self::coordinated_drop_coordinator(&prepare.participants) else {
            Self::coordinated_drop_discard_artifact("prepare", DropAbortReason::GenerationChanged);
            return Ok(());
        };
        if let Some(acting) = acting {
            // The fallback is deterministic and may only replace the
            // deterministic coordinator; it never grants a participant
            // authority above the coordinator it replaces, and the real
            // coordinator never yields to it.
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
            // Retain the prepare for the failover silence window. The requester
            // or a relay may have sent it; the acting authority is the
            // deterministic fallback, not the sender. A later coordinator
            // message restarts the window; retransmissions keep the same
            // first-seen deadline.
            if source.is_some_and(|source| prepare.participants.contains(&source)) {
                self.coordinated_drop_note_fallback_prepare(prepare.clone());
            }
            // This participant cannot admit the operation, but it can relay it
            // to the coordinator. Forwarding preserves reachability through a
            // relay when the requester's direct link to the coordinator is
            // down. Also forward to the deterministic fallback candidate so its
            // silence timer starts with the first copy rather than at the
            // takeover deadline: a broken requester-to-fallback link must not
            // shorten the already-bounded failover window. Admission stays
            // restricted to the authority that owns the cut, so a relay cannot
            // open a conflicting attempt.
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
            // The preceding arm is the negation of this one: the prepare is
            // either coordinator-sourced or this endpoint is the coordinator.
            self.coordinated_drop.fallback_prepare = None;
        }

        // The authority admits only its current terminal epoch for this target
        // set. A proposal from a peer that missed a terminal close is rejected
        // with the authority's next epoch, so the requester can advance and
        // retry; a requester's stale operation can never reopen an attempt.
        // A participant follows the authority: a prepare below its next epoch
        // is a terminal replay and is discarded even after the bounded exact
        // history evicted it (issue #516). Retransmissions of the active
        // identity returned above, before the gate.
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
                        return Err(DropAbortReason::ResourceLimit);
                    }
                    self.coordinated_drop
                        .deferred_prepares
                        .push_back(DeferredDropPrepare { prepare, source });
                }
                return Ok(());
            }
            // A newer authority epoch proves the active operation is terminal:
            // the authority consumes an epoch only when it admits an operation,
            // and it serializes one active operation at a time. The prepare
            // already passed the epoch gate, so a higher epoch is authoritative
            // even when the identity ordering would prefer the local attempt.
            // Only a prepare from the authority qualifies; a peer proposal at
            // the authority names the next epoch speculatively and must not
            // replace a non-inventory attempt.
            let authority_source = source == Some(prepare.operation.coordinator)
                || acting.is_some_and(|acting| source == Some(acting));
            // Epochs are scoped to the authority and target handle set. A
            // prepare for a different target set (or a different coordinator
            // era) cannot use its epoch to win this conflict; leave that to the
            // identity comparator. Compare handles, not the digest: the digest
            // also covers the target generation, while the epoch carries across
            // a reactivation era.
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
                // The proposal was never admitted, so the abort carries the
                // authority's CURRENT next epoch for its target set, not the
                // proposal's epoch plus one. Advancing past a proposal that
                // never consumed an epoch would fence the authority's own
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
                // A peer proposal cannot replace an attempt that already left
                // inventory; it is a peer artifact and the requester can retry
                // after the active attempt resolves. Failing the session closed
                // here would let one peer halt a mid-backfill removal (issue
                // #505).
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
            if let Some(target) = superseded.targets.first() {
                self.coordinated_drop
                    .queued
                    .insert(PlayerHandle::new(usize::from(target.handle)));
            }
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

        // Consume the authority epoch before any attempt state is installed, so
        // a failed allocation leaves no half-open operation with an unconsumed
        // epoch.
        self.coordinated_drop_record_epoch(
            prepare.operation,
            &prepare.targets,
            prepare
                .operation
                .terminal_epoch
                .checked_add(1)
                .ok_or(DropAbortReason::ResourceLimit)?,
        )?;

        let held_at = self.confirmed_frame();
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
        // EVERY target acknowledgement is advisory and consumed before any
        // operation journal. An ack for a committed removal must always clear
        // its retry fence, even when the operation also lingers in the
        // rejected-operation journal; an omitted peer that synchronized after
        // the attempt opened receives the commit, fails closed, and
        // acknowledges, so it is neither a participant nor a target of this
        // operation and must never reach participant validation or change
        // survivor state.
        if report.stage == DropReportStage::TargetAck {
            let _ = self.coordinated_drop_accept_target_ack(&report, source);
            return Ok(());
        }
        if self.coordinated_drop_reject_retransmission(report.operation) {
            return Ok(());
        }
        if source == Some(report.operation.coordinator) {
            self.coordinated_drop_record_coordinator_heard(report.operation);
            // A report for a different operation proves the coordinator is
            // alive but says nothing about this operation's failover grace.
            // Only clear/suppress the matching candidate.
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
        // A participant that missed the initial commit burst keeps
        // retransmitting its Ready report. Every survivor may already have
        // closed the operation once quorum acknowledged, so answer that retry
        // with the retained certificate even while a later operation is active,
        // without disturbing that later operation. A Ready report names the
        // exact certified cut/digest, so only the matching certificate is
        // replayed. Delivery is direct to the retrying endpoint: broadcasting
        // an old certificate could reach a replacement generation that never
        // observed the operation. A report for the currently active operation
        // keeps the ordinary in-attempt handling below.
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
                // Coordinator cut announcement: an Inventory-shaped report
                // with a valid cut and no receipts/digest. It is sent BEFORE
                // the coordinator can emit Ready, because it may first need a
                // donor backfill; without this announcement non-coordinators
                // would not know which cut to backfill toward (deadlock).
                let coordinator_cut_announcement = report.cut.is_valid()
                    && report.cut_digest == 0
                    && report.receipts.is_empty()
                    && report.exposed_confirmed.is_null();
                if coordinator_cut_announcement {
                    let effective = active.effective_coordinator();
                    // A conflicting cut from either coordinator authority is a
                    // genuine conflict, even when the other authority currently
                    // owns the locked cut. Check it before any discard branch.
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
                        // A commit can overtake the cut announcement and stage
                        // the certified cut before the fallback announces it.
                        // Matching that already-staged cut is not a competing
                        // cut; adopt the fallback role so the late announcement
                        // is accepted instead of failing the session closed.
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
                        // A real coordinator that comes back with a different
                        // cut still fails closed: the two cuts can never both
                        // be canonical. Any other participant is a peer
                        // artifact and is discarded.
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
                    // Relay the cut announcement so a participant without a
                    // direct link from the coordinator can still learn the cut
                    // and supply backfill. The original coordinator identity is
                    // preserved. Only the first transition re-broadcasts a
                    // relayed announcement; a direct coordinator retransmission
                    // is forwarded again so fresh retries can still reach nodes
                    // that missed earlier relays. Nodes that already hold the
                    // cut never re-relay a relay, which bounds propagation to
                    // one extra hop per announcement.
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
                                let exposed_beyond_receipt =
                                    report.exposed_confirmed > receipt.contiguous_through;
                                receipt.target != target.handle
                                    || !receipt.contiguous_through.is_valid()
                                    || !receipt.available_from.is_valid()
                                    || receipt.available_from > receipt.contiguous_through
                                    || exposed_beyond_receipt
                            })
                    {
                        Self::coordinated_drop_discard_artifact(
                            "report",
                            DropAbortReason::MissingHistory,
                        );
                        return Ok(());
                    }
                    if let Some(cut) = active.cut {
                        // A participant that admitted the prepare after the
                        // coordinator locked the cut can expose a confirmed
                        // high-water above it. Admitting that inventory would
                        // certify a cut that rewinds the participant's own
                        // confirmed history; the report is peer-scoped, so
                        // discard it instead of halting a healthy session
                        // (issue #542). The participant itself refuses the
                        // matching Ready/Commit in `mark_ready`/`apply_commit`
                        // and stays fail-closed.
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
                // Only the effective coordinator may originate the cut. Other
                // participants wait for that Ready and then verify it, so two
                // nodes can never lock different cuts for one operation.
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
                    // The effective coordinator originated this Ready, so its
                    // digest is authoritative. It also promotes any matching
                    // provisional participant transcript.
                    active
                        .ready
                        .admit(report.participant, report.cut, report.cut_digest, true)
                        .map_err(|_error| DropAbortReason::ConflictingHistory)?;
                    // Re-enter Backfill so this node verifies/backfills its own
                    // history and emits Ready at the coordinator's cut.
                    active.phase = CoordinatedDropPhase::Backfill;
                    relay = true;
                } else {
                    let conflicting_authority = Self::report_has_authority(
                        report.participant,
                        &active.participants,
                        active.acting_coordinator,
                    );
                    if active.cut != Some(report.cut) {
                        // The deterministic coordinator or the acting
                        // fallback disagreeing with the locked certificate is
                        // a genuine cut conflict; a stray participant's claim
                        // is a peer artifact.
                        if !conflicting_authority {
                            Self::coordinated_drop_discard_artifact(
                                "report",
                                DropAbortReason::ConflictingHistory,
                            );
                            return Ok(());
                        }
                        return Err(DropAbortReason::ConflictingHistory);
                    }
                    // Agreement on the selected frame alone does not establish
                    // agreement on the history at that frame. The transcript
                    // typestate keeps a non-authority report provisional until
                    // an authority or local verification locks the digest.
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
                // Advisory removed-target acknowledgement. The retry fence (if
                // any) was already handled above; a late or duplicate ack never
                // changes survivor state.
                return Ok(());
            },
            DropReportStage::Donor => {
                // Current-history donor announcement. `cut` is the earliest
                // frame the donor can serve; the operation's agreed cut is the
                // range end. The announcement is only attributable once the cut
                // is known; the donor retransmits every poll, so an early copy
                // is dropped rather than failed.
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
                        // One participant can only change the start of its
                        // announced range; a changed digest is real
                        // equivocation.
                        if report.cut_digest != existing.cut_digest {
                            Self::coordinated_drop_discard_artifact(
                                "report",
                                DropAbortReason::ConflictingHistory,
                            );
                            return Ok(());
                        }
                        if report.cut < existing.start_frame {
                            // A delayed inventory report lowered the required
                            // start. The earliest range wins regardless of
                            // delivery order: replace it and reset the
                            // not-yet-installed grid. A newly accepted
                            // extension is forwarded exactly once per node,
                            // regardless of how it arrived: a receiver that
                            // learned start 8 through a relay must be able to
                            // propagate start 5 further.
                            active
                                .donor_announcements
                                .insert(report.participant, announcement);
                            reset_backfill_grid(active);
                            relay = true;
                        } else if report.cut == existing.start_frame {
                            // Same start: keep the first copy. A DIRECT donor
                            // retransmission is forwarded again so a lost
                            // relayed copy can be repaired; a duplicate that
                            // itself arrived through a relay is not re-relayed,
                            // which bounds propagation.
                            relay = source == Some(report.participant);
                        }
                        // A delayed narrower (later-start) copy is ignored.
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
                        // BTreeMap iterates in ascending handle order, so the
                        // first key is the deterministic donor choice. Reset
                        // the not-yet-installed grid whenever a newly accepted
                        // announcement becomes that choice.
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

    pub(super) fn coordinated_drop_selected_donor(
        active: &CoordinatedDropAttempt<T::Address>,
        start: Frame,
        cut: Frame,
    ) -> Option<u16> {
        active.participants.iter().copied().find(|participant| {
            active.reports.get(participant).is_some_and(|report| {
                active.targets.iter().all(|target| {
                    report
                        .receipts
                        .iter()
                        .find(|receipt| receipt.target == target.handle)
                        .is_some_and(|receipt| {
                            receipt.available_from <= start && receipt.contiguous_through >= cut
                        })
                })
            })
        })
    }

    /// Whether this participant's CURRENT retained history can serve the
    /// backfill range. Inventory reports are start-of-attempt snapshots, so a
    /// fast participant can satisfy the full range after reporting even though
    /// no report advertises it. The cut is the maximum reported target receipt
    /// (possibly raised to an exposed-confirmed high-water), which can therefore
    /// exceed every snapshot; treating that transient state as "no donor" turned
    /// a recoverable certificate into a permanent MissingHistory fail-closed.
    pub(super) fn coordinated_drop_local_can_donate(
        &self,
        targets: &[DropTarget],
        start: Frame,
        cut: Frame,
    ) -> bool {
        targets.iter().all(|target| {
            let handle = PlayerHandle::new(usize::from(target.handle));
            self.sync_layer
                .retained_input_range(handle)
                .is_ok_and(|range| {
                    range.is_some_and(|range| range.first <= start && range.last >= cut)
                })
        })
    }

    pub(super) fn coordinated_drop_cut_digest(
        &self,
        targets: &[DropTarget],
        cut: Frame,
    ) -> Result<u64, DropAbortReason> {
        let mut hasher = crate::hash::DeterministicHasher::new();
        for target in targets {
            let input = self
                .sync_layer
                .confirmed_input(PlayerHandle::new(usize::from(target.handle)), cut)
                .map_err(|_error| DropAbortReason::MissingHistory)?;
            let bytes = crate::network::codec::encode(&input.input)
                .map_err(|_error| DropAbortReason::ResourceLimit)?;
            hasher.write(&target.handle.to_le_bytes());
            hasher.write(&bytes);
        }
        Ok(hasher.finish())
    }

    pub(super) fn coordinated_drop_local_history_complete(
        &self,
        targets: &[DropTarget],
        cut: Frame,
    ) -> bool {
        targets.iter().all(|target| {
            self.sync_layer
                .confirmed_input(PlayerHandle::new(usize::from(target.handle)), cut)
                .is_ok()
        })
    }

    /// Computes the canonical chunk layout for `[start, cut]` across
    /// `target_count` fixed-width target inputs.
    ///
    /// Adapts this session's configured input width to the pure
    /// [`backfill_plan`] kernel shared by the donor announcement and the chunk
    /// sender.
    pub(super) fn coordinated_drop_backfill_plan(
        target_count: usize,
        start: Frame,
        cut: Frame,
    ) -> Result<CoordinatedDropBackfillPlan, DropAbortReason> {
        let input_width = crate::network::codec::encoded_len(&T::Input::default())
            .map_err(|_error| DropAbortReason::ResourceLimit)?;
        backfill_plan(input_width, target_count, start, cut)
    }

    pub(super) fn coordinated_drop_send_backfill(
        &mut self,
        start: Frame,
        cut: Frame,
    ) -> Result<(), DropAbortReason> {
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return Ok(());
        };
        let operation = active.operation;
        let local_participant = active.local_participant;
        let targets = active.targets.clone();
        let plan = Self::coordinated_drop_backfill_plan(targets.len(), start, cut)?;
        let CoordinatedDropBackfillPlan {
            input_width,
            frame_width,
            frames_per_chunk,
            frame_count,
            chunk_count,
        } = plan;
        let chunk_count_usize = usize::from(chunk_count);

        for chunk_index in 0..chunk_count_usize {
            let offset = chunk_index
                .checked_mul(frames_per_chunk)
                .ok_or(DropAbortReason::ResourceLimit)?;
            let this_frames = std::cmp::min(frames_per_chunk, frame_count.saturating_sub(offset));
            let offset_i32 =
                i32::try_from(offset).map_err(|_error| DropAbortReason::ResourceLimit)?;
            let chunk_start = Frame::new(
                start
                    .as_i32()
                    .checked_add(offset_i32)
                    .ok_or(DropAbortReason::ResourceLimit)?,
            );
            let mut bytes = Vec::new();
            let byte_count = this_frames
                .checked_mul(frame_width)
                .ok_or(DropAbortReason::ResourceLimit)?;
            // alloc-bound: each wire backfill chunk is capped at the fixed
            // 1024-byte payload budget computed above.
            bytes
                // reserve-in-loop: one bounded payload per retransmitted chunk.
                .try_reserve_exact(byte_count)
                .map_err(|_error| DropAbortReason::ResourceLimit)?;
            for frame_offset in 0..this_frames {
                let frame_offset =
                    i32::try_from(frame_offset).map_err(|_error| DropAbortReason::ResourceLimit)?;
                let frame = Frame::new(
                    chunk_start
                        .as_i32()
                        .checked_add(frame_offset)
                        .ok_or(DropAbortReason::ResourceLimit)?,
                );
                for target in &targets {
                    let input = self
                        .sync_layer
                        .confirmed_input(PlayerHandle::new(usize::from(target.handle)), frame)
                        .map_err(|_error| DropAbortReason::MissingHistory)?;
                    let encoded = crate::network::codec::encode(&input.input)
                        .map_err(|_error| DropAbortReason::ResourceLimit)?;
                    if encoded.len() != input_width {
                        return Err(DropAbortReason::ConflictingHistory);
                    }
                    bytes.extend_from_slice(&encoded);
                }
            }
            self.coordinated_drop_broadcast(
                DropControlMessage::Backfill(DropBackfill {
                    operation,
                    donor: local_participant,
                    range_start: start,
                    chunk_index: u16::try_from(chunk_index)
                        .map_err(|_error| DropAbortReason::ResourceLimit)?,
                    chunk_count,
                    start_frame: chunk_start,
                    frame_count: u16::try_from(this_frames)
                        .map_err(|_error| DropAbortReason::ResourceLimit)?,
                    bytes,
                }),
                &targets,
            );
        }
        Ok(())
    }

    pub(super) fn coordinated_drop_required_start(
        active: &CoordinatedDropAttempt<T::Address>,
        cut: Frame,
    ) -> Result<Option<Frame>, DropAbortReason> {
        let mut start = None;
        for report in active.reports.values() {
            for target in &active.targets {
                let receipt = report
                    .receipts
                    .iter()
                    .find(|receipt| receipt.target == target.handle)
                    .ok_or(DropAbortReason::MissingHistory)?;
                if receipt.contiguous_through < cut {
                    let missing = receipt
                        .contiguous_through
                        .as_i32()
                        .checked_add(1)
                        .map(Frame::new)
                        .ok_or(DropAbortReason::ResourceLimit)?;
                    start = Some(start.map_or(missing, |current| std::cmp::min(current, missing)));
                }
            }
        }
        Ok(start)
    }

    /// Records a participant's announcement that it can currently serve a
    /// backfill range.
    ///
    /// The announcement is validated against the operation, the participant
    /// set, the already-agreed cut, and the canonical chunk layout for the
    /// announced range. It only widens which chunks a receiver may attribute;
    /// every installed value is still verified against the cut digest before
    /// Ready.
    pub(super) fn coordinated_drop_accept_backfill(
        &mut self,
        _source_participant: u16,
        backfill: DropBackfill,
    ) -> Result<(), DropAbortReason> {
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return Ok(());
        };
        if active.operation != backfill.operation {
            return Ok(());
        }
        if active.phase == CoordinatedDropPhase::Committed {
            return Ok(());
        }
        let Some(cut) = active.cut else {
            return Ok(());
        };
        let required_start = Self::coordinated_drop_required_start(active, cut)?;
        let Some(start) = required_start else {
            return Ok(());
        };
        // Every chunk names the donor that produced it and the start of that
        // donor's whole range. Attribution therefore survives relaying and does
        // not depend on the chunk layout alone: two donors can share a layout
        // while disagreeing about the earlier inputs in the range.
        let range_start = backfill.range_start;
        if !range_start.is_valid() {
            // An invalid range identifier cannot describe any canonical grid.
            return Ok(());
        }
        if range_start > start {
            // A chunk from the donor's superseded (higher-start) grid. A
            // delayed report lowered the required start; the donor retries from
            // there. Never abort the removal on the stale copy.
            return Ok(());
        }
        let plan = Self::coordinated_drop_backfill_plan(active.targets.len(), range_start, cut)?;
        let chunk_offset = usize::from(backfill.chunk_index)
            .checked_mul(plan.frames_per_chunk)
            .ok_or(DropAbortReason::ResourceLimit)?;
        let chunk_offset_i32 =
            i32::try_from(chunk_offset).map_err(|_error| DropAbortReason::ResourceLimit)?;
        let Some(expected_start) = range_start
            .as_i32()
            .checked_add(chunk_offset_i32)
            .map(Frame::new)
        else {
            return Err(DropAbortReason::ResourceLimit);
        };
        if backfill.start_frame != expected_start {
            // A chunk that does not sit at its index in the announced grid is
            // stale or from another layout; the donor retries the canonical one.
            return Ok(());
        }
        if !active.participants.contains(&backfill.donor) {
            // Only an operation participant can donate its history.
            return Ok(());
        }

        // Validate the whole chunk BEFORE any grid reset or donor change. A
        // malformed chunk from the wrong donor must not erase chunks this
        // receiver already accepted from a valid donor (PR #508 review).
        if backfill.chunk_count == 0 || plan.chunk_count != backfill.chunk_count {
            Self::coordinated_drop_discard_artifact(
                "backfill",
                DropAbortReason::ConflictingHistory,
            );
            return Ok(());
        }
        if backfill.frame_count == 0 || backfill.start_frame > cut {
            Self::coordinated_drop_discard_artifact(
                "backfill",
                DropAbortReason::ConflictingHistory,
            );
            return Ok(());
        }
        let expected_frames = std::cmp::min(
            plan.frames_per_chunk,
            plan.frame_count.saturating_sub(chunk_offset),
        );
        if usize::from(backfill.frame_count) != expected_frames {
            Self::coordinated_drop_discard_artifact(
                "backfill",
                DropAbortReason::ConflictingHistory,
            );
            return Ok(());
        }
        let input_width = crate::network::codec::encoded_len(&T::Input::default())
            .map_err(|_error| DropAbortReason::ResourceLimit)?;
        let frame_width = input_width
            .checked_mul(active.targets.len())
            .filter(|width| *width > 0)
            .ok_or(DropAbortReason::ResourceLimit)?;
        let expected_bytes = frame_width
            .checked_mul(usize::from(backfill.frame_count))
            .ok_or(DropAbortReason::ResourceLimit)?;
        if backfill.bytes.len() != expected_bytes {
            Self::coordinated_drop_discard_artifact(
                "backfill",
                DropAbortReason::ConflictingHistory,
            );
            return Ok(());
        }
        for frame_offset in 0..usize::from(backfill.frame_count) {
            for target_index in 0..active.targets.len() {
                let offset = frame_offset
                    .checked_mul(frame_width)
                    .and_then(|base| {
                        target_index
                            .checked_mul(input_width)
                            .and_then(|target_offset| base.checked_add(target_offset))
                    })
                    .ok_or(DropAbortReason::ResourceLimit)?;
                let end = offset
                    .checked_add(input_width)
                    .ok_or(DropAbortReason::ResourceLimit)?;
                let Some(encoded) = backfill.bytes.get(offset..end) else {
                    Self::coordinated_drop_discard_artifact(
                        "backfill",
                        DropAbortReason::ConflictingHistory,
                    );
                    return Ok(());
                };
                if let Err(reason) =
                    decode_coordinated_drop_backfill_input::<T::Input>(encoded, input_width)
                {
                    Self::coordinated_drop_discard_artifact("backfill", reason);
                    return Ok(());
                }
            }
        }

        // The donor must be the deterministic choice: the inventory-selected
        // donor when it is still reachable, otherwise the lowest participant
        // that announced a range covering the required start. An inventory
        // donor that has stopped responding no longer blocks a current-history
        // donor, so a peer that became able after the inventory snapshot can
        // still supply the range before the deadline.
        let inventory_donor =
            Self::coordinated_drop_selected_donor(active, start, cut).filter(|donor| {
                !Self::coordinated_drop_participant_unresponsive(&self.player_reg, *donor)
            });
        let announced_donor = active
            .donor_announcements
            .iter()
            .filter(|(participant, announcement)| {
                announcement.start_frame <= start
                    && !Self::coordinated_drop_participant_unresponsive(
                        &self.player_reg,
                        **participant,
                    )
            })
            .map(|(&participant, announcement)| (participant, *announcement))
            .min_by_key(|(participant, _)| *participant);
        let announced_shape_matches =
            active
                .donor_announcements
                .get(&backfill.donor)
                .is_some_and(|announcement| {
                    announcement.start_frame == range_start
                        && announcement.chunk_count == backfill.chunk_count
                });
        let selected_announced =
            announced_donor.is_some_and(|(handle, _)| backfill.donor == handle);
        // Survivors keep independent views of which endpoints are responsive.
        // A survivor that still considers the selected donor reachable must not
        // discard the only chunks that are actually arriving: before any donor
        // has locked a grid, a valid announcement may supply the initial one.
        // Once a grid is locked, that donor alone owns it, so two donors can
        // never be interleaved. Installed values are canonical confirmed
        // inputs and each attempt still verifies the certified cut digest
        // before Ready, so the fallback changes availability, not history.
        let no_grid_locked = active.backfill_donor.is_none()
            && active.expected_backfill_chunks.is_none()
            && active.backfill_chunks.is_empty()
            && active.backfill_grid_source.is_none();
        let grid_source = if let Some(selected) = inventory_donor {
            if backfill.donor == selected {
                Some(BackfillGridSource::Inventory)
            } else if announced_shape_matches && no_grid_locked {
                Some(BackfillGridSource::Announced)
            } else {
                // A chunk from a non-selected inventory donor; its grid may be
                // self-consistent but is not the deterministic choice.
                return Ok(());
            }
        } else if announced_shape_matches && (selected_announced || no_grid_locked) {
            Some(BackfillGridSource::Announced)
        } else {
            None
        };
        let Some(grid_source) = grid_source else {
            // The donor set is computed from inventory reports and announced
            // ranges, and a donor's chunks can be reordered ahead of either.
            // The chunk cannot be attributed yet, but discarding it here is
            // safe: the donor retransmits every poll while the attempt is
            // active. Failing the certificate on this reorder converted a
            // transient ordering into a permanent fail-closed (N=3 lossy
            // retirement).
            return Ok(());
        };

        // The chunk is fully valid. Now a delayed inventory report that lowered
        // the required start, a different grid source, or a different donor may
        // replace the uninstalled grid; installed values stay subject to the
        // normal overlap check.
        if active
            .expected_backfill_start
            .is_some_and(|locked| locked > start)
            || active
                .backfill_grid_source
                .is_some_and(|existing| existing != grid_source)
            || active
                .backfill_donor
                .is_some_and(|locked| locked != backfill.donor)
        {
            reset_backfill_grid(active);
        }
        if active
            .expected_backfill_chunks
            .is_some_and(|expected| expected != backfill.chunk_count)
        {
            // A chunk from a different grid than the one this receiver already
            // locked belongs to a racing donor; discard it instead of failing
            // the certificate. The selected donor's chunks still arrive.
            return Ok(());
        }
        if active
            .expected_backfill_start
            .is_some_and(|expected| expected != range_start)
        {
            return Ok(());
        }
        // Install the donor/grid locks only after every shape check passed, so
        // a discarded malformed chunk cannot pin the receiver to that donor.
        active.backfill_donor = Some(backfill.donor);
        active
            .expected_backfill_chunks
            .get_or_insert(backfill.chunk_count);
        active.expected_backfill_start.get_or_insert(range_start);
        active.backfill_grid_source = Some(grid_source);
        if let Some(existing) = active.backfill_chunks.get(&backfill.chunk_index) {
            if existing != &backfill {
                Self::coordinated_drop_discard_artifact(
                    "backfill",
                    DropAbortReason::ConflictingHistory,
                );
                return Ok(());
            }
            return Ok(());
        }
        if active.backfill_chunks.len() >= usize::from(backfill.chunk_count) {
            return Err(DropAbortReason::ResourceLimit);
        }
        let relay_message = backfill.clone();
        let relay = match active.relayed_backfill.get(&backfill.chunk_index) {
            Some(existing) if existing != &backfill => {
                Self::coordinated_drop_discard_artifact(
                    "backfill",
                    DropAbortReason::ConflictingHistory,
                );
                return Ok(());
            },
            Some(_) => false,
            None => {
                active
                    .relayed_backfill
                    .insert(backfill.chunk_index, backfill.clone());
                true
            },
        };
        let relay_targets = active.targets.clone();
        active
            .backfill_chunks
            .insert(backfill.chunk_index, backfill);
        if relay {
            self.coordinated_drop_broadcast(
                DropControlMessage::Backfill(relay_message),
                &relay_targets,
            );
        }

        loop {
            let (chunk, targets, announced_grid) = {
                let Some(active) = self.coordinated_drop.active.as_mut() else {
                    return Ok(());
                };
                let Some(chunk) = active.backfill_chunks.remove(&active.next_backfill_chunk) else {
                    break;
                };
                (
                    chunk,
                    active.targets.clone(),
                    active.backfill_grid_source == Some(BackfillGridSource::Announced),
                )
            };
            let input_width = crate::network::codec::encoded_len(&T::Input::default())
                .map_err(|_error| DropAbortReason::ResourceLimit)?;
            let frame_width = input_width
                .checked_mul(targets.len())
                .filter(|width| *width > 0)
                .ok_or(DropAbortReason::ResourceLimit)?;
            let expected_bytes = frame_width
                .checked_mul(usize::from(chunk.frame_count))
                .ok_or(DropAbortReason::ResourceLimit)?;
            if chunk.bytes.len() != expected_bytes {
                Self::coordinated_drop_discard_artifact(
                    "backfill",
                    DropAbortReason::ConflictingHistory,
                );
                return Ok(());
            }
            for (target_index, target) in targets.iter().enumerate() {
                let mut inputs = Vec::new();
                // alloc-bound: frame_count is bounded by the 1024-byte wire
                // chunk divided by the nonzero fixed frame width.
                inputs
                    // reserve-in-loop: one bounded target-local vector for atomic install.
                    .try_reserve_exact(usize::from(chunk.frame_count))
                    .map_err(|_error| DropAbortReason::ResourceLimit)?;
                for frame_offset in 0..usize::from(chunk.frame_count) {
                    let offset = frame_offset
                        .checked_mul(frame_width)
                        .and_then(|base| {
                            target_index
                                .checked_mul(input_width)
                                .and_then(|target_offset| base.checked_add(target_offset))
                        })
                        .ok_or(DropAbortReason::ResourceLimit)?;
                    let end = offset
                        .checked_add(input_width)
                        .ok_or(DropAbortReason::ResourceLimit)?;
                    let Some(encoded) = chunk.bytes.get(offset..end) else {
                        Self::coordinated_drop_discard_artifact(
                            "backfill",
                            DropAbortReason::ConflictingHistory,
                        );
                        return Ok(());
                    };
                    let input = match decode_coordinated_drop_backfill_input::<T::Input>(
                        encoded,
                        input_width,
                    ) {
                        Ok(input) => input,
                        Err(reason) => {
                            Self::coordinated_drop_discard_artifact("backfill", reason);
                            return Ok(());
                        },
                    };
                    let frame_offset = i32::try_from(frame_offset)
                        .map_err(|_error| DropAbortReason::ResourceLimit)?;
                    let frame = Frame::new(
                        chunk
                            .start_frame
                            .as_i32()
                            .checked_add(frame_offset)
                            .ok_or(DropAbortReason::ResourceLimit)?,
                    );
                    inputs.push(PlayerInput::new(frame, input));
                }
                let handle = PlayerHandle::new(usize::from(target.handle));
                self.sync_layer
                    .install_missing_backfill(handle, &inputs)
                    .map_err(|error| match error {
                        crate::sync_layer::TransactionalHistoryError::Queue {
                            source:
                                crate::input_queue::RetainedHistoryError::ConflictingOverlap { .. },
                            ..
                        } => DropAbortReason::ConflictingHistory,
                        _ => DropAbortReason::MissingHistory,
                    })?;
            }
            self.coordinated_drop_backfill_chunks =
                self.coordinated_drop_backfill_chunks.saturating_add(1);
            if announced_grid {
                self.coordinated_drop_announced_backfill_chunks = self
                    .coordinated_drop_announced_backfill_chunks
                    .saturating_add(1);
            }
            let Some(active) = self.coordinated_drop.active.as_mut() else {
                return Ok(());
            };
            active.next_backfill_chunk = active
                .next_backfill_chunk
                .checked_add(1)
                .ok_or(DropAbortReason::ResourceLimit)?;
        }
        Ok(())
    }

    /// Whether an unseen certificate has been corroborated by enough distinct
    /// endpoints that it must be applied.
    ///
    /// A commit body names no participant set and carries no signature, so an
    /// uninvolved receiver cannot fully verify it. Agreement from a second
    /// endpoint is the available certificate evidence: the real certificate is
    /// broadcast by every survivor, while one peer (or one faulty relay) must
    /// not be able to halt the session alone. A two-player session has no
    /// second endpoint, so its sole peer is enough.
    pub(super) fn coordinated_drop_unseen_commit_corroborated(
        &mut self,
        commit: DropCommit,
        source: Option<u16>,
    ) -> bool {
        let Some(source) = source else {
            // Internal/test copies come from this session's own validated path.
            return true;
        };
        let needed = if self.num_players <= 2 { 1 } else { 2 };
        if !self
            .coordinated_drop
            .unseen_commits
            .iter()
            .any(|evidence| evidence.commit == commit)
        {
            while self.coordinated_drop.unseen_commits.len() >= self.num_players {
                self.coordinated_drop.unseen_commits.pop_front();
            }
            // alloc-bound: the journal is trimmed to `num_players` entries
            // immediately above.
            self.coordinated_drop
                .unseen_commits
                .push_back(UnseenCommitEvidence {
                    commit,
                    sources: std::collections::BTreeSet::new(),
                });
        }
        let Some(evidence) = self
            .coordinated_drop
            .unseen_commits
            .iter_mut()
            .find(|evidence| evidence.commit == commit)
        else {
            return false;
        };
        // The source set is bounded by the endpoint handles the transport can
        // attribute; the evidence journal itself is bounded by `num_players`.
        evidence.sources.insert(source);
        let corroborated = evidence.sources.len() >= needed;
        if corroborated {
            self.coordinated_drop
                .unseen_commits
                .retain(|evidence| evidence.commit != commit);
        }
        corroborated
    }

    /// Records the highest cut applied for one operation identity.
    pub(super) fn coordinated_drop_record_closed_cut(&mut self, commit: &DropCommit) {
        let key = Self::coordinated_drop_operation_identity(commit.operation);
        if let Some((_, cut)) = self
            .coordinated_drop
            .closed_commit_cuts
            .iter_mut()
            .find(|(existing, _)| *existing == key)
        {
            *cut = std::cmp::max(*cut, commit.cut);
            return;
        }
        while self.coordinated_drop.closed_commit_cuts.len() >= self.num_players {
            self.coordinated_drop.closed_commit_cuts.pop_front();
        }
        // alloc-bound: the watermark journal is trimmed to `num_players`
        // entries immediately above.
        self.coordinated_drop
            .closed_commit_cuts
            .push_back((key, commit.cut));
    }

    /// Retains an applied certificate so a participant that missed the initial
    /// commit burst can recover when it retries its Ready report after every
    /// survivor closed the operation.
    pub(super) fn coordinated_drop_record_closed_commit(&mut self, commit: DropCommit) {
        if self
            .coordinated_drop
            .closed_commits
            .iter()
            .any(|existing| *existing == commit)
        {
            return;
        }
        while self.coordinated_drop.closed_commits.len() >= self.num_players {
            self.coordinated_drop.closed_commits.pop_front();
        }
        // alloc-bound: the commit journal is trimmed to `num_players` entries
        // immediately above.
        self.coordinated_drop.closed_commits.push_back(commit);
    }

    /// Whether an operation identity has already committed at or above this
    /// cut. Such a commit is a delayed duplicate, not a new certificate.
    pub(super) fn coordinated_drop_commit_is_stale(&self, commit: &DropCommit) -> bool {
        let key = (
            commit.operation.coordinator,
            commit.operation.coordinator_generation,
            commit.operation.target_set_digest,
            commit.operation.participant_set_digest,
        );
        self.coordinated_drop
            .closed_commit_cuts
            .iter()
            .find(|(existing, _)| *existing == key)
            .is_some_and(|(_, cut)| commit.cut <= *cut)
    }

    /// Stages an authoritative commit on an active attempt.
    ///
    /// A commit can overtake the cut announcement and Ready round under loss.
    /// Adopt its certified cut and re-enter backfill so the local history is
    /// verified at the same cut before applying; a reporter that has already
    /// committed also counts as its ready transcript. Returns whether new
    /// information should be relayed.
    pub(super) fn coordinated_drop_stage_commit_locked(
        active: &mut CoordinatedDropAttempt<T::Address>,
        commit: DropCommit,
        reporter: Option<u16>,
    ) -> Result<bool, DropAbortReason> {
        if !commit.cut.is_valid() {
            return Err(DropAbortReason::ConflictingHistory);
        }
        let mut relay = false;
        if let Some(cut) = active.cut {
            if cut != commit.cut {
                return Err(DropAbortReason::ConflictingHistory);
            }
        } else {
            active.cut = Some(commit.cut);
            active.phase = CoordinatedDropPhase::Backfill;
            relay = true;
        }
        active
            .ready
            .adopt_digest(commit.cut, commit.cut_digest)
            .map_err(|_conflict| DropAbortReason::ConflictingHistory)?;
        if let Some(reporter) = reporter {
            if active.participants.contains(&reporter) {
                relay |= active
                    .ready
                    .record_locked(reporter, commit.cut, commit.cut_digest)
                    .map_err(|_conflict| DropAbortReason::ConflictingHistory)?;
            }
        }
        active.pending_commit = Some(commit);
        Ok(relay)
    }

    pub(super) fn coordinated_drop_accept_commit(
        &mut self,
        commit: DropCommit,
        source: Option<u16>,
    ) -> Result<(), DropAbortReason> {
        if self
            .coordinated_drop
            .committed
            .values()
            .any(|fence| fence.operation == commit.operation && fence.cut == commit.cut)
        {
            return Ok(());
        }
        if self
            .coordinated_drop
            .committed
            .values()
            .any(|fence| fence.operation == commit.operation && fence.cut != commit.cut)
        {
            // Two different cuts for one operation can never both be applied.
            return Err(DropAbortReason::ConflictingHistory);
        }
        // An unknown certificate carries no participant or target set to
        // verify, so the operation's embedded coordinator and that handle's
        // membership generation are the only authority a receiver can check.
        // A certificate naming a coordinator generation this endpoint has
        // already moved past is stale (for example a departed hot-join
        // generation or an operation from before the current membership era)
        // and must not halt the live session. Internal copies bypass the
        // fence: they are this session's own validated attempt.
        if source.is_some() {
            let coordinator = PlayerHandle::new(usize::from(commit.operation.coordinator));
            if !self.coordinated_drop_target_generation_acceptable(
                coordinator,
                commit.operation.coordinator_generation,
            ) {
                return Ok(());
            }
        }
        // A delayed duplicate for an identity whose committed cut the closed
        // journal already forgot is still stale, never a new certificate.
        let known_operation = self.coordinated_drop_knows_operation(commit.operation);
        if known_operation {
            // Known operations keep their validated ordering rules below.
        } else if self.coordinated_drop_commit_is_stale(&commit) {
            return Ok(());
        }
        // An operation this endpoint never observed can only be treated as a
        // removal certificate when more than one endpoint agrees on it. Known
        // operations keep their validated ordering rules below. A commit body
        // names no participant set and carries no signature, so even the named
        // coordinator's copy is unverifiable on its own; the real certificate
        // is broadcast by every survivor. Without signatures, a colluding
        // strict majority is indistinguishable from a real certificate; the
        // session trust model already assumes cooperative peers (the same
        // assumption as input exchange). Corroboration keeps a single faulty or
        // hostile peer from halting a live session.
        if !self.coordinated_drop_knows_operation(commit.operation)
            && !self.coordinated_drop_unseen_commit_corroborated(commit, source)
        {
            return Ok(());
        }
        // A committed certificate for an operation this endpoint has never
        // observed can only be one that removed this session (as a target) or
        // omitted it. That verdict applies even while ANOTHER attempt is active:
        // a live target with its own concurrent operation must not keep Running
        // on a history that already dropped it. Operations this endpoint HAS
        // observed (active, deferred, rejected, or closed) keep the ordering
        // rules below instead.
        let active_operation = self
            .coordinated_drop
            .active
            .as_ref()
            .map(|active| active.operation);
        if matches!(
            (
                active_operation,
                self.coordinated_drop_knows_operation(commit.operation)
            ),
            (Some(active), false) if active != commit.operation
        ) {
            self.enter_fail_closed_disconnect_state_at(self.confirmed_frame());
            self.coordinated_drop_ack_unknown_commit(commit);
            return Ok(());
        }
        let Some(active_operation) = self
            .coordinated_drop
            .active
            .as_ref()
            .map(|active| active.operation)
        else {
            // The commit is for an operation this session never observed. It is
            // either a stale retransmission (already closed) or this session was
            // omitted from the certificate (including being the drop target).
            // Continuing Running in the latter case would fork the confirmed
            // history, so cap confirmation here. Acknowledge so the survivors
            // can stop retransmitting; a repeated commit re-acknowledges.
            if self
                .coordinated_drop
                .closed
                .iter()
                .any(|closed| *closed == commit.operation)
            {
                return Ok(());
            }
            self.enter_fail_closed_disconnect_state_at(self.confirmed_frame());
            self.coordinated_drop_ack_unknown_commit(commit);
            return Ok(());
        };
        if active_operation != commit.operation {
            if Self::coordinated_drop_operation_cmp(commit.operation, active_operation)
                == std::cmp::Ordering::Less
            {
                return Ok(());
            }
            // A commit for a different known operation can only make this
            // attempt yield when it carries the same evidence a certificate
            // needs; one peer must not fail-close an active attempt.
            if self.coordinated_drop_unseen_commit_corroborated(commit, source) {
                return Err(DropAbortReason::ParticipantLost);
            }
            return Ok(());
        }
        let Some(phase) = self
            .coordinated_drop
            .active
            .as_ref()
            .map(|active| active.phase)
        else {
            return Ok(());
        };
        if phase == CoordinatedDropPhase::Committed {
            return Ok(());
        }
        if source == Some(commit.operation.coordinator) {
            // A commit from the real coordinator is proof it is alive even when
            // the cut/Ready messages were lost; refresh the failover silence
            // window before borrowing the attempt mutably.
            self.coordinated_drop_record_coordinator_heard(commit.operation);
        }
        // The transport source may be a relay rather than the committer, so it
        // is not counted as a ready witness here. Ready/Committed *reports*
        // carry their participant identity and supply the quorum evidence.
        let effective_authority = self
            .coordinated_drop
            .active
            .as_ref()
            .filter(|active| active.operation == commit.operation)
            .and_then(CoordinatedDropAttempt::effective_coordinator);
        let conflicting_authority =
            Self::source_has_authority(source, commit.operation.coordinator, effective_authority);
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return Ok(());
        };
        match Self::coordinated_drop_stage_commit_locked(active, commit, None) {
            Ok(_relay) => Ok(()),
            Err(reason) if conflicting_authority => Err(reason),
            Err(reason) => {
                Self::coordinated_drop_discard_artifact("commit", reason);
                Ok(())
            },
        }
    }

    /// Whether an abort's optional target list is safe to use as an epoch key.
    ///
    /// An empty list is accepted for local internal aborts and older peers; the
    /// receiver then falls back to the active attempt's targets. A non-empty
    /// list must be bounded, canonically sorted, digest-matching, and name
    /// remote slots.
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
        // The named coordinator is authoritative for its own operations even
        // when this endpoint missed the prepare. The deterministic fallback is
        // authoritative for an operation without a local attempt only while the
        // coordinator is silent; the abort's target list derives the participant
        // set (and therefore the fallback handle).
        let fallback_authority = if abort.targets.is_empty() {
            false
        } else {
            let participants = self.coordinated_drop_participants(&abort.targets);
            // Without a local attempt we cannot compare `started_at`; require a
            // recorded coordinator-heard time that is already past the full
            // grace. An unknown last-heard time is not evidence of silence, and
            // accepting a premature fallback abort would let a large epoch
            // fence later valid coordinator prepares.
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
            // Only the operation's authority can end an admitted attempt. A
            // non-authority participant that gives up stops reporting and the
            // authority notices; letting any peer abort every attempt would
            // hand a single faulty endpoint a session-kill primitive (and an
            // epoch-poisoning primitive once aborts carry an epoch).
            Self::coordinated_drop_discard_artifact("abort", abort.reason);
            return;
        }
        // Retain the abort's epoch fence even when no matching attempt is
        // active (the authority abort overtook its prepare). The authority's
        // target list lets the late prepare find the fence instead of reopening
        // the terminal operation.
        let targets = if !abort.targets.is_empty() {
            abort.targets.clone()
        } else if active_matches {
            self.coordinated_drop
                .active
                .as_ref()
                .map_or_else(Vec::new, |active| active.targets.clone())
        } else {
            // An empty-target abort can only describe a different operation; it
            // must not change the active attempt's epoch scope.
            Vec::new()
        };
        if !targets.is_empty() {
            // The abort's field is the sender's next acceptable epoch. Trust it
            // verbatim: a rejected proposal's own epoch is not a consumed
            // epoch, and maxing with `epoch + 1` would walk a requester's epoch
            // past the authority's queue on every rejected retry.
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
        // A committed certificate is terminal. A delayed timeout or
        // participant-lost abort from a peer that missed the commit cannot undo
        // a removal this session already applied.
        if active_phase == Some(CoordinatedDropPhase::Committed) {
            return;
        }
        if abort.reason == DropAbortReason::Superseded
            && active_phase == Some(CoordinatedDropPhase::Inventory)
        {
            let attempt = self.coordinated_drop.active.take();
            if let Some(attempt) = attempt {
                if let Some(target) = attempt.targets.first() {
                    self.coordinated_drop
                        .queued
                        .insert(PlayerHandle::new(usize::from(target.handle)));
                }
                self.coordinated_drop_record_terminal_targets(attempt.operation, &attempt.targets);
                self.coordinated_drop_close_operation(attempt.operation);
            }
        } else {
            self.coordinated_drop_fail_closed(abort.reason, false);
        }
    }

    /// Whether `source` is the acting authority allowed to terminate the active
    /// attempt.
    ///
    /// The caller already accepts the operation's exact coordinator. The
    /// deterministic fallback becomes authoritative only after this endpoint has
    /// promoted it or observed the full failover silence window, matching the
    /// prepare admission rules.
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
        if active.participants.len() < 3 || fallback != Some(source) {
            return false;
        }
        let now = self.coordinated_drop_now();
        Self::coordinated_drop_silent_since(active.coordinator_heard_at, now)
            && now.saturating_duration_since(active.started_at) >= COORDINATED_DROP_FALLBACK_GRACE
    }

    /// Whether the locally locked cut is below this participant's admitted hold.
    ///
    /// This is the one refusal that must stay participant-local: the
    /// certificate is unsafe for this endpoint, but the surviving strict
    /// majority may still apply it safely. A hold-gate refusal therefore fails
    /// closed without relaying an authoritative abort that would fence the
    /// healthy majority (issue #542).
    pub(super) fn coordinated_drop_local_hold_violation(&self) -> bool {
        self.coordinated_drop
            .active
            .as_ref()
            .is_some_and(|active| active.cut.is_some_and(|cut| cut < active.held_at))
    }

    /// Whether the commit being applied names a cut below the admitted hold.
    ///
    /// This classifies the commit path from the rejected certificate itself,
    /// not from `active.cut`: a commit can be rejected before the local cut is
    /// locked, and a below-hold certificate must still stay participant-local
    /// instead of broadcasting an authoritative abort (issue #542).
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
        // The cut may have been chosen before this participant admitted the
        // prepare (a delayed prepare or a healed link). Rewinding below the
        // confirmed high-water captured at admission would rewrite history this
        // endpoint already reported as final, so refuse to become a Ready
        // witness for that certificate (issue #542).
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
        // A donor announced the digest it computed for this cut; if it disagrees
        // with the value this endpoint derived from the installed history, the
        // announced range was not the certified one.
        if active
            .donor_announcements
            .values()
            .any(|announcement| announcement.cut_digest != digest)
        {
            return Err(DropAbortReason::ConflictingHistory);
        }
        // Independently verified local history is an authoritative digest
        // source: lock it before counting any provisional participant report.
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
            // The commit is for this exact attempt and cut. Applying it would
            // rewind confirmed history this endpoint already exposed before
            // admitting the prepare. A participant that cannot apply the cut
            // safely stays fail-closed instead of rewriting its confirmed
            // stream (issue #542).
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
            // A disconnected target at the exact committed generation is a
            // valid certificate destination: it may have timed out while the
            // removal was in flight, and the fence still has to be installed so
            // the slot cannot be reactivated under the old generation. The
            // generation check alone distinguishes that case from a stale or
            // reconnected-era view.
            if !self.coordinated_drop_target_generation_acceptable(handle, target.generation) {
                return Err(DropAbortReason::GenerationChanged);
            }
        }

        #[cfg(feature = "hot-join")]
        {
            // An exact D14 commit for the provisional connected generation is
            // authoritative proof that the unheard reactivation committed.
            // Close that older lifecycle before installing the new drop fence:
            // otherwise a delayed JoinCommitted could mistake the new fence
            // for the old era and advance/remove it.
            self.close_reactivation_for_drop_targets(&targets);
        }

        // Retain the terminal epoch before touching membership state, so a
        // late replay of this certificate can never reopen an attempt on a
        // reactivated slot.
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
        // Fan the commit out BEFORE the target endpoints are marked
        // non-running below (a non-Running endpoint drops outgoing control
        // messages). A still-alive target must receive the certificate and
        // fail closed instead of continuing on the survivors' dropped history.
        self.coordinated_drop_broadcast_commit(DropControlMessage::Commit(commit));
        // Flush the target's queue immediately. A hot-join serving host rearms
        // the slot in this same call (replacing the endpoint's send queue)
        // before `poll_remote_clients` would flush it, so a queue-only delivery
        // could be lost even on a lossless link.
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
        // The endpoint is disconnected locally right away (the survivors' local
        // bookkeeping must not wait for the network), but the certificate is
        // retransmitted directly on the learned connection id until the target
        // process acknowledges it. Without this a live removed target whose
        // copy of the commit was lost keeps running on a dropped history until
        // its own peer timeout. A newer committed certificate for the same
        // handle replaces any stale fence, so a rejoin followed by another
        // removal can never be blocked by the previous generation's retry.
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

        // The certificate is authoritative for the target's frozen era. The
        // disconnect fold mines a disconnected slot down to its earlier
        // disconnect high-water, which would freeze its value below the
        // certified cut while the fence records the cut. Re-apply the certified
        // cut so the status and frozen value always describe the certificate.
        for target in &targets {
            let handle = PlayerHandle::new(usize::from(target.handle));
            if let Some(status) = self.local_connect_status.get_mut(handle.as_usize()) {
                status.last_frame = commit.cut;
            }
            self.sync_layer.set_frozen_value_at(handle, commit.cut);
        }

        // The certified cut is the MAXIMUM target receipt across survivors, so a
        // survivor whose own receipt trailed the cut had to backfill it. Any
        // simulation that ran before that install used a predicted value for
        // frame `cut`, and the saved state at `cut + 1` embeds it. A rollback
        // armed only at `cut + 1` would keep that contaminated boundary on the
        // speculative side, splitting the survivors on the first post-cut state
        // (issue #473). Re-simulate frame `cut` itself with the now-certified
        // value; the extra frame is one cheap step and makes the boundary exact
        // whether or not the local receipt already covered the cut.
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

        // Only retain the certificate after every fallible application step has
        // succeeded. A failed application must never answer a later Ready retry
        // with a certificate this session did not actually install.
        self.coordinated_drop_record_closed_commit(commit);

        Ok(())
    }

    /// Arms the next advance to re-simulate `cut` after a certified drop.
    ///
    /// The cut frame's certified value may replace a prediction the survivor
    /// already executed, so the frame is the rollback target. Every locally
    /// stored checksum at or above that frame describes the speculative
    /// trajectory and is discarded. Checksum collection resumes on the existing
    /// schedule after the rollback; an entry that was already reported before
    /// the cut is not restored to the comparison history, while frames that
    /// have not yet been sent can still be collected when they become eligible.
    /// `disconnect_frame` only moves EARLIER here, matching the existing
    /// multi-drop fold.
    ///
    /// Returns `false` without touching state when `current <= cut`: the
    /// session has not simulated the cut frame yet, so it consumes the
    /// certified value on its first simulation instead of rolling back.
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

    /// Admits a fallback prepare and promotes the local fallback coordinator
    /// once the deterministic coordinator has been silent for the grace.
    ///
    /// The deterministic coordinator keeps priority: any drop-control message
    /// from it clears the pending candidate or marks the active attempt as
    /// coordinator-heard. The fallback is restricted to the deterministic
    /// second-lowest participant, so all reachable participants compute the
    /// same acting coordinator. Quorum, cut, transcript, and commit checks are
    /// unchanged; the acting role only relaxes the coordinator-origin test and
    /// excuses the replaced coordinator from the missing-witness rules.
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
                // The prepare may have arrived from the requester or a relay;
                // the acting authority is the deterministic fallback, so admit
                // it under that identity. A rejected candidate must not fail
                // the session closed; the deterministic coordinator path (or
                // the operation deadline) still owns the ordinary outcome.
                if self
                    .coordinated_drop_accept_prepare_with_act(candidate.prepare, acting, acting)
                    .is_ok()
                {
                    // The fallback admission must not restart the operation
                    // deadline: the prepare has been in flight since the first
                    // copy arrived, so the bounded attempt still ends at the
                    // original two-second mark.
                    if let Some(active) = self.coordinated_drop.active.as_mut() {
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
                // Promotion makes this endpoint the acting authority. Consume
                // the operation's epoch BEFORE setting the role: a locally
                // initiated fallback operation never passed through the
                // authority admission that consumes it, and a retry after an
                // abort would otherwise reuse the old epoch and be rejected as
                // stale. If the epoch cannot be retained, leave the role unset
                // so the deadline/resource-limit handling applies.
                let recorded = operation.terminal_epoch.checked_add(1).is_some_and(|next| {
                    self.coordinated_drop_record_epoch(operation, &targets, next)
                        .is_ok()
                });
                if recorded {
                    if let Some(active) = self.coordinated_drop.active.as_mut() {
                        active.acting_coordinator = Some(active.local_participant);
                        trace!(
                            "Taking over coordinated drop {} as acting coordinator after the deterministic coordinator was silent for the failover grace",
                            operation.sequence
                        );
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
        // Independent of any active attempt: a committed certificate outlives
        // the attempt object until its target acknowledges or the retry window
        // closes.
        self.drive_target_commit_retries();
        // A failed-closed session can no longer produce authoritative witness
        // evidence: its confirmed frontier is frozen, so a Ready report it emits
        // after this point could let a healthy coordinator apply a certificate
        // this session can never apply or acknowledge. Close an uncertified
        // local attempt without broadcasting an abort (another survivor may
        // already have applied the certificate) and stop producing reports.
        if self.halt_confirmed_ceiling.is_some() {
            if self
                .coordinated_drop
                .active
                .as_ref()
                .is_some_and(|attempt| attempt.phase != CoordinatedDropPhase::Committed)
            {
                if let Some(attempt) = self.coordinated_drop.active.take() {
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
                if let Some(target) = prepare.targets.first() {
                    let handle = PlayerHandle::new(usize::from(target.handle));
                    if self
                        .local_connect_status
                        .get(handle.as_usize())
                        .is_some_and(|status| !status.disconnected)
                    {
                        self.coordinated_drop.queued.insert(handle);
                    }
                }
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
            // Pre-import, drain an automatic timeout intent even when an
            // explicit intent sorts before it: a buffered coordinator-loss
            // teardown must not be delayed behind the snapshot gate (PR #783
            // review). Explicit intents wait for the canonical epoch.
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
                let automatic = self.coordinated_drop.queued_automatic.remove(&handle);
                // The certificate may already have committed while this intent
                // was queued (another survivor's request won). The removal is
                // satisfied; do not mint a redundant operation. For a deferred
                // hot-join request the snapshot's exclusion is the committed
                // outcome, so no new `PeerDropped` is produced; the target's
                // disconnected status is already visible in the joiner's
                // connection status.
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
                    // A slot whose hot-join reactivation is in flight is not
                    // currently a removals target: a stale timeout intent must
                    // not fail the session closed while the join barrier runs.
                    #[cfg(feature = "hot-join")]
                    if self.coordinated_drop_slot_join_in_flight(handle)
                        || self.hot_join.reserved_slots.contains(&handle)
                    {
                        return;
                    }
                    // The mesh may have lost reachability while the previous
                    // certificate was in flight, so re-check the survivor
                    // quorum at start time rather than trusting the check made
                    // when the intent was queued.
                    if !self.automatic_drop_survivor_quorum_met(handle) {
                        self.enter_fail_closed_disconnect_state_at(self.confirmed_frame());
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
                    self.enter_fail_closed_disconnect_state_at(self.confirmed_frame());
                }
            }
        }
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return;
        };
        let now = self.coordinated_drop_now();
        let timeout = web_time::Duration::from_secs(2);
        if now.saturating_duration_since(active.started_at) >= timeout {
            if active.phase == CoordinatedDropPhase::Committed {
                let operation = active.operation;
                self.coordinated_drop_close_operation(operation);
                self.coordinated_drop.active = None;
                return;
            }
            self.coordinated_drop_fail_closed(DropAbortReason::Timeout, true);
            return;
        }
        let live_participants = active
            .participants
            .iter()
            .copied()
            .filter(|participant| {
                *participant == active.local_participant
                    || match self
                        .player_reg
                        .handles
                        .get(&PlayerHandle::new(usize::from(*participant)))
                    {
                        Some(PlayerType::Remote(addr)) => self
                            .player_reg
                            .remotes
                            .get(addr)
                            .is_some_and(UdpProtocol::is_running),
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

        // A graceful-drop hold consumes the prediction window, so lifecycle
        // retransmission is deliberately poll-driven while the bounded
        // operation is active. Local phase artifacts are queued on every poll:
        // the carrier and operation journal retain independent hard bounds.
        // Journal entries learned from other participants are relayed in
        // bounded slices instead of re-broadcasting the whole journal to every
        // endpoint each poll (issue #543). The rotating cursor means every
        // relayable entry still reaches every endpoint over a few polls, which
        // preserves the partition-healing relay without the quadratic burst.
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
                // Small rosters with a short journal keep the original
                // artifact order exactly: the bound only removes amplification
                // once the full journal would exceed it.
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
                    let start = relay_start % relay_count;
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
            // Only transcripts matching the established digest count toward the
            // quorum. A disparate claim is a peer artifact, not a conflict with
            // an authority-established expectation.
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
                    !Self::coordinated_drop_participant_unresponsive(&self.player_reg, *donor)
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
        if let (Some(_), None) = (required_start, donor) {
            // Inventory completeness reports what peers retained when they
            // snapshotted, not what they can retain later. A participant can
            // still receive the last missing target inputs and announce before
            // the attempt deadline, so keep waiting; the two-second operation
            // timeout is the only terminal no-donor verdict. If the local
            // history already became complete through received chunks, fall
            // through to the Ready check.
            if self.coordinated_drop_local_history_complete(&targets, cut) {
                // A complete local history falls through to the Ready check.
            } else {
                return;
            }
        }
        if let (Some(start), Some(donor)) = (required_start, donor) {
            // Announce first so receivers can attribute this donor's chunks,
            // then (re)send the chunks. Both are retransmitted each poll while
            // the attempt stays active, which is the only reliability available
            // to drop-control traffic. An inventory-selected donor needs no
            // announcement: every receiver already qualifies its chunks from
            // the start-of-attempt reports.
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
                // Retransmission is deliberately poll-driven: every poll
                // sends the current chunks while the attempt stays active.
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
                    // A commit received from the coordinator is applied once
                    // this node has verified its own Ready at the same cut and
                    // has observed the Ready quorum.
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
            // A session that has failed closed owns no authoritative membership
            // view: its confirmed frontier is frozen and its participant set may
            // describe a mesh nobody else shares. Certifying a removal from that
            // state would inject a fiction that healthy survivors must not
            // accept as a target certificate (a poisoned hot-join joiner can
            // otherwise remove a live peer solo). The attempt stays pending and
            // its bounded deadline closes it.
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
            // Steady state has empty drop mailboxes. Check the O(1) length
            // before cloning the endpoint's handle set for `source`.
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

        // A failed-closed session produces no witness evidence and must not
        // admit new work. The mailbox was drained above so it cannot rot.
        // It still re-acknowledges retransmitted certificates: that advisory
        // ack is what lets survivors stop retrying, and it changes no state.
        if self.halt_confirmed_ceiling.is_some() {
            for (_addr, _source, message) in received {
                if let DropControlMessage::Commit(commit) = message {
                    // A failed-closed session only re-acknowledges; it has no
                    // membership authority left to fence the certificate with.
                    let _ = self.coordinated_drop_accept_commit(commit, None);
                }
            }
            // Keep committed-certificate retries and local attempt cleanup
            // running; the drive guard disables witness processing.
            self.drive_coordinated_drop();
            return;
        }

        for (_addr, source, message) in received {
            let result = match message {
                DropControlMessage::Prepare(prepare) => {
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
                break;
            }
            // A commit in this batch may have latched the halt. Stop processing
            // the remaining messages: a later prepare must not emit witness
            // evidence after the session failed closed.
            if self.halt_confirmed_ceiling.is_some() {
                break;
            }
        }
        self.drive_coordinated_drop();
    }
}
