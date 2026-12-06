//! Seek and snapshot transfer for [`SyncLayer`].
//!
//! Extracted from `sync_layer/mod.rs` as a behavior-preserving module split
//! (#593). This module owns fresh-layer seek validation, snapshot capture, and
//! snapshot injection. It is an inherent-method module, so the public API does
//! not change.

use super::*;

impl<T: Config> SyncLayer<T> {
    /// Fast-forwards a freshly-constructed sync layer to a received snapshot's
    /// activation `frame` (joiner side).
    ///
    /// Intended for a **fresh joiner** layer that is about to load a host's
    /// state snapshot taken at `frame`. Frames before `frame` are considered
    /// done (their effect is already baked into the snapshot's simulated state);
    /// `frame` itself is not yet confirmed.
    ///
    /// # Postconditions (on success)
    /// - [`Self::current_frame`] returns `frame`.
    /// - [`Self::last_confirmed_frame`] returns `frame - 1` (which is
    ///   [`Frame::NULL`] for `frame == 0`).
    /// - [`Self::last_saved_frame`] is unchanged and remains [`Frame::NULL`].
    ///   The snapshot's state is injected into the saved-states cell (and
    ///   `last_saved_frame` set) by a later chunk; this method does not set it.
    /// - Every input queue has been repositioned via
    ///   [`InputQueue::reset_to_frame`] to accept inputs from `frame` onward.
    /// - [`InvariantChecker::check_invariants`] still holds
    ///   (`last_confirmed_frame <= current_frame`, `last_saved_frame <=
    ///   current_frame`, queue count unchanged).
    ///
    /// This is **only** valid for a fresh layer: `current_frame == 0`,
    /// `last_confirmed_frame == Frame::NULL`, `last_saved_frame == Frame::NULL`,
    /// and no queue has accepted or frozen input yet. It overwrites the frame
    /// counters wholesale, so a running layer is rejected before any mutation.
    ///
    /// # Errors
    /// Returns [`FortressError::InvalidFrameStructured`] with
    /// [`InvalidFrameReason::MustBeNonNegative`] if `frame` is negative or
    /// [`Frame::NULL`].
    ///
    /// Returns [`InvalidFrameReason::Custom`] with `"seek target is older than
    /// last_saved_frame"` if `last_saved_frame` is already later than `frame`.
    ///
    /// Returns [`InvalidRequestKind::Custom`] with `"seek_to_frame requires a
    /// fresh SyncLayer"` for any other non-fresh layer state.
    // dead_code: consumed by chunk 5's joiner orchestration.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub(crate) fn seek_to_frame(&mut self, frame: Frame) -> Result<(), FortressError> {
        if frame.as_i32() < 0 {
            return Err(FortressError::InvalidFrameStructured {
                frame,
                reason: InvalidFrameReason::MustBeNonNegative,
            });
        }

        self.validate_fresh_seek_target(frame)?;

        self.current_frame = frame;
        // Frames before `frame` are baked into the loaded snapshot; `frame`
        // itself is not yet confirmed. For `frame == 0` this is `Frame::NULL`.
        self.last_confirmed_frame = safe_frame_sub!(frame, 1, "SyncLayer::seek_to_frame confirmed");
        // `last_saved_frame` is intentionally left unchanged (set by the later
        // snapshot-injection chunk).

        for queue in self.input_queues.iter_mut() {
            queue.reset_to_frame(frame);
        }

        // The freshness precheck above keeps both frame-ordering invariants. In
        // diagnostic builds, report any regression without aborting the process.
        crate::debug_check_invariants!(self, "seek_to_frame must preserve SyncLayer invariants");

