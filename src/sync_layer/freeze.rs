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

    /// Unfreezes the input queue for a specific player, the counterpart to
    /// [`Self::freeze_player`].
    ///
    /// After this call, [`Self::add_remote_input`] for `player_handle` is no
    /// longer silently dropped (the underlying [`InputQueue::add_input`] resumes
    /// accepting inputs). Used when a previously gracefully-dropped slot is
    /// reactivated by a hot-joining peer. Callers reactivating a slot at a
    /// non-zero activation frame typically use
    /// [`Self::reactivate_player_at_frame`] instead, which also repositions the
    /// queue.
    ///
    /// # Errors
    /// Returns [`FortressError::InvalidPlayerHandle`] if `player_handle` is out
    /// of range for this sync layer (same validation as [`Self::freeze_player`]).
    ///
    /// [`InputQueue::add_input`]: crate::__internal::InputQueue::add_input
    // dead_code: consumed by chunk 5's session orchestration; only the sync-layer
    // primitive lands in this chunk.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub(crate) fn unfreeze_player(
        &mut self,
        player_handle: PlayerHandle,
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
        queue.unfreeze();
        Ok(())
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

    /// Arms the pre-activation serving floor for a reactivated slot — see
    /// [`ReactivationFloor`]. Must be called at the moment of reactivation
    /// (immediately after [`Self::reactivate_player_at_frame`], before any
    /// input processing): the frozen value is captured from the queue's
    /// still-preserved `last_confirmed_input`, which the joiner's first real
    /// confirm would overwrite.
    ///
    /// Re-arming (a later reactivation of the same slot) overwrites the
    /// floor. A subsequent re-freeze deliberately leaves the floor armed:
    /// frames above the restored frozen bound are then served by the ordinary
    /// frozen branch before the floor is consulted, and frames at or below it
    /// are served exactly as they would have been: the recorded bound frame
    /// of an empty window as first presented, everything else failing closed.
    ///
    /// # Errors
    /// Returns [`FortressError::InvalidPlayerHandle`] if `player_handle` is
    /// out of range for this sync layer.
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
        let frozen_input = self
            .input_queues
            .get(player_handle.as_usize())
            .and_then(InputQueue::last_confirmed_input);
        let len = self.reactivation_floors.len();
        let slot = self
            .reactivation_floors
            .get_mut(player_handle.as_usize())
            .ok_or_else(|| input_queue_oob(player_handle.as_usize(), len))?;
        // With an empty window, record how frame `frozen_bound` was
        // presented (#968). An earlier floor that served it decided its
        // presentation (defense in depth: survivors reject a reopen at or
        // below a committed activation frame, so this is not expected).
        // Otherwise it was the slot's last live frame, whose real input every
        // survivor holds as the agreed frozen value. It presents as a live,
        // `Confirmed` input, as a certified cut's re-simulation of it does; a
        // survivor that predicted it correctly ran it as `Predicted`, which
        // differs only in a status the peers need not agree on. With no
        // captured value it stays unservable.
        let bound = if frozen_bound.is_valid() && frozen_bound.saturating_add(1) == activation_frame
        {
            slot.as_ref()
                .and_then(|earlier| earlier.presentation(frozen_bound))
                .or_else(|| frozen_input.map(|input| (input, InputStatus::Confirmed)))
        } else {
            None
        };
        *slot = Some(ReactivationFloor {
            activation_frame,
            frozen_bound,
            frozen_input,
            bound,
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

    /// The input the armed [`ReactivationFloor`] of `handle` serves at
    /// `frame`, as [`Self::confirmed_inputs`] serves it: its captured frozen
    /// value (the default input when none was captured) for `frame` in
    /// `(frozen_bound, F)`, the recorded value at `frozen_bound` when the
    /// window is empty (#968), and `None` anywhere else.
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
    /// yields [`InvalidRequestKind::NoConfirmedInput`](crate::error::InvalidRequestKind::NoConfirmedInput).
    ///
    /// # Errors
    /// Returns [`FortressError::InvalidPlayerHandle`] if `player_handle` is out
    /// of range for this sync layer (same validation as [`Self::freeze_player`]).
    ///
    /// Note: a negative/`NULL` `frame` is rejected by
    /// [`InputQueue::reset_to_frame`] itself (it reports a violation and leaves
    /// the queue unchanged); this method still returns `Ok(())` for a valid
    /// handle, since the per-queue primitive owns frame validation.
    // dead_code: consumed by chunk 5's host orchestration.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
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
