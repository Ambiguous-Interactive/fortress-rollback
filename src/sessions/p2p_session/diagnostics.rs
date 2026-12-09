//! Hidden diagnostics and deterministic-simulation probes for [`P2PSession`].
//!
//! Extracted from `p2p_session.rs` as a behavior-preserving module split
//! (#593). This module owns the `#[doc(hidden)]` diagnostics surface used by
//! deterministic simulation tests and the sometimes-state probes. It is an
//! inherent-method module, so callers and the public symbol set are unchanged.

use super::*;

impl<T: Config> P2PSession<T> {
    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API, like [`__internal`](crate::__internal)): renders this session's
    /// per-slot local connect status and every remote endpoint's gossiped view
    /// of every slot — each view labeled with the endpoint's `running` state
    /// (non-running endpoints are included deliberately, since a stalled or
    /// not-yet-synchronized peer's stale view is exactly what explains a
    /// confirmed-frame hold). These are the inputs to the
    /// [`confirmed_frame`](Self::confirmed_frame) mesh fold. Used by the
    /// deterministic simulation harness to explain confirmed-frame holds.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_connect_status(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        let _ = write!(out, "local=[");
        for (idx, status) in self.local_connect_status.iter().enumerate() {
            let _ = write!(
                out,
                "{}{}:{}{}@e{}",
                if idx == 0 { "" } else { ", " },
                idx,
                if status.disconnected { "D" } else { "C" },
                status.last_frame.as_i32(),
                status.epoch
            );
        }
        let _ = write!(out, "]");
        for (addr, endpoint) in &self.player_reg.remotes {
            let _ = write!(out, " view[{:?} running={}]=[", addr, endpoint.is_running());
            for idx in 0..self.num_players {
                let status = endpoint.peer_connect_status(PlayerHandle::new(idx));
                let _ = write!(
                    out,
                    "{}{}:{}{}",
                    if idx == 0 { "" } else { ", " },
                    idx,
                    if status.disconnected { "D" } else { "C" },
                    status.last_frame.as_i32()
                );
            }
            let _ = write!(out, "]");
        }
        out
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): reports whether this session's local connection-status gate admits
    /// `handle`. This is the exact per-handle gate used by the production
    /// frame-advantage controller.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_player_connected(&self, handle: PlayerHandle) -> Option<bool> {
        self.local_connect_status
            .get(handle.as_usize())
            .map(|status| !status.disconnected)
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): returns this session's authoritative direct receipt/freeze frame
    /// for a remote `handle`. Local and unregistered handles return `None`.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_player_receipt_frame(&self, handle: PlayerHandle) -> Option<Frame> {
        if self.player_reg.is_local_player(handle) {
            return None;
        }
        self.local_connect_status
            .get(handle.as_usize())
            .map(|status| status.last_frame)
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): returns each remote endpoint's newest acknowledged local input
    /// frame. Used by the deterministic #388 ack-exposure experiment.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_ack_exposure(&self) -> Vec<(PlayerHandle, Frame)> {
        let mut exposure: Vec<(PlayerHandle, Frame)> = Vec::new();
        for endpoint in self.player_reg.remotes.values() {
            let last_acked = endpoint.last_acked_input_frame();
            let handles = endpoint.handles();
            for &handle in handles.iter() {
                exposure.push((handle, last_acked));
            }
        }
        exposure.sort_by_key(|(handle, _)| handle.as_usize());
        exposure
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): returns the exact receiver-side cache and fold contribution for
    /// one remote endpoint's report about a third-party slot.
    ///
    /// The fold matches `remote_slot_confirmed_bound_observation`: a relay in
    /// the pessimistic-floor topology folds its fresh round floor even when its
    /// cached status for the slot is disconnected. A poll-only relay can hold an
    /// un-mined status above its true freeze, so the fresh floor is the
    /// authoritative lower term (#444). The `hot-join` reactivation clamp below
    /// applies after that fold.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_hostile_gossip(
        &self,
        endpoint_handle: PlayerHandle,
        target: PlayerHandle,
    ) -> Option<HostileGossipDiagnostic> {
        let PlayerType::Remote(addr) = self.player_reg.handles.get(&endpoint_handle)? else {
            return None;
        };
        let endpoint = self.player_reg.remotes.get(addr)?;
        let status = endpoint.peer_connect_status(target);
        let relay_topology = self.pessimistic_floor_relay_topology();
        let round_floor = endpoint.round_floor(target);
        let round_fresh = endpoint.floor_round_is_fresh();
        let reported = if relay_topology && round_fresh && round_floor != Frame::NULL {
            std::cmp::min(status.last_frame, round_floor)
        } else {
            status.last_frame
        };
        #[cfg(feature = "hot-join")]
        let effective_reported_frame = if status.disconnected {
            self.hot_join
                .pending_reactivation
                .as_ref()
                .filter(|pending| pending.reopened && pending.handle == target)
                .map_or(reported, |pending| {
                    safe_frame_sub!(
                        pending.frame,
                        1,
                        "P2PSession::diagnostic_hostile_gossip pending clamp"
                    )
                })
        } else {
            reported
        };
        #[cfg(not(feature = "hot-join"))]
        let effective_reported_frame = reported;
        let (request_seq, reply_seq, prune_seq) = endpoint.floor_round_diagnostic();
        let target_confirmed_bound =
            self.local_connect_status
                .get(target.as_usize())
                .and_then(|local| {
                    self.remote_slot_confirmed_bound_observation(target, local, relay_topology)
                        .bound
                });
        Some(HostileGossipDiagnostic {
            endpoint_running: endpoint.is_running(),
            status_disconnected: status.disconnected,
            status_frame: status.last_frame,
            relay_topology,
            round_floor,
            round_fresh,
            request_seq,
            reply_seq,
            prune_seq,
            effective_reported_frame,
            target_confirmed_bound,
        })
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): returns the inclusive input-history interval physically retained
    /// for a remote `handle`. Local and unregistered handles return `None`.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_player_retained_input_range(
        &self,
        handle: PlayerHandle,
    ) -> Option<(Frame, Frame)> {
        if self.player_reg.is_local_player(handle) {
            return None;
        }
        self.sync_layer
            .retained_input_range(handle)
            .ok()
            .flatten()
            .map(|range| (range.first, range.last))
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): cumulative count of accepted current-history donor announcements.
    ///
    /// This counts announcement acceptance, not completed backfills: a nonzero
    /// value proves the reordered/split-report announcement path was exercised,
    /// not that any certificate committed through it.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_donor_announcements_accepted(&self) -> u64 {
        self.coordinated_drop_donor_announcements
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): cumulative count of backfill chunks installed from a
    /// current-history donor's announced grid.
    ///
    /// A nonzero value proves the announced donor's chunks were used by an
    /// installation, not merely that an announcement was accepted.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_announced_backfill_chunks_installed(&self) -> u64 {
        self.coordinated_drop_announced_backfill_chunks
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): cumulative count of every installed backfill chunk, whether it
    /// came from an inventory-selected donor or a current-history
    /// announcement.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_backfill_chunks_installed(&self) -> u64 {
        self.coordinated_drop_backfill_chunks
    }

    /// Doc-hidden diagnostic compatibility surface: returns the monotonic v1
    /// sometimes-state vector in this exact order:
    /// rollback at prediction limit, lower floor consumed, connect-status nudge
    /// sent, sparse earlier checkpoint selected, input ring within one slot of
    /// the configured queue length. P2P input rings hold twice that length
    /// (#894); [`Self::diagnostic_input_ring_physical_capacity_seen`] reports
    /// the physical boundary.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_sometimes_state_vector(&self) -> [bool; 5] {
        if self
            .sync_layer
            .input_ring_within_one_slot_of_capacity_seen()
        {
            self.record_sometimes_state(SOMETIMES_INPUT_RING_WITHIN_ONE_SLOT);
        }
        let bits = self.sometimes_state_seen.load(Ordering::Relaxed);
        [
            bits & SOMETIMES_ROLLBACK_AT_PREDICTION_LIMIT != 0,
            bits & SOMETIMES_LOWER_FLOOR_CONSUMED != 0,
            bits & SOMETIMES_CONNECT_STATUS_NUDGE_SENT != 0,
            bits & SOMETIMES_SPARSE_EARLIER_CHECKPOINT_SELECTED != 0,
            bits & SOMETIMES_INPUT_RING_WITHIN_ONE_SLOT != 0,
        ]
    }

    /// Doc-hidden diagnostic surface: whether any input ring has ever retained
    /// one slot less than its physical capacity. P2P rings hold twice the
    /// configured queue length (#894), so this is separate from position 4 of
    /// [`Self::diagnostic_sometimes_state_vector`]. Monotonic.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_input_ring_physical_capacity_seen(&self) -> bool {
        if self
            .sync_layer
            .input_ring_within_one_slot_of_physical_capacity_seen()
        {
            self.record_sometimes_state(SOMETIMES_INPUT_RING_PHYSICAL_CAPACITY);
        }
        self.sometimes_state_seen.load(Ordering::Relaxed) & SOMETIMES_INPUT_RING_PHYSICAL_CAPACITY
            != 0
    }

    pub(super) fn record_sometimes_state(&self, mask: u8) {
        self.sometimes_state_seen.fetch_or(mask, Ordering::Relaxed);
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): returns the agreed coordinated-drop participant epoch derived
    /// from the configured roster and the certified-dropped slots.
    ///
    /// A hot-join joiner exposes the snapshot's certified exclusions here
    /// **after** the initial snapshot has been applied and its
    /// `StateSnapshot::certified_dropped` list imported; before that apply the
    /// epoch is the configured roster. A runtime probe can therefore compare
    /// the pre-snapshot and post-snapshot epochs to prove the import happened.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_coordinated_drop_membership_epoch(&self) -> Vec<PlayerHandle> {
        self.coordinated_drop_membership_epoch()
            .into_iter()
            .map(|handle| PlayerHandle::new(usize::from(handle)))
            .collect()
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): encodes a coordinated-drop `Prepare` for `target_handle` using the
    /// current membership, target generations, and a fresh operation sequence,
    /// but the caller-supplied `terminal_epoch`.
    ///
    /// Runtime probes use this after a hot-join reactivation to replay an
    /// operation from an evicted terminal epoch. The encoded datagram can be
    /// injected through the probe's real wire codec; a live epoch fence must
    /// discard it without reopening an attempt or changing membership.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_terminal_replay_prepare_bytes(
        &self,
        target_handle: PlayerHandle,
        terminal_epoch: u32,
    ) -> Option<Vec<u8>> {
        let target_addr = match self.player_reg.handles.get(&target_handle)? {
            PlayerType::Remote(addr) => addr.clone(),
            _ => return None,
        };
        // alloc-bound: at most one target per roster slot.
        let mut targets = Vec::new();
        targets.try_reserve_exact(self.num_players).ok()?;
        for handle in self.player_reg.handles_by_address_iter(&target_addr) {
            if !matches!(
                self.player_reg.handles.get(&handle),
                Some(PlayerType::Remote(_))
            ) {
                continue;
            }
            let raw = u16::try_from(handle.as_usize()).ok()?;
            let generation = self.local_coordinated_drop_generation(handle)?;
            targets.push(DropTarget {
                handle: raw,
                generation,
            });
        }
        targets.sort_unstable_by_key(|target| target.handle);
        if targets.is_empty() {
            return None;
        }
        let participants = self.coordinated_drop_participants(&targets);
        let coordinator = *participants.first()?;
        let coordinator_generation = self
            .local_coordinated_drop_generation(PlayerHandle::new(usize::from(coordinator)))
            .unwrap_or(0);
        let target_set_digest = Self::coordinated_drop_target_digest(&targets);
        let participant_set_digest = Self::coordinated_drop_participant_digest(&participants);
        // A fixed high sequence keeps this diagnostic-builder allocation-free
        // and avoids collision with the bounded closed/terminal journals a real
        // session can still contain. It is never used to admit real work.
        let operation = DropOperationId {
            coordinator,
            coordinator_generation,
            sequence: u32::MAX - 1,
            target_set_digest,
            participant_set_digest,
            terminal_epoch,
        };
        let prepare = DropPrepare {
            operation,
            targets,
            participants,
        };
        // Stamp the datagram with the connection id this endpoint learned for
        // the target, so a real receive path accepts it instead of filtering it
        // as a wrong-era packet.
        let conn_id = self
            .player_reg
            .remotes
            .get(&target_addr)
            .map_or(0, UdpProtocol::remote_conn_id);
        let message = Message {
            header: MessageHeader::new(conn_id),
            body: MessageBody::DropPrepare(prepare),
        };
        crate::network::codec::encode(&message).ok()
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): sequence of the active coordinated-drop operation, or `None` when
    /// no attempt is open. Probes use it to prove a stale replay did not reopen
    /// an attempt.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_coordinated_drop_active_sequence(&self) -> Option<u32> {
        self.coordinated_drop
            .active
            .as_ref()
            .map(|attempt| attempt.operation.sequence)
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): decodes one encoded coordinated-drop control datagram and delivers
    /// it through the normal drop-control path as if it arrived from `source`.
    ///
    /// Runtime probes use this narrow raw-packet replay hook when the original
    /// transport endpoint has already been disconnected by the committed
    /// removal. Malformed bytes are rejected; a valid but stale artifact follows
    /// the same peer-artifact rules as a socket-delivered message.
    #[cfg(any(test, feature = "test-probes"))]
    #[doc(hidden)]
    pub fn diagnostic_replay_drop_control_bytes(
        &mut self,
        source: PlayerHandle,
        bytes: &[u8],
    ) -> Result<(), FortressError> {
        let source = u16::try_from(source.as_usize()).map_err(|_error| {
            InvalidRequestKind::Custom("diagnostic drop replay source exceeds protocol width")
        })?;
        let (message, consumed) =
            crate::network::codec::decode_message(bytes).map_err(|_error| {
                InvalidRequestKind::Custom("diagnostic drop replay bytes are malformed")
            })?;
        if consumed != bytes.len() {
            return Err(InvalidRequestKind::Custom(
                "diagnostic drop replay bytes contain trailing data",
            )
            .into());
        }
        let MessageBody::DropPrepare(prepare) = message.body else {
            return Err(InvalidRequestKind::Custom(
                "diagnostic drop replay only accepts a Prepare body",
            )
            .into());
        };
        self.coordinated_drop_accept_prepare(prepare, Some(source))
            .map_err(|_reason| InvalidRequestKind::Custom("diagnostic drop replay was rejected"))?;
        Ok(())
    }
}
