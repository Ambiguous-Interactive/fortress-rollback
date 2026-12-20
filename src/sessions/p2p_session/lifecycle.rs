//! Connection lifecycle, sync-health, and pessimistic-floor logic for
//! [`P2PSession`].
//!
//! Extracted from `p2p_session.rs` as a behavior-preserving module split
//! (#593). This module owns remote connection checks, graceful-disconnect
//! policy, freeze-frame bookkeeping, and the pessimistic floor-round path. It
//! is an inherent-method module, so the public API does not change.

use super::*;

/// Settled drop slots the relay gate's settle check (#995) keeps on the stack;
/// a mesh with more committed, disconnected slots walks the commit map instead.
const SETTLED_SLOTS_INLINE: usize = 4;

impl<T: Config> P2PSession<T> {
    /// Returns `true` if a remote endpoint counts toward mesh-wide verification.
    ///
    /// A remote is connected for this purpose when it is not a reserved
    /// (hot-join) endpoint and at least one handle it owns is still marked
    /// connected in `local_connect_status`. This matches the notion of
    /// "connected" used by the session's disconnect/sync machinery.
    pub(super) fn remote_is_connected(&self, remote: &UdpProtocol<T>) -> bool {
        #[cfg(feature = "hot-join")]
        if self.hot_join.endpoint_is_reserved(remote) {
            return false;
        }
        remote.handles().iter().any(|handle| {
            self.local_connect_status
                .get(handle.as_usize())
                .is_none_or(|status| !status.disconnected)
        })
    }

    /// Returns detailed synchronization information for all remote peers.
    ///
    /// This method provides a comprehensive view of the synchronization status
    /// with all connected remote players. Useful for debugging and diagnostics.
    ///
    /// # Returns
    ///
    /// A vector of tuples containing `(PlayerHandle, SyncHealth)` for each
    /// remote player. The vector is empty if there are no remote players.
    #[must_use]
    pub fn all_sync_health(&self) -> Vec<(PlayerHandle, SyncHealth)> {
        self.player_reg
            .remote_player_handles()
            .into_iter()
            .filter_map(|handle| self.sync_health(handle).map(|health| (handle, health)))
            .collect()
    }

    /// Apply graceful-drop event emission to every non-spectator handle in
    /// `handles` belonging to the endpoint at `addr`: freeze each handle's
    /// input queue and enqueue a [`FortressEvent::PeerDropped`] for it.
    ///
    /// Returns `Err` on the first [`SyncLayer::freeze_player`] failure (an
    /// internal-invariant violation, since handles in an endpoint are
    /// validated at session creation). On error, any handles successfully
    /// frozen up to that point remain frozen and their `PeerDropped` events
    /// remain enqueued — this keeps back-compat with the legacy event stream,
    /// but callers should surface the error so applications know the
    /// graceful-drop contract was partially broken.
    ///
    /// The address-level [`FortressEvent::Disconnected`] is **not** emitted by
    /// this helper; the caller is responsible for emitting it. This lets
    /// callers always emit `Disconnected` for legacy back-compat even when
    /// graceful-drop emission errors.
    ///
    /// Spectator handles in `handles` are skipped (they have no input queue
    /// to freeze and never receive `PeerDropped`).
    ///
    /// `freeze_frames` maps each dropped handle to its **agreed freeze frame**
    /// `F` — the global minimum across all peers of that slot's received frame.
    /// The caller must capture these frames *before* `disconnect_player_at_frames`
    /// overwrites `local_connect_status[handle].last_frame`. Each frame is passed
    /// through to [`SyncLayer::freeze_player`], which rolls the dropped slot's
    /// `last_confirmed_input` back to the value at `F`. Because every survivor
    /// computes the same global-min `F`, all survivors freeze the slot at the
    /// identical value — closing (for the common case) the under-loss desync where
    /// survivors otherwise freeze at their own (differing) last-received value. The
    /// frozen value is kept converged as `F` is mined down by the re-roll in
    /// `disconnect_player_at_frames`; a staggered-detection discard-before-convergence
    /// residual remains (see `CHANGELOG.md` / the N0 design notes). A handle
    /// missing from the map (or mapped to [`Frame::NULL`]) freezes without rolling
    /// back (fail-safe — the `freeze_at` rollback on [`InputQueue`] is a no-op).
    ///
    /// [`InputQueue`]: crate::__internal::InputQueue
    pub(super) fn emit_peer_dropped_for_endpoint(
        &mut self,
        addr: &T::Address,
        handles: &[PlayerHandle],
        freeze_frames: &BTreeMap<PlayerHandle, Frame>,
    ) -> Result<(), FortressError> {
        for &handle in handles {
            if !handle.is_valid_player_for(self.num_players) {
                // Spectator handle (or otherwise out-of-range): no input queue
                // to freeze and no PeerDropped event for this handle.
                continue;
            }
            let freeze_frame = freeze_frames.get(&handle).copied().unwrap_or(Frame::NULL);
            self.sync_layer.freeze_player(handle, freeze_frame)?;
            self.enqueue_event(FortressEvent::PeerDropped {
                handle,
                addr: addr.clone(),
            });
        }
        Ok(())
    }

    /// Computes the per-handle **agreed freeze frame** `F` for each handle being
    /// dropped, used to roll each dropped slot's frozen value back to a value
    /// every survivor shares.
    ///
    /// For each handle the frame is
    /// `last_frame_overrides.get(handle).unwrap_or(local_connect_status[handle].last_frame)`
    /// — the same global-minimum frame `remote_disconnect_snapshot` mins into the
    /// session-wide `earliest_last_frame`. This MUST be read before
    /// `disconnect_player_at_frames` overwrites
    /// `local_connect_status[handle].last_frame`.
    pub(super) fn agreed_freeze_frames(
        &self,
        handles: &[PlayerHandle],
        last_frame_overrides: Option<&BTreeMap<PlayerHandle, Frame>>,
    ) -> BTreeMap<PlayerHandle, Frame> {
        let mut frames = BTreeMap::new();
        for &handle in handles {
            if !handle.is_valid_player_for(self.num_players) {
                continue;
            }
            let local_last_frame = self
                .local_connect_status
                .get(handle.as_usize())
                .map_or(Frame::NULL, |status| status.last_frame);
            let freeze_frame = last_frame_overrides
                .and_then(|overrides| overrides.get(&handle).copied())
                .unwrap_or(local_last_frame);
            frames.insert(handle, freeze_frame);
        }
        frames
    }

