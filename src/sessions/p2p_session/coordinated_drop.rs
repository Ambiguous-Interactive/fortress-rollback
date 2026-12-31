//! The coordinated graceful drop of [`P2PSession`]; `docs/specs/coordinated-removal.md`
//! describes the protocol.

use super::*;

/// First journal index that a bounded relay poll sends from. A cursor saved for a longer
/// journal is clamped, not reduced with `%`, which would hide that it is stale (#815).
#[must_use]
pub(super) fn coordinated_drop_relay_start(journal_cursor: usize, journal_len: usize) -> usize {
    if journal_cursor < journal_len {
        journal_cursor
    } else {
        journal_len.saturating_sub(1)
    }
}

impl<T: Config> P2PSession<T> {
    /// The session's protocol clock, read once per session call (#1036).
    pub(super) fn coordinated_drop_now(&self) -> web_time::Instant {
        crate::clock_lease::now(self.protocol_config.clock.as_ref())
    }

    pub(super) fn coordinated_drop_target_digest(targets: &[DropTarget]) -> u64 {
        Self::coordinated_drop_target_digest_ahead(targets, 0)
    }

    /// The digest of `targets` if every generation were `ahead` later.
    pub(super) fn coordinated_drop_target_digest_ahead(targets: &[DropTarget], ahead: u16) -> u64 {
        let mut hasher = crate::hash::DeterministicHasher::new();
        for target in targets {
            hasher.write(&target.handle.to_le_bytes());
            hasher.write(&target.generation.wrapping_add(ahead).to_le_bytes());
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

    /// Whether this session's membership epoch includes the exclusions of its hot-join
    /// snapshot (`applied_frame` is set after them). Always true for a session that is not a
    /// joiner.
    ///
    /// Before that, a joiner may count a slot that the survivors dropped. They would
    /// discard the participant set of its operation, which then fails closed at its
    /// deadline (#749).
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

    /// Whether `handle` belongs to the peer that serves this joiner's snapshot. An
    /// automatic timeout of that peer stays fail-closed even if an explicit request repeats
    /// it.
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
    /// After the snapshot import one explicit request makes the removal explicit. Before it
    /// one automatic request makes it automatic, and an explicit one changes that only if
    /// the target is not the join coordinator.
    fn coordinated_drop_merged_origin(
        &self,
        player_handle: PlayerHandle,
        earlier_automatic: bool,
        automatic: bool,
    ) -> bool {
        // Before the import an explicit intent waits for a snapshot that may never arrive.
        // So a timeout makes the request automatic, which fails closed, and for the join
        // coordinator it stays so.
        let imported = self.coordinated_drop_epoch_is_imported();
        if automatic {
            earlier_automatic || !imported
        } else {
            earlier_automatic
                && !imported
                && self.coordinated_drop_handle_is_join_coordinator(player_handle)
        }
    }

    /// Queues a removal until no operation is open. The queue holds at most `num_players`
    /// handles.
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

    /// Queues the removal of a registered player. [`Self::coordinated_drop_merged_origin`]
    /// settles the origin of a duplicate.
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

    /// Whether `handle`'s queued intent must wait for the hot-join snapshot. An explicit
    /// one needs the exclusions that the snapshot carries. An automatic one must not wait,
    /// or the loss of the join coordinator could not end the session, unless this joiner
    /// still waits for proof of its commit.
    pub(super) fn queued_intent_must_wait_for_snapshot(&self, handle: PlayerHandle) -> bool {
        self.coordinated_drop_must_wait_for_snapshot(
            self.coordinated_drop.queued_automatic.contains(&handle),
        )
    }

    /// See [`Self::queued_intent_must_wait_for_snapshot`]. A removal that starts without
    /// the snapshot reports an empty history, which no survivor can match.
    fn coordinated_drop_must_wait_for_snapshot(&self, automatic: bool) -> bool {
        #[cfg(feature = "hot-join")]
        if self.join_awaits_commit_without_host() {
            return true;
        }
        !automatic && !self.coordinated_drop_epoch_is_imported()
    }

    /// Whether an N-peer reactivation can still widen this peer's membership epoch: it
    /// reopened the slot but did not hear the commit, or it serves a join that is not
    /// committed.
    ///
    /// The other side may then count three members where this peer counts two, so this peer
    /// must not certify a removal alone. The wait is bounded, and a pending that has not
    /// reopened does not count: "Membership epochs during a reactivation" in
    /// `docs/specs/coordinated-removal.md`.
    #[cfg(feature = "hot-join")]
    pub(super) fn coordinated_drop_rejoin_may_widen_epoch(&self) -> bool {
        self.hot_join.npeer.is_some()
            || self
                .hot_join
                .pending_reactivation
                .as_ref()
                .is_some_and(|pending| pending.reopened)
    }

    /// Closes a reopened attempt whose coordinator is gone, as committed or aborted by
    /// [`Self::npeer_attempt_commit_evidence`]. `JoinCommitted` can no longer arrive, so
    /// this peer's own removal of the coordinator would wait forever.
    ///
    /// Missing evidence does not prove an abort. If the coordinator did commit, the joiner
    /// fails closed: that loses the joiner, but does not split the membership.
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

    /// Holds a one-member participant set while a rejoin can still widen this peer's epoch
    /// (#1022). Returns the participants to certify with, or `None` if the removal must
    /// wait in the queue.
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

    /// The agreed membership epoch: one voter per endpoint (its lowest handle), without
    /// reserved and certified-dropped slots.
    ///
    /// An unreachable slot still counts, or the two sides of a partition would derive
    /// different quorums (#504). All inputs are shared by all peers, except, normally for a
    /// few round trips, during an N-peer reactivation (#1006). That cannot split the
    /// membership while both views have three members or more and differ by one slot; a
    /// smaller view waits ([`Self::coordinated_drop_rejoin_may_widen_epoch`], #1022).
    pub(super) fn coordinated_drop_membership_epoch(&self) -> Vec<u16> {
        // alloc-bound: at most one entry per configured player slot.
        let mut epoch = Vec::new();
        if let Some(local_participant) = self
            .player_reg
            .local_player_handles_iter()
            .filter_map(|handle| u16::try_from(handle.as_usize()).ok())
            .min()
        {
            epoch.push(local_participant);
        }
        // Reports are per endpoint, so other handles would be voters that can never report.
        for endpoint in self.player_reg.remotes.values() {
            // Not the progress of a serve: peers see it at different times and would derive
            // different quorums.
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

    pub(super) fn report_has_authority(
        participant: u16,
        participants: &[u16],
        acting: Option<u16>,
    ) -> bool {
        participants.first().copied() == Some(participant) || acting == Some(participant)
    }

    /// A peer's goodbye is exempt from the automatic admission checks, so its intent is
    /// explicit.
    pub(super) fn timeout_drop_is_automatic(peer_sent_goodbye: bool) -> bool {
        !peer_sent_goodbye
    }

    pub(super) fn status_table_is_clean(len_matches: bool, all_connected: bool) -> bool {
        len_matches && all_connected
    }

    pub(super) fn endpoint_requires_disconnect_fold(running: bool, has_disconnect: bool) -> bool {
        !running || has_disconnect
    }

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

    #[cfg(feature = "hot-join")]
    pub(super) fn hot_join_in_flight(
        joining: bool,
        served: Option<PlayerHandle>,
        reactivating: Option<PlayerHandle>,
        handle: PlayerHandle,
    ) -> bool {
        joining || served == Some(handle) || reactivating == Some(handle)
    }

    /// The participants for dropping `targets`: the membership epoch minus the targets.
    ///
    /// It must not depend on what this peer can reach, even before the first `Running`: a
    /// peer that runs already validates a prepare against the epoch, and would discard any
    /// other set.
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

    /// The generation a drop certificate uses for one slot. Every survivor advances
    /// `canonical` equally; [`ConnectionStatus::epoch`] also counts a survivor's own
    /// reopens and abort retries.
    pub(super) fn coordinated_drop_generation(
        status: ConnectionStatus,
        canonical: Option<u16>,
    ) -> u16 {
        canonical.unwrap_or(status.epoch)
    }

    /// Whether a target generation is acceptable here. A connected target may be one behind
    /// the sender's view, because the sender may have seen the disconnect first.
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
            // A survivor that reopened the slot but missed `JoinCommitted` is in the next
            // era already. A drop of that live endpoint proves the commit, so compare with
            // the generation it leads to.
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
        // The new player's inputs are a new history, without a freeze term in the checksum
        // basis.
        self.checksum_basis.release(handle, activation_frame);
        // An intent against the slot's former player.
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
        // A committed drop ends any reactivation of its slot. One that has not reopened
        // must close too, or it keeps the slot frozen and blocks another coordinator's
        // directive.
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
            // The drop proves that a reopened attempt committed. One that never reopened
            // changed nothing, and a restore would freeze the queue again just before the
            // drop does so at its own cut.
            if reopened {
                self.close_unheard_reopened_attempt(true);
            } else if let Some(pending) = self.hot_join.pending_reactivation.take() {
                self.record_closed_npeer_attempt(
                    pending.handle,
                    pending.coordinator_addr,
                    pending.frame,
                );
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

    /// Whether every `missing` participant is the coordinator that an acting one replaced,
    /// or locally unresponsive.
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

    /// Restarts the failover grace of `operation`. A report can arrive before its prepare,
    /// so this needs no active attempt.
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

    /// When the coordinator was last heard for `operation`. Attempts and fallback
    /// candidates keep their own time, so an eviction from this bounded journal never looks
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

    pub(super) fn coordinated_drop_silent_since(
        heard_at: Option<web_time::Instant>,
        now: web_time::Instant,
    ) -> bool {
        heard_at.is_none_or(|heard_at| {
            now.saturating_duration_since(heard_at) >= COORDINATED_DROP_FALLBACK_GRACE
        })
    }

    /// Keeps a prepare from another participant for the failover window; only the
    /// lowest-sorting one.
    pub(super) fn coordinated_drop_note_fallback_prepare(&mut self, prepare: DropPrepare) {
        if self.coordinated_drop.active.is_some() {
            return;
        }
        let now = self.coordinated_drop_now();
        let coordinator_heard_at = self.coordinated_drop_last_coordinator_heard(prepare.operation);
        if let Some(existing) = self.coordinated_drop.fallback_prepare.as_mut() {
            // Not for an equal one either: a retransmission must not postpone the fallback.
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

    /// What every attempt at one removal shares. Keys the closed-cut watermarks.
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

    /// Whether this endpoint has seen `operation`. A corroborated commit for one it has not
    /// seen removed or omitted this session.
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

    /// Whether `operation` exactly matches a closed one. A lower sequence can still be a
    /// live attempt, and a rejoined coordinator's new generation must not be suppressed by
    /// its predecessor's history.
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

    /// Remembers a closed operation for each target handle.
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
            // alloc-bound: at most `num_players` handles, each trimmed to `2 * num_players`
            // below.
            history.push_back(TerminalTargetWatermark {
                target_set_digest: operation.target_set_digest,
                participant_set_digest: operation.participant_set_digest,
                coordinator_generation: operation.coordinator_generation,
                generation: target.generation,
                sequence: operation.sequence,
                terminal_epoch: operation.terminal_epoch,
            });
            // The terminal epoch stops an older replay (#516).
            let bound = self.num_players.saturating_mul(2).max(1);
            while history.len() > bound {
                history.pop_front();
            }
        }
    }

    /// Whether a stored epoch entry still names exactly the handles of one remote endpoint.
    /// Any other can never pass validation again, so it can be reclaimed. Epochs carry
    /// across generations.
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

    /// The next acceptable terminal epoch, or zero without any state. Another coordinator
    /// generation is another epoch space, not a lower value in this one.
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

    /// Records that an operation consumed an epoch, so that the space accepts `next` from
    /// now on. Each coordinator generation has its own space, or the eras around a rejoin
    /// could swallow each other.
    ///
    /// Fails if the bounded table is full: refusing the operation is safer than reusing an
    /// epoch.
    pub(super) fn coordinated_drop_record_epoch(
        &mut self,
        operation: DropOperationId,
        targets: &[DropTarget],
        next: u32,
    ) -> Result<(), DropAbortReason> {
        // alloc-bound: at most `num_players` targets; `capacity` bounds the table.
        let mut copied = Vec::new();
        copied
            .try_reserve_exact(targets.len())
            .map_err(|_err| DropAbortReason::ResourceLimit)?;
        copied.extend_from_slice(targets);
        // A delayed artifact of an old generation must not create an epoch space.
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

    /// Whether a validated prepare passes the terminal-epoch gate. The authority requires
    /// its exact next epoch and answers any other with the right one. A participant
    /// discards an older one as a replay.
    ///
    /// An acting fallback that hot-joined after the coordinator's earlier operations has no
    /// state for them. It adopts the epoch, up to
    /// [`crate::sessions::terminal_epoch::MAX_ADOPTED_EPOCH`], or it would reject a
    /// legitimate retry forever.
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

    /// Remembers a closed operation, so that its replayed messages are ignored. Bounded,
    /// because peers can drive this every poll.
    pub(super) fn coordinated_drop_close_operation(&mut self, operation: DropOperationId) {
        self.coordinated_drop.closed.push_back(operation);
        while self.coordinated_drop.closed.len() > self.num_players {
            self.coordinated_drop.closed.pop_front();
        }
    }

    /// Remembers a prepare that lost, so that its retransmissions are answered with another
    /// abort.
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
        // Before trimming: a failed allocation must not evict an entry.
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

    /// Sends a prepare to the operation's participants. A copy that is not from the
    /// coordinator is only relayed to it, not admitted. So a removal survives a lost link
    /// between requester and coordinator, and cannot open a conflicting attempt.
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

    pub(super) fn coordinated_drop_send_prepare_direct(
        &mut self,
        prepare: DropPrepare,
        participant: u16,
    ) {
        self.coordinated_drop_send_control_to(participant, DropControlMessage::Prepare(prepare));
    }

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

    /// Answers a message for a rejected operation with another abort. Returns whether it
    /// was one.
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

    /// Broadcasts a commit, also to the target. One that is still alive must learn that its
    /// inputs were frozen, or it plays on with a history that the survivors dropped. It
    /// halts once enough copies agree
    /// ([`Self::coordinated_drop_unseen_commit_corroborated`]).
    pub(super) fn coordinated_drop_broadcast_commit(&mut self, message: DropControlMessage) {
        for endpoint in self.player_reg.remotes.values_mut() {
            if endpoint.is_running() {
                endpoint.send_drop_control_message(message.clone());
            }
        }
    }

    /// Sends a certificate again to targets that have not acknowledged it, until the retry
    /// deadline. It goes directly to the socket, because a disconnected endpoint drops
    /// control messages.
    ///
    /// It must stop when the endpoint leaves `Disconnected`: after a hot-join re-arm a new
    /// peer may be at the address, and the former player's certificate could halt it.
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
            // Re-armed, shut down, or gone.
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

    /// A target acknowledged its own certificate. That only stops the retransmission, so a
    /// false one is harmless.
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
        // An endpoint acknowledges with its smallest handle, and an entry may be keyed by
        // another. So match the address.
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

    /// Acknowledges a certificate for an operation this endpoint never saw, which is how a
    /// live removed target learns that it left the match.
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
                history: DropHistory::NONE,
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
        // value.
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
            // With nothing confirmed, missing history reports an empty receipt, and the
            // backfill installs the real one. If frame 0 was confirmed without history,
            // write its default input now: under a later cut the overlap check then finds a
            // difference (#945).
            //
            // A reactivated slot without inputs reports `F - 1` as held, the last frame its
            // floor serves. Otherwise a slot that died before its input at `F` arrived
            // leaves only empty receipts, and the drop fails closed (#964). "A target
            // without inputs" in `docs/specs/coordinated-removal.md` has the argument.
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
            // What another survivor handed over in an earlier attempt may be false, so this session
            // does not claim to have it (#1317).
            let handed_over = self.removal_handed_over_from(std::slice::from_ref(target));
            let contiguous_through = handed_over.map_or(contiguous_through, |from| {
                contiguous_through.min(from.saturating_sub(1))
            });
            let available_from = available_from.min(contiguous_through);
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
            history: DropHistory::NONE,
        })
    }

    /// Whether another live endpoint can witness an automatic drop of `target_addr`.
    /// Without one, isolated endpoints could each certify a different history.
    pub(super) fn coordinated_drop_has_independent_witness(
        &self,
        target_addr: &T::Address,
    ) -> bool {
        self.player_reg
            .remotes
            .iter()
            .any(|(addr, endpoint)| addr != target_addr && endpoint.is_running())
    }

    /// Whether the reachable members are a strict majority of the epoch, which an automatic
    /// timeout needs to start a drop. In a symmetric partition both sides have a witness,
    /// but only one can have a majority.
    ///
    /// A silent peer still counts in the epoch. A timed-out endpoint may recover, but it
    /// could not have answered the certificate that is judged now.
    pub(super) fn automatic_drop_survivor_quorum_met(&self, target: PlayerHandle) -> bool {
        if u16::try_from(target.as_usize()).is_err() {
            return false;
        }
        // The target's voter may be another of its handles, so exclude the whole address.
        let target_addr = match self.player_reg.handles.get(&target) {
            Some(PlayerType::Remote(addr)) => Some(addr),
            Some(PlayerType::Local) | Some(PlayerType::Spectator(_)) | None => None,
        };
        // The target stays in the denominator: an even split must not become "2 of 3".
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

    /// A strict majority of the epoch **before** the removal, target included (#980). With
    /// only the survivors, both halves of an even split could remove each other. Of two
    /// members, the one survivor is enough.
    pub(super) fn coordinated_drop_quorum(participants_len: usize) -> usize {
        removal_certificate_quorum(participants_len)
    }

    /// The lowest participant, which every participant can derive.
    pub(super) fn coordinated_drop_coordinator(participants: &[u16]) -> Option<u16> {
        participants.first().copied()
    }

    /// Whether `participant` is gone for this session, so that a decision may leave it out.
    /// An endpoint that still synchronizes is slow, not gone (#1128): left out, its peer
    /// would hold no certificate, fail closed on the gossiped disconnect, and leave the
    /// survivors waiting for its inputs.
    pub(super) fn coordinated_drop_participant_unresponsive(
        player_reg: &PlayerRegistry<T>,
        participant: u16,
    ) -> bool {
        Self::coordinated_drop_remote_endpoint_is(player_reg, participant, |endpoint| {
            endpoint.has_stopped() || endpoint.has_reported_disconnect()
        })
    }

    /// Whether `donor` cannot send backfill now. Unlike
    /// [`Self::coordinated_drop_participant_unresponsive`] this passes over a donor that
    /// still synchronizes.
    pub(super) fn coordinated_drop_donor_unreachable(
        player_reg: &PlayerRegistry<T>,
        donor: u16,
    ) -> bool {
        Self::coordinated_drop_remote_endpoint_is(player_reg, donor, |endpoint| {
            !endpoint.is_running() || endpoint.has_reported_disconnect()
        })
    }

    /// Whether the endpoint of `participant` is missing or matches `condition`. The local
    /// participant never counts; a handle that is not a player always does.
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
    /// A silent participant is excused only after its `disconnect_timeout`, which can come
    /// later (#984). So each one extends the deadline to that verdict plus
    /// [`COORDINATED_DROP_FALLBACK_GRACE`], but only if those who still answer can form the
    /// quorum and pick the cut. "Waiting for a silent participant" in
    /// `docs/specs/coordinated-removal.md` has the details.
    ///
    /// Confirmation is held meanwhile. Safety does not depend on the deadline.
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
        // Someone must still be able to pick the cut.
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

    /// Whether the coordinator may pick a cut on a bare quorum.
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

    /// Starts a coordinated drop that this peer itself wants, `automatic` if it came from
    /// the timeout path. The request and its origin are recorded, so that one that loses to
    /// another operation is queued again (#1125) and keeps its quorum check (#1221).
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

    pub(super) fn start_coordinated_drop(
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

        // A joiner's epoch is not canonical before its snapshot, so an explicit intent
        // waits (#749).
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
        // No other peer checks a one-member certificate, and another may already count one
        // more member (#1022).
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
        // Every survivor derives the same coordinator and first sequence, so simultaneous
        // requests for one endpoint become one operation.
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
        // Peers ignore a closed identity, and its stale aborts would look like the retry's
        // own. So take the next free sequence; the per-target history also covers those
        // that left `closed` (#512).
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
            // At the authority, proposing is admitting. Any other requester waits for
            // evidence from the authority, whose own prepare must stay acceptable.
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
        // If the prepare was seen before, keep its time: a valid takeover may be in flight.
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
        let first_try_at = Some(self.removal_first_try(prepare.operation, now));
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
            trust: crate::sessions::coordinated_drop::RemovalTrust {
                first_try_at,
                ..Default::default()
            },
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

    /// Drops one artifact of a peer. That is always safe, because it only fails to
    /// contribute to a certificate, while failing closed would let one peer halt the match
    /// (#505).
    pub(super) fn coordinated_drop_discard_artifact(artifact: &str, reason: DropAbortReason) {
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::NetworkProtocol,
            "Discarding peer-controlled coordinated-drop {} artifact: {:?}; the session keeps its local state",
            artifact,
            reason
        );
    }

    /// Caps confirmation at the cut of an `attempt` that this halting session gives up: the
    /// survivors may still apply it, and this session never re-simulates the frames after
    /// it (#1138).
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

    /// Whether a removal that lost its attempt still has a reason to run here (#1125): the
    /// target is connected here, and this peer either asked for its removal or has lost it
    /// itself.
    ///
    /// The attempt may come from a peer that the winning commit removed. Without this
    /// check, one link failing in both directions would remove both of its peers. A dead
    /// target is still removed, because every survivor times out on it.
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
        // An attempt names the endpoint by its first handle; the request may name another.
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

    /// Whether the removal of `target`'s endpoint stays automatic. A timeout or the
    /// application may have named any of its handles. One explicit request makes it
    /// explicit, but before the hot-join import one automatic request keeps it automatic.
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

    /// Queues a removal that lost its attempt again, if
    /// [`Self::coordinated_drop_requeue_stands`]. An automatic one must stay automatic: as
    /// an explicit one it would skip the majority check, and the last of two members would
    /// certify it alone (#1221).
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

    /// Whether a prepare names one endpoint's handles and the current survivors. A deferred
    /// one may name a peer that was removed since, and would wait for it.
    pub(super) fn coordinated_drop_prepare_matches_current_membership(
        &self,
        prepare: &DropPrepare,
    ) -> bool {
        self.coordinated_drop_targets_are_one_endpoint(&prepare.targets)
            && self.coordinated_drop_participants(&prepare.targets) == prepare.participants
    }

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
        // A subset would open a second sequence space for one handle.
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
        // A forged coordinator must not open a second authority for the same participants.
        prepare.participants.first().copied() == Some(prepare.operation.coordinator)
    }

    pub(super) fn coordinated_drop_validate_prepare(&self, prepare: &DropPrepare) -> bool {
        if !self.coordinated_drop_prepare_is_canonical(prepare) {
            return false;
        }
        // No honest coordinator gets this far, and the next number must exist.
        if prepare.operation.terminal_epoch > crate::sessions::terminal_epoch::MAX_ADOPTED_EPOCH {
            return false;
        }
        // Any other participant list would let one peer choose who certifies a removal.
        if !self.coordinated_drop_prepare_matches_current_membership(prepare) {
            return false;
        }
        // An older coordinator generation is a stale replay. One ahead is acceptable: the
        // coordinator may have seen its own rejoin first.
        let coordinator_handle = PlayerHandle::new(usize::from(prepare.operation.coordinator));
        if !self.coordinated_drop_target_generation_acceptable(
            coordinator_handle,
            prepare.operation.coordinator_generation,
        ) {
            return false;
        }
        // The players of one machine leave and join together. A mix would hide that two requests
        // are about the same removal (`removal_is_same`).
        let ahead = |target: &DropTarget| {
            let handle = PlayerHandle::new(usize::from(target.handle));
            self.local_coordinated_drop_generation(handle) != Some(target.generation)
        };
        if prepare.targets.iter().any(ahead) && !prepare.targets.iter().all(ahead) {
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

    /// `acting` is set only by [`Self::drive_coordinator_fallback`], once the coordinator
    /// was silent for the grace. It must be the operation's fallback coordinator, and
    /// `source` too.
    pub(super) fn coordinated_drop_accept_prepare_with_act(
        &mut self,
        prepare: DropPrepare,
        source: Option<u16>,
        acting: Option<u16>,
    ) -> Result<(), DropAbortReason> {
        self.removal_note_rival(&prepare, source);
        self.removal_follow_fallback(&prepare, source);
        // Before the terminal history: a superseded operation is in both, and only this one
        // sends another abort.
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
        // Outlives the `closed` journal, so that a replay cannot reopen an attempt (#512).
        // The comparator handles any other sequence, even a lower one.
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
            // Another target set under the active identity must not fence other handles.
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
                let coordinator_failed = Self::removal_coordinator_failed(active, now);
                let fallback = fallback_coordinator(&active.participants);
                let adopt_fallback = acting.is_none()
                    && active.acting_coordinator.is_none()
                    && coordinator_failed
                    && source == fallback
                    && active.participants.len() >= 3;
                let acting = acting.or_else(|| adopt_fallback.then_some(fallback).flatten());
                let is_deterministic_coordinator =
                    active.participants.first().copied() == Some(active.local_participant);
                if adopt_fallback && !is_deterministic_coordinator {
                    Self::removal_forget_cut(active);
                }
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
            // An echo from another participant must not advance the epoch before the
            // authority admits the operation.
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
            // Ignoring it only stops this endpoint from taking part (#505).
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
        // At a participant only the coordinator's copy opens an attempt, except in a
        // takeover. Otherwise, under loss, disjoint removals could win on different subsets.
        let Some(coordinator) = Self::coordinated_drop_coordinator(&prepare.participants) else {
            Self::coordinated_drop_discard_artifact("prepare", DropAbortReason::GenerationChanged);
            return Ok(());
        };
        if let Some(acting) = acting {
            // The coordinator never yields to its fallback.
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
            // For the failover window. The acting authority is the fallback, not the sender
            // of this copy.
            if source.is_some_and(|source| prepare.participants.contains(&source)) {
                self.coordinated_drop_note_fallback_prepare(prepare.clone());
            }
            // The coordinator may have no direct link to the requester. The fallback gets a
            // copy so that its silence window starts now, even if its own link to the
            // requester is broken.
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
            self.coordinated_drop.fallback_prepare = None;
        }

        // The authority answers a wrong epoch with its next one, so a requester that missed
        // a close can retry. A participant discards an older one as a replay (#516).
        if !self.coordinated_drop_admit_epoch(&prepare, local_participant, coordinator, acting) {
            return Ok(());
        }
        let rival = self.coordinated_drop.active.as_ref().is_some_and(|active| {
            let mut targets = active.targets.iter().map(|it| it.handle);
            targets.any(|it| prepare.participants.contains(&it))
        });
        if let Some(active) = self.coordinated_drop.active.as_ref() {
            if active.phase == CoordinatedDropPhase::Committed {
                if !self
                    .coordinated_drop
                    .deferred_prepares
                    .iter()
                    .any(|pending| pending.prepare.operation == prepare.operation)
                {
                    if self.coordinated_drop.deferred_prepares.len() >= self.num_players {
                        // Failing closed would let a flooding peer halt the coordinator,
                        // and honest traffic can reach the bound too (#1034). The requester
                        // sends it again every poll.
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
            // The authority admits one operation at a time, so its newer epoch proves that
            // the active one is closed, whatever the identity order says. A peer's proposal
            // only guesses the next epoch and does not count.
            //
            // An acting fallback never gets here: no candidate outlives the start of an
            // attempt.
            let authority_source = source == Some(prepare.operation.coordinator);
            // An epoch says nothing about another target set or era. Compare handles,
            // because the digest also covers the generation.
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
                // The proposal consumed no epoch. One past it would fence the authority's
                // own queued retry for that target (#519).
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
            // A coordinator that starts again and again must not hold up the removal (#1305).
            let too_late =
                same_epoch_space && Self::removal_is_decided(active, self.coordinated_drop_now());
            if too_late || active.phase != CoordinatedDropPhase::Inventory {
                // A peer must not end an attempt that already left inventory (#505). It can
                // retry.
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

        // Before installing the attempt, so that a failure leaves no operation with an
        // unconsumed epoch.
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
        let first_try_at = Some(self.removal_first_try(prepare.operation, now));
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
            trust: crate::sessions::coordinated_drop::RemovalTrust {
                first_try_at,
                rival,
                ..Default::default()
            },
        });
        self.coordinated_drop_broadcast(DropControlMessage::Report(report), &prepare.targets);
        Ok(())
    }

    pub(super) fn coordinated_drop_accept_report_from(
        &mut self,
        report: DropReport,
        source: Option<u16>,
    ) -> Result<(), DropAbortReason> {
        // Before any journal or participant check: the sender may be neither a participant
        // nor a target, and the operation may be in the rejected journal.
        if report.stage == DropReportStage::TargetAck {
            let _ = self.coordinated_drop_accept_target_ack(&report, source);
            return Ok(());
        }
        self.removal_note_vote_elsewhere(&report, source);
        self.removal_answer_other_vote(&report, source);
        if self.coordinated_drop_reject_retransmission(report.operation) {
            return Ok(());
        }
        if source == Some(report.operation.coordinator) {
            self.coordinated_drop_record_coordinator_heard(report.operation);
            // A report for another operation says nothing about this one's failover grace.
            let candidate_matches = self
                .coordinated_drop
                .fallback_prepare
                .as_ref()
                .is_some_and(|candidate| candidate.prepare.operation == report.operation);
            if candidate_matches {
                self.coordinated_drop.fallback_prepare = None;
            }
        }
        if report.stage == DropReportStage::Committed && report.receipts.is_empty() {
            return self.coordinated_drop_accept_committed(report, source);
        }
        let relay_message = report.clone();
        // A participant that missed the commit still sends its Ready. Answer only that
        // endpoint: a broadcast could reach a replacement that never saw the operation.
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
                // The operation number, the cut or the inputs may be others: a dishonest coordinator
                // can tell each survivor something else (#1317).
                .find(|it| {
                    Self::removal_is_same(&it.targets, it.commit.operation, report.operation)
                })
                .cloned();
            if let Some(ClosedCommit {
                commit,
                history,
                proof,
                committed,
                ..
            }) = commit
            {
                let recipient = source.unwrap_or(report.participant);
                // An answer would make it close the removal too early: a late one would find nobody
                // that still hands over inputs.
                if committed.contains(&recipient) {
                    return Ok(());
                }
                // It only commits if it sees that this session has the same inputs.
                let local = self.player_reg.local_player_handles_iter();
                let local = local
                    .filter_map(|it| u16::try_from(it.as_usize()).ok())
                    .min();
                if let Some(participant) = local {
                    let committed = DropReport {
                        operation: commit.operation,
                        participant,
                        stage: DropReportStage::Committed,
                        exposed_confirmed: Frame::NULL,
                        cut: commit.cut,
                        cut_digest: commit.cut_digest,
                        history,
                        receipts: Vec::new(),
                    };
                    self.coordinated_drop_send_control_to(
                        recipient,
                        DropControlMessage::Report(committed),
                    );
                }
                self.coordinated_drop_send_control_to(
                    recipient,
                    DropControlMessage::Commit(commit),
                );
                let other_vote = source == Some(report.participant) && report.cut != commit.cut;
                if let Some(proof) = proof.filter(|_| other_vote) {
                    self.coordinated_drop_send_control_to(
                        recipient,
                        DropControlMessage::Backfill(proof),
                    );
                }
                return Ok(());
            }
        }
        if self.coordinated_drop.active.is_none() {
            return Ok(());
        }
        let now = self.coordinated_drop_now();
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return Ok(());
        };
        if active.operation != report.operation {
            return Ok(());
        }
        if !active.participants.contains(&report.participant) {
            Self::coordinated_drop_discard_artifact("report", DropAbortReason::GenerationChanged);
            return Ok(());
        }
        if self.removal_ignores_relay(report.participant, report.stage, source) {
            return Ok(());
        }
        if report.stage == DropReportStage::Ready {
            self.removal_note_vote(&report, source);
            self.removal_note_history(&report, source);
        }
        if report.stage == DropReportStage::Donor && report.exposed_confirmed.is_valid() {
            self.removal_note_voucher(&report, source);
            return Ok(());
        }
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return Ok(());
        };
        let coordinator_failed = Self::removal_coordinator_failed(active, now);
        let targets = active.targets.clone();
        let mut relay = false;
        match report.stage {
            DropReportStage::Inventory => {
                // The coordinator's cut announcement. It may need a backfill before its own
                // Ready, and without the cut the others would not know what to backfill
                // (deadlock).
                let coordinator_cut_announcement = report.cut.is_valid()
                    && report.cut_digest == 0
                    && report.receipts.is_empty()
                    && report.exposed_confirmed.is_null();
                if coordinator_cut_announcement {
                    let effective = active.effective_coordinator();
                    // This session could never vote for it.
                    if report.cut < active.held_at {
                        return Ok(());
                    }
                    // The latest word of an authority counts until this session has voted.
                    if active.cut.is_some_and(|cut| cut != report.cut)
                        && Self::report_has_authority(
                            report.participant,
                            &active.participants,
                            active.acting_coordinator,
                        )
                        && !Self::removal_forget_cut(active)
                    {
                        return Ok(());
                    }
                    let mut coordinator = effective;
                    if Some(report.participant) != coordinator {
                        let fallback = fallback_coordinator(&active.participants);
                        // A commit can overtake the announcement and stage the same cut
                        // first.
                        let matching_staged_cut = active.cut == Some(report.cut);
                        let may_adopt = active.acting_coordinator.is_none()
                            && Some(report.participant) == fallback
                            && active.participants.first().copied()
                                != Some(active.local_participant)
                            && (matching_staged_cut
                                || (active.cut.is_none() && coordinator_failed));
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
                    // For participants without a link to the coordinator. Repeats are
                    // relayed only if they came directly, so that retries reach everyone
                    // but do not multiply.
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
                        // This participant admitted the prepare late and has confirmed past
                        // the cut. Do not count it, and do not halt a healthy session: it
                        // refuses the commit itself (#542).
                        if report.exposed_confirmed > cut {
                            Self::coordinated_drop_discard_artifact(
                                "report",
                                DropAbortReason::ConflictingHistory,
                            );
                            return Ok(());
                        }
                    }
                    // The first copy from the participant itself replaces one from a relay, which may
                    // be forged (#1317).
                    let first_own = source.is_none_or(|it| it == report.participant)
                        && active.trust.own_inventory.insert(report.participant);
                    let existing = active.reports.get(&report.participant);
                    if existing == Some(&report) {
                        // Nothing new.
                    } else if existing.is_some() && !first_own {
                        Self::coordinated_drop_discard_artifact(
                            "report",
                            DropAbortReason::ConflictingHistory,
                        );
                        return Ok(());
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
                let conflicts = active.cut.is_some_and(|cut| cut != report.cut)
                    || active
                        .ready
                        .digest()
                        .is_some_and(|digest| digest != report.cut_digest);
                if conflicts {
                    // The latest word of an authority counts until this session has voted.
                    if !Self::report_has_authority(
                        report.participant,
                        &active.participants,
                        active.acting_coordinator,
                    ) || !Self::removal_forget_cut(active)
                    {
                        return Ok(());
                    }
                }
                // Only the effective coordinator may choose the cut.
                if active.cut.is_none() {
                    if Some(report.participant) != coordinator {
                        let fallback = fallback_coordinator(&active.participants);
                        let may_adopt = active.acting_coordinator.is_none()
                            && coordinator_failed
                            && Some(report.participant) == fallback
                            && active.participants.first().copied()
                                != Some(active.local_participant);
                        if may_adopt {
                            active.acting_coordinator = fallback;
                        } else {
                            return Ok(());
                        }
                    }
                    if report.cut < active.held_at {
                        return Ok(());
                    }
                    active.cut = Some(report.cut);
                    active
                        .ready
                        .admit(report.participant, report.cut, report.cut_digest, true)
                        .map_err(|_error| DropAbortReason::ConflictingHistory)?;
                    active.phase = CoordinatedDropPhase::Backfill;
                    relay = true;
                } else {
                    let conflicting_authority = Self::report_has_authority(
                        report.participant,
                        &active.participants,
                        active.acting_coordinator,
                    );
                    // The same cut does not mean the same history, so a non-authority
                    // report stays provisional.
                    match active.ready.admit(
                        report.participant,
                        report.cut,
                        report.cut_digest,
                        conflicting_authority,
                    ) {
                        Ok(new_information) => relay |= new_information,
                        Err(_conflict) => {
                            Self::coordinated_drop_discard_artifact(
                                "report",
                                DropAbortReason::ConflictingHistory,
                            );
                            return Ok(());
                        },
                    }
                }
            },
            DropReportStage::Committed => {
                // Handled above, or malformed.
                return Ok(());
            },
            DropReportStage::TargetAck => {
                // Handled above.
                return Ok(());
            },
            DropReportStage::Donor => {
                // `cut` is the earliest frame that the donor can serve. The donor repeats
                // it every poll, so an early copy can be dropped.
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
                let plan = match Self::coordinated_drop_backfill_plan(
                    active.targets.len(),
                    report.cut,
                    cut,
                ) {
                    Ok(plan) => plan,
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
                        // Only the start of the range may change.
                        if report.cut_digest != existing.cut_digest {
                            Self::coordinated_drop_discard_artifact(
                                "report",
                                DropAbortReason::ConflictingHistory,
                            );
                            return Ok(());
                        }
                        if report.cut < existing.start_frame {
                            // The earliest range wins in any order of arrival. Relay it
                            // however it arrived: a node that learned start 8 through a
                            // relay must pass on start 5.
                            active
                                .donor_announcements
                                .insert(report.participant, announcement);
                            reset_backfill_grid(active);
                            relay = true;
                        } else if report.cut == existing.start_frame {
                            // Only a direct repeat, or duplicates would multiply.
                            relay = source == Some(report.participant);
                        }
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
                        // The lowest announcer is the preferred donor.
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

    /// A participant says that it committed: that is its vote, and a copy of the certificate.
    fn coordinated_drop_accept_committed(
        &mut self,
        report: DropReport,
        source: Option<u16>,
    ) -> Result<(), DropAbortReason> {
        let member = self.coordinated_drop.active.as_ref().is_some_and(|active| {
            active.operation == report.operation
                && active.participants.contains(&report.participant)
        });
        if !member {
            return Ok(());
        }
        if self.removal_ignores_relay(report.participant, report.stage, source) {
            self.removal_note_relayed_end(&report);
            return Ok(());
        }
        let commit = DropCommit {
            operation: report.operation,
            cut: report.cut,
            cut_digest: report.cut_digest,
        };
        self.removal_note_vote(&report, source);
        self.removal_note_history(&report, source);
        let author = source.map(|_| report.participant);
        self.coordinated_drop_accept_commit(commit, author)?;
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return Ok(());
        };
        // A vote for another history does not count.
        let mut relay = active.cut == Some(report.cut)
            && active
                .ready
                .admit(report.participant, report.cut, report.cut_digest, false)
                .unwrap_or(false);
        relay |= active.committed_acks.insert(report.participant);
        if relay {
            let targets = active.targets.clone();
            self.coordinated_drop_broadcast(DropControlMessage::Report(report), &targets);
        }
        Ok(())
    }

    /// Whether an abort's target list is safe to use as an epoch key. An empty one stands
    /// for the active attempt's targets.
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
        // The coordinator is authoritative even if this endpoint missed the prepare. The
        // fallback is so without a local attempt only while the coordinator is silent.
        let fallback_authority = if abort.targets.is_empty() {
            false
        } else {
            let participants = self.coordinated_drop_participants(&abort.targets);
            // Never having heard the coordinator is no evidence of silence, and an early
            // abort could fence valid prepares.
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
            // Otherwise one peer could halt the session or poison an epoch.
            Self::coordinated_drop_discard_artifact("abort", abort.reason);
            return;
        }
        // Fence the epoch even without an attempt: the abort may have overtaken its prepare.
        let targets = if !abort.targets.is_empty() {
            abort.targets.clone()
        } else if active_matches {
            self.coordinated_drop
                .active
                .as_ref()
                .map_or_else(Vec::new, |active| active.targets.clone())
        } else {
            // For another operation, so keep the active attempt's epochs.
            Vec::new()
        };
        if !targets.is_empty() {
            // Verbatim: a rejected proposal consumed no epoch, and raising it would walk
            // the requester past the authority.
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
        // The removal is already applied.
        if active_phase == Some(CoordinatedDropPhase::Committed) {
            return;
        }
        // Another survivor finishes it already, or can (#1305).
        let now = self.coordinated_drop_now();
        if self.coordinated_drop.active.as_ref().is_some_and(|active| {
            active.participants.len() > 2
                && active.participants.first().copied() == source
                && Self::removal_is_decided(active, now)
        }) {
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
            // The coordinator will not commit any more, so another survivor can finish. With two
            // survivors there is none.
            match self.coordinated_drop.active.as_mut() {
                Some(active) if active.participants.len() > 2 => {
                    active.trust.coordinator_gave_up = true;
                },
                _ => self.coordinated_drop_fail_closed(abort.reason, false),
            }
        }
    }

    /// Whether `source` is an acting authority that may end the active attempt: a fallback
    /// that this endpoint promoted, or whose coordinator was silent for the grace.
    ///
    /// Never at the coordinator itself (#1004): it does not record hearing itself, so it
    /// looks silent.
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

    /// Whether the locked cut is below what this participant had confirmed. The refusal
    /// must stay local: the others may still apply the cut, and an abort could fence them
    /// (#542).
    pub(super) fn coordinated_drop_local_hold_violation(&self) -> bool {
        self.coordinated_drop
            .active
            .as_ref()
            .is_some_and(|active| active.cut.is_some_and(|cut| cut < active.held_at))
    }

    /// Like [`Self::coordinated_drop_local_hold_violation`], for a commit that arrives
    /// before `active.cut` is locked.
    pub(super) fn coordinated_drop_commit_below_held_at(&self, commit: &DropCommit) -> bool {
        self.coordinated_drop
            .active
            .as_ref()
            .is_some_and(|active| commit.cut < active.held_at)
    }

    pub(super) fn coordinated_drop_mark_ready(&mut self) -> Result<(), DropAbortReason> {
        let now = self.coordinated_drop_now();
        let (participant, targets, cut, held_at) = {
            let active = self
                .coordinated_drop
                .active
                .as_ref()
                .ok_or(DropAbortReason::ParticipantLost)?;
            (
                active.local_participant,
                active.targets.clone(),
                active.cut.ok_or(DropAbortReason::MissingHistory)?,
                active.held_at,
            )
        };
        // The cut may be older than this participant's admission. It must not witness a
        // rewind of frames that it reported as final (#542).
        if cut < held_at {
            return Err(DropAbortReason::ConflictingHistory);
        }
        let digest = self.coordinated_drop_cut_digest(&targets, cut)?;
        let active = self.coordinated_drop.active.as_ref();
        let history = active.map_or(DropHistory::NONE, |it| self.removal_own_history(it, cut));
        let active = self
            .coordinated_drop
            .active
            .as_mut()
            .ok_or(DropAbortReason::ParticipantLost)?;
        let shown = Shown {
            cut,
            history,
            direct: true,
        };
        active.trust.shown.insert(participant, shown);
        let stage = DropReportStage::Ready;
        let report = Self::removal_vote_report(active, participant, stage, cut, digest);
        // A donor whose digest differs announced another history.
        active
            .donor_announcements
            .retain(|_, announcement| announcement.cut_digest == digest);
        // This session's own inputs beat anybody's word about them.
        if active.ready.digest().is_some_and(|it| it != digest) {
            active.ready = ReadyTranscripts::default();
            active.pending_commit = None;
        }
        active
            .ready
            .admit(participant, cut, digest, true)
            .map_err(|_conflict| DropAbortReason::ConflictingHistory)?;
        active.phase = CoordinatedDropPhase::Ready;
        active.trust.voted_at = Some(now);
        self.coordinated_drop_broadcast(DropControlMessage::Report(report), &targets);
        Ok(())
    }

    pub(super) fn coordinated_drop_apply_commit(
        &mut self,
        commit: DropCommit,
    ) -> Result<(), DropAbortReason> {
        let (target_addr, targets, local_participant, history) = {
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
                || !self.removal_votes_suffice()
                || active.phase != CoordinatedDropPhase::Ready
            {
                return Err(DropAbortReason::ConflictingHistory);
            }
            // It would rewind confirmed frames (#542).
            if commit.cut < active.held_at {
                return Err(DropAbortReason::ConflictingHistory);
            }
            (
                active.target_addr.clone(),
                active.targets.clone(),
                active.local_participant,
                active
                    .trust
                    .shown
                    .get(&active.local_participant)
                    .map_or(DropHistory::NONE, |it| it.history),
            )
        };
        for target in &targets {
            let handle = PlayerHandle::new(usize::from(target.handle));
            // A target that is already disconnected here may have timed out meanwhile, and
            // still needs its fence.
            if !self.coordinated_drop_target_generation_acceptable(handle, target.generation) {
                return Err(DropAbortReason::GenerationChanged);
            }
        }

        #[cfg(feature = "hot-join")]
        {
            // First, or a delayed `JoinCommitted` could take the new fence for the old
            // era's and remove it.
            self.close_reactivation_for_drop_targets(&targets);
        }

        // First, so that a late replay can never reopen an attempt on a reused slot.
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
        // Before the disconnect below, because only a running endpoint sends control
        // messages.
        self.coordinated_drop_broadcast_commit(DropControlMessage::Commit(commit));
        // Now, because a hot-join re-arm in this same call replaces the queue.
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
        // Without the retries, a live target that lost its copy plays on until its own
        // timeout.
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

        // For a slot that was already disconnected, the call above kept the lower frame.
        for target in &targets {
            let handle = PlayerHandle::new(usize::from(target.handle));
            if let Some(status) = self.local_connect_status.get_mut(handle.as_usize()) {
                status.last_frame = commit.cut;
            }
            self.sync_layer.set_frozen_value_at(handle, commit.cut);
        }

        // Another survivor may have received more, so this one may have simulated the cut
        // from a prediction. Re-simulate the cut itself: the state after it already
        // contains that (#473).
        self.arm_certified_cut_resimulation(self.sync_layer.current_frame(), commit.cut);

        for target in &targets {
            let handle = PlayerHandle::new(usize::from(target.handle));
            self.coordinated_drop
                .membership_generations
                .insert(handle, target.generation);
            self.coordinated_drop.certified_dropped.insert(handle);
            self.coordinated_drop.handed_over.remove(&handle);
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
            history,
            receipts: Vec::new(),
        };
        self.coordinated_drop_broadcast(DropControlMessage::Report(committed_report), &targets);
        if let Some(active) = self.coordinated_drop.active.as_mut() {
            active.phase = CoordinatedDropPhase::Committed;
            active.pending_commit = Some(commit);
            active.committed_acks.insert(local_participant);
        }

        // Last: a failed application must never answer a retry with a certificate that is
        // not installed.
        let proof = self.coordinated_drop.active.as_ref();
        let proof = proof.and_then(|active| self.removal_proof(active, commit.cut));
        self.coordinated_drop_record_closed_commit(ClosedCommit {
            commit,
            targets,
            history,
            proof,
            committed: std::collections::BTreeSet::new(),
        });

        Ok(())
    }

    /// Makes the next advance re-simulate `cut`, whose certified value may replace a
    /// prediction, and discards checksums from there on. Returns `false` if the session has
    /// not simulated it yet.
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

    /// Takes over from a coordinator that was silent for the grace: admits the kept
    /// prepare, or promotes this session in its active attempt. The coordinator's messages
    /// restart the window. Quorum, cut, transcript, and commit checks stay the same.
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
                // Whoever sent the prepare, the acting authority is the fallback. A
                // rejected candidate must not fail the session closed.
                if self
                    .coordinated_drop_accept_prepare_with_act(candidate.prepare, acting, acting)
                    .is_ok()
                {
                    if !already_acting
                        && self
                            .coordinated_drop
                            .active
                            .as_ref()
                            .is_some_and(acting_locally)
                    {
                        self.metrics.record_coordinated_drop_takeover();
                    }
                    // The deadline runs from the first copy. `Ok` also covers a deferred or
                    // discarded prepare, so check the operation (#1054).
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
            let heard = |it: &u16| Self::removal_hears(&self.player_reg, *it, now);
            active.acting_coordinator.is_none()
                && (active.quorum < active.participants.len()
                    || active.participants.first().is_some_and(heard))
                && Self::removal_coordinator_failed(active, now)
                && fallback_coordinator(&active.participants) == Some(active.local_participant)
        });
        if promote {
            let candidate = self
                .coordinated_drop
                .active
                .as_ref()
                .map(|active| (active.operation, active.targets.clone()));
            if let Some((operation, targets)) = candidate {
                // Before taking the role: the authority never admitted a fallback's own
                // request, so a retry after an abort would reuse the epoch and be stale. If
                // this fails, the deadline decides.
                let recorded = operation.terminal_epoch.checked_add(1).is_some_and(|next| {
                    self.coordinated_drop_record_epoch(operation, &targets, next)
                        .is_ok()
                });
                if recorded {
                    if let Some(active) = self.coordinated_drop.active.as_mut() {
                        Self::removal_forget_cut(active);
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
        // A certificate outlives its attempt.
        self.drive_target_commit_retries();
        // The confirmed frontier of a halted session is frozen, and its Ready could let
        // others apply a cut that it can never apply. No abort: another survivor may have
        // applied it already.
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
            // Before the import, take an automatic intent first: a teardown must not wait
            // for the snapshot.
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
                // The application may have asked for another handle since.
                let automatic = self.coordinated_drop.queued_automatic.remove(&handle)
                    && self.coordinated_drop_recorded_automatic(handle);
                // Another survivor's request or the imported snapshot already removed it.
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
                    // A stale timeout must not fail the session closed while the slot is
                    // reserved or rejoining.
                    #[cfg(feature = "hot-join")]
                    if self.coordinated_drop_slot_join_in_flight(handle)
                        || self.hot_join.reserved_slots.contains(&handle)
                    {
                        return;
                    }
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
        // A committed attempt waits for nobody, but keeps a longer deadline it had.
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
                // A participant that reached us through a relay still takes part. At four
                // players the quorum is everyone (#980), so one lost link must not fail the
                // removal. One that still synchronizes has not stopped either (#1128).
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

        // Held confirmation can use up the prediction window, so polls drive this, not
        // frames. Local artifacts go out every poll. Those of others go in slices, or the
        // traffic grows with the square of the players (#543).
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
                .map(|(participant, cut, cut_digest)| {
                    Self::removal_vote_report(
                        active,
                        participant,
                        DropReportStage::Ready,
                        cut,
                        cut_digest,
                    )
                })
                .collect();
            let relayed_backfills: Vec<_> = active.relayed_backfill.values().cloned().collect();
            let local_inventory = active.reports.get(&local_participant).cloned();
            let local_ready = active
                .ready
                .locked_transcripts()
                .find(|(participant, _, _)| *participant == local_participant)
                .map(|(participant, cut, cut_digest)| {
                    Self::removal_vote_report(
                        active,
                        participant,
                        DropReportStage::Ready,
                        cut,
                        cut_digest,
                    )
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
                        DropControlMessage::Report(Self::removal_vote_report(
                            active,
                            participant,
                            DropReportStage::Ready,
                            cut,
                            cut_digest,
                        ))
                    }),
            );
            relay_journal.extend(
                active
                    .relayed_backfill
                    .values()
                    .map(|backfill| DropControlMessage::Backfill(backfill.clone())),
            );
            let own_vote = Self::removal_vote_report(
                active,
                local_participant,
                DropReportStage::Ready,
                cut.unwrap_or(Frame::NULL),
                cut_digest.unwrap_or_default(),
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
                                history: DropHistory::NONE,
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
                                stage: DropReportStage::Ready,
                                cut,
                                cut_digest,
                                ..own_vote.clone()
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
                                stage: DropReportStage::Committed,
                                cut,
                                cut_digest,
                                ..own_vote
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
                                stage: DropReportStage::Committed,
                                cut,
                                cut_digest,
                                ..own_vote.clone()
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
                                history: DropHistory::NONE,
                            }),
                            &targets,
                        );
                    }
                }
                if phase == CoordinatedDropPhase::Ready {
                    if let (Some(cut), Some(cut_digest)) = (cut, cut_digest) {
                        self.coordinated_drop_broadcast(
                            DropControlMessage::Report(DropReport {
                                stage: DropReportStage::Ready,
                                cut,
                                cut_digest,
                                ..own_vote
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
                let closed = self.coordinated_drop.active.take();
                let mut commits = self.coordinated_drop.closed_commits.iter_mut();
                let commit = commits.find(|it| it.commit.operation == operation);
                if let Some((commit, closed)) = commit.zip(closed) {
                    // `committed_acks` may hold a relayed word, which may be forged.
                    let spoke = closed.trust.spoke.iter();
                    let spoke = spoke.filter(|it| it.1 == DropReportStage::Committed);
                    commit.committed = spoke.map(|it| it.0).collect();
                }
            } else {
                self.removal_vouch();
                self.removal_help_after_commit();
            }
            return;
        }

        self.removal_drop_empty_claims();
        self.removal_drop_useless_donor();
        let choose_cut = self
            .coordinated_drop
            .active
            .as_ref()
            .is_some_and(|attempt| {
                let trusted =
                    |report: &&DropReport| !attempt.trust.distrusted.contains(&report.participant);
                if attempt.cut.is_some()
                    || attempt.reports.values().filter(trusted).count()
                        < Self::removal_votes_needed(attempt)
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
                let late = Self::removal_waited(Some(attempt.started_at), now);
                attempt.reports.len() == attempt.participants.len()
                    || missing_ok
                    || attempt.participants.iter().all(|participant| {
                        attempt.reports.contains_key(participant)
                            || self.removal_may_leave_out(*participant, late, now)
                    })
            });
        if choose_cut {
            let cut = self.coordinated_drop.active.as_ref().and_then(|attempt| {
                let agreed = Self::removal_agreed_cut(attempt);
                if agreed.is_some() {
                    return agreed;
                }
                Self::removal_shared_cut(attempt)
                    // Another survivor may have committed there already.
                    .map(|cut| std::cmp::max(cut, self.removal_proved_cut(attempt)))
            });
            if let (Some(active), Some(cut)) = (self.coordinated_drop.active.as_mut(), cut) {
                active.cut = Some(cut);
                active.phase = CoordinatedDropPhase::Backfill;
            }
        }

        let deferred_ready_error = self.coordinated_drop.active.as_mut().and_then(|active| {
            let cut = active.cut?;
            // Only transcripts that match the established digest count.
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
        self.removal_vouch();
        if let Err(reason) = self.coordinated_drop_install_backfill() {
            self.coordinated_drop_fail_closed(reason, true);
            return;
        }
        // Somebody still lacks the inputs although a donor was chosen, so that donor may lie.
        let donor = if self.removal_must_help(&targets, required_start, cut) {
            Some(local_participant)
        } else {
            donor
        };
        if let (Some(_), None) = (required_start, donor) {
            // A peer can still receive the missing inputs and announce itself, so wait for
            // the deadline.
            if self.coordinated_drop_local_history_complete(&targets, cut) {
                // Received chunks completed the history.
            } else {
                return;
            }
        }
        if let (Some(start), Some(donor)) = (required_start, donor) {
            // First, so that receivers can attribute the chunks. A donor from the inventory
            // reports needs no announcement.
            if donor == local_participant {
                let announce = inventory_donor != Some(local_participant);
                if let Err(reason) = self.removal_donate(operation, &targets, start, cut, announce)
                {
                    self.coordinated_drop_fail_closed(reason, true);
                    return;
                }
            }
        }
        let should_ready = self.coordinated_drop.active.as_ref().is_some_and(|active| {
            active.phase == CoordinatedDropPhase::Backfill
                && self.coordinated_drop_local_history_complete(&targets, cut)
        });
        if should_ready && !self.removal_vote_must_wait() {
            if let Err(reason) = self.coordinated_drop_mark_ready() {
                let relay = !self.coordinated_drop_local_hold_violation();
                self.coordinated_drop_fail_closed(reason, relay);
                return;
            }
        }

        let commit_ready = self.coordinated_drop.active.as_ref().is_some_and(|active| {
            active.phase == CoordinatedDropPhase::Ready && self.removal_votes_suffice()
        });
        let commit = if commit_ready {
            self.coordinated_drop.active.as_ref().and_then(|active| {
                if let Some(pending) = active.pending_commit {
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
                let late = Self::removal_waited(active.trust.voted_at, now);
                let may_commit = may_commit
                    || active.participants.iter().all(|participant| {
                        active.ready.is_counted(*participant)
                            || self.removal_may_leave_out(*participant, late, now)
                    });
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
            // A halted session has no authoritative view: a poisoned joiner could remove a
            // live peer alone. The next drive closes the attempt.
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

        // A halted session still hears certificates, for their cut and to stop the
        // survivors' retries.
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
                // The commit that halted the session may name a cut that the others apply.
                if let Some(commit) = commit {
                    self.coordinated_drop_hear_commit_while_halted(commit, source);
                }
            }
        }
        self.drive_coordinated_drop();
    }
}
