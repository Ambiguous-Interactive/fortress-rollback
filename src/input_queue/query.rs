//! Prediction, retained-history queries, and backfill installation for
//! [`InputQueue`].
//!
//! Extracted from `input_queue/mod.rs` as a behavior-preserving module split
//! (#593). This module owns frame-delay prediction, confirmed/retained input
//! queries, and backfill validation/installation. It is an inherent-method
//! module, so the public API does not change.

use super::*;

/// The fields of an [`InputQueue`] that `reset_prediction` and a replay's
/// `input` calls overwrite. See [`InputQueue::prediction_checkpoint`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct PredictionCheckpoint<I: Copy + Eq> {
    prediction: PlayerInput<I>,
    first_incorrect_frame: Frame,
    last_requested_frame: Frame,
}

impl<T: Config> InputQueue<T> {
    /// Sets the frame delay for this input queue.
    ///
    /// # Behavior
    ///
    /// - **No-op:** If `delay` equals the current frame delay, no change is made.
    /// - **Initial setup:** If no inputs have been added yet, the delay is updated directly.
    /// - **Mid-session increase:** If `delay` is larger than the current delay and
    ///   inputs have already been added, the gap created by the larger delay is filled
    ///   by replicating the most recent input. This preserves the sequential invariant
    ///   `input.frame + frame_delay == last_added_frame + 1` for the next user input.
    /// - **Mid-session decrease:** Decreasing the delay mid-session is **not
    ///   supported**: it would require dropping already-queued (and potentially
    ///   already-sent) inputs. Returns
    ///   [`InvalidRequestKind::InputDelayDecreaseUnsupported`] in that case.
    ///
    /// # Mid-session delay change
    ///
    /// Increasing the delay replicates the most recently added input across the new
    /// gap. This matches the strategy used by [`advance_queue_head`] for initial
    /// delay setup, and is consistent with what the network protocol expects (the
    /// remote peer must observe the same input sequence on both sides). The
    /// trade-off is that "held" inputs (e.g., an attack button) will continue for
    /// the gap frames; applications that need different gap-fill semantics should
    /// call this method only when no input is held.
    ///
    /// Decreasing the delay mid-session is rejected because it would require
    /// discarding already-queued inputs. Set the desired delay before adding any
    /// inputs (typically via the session builder).
    ///
    /// # Errors
    /// - Returns [`InvalidRequestKind::FrameDelayTooLarge`] if `delay > max_frame_delay()`.
    /// - Returns [`InvalidRequestKind::InputDelayDecreaseUnsupported`] if `delay` is less
    ///   than the current delay and inputs have already been added.
    /// - Returns [`InternalErrorKind::InputQueueGapFillFailed`] if gap-fill replication
    ///   fails (indicates an internal invariant violation).
    ///
    /// [`advance_queue_head`]: Self::advance_queue_head
    pub fn set_frame_delay(&mut self, delay: usize) -> Result<(), FortressError> {
        self.set_frame_delay_with_reclaim_floor(delay, None)
    }

    pub(crate) fn set_frame_delay_reclaiming_before(
        &mut self,
        delay: usize,
        reclaim_before: Frame,
    ) -> Result<(), FortressError> {
        self.set_frame_delay_with_reclaim_floor(delay, Some(reclaim_before))
    }

    fn set_frame_delay_with_reclaim_floor(
        &mut self,
        delay: usize,
        reclaim_before: Option<Frame>,
    ) -> Result<(), FortressError> {
        // Frozen queues represent a dropped peer under ContinueWithout. Once
        // frozen, their simulation input must remain stable regardless of
        // later queue mutation attempts, and `set_frame_delay` is contractually
        // a silent no-op. This guard MUST precede any validation (including the
        // `delay > max_frame_delay()` check) so an out-of-range delay does not
        // surface an error on a queue whose owner is already gone.
        if self.frozen {
            return Ok(());
        }

        let max_delay = self.max_frame_delay();
        if delay > max_delay {
            return Err(InvalidRequestKind::FrameDelayTooLarge { delay, max_delay }.into());
        }

        // No-op: nothing to do.
        if delay == self.frame_delay {
            return Ok(());
        }

        // Initial setup before any inputs — safe to just update.
        if self.last_added_frame.is_null() {
            self.frame_delay = delay;
            return Ok(());
        }

        // Decreasing delay mid-session is unsupported: it would require dropping
        // already-queued (and potentially already-sent) inputs.
        if delay < self.frame_delay {
            return Err(InvalidRequestKind::InputDelayDecreaseUnsupported {
                current: self.frame_delay,
                requested: delay,
            }
            .into());
        }

        // Increasing delay mid-session: replicate the most-recent input to fill the
        // gap created by the larger delay. This preserves the sequential invariant
        // `input.frame + frame_delay == last_added_frame + 1` for the next user
        // input. Replicating the last input is the same strategy used by
        // `advance_queue_head` for initial-delay setup.
        let delta = delay - self.frame_delay;
        let prev_position = match self.head {
            0 => self.queue_length - 1,
            _ => self.head - 1,
        };
        let last_input = match self.inputs.get(prev_position) {
            Some(input) => *input,
            None => {
                return Err(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::IndexOutOfBounds(IndexOutOfBounds {
                        name: "inputs",
                        index: prev_position,
                        length: self.inputs.len(),
                    }),
                });
            },
        };
        let snapshot_head = self.head;
        let snapshot_tail = self.tail;
        let snapshot_length = self.length;
        let snapshot_first_frame = self.first_frame;
        let snapshot_last_added_frame = self.last_added_frame;
        let snapshot_first_incorrect_frame = self.first_incorrect_frame;
        let snapshot_last_requested_frame = self.last_requested_frame;
        let snapshot_frame_delay = self.frame_delay;
        let snapshot_inputs = self.inputs.clone();
        let snapshot_prediction = self.prediction;
        let snapshot_last_confirmed_input = self.last_confirmed_input;
        let snapshot_reclaimed_floor_input = self.reclaimed_floor_input;