    pub(super) fn remote_disconnect_snapshot(
        &self,
        player_handle: PlayerHandle,
        last_frame_overrides: Option<&BTreeMap<PlayerHandle, Frame>>,
    ) -> Result<(T::Address, Vec<PlayerHandle>, Frame), FortressError> {
        let addr = match self.player_reg.handles.get(&player_handle) {
            Some(PlayerType::Remote(addr)) => addr.clone(),
            Some(PlayerType::Local) => {
                return Err(InvalidRequestKind::DisconnectLocalPlayer {
                    handle: player_handle,
                }
                .into());
            },
            Some(PlayerType::Spectator(_)) | None => {
                return Err(InvalidRequestKind::DisconnectInvalidHandle {
                    handle: player_handle,
                }
                .into());
            },
        };
        let endpoint =
            self.player_reg
                .remotes
                .get(&addr)
                .ok_or(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::EndpointNotFoundForRemote { player_handle },
                })?;
        let mut handles: Vec<PlayerHandle> = endpoint.handles().iter().copied().collect();
        if handles.is_empty() {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "Remote endpoint at {:?} had no handles during disconnect; using requested handle {}",
                addr,
                player_handle
            );
            handles.push(player_handle);
        }

        let mut earliest_last_frame = Frame::new(i32::MAX);
        for &handle in &handles {
            let status = self.local_connect_status.get(handle.as_usize()).ok_or(
                FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::DisconnectStatusNotFound {
                        player_handle: handle,
                    },
                },
            )?;
            let last_frame = last_frame_overrides
                .and_then(|overrides| overrides.get(&handle).copied())
                .unwrap_or(status.last_frame);
            earliest_last_frame = std::cmp::min(earliest_last_frame, last_frame);
        }

        if earliest_last_frame.as_i32() == i32::MAX {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "Remote endpoint at {:?} had no valid handle statuses during disconnect; using NULL frame",
                addr
            );
            earliest_last_frame = Frame::NULL;
        }

        Ok((addr, handles, earliest_last_frame))
    }

    pub(super) fn validate_graceful_drop_handles(
        &self,
        handles: &[PlayerHandle],
    ) -> Result<(), FortressError> {
        for &handle in handles {
            if !handle.is_valid_player_for(self.num_players) {
                continue;
            }
            self.sync_layer.validate_freeze_player(handle)?;
        }
        Ok(())
    }

    /// Force the session into a non-advancing state after an internal error
    /// prevented a disconnect observation from being applied.
    ///
    /// When the network layer reports a remote peer drop (either via a direct
    /// `Event::Disconnected` from the endpoint or via cross-peer propagation in
    /// [`Self::update_player_disconnects`]) and the bookkeeping needed to apply
    /// it fails partway, leaving the session in `SessionState::Running` would
    /// allow `advance_frame()` to continue producing inputs as if every peer
    /// were still healthy. That is the worst possible outcome: the simulation
    /// silently desyncs without surfacing the disconnect to the caller.
    ///
    /// Fail-closed semantics are durable: transition to
    /// `SessionState::Synchronizing`, latch the earliest safe public
    /// confirmation ceiling, and make `check_initial_sync` refuse to resurrect
    /// the session from endpoints' latched synchronization state. Recovery
    /// requires rebuilding the session. Repeated calls only tighten the
    /// ceiling.
    ///
    /// The latched ceiling is capped by [`Self::cap_at_pending_rollback`]
    /// (#1137).
    ///
    /// Callers are responsible for emitting their own `report_violation!` with
    /// the contextual details that triggered the fail-closed; this helper only
    /// mutates state so it can be called from any error branch without forcing
    /// each call site to construct a synthetic `FortressError`.
    pub(super) fn enter_fail_closed_disconnect_state_at(&mut self, confirmed_ceiling: Frame) {
        let confirmed_ceiling = self.cap_at_pending_rollback(confirmed_ceiling);
        self.halt_confirmed_ceiling = Some(
            self.halt_confirmed_ceiling
                .map_or(confirmed_ceiling, |existing| {
                    std::cmp::min(existing, confirmed_ceiling)
                }),
        );
        if self.state != SessionState::Synchronizing {
            self.state = SessionState::Synchronizing;
        }
    }

    /// Caps a failed-closed session's confirmation ceiling at the first frame
    /// a pending rollback would re-simulate: a misprediction the received
    /// inputs revealed, or a disconnect re-simulation (the frame
    /// `advance_frame` would roll back to). A failed-closed session refuses
    /// every later advance, so that rollback never runs and the application's
    /// states after that frame stay speculative (#1137). A live removal
    /// target hits this when the survivor's held inputs and its removal
    /// commit arrive in one poll.
    ///
    /// The cap is taken when the ceiling is latched. It does not see a
    /// rollback that an advance already ran but whose requests an error
    /// dropped (`fail_closed_if_rollback_dropped`), which is no longer
    /// pending, nor a re-simulation that disconnect knowledge arms after the
    /// latch (#1138).
    fn cap_at_pending_rollback(&self, ceiling: Frame) -> Frame {
        let pending_rollback = self
            .sync_layer
            .check_simulation_consistency(self.disconnect_frame);
        if pending_rollback.is_null() {
            ceiling
        } else {
            std::cmp::min(ceiling, pending_rollback)
        }
    }

    pub(super) fn disconnect_player_with_policy(
        &mut self,
        player_handle: PlayerHandle,
        last_frame_overrides: Option<&BTreeMap<PlayerHandle, Frame>>,
        behavior: DisconnectBehavior,
        event_policy: DisconnectEventPolicy,
        graceful_failure_policy: GracefulDropFailurePolicy,
        notification: RemoteDisconnectNotification,
    ) -> Result<(), FortressError> {
        self.disconnect_player_with_policy_tracked(
            player_handle,
            last_frame_overrides,
            behavior,
            event_policy,
            graceful_failure_policy,
            notification,
        )
        .0
    }

    /// Applies a disconnect and reports whether this call emitted its terminal
    /// `Disconnected` event, even when graceful-drop cleanup returns an error.
    pub(super) fn disconnect_player_with_policy_tracked(
        &mut self,
        player_handle: PlayerHandle,
        last_frame_overrides: Option<&BTreeMap<PlayerHandle, Frame>>,
        behavior: DisconnectBehavior,
        event_policy: DisconnectEventPolicy,
        graceful_failure_policy: GracefulDropFailurePolicy,
        notification: RemoteDisconnectNotification,
    ) -> (Result<(), FortressError>, bool) {
        let (addr, handles, earliest_last_frame) =
            match self.remote_disconnect_snapshot(player_handle, last_frame_overrides) {
                Ok(snapshot) => snapshot,
                Err(error) => return (Err(error), false),
            };
        let confirmed_before_disconnect = self.confirmed_frame_fold();

        let mut graceful_drop_error = None;
        if behavior == DisconnectBehavior::ContinueWithout
            && event_policy == DisconnectEventPolicy::Emit
        {
            // Capture the per-handle agreed freeze frame BEFORE
            // `disconnect_player_at_frames` overwrites
            // `local_connect_status[handle].last_frame`. The agreed frame is the
            // same global-min value `update_player_disconnects` passes in via
            // `last_frame_overrides` (falling back to the locally received
            // `last_frame`). Threading these into the freeze makes every survivor
            // roll the dropped slot back to the identical value at `F`.
            let freeze_frames = self.agreed_freeze_frames(&handles, last_frame_overrides);
            match self.validate_graceful_drop_handles(&handles) {
                Ok(()) => {
                    if let Err(e) =
                        self.emit_peer_dropped_for_endpoint(&addr, &handles, &freeze_frames)
                    {
                        graceful_drop_error = Some(e);
                    }
                },
                Err(e) => graceful_drop_error = Some(e),
            }
        }

        if graceful_drop_error.is_some()
            && graceful_failure_policy == GracefulDropFailurePolicy::Abort
        {
            if let Some(e) = graceful_drop_error {
                return (Err(e), false);
            }
        }

        // Only an explicit public API request tells the live remote that this
        // endpoint is closing. Timeout, propagated-gossip, and re-adjust paths
        // are local verdicts about the remote and must stay silent: reflecting a
        // Goodbye there would cause reciprocal/cascaded drops in an N-peer mesh.
        // Reason 0 is the v1 "user requested" reason; receivers intentionally
        // treat unknown future reason values as the same idempotent closure.
        if notification == RemoteDisconnectNotification::UserRequested {
            let Some(endpoint) = self.player_reg.remotes.get_mut(&addr) else {
                let error = FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::EndpointNotFoundForRemote { player_handle },
                };
                return (Err(error), false);
            };
            endpoint.send_goodbye_now(&mut self.socket, 0);
        }

        self.disconnect_player_at_frames(player_handle, earliest_last_frame, last_frame_overrides);

        // Hot-join: a *cleanly* gracefully-dropped slot is documented to be
        // re-joinable (see `SessionBuilder::with_hot_join`). The steps above left
        // the slot in a dropped state — queue frozen, status disconnected, and its
        // endpoint `Disconnected` (a terminal protocol state with no reconnect
        // edge). Re-arm the endpoint and re-reserve its handle(s) so the slot
        // returns to the exact shape a build-time `add_reserved_player` slot has,
        // and the existing reserved-slot serve machinery handles a returning
        // joiner with no new netcode. Strictly gated to the clean graceful path so
        // a `Halt` disconnect, a suppressed legacy `disconnect_player`, a failed
        // graceful drop, or a session that does not serve hot-joins is untouched.
        #[cfg(feature = "hot-join")]
        if behavior == DisconnectBehavior::ContinueWithout
            && event_policy == DisconnectEventPolicy::Emit
            && graceful_drop_error.is_none()
            && self.hot_join.accept_hot_join
        {
            self.rearm_dropped_slot_for_rejoin(&addr, &handles);
        }

        if behavior == DisconnectBehavior::Halt || graceful_drop_error.is_some() {
            self.enter_fail_closed_disconnect_state_at(confirmed_before_disconnect);
        }

        let disconnected_emitted = event_policy == DisconnectEventPolicy::Emit;
        if disconnected_emitted {
            self.enqueue_event(FortressEvent::Disconnected { addr });
        }

        if let Some(e) = graceful_drop_error {
            return (Err(e), disconnected_emitted);
        }

        (Ok(()), disconnected_emitted)
    }

    /// Re-arms a cleanly gracefully-dropped slot so a returning peer can hot-join
    /// it, restoring the exact state a build-time reserved slot has.
    ///
    /// The caller ([`disconnect_player_with_policy`](Self::disconnect_player_with_policy))
    /// has already frozen the input queue and marked the connection status
    /// disconnected — the two invariants a reserved slot shares with a dropped one.
    /// This restores the remaining two: a re-synchronizable endpoint (the protocol
    /// has no reconnect edge, so the endpoint is rebuilt via
    /// [`UdpProtocol::rearm_for_rejoin`]) and `reserved_slots` membership for every
    /// non-spectator handle the endpoint owns. After this the slot is
    /// indistinguishable from one created by
    /// [`add_reserved_player`](crate::SessionBuilder::add_reserved_player), so the
    /// existing host serve path ([`poll_hot_join_host`](Self::poll_hot_join_host))
    /// fills it on rejoin with no special-casing.
    ///
    /// If the endpoint cannot be re-armed (a should-never-happen reconstruction
    /// failure) the slot is left dropped and **not** re-reserved: a reserved handle
    /// backed by a dead endpoint could never be served yet would wrongly suppress
    /// its disconnect/sync-timeout events.
    #[cfg(feature = "hot-join")]
    pub(super) fn rearm_dropped_slot_for_rejoin(
        &mut self,
        addr: &T::Address,
        handles: &[PlayerHandle],
    ) {
        let Some(endpoint) = self.player_reg.remotes.get_mut(addr) else {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "Cannot re-arm dropped slot for rejoin: no remote endpoint at {:?}",
                addr
            );
            return;
        };
        if let Err(e) = endpoint.rearm_for_rejoin() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "Failed to re-arm dropped slot endpoint at {:?} for rejoin; leaving slot dropped (not re-reserved): {}",
                addr,
                e
            );
            return;
        }
        // Re-reserve every non-spectator handle the endpoint owns. `endpoint_is_reserved`
        // requires ALL of an endpoint's handles to be reserved, so a multi-handle
        // (couch co-op) endpoint must have each handle re-added or it would not be
        // treated as reserved. Spectator/out-of-range handles carry no reserved-slot
        // semantics and are skipped.
        for &handle in handles {
            if handle.is_valid_player_for(self.num_players) {
                self.hot_join.reserved_slots.insert(handle);
                // A re-armed endpoint implies the peer's protocol era is gone and
                // the next attempt comes from a fresh session, so it starts with a
                // clean retry budget rather than inheriting timed-out-attempt
                // backoff.
                self.hot_join.clear_serve_retry(handle);
            }
        }
    }

    pub(super) fn disconnect_player_at_frame(
        &mut self,
        player_handle: PlayerHandle,
        last_frame: Frame,
    ) {
        self.disconnect_player_at_frames(player_handle, last_frame, None);
    }

    /// Sets a `local_connect_status` slot's disconnect flag, bumping its
    /// [`ConnectionStatus::epoch`] generation on a `connected <-> disconnected`
    /// TRANSITION (a drop or a reactivation). A same-state update — e.g.
    /// converging a freeze frame DOWN while the slot is already disconnected, or
    /// re-asserting a connected slot — leaves the epoch untouched.
    ///
    /// The generation is the per-slot drop/reactivation counter the spectator
    /// session orders this host's forwarded connect-status reports by, to
    /// discriminate drop cycles (closing the host->spectator reactivation
    /// fail-open corners). The player-mesh confirmed/freeze folds ignore the
    /// epoch entirely, so arming it is behavior-neutral for player sessions —
    /// only the spectator consumes it, in serial-number order, so it may wrap
    /// at [`u16::MAX`] (#1119).
    ///
    /// Associated (not a `&mut self` method) so callers may invoke it on a
    /// `status` reborrowed from `self.local_connect_status` without a second
    /// `self` borrow.
    pub(super) fn arm_status_epoch(status: &mut ConnectionStatus, disconnected: bool) {
        if status.disconnected != disconnected {
            status.epoch = status.epoch.wrapping_add(1);
        }
        status.disconnected = disconnected;
    }

    pub(super) fn disconnect_player_at_frames(
        &mut self,
        player_handle: PlayerHandle,
        earliest_last_frame: Frame,
        last_frame_overrides: Option<&BTreeMap<PlayerHandle, Frame>>,
    ) {
        // Capture before endpoint/status/frozen-input mutation. Disconnect
        // folds can remove or lower terms in confirmed_frame(), so recomputing
        // the ceiling in a later fail-closed branch can expose speculative
        // post-mutation history as confirmed.
        #[cfg(feature = "hot-join")]
        let confirmed_before_disconnect = self.confirmed_frame_fold();
        // N-peer joiner snapshot baseline (chunk N5, S34 R2 MINOR-B): a
        // committed N-peer joiner's entire history starts at the applied
        // snapshot frame `S` — the snapshot bytes are its oldest state, its
        // rings hold nothing below `S`, and frames `<= S` were never
        // simulated locally. A disconnect fold converging a slot's freeze
        // STRICTLY below `S` is therefore structurally impossible to comply
        // with: the frozen-value re-roll (`set_frozen_value_at`) has no ring
        // entry to re-roll to (survivors re-roll to the slot's real input at
        // the converged frame — a value the joiner cannot produce), and the
        // forced re-simulation from `converged + 1 <= S` targets frames with
        // no saved state (observed pre-fix: a permanent
        // `WrongSavedFrame { saved_frame: NULL }` error loop from every
        // subsequent `advance_frame`, session stuck `Running`). A baseline
        // CLAMP was rejected: a genuine below-`S` lowering (the N>=5
        // fold-pruning relay; the S32 stale-echo class) rewrites the
        // survivors' confirmed streams for `(converged, S]` with the
        // re-rolled value, so the joiner's baked state@`S` is invalidated
        // either way and a clamp would diverge silently — strictly worse.
        // The sound outcome is the conventional fail-closed disconnect
        // surface (the same one every unappliable disconnect observation
        // uses): leave `Running`, surface `NotSynchronized`, let the app
        // tear down and rejoin with a fresh session.
        #[cfg(feature = "hot-join")]
        let npeer_joiner_baseline: Frame = self.npeer_joiner_snapshot_baseline();
        #[cfg(feature = "hot-join")]
        let mut npeer_baseline_violation: Option<(PlayerHandle, Frame)> = None;

        // disconnect the remote player
        let Some(player_type) = self.player_reg.handles.get(&player_handle) else {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "Invalid player handle {} in disconnect_player_at_frame - ignoring",
                player_handle
            );
            return;
        };

        match player_type {
            PlayerType::Remote(addr) => {
                let Some(endpoint) = self.player_reg.remotes.get_mut(addr) else {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::InternalError,
                        "No endpoint found for remote address in disconnect_player_at_frame - ignoring"
                    );
                    return;
                };

                // Collect the affected handles first so the per-handle status
                // mutation below does not hold a borrow of `endpoint` across the
                // `self.sync_layer` borrow needed for the frozen-value re-roll.
                let affected_handles: Vec<PlayerHandle> =
                    endpoint.handles().iter().copied().collect();
                endpoint.disconnect_remote();

                // mark the affected players as disconnected
                for &handle in &affected_handles {
                    // Set/lower the agreed frame, then capture the resulting
                    // `status.last_frame` and END the `&mut status` borrow before
                    // touching `self.sync_layer`.
                    let converged_last_frame = {
                        let Some(status) = self.local_connect_status.get_mut(handle.as_usize())
                        else {
                            report_violation!(
                                ViolationSeverity::Warning,
                                ViolationKind::InternalError,
                                "Invalid player handle {} when marking as disconnected - skipping",
                                handle
                            );
                            continue;
                        };
                        let existing_last_frame = status.last_frame;
                        let handle_last_frame = last_frame_overrides
                            .and_then(|overrides| overrides.get(&handle).copied())
                            .unwrap_or(existing_last_frame);
                        if status.disconnected {
                            status.last_frame = std::cmp::min(status.last_frame, handle_last_frame);
                        } else {
                            status.last_frame = handle_last_frame;
                        }
                        Self::arm_status_epoch(status, true);
                        status.last_frame
                    };

                    // Convergence chokepoint. `status.last_frame` has just been
                    // set (initial drop) or mined DOWN (re-adjust) to the
                    // global-min agreed freeze frame `F`. Re-roll the dropped
                    // slot's frozen value to the dropped peer's input confirmed
                    // at this `F`. This runs on EVERY path — Emit first-freeze,
                    // Suppress re-adjust, and `remove_player` — so a survivor
                    // that initially froze "high" (at its own locally-received
                    // frame on the direct-detection path) is corrected down to
                    // the same value every survivor shares once `F` converges.
                    // `set_frozen_value_at` is a no-op if the queue is not frozen
                    // and fail-safe if `F` is NULL or evicted, so calling it
                    // unconditionally here is safe.
                    self.sync_layer
                        .set_frozen_value_at(handle, converged_last_frame);

                    // Record the slot's converged freeze boundary for the
                    // checksum basis. `last_frame + 1` is the first frame whose
                    // confirmed input repeats the frozen value; a later lower
                    // convergence replaces this slot's term instead of adding a
                    // second one (#562).
                    let freeze_floor = safe_frame_add!(
                        converged_last_frame,
                        1,
                        "P2PSession::disconnect_player_at_frames checksum basis"
                    );
                    self.checksum_basis.record_freeze(handle, freeze_floor);

                    // N-peer joiner baseline guard (see the function-top
                    // comment): a converged freeze strictly below the
                    // applied snapshot frame is impossible to comply with —
                    // record it (the fail-closed transition happens at the
                    // end of this method, after `check_initial_sync`, so the
                    // sync check cannot immediately flip the state back).
                    #[cfg(feature = "hot-join")]
                    if !npeer_joiner_baseline.is_null()
                        && converged_last_frame < npeer_joiner_baseline
                        && npeer_baseline_violation.is_none()
                    {
                        npeer_baseline_violation = Some((handle, converged_last_frame));
                    }
                }

                // The baseline-violation arm (N-peer joiner; see above) must
                // NOT arm the re-simulation: its target is below the only
                // saved history and would otherwise poison every later
                // rollback attempt. The fail-closed transition below owns
                // the outcome instead.
                #[cfg(feature = "hot-join")]
                let arm_resimulation = npeer_baseline_violation.is_none();
                #[cfg(not(feature = "hot-join"))]
                let arm_resimulation = true;
                if arm_resimulation && self.sync_layer.current_frame() > earliest_last_frame {
                    // remember to adjust simulation to account for the fact that the player disconnected a few frames ago,
                    // resimulating with correct disconnect flags (to account for user having some AI kick in).
                    let disconnect_frame = safe_frame_add!(
                        earliest_last_frame,
                        1,
                        "P2PSession::disconnect_player_at_frame"
                    );
                    self.disconnect_frame = if self.disconnect_frame.is_null() {
                        disconnect_frame
                    } else {
                        std::cmp::min(self.disconnect_frame, disconnect_frame)
                    };

                    // F11: the freeze re-roll above (`set_frozen_value_at`)
                    // retroactively changed the dropped slot's confirmed input at
                    // every frame >= disconnect_frame (= F+1), so any checksum we
                    // already stored — and may already have sent — for those frames
                    // is now stale. Drop the stale local entries so a survivor's
                    // correct post-convergence checksum is not compared against our
                    // pre-convergence value, which would fire a false-positive
                    // DesyncDetected even though both peers' converged state is
                    // byte-identical. The entry at F itself is unchanged (the slot
                    // is frozen AT F, equal to its real input at F) and is
                    // intentionally kept (F < F+1). Uses the LOCAL `disconnect_frame`
                    // (= earliest_last_frame + 1) for THIS drop, not the
                    // min-across-drops `self.disconnect_frame`, to avoid
                    // over-removing on a later, lower-framed drop. With
                    // DesyncDetection::Off the map is empty, so this is a no-op.
                    self.local_checksum_history
                        .retain(|&frame, _| frame < disconnect_frame);
                    self.invalidate_checksum_mismatch_from(disconnect_frame);

                    // Round-5 Finding 1 (coordinator sibling) backstop: this
                    // rewrite invalidates an already-captured N-peer snapshot
                    // at or above `disconnect_frame` — abort that serve
                    // fail-closed (see the helper for the discrimination
                    // argument and why the serve-poll's owed check dominates
                    // this in every derived ordering).
                    #[cfg(feature = "hot-join")]
                    self.abort_npeer_serve_if_snapshot_invalidated(disconnect_frame);
                }
            },
            PlayerType::Spectator(addr) => {
                let Some(endpoint) = self.player_reg.spectators.get_mut(addr) else {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::InternalError,
                        "No endpoint found for spectator address in disconnect_player_at_frame - ignoring"
                    );
                    return;
                };
                endpoint.disconnect_remote();
            },
            PlayerType::Local => (),
        }

        // check if all remotes are synchronized now
        self.check_initial_sync();

        // N-peer joiner baseline violation (see the function-top comment):
        // fail closed AND tear down terminally (fix round 1, MAJOR-2). The
        // bare `Synchronizing` transition is NOT durable on its own:
        // `is_synchronized()` latches true for every endpoint that ever
        // completed its handshake (`Running | Disconnected | Shutdown`), so
        // the next disconnect-path event's `check_initial_sync` would
        // silently flip the poisoned session straight back to `Running` —
        // and the half-applied fold (status table lowered below `S`,
        // re-roll no-op'd, re-simulation never armed) would advance as the
        // exact silent divergence this guard exists to stop. The teardown's
        // `torn_down` latch is what makes the fail-closed durable
        // (`check_initial_sync` refuses the flip while latched), the
        // endpoints go dark so the mesh's death machinery recovers this
        // slot boundedly, and the app observes the conventional
        // endpoint-`Disconnected` cue to rebuild with a fresh session.
        #[cfg(feature = "hot-join")]
        if let Some((violating_handle, converged)) = npeer_baseline_violation {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "N-peer hot-join joiner cannot comply with the mesh's disconnect fold for slot {}: the converged freeze frame {} sits strictly below the joiner's snapshot baseline {} (no history below the baseline exists to re-roll or re-simulate); failing closed and tearing down — rejoin with a fresh session",
                violating_handle,
                converged,
                npeer_joiner_baseline
            );
            self.enter_fail_closed_disconnect_state_at(confirmed_before_disconnect);
            self.teardown_npeer_joiner_terminal();
        }
    }

    /// Change the session state to [`SessionState::Running`] if all UDP endpoints are synchronized.
    ///
    /// `is_synchronized()` is LATCHED (an endpoint that ever completed its
    /// handshake keeps reporting `true` through `Disconnected`/`Shutdown`),
    /// so on an established session this flips `Synchronizing -> Running`
    /// right back on the next call — callers for whom resuming is UNSOUND
    /// rather than merely premature must latch separately (the N-peer
    /// joiner terminal teardown below).
    pub(super) fn check_initial_sync(&mut self) {
        // if we are not synchronizing, we don't need to do anything
        if self.state != SessionState::Synchronizing {
            return;
        }

        // Endpoint synchronization is latched through Disconnected/Shutdown.
        // A player-disconnect Halt is terminal for this session, so it cannot
        // use that stale handshake fact to resurrect the frozen timeline.
        if self.halt_confirmed_ceiling.is_some() {
            return;
        }

        // Terminal joiner teardown latch (chunk N5 fix round 1, MAJOR-2): a
        // torn-down N-peer joiner must never resume `Running`. Every
        // endpoint of a committed joiner reports `is_synchronized()`
        // forever (latched — Disconnected/Shutdown included), so without
        // this check the next disconnect-path event (every such path calls
        // back into here) would silently resume the poisoned timeline the
        // baseline-violation guard just halted.
        #[cfg(feature = "hot-join")]
        if self
            .hot_join
            .joiner
            .as_ref()
            .is_some_and(|joiner| joiner.torn_down)
        {
            return;
        }

        // if any endpoint is not synchronized, we continue synchronizing
        for endpoint in self.player_reg.remotes.values_mut() {
            // A reserved-but-not-yet-joined endpoint must not block the host's
            // transition to Running: the slot is frozen/disconnected and the
            // host runs solo until a peer hot-joins. Skip such endpoints here.
            #[cfg(feature = "hot-join")]
            if self.hot_join.endpoint_is_reserved(endpoint) {
                continue;
            }
            if !endpoint.is_synchronized() {
                return;
            }
        }
        for endpoint in self.player_reg.spectators.values_mut() {
            if !endpoint.is_synchronized() {
                return;
            }
        }

        // everyone is synchronized, so we can change state and accept input
        self.state = SessionState::Running;
        // Defensive hot-join metrics coverage. Durable fail-closed joiners are
        // rejected above and the reachable joiner transitions record at their
        // snapshot-apply sites. Keep this idempotent call so a future valid
        // synchronization path cannot leave a Running joiner's metrics partial;
        // it remains a no-op for ordinary sessions.
        #[cfg(feature = "hot-join")]
        self.record_hot_join_activation();
    }

    /// Roll back to `min_confirmed` frame and resimulate the game with most up-to-date input data.
    ///
    /// # Errors
    /// Returns `FortressError::InvalidFrame` if the frame to load is invalid,
    /// and `SynchronizedInputsFailed` if a re-simulated frame's inputs cannot be
    /// assembled. Either way the session is left as it was (#900): same frame,
    /// same prediction state, no requests added. The misprediction stays
    /// flagged, so the next advance retries the rollback and returns the same
    /// error until the inputs it needs are available.
    pub(super) fn adjust_gamestate(
        &mut self,
        first_incorrect: Frame,
        min_confirmed: Frame,
        requests: &mut RequestVec<T>,
    ) -> Result<(), FortressError> {
        let current_frame = self.sync_layer.current_frame();
        // Floor of the live prediction window; computed up front because the
        // sparse earlier-checkpoint search below is bounded by it.
        let window_floor = safe_frame_sub!(
            current_frame,
            self.max_prediction as i32,
            "adjust_gamestate"
        )
        .max(Frame::new(0));

        // determine the frame to load
        let frame_to_load = if self.save_mode == SaveMode::Sparse {
            // With sparse saving we normally roll back to the sole tracked saved
            // state. But when a gossip-lowered disconnect frame drives
            // `first_incorrect` BELOW `last_saved_frame`, that single saved state
            // is CONTAMINATED: it embeds the dropped peer's pre-convergence
            // (predicted/high-frame) inputs for the `[first_incorrect,
            // last_saved_frame)` window, so re-simulating forward from it would
            // keep this survivor's confirmed history out of sync with peers that
            // re-simulated those frames with the dropped slot frozen at the
            // agreed frame `F` (audit finding F7). Loading the contaminated state
            // cannot fix its own embedded history. The circular buffer, however,
            // usually still holds an EARLIER sparse checkpoint taken at or below
            // `first_incorrect` (sparse saves at confirmed frames roughly every
            // `max_prediction` frames, and the previous one commonly lands at the
            // freeze frame, where the dropped slot's value is identical on every
            // survivor). Prefer that earlier checkpoint so re-simulation restarts
            // from an uncontaminated base and converges. If no such state is
            // buffered, fall back to `last_saved_frame` (the gap is then a genuine
            // unrecoverable residual, still flagged below).
            let last_saved = self.sync_layer.last_saved_frame();
            if last_saved > first_incorrect {
                let earlier = self
                    .sync_layer
                    .newest_saved_frame_in_range(window_floor, first_incorrect);
                if earlier.is_null() {
                    last_saved
                } else {
                    self.record_sometimes_state(SOMETIMES_SPARSE_EARLIER_CHECKPOINT_SELECTED);
                    earlier
                }
            } else {
                last_saved
            }
        } else {
            // otherwise, we will rollback to first_incorrect
            first_incorrect
        };

        // we should always load a frame that is before or exactly the first incorrect frame.
        // This check runs on the UN-clamped `frame_to_load` (sparse mode's resolved load frame,
        // or `first_incorrect` otherwise) so it still catches the genuine sparse-mode case where
        // no buffered saved state at or below the first incorrect frame remains, leaving the gap
        // unrecoverable.
        if frame_to_load > first_incorrect {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "frame_to_load {} > first_incorrect {} - this indicates a bug",
                frame_to_load,
                first_incorrect
            );
        }

        // Clamp the rollback target UP to the prediction-window floor `current_frame -
        // max_prediction` (floored at 0). In `EveryFrame` save mode this equals the oldest saved
        // frame, because saves are contiguous, so `load_frame` is guaranteed to find a valid saved
        // state at this frame. `load_frame` rejects anything older than this floor with
        // `OutsidePredictionWindow`, so without this clamp a disconnect frame gossiped DOWN below
        // the live window (a survivor that advanced far ahead while a peer's drop converged to a
        // much older global-min `F`) would make `load_frame` error every frame and, because
        // `disconnect_frame` is cleared only AFTER a successful `adjust_gamestate`, permanently
        // stall `advance_frame`. Clamping keeps the session live and re-simulates as many in-window
        // frames as possible with the corrected disconnect flags; frames below the floor are
        // unrecoverable (the documented discard-before-convergence residual). For any in-window
        // target this `.max(..)` is a no-op, so the normal prediction-miss rollback path is
        // unchanged. (`window_floor` is computed once at the top of this function.) At or below the
        // floor the target may also be older than the oldest frame every live input queue still
        // retains, because confirmation discards through `confirmed - 1`; see below.
        let retained_floor = self
            .sync_layer
            .oldest_servable_input_frame(&self.local_connect_status);
        let mut load_target = frame_to_load.max(window_floor);
        // Normal confirmation discards through `confirmed - 1`, which can sit
        // above `window_floor`. Starting a re-simulation below the oldest frame
        // every live input queue still retains would fail
        // `SynchronizedInputsFailed`, leave `disconnect_frame` armed, and wedge
        // every later advance. Raise the target whenever it is below that
        // retained floor — not only when the prediction-window clamp fired: a
        // gossip-lowered disconnect target can be strictly inside the window
        // and still below the discard edge. `Frame::NULL` is below every
        // non-negative target, so the `max` also encodes the "no retained
        // input" no-op without a separate null check.
        let raised_to_retained_floor = load_target < retained_floor;
        load_target = load_target.max(retained_floor);
        if frame_to_load <= window_floor || raised_to_retained_floor {
            // Sparse save mode may not have a checkpoint at that exact frame;
            // advance to the first loadable one so the rollback still completes.
            // With no state at the raised floor the intervening frames cannot be
            // corrected from any available checkpoint (the same bounded residual
            // the below-window clamp reports). If no in-window checkpoint exists,
            // leave the original target so `load_frame` fails closed instead of
            // silently skipping the rollback and clearing `disconnect_frame`.
            let loadable = (load_target.as_i32()..current_frame.as_i32())
                .find(|&frame| {
                    self.sync_layer
                        .saved_state_by_frame(Frame::new(frame))
                        .is_some()
                })
                .map(Frame::new);
            if let Some(frame) = loadable {
                load_target = frame;
            }
        }
        if load_target > first_incorrect {
            // Legitimate: re-simulation starts later than the requested correction
            // frame because that frame (or its inputs) is no longer available. This
            // is the discard-before-convergence residual, NOT the genuine sparse bug
            // the Error above guards — log at Warning so it is not mistaken for a real
            // defect. Fires once per lowering event, not per frame: the disconnect
            // frame is cleared after this adjust (and `reset_prediction` runs below),
            // so we are not re-entered for the same lowered target. A rollback
            // whose replay fails is retried on the next advance and warns again.
            if frame_to_load <= window_floor {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::FrameSync,
                    "rollback target {} is below the prediction-window floor {} (current {}, \
                     max_prediction {}); re-simulating from {}. Frames below {} cannot be \
                     corrected for the gossip-lowered disconnect frame.",
                    frame_to_load,
                    window_floor,
                    current_frame,
                    self.max_prediction,
                    load_target,
                    load_target
                );
            } else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::FrameSync,
                    "rollback target {} is below the oldest servable input frame {} \
                     (current {}, max_prediction {}); re-simulating from {}. Frames below {} \
                     cannot be corrected.",
                    frame_to_load,
                    retained_floor,
                    current_frame,
                    self.max_prediction,
                    load_target,
                    load_target
                );
            }
        }

        // If load_target >= current_frame, there's nothing to roll back to.
        // This can happen when a misprediction is detected at the current frame
        // (e.g., at frame 0 when we haven't advanced yet). In this case, we just
        // need to reset predictions - the next frame advance will use the correct inputs.
        if load_target >= current_frame {
            self.sync_layer.reset_prediction();
            return Ok(());
        }

        let count = current_frame - load_target;

        // #900: the load, the prediction reset, and the replay below mutate
        // the session before the replay can fail. Capture that state first and
        // put it back on failure, so a failed rollback leaves the session at
        // the frame it started from, matching the application (which never
        // receives these requests), with its misprediction still flagged.
        let checkpoint = self.sync_layer.rollback_checkpoint()?;
        let replay_refresh_before = self.pending_replay_checksum_refresh;
        let requests_before = requests.len();

        // The frames recorded so far (or later in this call) may carry the
        // speculative checksums of the states this rollback is about to
        // replace; see `pending_replay_checksum_refresh`.
        if self.recording.is_some() {
            let lowest = self
                .pending_replay_checksum_refresh
                .map_or(load_target, |pending| pending.min(load_target));
            self.pending_replay_checksum_refresh = Some(lowest);
        }

        if let Err(error) = self.load_and_replay(load_target, count, min_confirmed, requests) {
            self.sync_layer.restore_rollback_checkpoint(&checkpoint);
            self.pending_replay_checksum_refresh = replay_refresh_before;
            requests.truncate(requests_before);
            return Err(error);
        }
        // Report and record the rollback only after every re-simulated frame was
        // actually advanced. A failed replay returns above without either, so
        // `resimulated_frames`/`frames_advanced` never over-count the frames the
        // application stepped, and a rollback retried on every advance (#900)
        // is not reported as completed each time.
        if let Ok(depth) = usize::try_from(count) {
            if let Some(telemetry) = &self.telemetry {
                telemetry.on_rollback(depth, load_target);
            }
            self.metrics.record_rollback(depth);
            if completed_rollback_at_prediction_limit(depth, self.max_prediction) {
                self.record_sometimes_state(SOMETIMES_ROLLBACK_AT_PREDICTION_LIMIT);
            }
        }
        // after all this, we should have arrived at the same frame where we started
        let final_frame = self.sync_layer.current_frame();
        if final_frame != current_frame {
            // Unreachable by construction: `load_and_replay` advances exactly
            // `count = current_frame - load_target` frames after `load_frame`
            // pinned `load_target`. Retained as fail-closed defense.
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "current frame mismatch after resimulation: expected={}, actual={}",
                current_frame,
                final_frame
            );
        }
        Ok(())
    }

    /// Loads `load_target` and re-simulates `count` frames up to the current
    /// frame. On failure the caller restores the rollback checkpoint (#900).
    fn load_and_replay(
        &mut self,
        load_target: Frame,
        count: i32,
        min_confirmed: Frame,
        requests: &mut RequestVec<T>,
    ) -> Result<(), FortressError> {
        // request to load that frame
        requests.push(self.sync_layer.load_frame(load_target)?);

        // we are now at the desired frame
        let actual_frame = self.sync_layer.current_frame();
        if actual_frame != load_target {
            // Unreachable by construction: `load_frame` sets `current_frame` to
            // the requested frame on its only success path. Retained as
            // fail-closed defense.
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "current frame mismatch after load: expected={}, actual={}",
                load_target,
                actual_frame
            );
        }
        self.sync_layer.reset_prediction();

        // step forward to the previous current state, but with updated inputs
        for i in 0..count {
            let inputs = match self
                .sync_layer
                .synchronized_inputs(&self.local_connect_status)
            {
                Some(inputs) => inputs,
                None => {
                    report_violation!(
                        ViolationSeverity::Critical,
                        ViolationKind::InternalError,
                        "Failed to get synchronized inputs during resimulation at frame {}",
                        self.sync_layer.current_frame()
                    );
                    return Err(FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::SynchronizedInputsFailed {
                            frame: self.sync_layer.current_frame(),
                        },
                    });
                },
            };

            // decide whether to request a state save
            if self.save_mode == SaveMode::Sparse {
                // with sparse saving, we only save exactly the min_confirmed frame
                if self.sync_layer.current_frame() == min_confirmed {
                    requests.push(self.sync_layer.save_current_state());
                }
                // Every re-simulated pass through a scheduled checksum frame
                // refreshes its cell (#892). The loaded frame (i == 0) is not
                // re-simulated; like `EveryFrame`, it keeps its existing cell.
                if i > 0 {
                    self.push_checksum_cell_save(requests, true);
                }
            } else {
                // without sparse saving, we save every state except the very first (just loaded that))
                if i > 0 {
                    requests.push(self.sync_layer.save_current_state());
                }
            }

            // advance the frame
            self.sync_layer.advance_frame();
            requests.push(FortressRequest::AdvanceFrame { inputs });
        }
        Ok(())
    }

    /// For each spectator, send all confirmed input up until the minimum confirmed frame.
    pub(super) fn send_confirmed_inputs_to_spectators(
        &mut self,
        confirmed_frame: Frame,
    ) -> Result<(), FortressError> {
        // `spectators` is a dedicated map, so emptiness is O(1); walking the
        // handle registry to count spectators charged an O(players) scan to
        // every frame of every game that has none.
        if self.player_reg.spectators.is_empty() {
            return Ok(());
        }
        let confirmed_frame = self.below_two_peer_activation(confirmed_frame);

        while self.next_spectator_frame <= confirmed_frame {
            let frame = self.next_spectator_frame;
            let inputs = match self
                .sync_layer
                .confirmed_inputs(frame, &self.local_connect_status)
            {
                Ok(inputs) => inputs,
                // A frame this layer can no longer serve — a reopened slot's
                // live-era ring below its reactivation floor, or a ring entry
                // evicted while the cursor lagged — is permanently unservable:
                // the canonical values are gone from this host, so retrying can
                // never succeed and would wedge every later advance (and drop
                // the rollback batch that advance already built). Skip the owed
                // gap with a diagnostic and resume at the oldest servable frame.
                // A spectator whose stream has started cannot take the frame
                // after the gap, so its endpoint closes there (#1103).
                Err(FortressError::InvalidRequestStructured {
                    kind: InvalidRequestKind::NoConfirmedInput { .. },
                }) => {
                    let servable = self
                        .sync_layer
                        .oldest_servable_input_frame(&self.local_connect_status);
                    let next = if servable.is_null() {
                        frame.try_add(1)?
                    } else {
                        std::cmp::max(frame.try_add(1)?, servable)
                    };
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::FrameSync,
                        "spectator stream cannot serve confirmed frame {} (evicted or pre-reactivation history); skipping owed frames {}..={}",
                        frame,
                        frame,
                        next.saturating_sub(1)
                    );
                    self.next_spectator_frame = next;
                    continue;
                },
                Err(error) => return Err(error),
            };

            // Validate input count matches num_players - this should always hold due to construction
            // but we recover gracefully rather than panic if somehow violated
            if inputs.len() != self.num_players {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "confirmed_inputs returned {} inputs but expected {} - skipping spectator send for frame {}",
                    inputs.len(),
                    self.num_players,
                    self.next_spectator_frame
                );
                self.next_spectator_frame = self.next_spectator_frame.try_add(1)?;
                continue;
            }

            // Validate the frame stamps before the ordered slice is serialized
            // directly (no per-frame handle map). Ascending handle order and
            // completeness are construction invariants of `confirmed_inputs`.
            for (handle, input) in inputs.iter().enumerate() {
                // Validate frame consistency - should be NULL or match expected frame
                if input.frame != Frame::NULL && input.frame != self.next_spectator_frame {
                    // Unreachable by construction: `confirmed_inputs` stamps
                    // every non-NULL returned entry with the requested frame
                    // (disconnected/frozen slots return NULL, which the guard
                    // tolerates). Retained as fail-closed defense.
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::FrameSync,
                        "Input frame {} doesn't match expected spectator frame {} for handle {}",
                        input.frame,
                        self.next_spectator_frame,
                        handle
                    );
                }
            }

            // Each frame goes out with the status each slot held for it, which
            // around a hot-join reopen is not the status now (#1097).
            #[cfg(feature = "hot-join")]
            self.fill_spectator_frame_status(frame);
            #[cfg(feature = "hot-join")]
            let frame_status = &self.spectator_frame_status;
            #[cfg(not(feature = "hot-join"))]
            let frame_status = &self.local_connect_status;

            // Send it to every running spectator, encoded once, at the first
            // spectator ready for it (#893). A spectator's Running and
            // pending-output checks come first, so one at its limit is
            // disconnected even when the inputs cannot be encoded.
            let mut encoded_frame: Option<Option<Frame>> = None;
            for endpoint in self.player_reg.spectators.values_mut() {
                if endpoint.ready_to_send_input() {
                    let frame = *encoded_frame.get_or_insert_with(|| {
                        crate::network::protocol::encode_shared_input::<T>(
                            self.num_players,
                            inputs.as_slice(),
                            &mut self.shared_input_bytes,
                        )
                    });
                    if let Some(frame) = frame {
                        endpoint.send_encoded_input(frame, &self.shared_input_bytes, frame_status);
                    }
                }
            }
            #[cfg(feature = "hot-join")]
            self.forget_forwarded_spectator_reopens(frame);

            // onto the next frame
            self.next_spectator_frame = self.next_spectator_frame.try_add(1)?;
        }

        Ok(())
    }

    /// Returns the [`Self::confirmed_frame`] contribution for a **remote** slot,
    /// or `None` when the slot's disconnect is mesh-agreed (the slot is then
    /// excluded from the confirmed-frame minimum; its frozen input value
    /// carries it).
    ///
    /// # Why (GGPO `PollNPlayers` gossip-min semantics — the N0 freeze barrier)
    ///
    /// Upstream GGPO's N-player confirmed frame (`PollNPlayers`) folds, for
    /// every slot, the minimum over every endpoint's gossiped
    /// `peer_connect_status[slot].last_frame`, **including the local view only
    /// while `local_connect_status[slot]` is not disconnected** — once the
    /// slot is locally disconnected the local term is skipped and only the
    /// gossip terms remain. This helper mirrors that exactly:
    ///
    /// - **Connected slot:** `min(local receipt, gossiped views)`. With no
    ///   contributing endpoints the local receipt alone (pre-barrier value).
    /// - **Locally disconnected, NOT yet mesh-agreed** (some running endpoint
    ///   still reports the slot connected): the gossiped views ONLY — the
    ///   local detection/freeze value is dropped from the fold.
    /// - **Mesh-agreed** (locally disconnected and no running endpoint still
    ///   reports it connected): `None`, the slot leaves the minimum.
    ///
    /// Using local receipt alone (the pre-barrier behavior) lets a survivor's
    /// confirmed frame race past the mesh-agreed freeze frame `F` of a
    /// dropping peer under asymmetric loss, with two damage mechanisms:
    ///
    /// - **Window floor (the mechanism the red repros actually hit):** the
    ///   race lets `current_frame` run so far that the `F + 1` rollback
    ///   target falls below the prediction-window floor; the S20 clamp then
    ///   re-simulates only from the floor, leaving every frame in
    ///   `(F, floor)` permanently uncorrected (the constant post-floor offset
    ///   in the red-test output shows the frozen-value re-roll itself had
    ///   SUCCEEDED — only the resimulation was clamped short).
    /// - **Ring eviction (extreme stagger only):** the dropped slot's input
    ///   at `F` is genuinely lost only once the input ring wraps over it
    ///   (receipt stagger >= the ring capacity, twice the configured queue
    ///   length since #894), at which point the convergence re-roll
    ///   `set_frozen_value_at(F)` / first-freeze `freeze_at(F)` fail-safes
    ///   into a stale value. Note that
    ///   `set_last_confirmed_frame`'s logical discard alone does NOT defeat
    ///   the re-roll: `discard_confirmed_frames` only moves the ring's
    ///   tail/length, and `confirmed_input` indexes the ring modulo its
    ///   capacity without a tail check, so a "discarded" frame's bytes remain
    ///   readable until physically overwritten.
    ///
    /// Folding the gossiped views caps the confirmed frame itself, which
    /// closes both mechanisms at `N == 3`; at `N >= 4` it strictly narrows
    /// them (see the documented residuals below).
    ///
    /// # Soundness of dropping the local term once locally disconnected
    ///
    /// The bound may then EXCEED the local freeze value `L_local` — that is
    /// safe:
    ///
    /// - Frames above `L_local` are confirmed via the frozen-value branch (the
    ///   sync layer serves the frozen `last_confirmed_input` for a
    ///   disconnected slot past its `last_frame`), which is self-consistent
    ///   regardless of confirmation pacing — no real input above `L_local` is
    ///   ever needed for them.
    /// - Any future converged freeze `F'` is the min over the convergence
    ///   fold's terms ({the possibly mined-down local view} ∪ {running
    ///   endpoints' reported values}; see
    ///   [`Self::update_player_disconnects`]). Case 1: `F'` equals the local
    ///   term. The mining-down of that term only ever comes from
    ///   endpoint-term overrides (`update_player_disconnects` passes a
    ///   `queue_min_confirmed` folded over endpoint terms into
    ///   [`Self::disconnect_player_at_frames`]), and the gossip-only bound is
    ///   <= every endpoint term, hence <= any such override — so
    ///   `confirmed <= override`, the re-roll input at the override frame is
    ///   retained (discard runs through `confirmed - 1`), and the
    ///   `override + 1` rollback target stays inside the prediction window
    ///   (the throttle caps `current <= confirmed + max_prediction`). If `F'`
    ///   is the ORIGINAL local detection value (never mined), no re-roll below
    ///   it is ever needed — the frozen value was captured at detection time,
    ///   when the pre-detection bound (which still folded the local term) had
    ///   held `confirmed <= L_local`. Case 2: `F'` equals some endpoint `j`'s
    ///   term: the gossip-only bound <= our cache of `j`'s term <= `F'`
    ///   directly. Either way confirmation never outruns data needed for any
    ///   future convergence.
    /// - **Liveness (why the local term is dropped):** connect-status
    ///   gossip travels only in Input messages, a session capped at
    ///   `confirmed + max_prediction` with a fully-acked send queue sends no
    ///   Input messages, and `update_player_disconnects` runs in
    ///   `advance_frame` BEFORE the throttle. Under asymmetric loss both
    ///   survivors can burn their entire window against the lagging receipt
    ///   `F` before either detects the drop; folding the local detection value
    ///   would then keep BOTH bounds at `F` — both capped, both gossip-mute
    ///   (KeepAlives carry no connect status). Before the connect-status
    ///   nudge existed this was a permanent, silent deadlock; with the nudge
    ///   it would still hold every staggered release hostage to the nudge
    ///   cadence. Gossip-only folding (GGPO parity) instead lifts the low
    ///   survivor's bound to its peer's stale-HIGHER gossiped view
    ///   immediately, restoring headroom so its ordinary Input packets deliver
    ///   the `disconnected@F` gossip and the mesh converges without waiting on
    ///   any timer.
    ///
    /// # Liveness closure: the connect-status nudge
    ///
    /// Gossip-only folding alone is NOT enough for liveness. The common clean
    /// drop (zero stagger: every survivor's receipt of the dying peer is
    /// EXACTLY equal, e.g. a process kill on a quiet link) leaves every
    /// post-detection gossip-only bound equal to the other survivors' stale
    /// `connected@F` caches = `F`; with every survivor capped and fully
    /// acked, no Input message ever carries the disconnected gossip and mesh
    /// agreement is unreachable — a permanent pin. At `N >= 4` the staggered
    /// variant deadlocks too: only the min-receipt survivor regains headroom,
    /// while the others each wait forever for another MUTE peer's gossip.
    /// Both pins are closed at the protocol level: while
    /// [`Self::connect_status_nudge_needed`] reports a locally-disconnected,
    /// not-yet-mesh-agreed slot, every running remote endpoint that is
    /// **input-idle** (no real Input message sent for a keepalive interval
    /// and an empty send queue — active input traffic already carries the
    /// status, so the nudge never alters an advancing session's packet
    /// stream) re-sends a status-bearing duplicate Input message built from
    /// its retained `last_acked_input` on the keepalive cadence
    /// (`UdpProtocol::send_connect_status_nudge`) — so a drop's hold is now
    /// bounded by ~`disconnect_timeout` + the nudge cadence + delivery,
    /// even when every survivor is gossip-mute. Regression-pinned by the
    /// clean-drop and N=4 mutual-mute repros in `tests/sessions/peer_drop.rs`.
    ///
    /// **Asymmetric cutoff (the nudge stops before everyone has agreed):**
    /// [`Self::connect_status_nudge_needed`] clears on LOCAL mesh agreement,
    /// but release is a GLOBAL condition — a peer that has not yet agreed
    /// still needs this session's view. From the cutoff on, that view rides
    /// only this session's real Input traffic: its next fresh send and the
    /// `running_retry_interval` retransmission of any still-unacked pending
    /// Input. The retransmission timer is therefore load-bearing for global
    /// release, which is why `on_input` refreshes its pacer
    /// (`running_last_input_recv`) only for packets that stage at least one
    /// NEW frame — a progress-free packet stream (e.g. a still-nudging peer
    /// on the keepalive cadence) must never suppress it (see the gate in
    /// `UdpProtocol::on_input` and the blackout regression in
    /// `tests/sessions/peer_drop.rs`).
    ///
    /// # `N >= 4` corners and their closure
    ///
    /// The barrier closes the desync at `N == 3` and strictly narrows it at
    /// `N >= 4`. Two `N >= 4` corners were originally documented here as open;
    /// **Session 41 arbitrated both red-test-first** and found they collapse to
    /// ONE genuine residual. The unifying invariant: confirmation can outrun a
    /// freeze frame ONLY when the low value's source endpoint LEAVES this
    /// session's fold (fold-membership asymmetry). Both folds —
    /// [`Self::remote_slot_confirmed_bound_with_topology`] (the confirmed bound) and
    /// [`Self::update_player_disconnects`] (the freeze override) — iterate the
    /// identical `is_running()` / non-reserved endpoint set, so a term in one
    /// fold is in the other (the membership is identical unconditionally).
    /// Within any snapshot the bound equals the applied freeze in the
    /// general-drop case both corners live in; an active reopened hot-join
    /// reactivation instead clamps the bound conservatively ABOVE the raw terms
    /// (`attempt_clamp`) while the override skips that handle — `bound >=
    /// override`, never an overrun. Neither corner is a regression (the
    /// pre-barrier code had no bound at all). Both require at least three
    /// survivors.
    ///
    /// - **Stale-echo freeze — NOTABUG (arbitrated S41).** A stale-low term
    ///   held by a STILL-RUNNING endpoint is folded into the confirmed bound
    ///   AND the override identically, so confirmation is pinned AT the freeze
    ///   value and never overruns it (proven by the `stale_echo_*` unit probes
    ///   and `p2p_n4_stale_echo_freeze_*` in `tests/sessions/peer_drop.rs`,
    ///   where the victim is pinned low with byte-identical confirmed state).
    ///   The only cross-call escape — a still-running endpoint adopting a lower
    ///   freeze on its disconnect-flip (`merge_peer_connect_status`'s
    ///   first-disconnect `last_frame = remote.last_frame`) below an
    ///   already-confirmed frame — is UNREACHABLE in a full mesh: for any
    ///   endpoint to gossip a low `{disconnected, F}` we would adopt, some
    ///   running endpoint must have gossiped that low `F`, and broadcast gossip
    ///   (every input packet carries the full connect-status vector; the merge
    ///   runs even for undecodable packets) delivers the same low `F` to US,
    ///   pinning our own bound at `F` before we can confirm past it. The escape
    ///   requires that source endpoint to be absent from our fold — i.e. the
    ///   double-failure relay below. (`N == 3` is doubly safe: a survivor has
    ///   one other survivor endpoint, so the flipping packet IS the term it
    ///   would min.)
    /// - **Double-failure relay — CLOSED (arbitrated S41, fixed S55).** The one
    ///   genuine residual. When the global-min origin survivor DIES (its
    ///   endpoint goes non-running and is pruned from BOTH folds) AFTER
    ///   relaying its low freeze `F` to a third survivor but BEFORE delivering
    ///   it to us, and the relay is loss-delayed, our bound (no longer folding
    ///   the dead origin) could otherwise confirm and DISCARD the dropped
    ///   slot's real inputs in `(F, window_floor]`; the relayed
    ///   `{disconnected, F}` then lands, the rollback target `F + 1` is below
    ///   the prediction-window floor, the S20 clamp keeps us live, and the
    ///   discarded frames keep our real-input state while the relaying survivor
    ///   froze at `F` — a permanent cross-survivor confirmed-STATE divergence
    ///   whose CONVERGED confirmed inputs still match (frozen at `F` on both),
    ///   so no input comparison can reveal it; only an application-supplied
    ///   state checksum covering the affected frames would. This is the
    ///   `N >= 4` instance of the discard-before-convergence residual the
    ///   barrier closed at `N == 3`; it needs TWO simultaneous failures (origin
    ///   death + relay delay).
    ///
    ///   The sequence-numbered floor round closes it: while the relay topology
    ///   is engaged ([`Self::pessimistic_floor_relay_topology`]), every poll
    ///   solicits each folded relay's CURRENT pessimistic queue-min floor over
    ///   the dedicated `FloorRequest`/`FloorReply` channel
    ///   ([`Self::pessimistic_floors`]), which surfaces a departed origin's low
    ///   even after its endpoint leaves this fold. Until a reply for the current
    ///   prune generation is fresh, [`Self::slot_round_incomplete`] holds the
    ///   slot's contribution at the current confirmed frame, so the contested
    ///   window is never confirmed and discarded; once the reply lands, the fold
    ///   consumes the reorder-immune `min(last_frame, round_floor)` and
    ///   convergence follows down. The policy is machine-verified
    ///   (`AsyncAckSoundRoundSeq` in `specs/tla/DoubleFailureRelay.tla`, S55).
    ///   The hold and release are pinned by
    ///   `confirmed_frame_post_prune_unreplied_relay_holds_at_last_confirmed`
    ///   and `remote_slot_confirmed_bound_consumes_relay_floor_round_after_prune`;
    ///   the end-to-end partitioned-certificate choreography
    ///   `p2p_n4_double_failure_certificate_partition_fails_closed` /
    ///   `p2p_n5_double_failure_certificate_partition_fails_closed` in
    ///   `tests/sessions/peer_drop.rs` guards the held frontier.
    ///
    /// The S41/S42/S44 arbitration still explains why the wire round (rather
    /// than a cheaper alternative) is required: a dead-survivor TOMBSTONE fold
    /// regresses liveness (a dead laggard's retained low term pins a still-live
    /// slot forever — `Tombstone` cfg, conflicting with the S25
    /// `is_running()`-filter arbitration), and the NO-WIRE / cache-only
    /// "inherited floor" is UNSOUND via the *corroborate-then-drop race* — a
    /// peer corroborates connected-above-floor and then drops the slot low with
    /// its disconnect gossip still in flight, so we confirm+lock real inputs
    /// above the freeze (`InheritedFloor` cfg). A cache lags the corroborator's
    /// own in-flight drop, so PASSIVE gossip alone cannot be the commitment —
    /// the fresh-ack *round* (not just a wire field) is necessary. Byzantine
    /// peers are out of scope entirely.
    ///
    /// # `N == 2` identity (normal operation)
    ///
    /// The only remote slot's gossip term is that peer's SELF-claim, which is
    /// always >= the direct receipt term (a packet carrying inputs through
    /// frame `k` carries a self-claim `>= k`), so the connected-slot min
    /// collapses to the local receipt. After the `N == 2` remote drops, its
    /// endpoint is disconnected (not running), the fold is empty and the slot
    /// is excluded exactly as before. One named transient window falls
    /// outside this identity, in the strictly CONSERVATIVE direction
    /// (the bound dips below the pure local receipt; nothing is confirmed
    /// early):
    ///
    /// - **Hot-join activation:** the host reopens the joined slot with a
    ///   synthetic `last_frame = F - 1` while the rebuilt endpoint's status
    ///   cache is still the default `{connected, NULL}`, so
    ///   [`Self::confirmed_frame`] reports `Frame::NULL` (not `F - 1`) until
    ///   the joiner's first input packet delivers real gossip.
    ///
    /// # Release/liveness of the connected-slot hold
    ///
    /// The bound rises as gossip lands (every input packet carries
    /// connect-status; the merge runs even for undecodable packets), a
    /// never-detecting survivor follows via the propagated disconnect path in
    /// [`Self::update_player_disconnects`], and a dead survivor's endpoint
    /// times out (not running) and leaves the fold — so a hold is bounded by
    /// ~`disconnect_timeout` plus gossip delivery (plus the nudge cadence
    /// when survivors are input-idle, see above). One bounded delay worth
    /// naming: a `DisconnectBehavior::Halt` peer inside an otherwise
    /// `ContinueWithout` mesh stops advancing (and therefore stops gossiping
    /// fresh views) the moment it halts, so it holds the other survivors'
    /// bounds until ITS endpoints time out and leave their folds — bounded by
    /// the same `disconnect_timeout`, but a real added delay. While held,
    /// `advance_frame` returns `Ok` with no `AdvanceFrame` request (the
    /// normal prediction-window throttle), never an error.
    ///
    /// # Hot-join reserved endpoints
    ///
    /// Reserved/rearmed hot-join endpoints can sit `Running` with a freshly
    /// reset default `{connected, NULL}` status cache before their joiner
    /// activates; folding them would pin the bound to `Frame::NULL` forever
    /// (e.g. a host whose joiner abandons the join mid-handshake), so they are
    /// skipped — matching how `remote_is_connected` and `check_initial_sync`
    /// gate them out. **Fold alignment (cross-reference):**
    /// [`Self::update_player_disconnects`]' endpoint fold carries the same
    /// reserved-endpoint guard (aligned when the N-peer survivor machinery made
    /// reserved endpoints coexist with multi-survivor folds): without it, a
    /// reserved endpoint's default `{connected, NULL}` cache would both block
    /// mesh agreement and mine convergence overrides down to `NULL` there.
    /// The **fold-membership-asymmetry gate** (Session 41's unifying invariant)
    /// for the double-failure-relay fix — slot-independent, so it is computed
    /// once and shared by [`Self::remote_slot_confirmed_bound_with_topology`] (which consumes a
    /// relay's fresh round floor) and [`Self::slot_round_incomplete`] (which arms
    /// the post-prune fresh-ack hold).
    ///
    /// The residual — and hence any need to consume a relay's PESSIMISTIC floor
    /// instead of its own `last_frame` — can arise ONLY when a low-value origin
    /// has LEFT this session's fold, i.e. this session has PRUNED a remote
    /// endpoint (an explicit `remove_player` or a disconnect timeout drove it
    /// non-running) AND a separate RELAY peer is still running to surface that
    /// pruned origin's low. Two conditions, both required:
    ///
    ///  1. `observer_pruned_a_peer`: at least one non-running, non-reserved
    ///     remote — the origin that left the fold. With every remote still
    ///     running, the one-hop fold folds each live peer's view directly (a
    ///     still-running endpoint's stale-low is the S41 *stale-echo* NOTABUG,
    ///     caught unconditionally).
    ///  2. `>= 2` running, non-reserved remotes — the residual is an N>=4
    ///     phenomenon (observer + pruned origin + a distinct RELAY + the dropped
    ///     slot). A 2-survivor mesh (one running remote after a drop) has no
    ///     relay, so the S32 barrier already converges it; consuming the
    ///     pessimistic floor there only adds a two-hop circular lag that
    ///     needlessly pins confirmation.
    ///
    /// Gating on both keeps steady-state AND N<=3 post-drop pacing at the one-hop
    /// minimum (ZERO added cost / no liveness pin) while still closing the
    /// residual the instant the N>=4 relay topology forms. **Soundness:**
    /// `specs/tla/DoubleFailureRelay.tla`'s `Baseline` (no pessimistic floor)
    /// violates `NoConfirmedDivergence` ONLY when an origin is pruned
    /// (`gone`/per-observer `pruned`) in the relay topology; outside it the
    /// one-hop fold is sound, so restricting the floor's consumption to that
    /// window is a sound strict subset of the model-verified unconditional
    /// `AsyncSoundTarget`. Reserved hot-join endpoints (a slot awaiting its
    /// joiner) are neither a prune nor a relay, so they are excluded from both.
    ///
    /// **Caveat (#1003):** that model freezes locally, with no certificate, and
    /// with this gate added it violates `NoConfirmedDivergence` at N=4.
    /// Production reached the same divergence through uncertified gossip
    /// adoption, which now fails closed, so a running session no longer newly
    /// freezes a live slot from gossip alone. The model does not describe that
    /// regime yet; a certificate-aware model is tracked with #995.
    pub(super) fn pessimistic_floor_relay_topology(&self) -> bool {
        self.relay_topology_visiting_fold_endpoints(|_| {})
    }

    /// [`Self::pessimistic_floor_relay_topology`], handing each
    /// [`Self::fold_endpoints`] endpoint to `visit` from the same walk, so
    /// [`Self::confirmed_frame`] gets both from one pass over the endpoint map.
    pub(super) fn relay_topology_visiting_fold_endpoints<'a>(
        &'a self,
        mut visit: impl FnMut(&'a UdpProtocol<T>),
    ) -> bool {
        let mut observer_pruned_a_peer = false;
        let mut running_remote_count = 0_usize;
        for endpoint in self.player_reg.remotes.values() {
            #[cfg(feature = "hot-join")]
            if self.hot_join.endpoint_is_reserved(endpoint) {
                continue;
            }
            if endpoint.is_running() {
                running_remote_count += 1;
                visit(endpoint);
            } else {
                observer_pruned_a_peer = true;
            }
        }
        let engaged =
            observer_pruned_a_peer && running_remote_count >= 2 && !self.every_drop_settled();
        #[cfg(test)]
        self.last_relay_topology.store(
            if engaged { 2 } else { 1 },
            std::sync::atomic::Ordering::Relaxed,
        );
        engaged
    }

    /// `true` when no drop this session knows of can still need the floor
    /// round (#995).
    ///
    /// Let `S` be the slots this session committed under a quorum
    /// certificate (`coordinated_drop.committed`) that are locally
    /// disconnected. The drops are settled when every pruned endpoint's slots
    /// are in `S` and every running, non-reserved relay reports exactly `S`
    /// disconnected: each pruned slot is then committed and mesh-agreed, and
    /// no relay reports a disconnect that is not settled here.
    ///
    /// A certificate freezes a slot at the cut, the maximum receipt of a
    /// strict-majority quorum, so the hazard the round guards against (a
    /// queue-min freeze below what a pruned observer confirmed) needs an
    /// uncertified freeze. A relay that holds one for a slot outside `S` (a
    /// reserved slot, an aborted reopen, a `Suppress` lowering of an unfenced
    /// freeze) reports a set other than `S`, which keeps the round engaged.
    /// The hot-join paths that reopen, restore, or reseed a slot are in
    /// neither model, so the round also stays engaged while a reactivation or
    /// serve is in flight ([`HotJoinState::reactivation_in_flight`]). A later
    /// prune leaves an endpoint with no commit, which re-engages the gate, and
    /// [`Self::reset_floor_round_on_prune`] resets every relay's freshness for
    /// it; [`Self::drive_floor_round`] also resets it while the gate is off,
    /// so re-engaging without a prune waits for a fresh round too.
    ///
    /// `specs/tla/RelayDisengage.tla` checks the rule with certified freezes:
    /// every gate there, `Off` included, keeps `NoConfirmedDivergence`.
    /// `DoubleFailureRelay.tla` has no commits, so its `..._Disengage` rule
    /// never disengages; there the two weakened rules (`..._MeshAgreedOnly`,
    /// `..._Uncommitted`) diverge, which is why both conjuncts are kept. This
    /// check is slightly stricter than the modeled rule: a committed slot
    /// whose endpoint is not pruned (a reserved hot-join slot) must be
    /// mesh-agreed too, which only keeps the round on longer.
    ///
    /// The relay gate reaches this only after a prune with at least two
    /// running relays; [`Self::apply_settled_drop_cuts`] also runs it on every
    /// advance while a drop is committed (#986). A relay reports at least `S`
    /// when it reports every member, so it reports exactly `S` when its
    /// disconnected count ([`UdpProtocol::peer_disconnected_count`]) is `|S|`.
    /// Both callers therefore rely on that count being exact in release
    /// builds: the disconnect fold's fail-closed handling of uncertified
    /// gossip (#1003) runs only when this check fails, for example when a
    /// relay reports a slot outside `S`. One walk over the
    /// endpoints, `O(R * C)` for `R` remote endpoints and `C` committed
    /// slots, plus one map lookup per pruned slot. Allocation-free: up to
    /// [`SETTLED_SLOTS_INLINE`] settled slots are copied to the stack once.
    fn every_drop_settled(&self) -> bool {
        let committed = &self.coordinated_drop.committed;
        if committed.is_empty() {
            return false;
        }
        #[cfg(feature = "hot-join")]
        if self.hot_join.reactivation_in_flight() {
            return false;
        }
        let locally_disconnected = |handle: PlayerHandle| {
            self.local_connect_status
                .get(handle.as_usize())
                .is_some_and(|status| status.disconnected)
        };
        // `S` on the stack, so each relay reads it without walking the map;
        // a larger `S` falls back to the map walk.
        let mut settled_inline = [PlayerHandle::new(0); SETTLED_SLOTS_INLINE];
        let mut settled_count = 0_usize;
        for &handle in committed.keys() {
            if locally_disconnected(handle) {
                if let Some(slot) = settled_inline.get_mut(settled_count) {
                    *slot = handle;
                }
                settled_count += 1;
            }
        }
        let settled_slots = settled_inline.get(..settled_count);
        self.player_reg.remotes.values().all(|endpoint| {
            if !self.endpoint_in_relay_gate(endpoint) {
                return true;
            }
            if endpoint.is_running() {
                endpoint.peer_disconnected_count() == settled_count
                    && match settled_slots {
                        Some(slots) => slots
                            .iter()
                            .all(|&handle| endpoint.peer_connect_status(handle).disconnected),
                        None => committed.keys().all(|&handle| {
                            !locally_disconnected(handle)
                                || endpoint.peer_connect_status(handle).disconnected
                        }),
                    }
            } else {
                endpoint
                    .handle_slice()
                    .iter()
                    .all(|&handle| committed.contains_key(&handle) && locally_disconnected(handle))
            }
        })
    }

    /// Whether the relay gate considers `endpoint` at all: reserved hot-join
    /// endpoints (a slot awaiting its joiner) are neither a prune nor a relay.
    /// Without hot-join no endpoint is reserved. One function serves both
    /// builds so the mutation lane, which builds with hot-join, has no
    /// compiled-out variant whose mutants could only survive.
    #[cfg_attr(not(feature = "hot-join"), allow(clippy::unused_self))]
    fn endpoint_in_relay_gate(&self, endpoint: &UdpProtocol<T>) -> bool {
        #[cfg(feature = "hot-join")]
        let reserved = self.hot_join.endpoint_is_reserved(endpoint);
        #[cfg(not(feature = "hot-join"))]
        let reserved = {
            let _ = endpoint;
            false
        };
        !reserved
    }

    /// Detects running→pruned endpoint transitions and, when any occurred,
    /// resets EVERY endpoint's floor freshness (the spec's whole-row `ackFresh`
    /// reset) so the observer re-completes a post-prune round before trusting
    /// any relay's floor again.
    ///
    /// Returns `true` when at least one endpoint pruned. Callers must run this
    /// after every pass that can prune an endpoint (`drive_floor_round` before
    /// the endpoint poll, `advance_frame` again after the
    /// propagated-disconnect fold) so a prune applied later in the same
    /// advance cannot leave a stale fresh generation behind.
    pub(super) fn reset_floor_round_on_prune(&mut self) -> bool {
        let mut pruned_any = false;
        for endpoint in self.player_reg.remotes.values_mut() {
            if endpoint.detect_prune_transition() {
                pruned_any = true;
            }
        }
        if !pruned_any {
            return false;
        }
        for endpoint in self.player_reg.remotes.values_mut() {
            endpoint.reset_floor_freshness();
        }
        // A prune invalidates any cached fold. When the relay topology was
        // active before the prune, the fold may have consumed a relay's
        // pre-prune `round_floor`; and the prune itself can drop the topology
        // below the gate, so testing only the post-prune topology is not
        // enough. Clearing outside the relay topology costs one recompute on a
        // prune, which is strictly cheaper than risking an over-confirmed fold.
        self.confirmed_frame_cache = None;
        true
    }

    /// Drives the floor-round protocol every
    /// [`poll_remote_clients`](Self::poll_remote_clients) (the
    /// double-failure-relay connected-relay reorder fix; verified-sound mode
    /// `AsyncAckSoundRoundSeq` in `specs/tla/DoubleFailureRelay.tla`, S55).
    ///
    /// Three steps, in order:
    /// 1. **Detect prunes → reset freshness.** Every running→pruned
    ///    remote-endpoint transition resets EVERY endpoint's floor freshness
    ///    ([`UdpProtocol::reset_floor_freshness`]), so a fresh prune invalidates
    ///    every prior round reply and forces the observer to re-complete the round
    ///    before trusting a connected relay's floor (the
    ///    spec's `Prune` resetting the whole `ackFresh` row, so the observer must
    ///    complete a fresh POST-prune round before it again trusts any relay's
    ///    floor).
    /// 2. **Answer received requests.** Any endpoint holding a `FloorRequest`
    ///    (we are a relay for that peer) is answered with this session's CURRENT
    ///    [`Self::pessimistic_floors`] (computed once), echoing the request's
    ///    `round_seq` (the spec's `SendAck` depositing the source's CURRENT
    ///    floor). Drained AFTER the prune handling so the reply is freshest.
    /// 3. **Push the request-needed flag.** Each folded (running, non-reserved)
    ///    relay in the relay topology is flagged so its `poll` keeps issuing
    ///    `FloorRequest`s, about one per frame without waiting for earlier
    ///    replies (#979) —
    ///    issued CONTINUOUSLY (not stopped once a reply lands) so the cached
    ///    floor tracks the relay's advancing pessimistic floor for live slots.
    pub(super) fn drive_floor_round(&mut self) {
        // 1. Prune detection (see `reset_floor_round_on_prune`).
        self.reset_floor_round_on_prune();

        // 2. Answer pending FloorRequests with our current pessimistic floors.
        if self
            .player_reg
            .remotes
            .values()
            .any(UdpProtocol::has_pending_floor_request)
        {
            let floors = self.pessimistic_floors();
            for endpoint in self.player_reg.remotes.values_mut() {
                if let Some(round_seq) = endpoint.take_pending_floor_request() {
                    // A request is only recorded while Running (state-gated in
                    // `handle_message`); guard the reply on `is_running` anyway so
                    // a since-disconnected endpoint does not emit a stale reply.
                    if endpoint.is_running() {
                        endpoint.send_floor_reply(round_seq, &floors);
                    }
                }
            }
        }

        // 3. Flag each folded relay so it keeps re-issuing FloorRequests.
        let relay_topology = self.pessimistic_floor_relay_topology();
        // #995: when the gate turns off, no round runs until it re-engages,
        // so a reply cached now must not count as fresh then. Resetting
        // freshness once here suffices: no request is sent while the gate is
        // off, so no later reply can be serial-newer than the reset.
        let retire_round = !relay_topology && self.floor_round_gate_engaged;
        self.floor_round_gate_engaged = relay_topology;
        for endpoint in self.player_reg.remotes.values_mut() {
            #[cfg(feature = "hot-join")]
            let reserved = self.hot_join.endpoint_is_reserved(endpoint);
            #[cfg(not(feature = "hot-join"))]
            let reserved = false;
            let request_needed = relay_topology && endpoint.is_running() && !reserved;
            endpoint.set_floor_request_needed(request_needed);
            if retire_round {
                endpoint.reset_floor_freshness();
            }
        }
    }

    /// Returns `true` when slot `handle` must take the **post-prune fresh-ack
    /// HOLD** of the double-failure-relay floor round (the verified-sound mode
    /// `AsyncAckSoundRoundSeq` in `specs/tla/DoubleFailureRelay.tla`, S55 — the
    /// connected-relay reorder facet; this subsumes the S49 cold-cache facet
    /// `AsyncAckSoundFresh`): the relay-topology gate
    /// ([`Self::pessimistic_floor_relay_topology`]) is engaged AND some folded
    /// running, non-reserved remote reports `handle` **connected** but has NOT
    /// yet delivered a `FloorReply` for the current prune generation
    /// ([`UdpProtocol::floor_round_is_fresh`] is `false`).
    ///
    /// Such a connected relay's connect-status `last_frame` cannot be trusted as
    /// its floor: it is its own (possibly high) receipt, NOT a freeze, so it can
    /// hide a departed origin's low the relay still folds. We must complete a
    /// fresh post-prune **round** — issue a `FloorRequest`, await the relay's
    /// reorder-immune `FloorReply` — before trusting its floor. While the round
    /// is incomplete,
    /// [`Self::confirmed_frame`] caps such a slot's contribution at the current
    /// confirmed frame (the spec's `CurBound` hold), holding until every folded
    /// connected relay replies at the current generation or the slot mesh-agrees.
    /// (A relay reporting `handle` **disconnected** is excluded: its `last_frame`
    /// IS its authoritative queue-min freeze — merged reorder-safely by
    /// `merge_peer_connect_status` — so [`Self::remote_slot_confirmed_bound_with_topology`]
    /// folds it directly with no round, the S53 disconnected-relay closure.)
    ///
    /// This is the **observer-side fresh-ack ROUND**: a `Prune` resets freshness
    /// for every relay ([`UdpProtocol::reset_floor_freshness`]), so a fresh prune
    /// re-arms the hold until the round completes again — exactly the
    /// spec's "complete a post-prune round before trusting any relay's floor."
    /// It defeats the **stale-first race** the passive `ConnectionStatus.epoch`
    /// gate could not (`AsyncAckSoundEpoch`, machine-DISPROVEN in S52): a
    /// reordered stale-HIGH gossip floor never lands in the round's dedicated
    /// reply cache ([`UdpProtocol::round_floor`]) and never marks the round fresh.
    ///
    /// **ZERO COST OUTSIDE THE RELAY TOPOLOGY:** `relay_topology` requires this
    /// session to have pruned a remote AND ≥2 remotes still running (the N≥4
    /// double-failure shape), so in 2-/3-peer sessions and the steady state this
    /// always returns `false` and confirmation paces at the one-hop minimum.
    pub(super) fn slot_round_incomplete(&self, handle: PlayerHandle, relay_topology: bool) -> bool {
        if !relay_topology {
            return false;
        }
        #[cfg(test)]
        self.slot_round_walks
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.slot_round_walk(handle)
    }

    /// The endpoint walk behind [`Self::slot_round_incomplete`], without its
    /// relay-topology gate: does some fold endpoint report `handle` connected
    /// while its floor round is unfresh?
    pub(super) fn slot_round_walk(&self, handle: PlayerHandle) -> bool {
        self.player_reg.remotes.values().any(|endpoint| {
            if !endpoint.is_running() {
                return false;
            }
            #[cfg(feature = "hot-join")]
            if self.hot_join.endpoint_is_reserved(endpoint) {
                return false;
            }
            let status = endpoint.peer_connect_status(handle);
            !status.disconnected && !endpoint.floor_round_is_fresh()
        })
    }

    /// Returns the [`Self::confirmed_frame`] contribution for remote slot
    /// `handle`, or `None` once its disconnect is mesh-agreed (the GGPO
    /// `PollNPlayers` fold; the rules are in the rustdoc of
    /// [`Self::pessimistic_floor_relay_topology`]).
    ///
    /// The slot-independent relay-topology gate is supplied by the caller:
    /// [`Self::confirmed_frame`] folds every slot and already computes the
    /// gate once; without this entry point each per-slot fold would rescan
    /// every remote endpoint to recompute the same predicate, making the
    /// steady-mesh fold pay an extra O(N²) pass. The gate changes only the
    /// folded value, never whether the slot folds, so a caller that reads only
    /// `is_some()` may pass `false`.
    pub(super) fn remote_slot_confirmed_bound_with_topology<'a>(
        &'a self,
        handle: PlayerHandle,
        local_status: &ConnectionStatus,
        relay_topology: bool,
        fold_endpoints: impl IntoIterator<Item = &'a UdpProtocol<T>>,
    ) -> Option<Frame> {
        let observation = self.remote_slot_confirmed_bound_observation_over(
            handle,
            local_status,
            relay_topology,
            fold_endpoints,
        );
        if observation.lower_floor_consumed {
            self.record_sometimes_state(SOMETIMES_LOWER_FLOOR_CONSUMED);
        }
        observation.bound
    }

    /// Test convenience: [`Self::remote_slot_confirmed_bound_with_topology`]
    /// with this session's own relay gate and fold endpoints.
    #[cfg(test)]
    pub(super) fn remote_slot_confirmed_bound(
        &self,
        handle: PlayerHandle,
        local_status: &ConnectionStatus,
    ) -> Option<Frame> {
        self.remote_slot_confirmed_bound_with_topology(
            handle,
            local_status,
            self.pessimistic_floor_relay_topology(),
            self.fold_endpoints(),
        )
    }

    /// Computes the production fold and its exact lower-floor predicate without
    /// mutating the observation census. Hidden diagnostics use this pure path so
    /// reading diagnostic state can never manufacture coverage.
    ///
    /// `relay_topology` is the slot-independent
    /// [`Self::pessimistic_floor_relay_topology`] result; folds that call this
    /// once per slot pass the shared value so the predicate is not rescanned.
    pub(super) fn remote_slot_confirmed_bound_observation(
        &self,
        handle: PlayerHandle,
        local_status: &ConnectionStatus,
        relay_topology: bool,
    ) -> RemoteSlotConfirmedBoundObservation {
        self.remote_slot_confirmed_bound_observation_over(
            handle,
            local_status,
            relay_topology,
            self.fold_endpoints(),
        )
    }

    /// The endpoints every confirmation fold reads: running ones, minus
    /// hot-join reserved endpoints. Neither filter depends on the slot, so a
    /// whole-mesh fold can collect this list once and reuse it for every slot.
    /// [`Self::relay_topology_visiting_fold_endpoints`] visits exactly these
    /// endpoints; `fold_endpoint_list_differential` pins that the two agree.
    pub(super) fn fold_endpoints(&self) -> impl Iterator<Item = &UdpProtocol<T>> + '_ {
        self.player_reg.remotes.values().filter(move |endpoint| {
            #[cfg(feature = "hot-join")]
            if self.hot_join.endpoint_is_reserved(endpoint) {
                return false;
            }
            endpoint.is_running()
        })
    }

    /// [`Self::remote_slot_confirmed_bound_observation`] over a caller-supplied
    /// [`Self::fold_endpoints`] sequence.
    // Only the hot-join reactivation shield reads `self`.
    #[cfg_attr(not(feature = "hot-join"), allow(clippy::unused_self))]
    pub(super) fn remote_slot_confirmed_bound_observation_over<'a>(
        &'a self,
        handle: PlayerHandle,
        local_status: &ConnectionStatus,
        relay_topology: bool,
        fold_endpoints: impl IntoIterator<Item = &'a UdpProtocol<T>>,
    ) -> RemoteSlotConfirmedBoundObservation {
        // N-peer pending-reactivation shield, bound leg (companion to the
        // fold shield in `update_player_disconnects`): while this survivor
        // holds the REOPENED attempt `(handle, F)`, the attempt owns the
        // slot's status, but the paused coordinator (and any not-yet-reopened
        // survivor) keeps gossiping the pre-attempt `{disconnected, f0}`
        // truth, re-sticking this session's caches (the merge floor is
        // deliberately NOT armed pre-commit — see
        // `UdpProtocol::arm_reactivation_floor`). Folding those claims raw
        // would dip this survivor's confirmed bound to `f0` for the whole
        // attempt, freezing its own advance and stalling spectator/replay
        // flushes mid-join. They are therefore folded CLAMPED to the seeded
        // `F - 1` — the value the reopen seed stamped and the commit-receipt
        // re-seed would restore — never skipped (session-33 round-3 review
        // Finding 1: a skip removes the cap with the dip, and a post-reopen
        // ABORTED world then lets a leaked survivor confirm past `F`).
        //
        // Soundness, quantified over BOTH worlds:
        // - **Aborted (or still-open) world:** the clamp guarantees
        //   `confirmed < F` while the pending is held, so the eventual
        //   restore (`disconnect_frame = min(.., F)`) never re-simulates a
        //   frame this session already confirmed. The cap is engaged before
        //   `confirmed` could cross `F`: crossing requires every live peer's
        //   slot bound `>= F`, hence receiving each live peer's inputs at
        //   `>= F` — and every validated `Input` packet merges that peer's
        //   full connect-status vector first (`UdpProtocol::on_input` hoists
        //   the merge), delivering its `{disconnected, f0}` claim for
        //   `handle` (every participant that has CONCLUDED the attempt holds
        //   `{disconnected, f0}` in an aborted world: never-reopened peers
        //   kept it, reopened peers restore it once the abort reaches them,
        //   the coordinator never left it pre-commit — but a STILL-PENDING
        //   reopened peer that has not heard the abort keeps gossiping a
        //   CONNECTED claim the legal leak may have raised past `F`, which
        //   folds raw; see the residual below). Input gossip now always merges;
        //   graceful disconnect uses a separate Goodbye body. Frames
        //   in `(f0, F)` confirmed under the clamp are frozen-served
        //   byte-identically on every peer (the sync-layer reactivation
        //   floor serves `(v0, Disconnected)` there), so nothing leaks —
        //   `(f0, v0)` is mesh-uniform here as a real precondition, not an
        //   assumption: directive acceptance and the serve open both
        //   fail-closed-defer until the slot's freeze convergence has landed
        //   (session-33 round-5 review Finding 1), with the N>=4
        //   fold-pruning relay lowering the documented residual.
        //   Residual (the true boundary): the cap requires at least one
        //   folded DISCONNECTED claim — or a folded STALE connected claim
        //   `<= F - 1` (a starved still-pending survivor's reopen seed, or
        //   a contract-honoring joiner's self-claim), which pins the min
        //   raw. A still-pending reopened survivor folds a CONNECTED claim
        //   the legal leak may have raised past `F`, and connected claims
        //   never clamp — so the uncapped region is: coordinator dead (or
        //   pruned from this fold) AND every folded live peer itself a
        //   still-pending reopened leak-fed survivor; only-the-joiner-left
        //   (everyone-else-dead) is its degenerate sub-shape, not the whole
        //   region. Consequence: in the coordinator-DEAD shape every
        //   survivor that crosses `F` holds the same leg-1 evidence and the
        //   eventual closes COMMIT-ARM CONSISTENTLY with each other (if any
        //   folded peer were starved/restored, its claim would instead
        //   pin/clamp everyone below `F` and all closes abort-arm) — no
        //   disagreeing live counterpart. The asymmetric coordinator-PRUNED
        //   variant (alive and folded in another survivor's fold, link-dead
        //   toward this one) does have a living divergence counterpart, but
        //   additionally requires a full disconnect-timeout link death plus
        //   sustained suppression of the per-poll re-ack-driven abort
        //   re-delivery. All variants are bounded by the chunk-N4 joiner
        //   contract (no self-claim past `F - 1` pre-commit; teardown on
        //   coordinator loss), and resolution defers to the
        //   joiner-endpoint-death close.
        // - **Committed world:** the clamp is transiently conservative — the
        //   bound holds at `F - 1` until the `JoinCommitted` receipt clears
        //   the pending (~1 RTT, the same conservative-lag class as the rest
        //   of the design), after which the re-seed + armed floor take over
        //   and the bound follows the normal rules. A committed-era re-drop
        //   claim `{disconnected, >= F}` arriving early is also clamped —
        //   conservative, and the evidence read
        //   (`npeer_attempt_commit_evidence`) reads the raw caches, so close
        //   discrimination is unaffected.
        // - **Mid-attempt (the dip the shield was built for):** the clamp is
        //   `F - 1`, not `f0`, so the spectator/replay flush keeps draining
        //   through `F - 1` (pinned by the spectator-flush test).
        #[cfg(feature = "hot-join")]
        let attempt_clamp = self
            .hot_join
            .pending_reactivation
            .as_ref()
            .filter(|pending| pending.reopened && pending.handle == handle)
            .map(|pending| {
                safe_frame_sub!(
                    pending.frame,
                    1,
                    "P2PSession::remote_slot_confirmed_bound pending clamp"
                )
            });
        // Fold-membership-asymmetry gate (Session 41's unifying invariant) — see
        // [`Self::pessimistic_floor_relay_topology`] for the full rationale. The
        // double-failure-relay residual (and hence any need to consume a relay's
        // PESSIMISTIC floor instead of its own `last_frame`) can arise ONLY in the
        // N>=4 relay topology: this session has PRUNED a remote AND >= 2 remotes
        // still run. Outside it, the one-hop fold below is sound (S41 *stale-echo*
        // NOTABUG), and consuming the floor only adds needless pacing lag.
        let consume_round_floor = relay_topology;
        let mut any_reports_connected = false;
        let mut gossip_min: Option<Frame> = None;
        let mut lower_floor_consumed = false;
        for endpoint in fold_endpoints {
            let status = endpoint.peer_connect_status(handle);
            // Double-failure-relay fix (audit follow-up; verified-sound mode
            // `AsyncAckSoundRoundSeq` in `specs/tla/DoubleFailureRelay.tla`, S55):
            // for a CONNECTED relay in the N>=4 relay topology, fold its
            // PESSIMISTIC confirmed floor — the `min` over its own receipt/freeze
            // AND every source IT folds — surfacing a departed global-min origin's
            // low that THIS session has already pruned from its own fold, so we
            // hold confirmation at the mesh minimum instead of confirming +
            // discarding the dropped slot's real inputs above a freeze the
            // relaying survivor will agree to (the N>=4 discard-before-convergence
            // residual). The pessimistic floor is always `<= last_frame`, so this
            // never confirms HIGHER than the legacy fold (no safety regression).
            //
            // The floor is read from the **reorder-immune round-reply cache**
            // ([`UdpProtocol::round_floor`]): `round_floor` is written ONLY by a
            // `FloorReply` whose `round_seq` is strictly newer than the latest
            // accepted, does not exceed any request actually issued, and reports
            // every slot — so a reordered stale, unsolicited, or incomplete reply
            // is rejected (the connected-relay reorder hazard a plain
            // `Input`-gossip floor cache could not survive). We fold
            // it ONLY when the round is FRESH for
            // this generation (`floor_round_is_fresh`); while it is not fresh the
            // relay contributes its (high) `last_frame` here and
            // [`Self::confirmed_frame`]'s `slot_round_incomplete` HOLD caps the
            // slot at the current confirmed frame — never advancing on an
            // unconfirmed connected-relay floor. A relay that has replied but with
            // `Frame::NULL` for this slot (it reports no floor) folds `last_frame`
            // alone. This is the spec's `min(PessimisticFloor, roundFloor)` with
            // the post-prune `ackFresh` hold; it closes the connected-relay reorder
            // sub-shape (the last open player-vs-player desync) and subsumes the
            // S50 warm gossip-floor consume and the S49/S51 cold-cache hold.
            //
            // **Fold the MIN of `last_frame` AND the round floor** (not the round
            // floor alone): `PessimisticFloor` in the spec already folds every
            // folded peer's reorder-safe `last_frame`, and a relay's round reply
            // can go STALE if the relay lowers its OWN view of the slot AFTER
            // replying but BEFORE the observer's next prune re-issues the round
            // (the relay does not re-reply unsolicited). `last_frame`, merged
            // REORDER-SAFELY by `merge_peer_connect_status` (it converges a
            // disconnect down and never resurrects), then carries the relay's
            // freshly-lowered view; the round floor adds the departed origin's low
            // the observer can no longer see directly. The min folds both.
            //
            // **Mid-game-drop reorder facet, DISCONNECTED-relay sub-shape (S53).**
            // A relay reporting the slot **disconnected** folds its connect-status
            // `last_frame` — that term IS its authoritative queue-min freeze
            // (equal to the true floor for a disconnected slot), reorder-safe, so
            // confirmation can never outrun the freeze via a disconnected relay.
            //
            // **Poll-only disconnected relay (#444).** The freeze term is only
            // authoritative once the relay has MINED its status. A relay that is
            // being polled without advancing (application pause, `AppModel::Obey`
            // wait pause, CPU stall) can answer a FRESH floor round with a floor
            // below its un-mined `status.last_frame`: the round's pessimistic
            // fold already includes a lower disconnected peer view the status
            // merge has not applied yet. Ignoring that fresh floor lets the
            // observer confirm past the true freeze before the relay advances
            // and mines down. Folding the `min` of both terms is safe in every
            // ordering: the round reply is generation-fresh and reorder-immune,
            // and it can only lower the bound (never raise it), exactly like the
            // connected-relay path. A stale-HIGH round reply stays ignored by
            // the `min` (the status freeze wins), preserving the S53 reorder
            // guarantee.
            let round_floor = endpoint.round_floor(handle);
            let reported = if consume_round_floor
                && endpoint.floor_round_is_fresh()
                && round_floor != Frame::NULL
            {
                if round_floor < status.last_frame {
                    lower_floor_consumed = true;
                }
                std::cmp::min(status.last_frame, round_floor)
            } else {
                status.last_frame
            };
            #[cfg(not(feature = "hot-join"))]
            let folded_frame = reported;
            #[cfg(feature = "hot-join")]
            let folded_frame = if status.disconnected {
                attempt_clamp.unwrap_or(reported)
            } else {
                reported
            };
            if !status.disconnected {
                any_reports_connected = true;
            }
            gossip_min = Some(match gossip_min {
                Some(gossip) => std::cmp::min(gossip, folded_frame),
                None => folded_frame,
            });
        }
        let bound = match (local_status.disconnected, any_reports_connected, gossip_min) {
            // Connected slot, no contributing endpoints: the local receipt
            // alone (pre-barrier behavior).
            (false, _, None) => Some(local_status.last_frame),
            // Connected slot: barrier bound = min(local receipt, gossip).
            (false, _, Some(gossip)) => Some(std::cmp::min(local_status.last_frame, gossip)),
            // Locally disconnected but NOT yet mesh-agreed: gossip terms ONLY
            // (GGPO `PollNPlayers` parity — the liveness-critical arm; folding
            // the local term here pins capped survivors against their own
            // detection value, see the rustdoc).
            (true, true, Some(gossip)) => Some(gossip),
            // Unreachable: `any_reports_connected` implies at least one folded
            // endpoint, so `gossip_min` is `Some`. Handle the impossible
            // combination conservatively as mesh-agreed (exclude the slot)
            // rather than panicking or inventing a value.
            (true, true, None) => None,
            // Mesh-agreed disconnect (no running endpoint still reports the
            // slot connected; also covers the empty-fold `N == 2` post-drop
            // case): exclude the slot — the frozen value carries it.
            (true, false, _) => None,
        };
        RemoteSlotConfirmedBoundObservation {
            bound,
            lower_floor_consumed,
        }
    }

    /// Computes this peer's per-slot **pessimistic confirmed floor** vector — the
    /// double-failure-relay fix's pessimistic queue-min report, delivered in a
    /// [`FloorReply`](crate::network::messages::FloorReply) when this peer is a
    /// relay answering an observer's floor-round request (verified-sound mode
    /// `AsyncAckSoundRoundSeq` in
    /// [`specs/tla/DoubleFailureRelay.tla`](https://github.com/wallstop/fortress-rollback)).
    ///
    /// This is the **canonical** definition of the floor's fold; the observer's
    /// reply cache ([`UdpProtocol::round_floor`]) and the consumer
    /// ([`Self::remote_slot_confirmed_bound_with_topology`]) both describe themselves by
    /// deferring here, so the one fact lives in one place.
    ///
    /// [`UdpProtocol::round_floor`]: crate::network::protocol::UdpProtocol
    ///
    /// For each slot, the value is `min` over (a) this peer's own
    /// `local_connect_status[slot].last_frame` (its own receipt/freeze) and (b)
    /// every running, non-reserved remote endpoint that reports the slot
    /// **DISCONNECTED** — its `peer_connect_status(slot).last_frame`, a committed
    /// FREEZE. A remote that reports the slot **connected** (a live RECEIPT) is
    /// NOT folded, and a `Frame::NULL` disconnected view (no info) is skipped.
    ///
    /// **Why only disconnected views?** The residual's low is always a departed
    /// origin's *committed freeze* — a slot the origin reports DISCONNECTED at
    /// frame `F`. Surfacing that is the round's whole purpose: an observer that
    /// has pruned the origin from its own fold can still hold its confirmation at
    /// `F` (the observer consumes a relay's reply in
    /// [`Self::remote_slot_confirmed_bound_with_topology`]), instead of confirming + discarding
    /// the dropped slot's real inputs above the freeze the mesh will later agree
    /// to. A *connected* receipt, by contrast, is a live value the observer
    /// already folds directly one-hop; folding a relay's (possibly stale, lagging,
    /// or dropping-but-not-yet-pruned) connected receipt of a LIVE slot as a
    /// two-hop low would circularly pin live-slot confirmation in a capped mesh.
    ///
    /// **Deviation from the spec, and why it stays sound.** The verified
    /// `AsyncAckSoundRoundSeq` mode's `PessimisticFloor` folds EVERY non-pruned
    /// folded source's `cacheLast` regardless of its connected/disconnected state;
    /// this `src/` fold is a STRICT SUBSET (disconnected sources only). It is sound
    /// because the residual's binding safety low — a frame the observer would
    /// wrongly confirm + discard above — is always a committed FREEZE (a
    /// disconnected term, `>=` the mesh global-min). The omitted *connected*
    /// `cacheLast` terms are real RECEIPTS (`>=` the sender's own receipt `>=` the
    /// global-min), never a freeze below it, so dropping them cannot raise the
    /// floor above any freeze the mesh will agree to. The spec keeps those
    /// connected terms only as conservative liveness lag (the same term the
    /// *unsound* `Tombstone` candidate over-retained); the subset removes that lag
    /// — required here because the `src/` model, unlike the one-slot spec, has LIVE
    /// slots whose connected receipts would otherwise circularly pin.
    ///
    /// The endpoint-set membership mirrors [`Self::remote_slot_confirmed_bound_with_topology`]
    /// (skip non-running and reserved hot-join endpoints). The consumer applies
    /// the mirror-image fallback (a reported `Frame::NULL` is read as "use
    /// `last_frame`").
    ///
    /// Because remote connected/no-info views are not folded, this yields
    /// `Frame::NULL` for a slot ONLY when this peer's OWN receipt
    /// (`local_connect_status[slot].last_frame`) is `Frame::NULL` and no remote
    /// reports a lower freeze — i.e. this peer is itself cold for the slot. A
    /// receiver reads that `Frame::NULL` as "fall back to `last_frame`" — see
    /// [`Self::remote_slot_confirmed_bound_with_topology`], which folds `last_frame` whenever
    /// the reported floor is `Frame::NULL`.
    pub(super) fn pessimistic_floors(&self) -> Vec<Frame> {
        // alloc-bound: `num_players` is validated at session construction (mirrors `local_connect_status`).
        let mut floors = Vec::with_capacity(self.num_players);
        for idx in 0..self.num_players {
            let handle = PlayerHandle::new(idx);
            let mut floor = self
                .local_connect_status
                .get(idx)
                .map_or(Frame::NULL, |status| status.last_frame);
            for endpoint in self.player_reg.remotes.values() {
                if !endpoint.is_running() {
                    continue;
                }
                #[cfg(feature = "hot-join")]
                if self.hot_join.endpoint_is_reserved(endpoint) {
                    continue;
                }
                // Fold a remote source's view of this slot ONLY when that source
                // reports the slot **DISCONNECTED** — i.e. a committed FREEZE. The
                // residual's low is always a departed origin's committed freeze (a
                // disconnected view at frame `F`); surfacing it is the round's whole
                // purpose. A CONNECTED view is a live RECEIPT — a value the observer
                // already folds directly one-hop — and folding it here would surface
                // a stale/lagging (or dropping-but-not-yet-pruned) peer's receipt of
                // a LIVE slot as a two-hop low, circularly pinning live-slot
                // confirmation in a capped mesh. (A `Frame::NULL` disconnected view
                // is no-info and skipped, matching the original no-info skip.)
                let cached = endpoint.peer_connect_status(handle);
                if cached.disconnected && cached.last_frame != Frame::NULL {
                    floor = std::cmp::min(floor, cached.last_frame);
                }
            }
            floors.push(floor);
        }
        floors
    }

    /// Returns `true` while any remote slot is **locally disconnected but not
    /// yet mesh-agreed** — exactly the window in which
    /// [`Self::remote_slot_confirmed_bound_with_topology`] still returns `Some` for a
    /// disconnected slot. While true, every running remote endpoint must keep
    /// gossiping our connect status even when input-idle (the protocol-level
    /// connect-status nudge, `UdpProtocol::set_connect_status_nudge`):
    /// otherwise capped, fully-acked survivors are gossip-mute and mesh
    /// agreement can never be reached. Allocation-free; called once per
    /// [`Self::poll_remote_clients`].
    pub(super) fn connect_status_nudge_needed(&mut self) -> bool {
        let drop_awaiting_agreement =
            self.local_connect_status
                .iter()
                .enumerate()
                .any(|(idx, status)| {
                    let handle = PlayerHandle::new(idx);
                    // Local players can never be disconnected; the guard keeps the
                    // helper's contract honest if that ever changes.
                    // Only `is_some()` is read, and the relay gate changes
                    // the folded value, never whether the slot folds, so the
                    // gate is not evaluated here.
                    status.disconnected
                        && !self.player_reg.is_local_player(handle)
                        && self
                            .remote_slot_confirmed_bound_with_topology(
                                handle,
                                status,
                                false,
                                self.fold_endpoints(),
                            )
                            .is_some()
                });
        if drop_awaiting_agreement {
            return true;
        }
        let nudge = self.gossip_holds_confirmation_below_receipts();
        // `gossip_holds_confirmation_below_receipts` stores the fold it
        // computed; `poll_remote_clients` clears it when an event mutates a
        // folding input.
        nudge
    }

    /// Cold-start / catch-up gossip hold (the no-drop sibling of the
    /// drop-awaiting-agreement nudge arm): `true` when the mesh-gossip fold
    /// pins [`confirmed_frame`](Self::confirmed_frame) **strictly below** the
    /// local-receipt-only fold — i.e. every input needed to confirm further
    /// has already been received locally, and only some running remote
    /// endpoint's stale cached view of a slot (possibly its initial
    /// `Frame::NULL`, never updated by any `Input` packet) holds confirmation
    /// back.
    ///
    /// Why this needs a dedicated liveness carrier: connect-status gossip
    /// rides only `Input` messages. At `N >= 3`, if a peer sends its entire
    /// initial prediction window's inputs before hearing a third peer's first
    /// input (transient startup loss/jitter/reorder is enough), its last
    /// gossip leaves that slot's view at `Frame::NULL` in every receiver's
    /// cache. Once **every** peer exhausts its prediction window
    /// (`current - confirmed >= max_prediction`) with fully-acked send
    /// queues, no peer ever sends another `Input` — `KeepAlive`,
    /// `QualityReport`, and `InputAck` carry no connect status — so the stale
    /// caches never refresh and the whole mesh deadlocks permanently at
    /// `confirmed == NULL` on a perfectly healed network, every session
    /// `Running`. (Found by the deterministic simulation fleet; the 0.9.0
    /// nudge closed exactly this gossip-mute mechanism, but only while a
    /// local drop awaited mesh agreement.)
    ///
    /// While this condition holds, each input-idle endpoint re-sends one
    /// status-bearing duplicate input per keepalive interval (the existing
    /// nudge wire shape — receivers treat it as a stale retransmission), so
    /// every peer's contribution to the others' folds catches up to its real
    /// receipts and the fold releases.
    ///
    /// The condition deliberately requires BOTH legs of the deadlock
    /// signature:
    ///
    /// 1. **The prediction window is exhausted**
    ///    (`current - confirmed >= max_prediction`): a healthy `N >= 3` mesh
    ///    *permanently* paces `confirmed` roughly one gossip delivery behind
    ///    the local receipts (GGPO `PollNPlayers` parity — see
    ///    [`confirmed_frame`](Self::confirmed_frame)), so "gossip binds" alone
    ///    is the ordinary steady state, not a stall; while the window has
    ///    room, real input traffic flows and carries gossip organically.
    ///    Only a session that can no longer advance has lost its carrier.
    /// 2. **Gossip, not receipts, is what binds**
    ///    (`confirmed < receipt_fold`): when confirmation is receipt-bound (a
    ///    peer's inputs are genuinely missing locally) no nudge fires —
    ///    pending-output retransmission owns that recovery path.
    ///
    /// At `N == 2` the fold never binds below the receipt (the peer's
    /// gossiped self-claim always covers the inputs it sent), so this arm is
    /// inert there. In lockstep (`max_prediction == 0`) leg 1 is satisfied
    /// whenever confirmation stalls at all, which is exactly the intended
    /// carrier semantics there.
    pub(super) fn gossip_holds_confirmation_below_receipts(&mut self) -> bool {
        let confirmed = self.confirmed_frame_fold();
        // Reuse this exact fold in `advance_frame` when no polling event
        // mutated a folding input in between.
        self.confirmed_frame_cache = Some(confirmed);
        let gap = self
            .sync_layer
            .current_frame()
            .as_i32()
            .saturating_sub(confirmed.as_i32());
        let window = i32::try_from(self.max_prediction).unwrap_or(i32::MAX);
        if gap < window {
            return false;
        }

        let mut receipt_fold = Frame::new(i32::MAX);
        for (idx, status) in self.local_connect_status.iter().enumerate() {
            let handle = PlayerHandle::new(idx);
            // Disconnected remote slots are the drop arm's business (their
            // liveness carrier is the drop-awaiting-agreement nudge and the
            // mesh-agreed exclusion); fold only connected slots plus local
            // slots, mirroring the connected arms of `confirmed_frame`.
            if status.disconnected && !self.player_reg.is_local_player(handle) {
                continue;
            }
            receipt_fold = std::cmp::min(receipt_fold, status.last_frame);
        }
        if receipt_fold.as_i32() == i32::MAX {
            return false;
        }
        confirmed < receipt_fold
    }

    /// The applied snapshot frame `S` of a committed N-peer joiner, or
    /// [`Frame::NULL`] for any other session. The joiner holds no history
    /// below `S`, so a disconnect fold may not lower a freeze under it.
    #[cfg(feature = "hot-join")]
    pub(super) fn npeer_joiner_snapshot_baseline(&self) -> Frame {
        self.hot_join
            .joiner
            .as_ref()
            .filter(|joiner| joiner.npeer)
            .and_then(|joiner| joiner.applied_frame)
            .unwrap_or(Frame::NULL)
    }

    /// Applies a freeze-frame convergence re-adjust to a RESERVED (or
    /// pre-reopen-pending) hot-join slot WITHOUT the generic disconnect
    /// path's endpoint teardown (session-33 round-5 review Finding 1).
    ///
    /// The generic re-adjust route (`disconnect_player_with_policy` ->
    /// `disconnect_player_at_frames`) calls `endpoint.disconnect_remote()` on the
    /// slot's registry endpoint — for a reserved/rearmed slot that endpoint
    /// is the (re-)armed JOINER channel, and `Disconnected` is a terminal
    /// protocol state with no reconnect edge, so the teardown silently bricks
    /// the slot's rejoinability (the `Suppress` re-adjust path never re-arms)
    /// and kills any in-flight attempt handshake. The convergence itself is
    /// exactly four effects, applied here verbatim from the generic path:
    ///
    /// 1. mine `local_connect_status[handle].last_frame` DOWN to the folded
    ///    global-minimum freeze frame;
    /// 2. re-roll the frozen value to the dropped peer's input confirmed at
    ///    that frame (`SyncLayer::set_frozen_value_at` — fail-safe when the
    ///    target was already discarded, identical to the generic path);
    /// 3. arm `disconnect_frame` so the gap re-simulates with the agreed
    ///    value (and prune the now-stale local checksum history — F11);
    /// 4. abort an open N-peer serve whose CAPTURED snapshot the rewrite
    ///    invalidates (see
    ///    [`abort_npeer_serve_if_snapshot_invalidated`](Self::abort_npeer_serve_if_snapshot_invalidated)).
    ///
    /// If the slot is held by a PRE-reopen pending reactivation, the
    /// pending's captured `pre_freeze_status`/`pre_freeze_input` are
    /// REFRESHED to the converged values: the reopen's floor arming, the
    /// reopen-time F re-checks, and (decisively) the post-reopen abort
    /// RESTORE all read the capture, and restoring a stale-high freeze would
    /// resurrect exactly the divergence the convergence just healed.
    ///
    /// The defensive `!disconnected` arm is unreachable by construction
    /// (reserved and pre-reopen-pending slots are frozen + disconnected); it
    /// fails closed with no state change, and the recompute-per-call fold
    /// retries on the next advance.
    ///
    /// On a committed N-peer joiner, a lowering strictly below the applied
    /// snapshot frame cannot be complied with, exactly as in
    /// `disconnect_player_at_frames`: it fails closed at `confirmed_before`
    /// (the caller's pre-mutation ceiling) and tears the joiner down instead
    /// of re-rolling (#1049).
    /// A call that lowers nothing on a freeze already below that frame
    /// returns without arming a re-simulation, which would roll back below
    /// the only saved history (#1061).
    #[cfg(feature = "hot-join")]
    pub(super) fn converge_reserved_slot_freeze(
        &mut self,
        handle: PlayerHandle,
        agreed_last_frame: Frame,
        confirmed_before: Frame,
    ) {
        // N-peer joiner snapshot baseline (#1049): a joiner reserves the slots
        // its snapshot carried dead, so a lowering of one of their freezes
        // arrives here rather than at `disconnect_player_at_frames`. The same
        // rule applies: a freeze lowered strictly below the applied snapshot
        // frame rewrites history the joiner never simulated, so it fails
        // closed and tears down instead of re-rolling.
        let joiner_baseline = self.npeer_joiner_snapshot_baseline();
        if !joiner_baseline.is_null() {
            if let Some(status) = self.local_connect_status.get(handle.as_usize()) {
                let converged = std::cmp::min(status.last_frame, agreed_last_frame);
                if converged < joiner_baseline {
                    if converged == status.last_frame {
                        // Nothing to lower: the agreed freeze is already this
                        // slot's own. The caller never converges without a
                        // lowering, but arming the re-simulation below would
                        // roll back past the only saved history, which
                        // `disconnect_player_at_frames` refuses too (#1061).
                        return;
                    }
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::FrameSync,
                        "N-peer hot-join joiner cannot comply with the mesh's freeze convergence for reserved slot {}: the converged freeze frame {} sits strictly below the joiner's snapshot baseline {}; failing closed and tearing down — rejoin with a fresh session",
                        handle,
                        converged,
                        joiner_baseline
                    );
                    self.enter_fail_closed_disconnect_state_at(confirmed_before);
                    self.teardown_npeer_joiner_terminal();
                    return;
                }
            }
        }
        let converged_status = {
            let Some(status) = self.local_connect_status.get_mut(handle.as_usize()) else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::InternalError,
                    "Invalid player handle {} in converge_reserved_slot_freeze - ignoring",
                    handle
                );
                return;
            };
            if !status.disconnected {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Reserved/pending hot-join slot {} is unexpectedly connected during freeze convergence; skipping the re-adjust",
                    handle
                );
                return;
            }
            status.last_frame = std::cmp::min(status.last_frame, agreed_last_frame);
            *status
        };
        let converged_last_frame = converged_status.last_frame;
        self.sync_layer
            .set_frozen_value_at(handle, converged_last_frame);
        // The frozen-value re-roll changes this slot's confirmed input at every
        // frame >= the new boundary, even when the local simulation has not
        // reached that frame yet. The persistent basis must therefore record the
        // converged boundary unconditionally: a survivor that learns the fold
        // ahead of its simulation would otherwise keep an older (or no) term and
        // stay permanently incomparable with peers that recorded the same final
        // frozen history (#562). Only the stale-checksum pruning and
        // resimulation are gated on the simulation having reached the boundary.
        let disconnect_frame = safe_frame_add!(
            converged_last_frame,
            1,
            "P2PSession::converge_reserved_slot_freeze"
        );
        self.checksum_basis.record_freeze(handle, disconnect_frame);
        if self.sync_layer.current_frame() > converged_last_frame {
            self.disconnect_frame = if self.disconnect_frame.is_null() {
                disconnect_frame
            } else {
                std::cmp::min(self.disconnect_frame, disconnect_frame)
            };
            // F11 (mirrors `disconnect_player_at_frames`): the frozen-value
            // re-roll retroactively changed the slot's confirmed input at
            // every frame >= disconnect_frame, so locally stored checksums
            // for those frames are stale.
            self.local_checksum_history
                .retain(|&frame, _| frame < disconnect_frame);
            self.invalidate_checksum_mismatch_from(disconnect_frame);
            self.abort_npeer_serve_if_snapshot_invalidated(disconnect_frame);
        }
        let refreshed_input = self.sync_layer.player_last_confirmed_input(handle);
        if let Some(pending) = self
            .hot_join
            .pending_reactivation
            .as_mut()
            .filter(|pending| !pending.reopened && pending.handle == handle)
        {
            pending.pre_freeze_status = converged_status;
            pending.pre_freeze_input = refreshed_input;
        }
    }

    /// Aborts the open N-peer serve if a confirmed-history rewrite at
    /// `disconnect_frame` invalidates its already-CAPTURED snapshot
    /// (session-33 round-5 review Finding 1, coordinator sibling).
    ///
    /// A re-adjust (or propagated freeze) whose forced re-simulation starts
    /// at or below the snapshot frame `S` rewrites state the captured bytes
    /// embed. Re-capturing at the same `S` is NOT discriminable: the joiner
    /// applies the FIRST snapshot it receives (duplicates are idempotent) and
    /// acks by FRAME, so once the stale bytes may be in flight, a fresh ack
    /// can vouch for either byte stream. The only sound move is the
    /// fail-closed ABORT — the joiner retries, and the R3 next-serve guard
    /// forces the retry onto a strictly later `(handle, F)`.
    ///
    /// Pre-capture rewrites need no abort: the wait-then-capture gate's
    /// misprediction term (`check_simulation_consistency(disconnect_frame)`)
    /// holds the capture until the paused-arm repair has re-simulated the
    /// gap, and the owed-re-adjust deferral in
    /// [`poll_npeer_host_serve`](Self::poll_npeer_host_serve) keeps the gate
    /// from passing in the merge-to-apply window. This hook is the backstop
    /// for rewrites applied AFTER a capture — every ordering derived so far
    /// is caught earlier by the serve-poll's owed check (claims merge before
    /// the serve poll, which runs before `update_player_disconnects`), so
    /// this is defense-in-depth at the single chokepoint every
    /// `disconnect_frame` arming passes through.
    #[cfg(feature = "hot-join")]
    pub(super) fn abort_npeer_serve_if_snapshot_invalidated(&mut self, disconnect_frame: Frame) {
        let invalidated = self.hot_join.npeer.as_ref().is_some_and(|serve| {
            serve.snapshot.is_some() && disconnect_frame <= serve.snapshot_frame
        });
        if !invalidated {
            return;
        }
        if let Some(serve) = self.hot_join.npeer.take() {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::FrameSync,
                "N-peer hot-join serve for slot {} aborted: a freeze convergence re-adjust rewrote confirmed history from frame {} <= the captured snapshot frame {} (a same-frame recapture would be indistinguishable from the stale bytes already in flight)",
                serve.handle,
                disconnect_frame,
                serve.snapshot_frame
            );
            self.abort_npeer_serve(serve);
        }
    }

    /// The disconnect fold once every drop is settled (#986), or `None` when
    /// the full fold must run.
    ///
    /// The full fold acts on a slot only in three ways: it moves a committed,
    /// locally disconnected slot's status to the certificate's cut, and when
    /// any running, non-reserved relay reports the slot disconnected
    /// (`!queue_connected`) it either converges a reserved slot's freeze
    /// (`converge_reserved_slot_freeze`) or applies the propagated
    /// disconnect, failing closed on uncertified gossip. When
    /// [`Self::every_drop_settled`] holds, every such relay reports exactly
    /// the committed, locally disconnected slots `S`, so no relay reports a
    /// slot outside `S`, and inside `S` the committed branch runs first and
    /// ends the slot's fold. With no attempt active, deferred, queued, or
    /// halted (each of which shields a slot from the fold), the fold is
    /// therefore just the cut sync over `S`: `O(R * |S|)` for the settle
    /// check instead of `O(N * R)` for the slot walk on every advance.
    fn apply_settled_drop_cuts(&mut self) -> Option<bool> {
        #[cfg(test)]
        if self.force_full_disconnect_fold {
            return None;
        }
        let drop_state = &self.coordinated_drop;
        if drop_state.active.is_some()
            || !drop_state.deferred_prepares.is_empty()
            || !drop_state.queued.is_empty()
            || !drop_state.halted_targets.is_empty()
            || self.local_connect_status.len() != self.num_players
            || !self.every_drop_settled()
        {
            return None;
        }
        let mut changed = false;
        for (handle, fence) in &self.coordinated_drop.committed {
            if let Some(status) = self.local_connect_status.get_mut(handle.as_usize()) {
                if status.disconnected && status.last_frame != fence.cut {
                    status.last_frame = fence.cut;
                    changed = true;
                }
            }
        }
        Some(changed)
    }

    /// Check if players are registered as disconnected for earlier frames on other remote players in comparison to our local assumption.
    /// Disconnect players that are disconnected for other players and update the frame they disconnected
    /// Applies mesh-propagated disconnect knowledge.
    ///
    /// Returns `true` when any status/endpoint state relevant to
    /// `confirmed_frame` was mutated, so the caller can invalidate a cached
    /// poll-time confirmation fold.
    pub(super) fn update_player_disconnects(&mut self) -> bool {
        // Healthy-path early-out. The fold can only mutate state when at least
        // one slot is locally disconnected or a peer view has latched a
        // disconnect, or while a hot-join reactivation can still converge a
        // reserved slot. Every endpoint carries that observation as a monotone
        // bit (`peer_connect_status_has_disconnect`), so a healthy N-peer mesh
        // avoids the O(N^2) status read on every advance (issue #507). Any live
        // coordinated-drop state still runs the fold.
        let healthy_mesh_view = {
            // A truncated status table must still run the fold so its
            // invariant guards report the corruption.
            let local_clean = Self::status_table_is_clean(
                self.local_connect_status.len() == self.num_players,
                self.local_connect_status
                    .iter()
                    .all(|status| !status.disconnected),
            );
            let gossiped_disconnect = self.player_reg.remotes.values().any(|endpoint| {
                #[cfg(feature = "hot-join")]
                if self.hot_join.endpoint_is_reserved(endpoint) {
                    return false;
                }
                // A stopped endpoint may not have latched a gossip disconnect
                // yet; run the fold until it either restarts or its handles
                // are locally disconnected.
                Self::endpoint_requires_disconnect_fold(
                    endpoint.is_running(),
                    endpoint.peer_connect_status_has_disconnect(),
                )
            });
            #[cfg(feature = "hot-join")]
            let no_join_in_flight = Self::no_hot_join_in_flight(
                self.hot_join.pending_reactivation.is_none(),
                self.hot_join.joining.is_empty(),
                self.hot_join.npeer.is_none(),
            );
            #[cfg(not(feature = "hot-join"))]
            let no_join_in_flight = true;
            local_clean && !gossiped_disconnect && no_join_in_flight
        };
        if healthy_mesh_view
            && self.coordinated_drop.active.is_none()
            && self.coordinated_drop.deferred_prepares.is_empty()
            && self.coordinated_drop.queued.is_empty()
            && self.coordinated_drop.committed.is_empty()
            && self.coordinated_drop.halted_targets.is_empty()
        {
            return false;
        }
        if let Some(changed) = self.apply_settled_drop_cuts() {
            return changed;
        }
        #[cfg(test)]
        {
            self.disconnect_fold_runs
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let mut changed = false;

        // Lazily captured immediately before the first mutation. One update
        // can apply several endpoint folds, so every later failure must retain
        // the prefix safe before the first fold. Keeping this lazy avoids a
        // second full confirmed-frame mesh fold on every healthy advance.
        let mut confirmed_before_disconnects = None;
        let mut propagated_by_addr: BTreeMap<T::Address, BTreeMap<PlayerHandle, Frame>> =
            BTreeMap::new();
        let mut representative_by_addr: BTreeMap<T::Address, PlayerHandle> = BTreeMap::new();
        let mut newly_disconnected_by_addr: BTreeMap<T::Address, bool> = BTreeMap::new();

        for handle_idx in 0..self.num_players {
            let handle = PlayerHandle::new(handle_idx);

            // D14 ownership shield. While a coordinated removal is preparing,
            // raw disconnected gossip is evidence for the transaction, never
            // permission to run the legacy immediate/mining path. After commit,
            // the certificate's non-retracting cut is immutable for that target
            // generation: stale lower gossip cannot re-roll the frozen value or
            // rewrite already exposed history.
            if self
                .coordinated_drop
                .active
                .as_ref()
                .is_some_and(|attempt| {
                    attempt
                        .targets
                        .iter()
                        .any(|target| usize::from(target.handle) == handle_idx)
                })
            {
                continue;
            }
            if self
                .coordinated_drop
                .deferred_prepares
                .iter()
                .any(|deferred| {
                    deferred
                        .prepare
                        .targets
                        .iter()
                        .any(|target| usize::from(target.handle) == handle_idx)
                })
            {
                continue;
            }
            if self.coordinated_drop.queued.contains(&handle) {
                continue;
            }
            if self.coordinated_drop.halted_targets.contains(&handle) {
                continue;
            }
            if let Some(fence) = self.coordinated_drop.committed.get(&handle) {
                if let Some(status) = self.local_connect_status.get_mut(handle_idx) {
                    if status.disconnected {
                        if status.last_frame != fence.cut {
                            status.last_frame = fence.cut;
                            changed = true;
                        }
                        continue;
                    }
                }
            }

            // N-peer reactivation shield — REOPENED attempts only (session-33
            // round-5 review Finding 1). While this survivor holds the
            // REOPENED attempt for `handle`, the attempt owns the slot's
            // status: the paused coordinator (and any not-yet-reopened
            // survivor) keeps gossiping the slot's pre-attempt `disconnected`
            // state until the attempt concludes, and folding that stale
            // gossip here would re-apply the drop and re-freeze the
            // just-reopened LIVE slot, wedging the attempt.
            //
            // Both windows, both worlds:
            // - PRE-reopen (NOT skipped): the slot is still frozen +
            //   disconnected, and the freeze-frame convergence re-adjust IS
            //   the correctness mechanism — survivors freeze a dying peer's
            //   slot at different frames, and the global-min mine-down +
            //   frozen-value re-roll + gap re-simulation are what make the
            //   mesh's `(f0, v0)` uniform. Skipping it here (the pre-round-5
            //   filter) deferred the re-adjust while the slot's
            //   confirmed-fold exclusion stood, letting this survivor confirm
            //   the un-converged gap with receipts no other peer serves
            //   (silent confirmed divergence in committed worlds) and arming
            //   the deferred mine-down against already-confirmed history (the
            //   `WrongSavedFrame` wedge in aborted ones). The acceptance-time
            //   convergence gate (`handle_reactivate_directive`) makes a
            //   pending-held re-adjust unreachable on a full mesh; if one
            //   lands anyway (the documented N>=4 fold-pruning relay class —
            //   a lowering relayed through a peer this session cannot fold),
            //   the dedicated arm below applies the convergence WITHOUT the
            //   generic endpoint teardown and refreshes the pending's
            //   captured pre-freeze snapshot, so a later abort restores the
            //   CONVERGED freeze (`converge_reserved_slot_freeze`).
            // - REOPENED (skipped): in a committed world the commit re-seeds
            //   `{connected, F - 1}` mesh-wide and the freeze era is over; in
            //   an aborted world the restore re-asserts the (refreshed)
            //   captured freeze and the next pending-free call of this fold
            //   re-derives any convergence the reopened window deferred —
            //   recompute-per-call, nothing latched. Residual (documented): a
            //   lowering that first arrives DURING the reopened window
            //   requires the same N>=4 relay double-failure (acceptance was
            //   convergence-gated and full-mesh claims are monotone-down),
            //   and its post-restore re-adjust then targets confirmed history
            //   — the identical wedge the relay residual produces through the
            //   generic disconnect path with no attempt involved.
            #[cfg(feature = "hot-join")]
            if self
                .hot_join
                .pending_reactivation
                .as_ref()
                .is_some_and(|pending| pending.reopened && pending.handle == handle)
            {
                continue;
            }

            let mut queue_connected = true;
            let mut queue_min_confirmed = Frame::new(i32::MAX);

            // check all player connection status for every remote player
            //
            // Fold alignment (N-peer hot-join): like
            // `remote_slot_confirmed_bound_with_topology`, this fold skips reserved hot-join
            // endpoints. A reserved (or N-peer rearmed) endpoint that reaches
            // `Running` before its joiner activates holds a freshly reset
            // `{connected, NULL}` status cache for EVERY slot; folding it would
            // block `queue_connected` from ever flipping (vetoing mesh
            // disconnect agreement) AND mine `queue_min_confirmed` down to
            // `NULL` (corrupting the converged freeze frame). For 2-peer
            // topologies the skip is outcome-identical: the only remote
            // endpoint being reserved leaves the fold empty, so
            // `queue_connected` keeps its `true` initializer — exactly what
            // folding the reserved endpoint's all-connected default produced.
            for endpoint in self.player_reg.remotes.values() {
                if !endpoint.is_running() {
                    continue;
                }
                #[cfg(feature = "hot-join")]
                if self.hot_join.endpoint_is_reserved(endpoint) {
                    continue;
                }
                let con_status = endpoint.peer_connect_status(handle);
                let connected = !con_status.disconnected;
                let min_confirmed = con_status.last_frame;

                queue_connected = queue_connected && connected;
                queue_min_confirmed = std::cmp::min(queue_min_confirmed, min_confirmed);
            }

            // check our local info for that player
            let Some(status) = self.local_connect_status.get(handle_idx) else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::InternalError,
                    "Invalid player index {} when checking connection status - skipping",
                    handle_idx
                );
                continue;
            };
            let local_connected = !status.disconnected;
            let local_min_confirmed = status.last_frame;

            if local_connected {
                queue_min_confirmed = std::cmp::min(queue_min_confirmed, local_min_confirmed);
            }

            if !queue_connected {
                // check to see if the remote disconnect is further back than we have disconnected that player.
                // If so, we need to re-adjust. This can happen when we e.g. detect our own disconnect at frame n
                // and later receive a disconnect notification for frame n-1.
                if local_connected || local_min_confirmed > queue_min_confirmed {
                    // A reserved hot-join slot (the coordinator's rearmed
                    // slot, a survivor's accepted-or-cancelled attempt slot)
                    // converges WITHOUT the generic endpoint teardown: the
                    // slot's registry endpoint is the (re-)armed JOINER
                    // channel, and `disconnect()`ing it would brick the
                    // slot's rejoinability (terminal state, and the Suppress
                    // re-adjust path never re-arms). The pre-reopen-pending
                    // case is the same route (acceptance reserves the slot).
                    // See `converge_reserved_slot_freeze`.
                    #[cfg(feature = "hot-join")]
                    if self.hot_join.reserved_slots.contains(&handle)
                        || self
                            .hot_join
                            .pending_reactivation
                            .as_ref()
                            .is_some_and(|pending| !pending.reopened && pending.handle == handle)
                    {
                        let confirmed_before = *confirmed_before_disconnects
                            .get_or_insert_with(|| self.confirmed_frame_fold());
                        self.converge_reserved_slot_freeze(
                            handle,
                            queue_min_confirmed,
                            confirmed_before,
                        );
                        changed = true;
                        continue;
                    }
                    let Some(PlayerType::Remote(addr)) = self.player_reg.handles.get(&handle)
                    else {
                        continue;
                    };
                    propagated_by_addr
                        .entry(addr.clone())
                        .or_default()
                        .insert(handle, queue_min_confirmed);
                    representative_by_addr.entry(addr.clone()).or_insert(handle);
                    newly_disconnected_by_addr
                        .entry(addr.clone())
                        .and_modify(|newly_disconnected| {
                            *newly_disconnected = *newly_disconnected || local_connected;
                        })
                        .or_insert(local_connected);
                }
            }
        }

        for (addr, overrides) in &propagated_by_addr {
            let Some(&representative) = representative_by_addr.get(addr) else {
                // The two maps are populated together earlier in this function.
                // Unreachable by construction: `propagated_by_addr` and
                // `representative_by_addr` are filled in the same iteration.
                // Reaching here therefore means private registry state was
                // corrupted; fail closed rather than silently dropping the
                // disconnect.
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Missing representative handle for propagated disconnect at {:?}",
                    addr
                );
                let confirmed_ceiling = *confirmed_before_disconnects
                    .get_or_insert_with(|| self.confirmed_frame_fold());
                self.enter_fail_closed_disconnect_state_at(confirmed_ceiling);
                continue;
            };
            let event_policy = if newly_disconnected_by_addr
                .get(addr)
                .copied()
                .unwrap_or(false)
            {
                DisconnectEventPolicy::Emit
            } else {
                DisconnectEventPolicy::Suppress
            };
            let confirmed_ceiling =
                *confirmed_before_disconnects.get_or_insert_with(|| self.confirmed_frame_fold());
            changed = true;
            // #1003: a first-time adoption of gossiped disconnect knowledge is
            // a membership change no certificate covers: a certified drop is
            // skipped above through its live attempt or committed fence. The
            // gossip can come from a peer that halted on the legacy
            // `disconnect_player`, so freezing the slot here and continuing
            // let two running peers confirm different inputs for the same
            // frames. Fail closed, as that legacy caller did. Lowering a
            // freeze this session already holds (`Suppress`) keeps the
            // configured behavior.
            let behavior = match event_policy {
                DisconnectEventPolicy::Emit => {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::NetworkProtocol,
                        "Failing closed: a peer's gossip reports player {} disconnected with no \
                         committed drop certificate",
                        representative.as_usize()
                    );
                    DisconnectBehavior::Halt
                },
                DisconnectEventPolicy::Suppress => self.disconnect_behavior,
            };
            if let Err(e) = self.disconnect_player_with_policy(
                representative,
                Some(overrides),
                behavior,
                event_policy,
                GracefulDropFailurePolicy::DisconnectAndHalt,
                RemoteDisconnectNotification::Silent,
            ) {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Failed to apply propagated disconnect for endpoint at {:?}: {}",
                    addr,
                    e
                );
                // Fail closed: disconnect knowledge has been observed but could
                // not be fully applied. Returning to Synchronizing prevents
                // subsequent `advance_frame()` calls from continuing the
                // simulation as if every peer were still healthy.
                self.enter_fail_closed_disconnect_state_at(confirmed_ceiling);
            }
        }
        changed
    }

    /// Gather average frame advantage from each remote player endpoint and return the maximum.
    pub(super) fn max_frame_advantage(&self) -> i32 {
        let mut interval = i32::MIN;
        for endpoint in self.player_reg.remotes.values() {
            for &handle in endpoint.handles().iter() {
                let Some(status) = self.local_connect_status.get(handle.as_usize()) else {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::InternalError,
                        "Invalid player handle {} when checking frame advantage - skipping",
                        handle
                    );
                    continue;
                };
                if !status.disconnected {
                    interval = std::cmp::max(interval, endpoint.average_frame_advantage());
                }
            }
        }

        // if no remote player is connected
        if interval == i32::MIN {
            interval = 0;
        }

        interval
    }

    pub(super) fn check_wait_recommendation(&mut self) {
        self.frames_ahead = self.max_frame_advantage();
        if self.sync_layer.current_frame() > self.next_recommended_sleep
            && self.frames_ahead >= MIN_RECOMMENDATION as i32
        {
            self.next_recommended_sleep = self.sync_layer.current_frame() + RECOMMENDATION_INTERVAL;
            // frames_ahead is guaranteed to be >= MIN_RECOMMENDATION (positive), so try_into should succeed.
            // Using unwrap_or(0) as defense-in-depth; 0 effectively skips the recommendation.
            let skip_frames = self.frames_ahead.try_into().unwrap_or(0);
            self.enqueue_event(FortressEvent::WaitRecommendation { skip_frames });
            self.metrics.record_wait_recommendation();
        }
    }

    /// Under `SaveMode::Sparse` or lockstep, with desync detection on, requests
    /// an extra save of the current frame, used only for its checksum, when the
    /// frame is on the checksum schedule (#892, #905).
    ///
    /// The cell lives in `checksum_cells`, never in the sync layer's
    /// ring, so it does not move `last_saved_frame` and rollback never loads it.
    /// Callers run this on every simulation pass through a frame: each forward
    /// advance, and each re-simulated step of a rollback. Lockstep has only the
    /// forward pass. That way the cell
    /// always holds the latest simulation of its frame, which is the same
    /// guarantee `SaveMode::EveryFrame` cells give
    /// `check_checksum_send_interval`. With `refresh` false, a cell that already
    /// holds this frame is left alone. That is correct because the frame was not
    /// re-simulated since it was saved.
    pub(super) fn push_checksum_cell_save(&self, requests: &mut RequestVec<T>, refresh: bool) {
        let Some(cells) = self.checksum_cells.as_ref() else {
            return;
        };
        let DesyncDetection::On { interval } = self.desync_detection else {
            return;
        };
        let frame = self.sync_layer.current_frame();
        let interval_frames = super::checksum_interval_frame_delta(interval);
        if !super::is_checksum_schedule_frame(frame, interval_frames) {
            return;
        }
        let Some(slot) = super::checksum_cell_slot(frame, interval_frames) else {
            return;
        };
        match cells.get_cell(slot) {
            Ok(cell) => {
                if refresh || cell.frame() != frame || !cell.has_data() {
                    requests.push(FortressRequest::SaveGameState { cell, frame });
                }
            },
            Err(error) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::StateManagement,
                    "Checksum cell for frame {} is unavailable: {}",
                    frame,
                    error
                );
            },
        }
    }

    pub(super) fn check_last_saved_state(
        &mut self,
        last_saved: Frame,
        confirmed_frame: Frame,
        requests: &mut RequestVec<T>,
    ) -> Result<(), FortressError> {
        // in sparse saving mode, we need to make sure not to lose the last saved frame
        if self.sync_layer.current_frame() - last_saved >= self.max_prediction as i32 {
            // check if the current frame is confirmed, otherwise we need to roll back
            if confirmed_frame >= self.sync_layer.current_frame() {
                // the current frame is confirmed, save it
                requests.push(self.sync_layer.save_current_state());
            } else {
                // roll back to the last saved state, resimulate and save on the way
                self.adjust_gamestate(last_saved, confirmed_frame, requests)?;
            }

            // after all this, we should have saved the confirmed state
            let expected_saved_frame =
                std::cmp::min(confirmed_frame, self.sync_layer.current_frame());
            if confirmed_frame != Frame::NULL
                && self.sync_layer.last_saved_frame() != expected_saved_frame
            {
                // Reachable residual (sparse save mode only): when a
                // gossip-lowered confirmed frame sits below the resolved
                // rollback target (itself clamped up to the prediction-window
                // floor), the re-simulation loop never reaches
                // `expected_saved_frame`, so no save lands and the invariant
                // reports. Frames below the floor are the documented
                // discard-before-convergence residual; the session stays live.
                // The suite does not construct this sequence (see
                // `scripts/simulation/violation_census.py`).
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::StateManagement,
                    "last_saved_frame mismatch after check_last_saved_state: expected={}, actual={}",
                    expected_saved_frame,
                    self.sync_layer.last_saved_frame()
                );
            }
        }
        Ok(())
    }

    pub(super) fn resolve_disconnect_handle(
        &self,
        player_handles: &[PlayerHandle],
        addr: &T::Address,
    ) -> Option<PlayerHandle> {
        // Prefer explicit remote handles from the event payload to preserve
        // rollback semantics for remote disconnects.
        player_handles
            .iter()
            .copied()
            .rfind(|handle| {
                matches!(
                    self.player_reg.handles.get(handle),
                    Some(PlayerType::Remote(_))
                )
            })
            // Then accept any non-local handle carried by the event payload.
            .or_else(|| {
                player_handles.iter().rev().copied().find(|handle| {
                    matches!(
                        self.player_reg.handles.get(handle),
                        Some(PlayerType::Remote(_) | PlayerType::Spectator(_))
                    )
                })
            })
            // Finally, fall back to registry lookup by endpoint address.
            // If both a remote and spectator share the same address, avoid
            // guessing the target when payload handles are missing.
            .or_else(|| {
                let mut first_remote = None;
                let mut first_spectator = None;

                for handle in self.player_reg.handles_by_address_iter(addr) {
                    match self.player_reg.handles.get(&handle) {
                        Some(PlayerType::Remote(_)) if first_remote.is_none() => {
                            first_remote = Some(handle);
                        },
                        Some(PlayerType::Spectator(_)) if first_spectator.is_none() => {
                            first_spectator = Some(handle);
                        },
                        _ => {},
                    }
                }

                match (first_remote, first_spectator) {
                    (Some(remote), None) => Some(remote),
                    (None, Some(spectator)) => Some(spectator),
                    (Some(_), Some(_)) | (None, None) => None,
                }
            })
    }
}
