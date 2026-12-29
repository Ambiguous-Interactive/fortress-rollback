//! Connection lifecycle, sync-health, and pessimistic-floor logic for
//! [`P2PSession`].

use super::*;

/// Settled drop slots the relay gate's settle check (#995) keeps on the stack;
/// a mesh with more committed, disconnected slots walks the commit map instead.
const SETTLED_SLOTS_INLINE: usize = 4;

impl<T: Config> P2PSession<T> {
    /// Whether `remote` counts toward mesh-wide verification.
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

    /// Freezes each player handle of the endpoint at `addr` at its agreed freeze
    /// frame and enqueues a [`FortressEvent::PeerDropped`] for it.
    ///
    /// `freeze_frames` must be read before `disconnect_player_at_frames`
    /// overwrites `last_frame`. Once the agreed frame converges, every survivor
    /// freezes the slot at the same value (`disconnect_player_at_frames`
    /// re-rolls one that froze high). A handle missing from the map, or mapped to
    /// `Frame::NULL`, freezes without rolling back.
    ///
    /// On the first freeze failure, handles already frozen stay frozen and their
    /// events stay queued. The caller emits [`FortressEvent::Disconnected`], so it
    /// goes out even when this fails.
    pub(super) fn emit_peer_dropped_for_endpoint(
        &mut self,
        addr: &T::Address,
        handles: &[PlayerHandle],
        freeze_frames: &BTreeMap<PlayerHandle, Frame>,
    ) -> Result<(), FortressError> {
        for &handle in handles {
            if !handle.is_valid_player_for(self.num_players) {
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

    /// The agreed freeze frame of each dropped player handle: the override if
    /// given, else the slot's `last_frame`, the global minimum
    /// `remote_disconnect_snapshot` folds. Read it before
    /// `disconnect_player_at_frames` overwrites `last_frame`.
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

    /// Fails the session closed after an internal error kept a disconnect from
    /// being applied: advancing as if every peer were healthy would desync
    /// silently.
    ///
    /// The session returns to `Synchronizing` with a latched confirmation ceiling,
    /// capped by [`Self::cap_at_pending_rollback`] (#1137), and
    /// `check_initial_sync` refuses to resume it, so recovery needs a new
    /// session. Repeated calls only lower the ceiling. Callers report their own
    /// violation.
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

    /// Prepares each endpoint for its next poll: may a player's timeout count, and must the peer or
    /// the spectator hear that this session has halted?
    pub(super) fn prepare_timeouts(&mut self) {
        // Otherwise a spectator waits for this session instead of following another host (#1304).
        let halted = self.halt_confirmed_ceiling.is_some();
        if halted && self.disconnect_behavior == DisconnectBehavior::Halt {
            if let Err(error) = self.send_confirmed_inputs_to_spectators(self.confirmed_frame()) {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::InternalError,
                    "could not send the last frames to the spectators: {}",
                    error
                );
            }
        }
        for endpoint in self.player_reg.spectators.values_mut() {
            endpoint.set_halted(halted);
        }
        if self.disconnect_behavior != DisconnectBehavior::ContinueWithout {
            return;
        }
        let now = self.coordinated_drop_now();
        for endpoint in self.player_reg.remotes.values_mut() {
            endpoint.note_silence(now);
        }
        let hold = self.timeouts_must_wait();
        #[cfg(feature = "hot-join")]
        let hot_join = &self.hot_join;
        for endpoint in self.player_reg.remotes.values_mut() {
            endpoint.set_hold_timeout(hold);
            // A joiner is refused on its own path, and may still need the news of its commit.
            #[cfg(feature = "hot-join")]
            let halted = halted
                && !hot_join.endpoint_is_reserved(endpoint)
                && !hot_join.npeer_post.as_ref().is_some_and(|post| {
                    post.hold_polls_left > 0 && post.joiner_addr == endpoint.peer_addr()
                });
            endpoint.set_halted(halted);
        }
    }

    /// Whether no timeout may count yet, because the majority that has to remove the silent
    /// player hangs on others that are silent as well (#1255). If they speak, it can be removed.
    /// If they time out too, this session is the one that is cut off. Once a removal runs, a
    /// timeout only excuses a vote, so it counts at once. See "Who is cut off" in
    /// `docs/specs/coordinated-removal.md`.
    pub(super) fn timeouts_must_wait(&self) -> bool {
        if self.disconnect_behavior != DisconnectBehavior::ContinueWithout
            || self.state != SessionState::Running
            || self.coordinated_drop.active.is_some()
        {
            return false;
        }
        let now = self.coordinated_drop_now();
        let mut silences = self
            .player_reg
            .remotes
            .values()
            .filter_map(|endpoint| Some((endpoint, endpoint.silence(now)?)));
        if !silences.any(|(endpoint, silence)| silence > endpoint.disconnect_timeout()) {
            return false;
        }
        let epoch = self.coordinated_drop_membership_epoch();
        let mut heard = 0_usize;
        let mut not_timed_out = 0_usize;
        for participant in &epoch {
            let handle = PlayerHandle::new(usize::from(*participant));
            let (recent, alive) = match self.player_reg.handles.get(&handle) {
                Some(PlayerType::Local) => (true, true),
                Some(PlayerType::Remote(addr)) => self
                    .player_reg
                    .remotes
                    .get(addr)
                    .and_then(|endpoint| Some((endpoint, endpoint.silence(now)?)))
                    .map_or((false, false), |(endpoint, silence)| {
                        (
                            endpoint.is_heard_steadily(now),
                            silence <= endpoint.disconnect_timeout(),
                        )
                    }),
                Some(PlayerType::Spectator(_)) | None => (false, false),
            };
            heard += usize::from(recent);
            not_timed_out += usize::from(alive);
        }
        heard.saturating_mul(2) <= epoch.len() && not_timed_out.saturating_mul(2) > epoch.len()
    }

    /// Caps a failed-closed session's confirmation ceiling at the first frame a
    /// pending rollback would re-simulate. A failed-closed session never advances
    /// again, so its states after that frame stay speculative (#1137).
    ///
    /// The latch cannot see a rollback an advance already ran but whose requests
    /// an error dropped, nor a re-simulation armed later.
    /// [`Self::halted_final_frame`] covers both (#1138).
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
            // Read before `disconnect_player_at_frames` overwrites `last_frame`.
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

        // Only an explicit API request tells the remote that this endpoint is
        // closing. A Goodbye on a timeout, gossip or re-adjust verdict would cascade
        // drops through an N-peer mesh. Reason 0 is "user requested".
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

        // A cleanly dropped slot is re-joinable (`SessionBuilder::with_hot_join`):
        // return it to the shape of a build-time reserved slot.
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

    /// Re-arms a cleanly dropped slot so a returning peer can hot-join it, as if
    /// it had been declared with
    /// [`add_reserved_player`](crate::SessionBuilder::add_reserved_player).
    ///
    /// The caller has frozen the queue and marked the slot disconnected. This
    /// rebuilds the endpoint with [`UdpProtocol::rearm_for_rejoin`] (the protocol
    /// has no reconnect edge) and re-reserves its player handles. If the rebuild
    /// fails, the slot stays dropped and is not re-reserved: a reserved handle on
    /// a dead endpoint could never be served, yet would suppress its disconnect
    /// events.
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
        // `endpoint_is_reserved` requires every handle of an endpoint to be
        // reserved, so a multi-handle endpoint needs each one re-added.
        for &handle in handles {
            if handle.is_valid_player_for(self.num_players) {
                self.hot_join.reserved_slots.insert(handle);
                // The next attempt comes from a fresh peer session, so it starts
                // with a clean retry budget.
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

    /// Sets a slot's disconnect flag, bumping [`ConnectionStatus::epoch`] only on
    /// a connected/disconnected transition.
    ///
    /// Spectators order a host's forwarded connect-status reports by this
    /// per-slot drop/reactivation counter, in serial-number order, so it may wrap
    /// at [`u16::MAX`] (#1119); player folds ignore it. It takes `status`, not
    /// `&mut self`, so callers can pass a reborrow of `self.local_connect_status`.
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
        // Capture before any mutation: the disconnect folds can lower
        // `confirmed_frame()`, and a ceiling recomputed later could expose
        // speculative history as confirmed.
        #[cfg(feature = "hot-join")]
        let confirmed_before_disconnect = self.confirmed_frame_fold();
        // A committed N-peer joiner has no history below its snapshot frame `S`:
        // no saved state and no ring entry. A freeze converged strictly below `S`
        // can be neither re-rolled nor re-simulated, and clamping it would diverge
        // silently from survivors that rewrote `(converged, S]`, so the joiner fails
        // closed instead.
        #[cfg(feature = "hot-join")]
        let npeer_joiner_baseline: Frame = self.npeer_joiner_snapshot_baseline();
        #[cfg(feature = "hot-join")]
        let mut npeer_baseline_violation: Option<(PlayerHandle, Frame)> = None;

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

                // Collect first: the status loop below borrows `self.sync_layer`.
                let affected_handles: Vec<PlayerHandle> =
                    endpoint.handles().iter().copied().collect();
                endpoint.disconnect_remote();
                // Now, not at the next check: the application may read
                // `confirmed_frame()` first (#1167).
                self.reset_floor_round_on_prune();

                for &handle in &affected_handles {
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

                    // Re-roll the frozen value to the peer's input at the agreed
                    // frame on every path (first freeze, re-adjust, `remove_player`),
                    // so a survivor that froze high converges to the value every
                    // survivor shares. A no-op when the queue is not frozen or the
                    // frame is NULL or evicted.
                    self.sync_layer
                        .set_frozen_value_at(handle, converged_last_frame);

                    // `last_frame + 1` is the first frame repeating the frozen value;
                    // a lower convergence replaces this slot's basis term (#562).
                    let freeze_floor = safe_frame_add!(
                        converged_last_frame,
                        1,
                        "P2PSession::disconnect_player_at_frames checksum basis"
                    );
                    self.checksum_basis.record_freeze(handle, freeze_floor);

                    // Record it; the fail-closed transition runs after
                    // `check_initial_sync`, which would otherwise flip it back.
                    #[cfg(feature = "hot-join")]
                    if !npeer_joiner_baseline.is_null()
                        && converged_last_frame < npeer_joiner_baseline
                        && npeer_baseline_violation.is_none()
                    {
                        npeer_baseline_violation = Some((handle, converged_last_frame));
                    }
                }

                // A baseline violation must not arm the re-simulation: its target
                // lies below the only saved history.
                #[cfg(feature = "hot-join")]
                let arm_resimulation = npeer_baseline_violation.is_none();
                #[cfg(not(feature = "hot-join"))]
                let arm_resimulation = true;
                if arm_resimulation && self.sync_layer.current_frame() > earliest_last_frame {
                    // Re-simulate from the disconnect with the correct disconnect
                    // flags, which the application may act on.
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

                    // The re-roll changed the slot's confirmed input from
                    // `disconnect_frame` on, so checksums stored for those frames are
                    // stale and would raise a false `DesyncDetected`. It uses this
                    // drop's frame, not `self.disconnect_frame` (the minimum across
                    // pending drops), so it removes only what this re-roll invalidated.
                    self.local_checksum_history
                        .retain(|&frame, _| frame < disconnect_frame);
                    self.invalidate_checksum_mismatch_from(disconnect_frame);

                    // This rewrite invalidates an N-peer snapshot captured at or above
                    // `disconnect_frame`.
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

        self.check_initial_sync();

        // Tear down as well: `is_synchronized()` is latched, so a bare
        // `Synchronizing` would flip back to `Running` on the next
        // `check_initial_sync` and advance the half-applied fold. The teardown
        // latch makes the fail-closed durable, and the dark endpoints let the mesh
        // recover the slot.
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
            // Every state since the snapshot holds the higher freeze (#1138).
            self.cap_halted_confirmation(converged);
            self.enter_fail_closed_disconnect_state_at(confirmed_before_disconnect);
            self.teardown_joiner_terminal();
        }
    }

    /// Moves the session to [`SessionState::Running`] once every endpoint is
    /// synchronized.
    ///
    /// `is_synchronized()` is latched, so on an established session this flips
    /// `Synchronizing` straight back to `Running`; a caller for which resuming is
    /// unsound must latch separately.
    pub(super) fn check_initial_sync(&mut self) {
        if self.state != SessionState::Synchronizing {
            return;
        }

        // A Halt or fail-closed latch is terminal; a latched handshake must not
        // resurrect it.
        if self.halt_confirmed_ceiling.is_some() {
            return;
        }

        // A torn-down N-peer joiner never resumes.
        #[cfg(feature = "hot-join")]
        if self
            .hot_join
            .joiner
            .as_ref()
            .is_some_and(|joiner| joiner.torn_down)
        {
            return;
        }

        for endpoint in self.player_reg.remotes.values_mut() {
            // A reserved slot waits for a joiner; the host runs without it.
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

        if !self.everybody_is_ready() {
            return;
        }
        self.state = SessionState::Running;
        // Defensive and idempotent: reachable joiner paths record at snapshot
        // apply; this covers any other path to `Running`.
        #[cfg(feature = "hot-join")]
        self.record_hot_join_activation();
    }

    /// The frame to load to correct every pending misprediction and drop, or `None`
    /// if there is nothing to correct.
    ///
    /// # Errors
    /// See [`Self::rollback_load_target`].
    pub(super) fn plan_rollback(
        &mut self,
        min_confirmed: Frame,
    ) -> Result<Option<Frame>, FortressError> {
        let first_incorrect = self
            .sync_layer
            .check_simulation_consistency(self.disconnect_frame);
        if first_incorrect.is_null() {
            return Ok(None);
        }
        self.rollback_load_target(first_incorrect, min_confirmed)
            .map(Some)
    }

    /// Fails the session closed as soon as a drop needs a correction it cannot
    /// apply, so `confirmed_frame` never covers the wrong frames, even before the
    /// next advance (#1176).
    pub(super) fn halt_on_unreachable_correction(&mut self) {
        if self.disconnect_frame.is_null()
            || self.state != SessionState::Running
            || self.in_lockstep_mode()
        {
            return;
        }
        // An error already halted the session and reported why.
        let _halted = self.plan_rollback(self.confirmed_frame_fold());
    }

    /// Picks the frame a rollback loads to correct `first_incorrect`.
    ///
    /// # Errors
    /// `NotSynchronized` if no loadable frame at or below `first_incorrect` is left.
    /// The frames in between would stay wrong for good, so the session fails closed
    /// at `first_incorrect` instead of running on (#1176). Certified drops keep
    /// their cut inside the window; see "Rollback reach" in
    /// `docs/specs/confirmed-frame-fold.md`.
    pub(super) fn rollback_load_target(
        &mut self,
        first_incorrect: Frame,
        min_confirmed: Frame,
    ) -> Result<Frame, FortressError> {
        let (load_target, retained_floor) = self.nearest_rollback_start(first_incorrect);
        if load_target > first_incorrect {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "cannot correct frame {}: the earliest rollback starts at frame {} (current {}, \
                 rollback window {}, oldest servable input {}); failing closed",
                first_incorrect,
                load_target,
                self.sync_layer.current_frame(),
                self.rollback_window,
                retained_floor
            );
            self.cap_halted_confirmation(first_incorrect);
            self.enter_fail_closed_disconnect_state_at(min_confirmed);
            return Err(FortressError::NotSynchronized);
        }
        Ok(load_target)
    }

    /// The loadable frame nearest to `first_incorrect` that a rollback can start at,
    /// and the oldest input frame the queues can serve. The start is above
    /// `first_incorrect` if nothing at or below it is in reach.
    fn nearest_rollback_start(&self, first_incorrect: Frame) -> (Frame, Frame) {
        let current_frame = self.sync_layer.current_frame();
        let window_floor = safe_frame_sub!(
            current_frame,
            self.rollback_window as i32,
            "nearest_rollback_start"
        )
        .max(Frame::new(0));

        let frame_to_load = if self.save_mode == SaveMode::Sparse {
            // A gossip-lowered disconnect frame can put `first_incorrect` below the
            // sole tracked saved state, which then embeds the dropped peer's predicted
            // inputs. Prefer an earlier buffered checkpoint at or below
            // `first_incorrect`, so the re-simulation converges with survivors that
            // froze the slot at the agreed frame.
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
            first_incorrect
        };

        // A rollback can only start inside the prediction window, and at an input
        // the queues still hold: confirmation discards them through `confirmed - 1`,
        // which can sit above the window floor. `Frame::NULL` is below every target.
        let retained_floor = self
            .sync_layer
            .oldest_servable_input_frame(&self.local_connect_status);
        let mut load_target = frame_to_load.max(window_floor).max(retained_floor);
        if frame_to_load <= window_floor || frame_to_load < retained_floor {
            // Sparse saving may have no checkpoint at that exact frame, so take the
            // first loadable one. With none in the window, keep the target so
            // `load_frame` reports it.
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
        (load_target, retained_floor)
    }

    /// Loads `load_target` and re-simulates up to the current frame.
    ///
    /// # Errors
    /// `InvalidFrameStructured` if the frame to load is invalid, `SynchronizedInputsFailed`
    /// if a re-simulated frame's inputs cannot be assembled. The session is then
    /// left unchanged (#900), so the next advance retries the rollback.
    pub(super) fn run_rollback(
        &mut self,
        load_target: Frame,
        min_confirmed: Frame,
        requests: &mut RequestVec<T>,
    ) -> Result<(), FortressError> {
        let current_frame = self.sync_layer.current_frame();
        // A misprediction at the current frame (e.g. frame 0) leaves nothing to
        // roll back; the next advance uses the corrected inputs. Other queues keep
        // their open predictions: this call may not advance (at the prediction
        // limit, say), and then nothing would predict those frames again (#1170).
        if load_target >= current_frame {
            self.sync_layer.reset_detected_mispredictions();
            return Ok(());
        }

        let count = current_frame - load_target;

        // The load, prediction reset and replay mutate the session before the
        // replay can fail. Restore it on failure, so it stays at its starting frame
        // with the misprediction still flagged (#900).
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
        // Report the rollback only once every frame was re-simulated, so a rollback
        // retried on every advance (#900) is not over-counted.
        if let Ok(depth) = usize::try_from(count) {
            if let Some(telemetry) = &self.telemetry {
                telemetry.on_rollback(depth, load_target);
            }
            self.metrics.record_rollback(depth);
            // The first limit. With three or more machines, only sparse saving corrects as many
            // frames as the second one allows.
            if completed_rollback_at_prediction_limit(depth, self.max_prediction) {
                self.record_sometimes_state(SOMETIMES_ROLLBACK_AT_PREDICTION_LIMIT);
            }
        }
        let final_frame = self.sync_layer.current_frame();
        if final_frame != current_frame {
            // Unreachable by construction: `load_and_replay` advances exactly
            // `count` frames.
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
        requests.push(self.sync_layer.load_frame(load_target)?);

        let actual_frame = self.sync_layer.current_frame();
        if actual_frame != load_target {
            // Unreachable by construction: `load_frame` sets the current frame
            // on success.
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "current frame mismatch after load: expected={}, actual={}",
                load_target,
                actual_frame
            );
        }
        self.sync_layer.reset_prediction();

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

            if self.save_mode == SaveMode::Sparse {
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
                // Frame `i == 0` was just loaded.
                if i > 0 {
                    requests.push(self.sync_layer.save_current_state());
                }
            }

            self.sync_layer.advance_frame();
            requests.push(FortressRequest::AdvanceFrame { inputs });
        }
        Ok(())
    }

    /// The newest frame for which every connected player reports this session's own inputs, or
    /// `i32::MAX` if there is no other player.
    ///
    /// [`Self::confirmed_frame_fold`] takes the own inputs as final when they are made. A removal
    /// can still cut off those that no survivor holds, so spectators must not see them yet (#1304).
    /// If the match is over for everybody, only a removal that already happened can.
    fn own_inputs_held_by_every_player(&self) -> Frame {
        let over = self.halt_confirmed_ceiling.is_some()
            && self.disconnect_behavior == DisconnectBehavior::Halt;
        self.fold_endpoints()
            .flat_map(|endpoint| {
                self.player_reg
                    .local_player_handles_iter()
                    .map(|handle| endpoint.peer_connect_status(handle))
            })
            .filter(|status| !over || status.disconnected)
            .map(|status| status.last_frame)
            .min()
            .unwrap_or(Frame::new(i32::MAX))
    }

    /// For each spectator, send all confirmed input up until the minimum confirmed frame.
    pub(super) fn send_confirmed_inputs_to_spectators(
        &mut self,
        confirmed_frame: Frame,
    ) -> Result<(), FortressError> {
        if self.player_reg.spectators.is_empty() {
            return Ok(());
        }
        let confirmed_frame = self
            .below_two_peer_activation(confirmed_frame)
            .min(self.own_inputs_held_by_every_player());

        while self.next_spectator_frame <= confirmed_frame {
            let frame = self.next_spectator_frame;
            let inputs = match self
                .sync_layer
                .confirmed_inputs(frame, &self.local_connect_status)
            {
                Ok(inputs) => inputs,
                // A frame this host can no longer serve (below a reopened slot's
                // reactivation floor, or evicted while the cursor lagged) never
                // becomes servable, and retrying would wedge every later advance.
                // Skip the gap; a started spectator stream closes there (#1103).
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

            // The ordered slice is serialized without a handle map; handle order
            // and completeness are invariants of `confirmed_inputs`.
            for (handle, input) in inputs.iter().enumerate() {
                if input.frame != Frame::NULL && input.frame != self.next_spectator_frame {
                    // Unreachable by construction: `confirmed_inputs` stamps every
                    // non-NULL entry with the requested frame.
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
            let reported = ReportedStatus::new(
                frame_status,
                self.coordinated_drop.promised_receipts(),
                &mut self.reported_status,
            );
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
                        endpoint.send_encoded_input(frame, &self.shared_input_bytes, reported);
                    }
                }
            }
            #[cfg(feature = "hot-join")]
            self.forget_forwarded_spectator_reopens(frame);

            self.next_spectator_frame = self.next_spectator_frame.try_add(1)?;
        }

        Ok(())
    }

    /// Whether the double-failure-relay floor round is engaged: this session
    /// pruned a remote endpoint, at least two non-reserved remotes still run, and
    /// some drop is not settled ([`Self::every_drop_settled`]).
    ///
    /// Only then can a low freeze reach this session through a relay after its
    /// origin left the fold; elsewhere the one-hop fold is sound at no extra cost.
    /// "Relay-topology gate" in `docs/specs/confirmed-frame-fold.md` describes the
    /// fold this gate feeds and why it is sound.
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

    /// `true` when no drop this session knows of can still need the floor round
    /// (#995): no reactivation or serve is in flight, every pruned endpoint's
    /// slots are committed and locally disconnected (the set `S`), and every
    /// running relay reports exactly `S` disconnected. "Settling the floor round"
    /// in `docs/specs/confirmed-frame-fold.md` gives the argument and its TLA+
    /// checks.
    ///
    /// Both callers (the relay gate and [`Self::apply_settled_drop_cuts`]) rely on
    /// [`UdpProtocol::peer_disconnected_count`] being exact in release builds:
    /// the #1003 fail-closed handling of uncertified gossip runs only when this
    /// check fails. Allocation-free: up to [`SETTLED_SLOTS_INLINE`] settled slots
    /// are copied to the stack.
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

    /// Whether the relay gate considers `endpoint`: reserved hot-join endpoints
    /// are neither a prune nor a relay. One function serves both builds, so the
    /// mutation lane (built with hot-join) has no compiled-out copy whose mutants
    /// could only survive.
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

    /// When an endpoint has left the fold since the last call (it stopped, was
    /// re-armed, or was reserved again), resets every endpoint's floor freshness,
    /// so the observer completes a new round before trusting any relay's floor.
    /// Returns whether one left.
    ///
    /// Every step of a live session that takes an endpoint out of the fold runs it
    /// at once. Each poll and advance also runs it, as a backstop.
    pub(super) fn reset_floor_round_on_prune(&mut self) -> bool {
        let mut pruned_any = false;
        for endpoint in self.player_reg.remotes.values_mut() {
            #[cfg(feature = "hot-join")]
            let reserved = self.hot_join.endpoint_is_reserved(endpoint);
            #[cfg(not(feature = "hot-join"))]
            let reserved = false;
            if endpoint.detect_fold_exit(reserved) {
                pruned_any = true;
            }
        }
        if !pruned_any {
            return false;
        }
        for endpoint in self.player_reg.remotes.values_mut() {
            endpoint.reset_floor_freshness();
        }
        // A prune invalidates the cached fold: it may have consumed a pre-prune
        // `round_floor`, even when the prune drops the topology below the gate.
        self.confirmed_frame_cache = None;
        true
    }

    /// Drives the floor round every
    /// [`poll_remote_clients`](Self::poll_remote_clients): resets freshness on a
    /// prune, answers each pending `FloorRequest` with this session's current
    /// [`Self::pessimistic_floors`], and, while the relay gate is engaged, flags
    /// every folded relay to keep requesting, about once per frame (#979), so the
    /// cached floor tracks the relay's advancing floor. `AsyncAckSoundRoundSeq` in
    /// `specs/tla/DoubleFailureRelay.tla` models it.
    pub(super) fn drive_floor_round(&mut self) {
        self.reset_floor_round_on_prune();

        if self
            .player_reg
            .remotes
            .values()
            .any(UdpProtocol::has_pending_floor_request)
        {
            let floors = self.pessimistic_floors();
            for endpoint in self.player_reg.remotes.values_mut() {
                if let Some(round_seq) = endpoint.take_pending_floor_request() {
                    // A since-disconnected endpoint must not send a stale reply.
                    if endpoint.is_running() {
                        endpoint.send_floor_reply(round_seq, &floors);
                    }
                }
            }
        }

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

    /// Whether slot `handle` takes the post-prune hold of the floor round: the
    /// relay gate is engaged and some folded relay reports `handle` connected
    /// without a `FloorReply` for the current prune generation
    /// ([`UdpProtocol::floor_round_is_fresh`]).
    ///
    /// A connected relay's `last_frame` is its own receipt, not a freeze, so it
    /// can hide a pruned origin's low freeze. While the round is incomplete,
    /// [`Self::confirmed_frame`] holds the slot at the current confirmed frame.
    /// See "Post-prune hold" in `docs/specs/confirmed-frame-fold.md`.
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

    /// The [`Self::confirmed_frame`] contribution of remote slot `handle`, or
    /// `None` once its disconnect is mesh-agreed: the GGPO `PollNPlayers` fold
    /// described in "Remote slot confirmed bound" in
    /// `docs/specs/confirmed-frame-fold.md`.
    ///
    /// The caller supplies the slot-independent relay gate, computed once per
    /// fold. The gate changes only the folded value, never whether the slot
    /// folds, so a caller that reads only `is_some()` may pass `false`.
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

    /// The production fold and its lower-floor predicate, without recording the
    /// observation, so reading diagnostics never manufactures coverage.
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

    /// The endpoints every confirmation fold reads: running and not reserved for
    /// hot-join. [`Self::relay_topology_visiting_fold_endpoints`] visits exactly
    /// these (`fold_endpoint_list_differential`).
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
        // While this survivor holds the reopened attempt `(handle, F)`, the paused
        // coordinator still gossips the pre-attempt `{disconnected, f0}`. Folded
        // raw, that would hold this bound at `f0` for the whole attempt, so
        // disconnected claims fold clamped to `F - 1`; skipping them would drop the
        // cap as well. "Pending-reactivation clamp" in
        // `docs/specs/confirmed-frame-fold.md` shows why this is sound whether the
        // attempt commits or aborts.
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
        // A relay's round floor matters only in the relay topology; elsewhere the
        // one-hop fold is sound, and the floor would only add lag.
        let consume_round_floor = relay_topology;
        let mut any_reports_connected = false;
        let mut gossip_min: Option<Frame> = None;
        let mut lower_floor_consumed = false;
        for endpoint in fold_endpoints {
            let status = endpoint.peer_connect_status(handle);
            // In the relay topology, once a relay's round is fresh, fold the min of
            // its `last_frame` and its round floor: the floor surfaces a pruned
            // origin's low freeze, and `last_frame` carries any later lowering by the
            // relay itself. `round_floor` keeps only fresh, solicited, complete
            // replies, so a reordered stale reply can neither complete the round
            // nor lift the bound. Until a connected relay's round is fresh,
            // `slot_round_incomplete` holds the slot (a disconnected relay's
            // `last_frame` is already its freeze). See "Consuming a relay's round
            // floor" in `docs/specs/confirmed-frame-fold.md`.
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
            // No folded endpoint: the local receipt alone.
            (false, _, None) => Some(local_status.last_frame),
            // Connected slot: barrier bound = min(local receipt, gossip).
            (false, _, Some(gossip)) => Some(std::cmp::min(local_status.last_frame, gossip)),
            // Locally disconnected, not yet mesh-agreed: gossip only. Folding the
            // local term would pin capped survivors at their own detection frame.
            (true, true, Some(gossip)) => Some(gossip),
            // Unreachable: a connected report implies a folded endpoint.
            (true, true, None) => None,
            // Mesh-agreed, or an empty fold after an `N == 2` drop: the frozen value
            // carries the slot.
            (true, false, _) => None,
        };
        RemoteSlotConfirmedBoundObservation {
            bound,
            lower_floor_consumed,
        }
    }

    /// This peer's per-slot pessimistic confirmed floor, sent in a
    /// [`FloorReply`](crate::network::messages::FloorReply) when it answers an
    /// observer's floor round. For each slot it is the min of this peer's own
    /// `last_frame` and every folded remote's disconnected view (a freeze),
    /// skipping `Frame::NULL`. Connected views are live receipts the observer
    /// already folds one hop; folding them two hops would pin live slots.
    ///
    /// `Frame::NULL` means this peer is cold for the slot, and the observer then
    /// falls back to `last_frame`. "Pessimistic floors" in
    /// `docs/specs/confirmed-frame-fold.md` covers why this subset of the TLA+
    /// model's floor is sound.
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
                // Only a disconnected view is a freeze; see the rustdoc.
                let cached = endpoint.peer_connect_status(handle);
                if cached.disconnected && cached.last_frame != Frame::NULL {
                    floor = std::cmp::min(floor, cached.last_frame);
                }
            }
            floors.push(floor);
        }
        floors
    }