        Ok(())
    }

    #[cfg(feature = "hot-join")]
    fn validate_fresh_seek_target(&self, frame: Frame) -> Result<(), FortressError> {
        if !self.last_saved_frame.is_null() && self.last_saved_frame > frame {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "seek_to_frame target {} is before last_saved_frame {}; refusing to violate SyncLayer invariants",
                frame,
                self.last_saved_frame
            );
            return Err(FortressError::InvalidFrameStructured {
                frame,
                reason: InvalidFrameReason::Custom("seek target is older than last_saved_frame"),
            });
        }

        let dirty_queue = self
            .input_queues
            .iter()
            .position(|queue| !queue.last_added_frame().is_null() || queue.is_frozen());
        if self.current_frame != Frame::new(0)
            || !self.last_confirmed_frame.is_null()
            || !self.last_saved_frame.is_null()
            || dirty_queue.is_some()
        {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "seek_to_frame requires a fresh SyncLayer (current_frame {}, last_confirmed_frame {}, last_saved_frame {}, dirty_queue {:?})",
                self.current_frame,
                self.last_confirmed_frame,
                self.last_saved_frame,
                dirty_queue
            );
            return Err(FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::Custom("seek_to_frame requires a fresh SyncLayer"),
            });
        }

        Ok(())
    }

    /// Reads the saved state and checksum at `frame` for a hot-join snapshot
    /// (host side).
    ///
    /// Returns `Some((state, checksum))` only when the circular-buffer slot for
    /// `frame` actually holds `frame` and contains data: [`SavedStates`] indexes
    /// by `frame % len`, so a slot can hold a *different* (later or earlier)
    /// frame after the buffer wraps. The `cell.frame() == frame` guard rejects
    /// that stale/wrapped case (mirroring [`Self::saved_state_by_frame`] /
    /// [`Self::load_frame`]). Returns `None` when the slot is stale, empty
    /// (`cell.load()` is `None`), or `frame` is invalid for `get_cell`.
    ///
    /// This is a pure read: no sync-layer state is mutated.
    // dead_code: consumed by chunk 5's host snapshot orchestration; only the
    // sync-layer accessor lands in this chunk.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub(crate) fn capture_snapshot_state(&self, frame: Frame) -> Option<(T::State, Option<u128>)>
    where
        // `cell.load()` clones the saved state out of the cell. `Config::State`
        // is not unconditionally `Clone` in every feature combination (e.g.
        // `hot-join` without `sync-send`), so the bound is stated locally.
        T::State: Clone,
    {
        let cell = self.saved_states.get_cell(frame).ok()?;
        if cell.frame() != frame {
            return None;
        }
        let state = cell.load()?;
        Some((state, cell.checksum()))
    }

    /// Injects a received hot-join snapshot's `state` into the saved-states cell
    /// at `frame` and returns the [`FortressRequest::LoadGameState`] the joiner
    /// must emit so the user restores it (joiner side).
    ///
    /// Writes the cell via [`GameStateCell::save`] and sets
    /// [`Self::last_saved_frame`] to `frame` (the snapshot is now the joiner's
    /// most recent saved state), then returns the same `LoadGameState { cell,
    /// frame }` shape [`Self::load_frame`] constructs. Must be called *after*
    /// [`Self::seek_to_frame`] has repositioned the layer to the same `frame`
    /// (seek resets the queues and frame counters; this injection writes the
    /// cell and `last_saved_frame`).
    ///
    /// # Errors
    /// Returns the structured error from [`SavedStates::get_cell`] when `frame`
    /// is negative or the saved-state ring is internally inconsistent.
    ///
    /// Returns [`InvalidFrameReason::Custom`] with `"snapshot injection frame
    /// must match current_frame"` if called out of order for a frame different
    /// from [`Self::current_frame`].
    ///
    /// Returns [`InvalidFrameReason::MissingState`] if the cell write is
    /// rejected defensively.
    // dead_code: consumed by chunk 5's joiner snapshot orchestration.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub(crate) fn inject_snapshot_state(
        &mut self,
        frame: Frame,
        state: T::State,
        checksum: Option<u128>,
    ) -> Result<FortressRequest<T>, FortressError> {
        if frame != self.current_frame {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "inject_snapshot_state frame {} does not match current_frame {}; refusing to violate SyncLayer invariants",
                frame,
                self.current_frame
            );
            return Err(FortressError::InvalidFrameStructured {
                frame,
                reason: InvalidFrameReason::Custom(
                    "snapshot injection frame must match current_frame",
                ),
            });
        }

        let cell = self.saved_states.get_cell(frame)?;
        // `GameStateCell::save` only returns `false` for a `Frame::NULL`, which
        // `get_cell` above already rejects (it errors on any frame < 0). Propagate
        // the result anyway so this stays correct if either guard ever changes,
        // and so `last_saved_frame` is never advanced for a write that did not
        // land.
        if !cell.save(frame, Some(state), checksum) {
            return Err(FortressError::InvalidFrameStructured {
                frame,
                reason: InvalidFrameReason::MissingState,
            });
        }
        self.last_saved_frame = frame;
        crate::debug_check_invariants!(
            self,
            "inject_snapshot_state must preserve SyncLayer invariants"
        );
        Ok(FortressRequest::LoadGameState { cell, frame })
    }
}