        for _ in 0..delta {
            let next_frame = safe_frame_add!(
                self.last_added_frame,
                1,
                "InputQueue::set_frame_delay gap fill"
            );
            // Replicate the previous input's payload at the new frame.
            let filler = PlayerInput {
                frame: next_frame,
                input: last_input.input,
            };
            let inserted = self.add_input_by_frame(filler, next_frame, reclaim_before);
            if !inserted || self.last_added_frame != next_frame {
                if inserted {
                    // Unreachable by construction: `add_input_by_frame` sets
                    // `last_added_frame` to the inserted frame on every success
                    // path. Retained as fail-closed defense.
                    report_violation!(
                        ViolationSeverity::Critical,
                        ViolationKind::InputQueue,
                        "add_input_by_frame retained frame {} but last_added_frame is {}",
                        next_frame,
                        self.last_added_frame
                    );
                }
                self.head = snapshot_head;
                self.tail = snapshot_tail;
                self.length = snapshot_length;
                self.first_frame = snapshot_first_frame;
                self.last_added_frame = snapshot_last_added_frame;
                self.first_incorrect_frame = snapshot_first_incorrect_frame;
                self.last_requested_frame = snapshot_last_requested_frame;
                self.frame_delay = snapshot_frame_delay;
                self.inputs = snapshot_inputs;
                self.prediction = snapshot_prediction;
                self.last_confirmed_input = snapshot_last_confirmed_input;
                self.reclaimed_floor_input = snapshot_reclaimed_floor_input;

                return Err(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::InputQueueGapFillFailed { frame: next_frame },
                });
            }
        }

        self.frame_delay = delay;
        Ok(())
    }

    /// Returns the current frame delay for this input queue.
    #[must_use]
    pub fn frame_delay(&self) -> usize {
        self.frame_delay
    }

    /// Returns the most recently added input frame, or [`Frame::NULL`] if no
    /// inputs have been added yet.
    ///
    /// # Note
    /// This accessor is exposed for use by the session/protocol layer to
    /// coordinate the network-level pending-output queue with the input queue
    /// after a mid-session frame-delay change.
    #[must_use]
    pub(crate) fn last_added_frame(&self) -> Frame {
        self.last_added_frame
    }

    /// Returns the most recently confirmed input value for this player, or
    /// `None` if no inputs have ever been added.
    ///
    /// Used by the sync layer to surface the last good input as the dropped
    /// peer's reported input after a graceful peer drop, paired with status
    /// [`crate::InputStatus::Disconnected`].
    #[must_use]
    pub(crate) fn last_confirmed_input(&self) -> Option<T::Input> {
        self.last_confirmed_input
    }

    /// Resets the prediction state.
    pub fn reset_prediction(&mut self) {
        self.prediction.frame = Frame::NULL;
        self.first_incorrect_frame = Frame::NULL;
        self.last_requested_frame = Frame::NULL;
    }

    /// Captures the prediction state that a rollback's reset and replay
    /// overwrite, so a failed replay can put it back (#900).
    pub(crate) fn prediction_checkpoint(&self) -> PredictionCheckpoint<T::Input> {
        PredictionCheckpoint {
            prediction: self.prediction,
            first_incorrect_frame: self.first_incorrect_frame,
            last_requested_frame: self.last_requested_frame,
        }
    }

    /// Restores the state [`Self::prediction_checkpoint`] captured.
    pub(crate) fn restore_prediction_checkpoint(
        &mut self,
        checkpoint: PredictionCheckpoint<T::Input>,
    ) {
        self.prediction = checkpoint.prediction;
        self.first_incorrect_frame = checkpoint.first_incorrect_frame;
        self.last_requested_frame = checkpoint.last_requested_frame;
    }

    /// Returns a `PlayerInput` only if the input for the requested frame is confirmed.
    /// In contrast to `input()`, this will not return a prediction if there is no confirmed input for the frame.
    pub fn confirmed_input(
        &self,
        requested_frame: Frame,
    ) -> Result<PlayerInput<T::Input>, crate::FortressError> {
        // A negative frame (including `Frame::NULL` = -1) must not wrap through
        // `as usize` into a ring slot: slot `queue_length - 1` may hold a blank
        // `Frame::NULL` entry whose stamped frame matches the request, which
        // would fabricate a "confirmed" default input that never existed.
        if requested_frame.as_i32() < 0 {
            return Err(InvalidRequestKind::NoConfirmedInput {
                frame: requested_frame,
            }
            .into());
        }
        if let Some(input) = self.reclaimed_floor_input {
            if input.frame == requested_frame {
                return Ok(input);
            }
        }
        let offset = requested_frame.as_i32() as usize % self.queue_length;

        let input = self
            .inputs
            .get(offset)
            .ok_or(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::IndexOutOfBounds(IndexOutOfBounds {
                    name: "inputs",
                    index: offset,
                    length: self.inputs.len(),
                }),
            })?;
        if input.frame == requested_frame {
            return Ok(*input);
        }

        // the requested confirmed input should not be before a prediction. We should not have asked for a known incorrect frame.
        Err(InvalidRequestKind::NoConfirmedInput {
            frame: requested_frame,
        }
        .into())
    }

    /// Returns the maximal contiguous retained interval ending at the queue's
    /// current confirmed high-water.
    ///
    /// The lookup is bounded by the configured queue length. It also recognizes
    /// the single reclaimed rollback-floor slot when that slot is contiguous
    /// with the ring. `None` means the queue currently retains no confirmed
    /// input (a fresh or reset queue).
    #[must_use]
    pub(crate) fn retained_input_range(&self) -> Option<RetainedInputRange> {
        if self.length == 0 || self.length > self.queue_length {
            return None;
        }
        let first_in_ring = self.inputs.get(self.tail)?.frame;
        let last = self.last_added_frame;
        if !first_in_ring.is_valid() || !last.is_valid() {
            return None;
        }
        let expected_length = frame_distance_usize(first_in_ring, last)?.checked_add(1)?;
        if expected_length != self.length {
            return None;
        }
        let first = self
            .reclaimed_floor_input
            .filter(|reclaimed| {
                reclaimed
                    .frame
                    .as_i32()
                    .checked_add(1)
                    .is_some_and(|next| Frame::new(next) == first_in_ring)
            })
            .map_or(first_in_ring, |reclaimed| reclaimed.frame);
        Some(RetainedInputRange { first, last })
    }

    pub(super) fn retained_confirmed_input(
        &self,
        frame: Frame,
    ) -> Result<PlayerInput<T::Input>, RetainedHistoryError> {
        let retained = self
            .retained_input_range()
            .ok_or(RetainedHistoryError::MissingRetainedInput { frame })?;
        if frame < retained.first || frame > retained.last {
            return Err(RetainedHistoryError::MissingRetainedInput { frame });
        }
        self.confirmed_input(frame)
            .map_err(|_error| RetainedHistoryError::MissingRetainedInput { frame })
    }

    /// Validates an overlap-plus-suffix backfill without mutating the queue.
    /// Returns the index at which the missing suffix begins.
    fn validate_missing_backfill(
        &self,
        inputs: &[PlayerInput<T::Input>],
        reclaim_before: Frame,
    ) -> Result<usize, RetainedHistoryError> {
        if inputs.len() > self.queue_length {
            return Err(RetainedHistoryError::TooManyInputs {
                count: inputs.len(),
                maximum: self.queue_length,
            });
        }
        if !reclaim_before.is_valid() {
            return Err(RetainedHistoryError::InvalidFrame {
                frame: reclaim_before,
            });
        }

        for pair in inputs.windows(2) {
            let Some(previous) = pair.first() else {
                return Err(RetainedHistoryError::Invariant);
            };
            let Some(current) = pair.get(1) else {
                return Err(RetainedHistoryError::Invariant);
            };
            if !previous.frame.is_valid() {
                return Err(RetainedHistoryError::InvalidFrame {
                    frame: previous.frame,
                });
            }
            let Some(expected) = previous.frame.as_i32().checked_add(1) else {
                return Err(RetainedHistoryError::InvalidFrame {
                    frame: previous.frame,
                });
            };
            let expected = Frame::new(expected);
            if current.frame != expected {
                return Err(RetainedHistoryError::NonSequential {
                    expected,
                    actual: current.frame,
                });
            }
        }
        if let Some(last) = inputs.last() {
            if !last.frame.is_valid() {
                return Err(RetainedHistoryError::InvalidFrame { frame: last.frame });
            }
        }

        if self.frozen && !inputs.is_empty() {
            return Err(RetainedHistoryError::Frozen);
        }
        if self.inputs.len() != self.queue_length
            || self.head >= self.queue_length
            || self.tail >= self.queue_length
            || self.length > self.queue_length
        {
            return Err(RetainedHistoryError::Invariant);
        }

        if !self.last_added_frame.is_null() {
            let previous = if self.head == 0 {
                self.queue_length.saturating_sub(1)
            } else {
                self.head.saturating_sub(1)
            };
            if self
                .inputs
                .get(previous)
                .is_none_or(|input| input.frame != self.last_added_frame)
            {
                return Err(RetainedHistoryError::Invariant);
            }
        }

        let mut missing_from = inputs.len();
        for (index, incoming) in inputs.iter().enumerate() {
            if incoming.frame > self.last_added_frame {
                missing_from = index;
                break;
            }
            match self.retained_confirmed_input(incoming.frame) {
                Ok(retained) => {
                    if retained.input != incoming.input {
                        return Err(RetainedHistoryError::ConflictingOverlap {
                            frame: incoming.frame,
                        });
                    }
                },
                // The overlap prefix was already confirmed and has since been
                // evicted from the ring. Its value is fixed in local history and
                // the chunk's copy is never installed, so the comparison is
                // skipped; a still-retained overlap is always compared above.
                // The single reclaimed rollback-floor slot is still observable
                // through `confirmed_input` even when it is no longer
                // contiguous with the ring, so a conflicting backfill for that
                // frame must still be rejected instead of silently accepted.
                Err(RetainedHistoryError::MissingRetainedInput { .. }) => {
                    if let Some(reclaimed) = self.reclaimed_floor_input {
                        if reclaimed.frame == incoming.frame && reclaimed.input != incoming.input {
                            return Err(RetainedHistoryError::ConflictingOverlap {
                                frame: incoming.frame,
                            });
                        }
                    }
                },
                Err(error) => return Err(error),
            }
        }
        if let Some(first_missing) = inputs.get(missing_from) {
            let expected = if self.last_added_frame.is_null() {
                Frame::new(0)
            } else {
                let Some(next) = self.last_added_frame.as_i32().checked_add(1) else {
                    return Err(RetainedHistoryError::InvalidFrame {
                        frame: self.last_added_frame,
                    });
                };
                Frame::new(next)
            };
            if first_missing.frame != expected {
                return Err(RetainedHistoryError::GapBeforeBackfill {
                    expected,
                    actual: first_missing.frame,
                });
            }
        }

        let missing = inputs.len().saturating_sub(missing_from);
        let evictions = self
            .length
            .saturating_add(missing)
            .saturating_sub(self.queue_length);
        for offset in 0..evictions {
            let Some(index) = circular_index_add(self.tail, offset, self.queue_length) else {
                return Err(RetainedHistoryError::Invariant);
            };
            let Some(oldest) = self.inputs.get(index) else {
                return Err(RetainedHistoryError::Invariant);
            };
            if oldest.frame > reclaim_before {
                return Err(RetainedHistoryError::CapacityExhausted {
                    oldest: oldest.frame,
                    reclaim_before,
                });
            }
        }

        Ok(missing_from)
    }

    /// Installs only the missing sequential suffix of `inputs` after validating
    /// every retained overlap and every required eviction.
    ///
    /// Validation completes before the first mutation, so a conflict, gap,
    /// bounds failure, or missing overlap leaves the queue byte-for-byte
    /// unchanged. The returned count is the number of newly installed frames.
    pub(crate) fn install_missing_backfill(
        &mut self,
        inputs: &[PlayerInput<T::Input>],
        reclaim_before: Frame,
    ) -> Result<usize, RetainedHistoryError> {
        let missing_from = self.validate_missing_backfill(inputs, reclaim_before)?;
        let missing = inputs.len().saturating_sub(missing_from);
        for input in inputs.iter().skip(missing_from).copied() {
            // All fallible structural/capacity conditions in `add_input_by_frame`
            // were checked above while holding the exclusive queue borrow.
            if !self.add_input_by_frame(input, input.frame, Some(reclaim_before)) {
                return Err(RetainedHistoryError::Invariant);
            }
        }
        Ok(missing)
    }
}