    /// Whether every running endpoint must keep gossiping connect status even
    /// when input-idle (`UdpProtocol::set_connect_status_nudge`): while a remote
    /// slot is locally disconnected but not mesh-agreed, or while
    /// [`Self::gossip_holds_confirmation_below_receipts`] holds. Otherwise
    /// capped, fully acked survivors are gossip-mute and never agree.
    pub(super) fn connect_status_nudge_needed(&mut self) -> bool {
        let drop_awaiting_agreement =
            self.local_connect_status
                .iter()
                .enumerate()
                .any(|(idx, status)| {
                    let handle = PlayerHandle::new(idx);
                    // The relay gate never decides whether a slot folds, so it is not
                    // evaluated for this `is_some()` check.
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
        // The callee caches its fold; `poll_remote_clients` clears the cache when
        // an event mutates a folding input.
        nudge
    }

    /// Whether gossip, not missing inputs, holds
    /// [`confirmed_frame`](Self::confirmed_frame) back once the rollback window
    /// is exhausted: the gossip fold sits strictly below the local-receipt fold
    /// and `current - confirmed >= rollback_window`.
    ///
    /// Connect-status gossip rides only on `Input`. At `N >= 3`, a peer that
    /// sends its first window before hearing a third peer leaves a stale
    /// `Frame::NULL` view, and once every peer is capped and fully acked the mesh
    /// deadlocks. While this holds, idle endpoints send the nudge. A window with
    /// room is the steady state (confirmation trails one gossip delivery), and a
    /// receipt-bound stall belongs to retransmission. See "Cold-start gossip hold"
    /// in `docs/specs/confirmed-frame-fold.md`.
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
        let window = i32::try_from(self.rollback_window).unwrap_or(i32::MAX);
        if gap < window {
            return false;
        }

        let mut receipt_fold = Frame::new(i32::MAX);
        for (idx, status) in self.local_connect_status.iter().enumerate() {
            let handle = PlayerHandle::new(idx);
            // Disconnected remote slots belong to the drop arm.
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

    /// Applies a freeze convergence to a reserved (or pre-reopen pending)
    /// hot-join slot without the generic path's endpoint teardown: that endpoint
    /// is the joiner's channel, and `Disconnected` has no reconnect edge, so a
    /// teardown would brick the slot's rejoinability.
    ///
    /// It applies the generic path's four effects: lower `last_frame` to the
    /// agreed frame, re-roll the frozen value, arm the re-simulation (pruning
    /// stale checksums), and abort an N-peer serve whose captured snapshot the
    /// rewrite invalidates. A pre-reopen pending's captured freeze is refreshed
    /// too, since an abort restores it. A connected slot is unreachable and fails
    /// closed with no change.
    ///
    /// On a committed N-peer joiner, a lowering strictly below the snapshot frame
    /// fails closed at `confirmed_before` and tears the joiner down (#1049); a
    /// call that lowers nothing on a freeze already below that frame returns
    /// without arming a re-simulation (#1061).
    #[cfg(feature = "hot-join")]
    pub(super) fn converge_reserved_slot_freeze(
        &mut self,
        handle: PlayerHandle,
        agreed_last_frame: Frame,
        confirmed_before: Frame,
    ) {
        // A joiner reserves the slots its snapshot carried dead, so their
        // lowerings arrive here; the rule matches `disconnect_player_at_frames`
        // (#1049).
        let joiner_baseline = self.npeer_joiner_snapshot_baseline();
        if !joiner_baseline.is_null() {
            if let Some(status) = self.local_connect_status.get(handle.as_usize()) {
                let converged = std::cmp::min(status.last_frame, agreed_last_frame);
                if converged < joiner_baseline {
                    if converged == status.last_frame {
                        // Nothing to lower, and arming a re-simulation would roll
                        // back past the only saved history (#1061).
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
                    self.cap_halted_confirmation(converged);
                    self.enter_fail_closed_disconnect_state_at(confirmed_before);
                    self.teardown_joiner_terminal();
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
        // The re-roll changes confirmed inputs from the new boundary on even before
        // the simulation reaches it, so the checksum basis records the boundary
        // unconditionally (#562). Only the pruning and re-simulation wait for the
        // simulation.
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
            // The re-roll made the checksums stored from `disconnect_frame` on stale.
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

    /// Aborts the open N-peer serve if a history rewrite from `disconnect_frame`
    /// reaches its captured snapshot frame `S`.
    ///
    /// A recapture at the same `S` cannot be told apart: the joiner applies the
    /// first snapshot it receives and acks by frame, so a fresh ack could vouch
    /// for the stale bytes. Aborting makes the retry use a later `(handle, F)`.
    /// Rewrites before a capture are held off by the capture gate and
    /// [`poll_npeer_host_serve`](Self::poll_npeer_host_serve); this is the
    /// backstop at the one chokepoint every `disconnect_frame` arming passes.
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

    /// The disconnect fold once every drop is settled (#986), or `None` when the
    /// full fold must run.
    ///
    /// The full fold changes a slot only by syncing a committed, locally
    /// disconnected slot to its certificate's cut, or, when some folded relay
    /// reports the slot disconnected, by converging a reserved slot's freeze or
    /// applying the propagated disconnect (failing closed on uncertified
    /// gossip). With [`Self::every_drop_settled`], relays report exactly the
    /// committed, locally disconnected slots `S`, and the committed branch runs
    /// first for each slot in `S`. With no attempt active, deferred, queued or
    /// halted (each shields a slot from the fold), the fold therefore reduces to
    /// the cut sync over `S`: `O(R * |S|)` instead of the `O(N * R)` slot walk on
    /// every advance.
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

    /// Applies mesh-propagated disconnect knowledge. Returns `true` when state
    /// `confirmed_frame` reads changed, so the caller can drop a cached fold.
    pub(super) fn update_player_disconnects(&mut self) -> bool {
        self.correct_removal_frames();
        // A healthy mesh skips the O(N^2) status read (#507): every endpoint
        // latches a disconnect it has seen (`peer_connect_status_has_disconnect`).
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

        // Captured lazily before the first mutation: every later failure keeps the
        // ceiling from before the first fold, without a second full fold on every
        // healthy advance.
        let mut confirmed_before_disconnects = None;
        let mut propagated_by_addr: BTreeMap<T::Address, BTreeMap<PlayerHandle, Frame>> =
            BTreeMap::new();
        let mut representative_by_addr: BTreeMap<T::Address, PlayerHandle> = BTreeMap::new();
        let mut newly_disconnected_by_addr: BTreeMap<T::Address, bool> = BTreeMap::new();

        for handle_idx in 0..self.num_players {
            let handle = PlayerHandle::new(handle_idx);

            // A preparing removal owns raw disconnect gossip as evidence, and a
            // committed certificate's cut is immutable: stale lower gossip must not
            // re-roll the frozen value or rewrite exposed history.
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

            // While this survivor holds the reopened attempt for `handle`, the
            // attempt owns the slot's status: folding the coordinator's stale
            // pre-attempt gossip would re-freeze the reopened live slot. A pre-reopen
            // pending is not skipped, since freeze convergence is what makes
            // `(f0, v0)` uniform. See "Reactivation shield" in
            // `docs/specs/confirmed-frame-fold.md`.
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

            // Reserved hot-join endpoints hold a reset `{connected, NULL}` view of
            // every slot, which would veto agreement and lower the freeze to `NULL`,
            // so this fold skips them, as `remote_slot_confirmed_bound_with_topology`
            // does.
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
                // Re-adjust when the mesh's disconnect is earlier than ours, e.g. a
                // local detection at frame n and gossip for frame n - 1.
                if local_connected || local_min_confirmed > queue_min_confirmed {
                    // A reserved or pre-reopen pending slot converges without
                    // tearing down its joiner endpoint.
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
                // Unreachable by construction: both maps are filled in the same
                // iteration.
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
            // #1003: a first adoption of gossiped disconnect knowledge is a
            // membership change no certificate covers (certified drops are skipped
            // above), and the gossip may come from a peer that halted with
            // `halt_and_disconnect`. Freezing the slot and continuing let two running
            // peers confirm different inputs, so fail closed. Lowering a freeze this
            // session already holds keeps the configured behavior.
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

        if interval == i32::MIN {
            interval = 0;
        }

        interval
    }

    /// How far this session is ahead of the middle between the first and the last of the others, in
    /// thousandths of a frame.
    ///
    /// Not the largest lead: with three or more players, unequal delays can make each player look
    /// ahead of some other one. Then all would slow down for each other, for good (#1247).
    fn milliframes_ahead_of_the_middle(&self) -> i32 {
        let connected = |handle: &PlayerHandle| {
            (self.local_connect_status.get(handle.as_usize()))
                .is_some_and(|status| !status.disconnected)
        };
        let mut least = i32::MAX;
        let mut most = i32::MIN;
        for endpoint in self.player_reg.remotes.values() {
            if endpoint.handle_slice().iter().any(connected) {
                let lead = endpoint.scaled_frame_advantage(1000);
                least = least.min(lead);
                most = most.max(lead);
            }
        }
        if least > most {
            return 0;
        }
        // The middle of two `i32` is an `i32`.
        ((i64::from(least) + i64::from(most)) / 2) as i32
    }

    pub(super) fn check_wait_recommendation(&mut self) {
        self.frames_ahead = self.max_frame_advantage();
        self.milliframes_ahead = self.milliframes_ahead_of_the_middle();
        if self.sync_layer.current_frame() > self.next_recommended_sleep
            && self.frames_ahead >= MIN_RECOMMENDATION as i32
        {
            self.next_recommended_sleep = self.sync_layer.current_frame() + RECOMMENDATION_INTERVAL;
            // `frames_ahead` is positive here; 0 would skip the recommendation.
            let skip_frames = self.frames_ahead.try_into().unwrap_or(0);
            self.enqueue_event(FortressEvent::WaitRecommendation { skip_frames });
            self.metrics.record_wait_recommendation();
        }
    }

    /// Under `SaveMode::Sparse` or lockstep with desync detection on, requests an
    /// extra save of a checksum-schedule frame, used only for its checksum
    /// (#892, #905). The cell lives in `checksum_cells`, outside the sync layer's
    /// ring, so it does not move `last_saved_frame` and rollback never loads it.
    ///
    /// Callers run this on every simulation pass through a frame, so the cell
    /// holds the latest simulation, as `SaveMode::EveryFrame` cells do. With
    /// `refresh` false, a cell already holding this frame is kept: the frame was
    /// not re-simulated since.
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
        if self.sync_layer.current_frame() - last_saved >= self.rollback_window as i32 {
            if confirmed_frame >= self.sync_layer.current_frame() {
                requests.push(self.sync_layer.save_current_state());
            } else {
                // No frame is known wrong here, so a later start only skips frames that
                // are already right. It must not halt the session.
                let (load_target, _) = self.nearest_rollback_start(last_saved);
                self.run_rollback(load_target, confirmed_frame, requests)?;
            }

            let expected_saved_frame =
                std::cmp::min(confirmed_frame, self.sync_layer.current_frame());
            if confirmed_frame != Frame::NULL
                && self.sync_layer.last_saved_frame() != expected_saved_frame
            {
                // Reachable in sparse mode only: a gossip-lowered confirmed frame
                // below the rollback target is never re-simulated,
                // so no save lands. The session stays live, and the suite does not
                // construct this (`scripts/simulation/violation_census.py`).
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
