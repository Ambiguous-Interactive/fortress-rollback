//! Hot-join and N-peer orchestration for [`P2PSession`].
//!
//! This module owns the host serve path, the joiner request/apply path, the reactivation lifecycle,
//! and N-peer snapshot orchestration. The longer design arguments are in
//! `docs/specs/hot-join-lifecycle.md`.

use super::*;

impl<T: Config> P2PSession<T> {
    /// Drives hot-join once per [`poll_remote_clients`](P2PSession::poll_remote_clients) call,
    /// after message handling and before the outgoing flush, so a queued message goes out in the
    /// same poll.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_hot_join(&mut self) {
        // A host whose only unsynchronized endpoints are reserved slots never gets an
        // `Event::Synchronized`, so drive the transition here. Not gated on the serve flag: a host
        // with a reserved slot but serving disabled must still reach Running.
        if !self.hot_join.reserved_slots.is_empty() {
            self.check_initial_sync();
        }
        if self.hot_join.accept_hot_join {
            self.poll_hot_join_host();
        }
        if self.hot_join.joiner.is_some() {
            self.poll_hot_join_joiner();
        }
        // Not gated on `accept_hot_join`: survivors are plain P2P sessions that never opted into
        // serving.
        self.poll_npeer_survivor();
        // Hot-join orchestration can mutate connect status outside the event pass. Drop the poll
        // cache only when the session carries hot-join state, so an ordinary session built with the
        // feature does not pay a second mesh fold per frame.
        if self.hot_join.carries_orchestration_state() {
            self.confirmed_frame_cache = None;
        }
    }

    /// Aborts an in-flight hot-join serve for `handle`. Every abort path uses this one teardown.
    /// Returns `true` if a serve was open.
    ///
    /// The joiner endpoint's `pending_output` is cleared: the paused host queued inputs the joiner
    /// never acked, and left behind they would overflow the queue and raise a disconnect on every
    /// later frame. A retry loads a snapshot, so it never needs them. (A successful join keeps
    /// them: the joiner needs the frames `>= F`.) The slot stays in `reserved_slots`, so the host
    /// resumes solo and the joiner can retry.
    ///
    /// The endpoint keeps deferring `Input` after the abort (#953). The joiner may already have
    /// applied the snapshot, and only such a joiner sends input, so input that arrives while the
    /// slot stays reserved proves a split that
    /// [`fail_closed_on_abandoned_joiners`](Self::fail_closed_on_abandoned_joiners) ends.
    #[cfg(feature = "hot-join")]
    pub(super) fn abort_hot_join_serve(&mut self, handle: PlayerHandle) -> bool {
        let Some(serve) = self.hot_join.joining.remove(&handle) else {
            return false;
        };
        if let Some(endpoint) = self.player_reg.remotes.get_mut(&serve.addr) {
            endpoint.set_defer_input_processing(true);
            endpoint.clear_pending_output();
        }
        true
    }

    /// Fails closed on every reserved slot, with no serve open, whose joiner sent input (#953).
    ///
    /// Only a joiner that applied a snapshot sends input, so the host aborted a serve the joiner
    /// applied anyway. The joiner simulates its real input while the host keeps the slot frozen,
    /// and neither side can reconcile that. Runs before Phase 1, so a late `JoinRequest` from that
    /// joiner cannot open a serve for it.
    #[cfg(feature = "hot-join")]
    fn fail_closed_on_abandoned_joiners(&mut self) {
        let mut abandoned: Vec<(PlayerHandle, T::Address, Frame)> = Vec::new();
        for &handle in &self.hot_join.reserved_slots {
            if self.hot_join.joining.contains_key(&handle) {
                continue;
            }
            let Some(PlayerType::Remote(addr)) = self.player_reg.handles.get(&handle) else {
                continue;
            };
            if let Some(endpoint) = self.player_reg.remotes.get_mut(addr) {
                if let Some(start) = endpoint.take_deferred_input_start() {
                    abandoned.push((handle, addr.clone(), start));
                }
            }
        }
        for (handle, addr, start) in abandoned {
            self.fail_close_abandoned_joiner(handle, &addr, start, true);
        }
    }

    /// Ends one split 2-peer join (#953): the joiner at `addr` runs on a snapshot from frame
    /// `applied` whose serve the host never committed.
    ///
    /// The Goodbye makes the joiner report `Disconnected` instead of running a slot the host keeps
    /// frozen. The endpoint is re-armed so a rebuilt joiner session can join again; the slot stays
    /// reserved and frozen. `clear_retry` clears the slot's serve-retry backoff; a failure that
    /// every retry will repeat keeps it instead.
    #[cfg(feature = "hot-join")]
    fn fail_close_abandoned_joiner(
        &mut self,
        handle: PlayerHandle,
        addr: &T::Address,
        applied: Frame,
        clear_retry: bool,
    ) {
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::NetworkProtocol,
            "Hot-join slot {} runs on a snapshot from frame {} that its serve never committed; disconnecting it",
            handle,
            applied
        );
        if clear_retry {
            self.hot_join.clear_serve_retry(handle);
        }
        self.dismiss_joiner(addr);
    }

    /// Sends the joiner at `addr` a Goodbye, so it stops waiting on this host, and re-arms its
    /// endpoint so a rebuilt joiner can reach this host again.
    #[cfg(feature = "hot-join")]
    fn dismiss_joiner(&mut self, addr: &T::Address) {
        if let Some(endpoint) = self.player_reg.remotes.get_mut(addr) {
            endpoint.send_goodbye_now(&mut self.socket, 0);
            if let Err(e) = endpoint.rearm_for_rejoin() {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Failed to re-arm reserved-slot endpoint at {:?} after dismissing its joiner; the slot stays reserved but cannot serve a fresh session until re-armed: {}",
                    addr,
                    e
                );
            }
        }
    }

    /// Turns joiners away from a halted host (#1175). The host never advances again, so a join
    /// would leave the joiner on a dead session. Aborts every open serve, and dismisses its joiner
    /// and the joiner behind each new request.
    #[cfg(feature = "hot-join")]
    fn refuse_joins_when_halted(&mut self, requesting: Vec<T::Address>) {
        // alloc-bound: at most one address per registered remote endpoint.
        let mut dismissed: std::collections::BTreeSet<T::Address> =
            requesting.into_iter().collect();
        // alloc-bound: at most one open serve per player handle.
        let serving: Vec<PlayerHandle> = self.hot_join.joining.keys().copied().collect();
        for handle in serving {
            if let Some(serve) = self.hot_join.joining.get(&handle) {
                dismissed.insert(serve.addr.clone()); // alloc-bound: one entry per remote endpoint.
            }
            self.abort_hot_join_serve(handle);
        }
        if let Some(serve) = self.hot_join.npeer.take() {
            dismissed.insert(serve.joiner_addr.clone()); // alloc-bound: one entry per remote endpoint.
            self.abort_npeer_serve(serve);
        }
        // An endpoint that also owns a live slot carries a player, not only a joiner.
        dismissed.retain(|addr| {
            self.player_reg
                .remotes
                .get(addr)
                .is_some_and(|endpoint| self.hot_join.endpoint_is_reserved(endpoint))
        });
        for addr in &dismissed {
            self.dismiss_joiner(addr);
        }
    }

    /// Refuses a join for a slot that shares its address with another slot (#1186), and returns
    /// `true` if it did.
    ///
    /// A joiner sends input for exactly one player, but this endpoint splits every packet over all
    /// the slots it owns, so the host would read wrong inputs. If another slot is live, a serve
    /// would also disturb the match: with two machines it ends by disconnecting that player, with
    /// more it pauses everyone. So a live player's request is only ignored; a joiner is told at
    /// once.
    ///
    /// The builder rejects a reserved slot that shares its address, but every slot of a dropped
    /// couch co-op peer becomes reserved.
    #[cfg(feature = "hot-join")]
    fn refuse_shared_address_join(&mut self, handle: PlayerHandle, addr: &T::Address) -> bool {
        let Some(endpoint) = self.player_reg.remotes.get(addr) else {
            return false;
        };
        if endpoint.handles().len() <= 1 {
            return false;
        }
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::NetworkProtocol,
            "Refusing hot-join request for slot {} from {:?}: the slot shares its address with another slot",
            handle,
            addr
        );
        if self.hot_join.endpoint_is_reserved(endpoint) {
            self.dismiss_joiner(addr);
        }
        true
    }

    /// Host side of 2-peer hot-join: an **ack-gated, pause-based** transaction. While a serve is
    /// open, [`advance_frame`](Self::advance_frame) pauses the host, which keeps the cached serve
    /// frame in the prediction window.
    ///
    /// 1. **Open.** For a requested reserved slot, capture the snapshot once at
    ///    `F = last_saved_frame`. The slot stays frozen and disconnected.
    /// 2. **Re-send** the cached snapshot every poll.
    /// 3. **Commit** when the joiner's ack matches `F`: reactivate the slot with
    ///    `last_frame = F - 1`.
    /// 4. **Time out** a serve open for the configured number of polls (default
    ///    [`DEFAULT_HOT_JOIN_SERVE_TIMEOUT_POLLS`]). The slot stays reserved, so the joiner may
    ///    retry.
    ///
    /// A halted host serves nobody; see [`Self::refuse_joins_when_halted`].
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_hot_join_host(&mut self) {
        // Phase 1: open new serves.
        self.fail_closed_on_abandoned_joiners();
        let mut join_requests: Vec<(T::Address, usize)> = Vec::new();
        for endpoint in self.player_reg.remotes.values_mut() {
            let Some(requested) = endpoint.take_pending_join_request() else {
                continue;
            };
            // Only the endpoint that owns the handle may solicit its snapshot. `requested` is
            // peer-controlled; without this check any endpoint could be served another's reserved
            // slot and be paired to it.
            if endpoint.handles().contains(&PlayerHandle::new(requested)) {
                join_requests.push((endpoint.peer_addr(), requested));
            } else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Ignoring hot-join request for handle {} from endpoint {:?} that does not own it",
                    requested,
                    endpoint.peer_addr()
                );
            }
        }

        if self.halt_confirmed_ceiling.is_some() {
            // alloc-bound: at most one request per registered remote endpoint.
            let requesting = join_requests.into_iter().map(|(addr, _)| addr).collect();
            self.refuse_joins_when_halted(requesting);
            // A join that committed before the halt is still announced.
            self.poll_npeer_post_serve();
            self.answer_npeer_snapshot_acks();
            return;
        }

        for (addr, requested) in join_requests {
            let handle = PlayerHandle::new(requested);
            if !self.hot_join.reserved_slots.contains(&handle) {
                // A duplicate after the slot was filled, or a bogus request.
                continue;
            }
            if self.refuse_shared_address_join(handle, &addr) {
                continue;
            }
            // Never re-capture: the cached snapshot frame must stay stable while paused.
            if self.hot_join.joining.contains_key(&handle) {
                continue;
            }
            // The N-peer serve loop drives its own retransmission.
            if self
                .hot_join
                .npeer
                .as_ref()
                .is_some_and(|serve| serve.handle == handle)
            {
                continue;
            }

            // Every mesh of 3+ machines takes the N-peer arm, even with no survivor currently
            // reachable. The joiner derives its role from its own registered remotes, so a 2-peer
            // serve here would be rejected as the wrong shape on every retry.
            let npeer_mesh = self.player_reg.remotes.len() > 1;
            let survivors = self.npeer_survivor_addrs(&addr);
            if npeer_mesh {
                self.try_open_npeer_serve(addr, handle, survivors);
                continue;
            }
            // One join at a time, mesh-wide. Defensive: an N-peer serve needs more than one remote,
            // and such a mesh takes the arm above.
            if self.hot_join.npeer.is_some() {
                self.metrics.record_hot_join_serve_deferral();
                continue;
            }

            // The host pauses for the whole serve, so F stays in-window.
            let activation_frame = self.sync_layer.last_saved_frame();
            if activation_frame.is_null() {
                self.metrics.record_hot_join_serve_deferral();
                continue;
            }
            // Never activate at or below the departed player's last frame (#1037): the host already
            // confirmed, streamed and recorded that player's inputs through it. Under sparse saving
            // the last saved frame can trail there; the host saves past it within `max_prediction`
            // frames.
            if self
                .local_connect_status
                .get(handle.as_usize())
                .is_some_and(|status| activation_frame <= status.last_frame)
            {
                self.metrics.record_hot_join_serve_deferral();
                continue;
            }
            // Never activate at or below a frame the replay already holds (#1046). An advance that
            // fails after recording drops its save and returns `last_saved_frame` to an earlier
            // value (#933) while the replay keeps those frames. The retry saves again past them.
            // This happens in both save modes.
            if activation_frame <= self.last_recorded_frame {
                self.metrics.record_hot_join_serve_deferral();
                continue;
            }
            // Outside the rollback window.
            let behind = self.sync_layer.current_frame() - activation_frame;
            if behind < 0 || behind > self.rollback_window as i32 {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::FrameSync,
                    "Skipping hot-join serve: activation frame {} is {} frames behind current {} (rollback window {})",
                    activation_frame,
                    behind,
                    self.sync_layer.current_frame(),
                    self.rollback_window
                );
                continue;
            }

            // After a timed-out attempt the host must make bounded forward progress before the next
            // pause. Checked before capturing the (potentially large) snapshot.
            if !self.hot_join.serve_retry_allows(handle, activation_frame) {
                self.metrics.record_hot_join_serve_deferral();
                continue;
            }

            if !self.checksum_basis.is_representable() {
                // More frozen slots than the bounded basis can name: the joiner could never keep
                // such a snapshot's tokens canonical.
                continue;
            }

            let snapshot = match crate::sessions::hot_join::capture_snapshot_with_exclusions(
                &self.sync_layer,
                activation_frame,
                self.num_players,
                self.hot_join.max_snapshot_wire_bytes,
                &self.certified_dropped_wire(),
                self.checksum_basis.snapshot(),
            ) {
                Ok(Some(snapshot)) => snapshot,
                Ok(None) => {
                    // No valid saved state at F yet.
                    self.metrics.record_hot_join_serve_deferral();
                    continue;
                },
                Err(e) => {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::InternalError,
                        "Failed to capture hot-join snapshot at frame {}: {}",
                        activation_frame,
                        e
                    );
                    continue;
                },
            };

            if !self.player_reg.remotes.contains_key(&addr) {
                continue;
            }
            // A real Input(F) can overtake the snapshot ack. Defer input until Phase 3 reactivates
            // the slot; otherwise the protocol acks F while the slot is still disconnected, and the
            // session rejects F+1 forever as a sequence gap.
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&addr) {
                endpoint.set_defer_input_processing(true);
            }
            // Do not send here: Phase 2 below is the only send site, so `polls_since_serve` counts
            // sends exactly.
            self.hot_join.joining.insert(
                handle,
                JoinServe {
                    addr: addr.clone(),
                    frame: activation_frame,
                    snapshot,
                    polls_since_serve: 0,
                },
            );
            // Frames below `F` are final. Spectators and the replay were held below the activation
            // frame a serve could pick (#1037), and the commit blanks the slot's history below `F`,
            // so flush them while the frozen branch can still serve them.
            let final_frame = activation_frame.saturating_prev();
            if let Err(error) = self.send_confirmed_inputs_to_spectators(final_frame) {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::FrameSync,
                    "Failed to flush spectator frames below hot-join activation frame {}: {}",
                    activation_frame,
                    error
                );
            }
            self.replay_confirmed_bound = self.replay_confirmed_bound.max(final_frame);
            self.record_confirmed_inputs_through(final_frame);

            self.enqueue_event(FortressEvent::JoinRequested { handle, addr });
        }

        // Phase 2: the only snapshot-send site, once per open serve per poll.
        for serve in self.hot_join.joining.values_mut() {
            serve.polls_since_serve = serve.polls_since_serve.saturating_add(1);
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&serve.addr) {
                endpoint.send_state_snapshot(serve.snapshot.clone());
            }
        }

        // Phase 3: commit on the ack. An input stream that starts at the activation frame is the
        // same evidence (#953): the joiner sends input only after it applied, and its unacked
        // stream begins at `F`. So a join whose acks are lost still commits.
        //
        // An ack for another frame, or input that starts elsewhere, proves the joiner runs on a
        // snapshot from an earlier, aborted serve. This serve cannot succeed, so fail closed now
        // rather than pause until the timeout.
        let mut acks: Vec<PlayerHandle> = Vec::new();
        let mut split: Vec<(PlayerHandle, T::Address, Frame)> = Vec::new();
        for (&handle, serve) in &self.hot_join.joining {
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&serve.addr) {
                let input_start = endpoint.take_deferred_input_start();
                let acked = endpoint.take_received_snapshot_ack();
                if acked == Some(serve.frame) || input_start == Some(serve.frame) {
                    acks.push(handle);
                } else if let Some(applied) = acked.or(input_start) {
                    split.push((handle, serve.addr.clone(), applied));
                }
            }
        }
        for (handle, addr, start) in split {
            self.abort_hot_join_serve(handle);
            self.fail_close_abandoned_joiner(handle, &addr, start, true);
        }
        for handle in acks {
            let Some(serve) = self.hot_join.joining.get(&handle) else {
                continue;
            };
            let activation_frame = serve.frame;
            let addr = serve.addr.clone();

            // A host with input delay `d` has already recorded `[F, F + d]`. If
            // `pending_output_limit` cannot hold that window, the joiner could never confirm past
            // `F` while both peers keep the link alive (#953). So plan it before touching the slot,
            // and end the join if it does not fit.
            let Some(backfill) = self.plan_joiner_backfill(&addr, activation_frame) else {
                self.abort_hot_join_serve(handle);
                self.fail_close_abandoned_joiner(handle, &addr, activation_frame, false);
                // The limit is configuration, so every retry fails the same way: charge the growing
                // backoff of a timed-out serve.
                self.hot_join.record_serve_timeout(handle, activation_frame);
                continue;
            };

            // `confirmed_frame` reports NULL from here until the joiner's first input lands,
            // because the freeze barrier folds the rebuilt endpoint's default `{connected, NULL}`
            // status; see "`N == 2` identity" in `docs/specs/confirmed-frame-fold.md`.
            if let Err(e) = self
                .sync_layer
                .reactivate_player_at_frame(handle, activation_frame)
            {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Failed to reactivate hot-join slot {} at frame {}: {}",
                    handle,
                    activation_frame,
                    e
                );
                continue;
            }
            let seeded_last_frame =
                safe_frame_sub!(activation_frame, 1, "P2PSession::poll_hot_join_host reopen");
            if !self.reopen_local_connect_status(handle, activation_frame, seeded_last_frame) {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Hot-join slot {} has no connection status entry during serve",
                    handle
                );
                continue;
            }
            self.record_committed_reactivation(handle, activation_frame);
            // Re-simulate from F so the prediction for the reactivated slot anchors there. The host
            // is paused at F + 1; without this its first request would anchor at F + 1, the
            // joiner's real input for F would be dropped as late, and the host would keep F
            // simulated with the stale frozen input. See "Re-simulation from the activation frame"
            // in `docs/specs/hot-join-lifecycle.md`.
            self.disconnect_frame = if self.disconnect_frame.is_null() {
                activation_frame
            } else {
                std::cmp::min(self.disconnect_frame, activation_frame)
            };
            // A freshly rearmed endpoint can commit a serve before `advance_frame` ever queued the
            // host's input at F. Without the backfill the joiner would receive F+1 first and reject
            // the whole stream. Planned above, so only a vanished endpoint, which the helper
            // reports, can fail.
            let _window_queued = self.apply_joiner_backfill(&addr, backfill);
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&addr) {
                endpoint.set_defer_input_processing(false);
            }
            self.hot_join.joining.remove(&handle);
            self.hot_join.reserved_slots.remove(&handle);
            self.hot_join.clear_serve_retry(handle);

            self.enqueue_event(FortressEvent::PeerJoined { handle, addr });
        }

        // Phase 4: time out. Phase 2 incremented the counter this poll, so `>=` keeps a serve open
        // for exactly the documented number of polls.
        let serve_timeout_polls = self.hot_join.serve_timeout_polls;
        let timed_out: Vec<PlayerHandle> = self
            .hot_join
            .joining
            .iter()
            .filter(|(_, serve)| serve.polls_since_serve >= serve_timeout_polls)
            .map(|(&handle, _)| handle)
            .collect();
        for handle in timed_out {
            let served_frame = self
                .hot_join
                .joining
                .get(&handle)
                .map_or(Frame::NULL, |serve| serve.frame);
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Hot-join serve for slot {} timed out after {} polls; aborting (slot stays reserved/frozen, host resumes solo)",
                handle,
                serve_timeout_polls
            );
            // The next serve opens only after the host has advanced a growing number of frames (1,
            // 2, 4, ...).
            self.hot_join.record_serve_timeout(handle, served_frame);
            self.abort_hot_join_serve(handle);
        }

        self.poll_npeer_host_serve();
        self.poll_npeer_post_serve();
        self.answer_npeer_snapshot_acks();
    }

    /// The survivors of a prospective N-peer serve: every running, non-reserved remote endpoint
    /// other than the joiner's.
    #[cfg(feature = "hot-join")]
    pub(super) fn npeer_survivor_addrs(
        &self,
        joiner_addr: &T::Address,
    ) -> std::collections::BTreeSet<T::Address> {
        let mut survivors = std::collections::BTreeSet::new();
        for (addr, endpoint) in self.player_reg.remotes.iter() {
            if addr == joiner_addr {
                continue;
            }
            if !endpoint.is_running() {
                continue;
            }
            if self.hot_join.endpoint_is_reserved(endpoint) {
                continue;
            }
            survivors.insert(addr.clone());
        }
        survivors
    }

    /// Opens an N-peer serve for `handle`, if every fail-closed gate that makes the snapshot frame
    /// `S` equal the survivor cap `L` holds. On a gate failure the request is dropped; the joiner
    /// re-requests every poll, so a transient failure heals and a configuration failure repeats its
    /// violation.
    #[cfg(feature = "hot-join")]
    pub(super) fn try_open_npeer_serve(
        &mut self,
        addr: T::Address,
        handle: PlayerHandle,
        survivors: std::collections::BTreeSet<T::Address>,
    ) {
        // One join at a time, mesh-wide (R6).
        if self.hot_join.npeer.is_some() || !self.hot_join.joining.is_empty() {
            self.metrics.record_hot_join_serve_deferral();
            return;
        }
        if self.npeer_commit_blocks_serve() {
            self.metrics.record_hot_join_serve_deferral();
            return;
        }

        // R2a: `S = L` needs saved state at exactly the last-sent frame, which only
        // `SaveMode::EveryFrame` guarantees. Under sparse saving the older frame could pick an `F`
        // that survivors already committed frozen.
        if self.save_mode != SaveMode::EveryFrame {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::Configuration,
                "N-peer hot-join serve for slot {} requires SaveMode::EveryFrame (configured {:?}); ignoring the join request",
                handle,
                self.save_mode
            );
            return;
        }

        // R2b: the survivor cap is the minimum of the coordinator's gossiped local last-input
        // frames, which include input delay. With a delay the cap sits at a frame the coordinator
        // has not simulated, so no correct snapshot exists. Checked per serve because the delay can
        // change at runtime. A coordinator with no local players gossips no cap at all.
        let snapshot_frame = self.sync_layer.last_saved_frame();
        if snapshot_frame.is_null() {
            self.metrics.record_hot_join_serve_deferral();
            return;
        }
        if !self.hot_join.serve_retry_allows(handle, snapshot_frame) {
            self.metrics.record_hot_join_serve_deferral();
            return;
        }
        let mut local_handles = self.player_reg.local_player_handles_iter().peekable();
        if local_handles.peek().is_none() {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::Configuration,
                "N-peer hot-join serve for slot {} requires at least one local player on the coordinator (the pause caps survivors via the local slots' gossiped last-input frames); ignoring the join request",
                handle
            );
            return;
        }
        for local in local_handles {
            let last_sent = self
                .local_connect_status
                .get(local.as_usize())
                .map_or(Frame::NULL, |status| status.last_frame);
            if last_sent != snapshot_frame {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::Configuration,
                    "N-peer hot-join serve for slot {} requires the local slot {}'s last-sent frame ({}) to equal last_saved_frame ({}) — non-zero input delay (or a stalled save cadence) breaks the S = L identity; ignoring the join request",
                    handle,
                    local,
                    last_sent,
                    snapshot_frame
                );
                return;
            }
        }

        // R3: `(handle, F)` must be unique per attempt, so stale lifecycle messages can be told
        // apart. The coordinator must advance past the last attempt's snapshot frame first.
        if !self.hot_join.npeer_next_serve_min_frame.is_null()
            && snapshot_frame <= self.hot_join.npeer_next_serve_min_frame
        {
            self.metrics.record_hot_join_serve_deferral();
            return;
        }

        if !self.player_reg.remotes.contains_key(&addr) {
            return;
        }

        // The served slot's freeze must be mesh-converged here before a serve opens: a survivor
        // that still claims it connected has an unknown freeze, and a claim below the local freeze
        // means this coordinator owes a mine-down that would rewrite the snapshot. Both heal within
        // a few polls. A NULL local freeze is already the global minimum (and a never-occupied
        // slot's survivors claim it connected forever), so it skips the check. See "Freeze
        // convergence before a serve opens" in `docs/specs/hot-join-lifecycle.md`.
        {
            let Some(local_freeze) = self
                .local_connect_status
                .get(handle.as_usize())
                .filter(|status| status.disconnected)
                .map(|status| status.last_frame)
            else {
                self.metrics.record_hot_join_serve_deferral();
                return;
            };
            if !local_freeze.is_null() {
                for survivor in &survivors {
                    let Some(endpoint) = self.player_reg.remotes.get(survivor) else {
                        continue;
                    };
                    let claim = endpoint.peer_connect_status(handle);
                    if !claim.disconnected || claim.last_frame < local_freeze {
                        self.metrics.record_hot_join_serve_deferral();
                        return;
                    }
                }
            }
        }

        let activation_frame = safe_frame_add!(snapshot_frame, 1, "try_open_npeer_serve");

        // `npeer_commit_blocks_serve` found a commit heard, or gave up on it.
        self.hot_join.npeer_post = None;

        let pending_acks = survivors.clone();
        self.hot_join.npeer = Some(NPeerServe {
            handle,
            joiner_addr: addr.clone(),
            snapshot_frame,
            activation_frame,
            snapshot: None,
            joiner_acked: false,
            survivors,
            pending_acks,
            polls_since_serve: 0,
        });

        self.enqueue_event(FortressEvent::JoinRequested { handle, addr });
    }

    /// Returns `true` while the last serve's commit may be unheard, so a new serve must not replace
    /// its announcement (#1148).
    ///
    /// A survivor that missed a commit would have to guess it from the next directive. A joiner
    /// that missed it cannot take part in the next serve until it hears. An abort needs no wait:
    /// a survivor's guess is right without the message, and
    /// [`answer_npeer_snapshot_acks`](Self::answer_npeer_snapshot_acks) keeps telling the joiner.
    /// The wait is bounded, so a peer that never answers cannot block other joins for good.
    #[cfg(feature = "hot-join")]
    pub(super) fn npeer_commit_blocks_serve(&self) -> bool {
        let Some(post) = &self.hot_join.npeer_post else {
            return false;
        };
        if !post.committed || post.hold_polls_left == 0 {
            return false;
        }
        // The joiner sends input only once it applied the commit.
        let joiner_heard = self
            .local_connect_status
            .get(post.handle.as_usize())
            .is_some_and(|status| status.last_frame >= post.frame);
        let joiner_running = self
            .player_reg
            .remotes
            .get(&post.joiner_addr)
            .is_some_and(UdpProtocol::is_running);
        !post.awaiting_ack.is_empty() || (joiner_running && !joiner_heard)
    }

    /// Answers each joiner that still acks the snapshot of a concluded N-peer serve.
    ///
    /// A buffered joiner acks every poll and never requests again, so without an answer it waits
    /// until it tears down. This does not depend on [`NPeerPostServe`], which the next serve
    /// replaces (#1148).
    #[cfg(feature = "hot-join")]
    pub(super) fn answer_npeer_snapshot_acks(&mut self) {
        for (addr, outcome) in &self.hot_join.npeer_outcomes {
            // An open serve for the same endpoint owns its acks.
            let serving = self
                .hot_join
                .npeer
                .as_ref()
                .is_some_and(|serve| serve.joiner_addr == *addr)
                || self
                    .hot_join
                    .joining
                    .values()
                    .any(|serve| serve.addr == *addr);
            if serving {
                continue;
            }
            let Some(endpoint) = self.player_reg.remotes.get_mut(addr) else {
                continue;
            };
            let Some(acked) = endpoint.take_received_snapshot_ack() else {
                continue;
            };
            let handle = outcome.handle.as_usize();
            if acked == outcome.snapshot_frame && outcome.committed {
                endpoint.send_join_committed(handle, outcome.frame);
            } else if acked <= outcome.snapshot_frame {
                // Any older attempt for this joiner is over too, and its slot is not live from it.
                let frame = safe_frame_add!(acked, 1, "P2PSession::answer_npeer_snapshot_acks");
                endpoint.send_join_aborted(handle, frame);
            }
        }
    }

    /// Keeps the outcome that [`answer_npeer_snapshot_acks`](Self::answer_npeer_snapshot_acks)
    /// gives the joiner at `addr`.
    #[cfg(feature = "hot-join")]
    fn record_npeer_outcome(&mut self, addr: &T::Address, outcome: NPeerOutcome) {
        self.hot_join.npeer_outcomes.insert(addr.clone(), outcome); // alloc-bound: one entry per remote endpoint (registry-sized).
    }

    /// Returns `true` while a freeze-frame convergence re-adjust that would re-simulate from at or
    /// below `snapshot_frame` is owed but not yet applied: endpoint claims merge during the poll,
    /// but [`update_player_disconnects`](Self::update_player_disconnects) runs only inside
    /// `advance_frame`.
    ///
    /// A read-only dry run of the re-adjust trigger, folding claims exactly as the real fold does.
    /// The serve poll uses it to defer a capture, or to abort a serve that already captured.
    #[cfg(feature = "hot-join")]
    pub(super) fn npeer_owed_freeze_readjust_at_or_below(&self, snapshot_frame: Frame) -> bool {
        for handle_idx in 0..self.num_players {
            let handle = PlayerHandle::new(handle_idx);
            if !matches!(
                self.player_reg.handles.get(&handle),
                Some(PlayerType::Remote(_))
            ) {
                continue;
            }
            let Some(status) = self.local_connect_status.get(handle_idx) else {
                continue;
            };
            let mut queue_connected = true;
            let mut queue_min_confirmed = Frame::new(i32::MAX);
            let mut any_folded = false;
            for endpoint in self.player_reg.remotes.values() {
                if !endpoint.is_running() {
                    continue;
                }
                if self.hot_join.endpoint_is_reserved(endpoint) {
                    continue;
                }
                let claim = endpoint.peer_connect_status(handle);
                any_folded = true;
                queue_connected = queue_connected && !claim.disconnected;
                queue_min_confirmed = std::cmp::min(queue_min_confirmed, claim.last_frame);
            }
            if !any_folded || queue_connected {
                continue;
            }
            let local_connected = !status.disconnected;
            if local_connected {
                queue_min_confirmed = std::cmp::min(queue_min_confirmed, status.last_frame);
            }
            let readjust_owed = local_connected || status.last_frame > queue_min_confirmed;
            if readjust_owed
                && safe_frame_add!(
                    queue_min_confirmed,
                    1,
                    "P2PSession::npeer_owed_freeze_readjust_at_or_below"
                ) <= snapshot_frame
            {
                return true;
            }
        }
        false
    }

    /// Captures the N-peer serve snapshot at `S`, with the **bridge inputs**: the confirmed inputs
    /// at `S` for every slot, in handle order. The joiner replays them to go from state@`S` to
    /// state@`F = S + 1`. Call only once `confirmed_frame() >= S` with no misprediction pending, so
    /// every carried input is real, never predicted.
    #[cfg(feature = "hot-join")]
    pub(super) fn capture_npeer_snapshot(
        &self,
        snapshot_frame: Frame,
    ) -> Result<Option<StateSnapshot>, FortressError> {
        if !self.checksum_basis.is_representable() {
            // An over-cap basis cannot be carried without losing per-slot identity.
            return Ok(None);
        }
        let bridge = self
            .sync_layer
            .confirmed_inputs(snapshot_frame, &self.local_connect_status)?;
        let bridge_bytes = crate::sessions::hot_join::encode_bridge_inputs::<T>(&bridge)?;
        crate::sessions::hot_join::capture_npeer_snapshot_with_exclusions(
            &self.sync_layer,
            snapshot_frame,
            self.num_players,
            self.hot_join.max_snapshot_wire_bytes,
            bridge_bytes,
            // This coordinator's own table, converged under the same capture gate. The joiner
            // stamps from it instead of assuming every slot is live.
            self.snapshot_connect_statuses(),
            &self.certified_dropped_wire(),
            self.checksum_basis.snapshot(),
        )
    }

    /// Drives the open N-peer serve one poll.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_npeer_host_serve(&mut self) {
        // The serve is out of `npeer` for the whole poll while the capture gate folds
        // `confirmed_frame`. Keep the relay gate's in-flight hold visible until the poll returns
        // (#995).
        self.hot_join.serve_polling = true;
        self.drive_npeer_host_serve();
        self.hot_join.serve_polling = false;
    }

    /// The body of [`Self::poll_npeer_host_serve`].
    #[cfg(feature = "hot-join")]
    fn drive_npeer_host_serve(&mut self) {
        // Taken out so `self` stays borrowable; put back unless the serve concluded.
        let Some(mut serve) = self.hot_join.npeer.take() else {
            return;
        };
        // A concurrent removal can change certified membership after the capture. Abort rather than
        // replace the bytes at the same frame: the joiner acknowledges by frame, so it could hold
        // either version.
        if let Some(snapshot) = serve.snapshot.as_ref() {
            if snapshot.certified_dropped != self.certified_dropped_wire() {
                self.abort_npeer_serve(serve);
                return;
            }
        }
        serve.polls_since_serve = serve.polls_since_serve.saturating_add(1);

        // Do not wait on a dead survivor's ack. It stays in `survivors`; sending to it is a no-op.
        serve.pending_acks.retain(|addr| {
            self.player_reg
                .remotes
                .get(addr)
                .is_some_and(UdpProtocol::is_running)
        });

        for addr in &serve.pending_acks {
            if let Some(endpoint) = self.player_reg.remotes.get_mut(addr) {
                endpoint.send_reactivate_slot(serve.handle.as_usize(), serve.activation_frame);
            }
        }

        // Drain every survivor, not only pending ones, so a duplicate ack cannot linger in the
        // endpoint's single slot.
        for addr in &serve.survivors {
            let Some(endpoint) = self.player_reg.remotes.get_mut(addr) else {
                continue;
            };
            let Some(ack) = endpoint.take_received_reactivate_slot_ack() else {
                continue;
            };
            if ack.concluded {
                // Never a reopen ack (#1084): it belongs to an earlier attempt, because an honest
                // survivor has heard no outcome for this one.
                if ack.handle == serve.handle.as_usize() && ack.frame == serve.activation_frame {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::NetworkProtocol,
                        "Ignoring concluded ReactivateSlotAck for the open serve of slot {} frame {} from {:?}",
                        ack.handle,
                        ack.frame,
                        addr
                    );
                } else {
                    self.metrics.record_hot_join_lifecycle_message_ignored();
                }
                continue;
            }
            if ack.handle == serve.handle.as_usize() && ack.frame == serve.activation_frame {
                serve.pending_acks.remove(addr);
            } else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Ignoring stale ReactivateSlotAck for slot {} frame {} from {:?} (serving slot {} frame {})",
                    ack.handle,
                    ack.frame,
                    addr,
                    serve.handle,
                    serve.activation_frame
                );
            }
        }

        // A freeze claim that arrived this poll can satisfy the capture gate while the state
        // rewrite it owes still waits for `advance_frame`. Before the capture, defer; after it,
        // abort. Never recapture at the same `S`: the joiner keeps the first snapshot it receives
        // and acks by frame, so it could hold the stale bytes. See "Freeze re-adjust owed during a
        // serve" in `docs/specs/hot-join-lifecycle.md`.
        let owed_readjust = self.npeer_owed_freeze_readjust_at_or_below(serve.snapshot_frame);
        if owed_readjust && serve.snapshot.is_some() {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::FrameSync,
                "N-peer hot-join serve for slot {} aborted: a freeze convergence re-adjust at or below the captured snapshot frame {} is owed (a same-frame recapture would be indistinguishable from the stale bytes already in flight)",
                serve.handle,
                serve.snapshot_frame
            );
            self.abort_npeer_serve(serve);
            return;
        }

        // R1: capture only a fully confirmed, non-speculative state at `S`. The paused arm of
        // `advance_frame` repairs a pending misprediction; this gate waits for it. If delivery lag
        // exceeds the prediction window, survivors' claims never reach `S` and every attempt times
        // out below: a failed join, never a wrong `F`.
        if serve.snapshot.is_none()
            && !owed_readjust
            && self.confirmed_frame_fold() >= serve.snapshot_frame
            && self
                .sync_layer
                .check_simulation_consistency(self.disconnect_frame)
                .is_null()
        {
            if self.sync_layer.last_saved_frame() == serve.snapshot_frame {
                match self.capture_npeer_snapshot(serve.snapshot_frame) {
                    Ok(Some(snapshot)) => serve.snapshot = Some(snapshot),
                    Ok(None) => {
                        // Should not happen under the EveryFrame gate; retry next poll, bounded by
                        // the timeout.
                    },
                    Err(e) => {
                        report_violation!(
                            ViolationSeverity::Error,
                            ViolationKind::InternalError,
                            "Failed to capture N-peer hot-join snapshot at frame {}: {}",
                            serve.snapshot_frame,
                            e
                        );
                    },
                }
            } else {
                // A late input can trigger a rollback repair after the serve opens and move
                // `last_saved` off S. No bytes were sent yet, so abort now and let the retry pick a
                // later frame.
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::FrameSync,
                    "N-peer hot-join serve for slot {} aborted before capture: last_saved_frame {} moved off the pinned snapshot frame {} during rollback repair",
                    serve.handle,
                    self.sync_layer.last_saved_frame(),
                    serve.snapshot_frame
                );
                self.abort_npeer_serve(serve);
                return;
            }
        }

        if let Some(endpoint) = self.player_reg.remotes.get_mut(&serve.joiner_addr) {
            if let Some(snapshot) = &serve.snapshot {
                endpoint.send_state_snapshot(snapshot.clone());
            }
            if let Some(acked) = endpoint.take_received_snapshot_ack() {
                if serve.snapshot.is_some() && acked == serve.snapshot_frame {
                    serve.joiner_acked = true;
                } else {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::NetworkProtocol,
                        "Ignoring N-peer hot-join ack for frame {} (serving frame {}) on slot {}",
                        acked,
                        serve.snapshot_frame,
                        serve.handle
                    );
                }
            }
        }

        // Commit only when the joiner has the snapshot and every live survivor has reopened and
        // acked. Resuming earlier would lift the cap and let a survivor commit `F` frozen, which
        // cannot be undone.
        if serve.joiner_acked && serve.pending_acks.is_empty() {
            self.commit_npeer_serve(serve);
            return;
        }

        // A liveness bound only, never a safety lever.
        if serve.polls_since_serve >= self.hot_join.serve_timeout_polls {
            let served_frame = serve.snapshot_frame;
            let handle = serve.handle;
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "N-peer hot-join serve for slot {} timed out after {} polls (joiner_acked={}, pending survivor acks={}); aborting (slot stays reserved/frozen, coordinator resumes)",
                handle,
                self.hot_join.serve_timeout_polls,
                serve.joiner_acked,
                serve.pending_acks.len()
            );
            self.hot_join.record_serve_timeout(handle, served_frame);
            self.abort_npeer_serve(serve);
            return;
        }

        self.hot_join.npeer = Some(serve);
    }

    /// Concludes an N-peer serve successfully: reactivates the slot at `F`, announces
    /// `JoinCommitted`, and resumes (the serve is dropped, not restored).
    #[cfg(feature = "hot-join")]
    pub(super) fn commit_npeer_serve(&mut self, serve: NPeerServe<T>) {
        let NPeerServe {
            handle,
            joiner_addr,
            snapshot_frame,
            activation_frame,
            survivors,
            ..
        } = serve;

        self.hot_join.clear_serve_retry(handle);
        // Read before the status flip below; it arms the serving floor.
        let frozen_bound = self
            .local_connect_status
            .get(handle.as_usize())
            .map_or(Frame::NULL, |status| status.last_frame);

        if let Err(e) = self
            .sync_layer
            .reactivate_player_at_frame(handle, activation_frame)
        {
            // Unreachable: the handle was validated at open. Abort rather than half-commit.
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "Failed to reactivate N-peer hot-join slot {} at frame {}: {}; aborting the attempt",
                handle,
                activation_frame,
                e
            );
            self.abort_npeer_serve(NPeerServe {
                handle,
                joiner_addr,
                snapshot_frame,
                activation_frame,
                snapshot: None,
                joiner_acked: true,
                pending_acks: std::collections::BTreeSet::new(),
                survivors,
                polls_since_serve: 0,
            });
            return;
        }
        // Defense in depth: the wait gate and the paused spectator flush already keep requests
        // below `F` from reaching this coordinator.
        if let Err(e) =
            self.sync_layer
                .set_reactivation_floor(handle, activation_frame, frozen_bound)
        {
            // Unreachable by construction: `reactivate_player_at_frame` validated the same handle
            // just above.
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "Failed to arm the reactivation floor for N-peer slot {}: {}",
                handle,
                e
            );
        }
        let seeded_last_frame =
            safe_frame_sub!(activation_frame, 1, "P2PSession::commit_npeer_serve");
        if !self.reopen_local_connect_status(handle, activation_frame, seeded_last_frame) {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "N-peer hot-join slot {} has no connection status entry at commit",
                handle
            );
        }
        self.record_committed_reactivation(handle, activation_frame);
        self.coordinated_drop.certified_dropped.remove(&handle);
        // Anchor the slot's prediction at F, so the joiner's first real input is accepted and
        // compared. The pause pinned `current == F`, so nothing is re-simulated.
        self.disconnect_frame = if self.disconnect_frame.is_null() {
            activation_frame
        } else {
            std::cmp::min(self.disconnect_frame, activation_frame)
        };

        // This is the commit, so the merge reactivation floor arms here.
        self.reset_reactivated_slot_gossip(
            handle,
            activation_frame,
            &joiner_addr,
            FloorArming::CommitEvidence,
        );

        self.hot_join.reserved_slots.remove(&handle);
        self.hot_join.require_next_npeer_serve_past(snapshot_frame);
        self.record_npeer_outcome(
            &joiner_addr,
            NPeerOutcome {
                committed: true,
                handle,
                frame: activation_frame,
                snapshot_frame,
            },
        );
        self.hot_join.npeer_post = Some(NPeerPostServe {
            committed: true,
            handle,
            frame: activation_frame,
            joiner_addr: joiner_addr.clone(),
            awaiting_ack: survivors.clone(), // alloc-bound: one registry-sized set per concluded serve.
            survivors,
            resends_left: NPEER_JOIN_LIFECYCLE_RESENDS,
            ack_wait_polls_left: self.hot_join.serve_timeout_polls,
            hold_polls_left: self.hot_join.serve_timeout_polls,
        });

        self.enqueue_event(FortressEvent::PeerJoined {
            handle,
            addr: joiner_addr,
        });
    }

    /// Concludes an N-peer serve unsuccessfully: announces `JoinAborted`, clears the joiner
    /// endpoint's stale `pending_output` (see
    /// [`abort_hot_join_serve`](Self::abort_hot_join_serve)), arms the next-serve guard, and
    /// resumes. The slot stays reserved, so the joiner can retry.
    #[cfg(feature = "hot-join")]
    pub(super) fn abort_npeer_serve(&mut self, serve: NPeerServe<T>) {
        let NPeerServe {
            handle,
            joiner_addr,
            snapshot_frame,
            activation_frame,
            survivors,
            ..
        } = serve;

        if let Some(endpoint) = self.player_reg.remotes.get_mut(&joiner_addr) {
            endpoint.clear_pending_output();
        }

        self.hot_join.require_next_npeer_serve_past(snapshot_frame);
        self.record_npeer_outcome(
            &joiner_addr,
            NPeerOutcome {
                committed: false,
                handle,
                frame: activation_frame,
                snapshot_frame,
            },
        );
        self.hot_join.npeer_post = Some(NPeerPostServe {
            committed: false,
            handle,
            frame: activation_frame,
            joiner_addr,
            awaiting_ack: survivors.clone(), // alloc-bound: one registry-sized set per concluded serve.
            survivors,
            resends_left: NPEER_JOIN_LIFECYCLE_RESENDS,
            ack_wait_polls_left: self.hot_join.serve_timeout_polls,
            hold_polls_left: self.hot_join.serve_timeout_polls,
        });
    }

    /// Aborts the open N-peer serve if it is for `handle`, when the joiner's endpoint disconnects.
    /// Survivors that already reopened still receive `JoinAborted` through the announcer.
    #[cfg(feature = "hot-join")]
    pub(super) fn abort_npeer_serve_for_handle(&mut self, handle: PlayerHandle) {
        if self
            .hot_join
            .npeer
            .as_ref()
            .is_some_and(|serve| serve.handle == handle)
        {
            if let Some(serve) = self.hot_join.npeer.take() {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "N-peer hot-join serve for slot {} aborted: the joiner endpoint disconnected mid-serve",
                    handle
                );
                self.abort_npeer_serve(serve);
            }
        }
    }

    /// Announces a concluded attempt's outcome one poll: a bounded burst, then every poll to each
    /// survivor that has not acknowledged it with a concluded `ReactivateSlotAck`, for up to the
    /// serve timeout (#1084). A survivor's waiting ack proves that it has not heard the outcome and
    /// re-arms one resend. The memo lives until the next N-peer serve;
    /// [`answer_npeer_snapshot_acks`](Self::answer_npeer_snapshot_acks) answers the joiner.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_npeer_post_serve(&mut self) {
        let Some(mut post) = self.hot_join.npeer_post.take() else {
            return;
        };

        post.hold_polls_left = post.hold_polls_left.saturating_sub(1);

        // A reopened survivor re-acks until it hears the outcome; a concluded ack ends its resends.
        for addr in &post.survivors {
            let Some(endpoint) = self.player_reg.remotes.get_mut(addr) else {
                continue;
            };
            let Some(ack) = endpoint.take_received_reactivate_slot_ack() else {
                continue;
            };
            if ack.handle == post.handle.as_usize() && ack.frame == post.frame {
                if ack.concluded {
                    post.awaiting_ack.remove(addr);
                } else {
                    post.resends_left = post.resends_left.max(1);
                }
            }
        }
        // A lost survivor is the drop machinery's to settle.
        post.awaiting_ack.retain(|addr| {
            self.player_reg
                .remotes
                .get(addr)
                .is_some_and(UdpProtocol::is_running)
        });

        let burst = post.resends_left > 0;
        if burst {
            post.resends_left -= 1;
        }
        // Counts only polls past the burst, so a serve timeout shorter than the burst still leaves
        // this phase.
        let until_acked = !burst && post.ack_wait_polls_left > 0 && !post.awaiting_ack.is_empty();
        if until_acked {
            post.ack_wait_polls_left -= 1;
        }
        if burst || until_acked {
            let handle = post.handle.as_usize();
            let frame = post.frame;
            let committed = post.committed;
            let send = |endpoint: &mut UdpProtocol<T>| {
                if committed {
                    endpoint.send_join_committed(handle, frame);
                } else {
                    endpoint.send_join_aborted(handle, frame);
                }
            };
            if burst {
                if let Some(endpoint) = self.player_reg.remotes.get_mut(&post.joiner_addr) {
                    send(endpoint);
                }
            }
            for addr in &post.survivors {
                if !burst && !post.awaiting_ack.contains(addr) {
                    continue;
                }
                if let Some(endpoint) = self.player_reg.remotes.get_mut(addr) {
                    send(endpoint);
                }
            }
        }

        self.hot_join.npeer_post = Some(post);
    }

    /// Re-seeds every endpoint's cached view of a reactivated slot to `{connected, F - 1}`, and
    /// bootstraps the joiner endpoint's caches for every other slot.
    ///
    /// The gossip merge is sticky-disconnected, so without the re-seed `update_player_disconnects`
    /// would re-apply the drop to the reopened slot forever (see
    /// [`UdpProtocol::seed_peer_connect_status_for_reactivation`]). The rebuilt joiner endpoint's
    /// default `{connected, NULL}` caches would pin the confirmed frame at `NULL` until its first
    /// gossip (see [`UdpProtocol::seed_peer_connect_status_for_joiner_bootstrap`]).
    ///
    /// `arming` arms the per-slot reactivation floor too, for callers with commit evidence only;
    /// see [`FloorArming`] and [`UdpProtocol::arm_reactivation_floor`].
    #[cfg(feature = "hot-join")]
    pub(super) fn reset_reactivated_slot_gossip(
        &mut self,
        handle: PlayerHandle,
        activation_frame: Frame,
        joiner_addr: &T::Address,
        arming: FloorArming,
    ) {
        let seeded_last_frame = safe_frame_sub!(
            activation_frame,
            1,
            "P2PSession::reset_reactivated_slot_gossip"
        );
        for (addr, endpoint) in self.player_reg.remotes.iter_mut() {
            endpoint.seed_peer_connect_status_for_reactivation(handle, seeded_last_frame);
            if arming == FloorArming::CommitEvidence {
                endpoint.arm_reactivation_floor(handle, seeded_last_frame);
            }
            if addr != joiner_addr {
                continue;
            }
            // Live slots are claimed through at most `S = F - 1`, which the acked snapshot covers.
            // Dropped slots keep the agreed frozen view: claiming them connected would block their
            // exclusion from the confirmed fold.
            for (idx, local) in self.local_connect_status.iter().enumerate() {
                let bootstrap_handle = PlayerHandle::new(idx);
                if bootstrap_handle == handle {
                    continue;
                }
                let status = if local.disconnected {
                    *local
                } else {
                    ConnectionStatus {
                        disconnected: false,
                        last_frame: std::cmp::min(local.last_frame, seeded_last_frame),
                        epoch: local.epoch,
                    }
                };
                endpoint.seed_peer_connect_status_for_joiner_bootstrap(bootstrap_handle, status);
            }
        }
    }

    /// The N-peer coordinator's paused `advance_frame`: never advances to a new frame (the pause is
    /// the survivor cap), but repairs mispredictions at or below `S` so the capture gate can be
    /// satisfied.
    ///
    /// It still streams confirmed inputs to spectators and the replay: the commit blanks the slot's
    /// history below `F`, so any frame owed below `F - 1` must be flushed while the frozen branch
    /// can serve it.
    #[cfg(feature = "hot-join")]
    pub(super) fn advance_frame_npeer_paused(&mut self) -> FortressResult<RequestVec<T>> {
        let mut requests = RequestVec::<T>::new();

        // Inputs for frames never requested cannot create mispredictions, so this repairs only
        // speculation from before the pause.
        let confirmed_frame = self.confirmed_frame_fold();

        // Before the flush, as in the normal advance (#1176).
        let rollback_target = self.plan_rollback(confirmed_frame)?;

        // Flush before the rollback, so a flush failure cannot discard a built batch. No input is
        // discarded while paused (`set_last_confirmed_frame` is not called): the snapshot still
        // needs its source data.
        self.send_confirmed_inputs_to_spectators(confirmed_frame)?;

        if let Some(load_target) = rollback_target {
            self.metrics.record_prediction_misses(
                self.sync_layer
                    .count_players_with_incorrect_predictions(self.disconnect_frame),
            );
            if let Some(telemetry) = &self.telemetry {
                for (player, frame) in self
                    .sync_layer
                    .players_with_incorrect_predictions(self.disconnect_frame)
                {
                    telemetry.on_prediction_miss(player, frame);
                }
            }
            self.run_rollback(load_target, confirmed_frame, &mut requests)?;
            self.disconnect_frame = Frame::NULL;
        }

        self.record_confirmed_inputs(confirmed_frame);

        Ok(requests)
    }

    /// Survivor side of N-peer hot-join: takes `ReactivateSlot` directives, progresses the pending
    /// reopen, and applies the coordinator's `JoinCommitted`/`JoinAborted`.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_npeer_survivor(&mut self) {
        // Drain even messages this session will reject, so the endpoints' single slots cannot hold
        // stale ones.
        let mut directives: Vec<(T::Address, crate::network::messages::ReactivateSlot)> =
            Vec::new(); // alloc-bound: at most one buffered directive per remote endpoint (registry-sized).
        let mut committed: Vec<(T::Address, crate::network::messages::JoinCommitted)> = Vec::new(); // alloc-bound: at most one per remote endpoint (registry-sized).
        let mut aborted: Vec<(T::Address, crate::network::messages::JoinAborted)> = Vec::new(); // alloc-bound: at most one per remote endpoint (registry-sized).
        for (addr, endpoint) in self.player_reg.remotes.iter_mut() {
            if let Some(directive) = endpoint.take_received_reactivate_slot() {
                directives.push((addr.clone(), directive));
            }
            if let Some(body) = endpoint.take_received_join_committed() {
                committed.push((addr.clone(), body));
            }
            if let Some(body) = endpoint.take_received_join_aborted() {
                aborted.push((addr.clone(), body));
            }
        }

        for (sender, directive) in directives {
            self.handle_reactivate_directive(&sender, &directive);
        }
        self.progress_pending_reactivation();
        for (sender, body) in committed {
            self.handle_join_committed_directive(&sender, &body);
            self.acknowledge_concluded_lifecycle(&sender, body.handle, body.frame);
        }
        for (sender, body) in aborted {
            self.handle_join_aborted_directive(&sender, &body);
            self.acknowledge_concluded_lifecycle(&sender, body.handle, body.frame);
        }

        // While reopened and pending, re-ack every poll: the coordinator answers with one more
        // outcome resend. The survivor never guesses the outcome. Input progress does not prove a
        // commit, because a live joiner legally feeds the reopened queue before an eventual abort.
        if let Some(pending) = &self.hot_join.pending_reactivation {
            if pending.reopened {
                let handle = pending.handle.as_usize();
                let frame = pending.frame;
                let coordinator = pending.coordinator_addr.clone();
                if let Some(endpoint) = self.player_reg.remotes.get_mut(&coordinator) {
                    endpoint.send_reactivate_slot_ack(handle, frame, false);
                }
            }
        }
    }

    /// Backfills this session's own inputs for the activation window `[F, last_added]` into the
    /// joiner endpoint's send queue. Returns `false` if the window cannot be delivered; nothing is
    /// queued then, and the caller decides what that means for the join (#953).
    ///
    /// Every peer owes the joiner its inputs from `F`, but a survivor advanced up to
    /// `rollback_window` frames past `F` before its joiner channel existed. Those frames were never
    /// queued toward the joiner, so without the backfill it could never confirm past `F`. The
    /// endpoint must be `Running`: [`UdpProtocol::enqueue_replicated_input`] silently does nothing
    /// otherwise. See "Activation-window backfill" in `docs/specs/hot-join-lifecycle.md`.
    #[cfg(feature = "hot-join")]
    #[must_use = "a false result means the joiner cannot receive this session's inputs from F"]
    pub(super) fn backfill_joiner_pending_inputs(
        &mut self,
        joiner_addr: &T::Address,
        activation_frame: Frame,
    ) -> bool {
        match self.plan_joiner_backfill(joiner_addr, activation_frame) {
            Some(plan) => self.apply_joiner_backfill(joiner_addr, plan),
            None => false,
        }
    }

    /// The read-only half of [`Self::backfill_joiner_pending_inputs`], so a survivor can refuse a
    /// reactivation before it mutates the slot. `None` means the window cannot be delivered; every
    /// reason except a vanished endpoint is already reported as a violation.
    #[cfg(feature = "hot-join")]
    pub(super) fn plan_joiner_backfill(
        &self,
        joiner_addr: &T::Address,
        activation_frame: Frame,
    ) -> Option<JoinerBackfill<T::Input>> {
        let locals: Vec<PlayerHandle> = self.player_reg.local_player_handles_iter().collect(); // alloc-bound: at most num_players local handles.
        if locals.is_empty() {
            return Some(JoinerBackfill::Covered);
        }
        // The most recent frame every local queue has recorded. `Frame::NULL` sorts below every
        // real frame, so an empty queue counts as covered: the organic stream will start at F or
        // earlier.
        let mut ceiling: Option<Frame> = None;
        for &local in &locals {
            match self.sync_layer.last_added_frame(local) {
                Ok(frame) => {
                    ceiling = Some(ceiling.map_or(frame, |seen| std::cmp::min(seen, frame)));
                },
                Err(e) => {
                    // Unreachable: `locals` comes from the registry. Report it; a silent skip would
                    // hide the stall this helper prevents.
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::InternalError,
                        "Cannot backfill the activation window toward the joiner at {:?}: last_added_frame failed for registry-derived local handle {}: {}",
                        joiner_addr,
                        local,
                        e
                    );
                    return None;
                },
            }
        }
        let last_added = ceiling.unwrap_or(Frame::NULL);
        if last_added.is_null() || last_added < activation_frame {
            // Not past F yet: the organic stream covers the window on its own.
            return Some(JoinerBackfill::Covered);
        }

        let endpoint = self.player_reg.remotes.get(joiner_addr)?;
        // Enqueueing on a non-Running endpoint is a silent no-op and its capacity reads as
        // unlimited, so a backfill here would look successful and deliver nothing. Only the
        // defensive reopen on an unexpected commit can reach this.
        if !endpoint.is_running() {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Cannot backfill the activation window [{}, {}] toward the joiner at {:?}: its endpoint is not Running (replicated-input enqueue would silently no-op); the joiner will stall below F until the mesh's timeout machinery re-freezes the slot",
                activation_frame,
                last_added,
                joiner_addr
            );
            return None;
        }
        let (oldest_pending, capacity) = (
            endpoint.oldest_pending_input_frame(),
            endpoint.pending_output_capacity_remaining(),
        );
        if !oldest_pending.is_null() && oldest_pending <= activation_frame {
            // The organic stream already covers the window.
            return Some(JoinerBackfill::Covered);
        }
        let needed = usize::try_from(
            last_added
                .as_i32()
                .saturating_sub(activation_frame.as_i32())
                .saturating_add(1),
        )
        .unwrap_or(usize::MAX);
        // Clearing frees the whole limit.
        let capacity = if oldest_pending.is_null() {
            capacity
        } else {
            self.protocol_config.pending_output_limit
        };
        if needed > capacity {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Cannot backfill {} activation-window input frame(s) [{}, {}] toward the joiner at {:?} (capacity {}); the peer could never confirm past F on this link, so a survivor refuses the attempt and a joiner tears down",
                needed,
                activation_frame,
                last_added,
                joiner_addr,
                capacity
            );
            return None;
        }

        // Gather everything before touching the endpoint, so a missing frame cannot leave a
        // half-cleared queue.
        let mut window: Vec<BTreeMap<PlayerHandle, PlayerInput<T::Input>>> = Vec::new(); // alloc-bound: at most rollback_window frames (the pause cap bounds the window), pre-checked against the pending-output capacity above.
        let mut frame = activation_frame;
        while frame <= last_added {
            let mut inputs = BTreeMap::new();
            for &local in &locals {
                match self.sync_layer.confirmed_input(local, frame) {
                    Ok(player_input) => {
                        inputs.insert(local, player_input);
                    },
                    Err(e) => {
                        report_violation!(
                            ViolationSeverity::Warning,
                            ViolationKind::NetworkProtocol,
                            "Cannot backfill the activation window toward the joiner at {:?}: local input for frame {} is unavailable: {}",
                            joiner_addr,
                            frame,
                            e
                        );
                        return None;
                    },
                }
            }
            window.push(inputs);
            frame = safe_frame_add!(frame, 1, "P2PSession::plan_joiner_backfill");
        }
        Some(JoinerBackfill::Queue {
            clear: !oldest_pending.is_null(),
            window,
        })
    }

    /// Queues a planned activation-window backfill onto the joiner's endpoint
    /// and flushes it. Returns `false` only if the endpoint vanished since the
    /// plan, which nothing between a plan and its apply can cause.
    #[cfg(feature = "hot-join")]
    pub(super) fn apply_joiner_backfill(
        &mut self,
        joiner_addr: &T::Address,
        plan: JoinerBackfill<T::Input>,
    ) -> bool {
        let JoinerBackfill::Queue { clear, window } = plan else {
            return true;
        };
        let Some(endpoint) = self.player_reg.remotes.get_mut(joiner_addr) else {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "Cannot queue the planned activation-window backfill toward the joiner at {:?}: its endpoint is gone",
                joiner_addr
            );
            return false;
        };
        if clear {
            // The queue must stay frame-monotonic from F. The joiner acked none of the cleared
            // entries, and the window includes them.
            endpoint.clear_pending_output();
        }
        for inputs in &window {
            endpoint.enqueue_replicated_input(inputs);
        }
        endpoint.flush_pending_output(&self.local_connect_status);
        true
    }

    /// Records that the attempt `(handle, frame)` closed on this survivor, arming the
    /// stale-directive guard; see [`HotJoinState::npeer_closed_attempt_frames`].
    #[cfg(feature = "hot-join")]
    pub(super) fn record_closed_npeer_attempt(&mut self, handle: PlayerHandle, frame: Frame) {
        self.hot_join
            .npeer_closed_attempt_frames
            .entry(handle)
            .and_modify(|closed| *closed = std::cmp::max(*closed, frame))
            .or_insert(frame);
    }

    /// Records a `JoinAborted{handle, frame}` from `sender` that matched nothing pending here
    /// (#1090); see [`HotJoinState::npeer_unmatched_aborts`]. Recording only valid slots and known
    /// remotes bounds the map.
    #[cfg(feature = "hot-join")]
    fn record_unmatched_npeer_abort(&mut self, sender: &T::Address, handle: usize, frame: Frame) {
        let handle = PlayerHandle::new(handle);
        if !handle.is_valid_player_for(self.num_players)
            || !self.player_reg.remotes.contains_key(sender)
        {
            return;
        }
        self.hot_join
            .npeer_unmatched_aborts
            .entry((handle, sender.clone()))
            .and_modify(|aborted| *aborted = std::cmp::max(*aborted, frame))
            .or_insert(frame);
    }

    /// Restores a reopened slot to its captured pre-reopen reserved state, for every path that
    /// closes an attempt as aborted.
    ///
    /// The frozen value comes from the directive-time capture, because the reopened queue may
    /// already hold a leaked joiner input (see [`PendingReactivation::pre_freeze_input`]). The
    /// status epoch advances rather than reverting: a spectator observes the abort as a genuine
    /// `connected -> disconnected` transition. The slot is reserved again so the rearmed joiner
    /// endpoint stays out of the folds.
    #[cfg(feature = "hot-join")]
    pub(super) fn restore_pre_reopen_frozen_state(
        &mut self,
        handle: PlayerHandle,
        frame: Frame,
        pre_freeze_status: ConnectionStatus,
        pre_freeze_input: Option<T::Input>,
    ) {
        if let Err(e) = self
            .sync_layer
            .refreeze_player_with_value(handle, pre_freeze_input)
        {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "Failed to re-freeze N-peer slot {} on attempt close: {}",
                handle,
                e
            );
        }
        self.forget_spectator_reopen(handle, frame);
        if let Some(status) = self.local_connect_status.get_mut(handle.as_usize()) {
            status.last_frame = pre_freeze_status.last_frame;
            Self::arm_status_epoch(status, pre_freeze_status.disconnected);
        } else {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "N-peer slot {} has no connection status entry at the pre-reopen restore",
                handle
            );
        }
        // The attempt introduced a later spectator status era. Keep the canonical membership
        // generation, but release the prior drop certificate's cut-ownership shield so ordinary
        // gossip convergence, and its fail-closed path, can run again.
        self.coordinated_drop.committed.remove(&handle);
        self.hot_join.reserved_slots.insert(handle);
        // Now, not at the next check: a retry's directive can reopen the slot in this same poll,
        // which would hide that the joiner left the fold (#1167).
        self.reset_floor_round_on_prune();

        // Frames at or past F may have been simulated with the joiner's real inputs, which no other
        // survivor will confirm. Recompute them with the restored value.
        self.disconnect_frame = if self.disconnect_frame.is_null() {
            frame
        } else {
            std::cmp::min(self.disconnect_frame, frame)
        };
    }

    /// Returns `true` if this session holds evidence that the reopened attempt `(handle, frame)`
    /// committed, for a survivor that missed the outcome. Either leg suffices:
    ///
    /// 1. **Confirmed history** reached `F`. The bound clamp in
    ///    [`remote_slot_confirmed_bound_with_topology`](Self::remote_slot_confirmed_bound_with_topology)
    ///    normally keeps the confirmed fold below `F` in an aborted world. The spec note lists the
    ///    exceptions, where the coordinator died or pruned this survivor.
    /// 2. **A `{disconnected, >= F}` claim** for the slot: some peer froze it at or past `F`, which
    ///    only a committed era's re-drop can do.
    ///
    /// Received input (the local `last_frame`, or another peer's connected claim `>= F`) is
    /// deliberately **not** evidence. A live joiner legally feeds reopened queues before an abort,
    /// so treating it as a commit would freeze a leaked value no other peer holds. A wrong
    /// "aborted" stalls the mesh or makes the joiner fail closed instead. The soundness argument
    /// and the known residuals are in "Commit evidence for an unheard attempt" in
    /// `docs/specs/hot-join-lifecycle.md`.
    #[cfg(feature = "hot-join")]
    pub(super) fn npeer_attempt_commit_evidence(&self, handle: PlayerHandle, frame: Frame) -> bool {
        if std::cmp::max(
            self.confirmed_frame_fold(),
            self.sync_layer.last_confirmed_frame(),
        ) >= frame
        {
            return true;
        }
        self.player_reg.remotes.values().any(|endpoint| {
            let claim = endpoint.peer_connect_status(handle);
            claim.disconnected && claim.last_frame >= frame
        })
    }

    /// Closes a reopened attempt whose outcome this survivor missed, as `committed` says (see
    /// [`Self::npeer_attempt_commit_evidence`]): a commit leaves the slot live, an abort applies
    /// the pre-reopen restore.
    #[cfg(feature = "hot-join")]
    pub(super) fn close_unheard_reopened_attempt(&mut self, committed: bool) {
        let Some(pending) = self.hot_join.pending_reactivation.take() else {
            return;
        };
        self.record_closed_npeer_attempt(pending.handle, pending.frame);
        if committed {
            self.record_committed_reactivation(pending.handle, pending.frame);
            self.coordinated_drop
                .certified_dropped
                .remove(&pending.handle);
            // A stale disconnected claim may have re-stuck the cached views since the reopen. This
            // close is the commit evidence, so the merge reactivation floor arms here; unarmed, a
            // stale pre-attempt carrier could re-drop the committed slot below F - 1.
            self.reset_reactivated_slot_gossip(
                pending.handle,
                pending.frame,
                &pending.joiner_addr,
                FloorArming::CommitEvidence,
            );
        } else {
            // Connected gossip at or past F is not commit evidence, but it means the attempt may
            // have committed while this survivor was starved of every other signal, and then this
            // restore can stall the mesh. Leave operators a trace.
            if self.player_reg.remotes.values().any(|endpoint| {
                let claim = endpoint.peer_connect_status(pending.handle);
                !claim.disconnected && claim.last_frame >= pending.frame
            }) {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Closing the unheard reopened attempt for slot {} frame {} as ABORTED despite conflicting connected gossip at/past the activation frame: if the attempt actually committed (input-starved survivor), this restore can stall the mesh until the slot is re-served",
                    pending.handle,
                    pending.frame
                );
            }
            self.restore_pre_reopen_frozen_state(
                pending.handle,
                pending.frame,
                pending.pre_freeze_status,
                pending.pre_freeze_input,
            );
            // An unacked stream would grow across the coordinator's retry backoff (#1074).
            self.discard_unacked_joiner_stream(&pending.joiner_addr);
        }
    }

    /// Closes a reopened pending reactivation when its joiner's endpoint dies.
    ///
    /// Otherwise the pending entry would outlive the drop: it exempts the slot from the disconnect
    /// fold and blocks every later directive, so losing the coordinator too would wedge the slot
    /// mesh-wide. The outcome is read from
    /// [`npeer_attempt_commit_evidence`](Self::npeer_attempt_commit_evidence). After a commit, the
    /// caller's ordinary disconnect handling freezes the slot; after an abort, the pre-reopen state
    /// is restored.
    ///
    /// A pre-reopen pending is left alone: the slot is still reserved, the coordinator's timeout
    /// owns the attempt, and any future directive can supersede it. See "Joiner endpoint death
    /// while reopened" in `docs/specs/hot-join-lifecycle.md`.
    #[cfg(feature = "hot-join")]
    pub(super) fn close_reopened_pending_on_joiner_endpoint_death(&mut self, addr: &T::Address) {
        let Some(pending) = &self.hot_join.pending_reactivation else {
            return;
        };
        if !pending.reopened || pending.joiner_addr != *addr {
            return;
        }
        let committed = self.npeer_attempt_commit_evidence(pending.handle, pending.frame);
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::NetworkProtocol,
            "Joiner endpoint at {:?} died while the reopened reactivation for slot {} frame {} was pending; closing the attempt locally as {}",
            addr,
            pending.handle,
            pending.frame,
            if committed { "committed" } else { "aborted" }
        );
        self.close_unheard_reopened_attempt(committed);
    }

    /// Closes a reopened pending reactivation before a user-initiated disconnect or removal of its
    /// joiner. [`halt_and_disconnect`](Self::halt_and_disconnect) and
    /// [`remove_player`](Self::remove_player) call this first.
    ///
    /// Otherwise the kick would freeze the slot at its local receipt, which a leaked joiner input
    /// can have raised to `>= F`. That would mint a `{disconnected, >= F}` claim in an aborted
    /// world, the one claim [`npeer_attempt_commit_evidence`](Self::npeer_attempt_commit_evidence)
    /// relies on never existing there. After an abort the kick then reports the slot already
    /// disconnected; after a commit it proceeds as an ordinary drop.
    #[cfg(feature = "hot-join")]
    pub(super) fn close_reopened_pending_before_user_disconnect(&mut self, addr: &T::Address) {
        let Some(pending) = &self.hot_join.pending_reactivation else {
            return;
        };
        if !pending.reopened || pending.joiner_addr != *addr {
            return;
        }
        let committed = self.npeer_attempt_commit_evidence(pending.handle, pending.frame);
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::NetworkProtocol,
            "User-initiated disconnect/removal targets the joiner at {:?} while the reopened reactivation for slot {} frame {} is pending; closing the attempt locally as {} first",
            addr,
            pending.handle,
            pending.frame,
            if committed { "committed" } else { "aborted" }
        );
        self.close_unheard_reopened_attempt(committed);
    }

    /// Returns `true` if `frame` is past the slot's frozen bound, the confirmed fold, and the
    /// discard high-water, so reopening there cannot rewrite history this session already confirmed
    /// or discarded.
    ///
    /// Checked when a directive is accepted and again at both reopen sites. The coordinator's pause
    /// protects the first check, but the pause also ends at an abort, and a pre-reopen survivor
    /// that misses `JoinAborted` legitimately confirms past `F`. A late reopen would then re-target
    /// discarded state on every advance, a permanent wedge. See "Activation-frame sanity at the
    /// reopen" in `docs/specs/hot-join-lifecycle.md`.
    #[cfg(feature = "hot-join")]
    pub(super) fn npeer_activation_frame_is_sane(&self, frame: Frame, frozen_bound: Frame) -> bool {
        !frame.is_null()
            && frame.as_i32() >= 0
            && frame > frozen_bound
            && frame > self.confirmed_frame_fold()
            && frame > self.sync_layer.last_confirmed_frame()
    }

    /// Validates and applies a `ReactivateSlot{h, F}` directive. Anything suspicious is ignored
    /// with a violation and no state change.
    #[cfg(feature = "hot-join")]
    pub(super) fn handle_reactivate_directive(
        &mut self,
        sender: &T::Address,
        directive: &crate::network::messages::ReactivateSlot,
    ) {
        let handle = PlayerHandle::new(directive.handle);
        let frame = directive.frame;

        if self.hot_join.accept_hot_join {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Ignoring ReactivateSlot for slot {} from {:?}: this session serves hot-joins (coordinator role)",
                handle,
                sender
            );
            return;
        }
        if !handle.is_valid_player_for(self.num_players) {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Ignoring ReactivateSlot for out-of-range slot {} from {:?}",
                handle,
                sender
            );
            return;
        }
        let joiner_addr = match self.player_reg.handles.get(&handle) {
            Some(PlayerType::Remote(addr)) => addr.clone(),
            Some(PlayerType::Local) | Some(PlayerType::Spectator(_)) | None => {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Ignoring ReactivateSlot for non-remote slot {} from {:?}",
                    handle,
                    sender
                );
                return;
            },
        };
        // Only a coordinator may direct a reactivation, never the slot's owner.
        if *sender == joiner_addr {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Ignoring ReactivateSlot for slot {} sent by the slot owner {:?}",
                handle,
                sender
            );
            return;
        }

        if let Some(pending) = &self.hot_join.pending_reactivation {
            let matches = pending.handle == handle
                && pending.frame == frame
                && pending.coordinator_addr == *sender;
            if matches {
                // The ack was lost: re-ack.
                if pending.reopened {
                    let coordinator = pending.coordinator_addr.clone();
                    if let Some(endpoint) = self.player_reg.remotes.get_mut(&coordinator) {
                        endpoint.send_reactivate_slot_ack(handle.as_usize(), frame, false);
                    }
                }
                return;
            }
            // R3 makes one coordinator's activation frames strictly increase, so a newer frame from
            // the same coordinator is a genuine retry, and anything else from it is a stale
            // duplicate, even once it died. A pre-reopen attempt yields to such a retry, or to
            // another sender once its coordinator is gone. Among directives, only such a retry closes
            // a reopened attempt, because it proves the outcome was missed (one join at a time).
            let coordinator_alive = self
                .player_reg
                .remotes
                .get(&pending.coordinator_addr)
                .is_some_and(UdpProtocol::is_running);
            let same_coordinator = pending.coordinator_addr == *sender;
            let newer_same_coordinator = same_coordinator && frame > pending.frame;
            if pending.reopened {
                if !newer_same_coordinator {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::NetworkProtocol,
                        "Ignoring ReactivateSlot for slot {} frame {} from {:?}: reopened attempt for slot {} frame {} from {:?} is still pending",
                        handle,
                        frame,
                        sender,
                        pending.handle,
                        pending.frame,
                        pending.coordinator_addr
                    );
                    return;
                }
                let committed = self.npeer_attempt_commit_evidence(pending.handle, pending.frame);
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "ReactivateSlot for slot {} frame {} from {:?} implies the reopened pending attempt for slot {} frame {} concluded (lifecycle close was missed); closing it locally as {}",
                    handle,
                    frame,
                    sender,
                    pending.handle,
                    pending.frame,
                    if committed { "committed" } else { "aborted" }
                );
                self.close_unheard_reopened_attempt(committed);
                // Fall through: after an implied commit the slot is live, so the frozen gate below
                // rejects the new directive until the mesh's genuine re-drop lands.
            } else if newer_same_coordinator || (!coordinator_alive && !same_coordinator) {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Replacing stale pre-reopen pending reactivation for slot {} frame {} from {:?} with directive for slot {} frame {} from {:?}",
                    pending.handle,
                    pending.frame,
                    pending.coordinator_addr,
                    handle,
                    frame,
                    sender
                );
                self.hot_join.pending_reactivation = None;
            } else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Ignoring ReactivateSlot for slot {} frame {} from {:?}: attempt for slot {} frame {} from {:?} is still pending",
                    handle,
                    frame,
                    sender,
                    pending.handle,
                    pending.frame,
                    pending.coordinator_addr
                );
                return;
            }
        }

        // The sender already aborted this attempt; the directive arrived reordered behind the
        // outcome (#1090). Checked after the pending attempt, so a newer directive still concludes
        // one whose outcome was lost.
        if let Some(&aborted) = self
            .hot_join
            .npeer_unmatched_aborts
            .get(&(handle, sender.clone()))
        {
            if frame <= aborted {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Ignoring ReactivateSlot for slot {} from {:?}: frame {} is at or below the attempt that sender aborted at frame {}",
                    handle,
                    sender,
                    frame,
                    aborted
                );
                return;
            }
        }

        // A delayed duplicate of a concluded attempt. Reopening it would wait for lifecycle
        // messages that no longer exist; every genuine new attempt is strictly newer (R3).
        if let Some(&closed) = self.hot_join.npeer_closed_attempt_frames.get(&handle) {
            if frame <= closed {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Ignoring ReactivateSlot for slot {} from {:?}: frame {} is at or below the closed-attempt high-water {}",
                    handle,
                    sender,
                    frame,
                    closed
                );
                return;
            }
        }

        // Reopening a live slot would corrupt confirmed history.
        let Some(status) = self.local_connect_status.get(handle.as_usize()).copied() else {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "Ignoring ReactivateSlot for slot {}: no connection status entry",
                handle
            );
            return;
        };
        if !status.disconnected || !self.sync_layer.player_is_frozen(handle) {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Ignoring ReactivateSlot for slot {} from {:?}: slot is not frozen/disconnected (disconnected={}, frozen={})",
                handle,
                sender,
                status.disconnected,
                self.sync_layer.player_is_frozen(handle)
            );
            return;
        }
        // An honest coordinator's F clears this by the cap argument. The discard high-water is
        // checked too because `confirmed_frame()` can dip below it while endpoint caches churn.
        if !self.npeer_activation_frame_is_sane(frame, status.last_frame) {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Ignoring ReactivateSlot for slot {} from {:?}: activation frame {} is not past the frozen bound {}, confirmed frame {}, and discard high-water {}",
                handle,
                sender,
                frame,
                status.last_frame,
                self.confirmed_frame_fold(),
                self.sync_layer.last_confirmed_frame()
            );
            return;
        }

        // The attempt assumes one mesh-agreed pre-attempt freeze, but survivors often freeze a
        // dying peer at different frames, and a held pending suspends the re-adjust that converges
        // them. Accepting early would let this survivor confirm receipts no other peer serves. So
        // refuse, without recording anything: the coordinator re-sends every poll and the re-adjust
        // runs in the next `advance_frame`. A claim above the local freeze is that peer's to
        // re-adjust, and a NULL local freeze is already the global minimum. See "Freeze convergence
        // before a directive is accepted" in `docs/specs/hot-join-lifecycle.md`.
        if !status.last_frame.is_null() {
            let mut any_connected_claim = false;
            let mut claim_min: Option<Frame> = None;
            for (addr, endpoint) in &self.player_reg.remotes {
                if !endpoint.is_running() {
                    continue;
                }
                if self.hot_join.endpoint_is_reserved(endpoint) {
                    continue;
                }
                // The joiner reports its own slot connected, which says nothing about the
                // pre-attempt freeze. Counting it would reject every retry once its handshake
                // completes before the directive arrives.
                if addr == &joiner_addr {
                    continue;
                }
                let claim = endpoint.peer_connect_status(handle);
                // A connected claim above the local freeze is stale gossip from a peer that is
                // ahead; it cannot undercut this freeze, and that peer's own directive gate still
                // requires it to be frozen before it reopens. One at or below it (including the
                // NULL default) leaves the freeze unknown.
                if !claim.disconnected && claim.last_frame <= status.last_frame {
                    any_connected_claim = true;
                }
                claim_min = Some(match claim_min {
                    Some(min) => std::cmp::min(min, claim.last_frame),
                    None => claim.last_frame,
                });
            }
            let readjust_owed = claim_min.is_some_and(|min| min < status.last_frame);
            if any_connected_claim || readjust_owed {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Ignoring ReactivateSlot for slot {} from {:?}: the slot's pre-attempt freeze is not yet mesh-converged (a running peer still claims it connected: {}, lowest folded freeze claim {:?} vs local freeze {}); the per-poll directive retransmit self-heals once convergence lands",
                    handle,
                    sender,
                    any_connected_claim,
                    claim_min,
                    status.last_frame
                );
                return;
            }
        }

        // Re-arm only a terminal endpoint: rearming a live one would reset a working handshake.
        match self.player_reg.remotes.get_mut(&joiner_addr) {
            Some(endpoint) => {
                if endpoint.is_synchronized() && !endpoint.is_running() {
                    if let Err(e) = endpoint.rearm_for_rejoin() {
                        report_violation!(
                            ViolationSeverity::Error,
                            ViolationKind::InternalError,
                            "Failed to re-arm joiner endpoint at {:?} for N-peer reactivation of slot {}: {}",
                            joiner_addr,
                            handle,
                            e
                        );
                        return;
                    }
                }
            },
            None => {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::InternalError,
                    "Ignoring ReactivateSlot for slot {}: no remote endpoint at owner address {:?}",
                    handle,
                    joiner_addr
                );
                return;
            },
        }

        // Reserve the slot while the attempt is pending. The joiner endpoint's fresh
        // `{connected, NULL}` cache would otherwise pin the confirmed frame at NULL, and the
        // coordinator's timeout owns a joiner that dies before the reopen.
        self.hot_join.reserved_slots.insert(handle);

        self.hot_join.pending_reactivation = Some(PendingReactivation {
            handle,
            frame,
            coordinator_addr: sender.clone(),
            joiner_addr,
            pre_freeze_status: status,
            pre_freeze_input: self.sync_layer.player_last_confirmed_input(handle),
            reopened: false,
            backfill_refused: false,
        });
    }

    /// Once the joiner endpoint is `Running`, reopens the slot at `F` and acks the coordinator.
    /// Waiting for the channel keeps the survivor from going live on a slot it cannot receive
    /// inputs for.
    #[cfg(feature = "hot-join")]
    pub(super) fn progress_pending_reactivation(&mut self) {
        let Some(pending) = &self.hot_join.pending_reactivation else {
            return;
        };
        if pending.reopened || pending.backfill_refused {
            return;
        }
        let joiner_running = self
            .player_reg
            .remotes
            .get(&pending.joiner_addr)
            .is_some_and(UdpProtocol::is_running);
        if !joiner_running {
            return;
        }

        let handle = pending.handle;
        let frame = pending.frame;
        let coordinator = pending.coordinator_addr.clone();
        let joiner_addr = pending.joiner_addr.clone();
        let frozen_bound = pending.pre_freeze_status.last_frame;

        // An unheard abort lets this survivor confirm past `F` while the attempt is pending; see
        // `npeer_activation_frame_is_sane`. Cancelling is safe: the commit barrier needs this
        // survivor's ack, which it has not sent, so the attempt cannot have committed unless the
        // coordinator pruned this survivor, and then staying frozen is safer than reopening. No
        // closed-attempt frame is recorded, so a live retry can re-validate from this reserved
        // shape.
        if !self.npeer_activation_frame_is_sane(frame, frozen_bound) {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Cancelling the pending N-peer reactivation for slot {} at frame {}: the activation frame is no longer past the frozen bound {}, confirmed frame {}, and discard high-water {} (the attempt's conclusion was never heard); the slot stays frozen/reserved",
                handle,
                frame,
                frozen_bound,
                self.confirmed_frame_fold(),
                self.sync_layer.last_confirmed_frame()
            );
            self.hot_join.pending_reactivation = None;
            return;
        }

        // The ack certifies that the joiner will receive this survivor's inputs from `F`; a missing
        // window would pin the whole mesh while the links stay alive (#953). So plan the backfill
        // before mutating, and refuse if it does not fit: without the ack the serve times out and
        // the joiner may retry. It is queued after the reopen, so the flush carries the reopened
        // status.
        let Some(backfill) = self.plan_joiner_backfill(&joiner_addr, frame) else {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Not acknowledging the N-peer reactivation of slot {} at frame {}: the activation-window backfill toward the joiner at {:?} cannot be queued; the slot stays frozen and reserved until the coordinator's serve concludes",
                handle,
                frame,
                joiner_addr
            );
            if let Some(p) = self.hot_join.pending_reactivation.as_mut() {
                p.backfill_refused = true;
            }
            return;
        };

        if let Err(e) = self.sync_layer.reactivate_player_at_frame(handle, frame) {
            // Unreachable (validated with the directive). The slot stays reserved so the rearmed
            // joiner endpoint stays out of the folds. No closed-attempt frame is recorded: the
            // coordinator's serve is still open and may legitimately retry the same `(h, F)`.
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "Failed to reactivate N-peer slot {} at frame {} on survivor: {}; cancelling the pending reactivation",
                handle,
                frame,
                e
            );
            self.hot_join.pending_reactivation = None;
            return;
        }
        // Nothing gates a survivor's receipts at the reopen, so a late misprediction below F or a
        // lagging spectator flush can still ask for pre-activation frames. They must present as
        // before the reopen; see `SyncLayer::set_reactivation_floor`.
        if let Err(e) = self
            .sync_layer
            .set_reactivation_floor(handle, frame, frozen_bound)
        {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "Failed to arm the reactivation floor for N-peer slot {}: {}",
                handle,
                e
            );
        }
        let seeded_last_frame =
            safe_frame_sub!(frame, 1, "P2PSession::progress_pending_reactivation");
        if !self.reopen_local_connect_status(handle, frame, seeded_last_frame) {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "N-peer slot {} has no connection status entry at survivor reopen",
                handle
            );
        }
        self.hot_join.reserved_slots.remove(&handle);
        // Unlike the paused coordinator, this survivor kept advancing and has typically simulated
        // frames >= F with the frozen value. The reactivation cleared the prediction episode, so
        // without a re-simulation from F the joiner's real inputs would be stored but never
        // compared: a silent desync.
        self.disconnect_frame = if self.disconnect_frame.is_null() {
            frame
        } else {
            std::cmp::min(self.disconnect_frame, frame)
        };
        // SeedOnly: this reopen precedes the commit. A floor armed now would, after an abort,
        // filter the mesh's genuine drop gossip forever and pin this survivor's confirmed frame at
        // F - 1.
        self.reset_reactivated_slot_gossip(handle, frame, &joiner_addr, FloorArming::SeedOnly);

        // Before the ack, which lets the coordinator commit the joiner into needing this stream.
        if !self.apply_joiner_backfill(&joiner_addr, backfill) {
            // Unreachable: nothing since the plan removes the endpoint. Undo the reopen and refuse,
            // rather than ack a window that cannot be delivered.
            let restore = self.hot_join.pending_reactivation.as_mut().map(|p| {
                p.backfill_refused = true;
                (p.pre_freeze_status, p.pre_freeze_input)
            });
            if let Some((pre_freeze_status, pre_freeze_input)) = restore {
                self.restore_pre_reopen_frozen_state(
                    handle,
                    frame,
                    pre_freeze_status,
                    pre_freeze_input,
                );
            }
            return;
        }

        if let Some(p) = self.hot_join.pending_reactivation.as_mut() {
            p.reopened = true;
        }
        if let Some(endpoint) = self.player_reg.remotes.get_mut(&coordinator) {
            endpoint.send_reactivate_slot_ack(handle.as_usize(), frame, false);
        }
    }

    /// Tells a lifecycle message's sender that nothing for `(handle, frame)` is pending here any
    /// more, so it can stop re-sending (#1084). Duplicates are acknowledged too, in case the last
    /// ack was lost. A joiner's copies of its own attempt go unanswered, because the coordinator
    /// awaits survivors only.
    #[cfg(feature = "hot-join")]
    pub(super) fn acknowledge_concluded_lifecycle(
        &mut self,
        sender: &T::Address,
        handle: usize,
        frame: Frame,
    ) {
        if self.is_own_concluded_attempt_straggler(handle, frame) {
            return;
        }
        let still_pending = self
            .hot_join
            .pending_reactivation
            .as_ref()
            .is_some_and(|pending| {
                pending.handle.as_usize() == handle
                    && pending.frame == frame
                    && pending.coordinator_addr == *sender
            });
        if still_pending {
            return;
        }
        if let Some(endpoint) = self.player_reg.remotes.get_mut(sender) {
            endpoint.send_reactivate_slot_ack(handle, frame, true);
        }
    }

    /// Applies a `JoinCommitted{h, F}`: a matching one completes the pending attempt.
    #[cfg(feature = "hot-join")]
    pub(super) fn handle_join_committed_directive(
        &mut self,
        sender: &T::Address,
        body: &crate::network::messages::JoinCommitted,
    ) {
        let Some(pending) = &self.hot_join.pending_reactivation else {
            // Normal: the coordinator re-sends the outcome several times.
            self.metrics.record_hot_join_lifecycle_message_ignored();
            return;
        };
        let matches = pending.handle.as_usize() == body.handle
            && pending.frame == body.frame
            && pending.coordinator_addr == *sender;
        if !matches {
            // A resend for this session's own concluded join is normal during a later attempt, so
            // it is counted rather than reported.
            if self.is_own_concluded_attempt_straggler(body.handle, body.frame) {
                self.metrics.record_hot_join_lifecycle_message_ignored();
                return;
            }
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Ignoring stale JoinCommitted for slot {} frame {} from {:?} (pending attempt: slot {} frame {} from {:?})",
                body.handle,
                body.frame,
                sender,
                pending.handle,
                pending.frame,
                pending.coordinator_addr
            );
            return;
        }
        let pending_handle = pending.handle;
        let pending_frame = pending.frame;
        let pending_joiner_addr = pending.joiner_addr.clone();
        if !pending.reopened {
            // The commit barrier requires our ack, so the coordinator or the channel misbehaved.
            // Reopen anyway: staying frozen while the mesh commits the slot live would diverge
            // confirmed history, and reopening at worst stalls. Stall over desync.
            let handle = pending.handle;
            let frame = pending.frame;
            let frozen_bound = pending.pre_freeze_status.last_frame;
            // Unless F is no longer past this session's confirmed history: a reopen there would
            // wedge the session permanently. The only honest way here is a coordinator that pruned
            // this survivor mid-serve, where the histories already diverged and staying frozen is
            // safer. No closed-attempt frame is recorded; stale duplicates fail the sanity check
            // again.
            if !self.npeer_activation_frame_is_sane(frame, frozen_bound) {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "JoinCommitted for slot {} frame {} from {:?} arrived before this survivor reopened/acked AND the activation frame is no longer past the frozen bound {}, confirmed frame {}, and discard high-water {}; cancelling the pending reactivation fail-closed (the slot stays frozen/reserved)",
                    body.handle,
                    body.frame,
                    sender,
                    frozen_bound,
                    self.confirmed_frame_fold(),
                    self.sync_layer.last_confirmed_frame()
                );
                self.hot_join.pending_reactivation = None;
                return;
            }
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "JoinCommitted for slot {} frame {} from {:?} arrived before this survivor reopened/acked; reopening defensively",
                body.handle,
                body.frame,
                sender
            );
            if let Err(e) = self.sync_layer.reactivate_player_at_frame(handle, frame) {
                // Unreachable (handle validated). Stays reserved, with no closed-attempt frame, as
                // in `progress_pending_reactivation`.
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Failed to defensively reactivate N-peer slot {} at frame {}: {}",
                    handle,
                    frame,
                    e
                );
                self.hot_join.pending_reactivation = None;
                return;
            }
            if let Err(e) = self
                .sync_layer
                .set_reactivation_floor(handle, frame, frozen_bound)
            {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Failed to arm the reactivation floor for N-peer slot {}: {}",
                    handle,
                    e
                );
            }
            let seeded_last_frame = safe_frame_sub!(
                frame,
                1,
                "P2PSession::handle_join_committed_directive reopen"
            );
            if !self.reopen_local_connect_status(handle, frame, seeded_last_frame) {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "N-peer slot {} has no connection status entry at defensive reopen",
                    handle
                );
            }
            self.hot_join.reserved_slots.remove(&handle);
            // As in `progress_pending_reactivation`: frames >= F may hold frozen speculation.
            self.disconnect_frame = if self.disconnect_frame.is_null() {
                frame
            } else {
                std::cmp::min(self.disconnect_frame, frame)
            };
            // The joiner still needs this session's inputs from F. A failed backfill is reported by
            // the helper; refusing the commit now would only add a second divergence.
            let _window_covered = self.backfill_joiner_pending_inputs(&pending_joiner_addr, frame);
        }
        // Stale disconnected gossip may have re-stuck the cached views since the reopen. The
        // receipt is this survivor's commit evidence, so the floor arms here.
        let handle = pending_handle;
        let frame = pending_frame;
        self.record_committed_reactivation(handle, frame);
        self.coordinated_drop.certified_dropped.remove(&handle);
        self.reset_reactivated_slot_gossip(
            handle,
            frame,
            &pending_joiner_addr,
            FloorArming::CommitEvidence,
        );
        self.hot_join.pending_reactivation = None;
        self.record_closed_npeer_attempt(handle, frame);
    }

    /// Applies a `JoinAborted{h, F}`: a matching one cancels the pending attempt and restores the
    /// frozen state if the slot was already reopened.
    #[cfg(feature = "hot-join")]
    pub(super) fn handle_join_aborted_directive(
        &mut self,
        sender: &T::Address,
        body: &crate::network::messages::JoinAborted,
    ) {
        let Some(pending) = &self.hot_join.pending_reactivation else {
            self.metrics.record_hot_join_lifecycle_message_ignored();
            if !self.is_own_concluded_attempt_straggler(body.handle, body.frame) {
                self.record_unmatched_npeer_abort(sender, body.handle, body.frame);
            }
            return;
        };
        let matches = pending.handle.as_usize() == body.handle
            && pending.frame == body.frame
            && pending.coordinator_addr == *sender;
        if !matches {
            // See the same arm in `handle_join_committed_directive`.
            if self.is_own_concluded_attempt_straggler(body.handle, body.frame) {
                self.metrics.record_hot_join_lifecycle_message_ignored();
                return;
            }
            let pending_handle = pending.handle;
            let pending_frame = pending.frame;
            let pending_coordinator = pending.coordinator_addr.clone();
            let pending_reopened = pending.reopened;
            self.record_unmatched_npeer_abort(sender, body.handle, body.frame);
            if pending_coordinator == *sender && body.frame > pending_frame {
                // The coordinator aborted a strictly later attempt, so it concluded the pending one
                // and its outcome was lost (one serve at a time, R3). Conclude it now rather than
                // wait for the next directive (#1108). A higher commit needs no such arm: it
                // requires this survivor's ack of the later attempt, which would have replaced this
                // one.
                if pending_reopened {
                    let committed =
                        self.npeer_attempt_commit_evidence(pending_handle, pending_frame);
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::NetworkProtocol,
                        "JoinAborted for slot {} frame {} from {:?} implies the reopened pending attempt for slot {} frame {} concluded (its outcome was missed); closing it locally as {}",
                        body.handle,
                        body.frame,
                        sender,
                        pending_handle,
                        pending_frame,
                        if committed { "committed" } else { "aborted" }
                    );
                    self.close_unheard_reopened_attempt(committed);
                } else {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::NetworkProtocol,
                        "JoinAborted for slot {} frame {} from {:?} implies the pre-reopen pending attempt for slot {} frame {} concluded; dropping it",
                        body.handle,
                        body.frame,
                        sender,
                        pending_handle,
                        pending_frame
                    );
                    // Never acked, so it aborted. Record it: the abort names another slot or frame,
                    // so its own record does not cover the dropped attempt's stale directive.
                    self.hot_join.pending_reactivation = None;
                    self.record_closed_npeer_attempt(pending_handle, pending_frame);
                }
                return;
            }
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Ignoring stale JoinAborted for slot {} frame {} from {:?} (pending attempt: slot {} frame {} from {:?})",
                body.handle,
                body.frame,
                sender,
                pending_handle,
                pending_frame,
                pending_coordinator
            );
            return;
        }

        let handle = pending.handle;
        let frame = pending.frame;
        let pre_freeze_status = pending.pre_freeze_status;
        let pre_freeze_input = pending.pre_freeze_input;
        let reopened = pending.reopened;
        let joiner_addr = pending.joiner_addr.clone();
        self.hot_join.pending_reactivation = None;
        self.record_closed_npeer_attempt(handle, frame);

        if !reopened {
            // Only the rearm and the reservation happened. Keep both, ready for the joiner's retry.
            return;
        }

        self.restore_pre_reopen_frozen_state(handle, frame, pre_freeze_status, pre_freeze_input);
        // The aborted joiner acked none of the stream the reopen started, and it retries from the
        // same session. Kept, that stream grew one frame per advance across the retry backoff,
        // overflowed `pending_output_limit`, and stranded the joiner (#1074). An acknowledged
        // stream is kept.
        self.discard_unacked_joiner_stream(&joiner_addr);
    }

    /// Discards the input stream to an aborted attempt's joiner if it acked none of it. The
    /// endpoint then withholds inputs until the retry's reopen backfills from its own activation
    /// frame (#1057, #1074).
    #[cfg(feature = "hot-join")]
    fn discard_unacked_joiner_stream(&mut self, joiner_addr: &T::Address) {
        if let Some(endpoint) = self.player_reg.remotes.get_mut(joiner_addr) {
            if endpoint.last_acked_input_frame().is_null() {
                endpoint.clear_pending_output();
            }
        }
    }

    /// Joiner side of hot-join: requests a snapshot, applies it once, acks it, and goes `Running`.
    /// It re-sends the ack for a bounded number of polls so a lost ack does not wedge the host's
    /// serve; a duplicate snapshot is only re-acked, never re-applied.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_hot_join_joiner(&mut self) {
        let Some(joiner) = self.hot_join.joiner.as_ref() else {
            return;
        };
        // A join that fails closed before its apply can never finish. Go dark, or the survivors
        // that reopened the slot wait forever for a joiner that still answers them (#1238).
        if joiner.applied_frame.is_none() && self.halt_confirmed_ceiling.is_some() {
            self.leave_unfinished_join();
            return;
        }
        if joiner.npeer {
            self.poll_hot_join_joiner_npeer();
            return;
        }
        // A halted or torn-down session must never go Running on a late snapshot; only a rebuild recovers it.
        if joiner.torn_down || self.halt_confirmed_ceiling.is_some() {
            return;
        }
        let host_addr = joiner.host_addr.clone();
        let local_handle = joiner.local_handle;
        let applied_frame = joiner.applied_frame;

        // Re-sent every poll to tolerate loss.
        if self.state == SessionState::HotJoining {
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&host_addr) {
                if endpoint.is_running() {
                    endpoint.send_join_request(local_handle.as_usize());
                }
            }
        }

        let snapshot = self
            .player_reg
            .remotes
            .get_mut(&host_addr)
            .and_then(UdpProtocol::take_received_snapshot);

        // Already applied. This is the only ack re-send site, so a poll never acks twice. A
        // duplicate snapshot proves the host has not seen the ack and re-arms the budget; host
        // inputs for frames >= F prove it has.
        if let Some(frame) = applied_frame {
            if snapshot.is_some() {
                let ack_resends = self.hot_join.ack_resends;
                if let Some(joiner) = self.hot_join.joiner.as_mut() {
                    joiner.ack_resends_remaining = ack_resends;
                }
            }
            let host_progressed = self.confirmed_frame_fold() >= frame;
            let mut stop = host_progressed;
            if let Some(joiner) = self.hot_join.joiner.as_mut() {
                if joiner.ack_resends_remaining == 0 {
                    stop = true;
                } else {
                    joiner.ack_resends_remaining -= 1;
                }
            }
            if !stop {
                if let Some(endpoint) = self.player_reg.remotes.get_mut(&host_addr) {
                    endpoint.send_state_snapshot_ack(frame);
                }
            }
            return;
        }

        let Some(snapshot) = snapshot else {
            return;
        };

        // Bridge inputs and statuses mark the N-peer serve shape, whose frame is `S`, not `F`.
        // Applying it here would be off by one frame. A correct 2-peer host never sends them.
        if !snapshot.bridge_inputs.is_empty() || !snapshot.bridge_statuses.is_empty() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "2-peer hot-join snapshot at frame {} unexpectedly carries {} bridge-input byte(s) and {} per-slot status(es) (the N-peer serve shape); rejecting it fail-closed",
                snapshot.frame,
                snapshot.bridge_inputs.len(),
                snapshot.bridge_statuses.len()
            );
            return;
        }

        if !Self::certified_dropped_list_is_valid(&snapshot.certified_dropped, self.num_players) {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "2-peer hot-join snapshot at frame {} carries a malformed certified-dropped handle list ({:?} for {} players); rejecting it fail-closed",
                snapshot.frame,
                snapshot.certified_dropped,
                self.num_players
            );
            return;
        }
        let activation_frame = snapshot.frame;
        let load = match crate::sessions::hot_join::apply_snapshot(
            &mut self.sync_layer,
            &snapshot,
            self.num_players,
        ) {
            Ok(load) => load,
            Err(e) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "Failed to apply hot-join snapshot at frame {}: {}",
                    activation_frame,
                    e
                );
                return;
            },
        };

        // Adopt the host's basis so post-join checksum reports describe the same history for every
        // frame, including rewrite floors above the snapshot frame.
        let basis = snapshot.checksum_basis;
        if !basis.is_valid() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Hot-join snapshot at frame {} carries a non-canonical checksum basis; rejecting it fail-closed",
                snapshot.frame
            );
            return;
        }
        if !basis.slots_are_valid_for(self.num_players) {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Hot-join snapshot at frame {} carries a checksum basis naming a slot outside {} players; rejecting it fail-closed",
                snapshot.frame,
                self.num_players
            );
            return;
        }
        self.checksum_basis.adopt(&basis);

        self.coordinated_drop.certified_dropped = snapshot
            .certified_dropped
            .iter()
            .map(|raw| PlayerHandle::new(usize::from(*raw)))
            .collect();
        if let Some(local_handle) = self
            .hot_join
            .joiner
            .as_ref()
            .map(|joiner| joiner.local_handle)
        {
            self.coordinated_drop
                .certified_dropped
                .remove(&local_handle);
            self.checksum_basis.release(local_handle, snapshot.frame);
        }

        // An Input the host sent before its commit can start past F and arrive first; the endpoint
        // holds it back until the stream from F arrives (#1045). Only the host endpoint resumes,
        // because a 2-peer joiner has no other remote.
        if let Some(endpoint) = self.player_reg.remotes.get_mut(&host_addr) {
            endpoint.resume_input_processing_from(activation_frame);
            endpoint.send_state_snapshot_ack(activation_frame);
        }

        let baseline = safe_frame_sub!(
            activation_frame,
            1,
            "P2PSession::poll_hot_join_joiner baseline"
        );
        for status in &mut self.local_connect_status {
            Self::arm_status_epoch(status, false);
            status.last_frame = baseline;
        }

        // Checksums are compared by exact frame number, and the host sends only at multiples of
        // `interval`. The joiner must land on that grid, or desync detection is silently off after
        // a join. See "Checksum grid after a join" in `docs/specs/hot-join-lifecycle.md`.
        self.reroot_checksum_grid_for_hot_join(activation_frame);

        // This layer holds nothing below the loaded frame. Left at 0, the cursor would make every
        // later `advance_frame` fail with `NoConfirmedInput` when this joiner has its own
        // spectators.
        self.next_spectator_frame = activation_frame;

        // The user must restore the received state before any AdvanceFrame, so the load is the only
        // request of the next `advance_frame`.
        let ack_resends = self.hot_join.ack_resends;
        if let Some(joiner) = self.hot_join.joiner.as_mut() {
            joiner.pending_requests.push(load);
            joiner.applied_frame = Some(activation_frame);
            joiner.ack_resends_remaining = ack_resends;
        }
        self.state = SessionState::Running;
        self.record_hot_join_activation();
    }

    /// Re-roots the joiner's checksum sends onto the host's interval grid. `activation_frame` is
    /// the frame the joiner is real from (`F`). The first send lands on the first multiple of
    /// `interval` at or past `F`, and never on frame 0, which the host does not send.
    #[cfg(feature = "hot-join")]
    pub(super) fn reroot_checksum_grid_for_hot_join(&mut self, activation_frame: Frame) {
        if let DesyncDetection::On { interval } = self.desync_detection {
            if interval >= 1 {
                let f = activation_frame.as_i32().max(0);
                let iv = checksum_interval_frame_delta(interval).max(1);
                // Ceil division by hand: `i32::div_ceil` is unstable. All terms are non-negative.
                let next_boundary = f
                    .saturating_add(iv)
                    .saturating_sub(1)
                    .saturating_div(iv)
                    .saturating_mul(iv);
                let first_send = next_boundary.max(iv);
                self.last_sent_checksum_frame = Frame::new(first_send.saturating_sub(iv));
            }
        }
    }

    /// One poll of the N-peer joiner. It buffers a valid snapshot without applying it, acks it
    /// every poll until the outcome arrives, applies it only on the matching `JoinCommitted`, and
    /// discards it on the matching `JoinAborted`. Buffering is monotone in the snapshot frame, and
    /// a closed attempt's snapshot is never buffered again.
    ///
    /// The per-poll re-ack is what recovers a lost outcome: the coordinator answers each one with
    /// one more resend. Losing the coordinator while buffered discards the attempt, because no
    /// outcome can arrive. After the apply, this session is an ordinary survivor for later
    /// attempts, so the lifecycle messages are left to
    /// [`poll_npeer_survivor`](Self::poll_npeer_survivor). See "N-peer joiner lifecycle" in
    /// `docs/specs/hot-join-lifecycle.md`.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_hot_join_joiner_npeer(&mut self) {
        let Some(joiner) = self.hot_join.joiner.as_ref() else {
            return;
        };
        // Terminal: a late straggler must not half-resurrect a session whose teardown the app has
        // observed; see [`JoinerState::torn_down`].
        if joiner.torn_down {
            return;
        }
        // A halted session must never go Running on a late snapshot; only a rebuild recovers it.
        if self.halt_confirmed_ceiling.is_some() {
            return;
        }
        let host_addr = joiner.host_addr.clone();
        let local_handle = joiner.local_handle;
        let applied_frame = joiner.applied_frame;

        // The own attempt is concluded, so this session is an ordinary survivor for every later
        // attempt. Leave the lifecycle slots to `poll_npeer_survivor`: draining them here would eat
        // a later attempt's outcome, a desync for an abort and a permanent wait for a commit. The
        // snapshot slot is still drained, because a snapshot can only serve this session's own
        // slot, which is live. No ack is re-sent; the commit proves the coordinator consumed it.
        if applied_frame.is_some() {
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&host_addr) {
                let _ = endpoint.take_received_snapshot();
            }
            self.poll_npeer_joiner_late_backfill();
            return;
        }

        // Drain before `poll_npeer_survivor`, which would otherwise consume this joiner's own
        // lifecycle messages.
        let (snapshot, committed, aborted) = match self.player_reg.remotes.get_mut(&host_addr) {
            Some(endpoint) => (
                endpoint.take_received_snapshot(),
                endpoint.take_received_join_committed(),
                endpoint.take_received_join_aborted(),
            ),
            None => (None, None, None),
        };

        let buffered_frame = self
            .hot_join
            .joiner
            .as_ref()
            .and_then(|joiner| joiner.buffered.as_ref())
            .map(|buffered| buffered.snapshot.frame);

        // A dead coordinator can never deliver the outcome, so waiting would wedge the joiner. Dead
        // means a terminal state or a vanished endpoint; one still synchronizing is not dead.
        if let Some(buffered) = buffered_frame {
            let coordinator_dead = self
                .player_reg
                .remotes
                .get(&host_addr)
                .is_none_or(|endpoint| endpoint.is_synchronized() && !endpoint.is_running());
            if coordinator_dead {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Discarding the buffered N-peer hot-join snapshot at frame {}: the coordinator endpoint died while awaiting the join lifecycle (the app observes the endpoint's Disconnected event and may retry with a fresh session)",
                    buffered
                );
                if let Some(joiner) = self.hot_join.joiner.as_mut() {
                    joiner.buffered = None;
                }
                // In-flight retransmits of its snapshot must not re-buffer it.
                self.record_closed_joiner_attempt(buffered);
                return;
            }
        }

        // While buffered, requesting stops: the attempt is in its commit barrier.
        if self.state == SessionState::HotJoining && buffered_frame.is_none() {
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&host_addr) {
                if endpoint.is_running() {
                    endpoint.send_join_request(local_handle.as_usize());
                }
            }
        }

        // R3 makes snapshot frames strictly increase across attempts, so a newer frame supersedes
        // the buffer and an older one is a stale retransmit. A same-frame duplicate changes
        // nothing: the coordinator never recaptures at the same S.
        match (buffered_frame, snapshot) {
            (None, Some(snapshot)) => self.buffer_npeer_snapshot(snapshot),
            (Some(buffered), Some(snapshot)) if snapshot.frame > buffered => {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Superseding the buffered N-peer hot-join attempt at frame {} with the strictly newer snapshot at frame {} (R3 orders attempts; the buffered one was aborted coordinator-side)",
                    buffered,
                    snapshot.frame
                );
                // If the newer snapshot fails validation, the attempt already acked stays buffered.
                self.buffer_npeer_snapshot(snapshot);
            },
            (Some(buffered), Some(snapshot)) if snapshot.frame < buffered => {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Ignoring N-peer hot-join snapshot at frame {} while the attempt at frame {} is buffered (a stale retransmit of an older serve)",
                    snapshot.frame,
                    buffered
                );
            },
            (Some(_), Some(_)) | (_, None) => {},
        }

        if let Some(aborted) = aborted {
            self.handle_npeer_joiner_aborted(&aborted);
        }
        if let Some(committed) = committed {
            self.handle_npeer_joiner_committed(&committed);
        }
        if self.expire_commit_grace() {
            return;
        }

        // Re-ack while buffered, for at most the serve timeout. On exhaustion, tear down for good
        // instead of retrying: the unheard outcome may be the commit. Then the slot is no longer
        // reserved, a new JoinRequest would be ignored, and this joiner's polling would keep a
        // stalled mesh alive.
        let still_buffered = self
            .hot_join
            .joiner
            .as_mut()
            .filter(|joiner| joiner.applied_frame.is_none())
            .and_then(|joiner| joiner.buffered.as_mut())
            .map(|buffered| {
                buffered.polls_buffered = buffered.polls_buffered.saturating_add(1);
                (buffered.snapshot.frame, buffered.polls_buffered)
            });
        if let Some((frame, polls_buffered)) = still_buffered {
            if polls_buffered >= self.hot_join.serve_timeout_polls {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "N-peer hot-join buffered attempt at snapshot frame {} timed out after {} polls without a lifecycle close; tearing the joiner down (buffer discarded, attempt tombstoned, endpoints disconnected) — rejoin with a fresh session",
                    frame,
                    polls_buffered
                );
                if let Some(joiner) = self.hot_join.joiner.as_mut() {
                    joiner.buffered = None;
                }
                // Stale retransmits of its snapshot must never re-buffer it.
                self.record_closed_joiner_attempt(frame);
                self.teardown_joiner_terminal();
                return;
            }
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&host_addr) {
                endpoint.send_state_snapshot_ack(frame);
            }
        }
    }

    /// Validates and buffers a received N-peer snapshot, without applying it. A rejected snapshot
    /// is never acked and leaves an existing buffer untouched. Everything the apply would
    /// refuse about the snapshot itself is checked here or by the wire decoder, because once this
    /// joiner acks, the mesh may commit (#1162).
    #[cfg(feature = "hot-join")]
    pub(super) fn buffer_npeer_snapshot(&mut self, snapshot: StateSnapshot) {
        if snapshot.num_players != self.num_players {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Rejecting N-peer hot-join snapshot at frame {}: it was produced for {} players, this session has {}",
                snapshot.frame,
                snapshot.num_players,
                self.num_players
            );
            return;
        }
        if snapshot.frame.as_i32() < 0 {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Rejecting N-peer hot-join snapshot with negative frame {}",
                snapshot.frame
            );
            return;
        }
        let closed = self
            .hot_join
            .joiner
            .as_ref()
            .map_or(Frame::NULL, |joiner| joiner.closed_attempt_snapshot_frame);
        if !closed.is_null() && snapshot.frame <= closed {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Rejecting N-peer hot-join snapshot at frame {}: this joiner already closed an attempt at snapshot frame {} (a stale in-flight retransmit; a genuine new attempt's frame is strictly higher under R3)",
                snapshot.frame,
                closed
            );
            return;
        }
        if snapshot.bridge_inputs.is_empty() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Rejecting N-peer hot-join snapshot at frame {} without bridge inputs (the 2-peer serve shape): the joiner cannot invent the bridge-frame inputs",
                snapshot.frame
            );
            return;
        }
        let bridge_inputs = match crate::sessions::hot_join::decode_bridge_inputs::<T>(
            &snapshot.bridge_inputs,
            self.num_players,
        ) {
            Ok(inputs) => inputs,
            Err(e) => {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Rejecting N-peer hot-join snapshot at frame {}: bridge inputs failed to decode: {}",
                    snapshot.frame,
                    e
                );
                return;
            },
        };
        if !Self::certified_dropped_list_is_valid(&snapshot.certified_dropped, self.num_players) {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Rejecting N-peer hot-join snapshot at frame {}: malformed certified-dropped handle list ({:?} for {} players)",
                snapshot.frame,
                snapshot.certified_dropped,
                self.num_players
            );
            return;
        }
        if snapshot.bridge_statuses.len() != self.num_players {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Rejecting N-peer hot-join snapshot at frame {}: it carries {} per-slot statuses for {} players",
                snapshot.frame,
                snapshot.bridge_statuses.len(),
                self.num_players
            );
            return;
        }
        let local_handle = self
            .hot_join
            .joiner
            .as_ref()
            .map(|joiner| joiner.local_handle);
        // An honest coordinator captures while the served slot is still frozen, and a slot frozen
        // above S has ring history the bridge cannot carry.
        let own_carried_connected = local_handle.is_some_and(|handle| {
            snapshot
                .bridge_statuses
                .get(handle.as_usize())
                .is_none_or(|status| !status.disconnected)
        });
        if own_carried_connected {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Rejecting N-peer hot-join snapshot at frame {}: the joining slot is carried CONNECTED (an honest coordinator captures while the served slot is still frozen)",
                snapshot.frame
            );
            return;
        }
        if snapshot
            .bridge_statuses
            .iter()
            .any(|status| status.disconnected && status.last_frame > snapshot.frame)
        {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Rejecting N-peer hot-join snapshot at frame {}: a slot is carried frozen above the snapshot frame ({:?}); its post-snapshot ring history cannot be bridged",
                snapshot.frame,
                snapshot.bridge_statuses
            );
            return;
        }
        // The wire decoder already refused a non-canonical basis.
        if !snapshot
            .checksum_basis
            .slots_are_valid_for(self.num_players)
        {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Rejecting N-peer hot-join snapshot at frame {}: its checksum basis names a slot outside {} players",
                snapshot.frame,
                self.num_players
            );
            return;
        }
        // The decoded value is discarded rather than cached: caching would add a `Config::State` to
        // the buffer and could diverge from the bytes the apply decodes.
        if let Err(e) = crate::sessions::hot_join::deserialize_state::<T>(&snapshot.state_bytes) {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Rejecting N-peer hot-join snapshot at frame {}: state bytes failed to deserialize ({}); rejecting before the ack so the mesh never commits an unappliable snapshot",
                snapshot.frame,
                e
            );
            return;
        }
        let activation_frame =
            safe_frame_add!(snapshot.frame, 1, "P2PSession::buffer_npeer_snapshot");
        if let Some(joiner) = self.hot_join.joiner.as_mut() {
            joiner.buffered = Some(BufferedNPeerSnapshot {
                snapshot,
                bridge_inputs,
                activation_frame,
                // A superseding snapshot starts a fresh timeout budget.
                polls_buffered: 0,
            });
        }
    }

    /// Records that the joiner closed the attempt at `snapshot_frame`, so its stale retransmits are
    /// rejected; see [`JoinerState::closed_attempt_snapshot_frame`].
    #[cfg(feature = "hot-join")]
    pub(super) fn record_closed_joiner_attempt(&mut self, snapshot_frame: Frame) {
        if let Some(joiner) = self.hot_join.joiner.as_mut() {
            joiner.closed_attempt_snapshot_frame =
                std::cmp::max(joiner.closed_attempt_snapshot_frame, snapshot_frame);
        }
    }

    /// Ends a join that has applied no snapshot when its host, at `addr`, says goodbye. Returns
    /// `true` if that settled the event.
    ///
    /// A joiner that holds a buffered attempt does not end here; see
    /// [`Self::await_commit_without_host`].
    #[cfg(feature = "hot-join")]
    pub(super) fn end_join_on_host_goodbye(&mut self, addr: &T::Address) -> bool {
        let Some(joiner) = self.hot_join.joiner.as_ref() else {
            return false;
        };
        if joiner.applied_frame.is_some() || joiner.buffered.is_some() || joiner.host_addr != *addr
        {
            return false;
        }
        self.teardown_joiner_terminal();
        true
    }

    /// Starts the wait for a commit when the coordinator, at `addr`, left or timed out while an
    /// attempt was buffered. The ordinary path queues the coordinator's removal meanwhile.
    ///
    /// The attempt was acked, so the coordinator may have committed it just before it died, and
    /// then the survivors need this joiner's vote to remove the coordinator. The proof is a late
    /// `JoinCommitted`, or a survivor's removal that names this joiner as a voter
    /// ([`Self::join_on_survivor_evidence`]). Without either,
    /// [`Self::expire_commit_grace`] ends the join.
    #[cfg(feature = "hot-join")]
    pub(super) fn await_commit_without_host(&mut self, addr: &T::Address) {
        if self.disconnect_behavior != DisconnectBehavior::ContinueWithout {
            return;
        }
        let now = self.coordinated_drop_now();
        if let Some(joiner) = self.hot_join.joiner.as_mut() {
            if joiner.applied_frame.is_none()
                && joiner.buffered.is_some()
                && joiner.host_addr == *addr
            {
                joiner.commit_wait_started.get_or_insert(now);
            }
        }
    }

    /// Whether this joiner waits for proof of a commit; see [`Self::await_commit_without_host`].
    #[cfg(feature = "hot-join")]
    pub(super) fn join_awaits_commit_without_host(&self) -> bool {
        self.hot_join.joiner.as_ref().is_some_and(|joiner| {
            joiner.applied_frame.is_none() && joiner.commit_wait_started.is_some()
        })
    }

    /// Applies the buffered snapshot when the `prepare` of survivor `source` proves that the join
    /// committed although this joiner never heard so (#1238).
    ///
    /// A survivor counts a joining slot as a voter only once it knows the commit
    /// ([`Self::coordinated_drop_membership_epoch`]), and only the attempt this joiner acked last,
    /// the buffered one, can have committed. Only a removal of the coordinator is read: while the
    /// coordinator lives, its own message settles the join.
    #[cfg(feature = "hot-join")]
    pub(super) fn join_on_survivor_evidence(
        &mut self,
        prepare: &crate::network::messages::DropPrepare,
        source: u16,
    ) {
        let Some(joiner) = self.hot_join.joiner.as_ref() else {
            return;
        };
        if joiner.torn_down
            || joiner.applied_frame.is_some()
            || joiner.buffered.is_none()
            || self.halt_confirmed_ceiling.is_some()
        {
            return;
        }
        let removes_host = prepare.targets.iter().any(|target| {
            self.coordinated_drop_handle_is_join_coordinator(PlayerHandle::new(usize::from(
                target.handle,
            )))
        });
        if removes_host
            && prepare.participants.contains(&source)
            && self.prepare_fits_buffered_snapshot(prepare)
        {
            self.apply_buffered_npeer_snapshot();
        }
    }

    /// Whether this joiner would admit `prepare` once it applied the buffered snapshot. Checked
    /// first, because an apply cannot be undone: a stale or malformed prepare proves nothing.
    ///
    /// The checks are those of [`Self::coordinated_drop_validate_prepare`], but the voters and the
    /// generations are the ones that [`Self::apply_buffered_npeer_snapshot`] would install.
    #[cfg(feature = "hot-join")]
    fn prepare_fits_buffered_snapshot(
        &self,
        prepare: &crate::network::messages::DropPrepare,
    ) -> bool {
        let Some(joiner) = self.hot_join.joiner.as_ref() else {
            return false;
        };
        let Some(buffered) = joiner.buffered.as_ref() else {
            return false;
        };
        let Ok(local) = u16::try_from(joiner.local_handle.as_usize()) else {
            return false;
        };
        let snapshot = &buffered.snapshot;
        let is_target = |handle: u16| prepare.targets.iter().any(|target| target.handle == handle);
        let mut voters = vec![local]; // alloc-bound: at most one entry per configured player slot.
        for endpoint in self.player_reg.remotes.values() {
            let handles = endpoint.handle_slice();
            let raw = || {
                handles
                    .iter()
                    .filter_map(|handle| u16::try_from(handle.as_usize()).ok())
            };
            if endpoint_carries_a_live_slot(handles, &snapshot.bridge_statuses)
                && !raw().any(|handle| snapshot.certified_dropped.contains(&handle))
            {
                voters.extend(raw().min().filter(|handle| !is_target(*handle)));
            }
        }
        voters.sort_unstable();
        // A live slot may be one generation ahead at the sender, as in
        // `coordinated_drop_target_generation_acceptable`.
        let generation_fits = |handle: u16, generation: u16| {
            snapshot
                .bridge_statuses
                .get(usize::from(handle))
                .is_some_and(|carried| {
                    let expected = carried.epoch.wrapping_add(u16::from(handle == local));
                    (handle == local || !carried.disconnected)
                        && (generation == expected || generation == expected.wrapping_add(1))
                })
        };
        self.coordinated_drop_prepare_is_canonical(prepare)
            && self.coordinated_drop_targets_are_one_endpoint(&prepare.targets)
            && prepare.participants == voters
            && generation_fits(
                prepare.operation.coordinator,
                prepare.operation.coordinator_generation,
            )
            && prepare
                .targets
                .iter()
                .all(|target| generation_fits(target.handle, target.generation))
    }

    /// Ends a join that can no longer finish and tells every peer, so that the survivors close the
    /// slot at once instead of after another disconnect timeout.
    #[cfg(feature = "hot-join")]
    fn leave_unfinished_join(&mut self) {
        if self
            .hot_join
            .joiner
            .as_ref()
            .is_some_and(|joiner| !joiner.torn_down)
        {
            for endpoint in self.player_reg.remotes.values_mut() {
                endpoint.queue_goodbye(0);
            }
        }
        self.teardown_joiner_terminal();
    }

    /// Tears the joiner down once the coordinator is gone and its commit can no longer be expected:
    /// the attempt was aborted, or the wait since [`JoinerState::commit_wait_started`] is over. Returns `true` if it
    /// did.
    #[cfg(feature = "hot-join")]
    fn expire_commit_grace(&mut self) -> bool {
        let now = self.coordinated_drop_now();
        let Some(joiner) = self.hot_join.joiner.as_mut() else {
            return false;
        };
        let Some(started) = joiner.commit_wait_started else {
            return false;
        };
        if joiner.applied_frame.is_some() {
            return false;
        }
        if joiner.buffered.is_some()
            && now.saturating_duration_since(started) < NPEER_JOIN_COMMIT_GRACE
        {
            return false;
        }
        joiner.buffered = None;
        self.enter_fail_closed_disconnect_state_at(self.confirmed_frame_fold());
        self.leave_unfinished_join();
        true
    }

    /// Terminally tears down this joiner session, 2-peer or N-peer; see [`JoinerState::torn_down`].
    ///
    /// Disconnecting every endpoint is the step that recovers the mesh: survivors can only time out
    /// a silent peer, and their drop handling is what makes the slot joinable again. The
    /// `Disconnected` event is the same signal the app gets when the coordinator dies, so one
    /// recovery covers both: rebuild the session and rejoin. Idempotent.
    #[cfg(feature = "hot-join")]
    pub(super) fn teardown_joiner_terminal(&mut self) {
        let Some(joiner) = self.hot_join.joiner.as_mut() else {
            return;
        };
        if joiner.torn_down {
            return;
        }
        joiner.torn_down = true;
        let host_addr = joiner.host_addr.clone();
        for endpoint in self.player_reg.remotes.values_mut() {
            endpoint.disconnect_remote();
        }
        for endpoint in self.player_reg.spectators.values_mut() {
            endpoint.disconnect_remote();
        }
        // The latch above limits the teardown to one event. The app can still see a second
        // `Disconnected` for the coordinator if its endpoint died on its own first; apps should
        // treat a repeat as the same cue.
        self.enqueue_event(FortressEvent::Disconnected { addr: host_addr });

        // A queued removal can never start in a session that must be rebuilt.
        self.coordinated_drop.queued.clear();
        self.coordinated_drop.queued_automatic.clear();
    }

    /// Hands the joiner's own inputs `[F, last_added]` to every endpoint that reaches `Running`
    /// only after the apply; see [`JoinerState::pending_backfill`]. Dead endpoints belong to the
    /// disconnect machinery.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_npeer_joiner_late_backfill(&mut self) {
        let Some(joiner) = self.hot_join.joiner.as_ref() else {
            return;
        };
        if joiner.pending_backfill.is_empty() {
            return;
        }
        let activation_frame = joiner.applied_frame.map_or(Frame::NULL, |applied| {
            safe_frame_add!(applied, 1, "P2PSession::poll_npeer_joiner_late_backfill")
        });
        if activation_frame.is_null() {
            return;
        }
        let pending: Vec<T::Address> = joiner.pending_backfill.iter().cloned().collect(); // alloc-bound: at most the registry's remote-endpoint count.
        for addr in pending {
            enum LateSync {
                StillSynchronizing,
                Running,
                Gone,
            }
            let state = match self.player_reg.remotes.get(&addr) {
                None => LateSync::Gone,
                Some(endpoint) if endpoint.is_running() => LateSync::Running,
                Some(endpoint) if endpoint.is_synchronized() => LateSync::Gone, // terminal
                Some(_) => LateSync::StillSynchronizing,
            };
            match state {
                LateSync::StillSynchronizing => {},
                LateSync::Running => {
                    if !self.backfill_joiner_pending_inputs(&addr, activation_frame) {
                        // This survivor can never receive the joiner's inputs from `F`, so the
                        // whole mesh would stop confirming while the links stay alive (#953). Leave
                        // the mesh. Halt first so `advance_frame` stops; going dark then lets every
                        // survivor time this joiner out.
                        report_violation!(
                            ViolationSeverity::Warning,
                            ViolationKind::NetworkProtocol,
                            "N-peer joiner cannot backfill its activation window from frame {} to the survivor at {:?}; tearing down so the mesh drops this joiner",
                            activation_frame,
                            addr
                        );
                        self.enter_fail_closed_disconnect_state_at(self.confirmed_frame_fold());
                        self.teardown_joiner_terminal();
                        return;
                    }
                    if let Some(joiner) = self.hot_join.joiner.as_mut() {
                        joiner.pending_backfill.remove(&addr);
                    }
                },
                LateSync::Gone => {
                    if let Some(joiner) = self.hot_join.joiner.as_mut() {
                        joiner.pending_backfill.remove(&addr);
                    }
                },
            }
        }
    }

    /// Joiner-side `JoinAborted{handle, F}`: a matching one discards the buffered snapshot and
    /// closes the attempt, so its in-flight retransmits are rejected. Nothing user-visible was
    /// loaded, so the joiner retries in the same session.
    #[cfg(feature = "hot-join")]
    pub(super) fn handle_npeer_joiner_aborted(
        &mut self,
        body: &crate::network::messages::JoinAborted,
    ) {
        let Some(joiner) = self.hot_join.joiner.as_ref() else {
            return;
        };
        let local_handle = joiner.local_handle;
        let Some(buffered) = joiner.buffered.as_ref() else {
            // The abort outran the snapshot. Close the attempt (its snapshot frame is F - 1) so the
            // late snapshot is rejected; R3 keeps every genuine new attempt strictly higher.
            if body.handle == local_handle.as_usize() && body.frame.as_i32() >= 0 {
                let closed_snapshot_frame = safe_frame_sub!(
                    body.frame,
                    1,
                    "P2PSession::handle_npeer_joiner_aborted tombstone"
                );
                self.record_closed_joiner_attempt(closed_snapshot_frame);
            } else {
                self.metrics.record_hot_join_lifecycle_message_ignored();
            }
            return;
        };
        if body.handle != local_handle.as_usize() || body.frame != buffered.activation_frame {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Ignoring stale JoinAborted for slot {} frame {} (buffered attempt: slot {} frame {})",
                body.handle,
                body.frame,
                local_handle,
                buffered.activation_frame
            );
            return;
        }
        let closed_snapshot_frame = buffered.snapshot.frame;
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::NetworkProtocol,
            "N-peer hot-join attempt for slot {} at frame {} aborted by the coordinator; discarding the buffered snapshot and retrying from scratch",
            body.handle,
            body.frame
        );
        if let Some(joiner) = self.hot_join.joiner.as_mut() {
            joiner.buffered = None;
        }
        self.record_closed_joiner_attempt(closed_snapshot_frame);
        // Still HotJoining: `JoinRequest` resumes next poll.
    }

    /// Joiner-side `JoinCommitted{handle, F}`: a matching one applies the buffered snapshot, and
    /// nothing else does. A commit with no buffer is ignored: there is nothing to apply.
    #[cfg(feature = "hot-join")]
    pub(super) fn handle_npeer_joiner_committed(
        &mut self,
        body: &crate::network::messages::JoinCommitted,
    ) {
        let Some(joiner) = self.hot_join.joiner.as_ref() else {
            return;
        };
        if joiner.applied_frame.is_some() {
            return;
        }
        let Some(buffered) = joiner.buffered.as_ref() else {
            self.metrics.record_hot_join_lifecycle_message_ignored();
            return;
        };
        if body.handle != joiner.local_handle.as_usize() || body.frame != buffered.activation_frame
        {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Ignoring stale JoinCommitted for slot {} frame {} (buffered attempt: slot {} frame {})",
                body.handle,
                body.frame,
                joiner.local_handle,
                buffered.activation_frame
            );
            return;
        }
        self.apply_buffered_npeer_snapshot();
    }

    /// Applies the buffered N-peer snapshot: seeks to `S`, runs the one-frame bridge to state@`F`,
    /// and goes `Running` with `[LoadGameState(S), AdvanceFrame(bridge)]` queued.
    ///
    /// Input was deferred on every endpoint so the joiner could not ack, and a sender trim, a frame
    /// it still needs. Now `F` is known, and every peer's stream covers `[F, ..]` (survivors
    /// through [`backfill_joiner_pending_inputs`](Self::backfill_joiner_pending_inputs)), so all
    /// endpoints resume. See "Resuming every endpoint at the apply" in
    /// `docs/specs/hot-join-lifecycle.md`.
    #[cfg(feature = "hot-join")]
    pub(super) fn apply_buffered_npeer_snapshot(&mut self) {
        let Some(joiner) = self.hot_join.joiner.as_mut() else {
            return;
        };
        let local_handle = joiner.local_handle;
        let Some(buffered) = joiner.buffered.take() else {
            return;
        };
        let snapshot_frame = buffered.snapshot.frame;
        let activation_frame = buffered.activation_frame;

        let (load, bridge) = match crate::sessions::hot_join::apply_npeer_snapshot(
            &mut self.sync_layer,
            &buffered.snapshot,
            &buffered.bridge_inputs,
            self.num_players,
            local_handle,
        ) {
            Ok(pair) => pair,
            Err(e) => {
                // The snapshot was validated before the ack, so the local sync layer could not be
                // reset or seeded. The coordinator has committed and the
                // mesh waits for this slot, so staying HotJoining would stall it past any timeout
                // (#953). Go quiet instead.
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Failed to apply the buffered N-peer hot-join snapshot at frame {}: {}",
                    snapshot_frame,
                    e
                );
                self.teardown_joiner_terminal();
                return;
            },
        };

        // As in the 2-peer apply, before any post-join checksum is collected.
        let basis = buffered.snapshot.checksum_basis.clone();
        if !basis.is_valid() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "N-peer hot-join snapshot at frame {} carries a non-canonical checksum basis; rejecting it fail-closed",
                buffered.snapshot.frame
            );
            self.teardown_joiner_terminal();
            return;
        }
        if !basis.slots_are_valid_for(self.num_players) {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "N-peer hot-join snapshot at frame {} carries a checksum basis naming a slot outside {} players; rejecting it fail-closed",
                buffered.snapshot.frame,
                self.num_players
            );
            self.teardown_joiner_terminal();
            return;
        }
        self.checksum_basis.adopt(&basis);
        if let Some(local_handle) = self
            .hot_join
            .joiner
            .as_ref()
            .map(|joiner| joiner.local_handle)
        {
            // The joining slot is live from its activation frame; its pre-activation freeze term
            // must not gate post-join comparisons.
            self.checksum_basis
                .release(local_handle, buffered.activation_frame);
        }

        // Endpoints still handshaking cannot take the joiner's own inputs from F yet; each gets the
        // late backfill once it is Running.
        let mut pending_backfill = std::collections::BTreeSet::new();
        // A live survivor's stream must reach this joiner from F, so an Input that starts later is
        // held back (#1045, #1051).
        //
        // An endpoint whose slots are all carried dead is reserved, as a survivor does for an
        // accepted reactivation (#1049). Otherwise the slot's next occupant can handshake first,
        // and its default `{connected, NULL}` status mines the slot's freeze below this joiner's
        // baseline and tears it down. Closing the endpoint would strand an occupant already bound
        // to it. It gets no late backfill: the occupant's reopen backfills from its own activation
        // frame. See "Endpoints whose slots are all carried dead" in
        // `docs/specs/hot-join-lifecycle.md`.
        let mut carried_dead_handles = Vec::new(); // alloc-bound: at most num_players handles across the registry.
        for (addr, endpoint) in self.player_reg.remotes.iter_mut() {
            if endpoint_carries_a_live_slot(
                endpoint.handle_slice(),
                &buffered.snapshot.bridge_statuses,
            ) {
                endpoint.resume_input_processing_from(buffered.activation_frame);
                // `is_synchronized` covers `Running`, so this is every unfinished handshake
                // (#1061).
                if !endpoint.is_synchronized() {
                    pending_backfill.insert(addr.clone());
                }
            } else {
                endpoint.set_defer_input_processing(false);
                carried_dead_handles.extend(endpoint.handle_slice().iter().copied());
            }
        }
        for handle in carried_dead_handles {
            if handle.is_valid_player_for(self.num_players) {
                self.hot_join.reserved_slots.insert(handle);
            }
        }
        // An occupant that already runs on such an endpoint leaves the fold here (#1167).
        self.reset_floor_round_on_prune();

        // Stamp from the carried statuses. A carried-dead slot stays dead: stamping it live would
        // resurrect it in this joiner's gossip. A live slot is claimed through at most S, which the
        // snapshot and bridge cover. This is the only place the joiner raises its own claim before
        // its first real input.
        let local_idx = local_handle.as_usize();
        for (idx, status) in self.local_connect_status.iter_mut().enumerate() {
            let carried = buffered.snapshot.bridge_statuses.get(idx);
            match carried {
                Some(carried) if idx == local_idx => {
                    *status = ConnectionStatus {
                        disconnected: false,
                        last_frame: snapshot_frame,
                        epoch: carried.epoch.wrapping_add(1),
                    };
                },
                Some(carried) if carried.disconnected => {
                    *status = *carried;
                },
                Some(carried) => {
                    *status = ConnectionStatus {
                        disconnected: false,
                        last_frame: std::cmp::min(carried.last_frame, snapshot_frame),
                        epoch: carried.epoch,
                    };
                },
                None => {
                    // Unreachable by construction: the count was validated at buffer time.
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::InternalError,
                        "N-peer hot-join apply: no carried status for slot {} (statuses were validated at buffer time)",
                        idx
                    );
                    Self::arm_status_epoch(status, false);
                    status.last_frame = snapshot_frame;
                },
            }
        }
        // A live peer this joiner has not heard from yet still has the default `{connected, NULL}`
        // view of every slot. Next to another peer's claim that a slot is dead, that reads as a
        // freeze at `NULL`, below this joiner's baseline, and tears it down (#1169). A seed confirms
        // nothing the loaded snapshot does not hold: live slots are claimed through at most `S`, and
        // a peer's real, lower freeze still wins the merge. See "Joiner endpoint cache bootstrap" in
        // `docs/specs/hot-join-lifecycle.md`.
        for endpoint in self.player_reg.remotes.values_mut() {
            if !endpoint_carries_a_live_slot(
                endpoint.handle_slice(),
                &buffered.snapshot.bridge_statuses,
            ) {
                continue;
            }
            for (idx, status) in self.local_connect_status.iter().enumerate() {
                endpoint
                    .seed_peer_connect_status_for_joiner_bootstrap(PlayerHandle::new(idx), *status);
            }
        }
        // The mesh played `S` with the joining slot still frozen, so spectators get `S` under the
        // carried drop.
        if let (Some(carried), Some(live)) = (
            buffered.snapshot.bridge_statuses.get(local_idx),
            self.local_connect_status.get(local_idx),
        ) {
            let (carried, live) = (*carried, *live);
            self.record_spectator_reopen(local_handle, activation_frame, carried, live);
        }
        // A joiner must derive the same participant set as the survivors. Locally observed
        // disconnects are not authoritative membership.
        self.coordinated_drop.certified_dropped = buffered
            .snapshot
            .certified_dropped
            .iter()
            .map(|raw| PlayerHandle::new(usize::from(*raw)))
            .collect();
        for (idx, carried) in buffered.snapshot.bridge_statuses.iter().enumerate() {
            let generation = if idx == local_idx {
                carried.epoch.wrapping_add(1)
            } else if carried.disconnected {
                carried.epoch.wrapping_sub(1)
            } else {
                carried.epoch
            };
            self.coordinated_drop
                .membership_generations
                .insert(PlayerHandle::new(idx), generation);
        }

        self.reroot_checksum_grid_for_hot_join(activation_frame);

        // `S`, not `F`: the inputs at `S` are what advance state@`S` to state@`F`, so a spectator
        // anchored at the snapshot needs them. As in the 2-peer apply, a cursor left at 0 would
        // wedge a joiner that has its own spectators.
        self.next_spectator_frame = snapshot_frame;

        // No ack re-arm: the commit proves the coordinator consumed it.
        if let Some(joiner) = self.hot_join.joiner.as_mut() {
            joiner.pending_requests.push(load);
            joiner.pending_requests.push(bridge);
            joiner.applied_frame = Some(snapshot_frame);
            joiner.ack_resends_remaining = 0;
            joiner.pending_backfill = pending_backfill;
        }
        self.state = SessionState::Running;
        self.record_hot_join_activation();
        self.coordinated_drop
            .certified_dropped
            .remove(&local_handle);
    }
}

/// Whether an endpoint carrying `handles` streams to an N-peer joiner from its activation frame
/// (#1045). One live slot is enough, even beside a dead one (#1051): nobody can join a slot that
/// shares its address (#1186), so that dead slot never needs a later floor. An
/// endpoint with only dead slots gets no floor, because a later joiner streams from its own, later
/// activation frame.
#[cfg(feature = "hot-join")]
pub(super) fn endpoint_carries_a_live_slot(
    handles: &[PlayerHandle],
    carried: &[ConnectionStatus],
) -> bool {
    handles.iter().any(|handle| {
        carried
            .get(handle.as_usize())
            .is_some_and(|status| !status.disconnected)
    })
}
