//! Freeze and reactivation state for [`SyncLayer`].
//!
//! Extracted from `sync_layer/mod.rs` as a behavior-preserving module split
//! (#593). This module owns frozen-slot values, reactivation floors, and the
//! freeze/unfreeze transitions. It is an inherent-method module, so the public
//! API does not change.

use super::*;

impl<T: Config> SyncLayer<T> {
    /// Freezes the input queue for a specific player at an **agreed freeze
    /// frame**.
    ///
    /// After this call, [`Self::add_remote_input`] for `player_handle` is
    /// silently dropped (the underlying [`InputQueue::add_input`] becomes a
    /// no-op), and the player's last confirmed input is repeated forever from
    /// the queue. This is part of the graceful peer-drop flow: combined with
    /// `connect_status[handle].disconnected = true` at the session level,
    /// remaining peers can keep simulating using the dropped peer's last
    /// confirmed input (reported as [`crate::InputStatus::Disconnected`] by
    /// [`Self::synchronized_inputs`]).
    ///
    /// `freeze_frame` is the session-computed agreed freeze frame `F` (the
    /// global minimum across all peers of the dropped slot's received frame).
    /// The queue rolls its `last_confirmed_input` back to the value confirmed at
    /// `F` (via `InputQueue::freeze_at`) so that **every** survivor — which may
    /// have received the dropped peer's inputs through different frames under
    /// packet loss — repeats the identical value, closing the under-loss desync
    /// for the common case (a staggered-detection discard-before-convergence
    /// residual remains; see `CHANGELOG.md` / the N0 design notes).
    /// See `InputQueue::freeze_at` for the full rationale and fail-safe behavior
    /// when no confirmed input exists at `F`.
    ///
    /// # Errors
    /// Returns [`FortressError::InvalidPlayerHandle`] if `player_handle` is
    /// out of range for this sync layer.
    ///
    /// [`InputQueue::add_input`]: crate::__internal::InputQueue::add_input
    pub(crate) fn freeze_player(
        &mut self,
        player_handle: PlayerHandle,
        freeze_frame: Frame,
    ) -> Result<(), FortressError> {
        if !player_handle.is_valid_player_for(self.num_players) {
            return Err(FortressError::InvalidPlayerHandle {
                handle: player_handle,
                max_handle: PlayerHandle::new(self.num_players.saturating_sub(1)),
            });
        }
        let len = self.input_queues.len();
        let queue = self
            .input_queues
            .get_mut(player_handle.as_usize())
            .ok_or_else(|| input_queue_oob(player_handle.as_usize(), len))?;
        queue.freeze_at(freeze_frame);
        Ok(())
    }

