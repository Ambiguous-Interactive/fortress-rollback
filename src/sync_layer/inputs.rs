//! Input ingestion, synchronization, and confirmation for [`SyncLayer`].
//!
//! Extracted from `sync_layer/mod.rs` as a behavior-preserving module split
//! (#593). This module owns local/remote input admission, synchronized and
//! confirmed input views, and confirmed-frame updates. It is an inherent-method
//! module, so the public API does not change.

use super::*;

impl<T: Config> SyncLayer<T> {
    /// Adds local input to the corresponding input queue. Checks if the prediction threshold has been reached. Returns the frame number where the input is actually added to.
    /// This number will only be different if the input delay was set to a number higher than 0.
    ///
    /// Returns `Frame::NULL` if the input frame doesn't match the current frame.
    pub(crate) fn add_local_input(
        &mut self,
        player_handle: PlayerHandle,
        input: PlayerInput<T::Input>,
    ) -> Frame {
        // The input provided should match the current frame, we account for input delay later
        if input.frame != self.current_frame {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "Input frame {} doesn't match current frame {}",
                input.frame,
                self.current_frame
            );
            return Frame::NULL;
        }
        let reclaim_before = self.rollback_window_floor();
        let queue_count = self.input_queues.len();
        match self.input_queues.get_mut(player_handle.as_usize()) {
            Some(queue) => queue.add_input_reclaiming_before(input, reclaim_before),
            None => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InputQueue,
                    "add_local_input: missing input_queues entry for player handle {} (input_queues.len()={})",
                    player_handle.as_usize(),
                    queue_count
                );
                Frame::NULL
            },
        }
    }

    /// Adds remote input to the corresponding input queue.
    /// Unlike `add_local_input`, this will not check for correct conditions, as remote inputs have already been checked on another device.
    pub(crate) fn add_remote_input(
        &mut self,
        player_handle: PlayerHandle,
        input: PlayerInput<T::Input>,
    ) -> bool {
        let reclaim_before = self.rollback_window_floor();
        let queue_count = self.input_queues.len();
        match self.input_queues.get_mut(player_handle.as_usize()) {
            Some(queue) => queue.add_input_reclaiming_before(input, reclaim_before) == input.frame,
            None => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InputQueue,
                    "add_remote_input: missing input_queues entry for player handle {} (input_queues.len()={})",
                    player_handle.as_usize(),
                    queue_count
                );
                false
            },
        }
    }

    /// Returns inputs for all players for the current frame of the sync layer. If there are none for a specific player, return predictions.
    ///
    /// # Returns
    /// Returns `None` if any input queue operation fails (indicates a severe internal error).
    ///
    /// # Performance
    /// Uses [`InputVec`] (a [`SmallVec`]) to avoid heap allocation for games with 1-4 players.
    pub(crate) fn synchronized_inputs(
        &mut self,
        connect_status: &[ConnectionStatus],
    ) -> Option<InputVec<T::Input>> {
        #[cfg(test)]
        if let Some(budget) = self.synchronized_inputs_budget_for_test.as_mut() {
            *budget = budget.checked_sub(1)?;
        }
        let num_players = connect_status.len();
        let mut inputs = InputVec::new();
        if inputs.try_reserve(num_players).is_err() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InputQueue,
                "Failed to reserve synchronized input buffer for {} players",
                num_players
            );
            return None;
        }
        for (i, con_stat) in connect_status.iter().enumerate() {
            if con_stat.disconnected && con_stat.last_frame < self.current_frame {
                // Disconnected past last_frame. If the player's queue was
                // frozen via `freeze_player` (graceful peer drop), surface the
                // queue's frozen `last_confirmed_input` rather than a default
                // value. After the under-loss convergence fix this value is the
                // dropped peer's input at the **agreed freeze frame `F`** (the
                // global minimum across survivors of the dropped slot's received
                // frame), which `set_frozen_value_at` rolls every survivor to.
                // Under packet loss `F` may be EARLIER than this peer's own
                // most-recently-received input — surfacing the agreed-frame
                // value (not the most-recent one) is exactly what keeps every
                // survivor's confirmed history byte-identical. For non-frozen
                // disconnects (legacy halt path) keep returning the default to
                // preserve back-compat.
                let queue = self.input_queues.get(i)?;
                let value = if queue.is_frozen() {
                    queue.last_confirmed_input().unwrap_or_default()
                } else {
                    T::Input::default()
                };
                inputs.push((value, InputStatus::Disconnected));
            } else {
                // Reactivation floor (N-peer hot-join): a reactivated slot's
                // ring history below its activation frame was blanked by the
                // reset, and the slot's status no longer routes those frames
                // through the frozen branch above. A rollback crossing them
                // must re-simulate them EXACTLY as the original pre-reopen
                // simulation did — frozen value, `Disconnected` status — or
                // fail closed where even that is impossible. See
                // [`ReactivationFloor`].
                #[cfg(feature = "hot-join")]
                if let Some(floor) = self.reactivation_floors.get(i).and_then(Option::as_ref) {
                    if self.current_frame < floor.activation_frame {
                        if let Some(presented) = floor.presentation(self.current_frame) {
                            inputs.push(presented);
                            continue;
                        }
                        report_violation!(
                            ViolationSeverity::Error,
                            ViolationKind::InputQueue,
                            "synchronized_inputs requested frame {} of reactivated slot {} at or below its pre-reactivation bound {} — the slot's live-era ring history was discarded at reactivation",
                            self.current_frame,
                            i,
                            floor.frozen_bound
                        );
                        return None;
                    }
                }
                let queue = self.input_queues.get_mut(i)?;
                inputs.push(queue.input(self.current_frame)?);
            }
        }
        Some(inputs)
    }

    /// Returns confirmed inputs for all players for the current frame of the sync layer.
    ///
    /// # Frozen-queue semantics
    ///
    /// When a player has been gracefully dropped via [`Self::freeze_player`]
    /// (the `ContinueWithout` graceful-drop path), and the player is marked
    /// disconnected past their last frame, this method surfaces the queue's
    /// frozen `last_confirmed_input` (encoded into a `PlayerInput` with
    /// [`Frame::NULL`]) instead of a blank/default input. After the under-loss
    /// convergence fix this surfaced value is the dropped peer's input at the
    /// **agreed freeze frame `F`** (the global minimum across survivors of the
    /// dropped slot's received frame, converged by `set_frozen_value_at`), which
    /// under packet loss may be EARLIER than this peer's most-recently-received
    /// input. Surfacing the agreed-frame value — not the most-recent one — is
    /// what keeps the byte stream sent to spectators consistent with the input
    /// stream remaining peers actually simulate (see
    /// [`Self::synchronized_inputs`]). For non-frozen disconnects (legacy halt
    /// path) and for queues that never received any confirmed input before being
    /// frozen, blank input is still returned to preserve back-compat.
    pub(crate) fn confirmed_inputs(
        &self,
        frame: Frame,
        connect_status: &[ConnectionStatus],
    ) -> Result<PlayerInputVec<T::Input>, FortressError> {
        let mut inputs = PlayerInputVec::new();
        if inputs.try_reserve(connect_status.len()).is_err() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InputQueue,
                "Failed to reserve confirmed input buffer for {} players",
                connect_status.len()
            );
            return Err(crate::error::allocation_failed(
                "sync_layer.confirmed_inputs",
                connect_status.len(),
            ));
        }
        for (i, con_stat) in connect_status.iter().enumerate() {
            let queue = self
                .input_queues
                .get(i)
                .ok_or_else(|| input_queue_oob(i, self.input_queues.len()))?;
            if con_stat.disconnected && con_stat.last_frame < frame {
                // Mirror the freeze logic in `synchronized_inputs` so spectator
                // state and player state agree on the dropped peer's input.
                //
                // The `Frame::NULL` stamp on dropped-peer entries is wire-safe:
                // `InputBytes::from_inputs` derives the packet's frame from the
                // first non-NULL entry (any still-connected peer in the same
                // `inputs` slice supplies it), and `send_confirmed_inputs_to_spectators`
                // tolerates `Frame::NULL` in its consistency check.
                let frozen_input = if queue.is_frozen() {
                    queue.last_confirmed_input()
                } else {
                    None
                };
                match frozen_input {
                    Some(input) => inputs.push(PlayerInput {
                        frame: Frame::NULL,
                        input,
                    }),
                    None => inputs.push(PlayerInput::blank_input(Frame::NULL)),
                }
            } else {
                // Reactivation floor (N-peer hot-join): pre-activation frames
                // of a reactivated slot are served with the captured frozen
                // value exactly as the frozen branch above served them before
                // the reopen (a lagging spectator/replay flush is otherwise
                // unable to drain frames the blanked ring no longer holds).
                // See [`ReactivationFloor`].
                #[cfg(feature = "hot-join")]
                if let Some(floor) = self.reactivation_floors.get(i).and_then(Option::as_ref) {
                    if frame < floor.activation_frame {
                        // A frozen presentation carries the `Frame::NULL`
                        // stamp of the frozen branch above; a live one (the
                        // empty window's bound frame, #968) carries its
                        // frame, as the queue would have.
                        if let Some((input, status)) = floor.presentation(frame) {
                            let stamp = if status == InputStatus::Disconnected {
                                Frame::NULL
                            } else {
                                frame
                            };
                            inputs.push(PlayerInput {
                                frame: stamp,
                                input,
                            });
                            continue;
                        }
                        return Err(InvalidRequestKind::NoConfirmedInput { frame }.into());
                    }
                }
                inputs.push(queue.confirmed_input(frame)?);
            }
        }
        Ok(inputs)
    }

    /// Sets the last confirmed frame to a given frame. By raising the last confirmed frame, we can discard all previous frames, as they are no longer necessary.
    pub(crate) fn set_last_confirmed_frame(&mut self, mut frame: Frame, save_mode: SaveMode) {
        // don't set the last confirmed frame after the first incorrect frame before a rollback has happened
        let first_incorrect: Frame = self
            .input_queues
            .iter()
            .map(InputQueue::first_incorrect_frame)
            .fold(Frame::NULL, std::cmp::max);

        // if sparse saving option is turned on, don't set the last confirmed frame after the last saved frame
        if save_mode == SaveMode::Sparse {
            frame = std::cmp::min(frame, self.last_saved_frame);
        }

        // never delete stuff ahead of the current frame
        frame = std::cmp::min(frame, self.current_frame());

        // if we set the last confirmed frame beyond the first incorrect frame, we discard inputs that we need later for adjusting the gamestate.
        // Clamp frame to not exceed first_incorrect as a safety measure and log if this happens
        if !first_incorrect.is_null() && first_incorrect < frame {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::FrameSync,
                "Clamping confirmed frame {} to first_incorrect {} - this may indicate a bug",
                frame,
                first_incorrect
            );
            frame = first_incorrect;
        }

        self.last_confirmed_frame = frame;
        // The confirmed-frame clamp above (the two `min`s plus the
        // `first_incorrect` guard) is what every `set_last_confirmed_frame`
        // proof asserts about `last_confirmed_frame`. The discard pass below
        // only trims already-confirmed inputs out of the per-player input
        // queues; it runs *after* `last_confirmed_frame` is assigned and never
        // reads or writes it, so it cannot affect any verified invariant.
        //
        // Under Kani it is gated out because the `iter_mut()` over
        // `input_queues` together with the `&mut`-self `discard_confirmed_frames`
        // call forces CBMC to instantiate the full mutable pointer model of
        // every queue's backing `Vec` for the *whole* function body — even on
        // the proofs that construct zero input queues, where the loop is a
        // provable no-op. Measured in isolation this single block accounts for
        // ~17 GB of the ~18 GB peak `cbmc` RSS (and most of the wall time);
        // removing it under verification keeps the clamp proofs tractable while
        // leaving production / `cargo test` / loom builds byte-for-byte
        // unchanged. Queue-trimming behavior is covered by the regular test
        // suite, not by these frame-clamp proofs.
        #[cfg(not(kani))]
        if self.last_confirmed_frame.as_i32() > 0 {
            let discard_frame = safe_frame_sub!(frame, 1, "SyncLayer::confirm_frame");
            for queue in self.input_queues.iter_mut() {
                queue.discard_confirmed_frames(discard_frame);
            }
        }
    }
}
