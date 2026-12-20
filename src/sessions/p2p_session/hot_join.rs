//! Hot-join and N-peer orchestration for [`P2PSession`].
//!
//! Extracted from `p2p_session.rs` as a behavior-preserving module split
//! (#593). This module owns the host serve path, joiner request/apply path,
//! reactivation lifecycle, and N-peer snapshot orchestration. It is an
//! inherent-method module, so the public API does not change.

use super::*;

impl<T: Config> P2PSession<T> {
    /// Drives hot-join orchestration once per [`poll_remote_clients`](P2PSession::poll_remote_clients) call:
    /// the host side serves snapshots for reserved slots, and the joiner side
    /// requests + applies a snapshot. Called after endpoint message handling and
    /// before the outgoing packet flush so any queued hot-join message is sent in
    /// the same poll.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_hot_join(&mut self) {
        // A host whose only remaining unsynchronized endpoints are reserved slots
        // will never receive an `Event::Synchronized` to trigger the transition,
        // so drive it here. `check_initial_sync` skips reserved-unjoined endpoints
        // and early-returns unless we are Synchronizing, so this is a cheap no-op
        // once Running. Done whenever reserved slots exist, independent of the
        // serve flag, so a misconfigured host (reserved slot but serving disabled)
        // still reaches Running solo rather than hanging in Synchronizing.
        if !self.hot_join.reserved_slots.is_empty() {
            self.check_initial_sync();
        }
        if self.hot_join.accept_hot_join {
            self.poll_hot_join_host();
        }
        if self.hot_join.joiner.is_some() {
            self.poll_hot_join_joiner();
        }
        // N-peer survivor drain (chunk N3): runs for EVERY hot-join-feature
        // session, not gated on `accept_hot_join` — survivors are plain P2P
        // sessions that never opted into serving. The handler itself rejects
        // directives on a serving coordinator (it owns its slots' lifecycle),
        // and drains are cheap no-ops on sessions that never receive N-peer
        // traffic (2-peer hosts/joiners, the coordinator itself).
        self.poll_npeer_survivor();
        // Hot-join orchestration can open/commit/abort serves and mutate connect
        // status outside the ordinary event pass. Drop the poll cache only when
        // this session actually carries hot-join state: an ordinary P2P session
        // built with the feature compiled in must keep the single-fold reuse,
        // otherwise every hot-join-enabled build pays a second full mesh fold
        // per frame even though it never joins or serves.
        if self.hot_join.carries_orchestration_state() {
            self.confirmed_frame_cache = None;
        }
    }

    /// Aborts an in-flight hot-join serve for `handle`, performing **all**
    /// teardown in one place so every abort path stays symmetric.
    ///
    /// Removing the serve from [`HotJoinState::joining`] is not enough: the
    /// joiner endpoint's `pending_output` has been accumulating the host's inputs
    /// since the pause began (the abandoned joiner never acked them, and a paused
    /// host never trims them). Left behind, those stale inputs make the next
    /// `send_encoded_input` see a full queue and raise an internal disconnect event on
    /// *every* subsequent frame. Clearing them also leaves the endpoint able to
    /// serve a fresh join cleanly (in-session retry). The joiner never needs these
    /// pre-snapshot inputs — a retry loads a snapshot.
    ///
    /// The slot is **kept** in `reserved_slots` (it stays frozen/disconnected), so
    /// the host resumes solo and a still-alive (or returning) joiner can re-open a
    /// serve. This is the *abort* teardown only; the successful-join path
    /// ([`poll_hot_join_host`](Self::poll_hot_join_host) Phase 3) deliberately does
    /// **not** clear `pending_output` (the joiner needs those frames `>= F`).
    ///
    /// The endpoint keeps deferring `Input` after the abort (#953). The joiner
    /// may already have applied the snapshot and be running, because it applies
    /// before the host sees its ack. A joiner that never applied sends no input,
    /// so any input that arrives while the slot stays reserved proves a split:
    /// [`fail_closed_on_abandoned_joiners`](Self::fail_closed_on_abandoned_joiners)
    /// then sends the joiner a Goodbye and re-arms the endpoint, instead of
    /// letting the joiner simulate its own input while the host simulates the
    /// frozen one.
    ///
    /// Returns `true` if a serve was actually open for `handle`.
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

    /// Fails closed on every reserved slot, with no serve open, whose joiner
    /// sent input (#953).
    ///
    /// Only a joiner that applied a snapshot sends input, and only 2-peer
    /// serves defer a reserved slot's input, so such input means the host
    /// aborted a serve whose snapshot the joiner applied anyway: the joiner
    /// runs on the host's grid with its real input while the host keeps the
    /// slot frozen. Neither side can reconcile that. Runs before Phase 1, so a
    /// late `JoinRequest` from that joiner cannot open a serve for it.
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

    /// Ends one split 2-peer join (#953): the joiner at `addr` runs on a
    /// snapshot from frame `applied` whose serve the host never committed, as
    /// its input or ack showed.
    ///
    /// The joiner gets a Goodbye now, so it reports `Disconnected` instead of
    /// running a slot the host keeps frozen. The endpoint is then re-armed
    /// (a fresh connection ID, synchronizing) and the retry backoff cleared,
    /// as when a reserved slot's peer dies, so a rebuilt joiner session can
    /// join the slot again. The slot stays reserved and frozen throughout.
    ///
    /// `clear_retry` clears the slot's serve-retry backoff, as for a joiner
    /// that died. A failure that every retry will repeat keeps it instead.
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
        if let Some(endpoint) = self.player_reg.remotes.get_mut(addr) {
            endpoint.send_goodbye_now(&mut self.socket, 0);
            if let Err(e) = endpoint.rearm_for_rejoin() {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Failed to re-arm reserved-slot endpoint at {:?} after a split join; the slot stays reserved but cannot serve a fresh session until re-armed: {}",
                    addr,
                    e
                );
            }
        }
    }

    /// Host side of hot-join: an **ack-gated, pause-based** join transaction.
    ///
    /// Each call performs four phases (in order). While any serve is open
    /// ([`HotJoinState::joining`] is non-empty) the solo host is paused by
    /// [`advance_frame`](Self::advance_frame), which bounds the whole handshake
    /// and keeps every cached serve frame in the prediction window.
    ///
    /// 1. **Open new serves.** Drain each endpoint's pending join request; for a
    ///    reserved slot not already serving, capture the snapshot ONCE at
    ///    `F = last_saved_frame`, cache it in [`JoinServe`], send it, and emit
    ///    [`FortressEvent::JoinRequested`] once. The slot stays FROZEN +
    ///    `disconnected = true` (it is **not** reactivated here).
    /// 2. **Re-send (reliable retransmit).** For every open serve, re-send the
    ///    cached snapshot and bump `polls_since_serve`. Fixes snapshot loss.
    /// 3. **Ack-gated reactivate.** Drain each serving endpoint's snapshot ack;
    ///    when it matches the cached `F`, NOW reactivate the slot, mark it
    ///    connected with `last_frame = F - 1`, drop it from both `joining` and
    ///    `reserved_slots`, and emit [`FortressEvent::PeerJoined`].
    /// 4. **Timeout.** A serve open longer than the configured serve timeout
    ///    (default [`DEFAULT_HOT_JOIN_SERVE_TIMEOUT_POLLS`])
    ///    is aborted: removed from `joining` but KEPT in `reserved_slots` (slot
    ///    stays frozen/disconnected, host resumes solo, joiner may retry).
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_hot_join_host(&mut self) {
        // Phase 1: drain pending join requests (addr, requested handle). Draining
        // releases the per-endpoint borrow so we can touch the sync layer below.
        self.fail_closed_on_abandoned_joiners();
        let mut join_requests: Vec<(T::Address, usize)> = Vec::new();
        for endpoint in self.player_reg.remotes.values_mut() {
            let Some(requested) = endpoint.take_pending_join_request() else {
                continue;
            };
            // Authorization: only the endpoint that OWNS the requested handle may
            // solicit its snapshot. `requested` is peer-controlled, so without this
            // any connected endpoint could request another endpoint's reserved
            // slot and be served its snapshot (and have the wrong address paired to
            // that slot on reactivation). `handles()` is the immutable build-time
            // binding established by `add_reserved_player(addr, handle)`, so the
            // owning endpoint's `handles()` contains the reserved handle and no
            // other endpoint's does. (The reserved-and-unjoined check below is a
            // separate gate; this one is ownership.)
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

        for (addr, requested) in join_requests {
            let handle = PlayerHandle::new(requested);
            // Only serve a slot that is genuinely reserved-and-unjoined.
            if !self.hot_join.reserved_slots.contains(&handle) {
                // A request for a non-reserved handle is ignored (it may be a
                // duplicate after the slot was already filled, or a bogus request).
                continue;
            }
            // Already serving this handle: ignore the duplicate request. The
            // re-send phase below drives retransmission; we must NOT re-capture
            // (the cached snapshot frame must stay stable while paused).
            if self.hot_join.joining.contains_key(&handle) {
                continue;
            }
            // Already serving this handle on the N-peer arm: ignore the
            // duplicate request (the N-peer serve loop drives retransmission).
            if self
                .hot_join
                .npeer
                .as_ref()
                .is_some_and(|serve| serve.handle == handle)
            {
                continue;
            }

            // Arm selection (N2): the N-peer arm is taken by every 3+-machine
            // mesh, even when no survivor is currently reachable. The joiner's
            // role is derived from its own registered remote machines, so a
            // 3+-slot joiner always expects the N-peer snapshot shape (bridge
            // inputs + statuses). Falling back to the 2-peer rewrite when the
            // last survivor dropped would make that joiner reject every
            // snapshot as "the 2-peer serve shape". A 2-machine mesh has one
            // remote endpoint and keeps the 2-peer flow byte-identically.
            let npeer_mesh = self.player_reg.remotes.len() > 1;
            let survivors = self.npeer_survivor_addrs(&addr);
            if npeer_mesh {
                self.try_open_npeer_serve(addr, handle, survivors);
                continue;
            }
            // One join at a time, mesh-wide: while an N-peer serve is open, no
            // 2-peer serve may open either. Unreachable for a 2-machine mesh
            // (an N-peer serve requires a survivor, and a 2-machine mesh has
            // none), so the 2-peer path is byte-identical; this only protects
            // the mixed case where every survivor died mid-serve and another
            // reserved handle's request races the open N-peer serve.
            if self.hot_join.npeer.is_some() {
                self.metrics.record_hot_join_serve_deferral();
                continue;
            }

            // Activation frame F = last_saved_frame (current_frame - 1). Because
            // the host pauses for the entire serve, F stays in-window.
            let activation_frame = self.sync_layer.last_saved_frame();
            if activation_frame.is_null() {
                // Nothing saved yet; the joiner will re-send. Skip this poll.
                self.metrics.record_hot_join_serve_deferral();
                continue;
            }
            // Never activate at or below the departed player's last frame (#1037).
            // After a graceful drop the slot is reserved again, and the host has
            // already confirmed, streamed and recorded that player's inputs
            // through it. Under sparse saving the last saved frame can trail
            // there; the joiner re-sends, and the host saves past it within
            // `max_prediction` frames. A never-occupied slot's frame is NULL.
            if self
                .local_connect_status
                .get(handle.as_usize())
                .is_some_and(|status| activation_frame <= status.last_frame)
            {
                self.metrics.record_hot_join_serve_deferral();
                continue;
            }
            // Never activate at or below a frame the replay already holds
            // (#1046). The replay records below the last saved frame, but an
            // advance that fails after recording, without a rollback, drops
            // its save and returns `last_saved_frame` to an earlier value
            // (#933) while the replay keeps those frames. The retry saves again
            // past them; until then the joiner re-sends. A session that never
            // recorded keeps the frame NULL, so this never defers there; after
            // `take_replay` it stays at the last exported frame, which is final
            // too. Both save modes reach this: EveryFrame drops the current
            // frame's save the same way.
            if activation_frame <= self.last_recorded_frame {
                self.metrics.record_hot_join_serve_deferral();
                continue;
            }
            // Defensive clamp: never serve a frame more than max_prediction
            // behind current_frame (outside the rollback window).
            let behind = self.sync_layer.current_frame() - activation_frame;
            if behind < 0 || behind > self.max_prediction as i32 {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::FrameSync,
                    "Skipping hot-join serve: activation frame {} is {} frames behind current {} (max_prediction {})",
                    activation_frame,
                    behind,
                    self.sync_layer.current_frame(),
                    self.max_prediction
                );
                continue;
            }

            // Serve-retry backoff: after a timed-out attempt, the host must make
            // bounded forward progress before another serve for this handle may
            // pause it again. Checked after the activation frame exists but before
            // capturing the (potentially large) snapshot.
            if !self.hot_join.serve_retry_allows(handle, activation_frame) {
                self.metrics.record_hot_join_serve_deferral();
                continue;
            }

            if !self.checksum_basis.is_representable() {
                // More simultaneously frozen slots than the bounded basis can
                // name: refuse the serve instead of sending a snapshot whose
                // tokens the joiner could never keep canonical.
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
                    // No valid saved state at F; the joiner re-sends next poll.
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

            // The joiner endpoint must still exist to receive the snapshot that
            // Phase 2 sends below this same poll.
            if !self.player_reg.remotes.contains_key(&addr) {
                continue;
            }
            // The joiner applies the snapshot before the host consumes its
            // snapshot ack. Under loss/jitter, a real Input(F) can overtake
            // that ack. Defer Input processing until Phase 3 reactivates the
            // session-level slot; otherwise the protocol consumes and acks F
            // while `local_connect_status` is still disconnected, and the
            // session then rejects F+1 forever as a sequence gap.
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&addr) {
                endpoint.set_defer_input_processing(true);
            }
            // Cache the serve. The actual send is Phase 2's job — it is the SOLE
            // snapshot-send site, so the serve we open here is transmitted exactly
            // once this poll (Phase 2 runs immediately below) and once per poll
            // thereafter. Sending here too would double the first poll's traffic
            // and desync the `polls_since_serve`/timeout accounting. The slot is
            // NOT reactivated yet: it stays frozen/disconnected until the ack
            // arrives (Phase 3). `handle` stays in `reserved_slots` AND is added to
            // `joining`, which pauses the host until the join resolves.
            self.hot_join.joining.insert(
                handle,
                JoinServe {
                    addr: addr.clone(),
                    frame: activation_frame,
                    snapshot,
                    polls_since_serve: 0,
                },
            );
            // Frames below `F` are final: every later serve activates at or past
            // it. Spectators and the replay were held below the activation frame
            // a serve could pick (`below_two_peer_activation`, #1037), and the
            // commit blanks the slot's history below `F`, so flush them now while
            // the frozen branch can still serve them.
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

        // Phase 2: the SOLE snapshot-send site (reliable retransmit). Send the
        // cached snapshot for every open serve — including one just opened in
        // Phase 1 — exactly once, and advance its poll counter. Because this is the
        // only place a snapshot is sent, each open serve emits exactly one snapshot
        // per poll, so `polls_since_serve` counts sends 1:1 and the Phase-4 timeout
        // accounting is exact. The host is paused, so the cached frame and state
        // are stable — we deliberately do NOT re-capture.
        for serve in self.hot_join.joining.values_mut() {
            serve.polls_since_serve = serve.polls_since_serve.saturating_add(1);
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&serve.addr) {
                endpoint.send_state_snapshot(serve.snapshot.clone());
            }
        }

        // Phase 3: ack-gated reactivation. Collect (handle, acked_frame) for every
        // serving endpoint that produced a snapshot ack this poll. Draining the
        // ack releases the endpoint borrow before we mutate the sync layer.
        //
        // A joiner input whose stream starts at the activation frame is the
        // same evidence as the ack (#953): the joiner sends input only once it
        // has applied, and its unacked stream begins at `F`. Input travels the
        // same link as the ack and is sent every frame, so a join whose acks
        // are lost still commits instead of timing out after the joiner runs.
        //
        // An ack for another frame, or input that starts anywhere else, proves
        // the joiner runs on a snapshot from an earlier, aborted serve: a
        // joiner applies at most once, and a late `JoinRequest` reopened this
        // serve. It cannot succeed, so it aborts and fails closed now rather
        // than pausing the host until the timeout.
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
            // Only an ack or input stream for the cached activation frame
            // commits. Because the host is paused, that frame is still
            // in-window.
            let activation_frame = serve.frame;
            let addr = serve.addr.clone();

            // The commit hands the joiner this host's inputs from `F`. A host
            // with input delay `d` has recorded `[F, F + d]` already, and a
            // `pending_output_limit` that cannot hold that window would leave
            // the joiner unable to confirm past `F` while both peers keep the
            // link alive (#953). Plan the window before touching the slot; if
            // it cannot be queued, the join cannot succeed on this link: end
            // it like a split join, so the joiner reports `Disconnected` and
            // the slot stays reserved and frozen for a fresh attempt.
            let Some(backfill) = self.plan_joiner_backfill(&addr, activation_frame) else {
                self.abort_hot_join_serve(handle);
                self.fail_close_abandoned_joiner(handle, &addr, activation_frame, false);
                // The limit is configuration, so every retry fails the same
                // way: charge it the growing backoff of a timed-out serve.
                self.hot_join.record_serve_timeout(handle, activation_frame);
                continue;
            };

            // NOW reactivate the slot: unfreeze + reposition the queue at F, mark
            // it connected, and reopen frames >= F as unconfirmed
            // (last_frame = F-1). `confirmed_frame` reports NULL from here until
            // the joiner's first input lands: the freeze barrier folds the
            // rebuilt endpoint's default `{connected, NULL}` status cache into
            // the reactivated slot's bound (min(F-1, NULL) = NULL) — strictly
            // conservative, see "`N == 2` identity" in
            // `docs/specs/confirmed-frame-fold.md`. The next advance predicts
            // handle h = RepeatLastConfirmed (== the frozen default == same
            // result as before), and the existing
            // misprediction -> rollback path corrects when the joiner's real
            // inputs arrive.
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
            // Force the host to re-simulate from the activation frame F so its
            // prediction for the reactivated handle anchors at F.
            //
            // The host is paused at `current_frame = F + 1` (the snapshot is the
            // saved state at `F = last_saved_frame`, which is `current_frame - 1`).
            // Without this, the host's first input request for the reactivated
            // handle is for `current_frame` (F+1), which creates a prediction
            // anchored at F+1 and SKIPS frame F entirely. The joiner, however,
            // loads the snapshot at F and contributes its first real input for
            // frame F. That input arrives "late" (after the host predicted past
            // it) and is silently dropped by the input queue's prediction-frame
            // check (`add_input_by_frame` rejects an input whose frame != the
            // advanced `prediction.frame`). The host then permanently simulates
            // frame F with the *previous* occupant's stale frozen input instead
            // of the joiner's real one, diverging at F+1 onward — a desync that is
            // only masked when the stale value happens to reduce to the same
            // game-state as the joiner's real input.
            //
            // Re-rooting the rollback at F (exactly the AI-takeover resimulation
            // mechanism) makes the host re-request `input(F)` first, anchoring the
            // prediction at F. `prediction.frame` then stays at F (the oldest
            // unconfirmed frame) until the joiner's real frame-F input arrives, so
            // that input is accepted and the standard misprediction -> rollback
            // path reconciles it — identical to how every other late remote input
            // is handled. `confirmed_frame` reports NULL here (the freeze barrier
            // folds the rebuilt endpoint's default `{connected, NULL}` cache —
            // NULL < F-1 < F, see the reactivation comment above), so no frame
            // >= F is checksum-compared until reconciliation completes.
            self.disconnect_frame = if self.disconnect_frame.is_null() {
                activation_frame
            } else {
                std::cmp::min(self.disconnect_frame, activation_frame)
            };
            // A freshly synchronized/rearmed endpoint can open and commit a
            // serve before an organic `advance_frame` ever queued the host's
            // input at F. Reuse the N-peer activation-window backfill to make
            // the reliable stream begin at F in both the empty-queue and
            // persisted-gap cases. Without this, the joiner consumes F+1
            // first and rejects the entire stream as out of sequence. The
            // window was planned above, before the slot changed; only a
            // vanished endpoint, which the helper reports, can fail the apply.
            let _window_queued = self.apply_joiner_backfill(&addr, backfill);
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&addr) {
                endpoint.set_defer_input_processing(false);
            }
            // Join complete: retire the serve and the reservation, resume solo+peer
            // advancing (the host unpauses once `joining` is empty), and clear the
            // retry backoff so a later rejoin of this slot is not delayed.
            self.hot_join.joining.remove(&handle);
            self.hot_join.reserved_slots.remove(&handle);
            self.hot_join.clear_serve_retry(handle);

            self.enqueue_event(FortressEvent::PeerJoined { handle, addr });
        }

        // Phase 4: abort any serve that has been open too long. The slot stays in
        // `reserved_slots` (frozen/disconnected), so the host resumes solo once
        // `joining` empties. Because the slot stays reserved, a still-alive joiner
        // that later sends a fresh `JoinRequest` re-opens a serve (in-session
        // retry); see the joiner-endpoint cleanup below for why that works.
        // `polls_since_serve` is incremented once per poll in Phase 2 and starts at
        // 0, so after the Phase-2 send of poll number N it equals N. Aborting at
        // `>= serve_timeout_polls` therefore keeps the serve open for *exactly*
        // `serve_timeout_polls` polls (the documented maximum) before tearing it
        // down, rather than one poll longer.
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
            // Charge this attempt's paused window to the slot's retry budget: the
            // next serve opens only after the host has advanced an exponentially
            // growing number of frames solo (1, 2, 4, ...).
            self.hot_join.record_serve_timeout(handle, served_frame);
            // Single teardown path — removes the serve AND clears the joiner
            // endpoint's stale pending_output. See `abort_hot_join_serve`.
            self.abort_hot_join_serve(handle);
        }

        // N-peer serve + post-serve lifecycle (chunk N2). No-ops unless an
        // N-peer serve (or its post-serve announcer) is live, so the 2-peer
        // phases above are unaffected.
        self.poll_npeer_host_serve();
        self.poll_npeer_post_serve();
    }

    /// Returns the **survivor set** for a prospective N-peer serve: the
    /// addresses of every running, non-reserved remote endpoint other than the
    /// joiner's. Spectators live in a separate registry and are never
    /// consulted. `BTreeSet` (and the `BTreeMap` walk) keeps iteration
    /// deterministic.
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

    /// Opens an N-peer serve for `handle` requested by the joiner at `addr`,
    /// applying the fail-closed gates that make `S = L` (snapshot frame =
    /// survivor cap) provable. On any gate failure the request is dropped (the
    /// joiner re-requests every poll, so a transient failure self-heals; a
    /// configuration failure repeats its violation and the join can never
    /// complete — honest, never wrong).
    #[cfg(feature = "hot-join")]
    pub(super) fn try_open_npeer_serve(
        &mut self,
        addr: T::Address,
        handle: PlayerHandle,
        survivors: std::collections::BTreeSet<T::Address>,
    ) {
        // One join at a time, mesh-wide (R6): a single coordinator-side N-peer
        // serve, and never concurrently with a 2-peer serve.
        if self.hot_join.npeer.is_some() || !self.hot_join.joining.is_empty() {
            self.metrics.record_hot_join_serve_deferral();
            return;
        }

        // Gate (R2a): `S = L = last_saved_frame` requires saved state at
        // exactly the last-sent frame, which only `SaveMode::EveryFrame`
        // guarantees. Under Sparse saving `last_saved` can trail `L` by up to
        // `max_prediction`, and serving the older frame would pick
        // `F = saved + 1 <= L` — a frame survivors may already have committed
        // frozen (an unrecoverable confirmed-history rewrite). Fail closed.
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

        // Gate (R2b): the survivor cap is the minimum of the coordinator's
        // *gossiped* local last-input frames (`local_connect_status[local]
        // .last_frame`, stamped with input delay folded in), while the snapshot
        // can only be captured at `last_saved_frame`. The two coincide exactly
        // when every local slot's last-sent frame equals `last_saved_frame`
        // (zero input delay, normal advance cadence). With input delay `d > 0`
        // the gossiped frame runs `d` ahead of the simulation, the cap sits at
        // a frame the coordinator has not simulated, and no correct snapshot
        // exists — fail closed (checked dynamically so runtime delay changes
        // are caught too). A coordinator with no local players gossips no cap
        // at all (nothing pins survivors during the pause) — also fail closed.
        let snapshot_frame = self.sync_layer.last_saved_frame();
        if snapshot_frame.is_null() {
            // Nothing saved yet; the joiner will re-send. Skip this poll.
            self.metrics.record_hot_join_serve_deferral();
            return;
        }
        // Retry backoff (shared with the 2-peer serve): an N-peer attempt that
        // timed out also demands growing host progress before the next pause.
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

        // Gate (R3): one-frame next-serve guard. After an abort, `(handle, F)`
        // must be unique per attempt so stale lifecycle messages from the
        // previous attempt are discriminable; require the coordinator to have
        // advanced past the aborted attempt's snapshot frame first. The joiner
        // keeps re-requesting, so this is a bounded delay of one frame.
        if !self.hot_join.npeer_next_serve_min_frame.is_null()
            && snapshot_frame <= self.hot_join.npeer_next_serve_min_frame
        {
            self.metrics.record_hot_join_serve_deferral();
            return;
        }

        // The joiner endpoint must still exist to receive the serve traffic.
        if !self.player_reg.remotes.contains_key(&addr) {
            return;
        }

        // Gate (round-5 Finding 1): the served slot's pre-attempt freeze must
        // be mesh-converged AT THIS COORDINATOR before a serve may open.
        // Everything downstream — the snapshot's byte-truth at `S`, the bound
        // clamp's `(f0, v0)` uniformity, the survivors' floors and restores —
        // quantifies over a single agreed freeze, and the convergence
        // re-adjust is what creates it. Two fail-closed defers (the joiner
        // re-requests every poll, so both self-heal):
        // - a survivor still claims the slot CONNECTED: its freeze frame is
        //   unknown here, and once that survivor's slot reopens its gossip
        //   flips connected forever — the correction signal would be lost for
        //   the entire attempt era (a committed attempt then bakes the
        //   divergence in permanently);
        // - a survivor's DISCONNECTED claim sits BELOW this coordinator's own
        //   freeze: this coordinator's mine-down + gap re-simulation is owed,
        //   and a snapshot captured first would embed history no survivor
        //   serves. The very next `advance_frame` applies it (the claim has
        //   already merged), so this defers by about one tick.
        // A claim ABOVE the local freeze is fine: that survivor owes its own
        // re-adjust, which the directive acceptance gate on its side defers
        // until ITS fold converges. A deferral is a transient network
        // condition, like the R3 defer above, so it is counted in
        // `SessionMetrics::hot_join_serves_deferred`, not reported as a
        // violation.
        //
        // NULL-freeze skip: a NULL local freeze (a build-time reserved slot
        // that was never occupied, or a drop with zero receipts) IS the
        // global minimum by definition — no peer's freeze can undercut it,
        // this coordinator's history for the slot is already the convergence
        // target, and for a never-occupied slot the survivors' claims stay
        // `{connected, NULL}` forever (there was no drop to gossip), so
        // waiting on them would wedge the build-time-reserved serve path.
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

        // A concluded-serve memo for an older attempt is superseded the moment
        // a new serve opens (one join at a time mesh-wide makes them
        // unambiguous, and the joiner of the previous attempt has had its
        // announcer window).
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

    /// Returns `true` while a freeze-frame convergence re-adjust whose forced
    /// re-simulation would start at or below `snapshot_frame` is OWED but not
    /// yet applied — i.e. the endpoint claim merge has outrun
    /// [`update_player_disconnects`](Self::update_player_disconnects), which
    /// runs only inside `advance_frame` (session-33 round-5 review Finding 1,
    /// coordinator sibling).
    ///
    /// This is a read-only dry-run of the re-adjust trigger: for each remote
    /// slot, fold the running non-reserved endpoints' claims exactly like the
    /// real fold; the re-adjust fires when no folded endpoint still reports
    /// the slot connected AND the slot is either locally connected (a
    /// propagated first freeze) or locally frozen ABOVE the folded minimum (a
    /// mine-down is owed). The `<= snapshot_frame` reach term scopes it to
    /// rewrites that would invalidate a snapshot at `snapshot_frame`; the
    /// serve poll consumes it to defer a capture (pre-capture) or abort the
    /// serve (post-capture). Allocation-free; called once per serve poll.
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

    /// Captures the N-peer serve snapshot at the snapshot frame `S`, embedding
    /// the **bridge inputs**: the confirmed inputs at `S` for every slot, in
    /// handle order (the joining slot's value = its agreed frozen value, served
    /// by the same frozen branch the spectator stream uses — see
    /// [`SyncLayer::confirmed_inputs`]). The joiner replays them to bridge from
    /// state@`S` to state@`F = S + 1` (Session-18 design §8). Only called once
    /// the wait-then-capture gate holds (`confirmed_frame() >= S` with no
    /// misprediction pending), so every carried input is **real, never
    /// predicted**.
    #[cfg(feature = "hot-join")]
    pub(super) fn capture_npeer_snapshot(
        &self,
        snapshot_frame: Frame,
    ) -> Result<Option<StateSnapshot>, FortressError> {
        if !self.checksum_basis.is_representable() {
            // See the 2-peer serve gate: an over-cap basis cannot be carried
            // without losing per-slot identity, so the serve stays closed.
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
            // The per-slot statuses at S: this coordinator's own table, read
            // under the same capture gate that makes the bridge values
            // converged (S34 fix round 1 — the joiner presents/stamps from
            // these instead of assuming every slot live).
            self.snapshot_connect_statuses(),
            &self.certified_dropped_wire(),
            self.checksum_basis.snapshot(),
        )
    }

    /// Drives the open N-peer serve one poll: directive fan-out + ack
    /// collection, the wait-then-capture snapshot gate, joiner retransmit, the
    /// commit barrier, and the Phase-4 timeout.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_npeer_host_serve(&mut self) {
        // #995: the serve is out of `npeer` for the whole poll, and the
        // capture gate folds `confirmed_frame` meanwhile. Keep the relay
        // gate's in-flight hold visible until the poll returns, whether the
        // serve is put back or concluded.
        self.hot_join.serve_polling = true;
        self.drive_npeer_host_serve();
        self.hot_join.serve_polling = false;
    }

    /// The body of [`Self::poll_npeer_host_serve`].
    #[cfg(feature = "hot-join")]
    fn drive_npeer_host_serve(&mut self) {
        // Take the serve out so `self` stays borrowable; put it back unless the
        // serve concluded this poll.
        let Some(mut serve) = self.hot_join.npeer.take() else {
            return;
        };
        // Certified membership can change after the snapshot is captured (a
        // concurrent removal commits). The captured exclusion list would then
        // disagree with the survivors', so abort the attempt and let a fresh
        // one capture the current membership. Never replace the captured bytes
        // at the same frame: the joiner acknowledges by frame.
        if let Some(snapshot) = serve.snapshot.as_ref() {
            if snapshot.certified_dropped != self.certified_dropped_wire() {
                self.abort_npeer_serve(serve);
                return;
            }
        }
        serve.polls_since_serve = serve.polls_since_serve.saturating_add(1);

        // Prune survivors that died mid-join (their endpoints left Running via
        // the normal disconnect machinery, which froze their slots): the join
        // must not wait on a dead peer's ack. They stay in `survivors` so the
        // lifecycle fan-out still attempts delivery (a no-op on a dead
        // endpoint).
        serve.pending_acks.retain(|addr| {
            self.player_reg
                .remotes
                .get(addr)
                .is_some_and(UdpProtocol::is_running)
        });

        // Directive fan-out: re-send `ReactivateSlot{h, F}` to every survivor
        // that has not acked (the serve-cadence retransmit; loss tolerant).
        for addr in &serve.pending_acks {
            if let Some(endpoint) = self.player_reg.remotes.get_mut(addr) {
                endpoint.send_reactivate_slot(serve.handle.as_usize(), serve.activation_frame);
            }
        }

        // Collect survivor acks. Drained from every survivor of the attempt
        // (not only pending ones) so duplicate acks cannot rot in the
        // single-slot protocol state.
        for addr in &serve.survivors {
            let Some(endpoint) = self.player_reg.remotes.get_mut(addr) else {
                continue;
            };
            let Some(ack) = endpoint.take_received_reactivate_slot_ack() else {
                continue;
            };
            if ack.concluded {
                // Never a reopen ack (#1084). One for an earlier attempt was
                // still in flight when this serve opened; one for this open
                // attempt cannot come from an honest survivor, which has
                // heard no outcome for it.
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

        // Freeze-convergence invalidation (session-33 round-5 review
        // Finding 1, coordinator sibling): endpoint claims merge during the
        // poll, the capture gate / joiner ack / commit barrier all run HERE
        // (also during the poll), but the convergence re-adjust those claims
        // demand runs only inside `advance_frame` — so a lowered freeze
        // claim's arrival poll can satisfy the capture gate (the fold sees
        // mesh agreement instantly) while the state rewrite it owes is still
        // pending. Dry-run the re-adjust trigger every poll:
        // - owed and NOT yet captured: simply defer the capture this poll (a
        //   delay, not a protocol change — the next `advance_frame` applies
        //   the re-adjust, the paused arm repairs, and the gate's
        //   misprediction term holds the capture until the repair is done);
        // - owed and already captured (an N>=4 relay lowering landing
        //   mid-serve): ABORT fail-closed, before the joiner ack is consumed
        //   and before the commit barrier. Never recapture at the same `S`:
        //   the joiner applies the FIRST snapshot it receives (duplicates
        //   are idempotent) and acks by FRAME, so stale bytes already in
        //   flight are indistinguishable from a recapture. The joiner
        //   retries; the R3 guard forces a strictly later `(handle, F)`.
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

        // Wait-then-capture (R1): the snapshot is captured only once the
        // coordinator's own confirmed frame has reached `S` AND no misprediction
        // is pending — i.e. saved state at `S` is a fully-confirmed,
        // non-speculative state. Repair of a pending misprediction happens in
        // `advance_frame`'s N-peer paused arm; this gate simply waits for it.
        //
        // Achievability bound (honest, fail-closed — review minor m3): the
        // gate transitively needs every survivor's gossiped claims to cover
        // `S`, and a survivor that hits its prediction cap goes gossip-idle
        // with whatever claims it last sent. If cross-peer delivery lag
        // exceeds the prediction window, those pre-cap claims never reach
        // `S`, the gate starves, and EVERY attempt ends in the Phase-4 abort
        // below (which fires a Warning violation per attempt, so operators
        // can see why joins never land). That is the honest outcome — abort
        // un-pauses and the R3 retry refreshes the claims by about one frame
        // per attempt — never a wrong `F`.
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
                        // No valid saved state at S (should not happen under the
                        // EveryFrame gate); retry next poll, bounded by Phase 4.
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
                // A late input can legitimately trigger a rollback repair after
                // the serve opens but before capture, moving `last_saved` off S.
                // No snapshot bytes exist yet, so abort immediately and let the
                // R3 retry choose a fresh later frame. Waiting for Phase 4 only
                // repeats an Error every poll for an honest loss/reorder race.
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

        // Joiner snapshot retransmit + ack collection.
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

        // Commit barrier: the joiner has the snapshot AND every (live) survivor
        // has reopened-and-acked. Un-pausing earlier would lift the cap and let
        // an un-reopened survivor commit `F` frozen (unrecoverable).
        if serve.joiner_acked && serve.pending_acks.is_empty() {
            self.commit_npeer_serve(serve);
            return;
        }

        // Phase-4 timeout: liveness bound only (never a safety lever) — abort
        // and let the joiner retry.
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

    /// Concludes an N-peer serve successfully: reactivates the local slot at
    /// `F`, announces `JoinCommitted` to the joiner and every survivor, and
    /// un-pauses (the serve is dropped, not restored).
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

        // Pre-commit frozen bound, read before the status flip below: needed
        // to arm the pre-activation serving floor.
        self.hot_join.clear_serve_retry(handle);
        let frozen_bound = self
            .local_connect_status
            .get(handle.as_usize())
            .map_or(Frame::NULL, |status| status.last_frame);

        // Reactivate the local slot exactly like the 2-peer Phase 3: unfreeze +
        // reposition the queue at F and mark it connected with
        // last_frame = F - 1.
        if let Err(e) = self
            .sync_layer
            .reactivate_player_at_frame(handle, activation_frame)
        {
            // Should-never-happen (the handle was validated at open). Abort the
            // attempt rather than half-commit.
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
        // Arm the pre-activation serving floor (defense-in-depth on the
        // coordinator: the wait gate + the paused-arm spectator flush make
        // sub-F requests structurally unreachable here, but the floor keeps
        // the contract uniform across every reopen site).
        if let Err(e) =
            self.sync_layer
                .set_reactivation_floor(handle, activation_frame, frozen_bound)
        {
            // Unreachable by construction: `reactivate_player_at_frame` just
            // validated the same handle immediately above, and the warning arm
            // there returned before this point on failure. Retained as
            // fail-closed defense.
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
        // Anchor the reactivated slot's prediction at F, mirroring the 2-peer
        // Phase 3. Here `F == current_frame` (the pause pinned
        // current = S + 1 = F), so the next advance's `adjust_gamestate`
        // early-returns into `reset_prediction()` — no frames are re-simulated
        // (none were simulated at or past F; the design's invariant-7 caveat),
        // but every queue's prediction state is re-anchored so the joiner's
        // first real input at F is accepted and compared.
        self.disconnect_frame = if self.disconnect_frame.is_null() {
            activation_frame
        } else {
            std::cmp::min(self.disconnect_frame, activation_frame)
        };

        // Un-stick every endpoint's cached (sticky-disconnected) view of the
        // reactivated slot — see `reset_reactivated_slot_gossip`. This IS the
        // commit, so the merge reactivation floor arms here.
        self.reset_reactivated_slot_gossip(
            handle,
            activation_frame,
            &joiner_addr,
            FloorArming::CommitEvidence,
        );

        // Join complete: the slot is no longer reserved; the coordinator
        // un-pauses (npeer stays None).
        self.hot_join.reserved_slots.remove(&handle);
        self.hot_join.npeer_post = Some(NPeerPostServe {
            committed: true,
            handle,
            frame: activation_frame,
            snapshot_frame,
            joiner_addr: joiner_addr.clone(),
            awaiting_ack: survivors.clone(), // alloc-bound: one registry-sized set per concluded serve.
            survivors,
            resends_left: NPEER_JOIN_LIFECYCLE_RESENDS,
            ack_wait_polls_left: self.hot_join.serve_timeout_polls,
        });

        self.enqueue_event(FortressEvent::PeerJoined {
            handle,
            addr: joiner_addr,
        });
    }

    /// Concludes an N-peer serve unsuccessfully: announces `JoinAborted` to the
    /// joiner and every survivor, keeps the slot reserved/frozen, clears the
    /// joiner endpoint's stale `pending_output` (see
    /// [`abort_hot_join_serve`](Self::abort_hot_join_serve) for why), arms the
    /// one-frame next-serve guard, and un-pauses.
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

        // R3: `(handle, F)` must be unique per attempt — the next serve must
        // pick a strictly later frame.
        self.hot_join.npeer_next_serve_min_frame =
            std::cmp::max(self.hot_join.npeer_next_serve_min_frame, snapshot_frame);

        self.hot_join.npeer_post = Some(NPeerPostServe {
            committed: false,
            handle,
            frame: activation_frame,
            snapshot_frame,
            joiner_addr,
            awaiting_ack: survivors.clone(), // alloc-bound: one registry-sized set per concluded serve.
            survivors,
            resends_left: NPEER_JOIN_LIFECYCLE_RESENDS,
            ack_wait_polls_left: self.hot_join.serve_timeout_polls,
        });
        // npeer stays None: the coordinator un-pauses; the slot stays in
        // `reserved_slots` so the joiner can retry.
    }

    /// Aborts the open N-peer serve if it is for `handle` (the joiner-endpoint
    /// `Event::Disconnected` fast path, mirroring the 2-peer
    /// [`abort_hot_join_serve`](Self::abort_hot_join_serve)). Survivors that
    /// already reopened still receive `JoinAborted` via the announcer.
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

    /// Drives the post-serve lifecycle announcer one poll: re-sends the
    /// concluded attempt's `JoinCommitted`/`JoinAborted` while the resend
    /// budget lasts, then to each survivor that has not yet acknowledged it
    /// with a concluded `ReactivateSlotAck`, every poll for up to the serve
    /// timeout (#1084). It also responds to stragglers: a duplicate joiner
    /// `StateSnapshotAck` (committed case) or a survivor's waiting
    /// `ReactivateSlotAck` ping (either case) proves the sender has not yet
    /// observed the lifecycle outcome and re-arms one resend. Together with
    /// the survivor-side re-ack loop this makes lifecycle delivery
    /// reliable-until-converged for every reopened participant; the memo
    /// lives until the next N-peer serve supersedes it.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_npeer_post_serve(&mut self) {
        let Some(mut post) = self.hot_join.npeer_post.take() else {
            return;
        };

        // Joiner responder, OUTCOME-SYMMETRIC (S34 fix round 1, CRITICAL-1):
        // a duplicate StateSnapshotAck from the joiner proves it is still
        // buffered and has not yet observed the attempt's outcome — it
        // re-acks every poll and never re-requests while buffered, so this
        // responder is the ONLY mechanism that can re-deliver a fully lost
        // lifecycle burst. Round 1 gated this on `post.committed`; a joiner
        // whose entire `JoinAborted` burst was lost then re-acked into a
        // void forever (probe-confirmed permanent wedge under a live
        // coordinator). Only drained while no 2-peer serve is open for the
        // same endpoint (the 2-peer Phase 3 owns that drain during its own
        // serves); an open N-peer serve cannot coexist with a memo (the
        // serve open clears `npeer_post`).
        if self
            .hot_join
            .joining
            .values()
            .all(|serve| serve.addr != post.joiner_addr)
        {
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&post.joiner_addr) {
                if let Some(acked) = endpoint.take_received_snapshot_ack() {
                    if acked == post.snapshot_frame {
                        post.resends_left = post.resends_left.max(1);
                    }
                }
            }
        }

        // Survivor responder: a reopened survivor keeps re-acking until it
        // hears the lifecycle outcome; answer a matching waiting ping with one
        // more resend. A concluded ack ends the survivor's until-acked resends.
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
        // A survivor whose endpoint is gone is the drop machinery's to settle.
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
        // The until-acked budget counts only polls past the burst, so even a
        // serve timeout shorter than the burst leaves a phase after it.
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
            // Joiner first (burst only), then survivors in deterministic order.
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

    /// Re-seeds every remote endpoint's cached connect-status view of a
    /// reactivated slot to `{connected, F - 1}` — optionally arming the
    /// per-slot reactivation floor against stale in-flight `disconnected`
    /// gossip — and bootstraps the JOINER endpoint's caches for every OTHER
    /// slot. See
    /// [`UdpProtocol::seed_peer_connect_status_for_reactivation`] for why the
    /// out-of-band un-stick is required (the gossip merge is deliberately
    /// sticky-disconnected, so a committed reactivation can never resurrect
    /// the cached views through gossip alone — `update_player_disconnects`
    /// would otherwise re-apply the drop on the freshly reopened slot
    /// forever), and
    /// [`UdpProtocol::seed_peer_connect_status_for_joiner_bootstrap`] for why
    /// the rebuilt joiner endpoint's default `{connected, NULL}` caches must
    /// not enter the folds raw (they pin this session's confirmed frame at
    /// `NULL` until the joiner's first own gossip — the post-commit
    /// mesh-wide dip).
    ///
    /// `arming` selects whether the floor arms too — commit-evidence callers
    /// only; see [`FloorArming`] and [`UdpProtocol::arm_reactivation_floor`].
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
            // Joiner-endpoint bootstrap for the other slots: live slots are
            // claimed through at most `S = F - 1` (what the acked snapshot
            // provably covers), dropped slots keep this session's agreed
            // frozen view (claiming them connected would block their
            // mesh-agreed exclusion from the confirmed fold and pin this
            // session at the old freeze frame).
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
                        // Forward the host's current generation for this slot.
                        epoch: local.epoch,
                    }
                };
                endpoint.seed_peer_connect_status_for_joiner_bootstrap(bootstrap_handle, status);
            }
        }
    }

    /// The N-peer coordinator's paused `advance_frame` body: never advances to
    /// a new frame (the pause is the survivor cap), but **does** run rollback
    /// repair so the serve's wait-then-capture gate can be satisfied — a
    /// misprediction for a frame `<= S` discovered during the wait is repaired
    /// here (the returned requests carry the rollback's
    /// `LoadGameState`/`AdvanceFrame`/`SaveGameState` sequence), after which
    /// saved state at `S` is fully confirmed and servable.
    ///
    /// Confirmed inputs are still streamed to spectators (and the replay
    /// recorder) while paused: the commit reactivates the slot at `F` with its
    /// pre-`F` ring history blanked, so any spectator frame still owed below
    /// `F - 1` must be flushed *before* the commit — while the slot's frozen
    /// branch can still serve it.
    #[cfg(feature = "hot-join")]
    pub(super) fn advance_frame_npeer_paused(&mut self) -> FortressResult<RequestVec<T>> {
        let mut requests = RequestVec::<T>::new();

        // Inputs arriving for frames the paused coordinator never requested
        // cannot create mispredictions (prediction episodes only cover
        // requested frames), so this repairs strictly pre-pause speculation.
        let confirmed_frame = self.confirmed_frame_fold();

        // Spectator/replay flush before the rollback section (no input discard:
        // `set_last_confirmed_frame` is deliberately NOT called while paused, so
        // the rollback window and the snapshot's source data stay intact). A
        // flush failure must not discard an already-built rollback batch.
        self.send_confirmed_inputs_to_spectators(confirmed_frame)?;

        let first_incorrect = self
            .sync_layer
            .check_simulation_consistency(self.disconnect_frame);
        if !first_incorrect.is_null() {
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
            self.adjust_gamestate(first_incorrect, confirmed_frame, &mut requests)?;
            self.disconnect_frame = Frame::NULL;
        }

        // record confirmed inputs to the replay recorder (no input discard while paused)
        self.record_confirmed_inputs(confirmed_frame);

        Ok(requests)
    }

    /// Survivor side of N-peer hot-join (chunk N3): drains and validates
    /// `ReactivateSlot` directives, progresses the pending reopen (rearm the
    /// joiner endpoint → wait `Running` → reopen at `F` → ack), and applies the
    /// coordinator's `JoinCommitted`/`JoinAborted` lifecycle.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_npeer_survivor(&mut self) {
        // Drain everything first (deterministic BTreeMap order), releasing the
        // endpoint borrows before any session mutation. Draining unconditionally
        // (even messages this session will reject) keeps the single-slot
        // protocol state from rotting.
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

        // Lifecycle convergence ping: while reopened-and-pending, keep re-acking
        // the coordinator every poll. The coordinator's post-serve responder
        // answers a stray (post-conclusion) ack with one more
        // `JoinCommitted`/`JoinAborted`, so lifecycle delivery to a reopened
        // survivor is reliable-until-converged — the survivor itself never
        // guesses the outcome (a guess could race the true lifecycle message
        // into a permanent silent desync; observed input progress is NOT proof
        // of a commit, because a live joiner legally feeds the reopened queue
        // between the reopen and an eventual abort).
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

    /// Backfills this survivor's **own** inputs for the activation window
    /// `[F, last_added]` into the joiner endpoint's reliable send queue at
    /// reopen time (chunk N4).
    ///
    /// Why this is load-bearing: the activation contract makes the joiner real
    /// from `F`, which requires **every** peer's input stream from `F` onward —
    /// but a survivor legally advanced up to `max_prediction` frames past `F`
    /// under the pause cap BEFORE its joiner channel existed (`send_encoded_input` is
    /// a no-op on a non-`Running` endpoint), so its organic stream toward the
    /// joiner would START at its current frame. The frames in between were
    /// never queued toward the joiner, no retransmit covers them, and the
    /// joiner's sequential-receipt fold would pin its confirmed frame below
    /// `F` forever (a permanent stall, never a desync — but a wedged join).
    /// The mid-session-input-delay gap-fill machinery
    /// ([`UdpProtocol::enqueue_replicated_input`]) provides exactly the needed
    /// primitive: push the already-recorded inputs onto `pending_output`
    /// without touching time-sync, then flush.
    ///
    /// Coverage cases (the queue must stay frame-monotonic):
    /// - pending empty (the reopen-poll norm: the endpoint reached `Running`
    ///   this very poll, before any `advance_frame` ran) → backfill
    ///   `[F, last_added]`;
    /// - oldest pending `<= F` (a persisted endpoint whose organic stream
    ///   already covers the window, e.g. a retry after an attempt this
    ///   survivor closed without hearing its `JoinAborted`, or after one whose
    ///   stream the joiner acknowledged; a heard abort discards an
    ///   unacknowledged stream, #1074) → no-op;
    /// - oldest pending `> F` (a persisted endpoint with a genuine gap) →
    ///   clear the queue and backfill `[F, last_added]` in full — every
    ///   cleared entry's frame/value is also in the local input queue (the
    ///   cap holds confirmed `<= S < F`, so nothing in the window was
    ///   discarded), and the joiner (input-deferred until its apply) has
    ///   acked none of them.
    ///
    /// Bounded: the pause cap holds this survivor's `current <=
    /// S + max_prediction`, so the window is at most `max_prediction` frames.
    /// A `pending_output_limit` below the window is valid, though, so the
    /// capacity is pre-checked fail-closed: on overflow nothing is queued and
    /// the result is `false`. A survivor then refuses the attempt (no reopen,
    /// no ack, so the serve aborts instead of committing), and a committed
    /// joiner tears down so the mesh drops it (#953).
    ///
    /// **Requires a `Running` joiner endpoint** (S34 fix round 1, MINOR-1):
    /// `enqueue_replicated_input` silently no-ops per entry on a non-Running
    /// endpoint, so the helper skips with a Warning violation instead of
    /// pretending to deliver. The normal reopen caller is gated on Running;
    /// the defensive commit-without-our-ack reopen is not, and there the skip
    /// is the honest outcome (that join is already in its documented
    /// commit-after-prune divergence corner; the mesh's timeout machinery
    /// re-freezes the slot). The N-peer joiner's late-sync backfill caller
    /// only invokes this at an endpoint's first observed Running.
    ///
    /// Returns `true` when the window is covered: queued now, already covered
    /// by the organic stream, or empty. `false` means nothing was queued and
    /// the joiner can never receive this session's inputs from `F` on this
    /// link; the caller decides what that means for the join (#953).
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

    /// The read-only half of [`Self::backfill_joiner_pending_inputs`]: checks
    /// the endpoint and capacity and gathers the window's inputs without
    /// touching anything, so a survivor can refuse a reactivation before it
    /// mutates the slot. `None` means the window cannot be delivered. Every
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
        // The backfill ceiling: the most recent frame EVERY local queue has
        // recorded (they advance in lockstep on one session; min is defensive).
        // A queue with nothing recorded reports `Frame::NULL`, which sorts
        // below every real frame, so the minimum is NULL and the check below
        // treats the window as covered: the organic stream will start at F
        // or earlier.
        let mut ceiling: Option<Frame> = None;
        for &local in &locals {
            match self.sync_layer.last_added_frame(local) {
                Ok(frame) => {
                    ceiling = Some(ceiling.map_or(frame, |seen| std::cmp::min(seen, frame)));
                },
                Err(e) => {
                    // Should-never-happen: `locals` is registry-derived, so a
                    // failed lookup is an internal-invariant violation. Fail
                    // closed (skip the backfill) but REPORT it, matching this
                    // function's violation discipline — a silent return here
                    // would hide the exact stall this helper exists to fix.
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
            // This survivor has not simulated past F yet: its organic stream
            // starts at or before F and covers the window on its own.
            return Some(JoinerBackfill::Covered);
        }

        // A vanished endpoint can receive nothing.
        let endpoint = self.player_reg.remotes.get(joiner_addr)?;
        // S34 fix round 1, MINOR-1: `enqueue_replicated_input` is a
        // silent per-entry no-op on a non-Running endpoint (and
        // `pending_output_capacity_remaining` returns usize::MAX
        // there), so a backfill attempted pre-Running would LOOK
        // successful while delivering nothing — the window would be
        // silently lost and the joiner would stall below F. Skip
        // explicitly and loudly instead; the only caller that can
        // reach this state is the defensive commit-without-our-ack
        // reopen, whose join is already in its documented divergence
        // corner.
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
            // The organic stream already covers [F, ..] contiguously.
            return Some(JoinerBackfill::Covered);
        }
        let needed = usize::try_from(
            last_added
                .as_i32()
                .saturating_sub(activation_frame.as_i32())
                .saturating_add(1),
        )
        .unwrap_or(usize::MAX);
        // When clearing, the whole limit becomes available again.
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

        // Gather the window's inputs (all local players per frame) BEFORE
        // touching the endpoint, so a missing frame aborts without a
        // half-cleared queue.
        let mut window: Vec<BTreeMap<PlayerHandle, PlayerInput<T::Input>>> = Vec::new(); // alloc-bound: at most max_prediction frames (the pause cap bounds the window), pre-checked against the pending-output capacity above.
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
            // Persisted-endpoint gap case: replace the (joiner-unacked,
            // locally-still-held) organic entries with the full window so the
            // queue stays frame-monotonic from F.
            endpoint.clear_pending_output();
        }
        for inputs in &window {
            endpoint.enqueue_replicated_input(inputs);
        }
        endpoint.flush_pending_output(&self.local_connect_status);
        true
    }

    /// Records that an N-peer reactivation attempt `(handle, frame)` was
    /// CLOSED on this survivor (lifecycle close, implied close, or local
    /// joiner-death close), arming the per-handle stale-directive guard. See
    /// [`HotJoinState::npeer_closed_attempt_frames`].
    #[cfg(feature = "hot-join")]
    pub(super) fn record_closed_npeer_attempt(&mut self, handle: PlayerHandle, frame: Frame) {
        self.hot_join
            .npeer_closed_attempt_frames
            .entry(handle)
            .and_modify(|closed| *closed = std::cmp::max(*closed, frame))
            .or_insert(frame);
    }

    /// Records a `JoinAborted{handle, frame}` from `sender` that matched
    /// nothing pending here (#1090). See
    /// [`HotJoinState::npeer_unmatched_aborts`]. Only a valid slot and a known
    /// remote are recorded, which bounds the map.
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

    /// Restores a REOPENED slot to its captured pre-reopen reserved state —
    /// the `JoinAborted` restore, shared by the lifecycle handler, the
    /// implied-abort close (a strictly-newer same-coordinator directive with
    /// no commit evidence), and the local joiner-endpoint-death close.
    ///
    /// The frozen value is restored from the directive-time capture — the
    /// reopened queue's own tracked value may already hold a leaked joiner
    /// input (see [`PendingReactivation::pre_freeze_input`]) — the connection
    /// status's freeze frame and disconnect flag are restored to the pre-reopen
    /// freeze point (its [`ConnectionStatus::epoch`] generation instead advances
    /// monotonically — the abort is a genuine `connected -> disconnected` wire
    /// transition a spectator observes, never a regression to the captured
    /// pre-reopen generation), the slot re-enters `reserved_slots` (the rearmed
    /// joiner endpoint must stay excluded from the confirmed/disconnect folds),
    /// and a forced re-simulation from `F` is armed so any speculative frame
    /// that embedded the aborted attempt's real inputs is recomputed with the
    /// restored frozen value.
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
        // The attempted reactivation has now introduced a later spectator
        // status era. Retain the canonical membership generation, but release
        // the prior drop certificate's cut-ownership shield so ordinary
        // post-abort gossip convergence (and its fail-closed error path) can
        // run again. Before D17 this distinction was encoded indirectly by
        // the spectator epoch no longer matching `target_generation + 1`.
        self.coordinated_drop.committed.remove(&handle);
        self.hot_join.reserved_slots.insert(handle);

        // Speculative frames at/past F may have been simulated with the
        // joiner's REAL inputs (accepted by the reopened queue before the
        // close) — values no other survivor will confirm. Force a
        // re-simulation from F so every such frame is recomputed with the
        // restored frozen value. (If nothing at/past F was simulated, the next
        // advance's `adjust_gamestate` early-returns into a prediction reset —
        // harmless.)
        self.disconnect_frame = if self.disconnect_frame.is_null() {
            frame
        } else {
            std::cmp::min(self.disconnect_frame, frame)
        };
    }

    /// Commit-evidence read for discriminating an unheard reopened attempt's
    /// outcome (the cap theorem): returns `true` iff this session holds
    /// evidence that attempt `(handle, frame)` COMMITTED. Two legs, each
    /// individually sound:
    ///
    /// 1. **Confirmed history:**
    ///    `max(confirmed_frame, last_confirmed_frame) >= F`. While this
    ///    survivor holds the reopened pending, the bound clamp in
    ///    [`remote_slot_confirmed_bound_with_topology`](Self::remote_slot_confirmed_bound_with_topology)
    ///    folds every disconnected gossip claim for the slot at the seeded
    ///    `F - 1`, so in an ABORTED world the confirmed fold cannot cross
    ///    `F` while the attempt is unresolved: raising any live peer's slot
    ///    bound to `>= F` requires receiving that peer's inputs at `>= F`,
    ///    and every such validated `Input` packet first merges that peer's
    ///    claim for this slot — `{disconnected, f0}` from every participant
    ///    that has CONCLUDED the attempt (never-reopened peers kept it,
    ///    reopened peers restore it once the abort reaches them, the
    ///    coordinator never left it pre-commit) — engaging the clamp. A
    ///    pre-commit joiner input leak therefore cannot satisfy this leg
    ///    while any live peer's DISCONNECTED claim is folded, or any folded
    ///    connected claim is stale at `<= F - 1` (a starved still-pending
    ///    survivor's seed or a contract-honoring joiner's self-claim, which
    ///    pins the min raw) — the leg fires only when the world committed
    ///    (live CONNECTED gossip `>= F` corroborates the leak: the blackout
    ///    shape where leg 2 has nothing and this leg is load-bearing), or
    ///    in the coordinator-dead(-or-pruned) shape where EVERY folded live
    ///    peer is itself a still-pending reopened survivor whose
    ///    leak-raised connected claim folds raw (the everyone-else-dead
    ///    corner is its degenerate sub-shape, not the whole region). In the
    ///    coordinator-DEAD variant the leaked closers commit-arm
    ///    CONSISTENTLY with each other — living counterparts exist but
    ///    agree (any starved/restored peer's folded claim would instead
    ///    pin/clamp everyone below `F` and all closes abort-arm); only the
    ///    asymmetric coordinator-PRUNED variant (alive and folded in
    ///    another survivor, link-dead toward this one) has a living
    ///    divergence counterpart, and it additionally needs a full
    ///    disconnect-timeout link death plus sustained suppression of the
    ///    re-ack-driven abort re-delivery. All variants are bounded by the
    ///    chunk-N4 joiner contract (no self-claim past `F - 1` pre-commit;
    ///    teardown on coordinator loss). The `max` guards the documented
    ///    confirmed-frame dip (which can only UNDERSTATE evidence — leg 2
    ///    is the robustness backstop); F-sanity (`F > max(frozen bound,
    ///    confirmed, last_confirmed)`, enforced at directive acceptance AND
    ///    re-checked at both reopen sites — a stale-`F` reopen is cancelled
    ///    fail-closed, see
    ///    [`npeer_activation_frame_is_sane`](Self::npeer_activation_frame_is_sane))
    ///    keeps pre-attempt and pre-reopen history from pre-satisfying it:
    ///    evidence is only ever consulted for a REOPENED pending attempt,
    ///    and every reopened pending began its window with
    ///    `max(confirmed, last_confirmed) < F`.
    /// 2. **Gossip freeze-frame (session-33 round-2 review Finding 2): any
    ///    remote endpoint's cached DISCONNECTED claim for `handle` with
    ///    `last_frame >= F`** — some peer FROZE the slot at or past the
    ///    activation frame, which only the committed era's re-drop can
    ///    produce. Soundness (induction over every freeze source in an
    ///    uncommitted world): an abort restore freezes at the pre-attempt
    ///    `f0 <= S = F - 1`; a peer that never reopened keeps `f0`; a
    ///    user-initiated `disconnect_player`/`remove_player` against the
    ///    in-flight joiner cannot freeze a reopened slot mid-attempt (the
    ///    public entry points close the attempt first — see
    ///    [`close_reopened_pending_before_user_disconnect`](Self::close_reopened_pending_before_user_disconnect),
    ///    the session-33 round-3 induction-gap closure); the only other way
    ///    a reopened slot re-freezes is a commit-evidence close, which
    ///    itself requires this evidence — so no FIRST
    ///    `{disconnected, >= F}` claim can ever arise in an aborted world,
    ///    leaks included. This leg is what saves an input-starved survivor
    ///    (zero joiner inputs AND zero `JoinCommitted` received) from
    ///    misclassifying a committed attempt as aborted once any committed
    ///    peer's re-drop gossip reaches it — a restore to `(f0, v0)` there
    ///    would diverge its frozen history from the committed peers' real
    ///    re-drop and leave its `f0` claims permanently floor-filtered.
    ///
    /// **Deliberately NOT evidence — input-receipt terms** (the local
    /// `last_frame` for the slot, or another peer's CONNECTED claim
    /// `>= F`): a live joiner legally feeds reopened queues between the
    /// reopen and an eventual abort (see `poll_npeer_survivor`; the leak
    /// tests pin the value-safe restore against exactly this), so a received
    /// input at `>= F` — directly or relayed as a connected claim — exists
    /// in aborted worlds too. Treating it as commit evidence would convert a
    /// clean abort into a re-drop that freezes the LEAKED value no other
    /// peer holds: a silent value divergence, strictly worse than the
    /// stall this read is balancing against.
    ///
    /// `Frame::NULL` terms (-1) are below any valid `F >= 0`, so a rearmed
    /// endpoint's default caches can never fake evidence.
    ///
    /// **Honest residuals (both fail-toward-stall, never desync; both rooted
    /// in epoch-less gossip — the tracked session-31/32 wire item):**
    /// - *Starved survivor with no visible re-drop:* a committed attempt in
    ///   which no `{disconnected, >= F}` claim has reached this survivor by
    ///   close time — either the symmetric corner (no peer anywhere received
    ///   a joiner input, every claim sits at `F - 1`) or the blackout
    ///   variant (the joiner is still alive toward other peers, so nobody
    ///   has dropped it yet) — takes the abort arm. Serving stays
    ///   byte-identical in the symmetric corner (every committed peer's
    ///   re-drop rolls its frozen value to the same `F - 1` phantom = `v0`),
    ///   but this survivor's `f0` claims are filtered by the committed
    ///   peers' armed floors, which can pin their confirmed fold at `F - 1`
    ///   — a stall, not a desync. The abort arm reports a violation when it
    ///   sees conflicting CONNECTED `>= F` gossip (the blackout fingerprint)
    ///   so operators get the breadcrumb.
    /// - *Cross-era straggler (multi-attempt):* a `{disconnected, >= F2}`
    ///   claim from a previous COMMITTED attempt's era, reordered past the
    ///   next attempt's reopen seed, can false-positive this read for an
    ///   ABORTED later attempt. The consequence is the commit arm: an
    ///   ordinary re-drop at the local receipt whose serving is
    ///   byte-identical to the restore for a leak-free closer (sync-layer
    ///   floor + the `F - 1` phantom both serve `(v0', Disconnected)`), with
    ///   this session's own floor possibly filtering the mesh's lower freeze
    ///   claims — a stall in the worst case. The confirmed-history leg
    ///   cannot be poisoned this way: F-sanity requires
    ///   `F > max(confirmed, last_confirmed)` both at directive acceptance
    ///   and again at reopen time (a stale-`F` reopen is cancelled
    ///   fail-closed — see
    ///   [`npeer_activation_frame_is_sane`](Self::npeer_activation_frame_is_sane)),
    ///   so every consulted attempt — evidence is only ever read for a
    ///   REOPENED pending attempt — began its reopened window below `F`,
    ///   and only post-reopen growth (clamp-capped below `F` while an
    ///   unresolved attempt is held in an aborted world; real era-`F`
    ///   confirmations in a committed one) can satisfy leg 1.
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

    /// Closes a wedged REOPENED pending attempt whose conclusion this
    /// survivor provably missed, discriminating the unheard outcome by the
    /// cap theorem (see [`Self::npeer_attempt_commit_evidence`]): commit
    /// evidence means the slot committed live mesh-wide — clear the pending,
    /// re-seed + arm the gossip floor, and leave the slot untouched; no
    /// commit evidence means the attempt aborted — apply the full pre-reopen
    /// restore and discard an unacked stream to the joiner, as the lifecycle
    /// abort does. Either way the close is recorded in the stale-directive
    /// guard.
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
            // The slot committed live; re-seed the cached views exactly like
            // the lifecycle commit close would have (between the reopen and
            // the commit, a not-yet-reopened survivor's stale disconnected
            // gossip may have re-stuck them). This close IS this survivor's
            // commit evidence, so the merge reactivation floor arms here —
            // leaving it unarmed would let a stale pre-attempt carrier
            // re-drop the committed slot below F - 1 afterwards (the round-1
            // Finding-3 hole).
            self.reset_reactivated_slot_gossip(
                pending.handle,
                pending.frame,
                &pending.joiner_addr,
                FloorArming::CommitEvidence,
            );
        } else {
            // Blackout fingerprint (see `npeer_attempt_commit_evidence`):
            // CONNECTED gossip at/past F is NOT commit evidence (a legal
            // pre-commit joiner leak produces it in aborted worlds too), but
            // its presence on an abort-arm close means the attempt MAY have
            // committed while this survivor was starved of every
            // discriminating signal — epoch-less gossip cannot tell the two
            // apart, and a wrong restore in a committed world can stall the
            // mesh (the committed peers' floors filter this survivor's f0
            // claims). Surface the breadcrumb for operators.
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
            // As the lifecycle abort does: an unacked stream would grow
            // across the coordinator's retry backoff (#1074).
            self.discard_unacked_joiner_stream(&pending.joiner_addr);
        }
    }

    /// Closes a REOPENED pending reactivation when its JOINER endpoint dies
    /// (`Event::Disconnected` for the joiner's address) — the survivor-side
    /// local re-freeze path.
    ///
    /// Without this close the pending entry would survive the drop forever:
    /// its shield permanently exempts the slot from the disconnect-
    /// convergence fold, and `reopened`-attempts-are-never-superseded blocks
    /// every future directive for the handle — once the coordinator's
    /// lifecycle messages are gone (e.g. the coordinator died mid-attempt),
    /// that is a permanent mesh-wide join wedge for the slot.
    ///
    /// The unheard outcome is discriminated by the same cap-theorem evidence
    /// read as the implied-close in
    /// [`handle_reactivate_directive`](Self::handle_reactivate_directive) —
    /// see [`npeer_attempt_commit_evidence`](Self::npeer_attempt_commit_evidence)
    /// for the two legs (confirmed history, gossip freeze-frame), their
    /// soundness, and why input-receipt terms (the local `last_frame`, a
    /// CONNECTED claim `>= F`) are deliberately NOT a third leg — a legal
    /// pre-commit joiner leak produces them in aborted worlds too, and
    /// treating them as evidence would freeze the leaked value no other
    /// peer holds. Commit evidence means the slot
    /// committed live and this death is the committed era's ordinary
    /// re-drop — clear the pending, re-seed + arm the gossip floor, and let
    /// the normal disconnect machinery (the caller's fall-through) freeze
    /// the slot at the genuinely received frames, convergent with every
    /// other committed peer. No commit evidence means the attempt aborted or
    /// can never commit (the coordinator observes the same joiner death and
    /// aborts) — apply the pre-reopen restore, the same deterministic
    /// value-safe restore every other reopened survivor applies, converging
    /// the mesh on the agreed pre-attempt freeze. The gossip leg is what
    /// keeps an INPUT-STARVED survivor (zero joiner inputs and zero
    /// `JoinCommitted` received — a dual one-way blackout) from misclassifying
    /// a committed attempt as aborted whenever any visible peer's claim
    /// carries the committed era (session-33 round-2 review Finding 2): the
    /// commit arm's re-drop at the seeded `F - 1` then `min`s the mesh's
    /// converged freeze down to `F - 1` with the `F - 1` phantom value, byte-
    /// identical everywhere. The one remaining ambiguous corner — a
    /// committed attempt in which NO visible claim ever exceeded `F - 1`
    /// (instant joiner death before any peer this survivor can see received
    /// an input) — takes the abort arm: serving is still byte-identical
    /// (every committed peer's re-drop rolls its frozen value to the same
    /// `F - 1` phantom = the pre-reopen value, and the freeze frames
    /// converge by the ordinary gossip min), but this survivor's `f0` claims
    /// are filtered by the committed peers' armed floors, which can pin
    /// their confirmed fold at `F - 1` — fail-toward-stall, never desync;
    /// closing it needs per-slot reactivation epochs (the tracked
    /// session-31/32 wire item).
    ///
    /// A PRE-reopen pending is deliberately left untouched: the slot is
    /// still in the reserved shape and the coordinator's abort timeline owns
    /// the attempt (the `Event::Disconnected` reserved-slot branch swallows
    /// the event); if the coordinator is also gone, the pre-reopen pending is
    /// supersedable by any future directive, so nothing wedges.
    ///
    /// The window between a coordinator death and the joiner endpoint's
    /// death — during which the pending is held and directives for the
    /// handle stay blocked — is inherent to R4 (a survivor never guesses a
    /// pending attempt's outcome). Bounding it is the chunk-N4
    /// joiner-teardown contract: a joiner that loses its coordinator must
    /// tear down its survivor channels (or simply stop sending) so this
    /// close fires via the ordinary endpoint timeout.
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

    /// Closes a REOPENED pending reactivation before a user-initiated
    /// disconnect/removal touches the attempt's joiner (session-33 round-3
    /// review Finding 2) — the public [`disconnect_player`](Self::disconnect_player)
    /// and [`remove_player`](Self::remove_player) entry points call this
    /// first whenever the kicked handle's address is the pending attempt's
    /// joiner address.
    ///
    /// Without the close-first, the kick would freeze the reopened slot at
    /// its LOCAL RECEIPT — which a legal pre-commit joiner input leak can
    /// have raised to `>= F` — while `pending_reactivation` stayed held: an
    /// unmodeled freeze source minting a `{disconnected, >= F}` claim in a
    /// possibly-ABORTED world (the exact claim the
    /// [`npeer_attempt_commit_evidence`](Self::npeer_attempt_commit_evidence)
    /// induction proves cannot otherwise exist), poisoning other survivors'
    /// close discrimination, and leaving a frozen slot under a held pending
    /// (a later implied-commit close would re-seed a slot the user
    /// explicitly removed).
    ///
    /// The close discriminates the unheard outcome with the same evidence
    /// read as the joiner-endpoint-death close; the caller then applies the
    /// user's request to the post-close state. After an abort-arm close the
    /// slot is back in the reserved/dropped pre-attempt shape, so the kick
    /// reports it already disconnected/removed — the user's intent (this
    /// player is gone) already holds. After a commit-arm close the slot is
    /// live and the kick proceeds as the committed era's ordinary
    /// user-driven drop (whose freeze frame is `>= F - 1`, the genuine
    /// committed-era class the merge floor theorem covers). Every other
    /// shape is byte-identical to the unguarded behavior: no pending, a
    /// pending for a different joiner address, or a PRE-reopen pending
    /// (the slot is still frozen/disconnected, so the existing
    /// already-disconnected guards fail the call closed before any state
    /// changes).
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

    /// N-peer activation-frame sanity predicate, shared by directive
    /// ACCEPTANCE and both REOPEN sites (session-33 round-4 review
    /// Finding 1): returns `true` iff `frame` is a real frame strictly past
    /// the slot's frozen bound, this session's instantaneous confirmed fold,
    /// and the sync layer's discard high-water — i.e. reopening the slot at
    /// `frame` cannot reposition the queue into history this session already
    /// confirmed or discarded.
    ///
    /// Why re-checking at REOPEN time is load-bearing and not redundant: the
    /// acceptance-time check is protected by the coordinator's pause (no
    /// inputs at/past `F` until the commit, and the commit requires this
    /// survivor's ack) — but the pause also ends at the ABORT, and abort
    /// delivery to a PRE-reopen survivor is best-effort only (the announcer's
    /// bounded resend burst; the survivor re-ack convergence loop arms only
    /// after the reopen). A pre-reopen survivor that misses `JoinAborted`
    /// keeps the pending held while its confirmed fold legitimately crosses
    /// `F` (the frozen slot folds `None`: locally disconnected, joiner
    /// endpoint reserved-excluded, every live claim disconnected — byte-safe
    /// by itself). A LATE reopen (the joiner<->survivor handshake completing
    /// after the abort) would then reposition the queue below confirmed
    /// history and arm `disconnect_frame = F`, after which `adjust_gamestate`
    /// re-targets a discarded state every advance — a probe-confirmed
    /// permanent wedge (`SynchronizedInputsFailed` on every advance; before
    /// #900, then `WrongSavedFrame` forever, unhealed by the eventual restore). The reopen-time re-check
    /// turns that into a fail-closed cancel.
    #[cfg(feature = "hot-join")]
    pub(super) fn npeer_activation_frame_is_sane(&self, frame: Frame, frozen_bound: Frame) -> bool {
        !frame.is_null()
            && frame.as_i32() >= 0
            && frame > frozen_bound
            && frame > self.confirmed_frame_fold()
            && frame > self.sync_layer.last_confirmed_frame()
    }

    /// Validates and applies a `ReactivateSlot{h, F}` directive (fail-closed:
    /// anything suspicious is ignored with a violation and no state change).
    #[cfg(feature = "hot-join")]
    pub(super) fn handle_reactivate_directive(
        &mut self,
        sender: &T::Address,
        directive: &crate::network::messages::ReactivateSlot,
    ) {
        let handle = PlayerHandle::new(directive.handle);
        let frame = directive.frame;

        // A serving coordinator owns its reserved slots' lifecycle; it never
        // takes reopen directives from the mesh.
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
        // The slot must be a remote player (its owner is the joiner address).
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
        // The joiner cannot direct its own slot's reactivation — only a
        // coordinator (a different peer) carries that authority.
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

        // Duplicate / conflicting attempt handling.
        if let Some(pending) = &self.hot_join.pending_reactivation {
            let matches = pending.handle == handle
                && pending.frame == frame
                && pending.coordinator_addr == *sender;
            if matches {
                // Duplicate directive: re-ack if already reopened (ack-loss
                // tolerance); otherwise the rearm/reopen is already in motion.
                if pending.reopened {
                    let coordinator = pending.coordinator_addr.clone();
                    if let Some(endpoint) = self.player_reg.remotes.get_mut(&coordinator) {
                        endpoint.send_reactivate_slot_ack(handle.as_usize(), frame, false);
                    }
                }
                return;
            }
            // A different attempt while one is pending. A NOT-yet-reopened
            // pending attempt may be superseded by (a) a STRICTLY NEWER
            // directive from the SAME coordinator (it aborted the previous
            // attempt and opened a retry — its abort may have been lost; the
            // coordinator is the attempt's authority, and R3 makes its
            // activation frames strictly monotone across attempts, so
            // `frame > pending.frame` is exactly the genuine-retry test — a
            // delayed duplicate of an OLDER attempt re-validating here would
            // reopen a frame whose lifecycle messages no longer exist) or
            // (b) a DIFFERENT sender's directive once the pending
            // coordinator's endpoint is gone (takeover). A stale
            // same-coordinator duplicate stays frame-ordered even when that
            // coordinator has since died — R3's monotonicity is a property of
            // the sender, not of its liveness.
            //
            // A REOPENED attempt is normally closed only by its own lifecycle
            // messages (whose delivery the re-ack loop makes reliable) — with
            // ONE exception: a strictly-newer directive from the same
            // coordinator PROVES the pending attempt already concluded
            // (one-join-at-a-time means the coordinator cannot be serving a
            // second attempt while the first is open, and R3 orders them), so
            // the survivor missed the lifecycle close (e.g. it was lost and
            // the new serve destroyed the post-serve responder). The unheard
            // outcome is discriminated by the CAP THEOREM — see
            // `npeer_attempt_commit_evidence` for the two evidence legs
            // (confirmed history, gossip freeze-frame), their soundness, the
            // honest residuals, and why input-receipt terms (local
            // `last_frame` / CONNECTED claims `>= F`) are deliberately NOT
            // evidence (a legal pre-commit joiner leak produces them in
            // aborted worlds too). No cache-resetting rearm can be in flight
            // here (the single pending slot blocks every other directive
            // while it is held).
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
                // Fall through: the new directive is validated freshly below
                // (after an implied COMMIT the slot is live, so the
                // frozen/disconnected gate fail-closed-rejects it until the
                // mesh's genuine re-drop lands and a retransmit re-arrives).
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

        // A directive its sender already aborted: it arrived reordered behind
        // the outcome, which this survivor acked as concluded, so the
        // coordinator no longer awaits it here (#1090). It runs after the
        // pending-attempt handling, so a newer directive still concludes a
        // pending attempt whose own outcome was lost.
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

        // Stale-straggler guard: a directive at or below the highest CLOSED
        // attempt frame for this handle is a delayed duplicate of a concluded
        // attempt (the coordinator re-sends directives every poll while a
        // serve is open). Accepting it would reopen an attempt whose
        // lifecycle messages no longer exist anywhere. R3 monotonicity makes
        // every genuine new attempt strictly newer.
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

        // The slot must currently be frozen + disconnected (a dropped/reserved
        // slot) — reopening a live slot would corrupt confirmed history.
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
        // F sanity: must be a real frame strictly past the slot's frozen
        // bound and this survivor's confirmed frame (the cap guarantees the
        // latter for an honest coordinator; violating either would rewrite
        // committed history). `confirmed_frame()` is instantaneous and can
        // transiently DIP below the discard high-water during endpoint-cache
        // churn, so the sync layer's assigned `last_confirmed_frame` — the
        // frame whose history may already be discarded — is floored too
        // (defense-in-depth against a buggy/hostile coordinator timing a
        // directive into a dip; an honest coordinator's F clears both by the
        // cap argument). Honest limit of the defense (session-33 round-2
        // review): `last_confirmed_frame` is itself ASSIGNED from the dipped
        // instantaneous read on every advance (`set_last_confirmed_frame`),
        // not max-held, so a coordinator that times a directive into a
        // multi-advance dip can shrink this floor too — the residue is
        // byzantine-coordinator-only (an honest coordinator's F clears any
        // true high-water by the cap argument regardless). The shared
        // predicate (`npeer_activation_frame_is_sane`) is RE-CHECKED at both
        // reopen sites: this acceptance-time pass holds only while the
        // coordinator's pause does, and the pause also ends at the abort
        // (session-33 round-4 review Finding 1).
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

        // Pre-attempt freeze-convergence gate (session-33 round-5 review
        // Finding 1): everything in the attempt machinery quantifies over a
        // single mesh-agreed pre-attempt freeze `(f0, v0)` — the bound clamp's
        // byte-safety proof, the abort restore, the reactivation floor, the
        // evidence induction — but survivors routinely freeze a dying peer's
        // slot at DIFFERENT frames, and the freeze-frame convergence re-adjust
        // (`update_player_disconnects` -> mine-down + frozen-value re-roll +
        // gap re-simulation) is what creates the agreement. Accepting a
        // directive before this survivor's freeze has converged would let the
        // held pending suspend that very mechanism (the fold shield) while the
        // slot goes mesh-agreed-excluded — after which this survivor's
        // confirmed fold crosses the un-converged gap carrying receipts no
        // other peer serves (silent confirmed-state divergence), and the
        // deferred mine-down later targets already-confirmed history (the
        // `WrongSavedFrame` wedge). Fail closed instead, with no pending and
        // no closed-attempt high-water: the coordinator re-sends the directive
        // every poll, and the generic (pending-free) re-adjust runs in the
        // very next `advance_frame` once the lagging claim lands — the gate
        // self-heals in about one round-trip. Convergence here means: no
        // running fold-visible endpoint still claims the slot CONNECTED (its
        // freeze would be unknown), and no folded DISCONNECTED claim sits
        // BELOW the local freeze frame (this survivor's own re-adjust is
        // owed). A folded claim ABOVE the local freeze is fine — that peer
        // owes its own re-adjust, which the directive/serve gates on ITS side
        // cover. An empty fold passes vacuously (the N == 2 post-drop shape,
        // mirroring the mesh-agreed arm of the confirmed fold), and so does a
        // NULL local freeze: NULL is the global minimum by definition — no
        // hidden freeze can undercut it, so this survivor's history for the
        // slot is already the convergence target.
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
                // The joining endpoint reports its OWN slot connected. That
                // self-claim says nothing about the pre-attempt freeze, and a
                // replacement whose handshake completes before the directive
                // arrives would otherwise make this gate reject every retry
                // forever (the 4-player periodic-hot-join soak stalled here).
                if addr == &joiner_addr {
                    continue;
                }
                let claim = endpoint.peer_connect_status(handle);
                // A connected claim ABOVE this survivor's own freeze is stale
                // pre-freeze gossip from an endpoint that is itself ahead: it
                // cannot undercut the local freeze, and that endpoint's own
                // directive gate still requires it to be locally frozen
                // before it can reopen. Only a connected claim at or below the
                // local freeze (including a NULL default, which carries no
                // freeze evidence at all) blocks convergence.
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

        // Re-arm the joiner endpoint when it is terminal (same-address rejoin,
        // exactly like the coordinator's `rearm_dropped_slot_for_rejoin`); a
        // Running or still-synchronizing endpoint is left alone (rearming a
        // live channel would reset a working handshake).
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

        // While the attempt is pending (slot not yet live), treat the joiner
        // endpoint as reserved: it is excluded from the confirmed-frame and
        // disconnect-convergence folds (its freshly reset `{connected, NULL}`
        // status cache would otherwise pin this survivor's confirmed frame at
        // NULL), its `Event::Disconnected` is swallowed (the coordinator's
        // abort timeline owns a dying joiner pre-reopen), and its sync-timeout
        // event is suppressed — exactly the build-time reserved-slot shape.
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

    /// Progresses the pending reactivation: once the joiner endpoint is
    /// `Running`, reopen the slot at `F` and ack the coordinator. Reopening is
    /// gated on the live channel so the survivor never goes "real" on a slot it
    /// cannot receive inputs for (Agreement B).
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

        // Re-validate F against CURRENT confirmed history before any
        // mutation (session-33 round-4 review Finding 1): the acceptance-time
        // F-sanity was protected by the coordinator's pause, but the pause
        // also ends at the ABORT, and a pre-reopen survivor that missed
        // `JoinAborted` (bounded resend burst; the re-ack loop arms only
        // after the reopen) keeps this pending held while its confirmed fold
        // legitimately crosses `F` (the frozen slot is excluded from the
        // fold). Reopening now would reposition the queue below
        // already-confirmed/discarded history and arm a forced re-simulation
        // from `F` that `adjust_gamestate` can never satisfy — a permanent
        // wedge (probe-confirmed: `SynchronizedInputsFailed` on every advance;
        // before #900, then `WrongSavedFrame` forever). Fail closed instead: cancel the attempt
        // exactly like the reactivate-failure arm below (slot stays frozen
        // AND reserved; no closed-attempt high-water — a live retry directive
        // at a genuinely newer F re-validates from this reserved shape, and a
        // stale-(h, F) duplicate re-fails acceptance F-sanity).
        //
        // Cancelling here is provably safe in BOTH worlds: this path runs
        // only while `!pending.reopened`, i.e. BEFORE this survivor's
        // reopen-ack, and the coordinator's commit barrier requires every
        // live survivor's ack — so the attempt cannot have committed
        // anywhere. The world is either still open (the serve then aborts on
        // its own Phase-4 timeout without our ack) or already aborted; a
        // cancelled pre-ack attempt strands nothing. The only other shape is
        // the pre-existing documented commit-after-prune divergence (the
        // coordinator pruned this survivor's pending ack mid-serve), where
        // this survivor's history has already diverged and staying frozen is
        // strictly safer than reopening into its own confirmed history.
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

        // The ack certifies that the joiner will receive this survivor's
        // inputs from `F`: the coordinator commits once every survivor acked,
        // and a joiner missing this survivor's window can never confirm past
        // `F`, which pins the whole mesh while ordinary traffic keeps every
        // link alive (#953). Plan the backfill before mutating anything, and
        // refuse the attempt if the window cannot be queued (a
        // `pending_output_limit` below the window this survivor advanced
        // under the pause cap). The slot stays frozen and reserved, exactly
        // as before the reopen; without this survivor's ack the serve
        // aborts on its own timeout and the joiner may retry. The plan is
        // queued after the reopen, below, so the flush carries the reopened
        // slot's status.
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
            // Should-never-happen (validated at directive time): fail closed by
            // cancelling the attempt — the slot stays frozen/reserved (and
            // deliberately RESERVED: the rearmed-Running joiner endpoint must
            // remain excluded from the confirmed/disconnect folds, exactly as
            // after a pre-reopen abort), and the coordinator's serve aborts on
            // its own timeout. No closed-attempt high-water is recorded here:
            // the attempt is still OPEN on the coordinator, whose per-poll
            // directive retransmit may legitimately retry the same `(h, F)`
            // from this reserved shape — recording would block that retry.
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
        // Arm the pre-activation serving floor: unlike the wait-gated
        // coordinator, nothing gates a survivor's receipt at reopen — a
        // late-arriving misprediction below F (or a lagging spectator/replay
        // flush) legitimately asks for pre-activation frames afterwards, and
        // they must present exactly as the pre-reopen simulation presented
        // them. See `SyncLayer::set_reactivation_floor`.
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
        // The slot is live again: hand it back to the normal machinery (the
        // joiner endpoint re-enters the folds, and a joiner endpoint dying
        // post-reopen is handled by the ordinary graceful-drop path).
        self.hot_join.reserved_slots.remove(&handle);
        // Force a re-simulation from F (session-33 review Finding 1): unlike
        // the paused coordinator, this survivor kept advancing under the cap
        // and has typically SIMULATED frames >= F with the frozen value. The
        // reset blanked the queue's prediction episode, so without an armed
        // rollback the joiner's real inputs from F are stored but never
        // COMPARED (`add_input` only compares against an open episode) — the
        // speculation would be kept forever, silently diverging from peers
        // that simulate F.. with the real inputs. The armed rollback
        // re-simulates F..current with the episode-anchored frozen prediction
        // (byte-identical values — `last_confirmed_input` is preserved) and
        // leaves an episode at F, so the real inputs are compared and
        // reconciled. Mirrors the coordinator commit and the abort restore.
        self.disconnect_frame = if self.disconnect_frame.is_null() {
            frame
        } else {
            std::cmp::min(self.disconnect_frame, frame)
        };
        // Un-stick this survivor's cached (sticky-disconnected) views of the
        // reopened slot — see `reset_reactivated_slot_gossip`. (Between this
        // reopen and the commit, a not-yet-reopened survivor's gossip can
        // re-stick them; the commit-receipt re-seeds.) SeedOnly: this reopen
        // is PRE-commit — the merge reactivation floor must not arm before
        // commit evidence, or an aborted attempt would leave the floor
        // filtering the mesh's genuine f0 drop gossip forever and pin this
        // survivor's confirmed frame at F - 1 (session-33 round-2 review
        // Finding 1). The pending shield covers this window instead.
        self.reset_reactivated_slot_gossip(handle, frame, &joiner_addr, FloorArming::SeedOnly);

        // Chunk N4: hand the joiner this survivor's own inputs for the
        // activation window [F, current) — they were simulated before the
        // joiner channel existed, so the organic send stream starts too late
        // and the joiner could never confirm past F without them. Must happen
        // before (or with) the ack: the ack is what lets the coordinator
        // commit the joiner into needing this stream.
        if !self.apply_joiner_backfill(&joiner_addr, backfill) {
            // Should-never-happen: nothing since the plan removes the
            // endpoint. Never ack an undeliverable window: undo the reopen
            // and refuse, as if the plan had failed.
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

    /// Tells a lifecycle message's sender that nothing for `(handle, frame)`
    /// is pending here any more, so it can stop re-sending the outcome
    /// (#1084). Every such message is acknowledged, duplicates included, so
    /// the next resend answers a lost acknowledgment. The coordinator awaits
    /// survivors only, so a joiner's copies of its own attempt go unanswered.
    /// Defensive: never acknowledges while the attempt it names is still
    /// pending here (every matching handler clears it today).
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

    /// Applies a `JoinCommitted{h, F}`: a matching one completes the pending
    /// attempt (the slot stays live). Stale/mismatched ones are ignored.
    #[cfg(feature = "hot-join")]
    pub(super) fn handle_join_committed_directive(
        &mut self,
        sender: &T::Address,
        body: &crate::network::messages::JoinCommitted,
    ) {
        let Some(pending) = &self.hot_join.pending_reactivation else {
            // Normal: the coordinator re-sends the lifecycle message several
            // times; every resend after the first lands here.
            self.metrics.record_hot_join_lifecycle_message_ignored();
            return;
        };
        let matches = pending.handle.as_usize() == body.handle
            && pending.frame == body.frame
            && pending.coordinator_addr == *sender;
        if !matches {
            // Chunk-N5 noise downgrade (S34 residual 5): an own-handle
            // lifecycle straggler of this session's OWN concluded join
            // attempt at or below its activation frame is structurally
            // ignorable — a pending can never reference the local slot
            // (`handle_reactivate_directive` rejects non-remote slots), and
            // no later own-slot attempt can exist while the mesh holds this
            // session live. The coordinator legitimately re-sends the
            // lifecycle close several times; during a LATER attempt's
            // pending window those resends land here, one bounded Warning
            // each pre-downgrade. Own-handle frames ABOVE the own
            // activation (forged/ghost) keep Warning severity.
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
            // The commit barrier requires our ack, so a matching commit
            // without a local reopen means the coordinator (or the channel)
            // misbehaved. Reopen now anyway: staying frozen while the mesh
            // commits the slot live would let our confirmed history diverge
            // (the gossip-min barrier would confirm frozen values for frames
            // other peers confirm as real); reopening at worst stalls us until
            // the joiner's inputs arrive. Stall over desync.
            let handle = pending.handle;
            let frame = pending.frame;
            let frozen_bound = pending.pre_freeze_status.last_frame;
            // ... UNLESS the activation frame is no longer past this
            // session's confirmed history (session-33 round-4 review
            // Finding 1: an aborted-unheard pre-reopen survivor legitimately
            // confirms past F). A defensive reopen at a stale F would
            // reposition the queue below confirmed/discarded history and
            // permanently wedge the session (the probe's `WrongSavedFrame`
            // loop) — strictly worse than any stall. The claimed commit is
            // untrusted here by construction (a genuine commit is impossible
            // without our ack; the only honest-world shape is the documented
            // commit-after-prune divergence, where the divergence already
            // happened and staying frozen is strictly safer). Cancel
            // fail-closed: slot stays frozen AND reserved, no closed-attempt
            // high-water (any stale-(h, F) straggler re-fails acceptance
            // F-sanity; a genuinely newer directive re-validates fresh).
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
                // Should-never-happen (handle pre-validated). The slot stays
                // frozen AND deliberately reserved — the rearmed-Running
                // joiner endpoint must remain excluded from the
                // confirmed/disconnect folds (un-reserving would let its
                // caches pin this survivor's confirmed frame), and a future
                // directive re-validates from this exact reserved shape. No
                // closed-attempt high-water is recorded here either: the
                // serve may still be open coordinator-side, and its per-poll
                // directive retransmit may legitimately retry the same
                // `(h, F)` from this reserved shape.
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
            // Same forced re-simulation from F as `progress_pending_reactivation`
            // (Finding 1): this survivor too may hold frozen-value speculation
            // for frames >= F that must be compared against the joiner's real
            // inputs.
            self.disconnect_frame = if self.disconnect_frame.is_null() {
                frame
            } else {
                std::cmp::min(self.disconnect_frame, frame)
            };
            // Chunk N4: same activation-window backfill as the normal reopen —
            // a defensively-reopened survivor also owes the joiner its inputs
            // from F (see `backfill_joiner_pending_inputs`). A commit that
            // reaches a never-acked survivor is the commit-after-prune
            // corner, where this survivor's history has already diverged; a
            // failed backfill is reported by the helper, and refusing the
            // commit now would only add a second divergence.
            let _window_covered = self.backfill_joiner_pending_inputs(&pending_joiner_addr, frame);
        }
        // Re-seed the cached views at the commit: between this survivor's
        // reopen and the commit, a not-yet-reopened survivor's disconnected
        // gossip may have re-stuck them (the merge is sticky-disconnected).
        // The receipt is this survivor's commit evidence: the merge
        // reactivation floor arms here (and not at the reopen above).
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
        // The attempt is closed: arm the stale-straggler guard against the
        // directive duplicates still in flight.
        self.record_closed_npeer_attempt(handle, frame);
    }

    /// Applies a `JoinAborted{h, F}`: a matching one cancels the pending
    /// attempt — restoring the pre-reopen frozen state if the slot was already
    /// reopened. Stale/mismatched ones are ignored.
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
            // Own-attempt straggler downgrade — see the identical arm in
            // `handle_join_committed_directive` for the full argument.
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
                // The pending attempt's coordinator aborted a strictly later
                // attempt, so it concluded the pending one (one serve at a
                // time, and R3 makes its attempts' frames strictly increase):
                // its outcome was lost. Conclude it now, as a strictly newer
                // directive from the same coordinator would (#1108), rather
                // than wait for that directive or the unheard close. A
                // higher commit needs no such arm: the coordinator commits
                // only after this survivor acked the later attempt, which
                // would have replaced this one.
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
                    // This survivor never acked it, so it aborted. Record it as
                    // a matched abort would: the abort names another slot or
                    // frame, so its own record does not cover the dropped
                    // attempt's stale directive.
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
        // The attempt is closed: arm the stale-straggler guard against the
        // directive duplicates still in flight.
        self.record_closed_npeer_attempt(handle, frame);

        if !reopened {
            // Pre-reopen abort: nothing was mutated besides the rearm and the
            // reserved-slot membership. Keep both — the slot remains in the
            // exact build-time reserved shape (frozen queue, disconnected
            // status, re-synchronizable endpoint, reserved membership), ready
            // for the joiner's retry.
            return;
        }

        // Post-reopen abort: restore the slot to its pre-reopen reserved
        // state (captured frozen value, verbatim status, reserved membership,
        // forced re-simulation from F) — see the shared helper.
        self.restore_pre_reopen_frozen_state(handle, frame, pre_freeze_status, pre_freeze_input);
        // The reopen started this survivor's input stream to the joiner with
        // its activation-window backfill. The coordinator's abort is final,
        // so the joiner never applied this attempt's snapshot: it acked none
        // of the stream and retries from the same session. Discard the stream
        // so the endpoint is unstarted again and withholds inputs until the
        // retry's reopen backfills from its own activation frame (#1057).
        // Kept, it grew one frame per advance across the coordinator's
        // doubling retry backoff and overflowed `pending_output_limit`,
        // stranding the joiner (#1074). An acknowledged stream is kept.
        self.discard_unacked_joiner_stream(&joiner_addr);
    }

    /// Discards this survivor's input stream to an aborted attempt's joiner
    /// if the joiner acked none of it, leaving the endpoint unstarted until
    /// the retry's reopen backfills from its own activation frame (#1074).
    /// Shared by the lifecycle abort and the implied abort close.
    #[cfg(feature = "hot-join")]
    fn discard_unacked_joiner_stream(&mut self, joiner_addr: &T::Address) {
        if let Some(endpoint) = self.player_reg.remotes.get_mut(joiner_addr) {
            if endpoint.last_acked_input_frame().is_null() {
                endpoint.clear_pending_output();
            }
        }
    }

    /// Joiner side of hot-join: once synchronized with the host, request a
    /// snapshot; when one arrives, apply it **idempotently** (buffering the
    /// `LoadGameState`), ack it, fix up connection status, and transition to
    /// `Running`. After applying, it re-sends the ack for a bounded number of
    /// polls so an ack lost in flight does not wedge the host's serve.
    ///
    /// Idempotent apply: a duplicate snapshot arriving after the transition to
    /// `Running` (the host re-sends until it sees an ack — see
    /// [`poll_hot_join_host`](Self::poll_hot_join_host)) is **not** re-applied;
    /// the joiner simply re-acks the already-applied frame and ignores the body.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_hot_join_joiner(&mut self) {
        let Some(joiner) = self.hot_join.joiner.as_ref() else {
            return;
        };
        // The N-peer mesh joiner runs the chunk-N4 buffer-then-apply
        // lifecycle; the 2-peer flow below is behaviorally identical to its
        // pre-N4 shape except for one added fail-closed guard (the N-peer
        // serve-shape reject below) — the pending-request and checksum-reroot
        // plumbing was relocated, not changed.
        if joiner.npeer {
            self.poll_hot_join_joiner_npeer();
            return;
        }
        // A halt-closed session must never transition to Running via a buffered
        // late snapshot. The confirmed ceiling is permanently frozen and
        // rebuilding the session is the only recovery boundary.
        if self.halt_confirmed_ceiling.is_some() {
            return;
        }
        let host_addr = joiner.host_addr.clone();
        let local_handle = joiner.local_handle;
        let applied_frame = joiner.applied_frame;

        // While still HotJoining, request a snapshot once the host endpoint is
        // synchronized (protocol Running). Re-send each poll until a snapshot
        // arrives to tolerate loss; `send_join_request` is a no-op unless Running.
        if self.state == SessionState::HotJoining {
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&host_addr) {
                if endpoint.is_running() {
                    endpoint.send_join_request(local_handle.as_usize());
                }
            }
        }

        // Drain a received snapshot, if any.
        let snapshot = self
            .player_reg
            .remotes
            .get_mut(&host_addr)
            .and_then(UdpProtocol::take_received_snapshot);

        // Once the snapshot is applied (`applied_frame` is `Some`, set in lockstep
        // with the transition to `Running`), this block is the SOLE ack-send site
        // and the function returns here without ever re-applying — a duplicate
        // snapshot is idempotently dropped. Keeping a single send site makes a
        // same-poll double-ack structurally impossible:
        //
        // - A (duplicate) snapshot arriving here proves the host has not yet seen
        //   our ack, so it re-arms the bounded resend budget.
        // - The bounded resend then sends at most ONE ack this poll, stopping once
        //   the host clearly received it (we observe host inputs for frames >= F,
        //   i.e. confirmed_frame >= F) or the resend budget is spent.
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

        // Not yet applied (still `HotJoining`): a snapshot is required to proceed.
        let Some(snapshot) = snapshot else {
            return;
        };

        // Serve-shape discrimination (chunk N4), fail closed: bridge inputs
        // and per-slot statuses are the N-peer serve shape (snapshot.frame ==
        // S, the joiner must bridge), which this 2-peer apply path has no
        // semantics for — applying the state at `frame` and going real from
        // it would be off by one frame mesh-wide. A correct 2-peer host never
        // sends either field; reject and ignore.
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

        // Adopt the host's full bounded basis so post-join checksum reports
        // describe the same history basis for every frame, including rewrite
        // floors above the snapshot frame. Local rewrite events after the
        // snapshot add to this base.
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

        // Import the snapshot's certified membership exclusions. The joining
        // slot itself is live and is removed from the exclusion set.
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

        // Ack the loaded frame so the host reactivates + emits PeerJoined, and
        // resume input processing now that the activation frame is known. The
        // host queues its inputs from F when it commits (the joiner never acked
        // while HotJoining, so the host trimmed none of them). An Input it sent
        // before that can start past F and arrive first, when the host's
        // endpoint started running after F, as sparse saving or a host input
        // delay of at least 4 allows: the endpoint holds that one back until
        // the stream from F arrives (#1045).
        //
        // MINOR-1: `defer_input_processing` was set on every joiner remote at
        // build time but is cleared here only on the host endpoint. That is
        // correct *only* in the 2-peer joiner role this path serves (its
        // joiner has exactly one remote — the host). The N-peer joiner role
        // never reaches this path: its own apply site
        // (`apply_buffered_npeer_snapshot`) un-defers ALL remote endpoints
        // (audit finding F1).
        if let Some(endpoint) = self.player_reg.remotes.get_mut(&host_addr) {
            endpoint.resume_input_processing_from(activation_frame);
            endpoint.send_state_snapshot_ack(activation_frame);
        }

        // Set every slot's connection status consistent with the seek: all players
        // are connected with last_frame = F - 1 (matching the joiner's sought
        // last_confirmed_frame). The joiner now contributes real inputs for its
        // own slot from F onward; the host slot is confirmed up to F-1 already.
        let baseline = safe_frame_sub!(
            activation_frame,
            1,
            "P2PSession::poll_hot_join_joiner baseline"
        );
        for status in &mut self.local_connect_status {
            Self::arm_status_epoch(status, false);
            status.last_frame = baseline;
        }

        // Re-root desync-detection checksum sending onto the HOST's global
        // interval grid. Checksum comparison is by exact frame-number match
        // (`compare_local_checksums_against_peers` looks up `remote_frame` verbatim
        // in `local_checksum_history`), and the host (running from frame 0) only
        // ever sends/stores checksums at multiples of `interval`
        // (`check_checksum_send_interval`: first send at `interval`, then
        // `last_sent_checksum_frame + interval`). The joiner MUST land on that same
        // grid or the two never share a frame and desync detection is silently
        // disabled on the hot-join path.
        //
        // `check_checksum_send_interval` computes the next send as
        // `last_sent_checksum_frame + interval`, so to make the joiner's first
        // post-join send land on the first grid boundary >= F we set
        // `last_sent_checksum_frame = first_send - interval`:
        //   next_boundary = smallest multiple of interval >= F
        //   first_send    = max(next_boundary, interval)  // host never sends < interval
        //   anchor        = first_send - interval         // >= 0, never NULL/negative
        // F == 0 (or any F <= interval) clamps to `first_send = interval`, matching
        // the host (which never sends a checksum for frame 0). Only applied when
        // desync detection is On with interval >= 1.
        self.reroot_checksum_grid_for_hot_join(activation_frame);

        // Re-base the spectator flush cursor at the LOADED frame (chunk N5,
        // S34 residual 6). The joiner's layer holds nothing below the loaded
        // snapshot frame (the 2-peer apply repositions every queue at `F` =
        // `snapshot.frame` and is real from it), but `next_spectator_frame`
        // still sat at its build-time 0 — so a joiner with its OWN
        // spectators tried to flush `confirmed_inputs(0)` on the first
        // normal-path advance, got `NoConfirmedInput`, and the error
        // propagated out of EVERY subsequent `advance_frame` (the cursor
        // never moves past the unservable frame — a permanent wedge). The
        // loaded frame is the earliest frame the joiner can serve
        // byte-correctly, and the correct stream base for any
        // snapshot-anchored consumer. (A stock `SpectatorSession` anchors at
        // frame 0 and cannot consume a mid-game stream — that pre-existing
        // limitation is unchanged; this keeps the JOINER itself live and its
        // stream protocol-correct from the base.) Same base rule as the
        // N-peer apply (`apply_buffered_npeer_snapshot`), in this role's
        // frame terms: there the loaded frame is `S`.
        self.next_spectator_frame = activation_frame;

        // Buffer the LoadGameState so it is returned as the sole request on the
        // next advance_frame (the user restores the received state BEFORE any
        // AdvanceFrame), record the applied frame + arm the bounded ack-resend,
        // then go Running.
        let ack_resends = self.hot_join.ack_resends;
        if let Some(joiner) = self.hot_join.joiner.as_mut() {
            joiner.pending_requests.push(load);
            joiner.applied_frame = Some(activation_frame);
            joiner.ack_resends_remaining = ack_resends;
        }
        self.state = SessionState::Running;
        self.record_hot_join_activation();
    }

    /// Re-roots the joiner's checksum-send anchor onto the host grid at apply
    /// time — shared by the 2-peer and N-peer apply sites; see the comment at
    /// the 2-peer call site (`poll_hot_join_joiner`) for the full derivation.
    /// `activation_frame` is the frame the joiner is real from (`F`).
    #[cfg(feature = "hot-join")]
    pub(super) fn reroot_checksum_grid_for_hot_join(&mut self, activation_frame: Frame) {
        if let DesyncDetection::On { interval } = self.desync_detection {
            if interval >= 1 {
                let f = activation_frame.as_i32().max(0);
                let iv = checksum_interval_frame_delta(interval).max(1);
                // Smallest multiple of `iv` that is >= `f` (ceil division;
                // i32::div_ceil is unstable, so compute it directly). All terms are
                // non-negative and `saturating_*` keeps it overflow-safe even for an
                // extreme `interval`/`f`.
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

    /// N-peer joiner side of hot-join (chunk N4 — the Session-18 design's
    /// late-apply lifecycle, §5, and bridge frame, §8). One poll step:
    ///
    /// 1. While the own attempt is MID-FLIGHT (pre-apply): drain the
    ///    coordinator endpoint's snapshot + lifecycle slots (every poll,
    ///    BEFORE `poll_npeer_survivor`'s unconditional drain would eat
    ///    them).
    /// 2. While un-buffered and `HotJoining`: keep re-sending `JoinRequest`.
    /// 3. On a valid snapshot (see
    ///    [`buffer_npeer_snapshot`](Self::buffer_npeer_snapshot) for the full
    ///    fail-closed validation set): BUFFER it (no apply, no
    ///    `LoadGameState`, the session stays `HotJoining` and `advance_frame`
    ///    keeps returning `NotSynchronized`) and start acking
    ///    `StateSnapshotAck(S)` every poll — the first ack feeds the
    ///    coordinator's commit barrier, every later one is the convergence
    ///    ping its post-serve responder answers (in BOTH outcomes) with one
    ///    more lifecycle resend, which is what makes a fully lost
    ///    `JoinCommitted`/`JoinAborted` burst recoverable. Buffering is
    ///    frame-MONOTONE (S34 fix round 1, CRITICAL-1(b)): a strictly newer
    ///    snapshot supersedes the buffer, a strictly older one is ignored,
    ///    and a snapshot of a tombstoned (already closed) attempt is
    ///    rejected.
    /// 4. A **matching** `JoinAborted{handle, F}` discards the buffer and
    ///    tombstones the attempt (retry from scratch — the layer is still
    ///    fresh, nothing user-visible was loaded); a **matching**
    ///    `JoinCommitted{handle, F}` applies it (see
    ///    [`apply_buffered_npeer_snapshot`](Self::apply_buffered_npeer_snapshot)).
    ///    Mismatched lifecycle messages are ignored fail-closed.
    /// 5. If the coordinator endpoint dies while buffered, tear the attempt
    ///    down (discard the buffer, tombstone the attempt): the lifecycle
    ///    close can never arrive, and the endpoint's own `Disconnected`
    ///    event is the app-facing signal — the same surface a 2-peer joiner
    ///    gets when its host dies.
    /// 6. Post-apply, the joiner-arm duties shrink to the late-sync backfill
    ///    toward endpoints that reached `Running` after the apply (see
    ///    [`poll_npeer_joiner_late_backfill`](Self::poll_npeer_joiner_late_backfill))
    ///    and draining-and-dropping SNAPSHOT retransmits of the concluded
    ///    attempt (the only snapshots this session can ever be sent — see
    ///    the post-apply contract comment in the body); no ack is ever
    ///    re-sent (the commit that triggered the apply proves the
    ///    coordinator consumed the ack). The `JoinCommitted`/`JoinAborted`
    ///    slots are deliberately NOT drained anymore (S34 fix round 3,
    ///    CRITICAL-R3): a completed joiner is an ordinary survivor for every
    ///    later attempt, so those messages belong to `poll_npeer_survivor`'s
    ///    handlers, which fail-closed-ignore stragglers of the own concluded
    ///    attempt.
    #[cfg(feature = "hot-join")]
    pub(super) fn poll_hot_join_joiner_npeer(&mut self) {
        let Some(joiner) = self.hot_join.joiner.as_ref() else {
            return;
        };
        // Torn down (see `teardown_npeer_joiner_terminal` for its callers):
        // the session is terminal — nothing is drained,
        // buffered, acked, or requested ever again (a late snapshot or
        // lifecycle straggler must not half-resurrect a session whose
        // teardown the app has already observed). See
        // [`JoinerState::torn_down`].
        if joiner.torn_down {
            return;
        }
        // A halt-closed session must never transition to Running via a buffered
        // late snapshot. The confirmed ceiling is permanently frozen and
        // rebuilding the session is the only recovery boundary.
        if self.halt_confirmed_ceiling.is_some() {
            return;
        }
        let host_addr = joiner.host_addr.clone();
        let local_handle = joiner.local_handle;
        let applied_frame = joiner.applied_frame;

        // Post-apply, this session's OWN attempt is concluded and — for every
        // LATER hot-join attempt (another slot dropping and rejoining) — this
        // session is an ordinary SURVIVOR (S34 fix round 3, CRITICAL-R3).
        // The coordinator's survivor-leg `JoinCommitted`/`JoinAborted` arrive
        // on exactly the single-slot endpoint state this arm used to
        // pre-drain and drop as "stale retransmits of the concluded attempt"
        // — a single-attempt assumption that deterministically ate every
        // later attempt's lifecycle close (eaten abort: the former joiner
        // kept the slot's pending while the mesh re-froze the slot — silent
        // divergence; eaten commit: the pending stuck forever, since the
        // mesh-wide commit means no future directive ever evidence-closes
        // it). So post-apply the lifecycle slots are LEFT for
        // `poll_npeer_survivor` (which runs after this arm in every
        // `poll_hot_join` and drains every remote unconditionally), keeping
        // its canonical handling order (directives → progress → committed →
        // aborted; a same-poll directive + lifecycle arrival is processed in
        // order). Discrimination is the survivor handlers' own fail-closed
        // `(handle, F, sender)` matching:
        // - a straggler of this session's own concluded attempt
        //   (`handle == local_handle`) can never match a pending reactivation
        //   (`handle_reactivate_directive` rejects non-remote slots, so a
        //   pending can never reference the LOCAL slot) and is counted and
        //   ignored with no state change — equivalent to the old drop;
        // - an own-handle message with a DIFFERENT frame would be a later
        //   attempt for this session's own slot, which cannot exist while it
        //   holds the slot live: the coordinator only serves frozen slots,
        //   and the own slot re-freezing mesh-wide means the mesh dropped
        //   this session (its endpoints die; a rejoin is a fresh session) —
        //   if one arrives anyway (forged/ghost), the same matching ignores
        //   it fail-closed;
        // - everything else is a genuine survivor-leg message for another
        //   slot's attempt and reaches the N3 pending-reactivation machinery.
        //
        // The SNAPSHOT slot stays drained-and-dropped here (S34 fix round 3,
        // MINOR-R3 contract note): a snapshot toward this session only ever
        // serves its OWN slot, which post-commit is live mesh-wide; a
        // re-serve would require the own slot to re-freeze, which cannot
        // happen on a live session (previous paragraph) — so a post-apply
        // snapshot is necessarily a stale in-flight retransmit of the
        // concluded attempt, and dropping it (so the single-slot protocol
        // state cannot rot) is correct.
        //
        // NO ack resend happens post-apply in the N-peer role (S34 fix
        // round 1, NIT resolution): the apply ran on `JoinCommitted`, which
        // proves the coordinator consumed the `StateSnapshotAck` (the commit
        // barrier requires it) and concluded the serve — nothing is ever
        // waiting on the ack again. (Round 1 carried a 2-peer-style bounded
        // resend arm here; it was dead in effect — `confirmed_frame() >= S`
        // holds from the apply's own stamping — and is deleted rather than
        // kept as a false comfort.)
        //
        // What else IS live post-apply: the late-sync backfill (discovered
        // finding F2). Any endpoint that was not yet Running at the apply
        // receives the joiner's own inputs `[F, last_added]` at its first
        // observed Running — without this, that survivor's input stream from
        // the joiner starts past `F` and its session-level sequence check
        // drops every input forever (a permanent mesh stall).
        if applied_frame.is_some() {
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&host_addr) {
                let _ = endpoint.take_received_snapshot();
            }
            self.poll_npeer_joiner_late_backfill();
            return;
        }

        // Pre-apply (mid-attempt): drain the coordinator endpoint's
        // single-slot hot-join state every poll so nothing rots (and so
        // `poll_npeer_survivor`, which runs after this in `poll_hot_join`
        // and drains every remote unconditionally, never consumes the
        // joiner's own lifecycle messages first — the mirror hazard of
        // CRITICAL-R3; mid-attempt, this session is not yet a survivor for
        // anything, see the multi-joiner residual for the mismatched-handle
        // drops below).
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

        // Teardown on coordinator loss (design §5; S33 residuals 1–2): while
        // buffered, the ONLY close signals are the coordinator's lifecycle
        // messages, which a dead coordinator can never deliver — waiting
        // forever would wedge the joiner. Death is the endpoint reaching a
        // TERMINAL protocol state (`Disconnected`/`Shutdown` — the
        // disconnect-timeout outcome) or vanishing; a merely-Synchronizing
        // endpoint is NOT dead (it is pre-handshake and could not have
        // delivered the snapshot in the first place).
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
                // Tombstone the torn-down attempt: in-flight retransmits of
                // its snapshot (ghosts of the dead coordinator) must not
                // re-buffer it.
                self.record_closed_joiner_attempt(buffered);
                return;
            }
        }

        // While HotJoining with no buffered snapshot: keep requesting (loss
        // tolerant; `send_join_request` is a no-op unless Running). While
        // buffered, requesting stops — the attempt is in its commit barrier.
        if self.state == SessionState::HotJoining && buffered_frame.is_none() {
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&host_addr) {
                if endpoint.is_running() {
                    endpoint.send_join_request(local_handle.as_usize());
                }
            }
        }

        // Buffer the first valid snapshot, monotone in the snapshot frame
        // (S34 fix round 1, CRITICAL-1(b)): R3 makes the coordinator's
        // snapshot frames strictly increase across attempts, so a strictly
        // NEWER frame is provably a newer attempt and supersedes the buffer
        // (the round-1 direction-blind `!=` ignore let a stale re-buffered
        // attempt block every later attempt forever), a strictly OLDER frame
        // is a stale retransmit, and a same-frame duplicate is
        // first-buffer-idempotent (the coordinator never recaptures at the
        // same S — S33 R5; the per-poll re-ack below already answers it).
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
                // A failed validation of the newer snapshot keeps the old
                // buffer (the helper rejects without clearing) — fail closed
                // toward the attempt we already acked.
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

        // Lifecycle closes, attempt-discriminated by (handle, F).
        if let Some(aborted) = aborted {
            self.handle_npeer_joiner_aborted(&aborted);
        }
        if let Some(committed) = committed {
            self.handle_npeer_joiner_committed(&committed);
        }

        // Re-ack cadence while (still) buffered — the loop that makes a lost
        // lifecycle burst recoverable: the coordinator's post-serve responder
        // answers each matching straggler `StateSnapshotAck` with one more
        // lifecycle resend (S33 residual 2). Each buffered poll also ages the
        // bounded buffered-attempt budget (chunk N5, S34 residual 2 — see
        // [`BufferedNPeerSnapshot::polls_buffered`]): on exhaustion, discard
        // the buffer, tombstone the attempt, and TEAR DOWN TERMINALLY (fix
        // round 1, MAJOR-1). An in-session retry was the original
        // conclusion and is unsound: the joiner cannot know whether the
        // never-heard close was the abort (slot still reserved — a retry
        // would happen to be served) or the COMMIT (this joiner already
        // acked, so the barrier may well have fired; the slot then left
        // `reserved_slots` and a resumed JoinRequest is silently ignored
        // while the committed-but-never-applying slot pins every survivor's
        // confirmed frame — a permanent, unsurfaced mesh-wide stall, since
        // the retrying joiner's own polling also keeps every endpoint
        // alive). The terminal teardown resolves both worlds the same way:
        // go dark, surface `Disconnected`, let the survivors' death
        // machinery recover the slot, rejoin with a fresh session.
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
                // Tombstone the abandoned attempt: stale retransmits of its
                // snapshot must never re-buffer it (the attempt's lifecycle
                // may already be concluded-and-forgotten coordinator-side) —
                // the CRITICAL-1(b) argument.
                self.record_closed_joiner_attempt(frame);
                self.teardown_npeer_joiner_terminal();
                return;
            }
            if let Some(endpoint) = self.player_reg.remotes.get_mut(&host_addr) {
                endpoint.send_state_snapshot_ack(frame);
            }
        }
    }

    /// Validates and buffers a received N-peer snapshot (no apply — design
    /// §5). Fail-closed, rejected-and-never-acked on: the wrong player
    /// count; a negative frame; a frame at or below the closed-attempt
    /// tombstone (a stale retransmit of an attempt this joiner already
    /// closed — re-buffering it would wedge the joiner, CRITICAL-1(b)); **no
    /// bridge inputs** (the 2-peer serve shape — the joiner must never
    /// invent the bridge); a bridge blob that does not decode to exactly
    /// `num_players` inputs; per-slot statuses that are missing/miscounted,
    /// claim the joining slot connected, or claim any slot frozen ABOVE the
    /// snapshot frame; or `state_bytes` that do not deserialize (S34 fix
    /// round 1, MINOR-2 — an acked-then-undecodable snapshot would let the
    /// whole mesh commit and then churn through its timeout machinery when
    /// the joiner's apply fails).
    ///
    /// On rejection an existing buffer is left untouched (the supersede arm
    /// fails closed toward the attempt already acked).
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
        // Per-slot status shape (S34 fix round 1 — CRITICAL-2/MAJOR-1): one
        // status per slot; the joining slot must be carried disconnected
        // (the serve only ever covers a frozen slot — an honest coordinator
        // captures pre-commit); no slot may be frozen above S (its (S, f0]
        // ring history cannot be bridged).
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
        // State-bytes validation BEFORE the ack (MINOR-2): a bounded
        // validate-then-discard deserialize. The decoded value is dropped
        // rather than cached — attempts are rare and serialized (one buffer
        // per attempt; duplicates are idempotent and not re-validated), and
        // caching would couple the buffer's memory to `Config::State` while
        // risking divergence between the cached value and the bytes the
        // apply path decodes.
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
                // Fresh per-attempt budget — a superseding newer snapshot
                // resets the buffered-attempt timeout with the new struct.
                polls_buffered: 0,
            });
        }
        // The first StateSnapshotAck(S) goes out via this poll's re-ack step.
    }

    /// Records that the N-peer joiner CLOSED the attempt whose snapshot frame
    /// is `snapshot_frame` (abort discard, matching-handle abort with no
    /// buffer, or coordinator-loss teardown), arming the stale-retransmit
    /// tombstone — see [`JoinerState::closed_attempt_snapshot_frame`].
    #[cfg(feature = "hot-join")]
    pub(super) fn record_closed_joiner_attempt(&mut self, snapshot_frame: Frame) {
        if let Some(joiner) = self.hot_join.joiner.as_mut() {
            joiner.closed_attempt_snapshot_frame =
                std::cmp::max(joiner.closed_attempt_snapshot_frame, snapshot_frame);
        }
    }

    /// Terminal teardown of this N-peer joiner session (chunk N5 fix
    /// round 1) — the conclusion shared by the buffered-attempt timeout, the
    /// committed joiner's baseline-violation fail-closed, a failed apply on
    /// the matching commit (#965), and a failed late activation-window
    /// backfill (#953; see [`JoinerState::torn_down`] for the full contract):
    ///
    /// 1. latch [`JoinerState::torn_down`] (durable — the joiner poll arm
    ///    goes inert and [`check_initial_sync`](Self::check_initial_sync)
    ///    refuses to ever resume `Running`);
    /// 2. go DARK: disconnect every remote and spectator endpoint, so this
    ///    session stops keepaliving the mesh. This is the load-bearing step
    ///    for recovery: the survivors' ordinary disconnect timeouts can only
    ///    fire against a silent peer, and their existing joiner-death
    ///    machinery (re-freeze + `PeerDropped`; re-arm + re-reserve on the
    ///    coordinator) is what returns the slot to a fresh-session-joinable
    ///    state. A torn-down joiner that kept polling would otherwise pin
    ///    the mesh alive forever — the recorded MAJOR-1 commit-starvation
    ///    wedge;
    /// 3. surface the conventional joiner-side terminal signal — the
    ///    endpoint-`Disconnected` event for the coordinator, the exact
    ///    surface coordinator-loss teardown produces — so the app's one
    ///    documented recovery (drop the session, rebuild fresh, rejoin at a
    ///    strictly later frame) is cued identically for every joiner-side
    ///    teardown flavor.
    ///
    /// Idempotent via the latch; zero-panic (endpoint disconnects are plain
    /// state transitions).
    #[cfg(feature = "hot-join")]
    pub(super) fn teardown_npeer_joiner_terminal(&mut self) {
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
        // Double-emission note (fix round 2): the latch above means the
        // TEARDOWN emits at most once — every caller (buffered-attempt
        // timeout, baseline-violation fail-closed, post-commit apply
        // failure, late-backfill failure) routes through this function and the latch is checked
        // before this push. The app can
        // still observe TWO coordinator `Disconnected` events in exactly one
        // ordering: an ORGANIC coordinator-endpoint death surfaces its own
        // event through the ordinary endpoint-death machinery (which never
        // sets this latch), and a teardown-flavor conclusion follows —
        // realistically the baseline-violation flavor on a committed joiner;
        // the buffered-timeout flavor is precluded because the
        // coordinator-loss arm runs before the budget aging every poll,
        // discards the buffer on a terminal coordinator endpoint, and a
        // `Disconnected` endpoint can never deliver a snapshot to restart
        // the budget (it survives only the already-violation-reported
        // degenerate where the organic disconnect could not be applied and
        // the endpoint was left `Running`). The inverse order cannot
        // double-emit: the disconnects above precede the push, a
        // `Disconnected` protocol endpoint never fires `Event::Disconnected`
        // (Running-arm only, latched once per incarnation), and endpoint
        // events never survive a poll's drain. Apps should treat a repeated
        // coordinator `Disconnected` as an idempotent teardown cue.
        self.enqueue_event(FortressEvent::Disconnected { addr: host_addr });

        // A removal accepted while the join was still pending can never start
        // after a terminal teardown: the session must be rebuilt. Drop the
        // intent instead of leaving a stale request in a session that can no
        // longer apply it (PR #783 review).
        self.coordinated_drop.queued.clear();
        self.coordinated_drop.queued_automatic.clear();
    }

    /// Post-apply late-sync backfill (S34 fix round 1, discovered finding
    /// F2): hands the joiner's own inputs `[F, last_added]` to every remote
    /// endpoint that reaches `Running` only AFTER the apply — see
    /// [`JoinerState::pending_backfill`]. Endpoints that vanish or die are
    /// dropped from the set (the normal disconnect machinery owns them).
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
                        // This survivor can never receive the joiner's
                        // inputs from `F`, so it can never confirm past `F`,
                        // and the whole mesh stops confirming while ordinary
                        // traffic keeps every link alive (#953). The join
                        // cannot be completed on this link: leave the mesh.
                        // Halt first, as the baseline-violation teardown
                        // does, so `advance_frame` stops; going dark then
                        // lets every survivor time this joiner out and
                        // certify the slot's drop.
                        report_violation!(
                            ViolationSeverity::Warning,
                            ViolationKind::NetworkProtocol,
                            "N-peer joiner cannot backfill its activation window from frame {} to the survivor at {:?}; tearing down so the mesh drops this joiner",
                            activation_frame,
                            addr
                        );
                        self.enter_fail_closed_disconnect_state_at(self.confirmed_frame_fold());
                        self.teardown_npeer_joiner_terminal();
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

    /// Joiner-side `JoinAborted{handle, F}`: a matching one discards the
    /// buffered snapshot — retry from scratch (the layer is still fresh;
    /// nothing user-visible was ever loaded) — and tombstones the closed
    /// attempt (its snapshot retransmits are legitimately still in flight
    /// and must never re-buffer — CRITICAL-1(b)). A matching-handle abort
    /// with NO buffer (the abort outran the snapshot) also tombstones, so
    /// the closed attempt's late-arriving snapshot is rejected too.
    /// Mismatched ones are ignored fail-closed.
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
            // An abort for a serve that never delivered us a snapshot (or a
            // straggler after a teardown). Nothing to discard, but a
            // matching-handle abort still CLOSES that attempt: tombstone its
            // snapshot frame (F - 1) so a late retransmit cannot re-buffer a
            // dead attempt. The coordinator is the attempt's lifecycle
            // authority, and R3 keeps every genuine new attempt strictly
            // higher, so this can never block progress. Any other abort is
            // ignored.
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
        // Still HotJoining: the per-poll JoinRequest resend resumes next poll
        // (the coordinator's R3 guard makes the retry's (handle, F) strictly
        // newer).
    }

    /// Joiner-side `JoinCommitted{handle, F}`: a matching one applies the
    /// buffered snapshot (the ONLY apply trigger — design §5).
    /// Stale/mismatched ones, and any committed arriving with no buffer,
    /// are ignored fail-closed. A no-buffer commit CAN be genuine (fix
    /// round 1): the commit barrier consumed our snapshot ack, but every
    /// earlier copy of the close toward us was lost and the bounded
    /// buffered-attempt timeout already tore this attempt down (buffer
    /// discarded, tombstoned, session terminal) — the late copy is then a
    /// post-teardown ghost, and ignoring it is the contract: the teardown
    /// already surfaced `Disconnected` and the app rebuilds with a fresh
    /// session (the snapshot bytes are gone; nothing could be applied).
    /// The remaining no-buffer cases are stragglers of a concluded attempt.
    #[cfg(feature = "hot-join")]
    pub(super) fn handle_npeer_joiner_committed(
        &mut self,
        body: &crate::network::messages::JoinCommitted,
    ) {
        let Some(joiner) = self.hot_join.joiner.as_ref() else {
            return;
        };
        if joiner.applied_frame.is_some() {
            // Post-apply duplicate: drained-and-ignored.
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

    /// Applies the buffered N-peer snapshot on its matching `JoinCommitted`
    /// (the late apply): fresh-layer seek + inject at `S`, the one-frame
    /// bridge simulation reaching state@`F` (see
    /// [`hot_join::apply_npeer_snapshot`](crate::sessions::hot_join::apply_npeer_snapshot)),
    /// un-defer of **all** remote endpoints, connection-status + checksum-grid
    /// stamping, and the transition to `Running` real-from-`F` with the
    /// `[LoadGameState(S), AdvanceFrame(bridge)]` batch queued for the user.
    ///
    /// # Un-defer-all argument (audit finding F1)
    ///
    /// `defer_input_processing` exists so the joiner cannot ack any peer's
    /// inputs before the activation frame is known: an early ack would let the
    /// sender trim its `pending_output` below `F`, permanently starving the
    /// joiner of frames it needs. At apply time `F` is known and every frame
    /// the joiner still needs is `>= F`:
    /// - the coordinator's pending stream is contiguous across
    ///   `[.., S] ∪ [F, ..]` (`F = S + 1`; it paused at `current = F`, so
    ///   frame `S` is followed directly by `F`), and frames `<= S` are baked
    ///   into the snapshot + bridge;
    /// - every survivor's stream covers `[F, ..]` (the reopen-time backfill in
    ///   [`backfill_joiner_pending_inputs`](Self::backfill_joiner_pending_inputs));
    /// - the bridge already seeded every queue with its slot's frame-`S`
    ///   input.
    ///
    /// Acking anything the joiner now receives is therefore safe: the trimmed
    /// frames are exactly the frames it has consumed or never needs. The
    /// 2-peer path keeps its single-host clear untouched (its MINOR-1 comment
    /// is superseded for the N-peer role by this site).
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
                // The snapshot was validated at buffer time, so this is a
                // layer the apply cannot reset or seed: a seed that missed
                // `S` (a delay raised while HotJoining did this before the
                // setter rejected it), or a layer that is no longer fresh.
                // Either way the coordinator has committed, so the mesh
                // waits for this slot's input. Staying HotJoining and polling
                // kept every link alive, and the mesh stalled past any
                // disconnect timeout (#953). Tear down instead: the endpoints
                // go quiet, the survivors time the slot out, and the app gets
                // its `Disconnected` cue to rebuild.
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Failed to apply the buffered N-peer hot-join snapshot at frame {}: {}",
                    snapshot_frame,
                    e
                );
                self.teardown_npeer_joiner_terminal();
                return;
            },
        };

        // Adopt the coordinator's full bounded basis (see the 2-peer apply
        // site) before any post-join checksum is collected.
        let basis = buffered.snapshot.checksum_basis.clone();
        if !basis.is_valid() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "N-peer hot-join snapshot at frame {} carries a non-canonical checksum basis; rejecting it fail-closed",
                buffered.snapshot.frame
            );
            self.teardown_npeer_joiner_terminal();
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
            self.teardown_npeer_joiner_terminal();
            return;
        }
        self.checksum_basis.adopt(&basis);
        if let Some(local_handle) = self
            .hot_join
            .joiner
            .as_ref()
            .map(|joiner| joiner.local_handle)
        {
            // The joining slot is live from its activation frame; its own
            // pre-activation freeze term must not gate post-join comparisons.
            self.checksum_basis
                .release(local_handle, buffered.activation_frame);
        }

        // Un-defer ALL remote endpoints (see the rustdoc argument above),
        // and record which endpoints are still handshaking (not yet
        // synchronized; `Disconnected`/`Shutdown` are left out): the joiner's own
        // inputs from F onward cannot reach them organically (`send_encoded_input`
        // no-ops pre-Running), so each gets the late-sync backfill at its
        // first observed Running — see
        // [`poll_npeer_joiner_late_backfill`](Self::poll_npeer_joiner_late_backfill)
        // (S34 fix round 1, discovered finding F2).
        let mut pending_backfill = std::collections::BTreeSet::new();
        // Each live survivor's stream must reach this joiner from F, so an
        // Input sent before its backfill that starts later is held back
        // (#1045). See `endpoint_carries_a_live_slot` for which endpoints get
        // the floor (#1051).
        //
        // An endpoint whose slots are all carried dead takes the shape a
        // survivor gives a slot whose reactivation it has accepted: its handles
        // are reserved, which keeps its gossip out of the confirmed-frame and
        // disconnect folds, and it stays open (#1049). Unreserved, the slot's
        // next occupant handshakes with it before this joiner accepts that
        // reactivation, and the occupant's default `{connected, NULL}` status
        // mined the slot's freeze to NULL in the disconnect fold, below this
        // joiner's snapshot baseline: the joiner tore down. Closing it instead
        // would strand an occupant that already bound to it, because the
        // reactivation's rearm then starts a connection era the occupant
        // filters. It gets no late backfill: the reopen backfills the occupant
        // from its own activation frame (the joiner's own window from its F
        // could also overflow the occupant's output limit and tear this
        // joiner down). Being reserved, the endpoint also drops out of the
        // relay floor-round gate and the drop-quorum membership, suppresses
        // its `SyncTimeout`, and is re-armed if its occupant dies, matching
        // the coordinator's and every survivor's view of the slot.
        let mut carried_dead_handles = Vec::new(); // alloc-bound: at most num_players handles across the registry.
        for (addr, endpoint) in self.player_reg.remotes.iter_mut() {
            if endpoint_carries_a_live_slot(
                endpoint.handle_slice(),
                &buffered.snapshot.bridge_statuses,
            ) {
                endpoint.resume_input_processing_from(buffered.activation_frame);
                // `is_synchronized` covers `Running`, so this is every endpoint
                // that has not finished its handshake (#1061).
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

        // Stamp the connection-status table from the CARRIED per-slot
        // statuses (S34 fix round 1, MAJOR-1): the joining slot goes live
        // claimed through S = F - 1 (the structural self-claim cap, S33
        // residual 1: this apply site is the ONLY place the N-peer joiner
        // ever raises its own gossiped claims before its first real input at
        // F — pre-apply they are the build-time defaults `{connected, NULL}`
        // and a HotJoining session sends no Input packets at all); a
        // carried-DEAD slot keeps its carried status verbatim (stamping it
        // `{connected, S}` would transiently resurrect a dead slot in this
        // joiner's gossip and route its frames through the wrong
        // `synchronized_inputs` branch); a live slot is claimed through at
        // most S (what the snapshot + bridge provably cover — the carried
        // claim may legitimately run ahead of the capture).
        let local_idx = local_handle.as_usize();
        for (idx, status) in self.local_connect_status.iter_mut().enumerate() {
            let carried = buffered.snapshot.bridge_statuses.get(idx);
            match carried {
                // The joining slot itself: carried frozen (validated at
                // buffer time), goes LIVE here claimed through exactly S —
                // the bridge seeded its frame-S input and its first real
                // input lands at F.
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
                    // Unreachable by construction: buffer-time validation pinned
                    // exactly `num_players` carried statuses. Fail toward the
                    // round-1 stamp (live through S) rather than panicking.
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
        // The stream starts at `S`, which the mesh played with the joining
        // slot still frozen: its spectators get `S` under the carried drop.
        if let (Some(carried), Some(live)) = (
            buffered.snapshot.bridge_statuses.get(local_idx),
            self.local_connect_status.get(local_idx),
        ) {
            let (carried, live) = (*carried, *live);
            self.record_spectator_reopen(local_handle, activation_frame, carried, live);
        }
        // Import the snapshot's certified membership exclusions. A fresh
        // joiner must derive the same participant set as existing survivors;
        // locally observed disconnected statuses are not authoritative
        // membership. The joining slot itself is live and must not stay
        // excluded.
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

        // Re-root desync-detection checksum sending onto the mesh's global
        // interval grid, anchored at the activation frame.
        self.reroot_checksum_grid_for_hot_join(activation_frame);

        // Re-base the spectator flush cursor at the LOADED frame `S` (chunk
        // N5, S34 residual 6) — same base rule as the 2-peer apply (the
        // loaded snapshot frame), in this role's frame terms. `S`, not `F`:
        // `S` is the earliest frame this layer can serve byte-correctly
        // (`confirmed_inputs(S)` returns the bridge values — every live
        // slot's ring was just seeded at `S`, and a carried-dead slot serves
        // its frozen value through the frozen branch), and it is the
        // NECESSARY first frame for any snapshot-anchored consumer: the
        // inputs at `S` are exactly what advance state@`S` to state@`F`, so
        // basing at `F` would strand the bridge frame (no spectator anchored
        // at the snapshot state could ever reproduce state@`F`). Frames
        // `< S` exist nowhere on this session (the fresh-layer seek), and
        // pre-fix the build-time cursor 0 made the first normal-path
        // advance's flush fail `NoConfirmedInput { frame: 0 }` forever — a
        // permanent joiner wedge whenever the joiner has its own
        // spectators.
        self.next_spectator_frame = snapshot_frame;

        // Queue [LoadGameState(S), AdvanceFrame(bridge)] for the next
        // advance_frame call, record the applied (= acked) frame, and go
        // Running. No ack re-arm: the received commit already proves the
        // coordinator consumed our ack and concluded the serve (see the
        // post-apply arm in `poll_hot_join_joiner_npeer`).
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

/// Whether an N-peer joiner holds the endpoint carrying `handles` to its
/// activation frame, given the per-slot statuses its snapshot carried (#1045).
/// Any slot carried live belongs to a survivor that streams from that frame,
/// even when the same endpoint also carries a dead slot (#1051). That dead
/// slot can only be rejoined from this endpoint's address after its live peer
/// leaves; the departure disconnects the whole endpoint, and the rejoin
/// rebuilds it (`rearm_for_rejoin`), which clears the floor. An endpoint
/// whose slots are all carried dead gets no floor: a later joiner of one of
/// them streams from its own, later activation frame.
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