    /// Re-rolls an **already-frozen** player's frozen value to the value
    /// confirmed at `frame`, delegating to [`InputQueue::set_frozen_value_at`].
    ///
    /// This is the convergence counterpart to [`Self::freeze_player`]. The
    /// session calls it from `P2PSession::disconnect_player_at_frames` every
    /// time the disconnect machinery sets or lowers
    /// `local_connect_status[handle].last_frame` to the global-min agreed freeze
    /// frame `F`, so the dropped slot's repeated value tracks `F` **down** to
    /// the value every survivor shares — closing the under-loss desync on the
    /// direct-detection (own-endpoint timeout, `remove_player`) and re-adjust
    /// paths that [`Self::freeze_player`] alone cannot reach (it is idempotent
    /// once frozen). See [`InputQueue::set_frozen_value_at`] for the full
    /// rationale and fail-safe behavior.
    ///
    /// # Infallible by design
    ///
    /// Unlike [`Self::freeze_player`], this does **not** return a `Result`. The
    /// disconnect path must not fail-closed on a re-roll: an out-of-range handle
    /// or a missing input queue here is logged as a [`ViolationSeverity::Error`]
    /// violation and the call continues (the queue method itself is a no-op on a
    /// non-frozen queue and fail-safe on a missing/evicted frame). Bubbling an
    /// error would add noise to a path whose primary job — marking the slot
    /// disconnected — has already succeeded by the time this runs.
    pub(crate) fn set_frozen_value_at(&mut self, player_handle: PlayerHandle, frame: Frame) {
        if !player_handle.is_valid_player_for(self.num_players) {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InputQueue,
                "set_frozen_value_at called with out-of-range handle {} (num_players={}); skipping re-roll",
                player_handle,
                self.num_players
            );
            return;
        }
        let len = self.input_queues.len();
        let Some(queue) = self.input_queues.get_mut(player_handle.as_usize()) else {
            let oob = input_queue_oob(player_handle.as_usize(), len);
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InputQueue,
                "set_frozen_value_at: no input queue for handle {} ({}); skipping re-roll",
                player_handle,
                oob
            );
            return;
        };
        queue.set_frozen_value_at(frame);
    }

    /// Returns whether `player_handle`'s input queue is currently frozen
    /// (repeating its last confirmed input), or `false` for an out-of-range
    /// handle.
    ///
    /// Used by the N-peer hot-join survivor to fail-closed-validate a
    /// `ReactivateSlot` directive: only a frozen (reserved/dropped) slot may be
    /// reopened.
    #[cfg(feature = "hot-join")]
    #[must_use]
    pub(crate) fn player_is_frozen(&self, player_handle: PlayerHandle) -> bool {
        self.input_queues
            .get(player_handle.as_usize())
            .is_some_and(InputQueue::is_frozen)
    }

    /// Returns `player_handle`'s queue-tracked `last_confirmed_input` (the
    /// value a frozen queue repeats), or `None` for an out-of-range handle or
    /// a queue that never confirmed an input.
    ///
    /// Used by the N-peer hot-join survivor to capture the agreed frozen value
    /// **before** reopening a slot, so a later `JoinAborted` can restore it via
    /// [`Self::refreeze_player_with_value`] even if the reopened queue
    /// confirmed (and tracked) some of the aborted attempt's real inputs in
    /// between.
    #[cfg(feature = "hot-join")]
    #[must_use]
    pub(crate) fn player_last_confirmed_input(
        &self,
        player_handle: PlayerHandle,
    ) -> Option<T::Input> {
        self.input_queues
            .get(player_handle.as_usize())
            .and_then(InputQueue::last_confirmed_input)
    }

    /// Re-freezes a reopened slot, restoring the caller-captured pre-reopen
    /// frozen value — the N-peer hot-join survivor's `JoinAborted` restore.
    /// Delegates to [`InputQueue::refreeze_with_value`]; see there for why
    /// [`Self::freeze_player`] (frame-targeted, ring-reading) cannot perform
    /// this restore and why the value must be captured before the reopen.
    ///
    /// # Errors
    /// Returns [`FortressError::InvalidPlayerHandle`] if `player_handle` is out
    /// of range for this sync layer (same validation as [`Self::freeze_player`]).
    #[cfg(feature = "hot-join")]
    pub(crate) fn refreeze_player_with_value(
        &mut self,
        player_handle: PlayerHandle,
        value: Option<T::Input>,
    ) -> Result<(), FortressError> {
        if !player_handle.is_valid_player_for(self.num_players) {
            return Err(FortressError::InvalidPlayerHandle {
                handle: player_handle,
                max_handle: PlayerHandle::new(self.num_players.saturating_sub(1)),
            });
        }
        let len = self.input_queues.len();
        let queue = self
            .input_queues
            .get_mut(player_handle.as_usize())
            .ok_or_else(|| input_queue_oob(player_handle.as_usize(), len))?;
        queue.refreeze_with_value(value);
        Ok(())
    }

    /// Reopens a frozen slot for a joiner whose first input is the one for `activation_frame`, and
    /// keeps how the slot looked before (#1338): see [`ReactivationFloor`].
    ///
    /// Returns the first frame that must be simulated again. That is `activation_frame`, or an
    /// earlier one that was simulated with a wrong input of this slot. The queue forgets that, so
    /// the caller must see to it, or the wrong state stays.
    ///
    /// # Errors
    /// The slot stays as it was if `player_handle` is out of range, or if the memory for the earlier
    /// frames cannot be reserved.
    #[cfg(feature = "hot-join")]
    pub(crate) fn reopen_player(
        &mut self,
        player_handle: PlayerHandle,
        activation_frame: Frame,
        frozen_bound: Frame,
    ) -> Result<Frame, FortressError> {
        // Both first, because the last call empties the queue.
        self.set_reactivation_floor(player_handle, activation_frame, frozen_bound)?;
        let wrong = self
            .input_queues
            .get(player_handle.as_usize())
            .map_or(Frame::NULL, InputQueue::first_incorrect_frame);
        self.reactivate_player_at_frame(player_handle, activation_frame)?;
        Ok(if wrong.is_null() {
            activation_frame
        } else {
            wrong.min(activation_frame)
        })
    }

    /// Keeps how a slot looks before `activation_frame`: see [`ReactivationFloor`]. It was frozen
    /// at `frozen_bound`. Call this before the queue is reset, because it reads the ring and the
    /// frozen value.
    ///
    /// A later reopen of the same slot takes over what is still known. If the slot is frozen again,
    /// the floor stays: the frozen branch answers for the frames above the frozen frame, and the
    /// floor for the rest.
    ///
    /// # Errors
    /// See [`Self::reopen_player`].
    #[cfg(feature = "hot-join")]
    pub(crate) fn set_reactivation_floor(
        &mut self,
        player_handle: PlayerHandle,
        activation_frame: Frame,
        frozen_bound: Frame,
    ) -> Result<(), FortressError> {
        if !player_handle.is_valid_player_for(self.num_players) {
            return Err(FortressError::InvalidPlayerHandle {
                handle: player_handle,
                max_handle: PlayerHandle::new(self.num_players.saturating_sub(1)),
            });
        }
        let index = player_handle.as_usize();
        let len = self.reactivation_floors.len();
        let queue = self.input_queues.get(index);
        let queue = queue.ok_or_else(|| input_queue_oob(index, len))?;
        let slot = self.reactivation_floors.get_mut(index);
        let slot = slot.ok_or_else(|| input_queue_oob(index, len))?;
        let frozen_input = queue.last_confirmed_input();

        // A slot that nobody had yet has no frames to keep.
        let frames = usize::try_from(frozen_bound.as_i32().saturating_add(1)).unwrap_or(0);
        let most = queue.queue_length().min(frames);
        let mut history = Vec::new(); // alloc-bound: `most`, at most the length of the ring.
        if history.try_reserve_exact(most).is_err() {
            return Err(crate::error::allocation_failed(
                "sync_layer.reactivation_history",
                most,
            ));
        }
        let mut frame = frozen_bound;
        while frame.is_valid() && history.len() < most {
            // Below an earlier activation frame, the ring knows nothing or a wrong player.
            let shown = match slot.as_ref() {
                Some(earlier) if frame < earlier.activation_frame => earlier.presentation(frame),
                _ => queue
                    .confirmed_input(frame)
                    .ok()
                    .map(|held| (held.input, InputStatus::Confirmed)),
            };
            // A survivor froze the slot at this value, so it is the input of that frame even if the
            // ring has lost it. With an empty window a drop of the slot cuts there (#968).
            let cut_there = frame == frozen_bound && frame.saturating_add(1) == activation_frame;
            let agreed = frozen_input
                .filter(|_| cut_there)
                .map(|input| (input, InputStatus::Confirmed));
            let Some(shown) = shown.or(agreed) else {
                break;
            };
            history.push(shown);
            frame = frame.saturating_prev();
        }
        *slot = Some(ReactivationFloor {
            activation_frame,
            frozen_bound,
            frozen_input,
            history,
        });
        Ok(())
    }

    /// Returns the armed [`ReactivationFloor`]'s activation frame `F` for
    /// `handle`, or `None` when no floor is armed (the slot was never
    /// hot-join reactivated on this session).
    ///
    /// Consumed by the session's chunk-N5 noise downgrade: an out-of-sequence
    /// remote input STRICTLY BELOW an armed floor is a legitimate
    /// pre-activation replay (stale retransmits of frames the freeze/bridge
    /// already covers) and is counted in
    /// `SessionMetrics::remote_inputs_below_activation_floor` instead of
    /// reporting an Error-severity violation.
    #[cfg(feature = "hot-join")]
    pub(crate) fn reactivation_floor_activation(&self, handle: PlayerHandle) -> Option<Frame> {
        self.reactivation_floors
            .get(handle.as_usize())
            .and_then(Option::as_ref)
            .map(|floor| floor.activation_frame)
    }

    /// Returns `F - 1` when the armed [`ReactivationFloor`] of `handle`
    /// serves that frame: inside a non-empty window `(frozen_bound, F)`, or
    /// as the recorded bound frame of an empty one. `None` otherwise.
    ///
    /// Every participant that reopened the slot armed the same floor, so it
    /// presents `F - 1` identically on each of them. A coordinated drop of a
    /// slot that died before any of its input at or above `F` spread may cut
    /// at `F - 1` only when this holds (#964, #968).
    #[cfg(feature = "hot-join")]
    pub(crate) fn reactivation_floor_last_served(&self, handle: PlayerHandle) -> Option<Frame> {
        let floor = self
            .reactivation_floors
            .get(handle.as_usize())
            .and_then(Option::as_ref)?;
        let last = floor.activation_frame.saturating_sub(1);
        (last.is_valid() && floor.presentation(last).is_some()).then_some(last)
    }

    /// The value to freeze the slot of `handle` at if it is dropped again with its cut at `frame`,
    /// before the joiner's first input: the frozen value for `frame` in `(frozen_bound, F)`, and the
    /// input at `frozen_bound` if that window is empty (#968). No cut can be earlier, so there this
    /// is `None`, although the floor may know the frame.
    #[cfg(feature = "hot-join")]
    pub(crate) fn reactivation_floor_input(
        &self,
        handle: PlayerHandle,
        frame: Frame,
    ) -> Option<T::Input> {
        let floor = self
            .reactivation_floors
            .get(handle.as_usize())
            .and_then(Option::as_ref)?;
        let window_is_empty = floor.frozen_bound.saturating_add(1) == floor.activation_frame;
        if frame < floor.frozen_bound || (frame == floor.frozen_bound && !window_is_empty) {
            return None;
        }
        floor.presentation(frame).map(|(input, _status)| input)
    }

    /// Reactivates a frozen/reserved slot at game frame `frame` (host side).
    ///
    /// Used by the host to reactivate a slot when a peer hot-joins, so the slot
    /// resumes accepting that peer's real inputs from `frame` onward. This
    /// repositions only the single target player's input queue via
    /// [`InputQueue::reset_to_frame`] (which also unfreezes it); it does **not**
    /// touch any sync-layer frame counter (`current_frame`,
    /// `last_confirmed_frame`, `last_saved_frame`) — those are driven by the
    /// session's normal advance path.
    ///
    /// After reactivation, [`Self::confirmed_input`] for the reactivated slot is
    /// only valid for frames `>= frame - 1` (see [`InputQueue::reset_to_frame`]'s
    /// "Pre-activation `confirmed_input` surface" note); requesting a lower frame
    /// yields [`InvalidRequestKind::NoConfirmedInput`].
    ///
    /// # Errors
    /// Returns [`FortressError::InvalidPlayerHandle`] if `player_handle` is out
    /// of range for this sync layer (same validation as [`Self::freeze_player`]).
    ///
    /// Note: a negative/`NULL` `frame` is rejected by
    /// [`InputQueue::reset_to_frame`] itself (it reports a violation and leaves
    /// the queue unchanged); this method still returns `Ok(())` for a valid
    /// handle, since the per-queue primitive owns frame validation.
    #[cfg(feature = "hot-join")]
    pub(crate) fn reactivate_player_at_frame(
        &mut self,
        player_handle: PlayerHandle,
        frame: Frame,
    ) -> Result<(), FortressError> {
        if !player_handle.is_valid_player_for(self.num_players) {
            return Err(FortressError::InvalidPlayerHandle {
                handle: player_handle,
                max_handle: PlayerHandle::new(self.num_players.saturating_sub(1)),
            });
        }
        let len = self.input_queues.len();
        let queue = self
            .input_queues
            .get_mut(player_handle.as_usize())
            .ok_or_else(|| input_queue_oob(player_handle.as_usize(), len))?;
        queue.reset_to_frame(frame);
        Ok(())
    }
}
