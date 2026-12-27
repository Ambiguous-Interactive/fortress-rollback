//! Polling and outbound transport for [`UdpProtocol`].
//!
//! Extracted from `network/protocol/mod.rs` as a behavior-preserving module
//! split (#593). This module owns endpoint polling, acknowledgements, input
//! transmission, pending output, and outbound control messages. It is an
//! inherent-method module, so the public API does not change.

use super::*;

impl<T: Config> UdpProtocol<T> {
    pub(crate) fn poll(&mut self, connect_status: &[ConnectionStatus]) -> Drain<'_, Event<T>> {
        let now = self.now();
        match self.state {
            ProtocolState::Synchronizing => {
                // An incompatible handshake is terminal (an endpoint that waits for
                // a joiner never records one). Keep the protocol in
                // Synchronizing so it never counts as connected, but stop all
                // retries and timeout notifications. Incoming requests remain
                // answerable through `handle_message` so both peers diagnose
                // their locally-oriented mismatch.
                if self.handshake_failed.is_none() {
                    // Check for sync timeout if configured (emit event only once)
                    if let Some(timeout) = self.sync_config.sync_timeout {
                        let elapsed = now.saturating_duration_since(self.stats_start_time);
                        if elapsed > timeout && !self.sync_timeout_event_sent {
                            self.sync_timeout_event_sent = true;
                            self.event_queue.push_back(Event::SyncTimeout {
                                elapsed_ms: elapsed.as_millis(),
                            });
                            #[cfg(feature = "trace-validation")]
                            self.record_handshake_trace(
                                HandshakeTraceAction::ReportTimeout {
                                    elapsed_ms: elapsed.as_millis(),
                                },
                                None,
                            );
                        }
                    }

                    #[cfg(feature = "hot-join")]
                    if self.joiner_is_silent(now) {
                        self.restart_handshake();
                    }

                    // some time has passed, let us send another sync request
                    if now.saturating_duration_since(self.last_sync_request_time)
                        > self.sync_config.sync_retry_interval
                    {
                        self.send_sync_request();
                    }
                }
            },
            ProtocolState::Running => {
                // resend pending inputs, if some time has passed without sending or
                // receiving NEW inputs (progress-free duplicates and connect-status
                // nudges do not refresh the pacer — see the gate in `on_input`)
                if now.saturating_duration_since(self.running_last_input_recv)
                    > self.sync_config.running_retry_interval
                {
                    self.send_pending_output(connect_status);
                    self.running_last_input_recv = now;
                }

                // Connect-status nudge (see `send_connect_status_nudge`): while
                // the session holds a not-yet-mesh-agreed local disconnect,
                // keep gossiping even when input-idle. STRICTLY an input-idle
                // substitute: it fires only when no real `Input` message
                // (fresh or retransmitted — both already carry the current
                // connect status) has been queued for a full keepalive
                // interval AND `pending_output` is empty, so an
                // actively-advancing session's packet stream is completely
                // unchanged by the flag. A mute-but-held endpoint always has a
                // valid `last_acked_input`: `pending_output` drains only
                // through acks (`apply_ack_frame` moves the popped entry into
                // `last_acked_input`), so an empty queue on an endpoint that
                // ever sent an input implies at least one ack landed. The
                // remaining case (`last_acked_input.frame` still NULL because
                // no input was ever sent) cannot coincide with a gossip-mute
                // hold — such a session has burned none of its prediction
                // window and its next `advance_frame` sends a status-bearing
                // input — so skipping the nudge there (the bare KeepAlive
                // below keeps the link alive) is safe. One nudge per keepalive
                // interval per endpoint; it refreshes `last_send_time` via
                // `queue_message`, so it replaces (never doubles) the bare
                // KeepAlive on that tick.
                if self.connect_status_nudge
                    && self.pending_output.is_empty()
                    && self.last_acked_input.frame.is_valid()
                    && now.saturating_duration_since(self.last_input_send_time)
                        > self.sync_config.keepalive_interval
                    && now.saturating_duration_since(self.last_nudge_time)
                        > self.sync_config.keepalive_interval
                    && self.send_connect_status_nudge(connect_status)
                {
                    self.last_nudge_time = now;
                }

                // Floor-round request (double-failure-relay connected-relay
                // reorder fix): while the session marks this endpoint a folded
                // relay (`floor_request_needed`, set by `set_floor_request_needed`),
                // keep issuing sequence-numbered `FloorRequest`s. Issued
                // CONTINUOUSLY (not stopped once a reply lands) so the cached
                // floor tracks the relay's advancing pessimistic floor for live
                // slots — freezing it at the first post-prune reply would pin
                // live-slot confirmation at the stale value in a capped mesh.
                //
                // Rounds are pipelined (#979): a request goes out every frame,
                // whether or not earlier ones have been answered, so a live
                // slot's floor trails by about one round trip plus a frame.
                // Waiting a keepalive interval between rounds (or even for each
                // reply) let confirmation fall further behind than the
                // prediction window, stalling every survivor after a drop at
                // N >= 4. Overlapping requests are safe: replies are accepted
                // in serial order only (`on_floor_reply`), and a relay answers
                // only its newest pending request (`on_floor_request`), so an
                // older floor never replaces a newer one. Overlap was already
                // reachable whenever a re-issue overtook a slow reply. The
                // spacing (`floor_request_interval`) caps the rate near `fps`
                // rounds per second per relay however often the application
                // polls, and re-covers a lost request or reply within a frame.
                // A dedicated timer keeps quality reports / keepalives from
                // starving it.
                if self.floor_request_needed
                    && now.saturating_duration_since(self.last_floor_request_time)
                        >= self.floor_request_interval()
                {
                    self.send_floor_request();
                    self.last_floor_request_time = now;
                }

                // Standalone input ack (#1035): only when no Input has carried
                // the owed acknowledgement for a sub-frame interval since a
                // poll first saw it and this endpoint's own next Input is
                // overdue (#1042), when it has waited half the retry interval,
                // or across consecutive polls at one instant of a clock that
                // has stopped.
                if self.input_ack_owed {
                    if self.input_ack_owed_polls == 0 {
                        self.input_ack_owed_since = now;
                    } else if now != self.input_ack_last_poll {
                        self.input_ack_owed_polls = 0;
                    }
                    self.input_ack_last_poll = now;
                    self.input_ack_owed_polls = self.input_ack_owed_polls.saturating_add(1);
                    let owed_for = now.saturating_duration_since(self.input_ack_owed_since);
                    if (owed_for >= self.input_ack_delay() && self.own_input_overdue(now))
                        || owed_for >= self.input_ack_max_wait()
                        || self.input_ack_owed_polls >= INPUT_ACK_STOPPED_CLOCK_POLLS
                    {
                        self.send_input_ack();
                    }
                }

                // periodically send a quality report
                if now.saturating_duration_since(self.running_last_quality_report)
                    > self.protocol_config.quality_report_interval
                {
                    self.send_quality_report();
                }

                if self.halt_goodbye_due(now) {
                    self.last_halt_goodbye = Some(now);
                    self.queue_goodbye(0);
                }

                if self.hold_timeout
                    && now.saturating_duration_since(self.last_recv_time)
                        > self.sync_config.keepalive_interval
                    && now.saturating_duration_since(self.running_last_quality_report)
                        >= self.frame_interval()
                {
                    self.send_quality_report();
                }

                // send keep alive packet if we didn't send a packet for some time
                if now.saturating_duration_since(self.last_send_time)
                    > self.sync_config.keepalive_interval
                {
                    self.send_keep_alive();
                }

                // trigger a NetworkInterrupted event if we didn't receive a packet for some time
                if !self.disconnect_notify_sent
                    && now.saturating_duration_since(self.last_recv_time)
                        > self.disconnect_notify_start
                {
                    let duration = self
                        .disconnect_timeout
                        .saturating_sub(self.disconnect_notify_start);
                    self.event_queue.push_back(Event::NetworkInterrupted {
                        disconnect_timeout: Duration::as_millis(&duration),
                    });
                    self.disconnect_notify_sent = true;
                }

                // if we pass the disconnect_timeout threshold, send an event to disconnect
                if !self.disconnect_event_sent && self.silence_timed_out(now) {
                    self.event_queue.push_back(Event::Disconnected);
                    self.disconnect_event_sent = true;
                }
            },
            ProtocolState::Disconnected => {
                if now.saturating_duration_since(self.shutdown_started_at)
                    > self.protocol_config.shutdown_delay
                {
                    self.state = ProtocolState::Shutdown;
                }
            },
            ProtocolState::Initializing | ProtocolState::Shutdown => (),
        }
        self.event_queue.drain(..)
    }

    pub(super) fn classify_ack_frame(&self, ack_frame: Frame) -> AckDisposition {
        #[cfg(test)]
        {
            let previous = self
                .ack_classifications
                .load(std::sync::atomic::Ordering::Relaxed);
            self.ack_classifications.store(
                previous.saturating_add(1),
                std::sync::atomic::Ordering::Relaxed,
            );
        }
        if ack_frame == Frame::NULL {
            return AckDisposition::Ignore;
        }

        if !ack_frame.is_valid() {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Ignoring invalid ack frame {}",
                ack_frame
            );
            return AckDisposition::Ignore;
        }

        // Every Input repeats the newest ack, so an ack at or below the last
        // one applied is routine; `PeerMetrics::pending_output_len` shows
        // whether the backlog drains.
        if self.last_acked_input.frame.is_valid() && ack_frame <= self.last_acked_input.frame {
            return AckDisposition::Ignore;
        }

        let Some(newest_pending) = self.pending_output.back().map(|input| input.frame) else {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Ignoring ack frame {} with no pending output",
                ack_frame
            );
            return AckDisposition::Ignore;
        };

        if ack_frame > newest_pending {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Ignoring future ack frame {} (newest pending frame {})",
                ack_frame,
                newest_pending
            );
            return AckDisposition::Ignore;
        }

        AckDisposition::Apply
    }

    pub(super) fn apply_ack_frame(&mut self, ack_frame: Frame) {
        let disposition = self.classify_ack_frame(ack_frame);
        self.apply_classified_ack_frame(ack_frame, disposition);
    }

    /// Applies an ack whose disposition was already computed.
    ///
    /// `on_input` classifies the piggybacked ack once and may apply it on two
    /// paths; re-classifying there would repeat the same O(1) checks and the
    /// violation diagnostics for one packet (issue #507).
    pub(super) fn apply_classified_ack_frame(
        &mut self,
        ack_frame: Frame,
        disposition: AckDisposition,
    ) {
        if disposition != AckDisposition::Apply {
            return;
        }

        while !self.pending_output.is_empty() {
            if let Some(input) = self.pending_output.front() {
                if input.frame <= ack_frame {
                    // This should always succeed since we just checked front() and is_empty()
                    if let Some(popped) = self.pending_output.pop_front() {
                        let replaced = std::mem::replace(&mut self.last_acked_input, popped);
                        // Keep every replaced buffer for the shared-encoding
                        // sends after this ack (#893, #1094).
                        self.keep_spare_input_buffer(replaced.bytes);
                    }
                } else {
                    break;
                }
            }
        }
        let oldest_queued = self.pending_output.front().map_or_else(
            || self.last_acked_input.frame.saturating_next(),
            |input| input.frame,
        );
        self.pending_status_runs.trim(oldest_queued);
    }

    /// Keeps `buffer` for a later [`Self::send_encoded_input`], unless
    /// `pending_output_limit` buffers are kept already, so the list holds no
    /// more buffers than the queue it refills, each one frame of input long.
    fn keep_spare_input_buffer(&mut self, buffer: Vec<u8>) {
        if self.spare_input_buffers.len() < self.protocol_config.pending_output_limit {
            self.spare_input_buffers.push(buffer);
        }
    }

    /*
     *  SENDING MESSAGES
     */

    pub(crate) fn send_all_messages(
        &mut self,
        socket: &mut Box<dyn NonBlockingSocket<T::Address>>,
    ) {
        if self.state == ProtocolState::Shutdown {
            self.send_queue.clear();
            return;
        }

        if self.send_queue.is_empty() {
            // avoid log spam if there's nothing to send
            return;
        }

        for msg in self.send_queue.drain(..) {
            socket.send_to(&msg, &self.peer_addr);
        }
    }

    /// Encodes `inputs` for this endpoint alone and sends them. Sessions use
    /// [`Self::send_encoded_input`] so one encoding serves every endpoint
    /// (#893); unit tests drive a single endpoint with this.
    #[cfg(test)]
    pub(crate) fn send_input(
        &mut self,
        inputs: &(impl InputSource<T> + ?Sized),
        connect_status: &[ConnectionStatus],
    ) {
        if !self.ready_to_send_input() {
            return;
        }

        let endpoint_data = match InputBytes::try_from_inputs::<T>(self.num_players, inputs) {
            Ok(endpoint_data) => endpoint_data,
            Err(err) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "send_input failed to serialize input bytes: {:?}",
                    err
                );
                return;
            },
        };
        self.queue_and_send_input(endpoint_data, connect_status);
    }

    /// Sends one frame of input that the session already encoded with
    /// [`super::encode_shared_input`] for every endpoint, so the inputs are
    /// serialized once per frame rather than once per endpoint (#893). The
    /// queued copy reuses a buffer an ack freed, so a warmed send does not
    /// allocate for it, even after an ack that retired several frames
    /// (#1094). The wire bytes are the same as `send_input`'s, which encodes
    /// for one endpoint.
    pub(crate) fn send_encoded_input(
        &mut self,
        frame: Frame,
        bytes: &[u8],
        connect_status: &[ConnectionStatus],
    ) {
        if !self.ready_to_send_input() {
            return;
        }

        let mut buffer = self.spare_input_buffers.pop().unwrap_or_default();
        buffer.clear();
        if buffer.try_reserve_exact(bytes.len()).is_err() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "send_encoded_input could not reserve {} input bytes",
                bytes.len()
            );
            return;
        }
        buffer.extend_from_slice(bytes);
        self.queue_and_send_input(
            InputBytes {
                frame,
                bytes: buffer,
            },
            connect_status,
        );
    }

    /// Whether this endpoint can take another frame of input. A peer that has
    /// stopped acknowledging is disconnected (an [`Event::Disconnected`] is
    /// queued) before the local send sequence changes. Sessions call this
    /// before encoding, so the check runs even when the encode fails.
    pub(crate) fn ready_to_send_input(&mut self) -> bool {
        if self.state != ProtocolState::Running {
            return false;
        }

        // We should never have so much pending input for a remote player. If
        // they are no longer acking our input, disconnect before mutating the
        // local send sequence.
        if self.pending_output.len() >= self.protocol_config.pending_output_limit {
            self.event_queue.push_back(Event::Disconnected);
            return false;
        }
        true
    }

    fn queue_and_send_input(
        &mut self,
        endpoint_data: InputBytes,
        connect_status: &[ConnectionStatus],
    ) {
        if !self.pending_input_matches_reference_len(&endpoint_data, "send_input") {
            return;
        }

        // An `Input` numbers its frames consecutively from the oldest queued,
        // so on a started spectator stream a frame that does not follow it
        // would reach the spectator under another frame's number (#1103).
        if self.on_spectator_link() {
            if let Some(expected) = self.next_stream_frame() {
                if endpoint_data.frame != expected {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::NetworkProtocol,
                        "frame {} does not follow the spectator stream, which expects frame {}; the link is closed rather than send it under another frame's number",
                        endpoint_data.frame,
                        expected
                    );
                    self.close_spectator_link();
                    return;
                }
            }
        }

        // A spectator link keeps the status each frame was queued with, so a
        // re-send does not stamp older frames with a newer status (#1097).
        if self.on_spectator_link()
            && self
                .pending_status_runs
                .record(endpoint_data.frame, connect_status)
                .is_err()
        {
            self.close_unrecordable_spectator_link(endpoint_data.frame);
            return;
        }

        // register the input and advantages in the time sync layer
        self.time_sync_layer.advance_frame(
            endpoint_data.frame,
            self.local_frame_advantage,
            self.remote_frame_advantage,
        );

        self.pending_output.push_back(endpoint_data);

        self.send_pending_output(connect_status);
    }

    /// Closes a spectator link that could not record the connect status of
    /// `frame`, without queueing it. Sent under the frames before it, the
    /// spectator would keep the wrong label once it acked the frame, and
    /// skipping it would shift every later frame's number (#1103). Closing
    /// first means the frames after it are not sent either: the session
    /// drops the spectator on the `Disconnected` event.
    pub(super) fn close_unrecordable_spectator_link(&mut self, frame: Frame) {
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::NetworkProtocol,
            "spectator link could not record the connect status of frame {}; the link is closed rather than send the frame under another frame's status",
            frame
        );
        self.close_spectator_link();
    }

    /// Closes a spectator link the stream cannot continue on: a Goodbye, then
    /// `Disconnected`, so `ready_to_send_input` refuses every later frame,
    /// and an `Event::Disconnected` on which the session drops the spectator.
    /// The application sees the same `FortressEvent::Disconnected` as for a
    /// lost link; the violation the caller reports names the cause.
    fn close_spectator_link(&mut self) {
        self.disconnect();
        self.event_queue.push_back(Event::Disconnected);
        self.disconnect_event_sent = true;
    }

    /// The frame a started stream must queue next: the one after its newest
    /// queued frame, or after its last acknowledged one when nothing is
    /// queued. `None` before the stream starts, the same test as
    /// `input_stream_started`.
    fn next_stream_frame(&self) -> Option<Frame> {
        let newest = match self.pending_output.back() {
            Some(input) => input.frame,
            None if !self.last_acked_input.frame.is_null() => self.last_acked_input.frame,
            None => return None,
        };
        Some(newest.saturating_next())
    }

    /// Pushes a replicated input frame onto `pending_output` without advancing
    /// the time-sync layer or sending. Used to bridge the gap created by a
    /// mid-session input-delay increase: the input queue back-fills the gap
    /// with the most recently added input, and the protocol must transmit the
    /// same replicated frames so the remote peer's input sequence stays
    /// strictly monotonic.
    ///
    /// The caller is expected to pre-validate the available capacity via
    /// [`pending_output_capacity_remaining`]; once the queue is full, this
    /// method drops the entry and reports a `NetworkProtocol` violation
    /// (severity `Error`) rather than triggering the disconnect path used by
    /// `send_encoded_input`. The violation is emitted via [`report_violation!`],
    /// which routes through [`TracingObserver`]: install a
    /// `tracing-subscriber` to capture it.
    ///
    /// [`report_violation!`]: crate::report_violation
    /// [`TracingObserver`]: crate::telemetry::TracingObserver
    ///
    /// [`pending_output_capacity_remaining`]: Self::pending_output_capacity_remaining
    pub(crate) fn enqueue_replicated_input(
        &mut self,
        inputs: &BTreeMap<PlayerHandle, PlayerInput<T::Input>>,
    ) {
        if self.state != ProtocolState::Running {
            // Pre-running protocols have no remote yet — there is nothing to
            // back-fill toward. For the input-delay gap-fill this helper was
            // built for, the replicated entries WILL be sent normally once
            // the protocol enters Running; the hot-join activation-window
            // backfills (whose entries this early return would silently
            // lose) therefore gate on `is_running()` before calling — see
            // `P2PSession::backfill_joiner_pending_inputs`.
            return;
        }
        if self.pending_output.len() >= self.protocol_config.pending_output_limit {
            // Refuse to overflow. Caller should have pre-validated via
            // pending_output_capacity_remaining; reaching this branch means
            // the caller skipped that contract. Surface the violation rather
            // than silently dropping the entry so the bug is observable.
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "enqueue_replicated_input dropped entry: pending_output full (len={}, limit={})",
                self.pending_output.len(),
                self.protocol_config.pending_output_limit
            );
            return;
        }
        let endpoint_data = match InputBytes::try_from_inputs::<T>(self.num_players, inputs) {
            Ok(endpoint_data) => endpoint_data,
            Err(err) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "enqueue_replicated_input failed to serialize input bytes: {:?}",
                    err
                );
                return;
            },
        };
        if !self.pending_input_matches_reference_len(&endpoint_data, "enqueue_replicated_input") {
            return;
        }
        self.pending_output.push_back(endpoint_data);
    }

    /// Returns the frame of the oldest un-acked pending input, or
    /// [`Frame::NULL`] when nothing is pending. Consumed by the N-peer
    /// survivor's reopen-time backfill to decide which activation-window
    /// frames its organic send stream toward the joiner does not yet cover.
    #[cfg(feature = "hot-join")]
    pub(crate) fn oldest_pending_input_frame(&self) -> Frame {
        self.pending_output
            .front()
            .map_or(Frame::NULL, |input| input.frame)
    }

    /// Returns how many additional entries can be appended to `pending_output`
    /// before exceeding the configured limit. Returns `usize::MAX` for
    /// not-yet-running protocols, since back-fill is a no-op in that state.
    pub(crate) fn pending_output_capacity_remaining(&self) -> usize {
        if self.state != ProtocolState::Running {
            return usize::MAX;
        }
        self.protocol_config
            .pending_output_limit
            .saturating_sub(self.pending_output.len())
    }

    /// Direct pending-output length for unit tests that must observe queue
    /// growth without waiting for the public metrics sampling window.
    #[cfg(all(test, feature = "hot-join"))]
    pub(crate) fn pending_output_len_for_tests(&self) -> usize {
        self.pending_output.len()
    }

    pub(super) fn pending_input_matches_reference_len(
        &self,
        input: &InputBytes,
        context: &str,
    ) -> bool {
        let reference_len = self.last_acked_input.bytes.len();
        if reference_len == 0 || input.bytes.len() != reference_len {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "{} refused pending input: input bytes {}, reference bytes {}",
                context,
                input.bytes.len(),
                reference_len
            );
            return false;
        }
        true
    }

    /// Flushes any queued `pending_output` entries through the wire by
    /// triggering a `send_pending_output` call. Used in tandem with
    /// [`Self::enqueue_replicated_input`] when bulk-pushing gap-fill frames after a
    /// mid-session frame-delay change.
    pub(crate) fn flush_pending_output(&mut self, connect_status: &[ConnectionStatus]) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.send_pending_output(connect_status);
    }

    fn pending_output_batch_len_with_cap(&self, decoded_byte_cap: usize) -> Option<usize> {
        input_batch_len_for_limits(
            self.pending_output.len(),
            self.last_acked_input.bytes.len(),
            self.protocol_config.pending_output_limit,
            decoded_byte_cap,
        )
    }

    /// Re-sends the pending-output batch.
    pub(super) fn send_pending_output(&mut self, connect_status: &[ConnectionStatus]) {
        self.send_pending_output_with_decoded_byte_cap(
            connect_status,
            rle::DEFAULT_MAX_DECODED_LEN,
        );
    }

    pub(super) fn send_pending_output_with_decoded_byte_cap(
        &mut self,
        connect_status: &[ConnectionStatus],
        decoded_byte_cap: usize,
    ) {
        if let Some(front_frame) = self.pending_output.front().map(|input| input.frame) {
            // Verify input frames are sequential relative to last acked
            let expected_frame = safe_frame_add!(
                self.last_acked_input.frame,
                1,
                "UdpProtocol::send_pending_output"
            );
            if self.last_acked_input.frame != Frame::NULL && expected_frame != front_frame {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "Input frame sequence violation: last_acked={}, pending_front={}",
                    self.last_acked_input.frame,
                    front_frame
                );
                return;
            }

            let batch_len = match self.pending_output_batch_len_with_cap(decoded_byte_cap) {
                Some(batch_len) => batch_len,
                None => {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::NetworkProtocol,
                        "Input encode limit overflow: reference bytes {} * pending output limit {}",
                        self.last_acked_input.bytes.len(),
                        self.protocol_config.pending_output_limit
                    );
                    return;
                },
            };
            if batch_len == 0 {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "Cannot encode pending inputs: reference bytes {}, pending output limit {}, pending len {}",
                    self.last_acked_input.bytes.len(),
                    self.protocol_config.pending_output_limit,
                    self.pending_output.len()
                );
                return;
            }

            // One Input per run of frames that share their statuses: a
            // spectator link re-sends each frame with the status it was queued
            // with (#1097). A player link records none and sends one batch.
            let mut run = self.pending_status_runs.run_from(None, front_frame);
            let mut status = Vec::new();
            self.pending_status_runs
                .effective_status(run, connect_status, &mut status);
            let mut batches: SmallVec<[(usize, Vec<ConnectionStatus>); 2]> = SmallVec::new();
            let mut batch_start = 0_usize;
            for (index, input) in self
                .pending_output
                .iter()
                .enumerate()
                .take(batch_len)
                .skip(1)
            {
                let input_run = self.pending_status_runs.run_from(run, input.frame);
                if input_run == run {
                    continue;
                }
                run = input_run;
                let mut input_status = Vec::new();
                self.pending_status_runs
                    .effective_status(run, connect_status, &mut input_status);
                if input_status == status {
                    continue;
                }
                batches.push((batch_start, std::mem::replace(&mut status, input_status)));
                batch_start = index;
            }
            batches.push((batch_start, status));
            let mut batches = batches.into_iter().peekable();
            while let Some((start, status)) = batches.next() {
                // A later batch is encoded against the frame before it. A peer
                // that acked nothing may hold no frame at all and would decode
                // it against the blank input, so without an ack only the
                // first batch goes out.
                if start > 0 && self.last_acked_input.frame.is_null() {
                    break;
                }
                let end = batches.peek().map_or(batch_len, |(next, _)| *next);
                if !self.queue_input_batch(start, end, status) {
                    return;
                }
            }
        }
    }

    /// Queues one `Input` holding the pending frames `start..end` (indexes
    /// into `pending_output`) under `peer_connect_status`. The first batch is
    /// encoded against the last acknowledged input, a later one against the
    /// frame before it. Returns `false` if the batch could not be encoded.
    fn queue_input_batch(
        &mut self,
        start: usize,
        end: usize,
        peer_connect_status: Vec<ConnectionStatus>,
    ) -> bool {
        let Some(first) = self.pending_output.get(start) else {
            return false;
        };
        let mut body = Input {
            start_frame: first.frame,
            // With no ack from the peer, the reference is the blank input, and
            // the batch says so: the peer decodes by this flag rather than by
            // what it has received, which keeps a stream restarted after
            // `clear_pending_output` decodable (#1074). Only the first batch
            // goes out without an ack, so a later one is never flagged.
            blank_reference: self.last_acked_input.frame.is_null(),
            ..Input::default()
        };
        let frames = end.saturating_sub(start);
        // encode the batch to a byte buffer, reusing this endpoint's delta
        // scratch so only the queued RLE output allocates.
        let encoded = {
            let reference = match start.checked_sub(1) {
                None => Some(self.last_acked_input.bytes.as_slice()),
                Some(previous) => self
                    .pending_output
                    .get(previous)
                    .map(|input| input.bytes.as_slice()),
            };
            let Some(reference) = reference else {
                return false;
            };
            let pending = &self.pending_output;
            try_encode_with_scratch(
                reference,
                pending.iter().skip(start).take(frames).map(|gi| &gi.bytes),
                &mut self.encode_scratch,
            )
        };
        body.bytes = match encoded {
            Ok(bytes) => bytes,
            Err(err) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "Failed to encode pending inputs: {:?}",
                    err
                );
                return false;
            },
        };
        // Input-compression accounting (always-on): the pre-compression size
        // is the sum of the raw per-frame input bytes batched into this send;
        // the post size is the delta/RLE-encoded `body.bytes`. Their ratio is
        // the realized compression, surfaced via `peer_metrics()`.
        let pre_compression_bytes: usize = self
            .pending_output
            .iter()
            .skip(start)
            .take(frames)
            .map(|gi| gi.bytes.len())
            .sum();
        self.input_bytes_pre_compression = self
            .input_bytes_pre_compression
            .saturating_add(pre_compression_bytes as u64);
        self.input_bytes_post_compression = self
            .input_bytes_post_compression
            .saturating_add(body.bytes.len() as u64);

        body.ack_frame = self.last_recv_frame();
        body.fingerprint = self.input_claim(&peer_connect_status);
        body.peer_connect_status = peer_connect_status;

        self.queue_message(MessageBody::Input(body));
        // Real input traffic went out: the connect-status nudge (an
        // input-idle substitute) stays silent for the next interval.
        self.last_input_send_time = self.now();
        true
    }

    fn input_claim(&self, connect_status: &[ConnectionStatus]) -> Option<Claim> {
        self.input_fingerprint.as_ref()?.claim(connect_status)
    }

    pub(super) fn send_input_ack(&mut self) {
        let body = InputAck {
            ack_frame: self.last_recv_frame(),
        };

        self.queue_message(MessageBody::InputAck(body));
    }

    fn send_keep_alive(&mut self) {
        self.queue_message(MessageBody::KeepAlive);
    }

    /// Enables/disables the connect-status nudge for this endpoint. Set by the
    /// session every poll: `true` while a locally disconnected slot is not yet
    /// mesh-agreed, or while stale gossip holds confirmation below the local
    /// receipts. See
    /// [`send_connect_status_nudge`](Self::send_connect_status_nudge).
    pub(crate) fn set_connect_status_nudge(&mut self, enabled: bool) {
        self.connect_status_nudge = enabled;
    }

    /// Test-only: reads back the nudge flag so session-level tests can assert
    /// the per-poll wiring in `poll_remote_clients`.
    #[cfg(test)]
    pub(crate) fn connect_status_nudge_for_tests(&self) -> bool {
        self.connect_status_nudge
    }

    /// Returns whether this endpoint has ever successfully queued a
    /// connect-status nudge.
    pub(crate) fn connect_status_nudge_sent_seen(&self) -> bool {
        self.connect_status_nudge_sent_seen
    }

    /// Sends a **connect-status nudge**: a status-bearing duplicate `Input`
    /// message re-built from the retained delta reference
    /// [`last_acked_input`](Self::last_acked_input), carrying the session's
    /// CURRENT `connect_status` array. Returns `true` if the message was
    /// queued.
    ///
    /// # Why
    ///
    /// Connect-status gossip travels only in `Input` messages, and an endpoint
    /// whose send queue is fully acked sends none — so a survivor that detects
    /// a peer drop while capped at its prediction window can never deliver the
    /// `disconnected` gossip, and mesh agreement (the condition that releases
    /// the dropped slot from the confirmed-frame minimum, see
    /// `P2PSession::remote_slot_confirmed_bound_with_topology`) becomes unreachable: a
    /// permanent, silent liveness pin. The nudge closes that hole by giving the
    /// gossip a periodic carrier while a drop awaits mesh agreement.
    ///
    /// The caller (the `poll` gate) fires it only when **input-idle** — no
    /// real `Input` message queued for a full keepalive interval and an empty
    /// `pending_output` — so an actively-advancing session's packet stream is
    /// byte-identical with or without the flag: real input traffic already
    /// carries the connect status, and racing duplicate gossip ahead of it
    /// could change which packet resolves a same-poll disconnect-report race.
    ///
    /// # Why this is wire-compatible (no wire-format change)
    ///
    /// The packet is an `Input` message shape that already occurs on the wire
    /// via retransmission: `start_frame` is an already-acked frame, and the
    /// body is a delta batch of exactly one frame. Receivers handle stale or
    /// duplicate `Input` packets as established behavior — every decoded frame
    /// `<= last_recv_frame` is skipped — AND still run the connect-status merge
    /// on them: `merge_peer_connect_status` is hoisted BEFORE both decode-skip
    /// paths in `on_input` precisely so gossip rides every received packet
    /// (the S24 design; pinned by
    /// `on_input_low_start_frame_with_present_reference_applies_fresh_gossip`
    /// and `on_input_hoisted_merge_does_not_un_converge_freeze_from_stale_packet`).
    ///
    /// The body is encoded **self-referencing** (the `last_acked_input` bytes
    /// delta-encoded against themselves, an all-zero delta): the receiver
    /// decodes against ITS reference for `start_frame - 1`, which may produce
    /// different bytes — harmless, because every decoded frame is discarded as
    /// stale before being parsed (`inp_frame <= last_recv_frame` is checked
    /// first), and if the receiver has already pruned that reference the
    /// decode is skipped entirely. Either way the merge has already run.
    ///
    /// # Asymmetric cutoff: post-agreement status rides the retry timer
    ///
    /// The nudge flag clears on **local** mesh agreement
    /// (`P2PSession::connect_status_nudge_needed` goes `false` the moment THIS
    /// session sees every running endpoint report the slot disconnected), but
    /// release is a **global** condition — a peer that has not yet agreed
    /// still needs this session's view. Once this session stops nudging, its
    /// view travels ONLY in its real `Input` traffic: the next fresh send and,
    /// crucially, the `running_retry_interval` retransmission of any
    /// still-unacked `pending_output` (a capped post-agreement survivor may
    /// send nothing else status-bearing for an unbounded time). That is why
    /// the retry pacer `running_last_input_recv` must never be reset by
    /// progress-free packets such as this nudge: `on_input` refreshes it only
    /// when a packet stages at least one NEW frame, otherwise a still-nudging
    /// peer (keepalive cadence == default retry interval) would starve the
    /// retransmission — and with it the only remaining carrier — forever.
    /// Regression-pinned by the blackout repro in
    /// `tests/sessions/peer_drop.rs` and the
    /// `on_input_resets_retry_pacer_only_when_new_frames_staged` unit test.
    ///
    /// Only called while `Running` (the `poll` gate).
    pub(super) fn send_connect_status_nudge(
        &mut self,
        connect_status: &[ConnectionStatus],
    ) -> bool {
        if !self.last_acked_input.frame.is_valid() {
            return false;
        }
        let bytes = match try_encode_with_scratch(
            &self.last_acked_input.bytes,
            std::iter::once(&self.last_acked_input.bytes),
            &mut self.encode_scratch,
        ) {
            Ok(bytes) => bytes,
            Err(err) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "Failed to encode connect-status nudge: {:?}",
                    err
                );
                return false;
            },
        };
        let mut body = Input {
            peer_connect_status: Vec::new(),
            start_frame: self.last_acked_input.frame,
            ack_frame: self.last_recv_frame(),
            // Encoded against the acknowledged frame, not the blank.
            blank_reference: false,
            fingerprint: self.input_claim(connect_status),
            bytes,
        };
        connect_status.clone_into(&mut body.peer_connect_status);
        self.queue_message(MessageBody::Input(body));
        self.connect_status_nudge_sent_seen = true;
        true
    }

    pub(super) fn send_sync_request(&mut self) {
        if self.handshake_failed.is_some() {
            return;
        }
        self.sync_requests_sent = self.sync_requests_sent.saturating_add(1);
        self.last_sync_request_time = self.now();

        // Check for excessive retries and emit warning (once)
        if !self.sync_retry_warning_sent
            && self.sync_requests_sent > self.protocol_config.sync_retry_warning_threshold
        {
            self.sync_retry_warning_sent = true;
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::Synchronization,
                "Excessive sync retries: {} requests sent (threshold: {}). Possible high packet loss.",
                self.sync_requests_sent,
                self.protocol_config.sync_retry_warning_threshold
            );
        }

        // Check for excessive sync duration and emit warning (once)
        let elapsed_ms = self
            .now()
            .saturating_duration_since(self.stats_start_time)
            .as_millis();
        if !self.sync_duration_warning_sent
            && elapsed_ms > self.protocol_config.sync_duration_warning_ms
        {
            self.sync_duration_warning_sent = true;
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::Synchronization,
                "Sync duration exceeded threshold: {}ms (threshold: {}ms). Network latency may be high.",
                elapsed_ms,
                self.protocol_config.sync_duration_warning_ms
            );
        }

        // Generate random number using deterministic RNG if configured, otherwise thread-local
        let random_number: u32 = match &mut self.protocol_rng {
            Some(rng) => rng.gen(),
            None => random(),
        };
        if self.sync_random_requests.len() >= MAX_OUTSTANDING_SYNC_REQUESTS {
            if let Some(stale) = self.sync_random_requests.first().copied() {
                self.sync_random_requests.remove(&stale);
            }
        }
        #[cfg(feature = "trace-validation")]
        let request_id_disposition = if self.sync_random_requests.insert(random_number) {
            HandshakeRequestIdDisposition::Fresh
        } else {
            HandshakeRequestIdDisposition::Collision
        };
        #[cfg(not(feature = "trace-validation"))]
        self.sync_random_requests.insert(random_number);
        let body = self.local_handshake.request(random_number);
        self.queue_message(MessageBody::SyncRequest(body));
        #[cfg(feature = "trace-validation")]
        self.record_handshake_trace(
            HandshakeTraceAction::SendRequest {
                request_id: random_number,
                disposition: request_id_disposition,
            },
            None,
        );
    }

    fn send_quality_report(&mut self) {
        self.running_last_quality_report = self.now();

        // Timestamp from the (injectable) protocol clock. The peer echoes it
        // back verbatim, so it is only ever compared against this endpoint's
        // own clock in `on_quality_reply` — no wall-clock source is needed.
        let ping_timestamp = self.ping_millis();

        // Clamp to i16 range and convert - the clamp guarantees this won't fail,
        // but we use unwrap_or as defense-in-depth
        let clamped = self
            .local_frame_advantage
            .clamp(i16::MIN as i32, i16::MAX as i32);
        let frame_advantage = i16::try_from(clamped).unwrap_or(0);
        let body = QualityReport {
            frame_advantage,
            ping: ping_timestamp,
        };

        self.queue_message(MessageBody::QualityReport(body));
    }

    pub(super) fn queue_message(&mut self, body: MessageBody) {
        // set the header
        let header = MessageHeader::new(self.conn_id);
        let msg = Message { header, body };
        let encoded_len = msg.encoded_len();

        if encoded_len >= PORTABLE_DATAGRAM_PAYLOAD_THRESHOLD {
            self.portability_risk_messages_sent =
                self.portability_risk_messages_sent.saturating_add(1);
            if !self.portability_warning_sent {
                self.portability_warning_sent = true;
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Message queued for {:?} reaches the portable datagram payload budget: kind={}, encoded_bytes={}, threshold={}. Further portability warnings are suppressed for this endpoint era; inspect PeerMetrics::portability_risk_messages_sent for the cumulative count.",
                    self.peer_addr,
                    msg.kind(),
                    encoded_len,
                    PORTABLE_DATAGRAM_PAYLOAD_THRESHOLD
                );
            }
        }

        if encoded_len >= IPV4_UDP_PAYLOAD_FRAGMENTATION_THRESHOLD {
            self.fragmentation_risk_messages_sent =
                self.fragmentation_risk_messages_sent.saturating_add(1);
            if !self.fragmentation_alarm_sent {
                self.fragmentation_alarm_sent = true;
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "Message queued for {:?} reaches the IPv4/UDP fragmentation boundary: kind={}, encoded_bytes={}, threshold={}. Further fragmentation alarms are suppressed for this endpoint era; inspect PeerMetrics::fragmentation_risk_messages_sent for the cumulative count.",
                    self.peer_addr,
                    msg.kind(),
                    encoded_len,
                    IPV4_UDP_PAYLOAD_FRAGMENTATION_THRESHOLD
                );
            }
        }

        self.packets_sent = self.packets_sent.saturating_add(1);
        self.last_send_time = self.now();
        // Exact encoded payload bytes (D1 fix): the previous `size_of_val(&msg)`
        // measured the constant in-memory `Message` enum size, not what the
        // socket serializes, so `kbps_sent` was fiction. `Message::encoded_len`
        // matches `codec::encode(&msg).len()` exactly (property-tested).
        // Saturating so the lifetime counter degrades to a ceiling rather than
        // wrapping (or panicking under overflow-checks) on any target.
        self.bytes_sent = self.bytes_sent.saturating_add(encoded_len as u64);
        // Per-kind send tally: one bucket per packet keeps
        // `messages_sent_by_kind.total() == packets_sent`.
        self.messages_sent_by_kind.record(msg.kind());
        // Every Input and InputAck carries the cumulative `last_recv_frame`
        // acknowledgement, settling any owed ack (#1035).
        if matches!(msg.body, MessageBody::Input(_) | MessageBody::InputAck(_)) {
            self.input_ack_owed = false;
            self.input_ack_owed_polls = 0;
        }
        if matches!(msg.body, MessageBody::Input(_)) {
            self.last_input_queued = Some(self.last_send_time);
        }

        // add the packet to the back of the send queue
        self.send_queue.push_back(msg);
    }

    /*
     *  RECEIVING MESSAGES
     */
}
