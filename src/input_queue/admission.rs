//! Input admission, queue advancement, and invariants for [`InputQueue`].
//!
//! Extracted from `input_queue/mod.rs` as a behavior-preserving module split
//! (#593). This module owns input insertion, queue-head advancement, and
//! invariant checks. It is an inherent-method module, so the public API does
//! not change.

use super::*;

impl<T: Config> InputQueue<T> {
    /// Adds an input frame to the queue. Will consider the set frame delay.
    ///
    /// If the queue has been frozen via [`Self::freeze`], this method is a
    /// no-op: it returns the queue's current `last_added_frame` (which may be
    /// [`Frame::NULL`] if no input was ever added) without modifying any
    /// queue state. Returning the existing `last_added_frame` rather than
    /// [`Frame::NULL`] avoids signalling a "drop" to callers that distinguish
    /// drops from accepted inputs while still indicating no progress was made.
    pub fn add_input(&mut self, input: PlayerInput<T::Input>) -> Frame {
        self.add_input_with_reclaim_floor(input, None)
    }

    /// Adds input while allowing storage through `reclaim_before` to be moved
    /// out of a full ring. Frames strictly before the floor are discarded; the
    /// floor itself is retained in the bounded side slot. The sync layer
    /// supplies this global floor so one player's recovery cannot lose inputs
    /// that another player's rollback still needs.
    pub(crate) fn add_input_reclaiming_before(
        &mut self,
        input: PlayerInput<T::Input>,
        reclaim_before: Frame,
    ) -> Frame {
        self.add_input_with_reclaim_floor(input, Some(reclaim_before))
    }

    fn add_input_with_reclaim_floor(
        &mut self,
        input: PlayerInput<T::Input>,
        reclaim_before: Option<Frame>,
    ) -> Frame {
        if self.frozen {
            // Silently ignore inputs while frozen. Return the existing
            // last_added_frame so callers do not interpret this as a "drop"
            // (Frame::NULL). No queue state is mutated.
            return self.last_added_frame;
        }

        // Verify that inputs are passed in sequentially by the user, regardless of frame delay.
        let input_with_delay = safe_frame_add!(
            input.frame,
            self.frame_delay as i32,
            "InputQueue::add_input delay"
        );
        let expected_frame =
            safe_frame_add!(self.last_added_frame, 1, "InputQueue::add_input expected");
        if !self.last_added_frame.is_null() && input_with_delay != expected_frame {
            // drop the input if not given sequentially
            return Frame::NULL;
        }

        // Move the queue head to the correct point in preparation to input the frame into the queue.
        let new_frame = self.advance_queue_head(input.frame, reclaim_before);
        // if the frame is valid, then add the input
        if !new_frame.is_null() && !self.add_input_by_frame(input, new_frame, reclaim_before) {
            // Invariant violation occurred during add
            return Frame::NULL;
        }
        new_frame
    }

    /// Adds an input frame to the queue at the given frame number. If there are predicted inputs, we will check those and mark them as incorrect, if necessary.
    /// Returns true if the input was added successfully, false if an invariant violation was detected.
    pub(super) fn add_input_by_frame(
        &mut self,
        input: PlayerInput<T::Input>,
        frame_number: Frame,
        reclaim_before: Option<Frame>,
    ) -> bool {
        let previous_position = match self.head {
            0 => self.queue_length - 1,
            _ => self.head - 1,
        };

        // Verify inputs are added sequentially
        let expected_next = safe_frame_add!(
            self.last_added_frame,
            1,
            "InputQueue::add_input_by_frame expected"
        );
        if !self.last_added_frame.is_null() && frame_number != expected_next {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InputQueue,
                "Input frame {} is not sequential (last_added={})",
                frame_number,
                self.last_added_frame
            );
            return false;
        }
        if frame_number != 0 {
            let expected_prev =
                safe_frame_sub!(frame_number, 1, "InputQueue::add_input_by_frame prev");
            if let Some(prev_input) = self.inputs.get(previous_position) {
                if prev_input.frame != expected_prev {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::InputQueue,
                        "Previous input frame {} does not precede current frame {}",
                        prev_input.frame,
                        frame_number
                    );
                    return false;
                }
            } else {
                report_violation!(
                    ViolationSeverity::Critical,
                    ViolationKind::InputQueue,
                    "Invalid previous_position {} in add_input_by_frame",
                    previous_position
                );
                return false;
            }
        }

        // A recovery batch may legitimately contain a full prediction window
        // while the ring still retains one or more older confirmed inputs.
        // The sync layer supplies the GLOBAL rollback-window floor. Reclaim
        // exactly one older slot before writing, but never infer safety from
        // this queue's local prediction state: another player's earlier
        // mismatch may require this queue's inputs during the same rollback.
        // If the displaced frame is exactly the floor, preserve it in the
        // single side slot rather than losing a still-valid rollback input.
        if self.length == self.queue_length {
            let Some(oldest) = self.inputs.get(self.tail) else {
                report_violation!(
                    ViolationSeverity::Critical,
                    ViolationKind::InputQueue,
                    "Invalid tail index {} while reclaiming a full input queue",
                    self.tail
                );
                return false;
            };
            let safe_to_evict = reclaim_before.is_some_and(|floor| oldest.frame <= floor);
            if !safe_to_evict {
                if let Some(floor) = reclaim_before {
                    report_violation!(
                        ViolationSeverity::Critical,
                        ViolationKind::InputQueue,
                        "Input queue capacity {} exhausted: oldest frame {} is newer than the reclaim floor {} (first incorrect {}, last requested {})",
                        self.queue_length,
                        oldest.frame,
                        floor,
                        self.first_incorrect_frame,
                        self.last_requested_frame
                    );
                } else {
                    report_violation!(
                        ViolationSeverity::Critical,
                        ViolationKind::InputQueue,
                        "Input queue capacity {} exhausted with no reclaim floor (oldest frame {}, first incorrect {}, last requested {})",
                        self.queue_length,
                        oldest.frame,
                        self.first_incorrect_frame,
                        self.last_requested_frame
                    );
                }
                return false;
            }
            if reclaim_before.is_some_and(|floor| oldest.frame == floor) {
                self.reclaimed_floor_input = Some(*oldest);
            }
            let Some(next_tail) = circular_index_add(self.tail, 1, self.queue_length) else {
                report_violation!(
                    ViolationSeverity::Critical,
                    ViolationKind::InputQueue,
                    "Failed to advance tail {} while reclaiming a full input queue of length {}",
                    self.tail,
                    self.queue_length
                );
                return false;
            };
            self.tail = next_tail;
            self.length -= 1;
        }

        // Add the frame to the back of the queue
        if let Some(head_input) = self.inputs.get_mut(self.head) {
            *head_input = input;
            head_input.frame = frame_number;
        } else {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::InputQueue,
                "Invalid head index {} in add_input_by_frame",
                self.head
            );
            return false;
        }
        let Some(next_head) = circular_index_add(self.head, 1, self.queue_length) else {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::InputQueue,
                "Failed to advance head {} within queue length {}",
                self.head,
                self.queue_length
            );
            return false;
        };
        let Some(next_length) = self.length.checked_add(1) else {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::InputQueue,
                "Queue length overflow while adding input (length={}, capacity={})",
                self.length,
                self.queue_length
            );
            return false;
        };
        self.head = next_head;
        self.length = next_length;
        if self.length >= self.configured_length.saturating_sub(1) {
            self.within_one_slot_of_capacity_seen = true;
        }
        if self.length >= self.queue_length.saturating_sub(1) {
            self.within_one_slot_of_physical_capacity_seen = true;
        }

        // Verify queue doesn't overflow
        if self.length > self.queue_length {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::InputQueue,
                "Queue overflow: length {} exceeds capacity {}",
                self.length,
                self.queue_length
            );
            // Restore invariant by capping length
            self.length = self.queue_length;
            return false;
        }

        self.first_frame = false;
        self.last_added_frame = frame_number;

        // Update the last confirmed input. This is critical for deterministic predictions.
        // All inputs added to the queue are confirmed (either local or received from network).
        self.last_confirmed_input = Some(input.input);

        // We have been predicting. See if the inputs we've gotten match what we've been predicting. If so, don't worry about it.
        if !self.prediction.frame.is_null() {
            if frame_number != self.prediction.frame {
                // IMPOSSIBLE STATE. A prediction episode enters at the queue's
                // first missing frame (see `input`) and advances by exactly one
                // per accepted arrival, while the sequential guards above force
                // `frame_number == last_added_frame + 1`, so the two always
                // agree. If the bookkeeping is ever observed broken, fail
                // TOWARD rollback: the input was physically added above, so
                // silently skipping the misprediction comparison would leave a
                // permanently divergent applied trajectory with no rollback and
                // no event (finding F17). Conservatively mark the earlier of
                // the two frames as mispredicted so the next `advance_frame`
                // re-simulates through both, and realign the episode to the
                // arrival so subsequent arrivals keep being compared.
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InputQueue,
                    "Frame {} doesn't match prediction frame {}",
                    frame_number,
                    self.prediction.frame
                );
                if self.first_incorrect_frame.is_null() {
                    self.first_incorrect_frame = cmp::min(frame_number, self.prediction.frame);
                }
                self.prediction.frame = safe_frame_add!(
                    frame_number,
                    1,
                    "InputQueue::add_input_by_frame prediction realign"
                );
                return true;
            }

            // Remember the first input which was incorrect so we can report it
            if self.first_incorrect_frame.is_null() && !self.prediction.equal(&input, true) {
                self.first_incorrect_frame = frame_number;
            }

            // If this input is the same frame as the last one requested and we still haven't found any mispredicted inputs, we can exit prediction mode.
            // Otherwise, advance the prediction frame count up.
            if self.prediction.frame == self.last_requested_frame
                && self.first_incorrect_frame.is_null()
            {
                self.prediction.frame = Frame::NULL;
            } else {
                self.prediction.frame = safe_frame_add!(
                    self.prediction.frame,
                    1,
                    "InputQueue::add_input_by_frame prediction"
                );
            }
        }

        true
    }

    /// Advances the queue head to the next frame, handling frame delay by filling gaps.
    ///
    /// When frame delay is configured, this function fills the gap between the expected
    /// frame and the actual input frame by replicating the previous input. This is
    /// necessary for initial inputs when delay > 0.
    ///
    /// Returns [`Frame::NULL`] if the input would be out of order (expected > input with delay).
    /// Otherwise, returns the frame number with delay applied.
    ///
    /// # Note on mid-session delay changes
    ///
    /// Mid-session **increases** of `frame_delay` are supported (see
    /// [`set_frame_delay`]); the gap created by the larger delay is back-filled by
    /// replicating the most recently added input, performed inside `set_frame_delay`
    /// itself. By the time the next user input reaches `add_input` after such an
    /// increase, the queue's `last_added_frame` has already been advanced so that the
    /// sequential invariant `input_frame + frame_delay == last_added_frame + 1` holds
    /// without needing another gap-fill in this function.
    ///
    /// Mid-session **decreases** of `frame_delay` are rejected by `set_frame_delay`
    /// and therefore do not reach this function.
    ///
    /// [`set_frame_delay`]: Self::set_frame_delay
    /// [`add_input`]: Self::add_input
    pub(super) fn advance_queue_head(
        &mut self,
        mut input_frame: Frame,
        reclaim_before: Option<Frame>,
    ) -> Frame {
        let previous_position = match self.head {
            0 => self.queue_length - 1,
            _ => self.head - 1,
        };

        let mut expected_frame = if self.first_frame {
            Frame::new(0)
        } else {
            match self.inputs.get(previous_position) {
                Some(prev_input) => {
                    safe_frame_add!(
                        prev_input.frame,
                        1,
                        "InputQueue::advance_queue_head expected"
                    )
                },
                None => {
                    report_violation!(
                        ViolationSeverity::Critical,
                        ViolationKind::InputQueue,
                        "Invalid previous_position {} in advance_queue_head",
                        previous_position
                    );
                    return Frame::NULL;
                },
            }
        };

        input_frame = safe_frame_add!(
            input_frame,
            self.frame_delay as i32,
            "InputQueue::advance_queue_head delay"
        );

        // If the expected frame is ahead of the input (frame delay decreased), reject the input
        if expected_frame > input_frame {
            return Frame::NULL;
        }

        // Fill any gap between expected_frame and input_frame by replicating the previous input.
        // This handles the initial delay setup when frame_delay > 0.
        while expected_frame < input_frame {
            let input_to_replicate = match self.inputs.get(previous_position) {
                Some(input) => *input,
                None => {
                    report_violation!(
                        ViolationSeverity::Critical,
                        ViolationKind::InputQueue,
                        "Invalid previous_position {} in gap fill loop",
                        previous_position
                    );
                    return Frame::NULL;
                },
            };
            if !self.add_input_by_frame(input_to_replicate, expected_frame, reclaim_before) {
                return Frame::NULL;
            }
            expected_frame =
                safe_frame_add!(expected_frame, 1, "InputQueue::advance_queue_head gap fill");
        }

        // After filling gaps, verify the frame is sequential
        let previous_position = match self.head {
            0 => self.queue_length - 1,
            _ => self.head - 1,
        };
        if input_frame != 0 {
            match self.inputs.get(previous_position) {
                Some(prev_input) => {
                    let expected = safe_frame_add!(
                        prev_input.frame,
                        1,
                        "InputQueue::advance_queue_head verify"
                    );
                    if input_frame != expected {
                        // Unreachable by construction: the gap-fill loop above
                        // inserts every frame up to `input_frame`, and each
                        // insert is sequential. Retained as fail-closed defense.
                        report_violation!(
                            ViolationSeverity::Error,
                            ViolationKind::InputQueue,
                            "Frame sequencing broken after gap fill: input_frame={}, prev_frame={}",
                            input_frame,
                            prev_input.frame
                        );
                        return Frame::NULL;
                    }
                },
                None => {
                    // Unreachable by construction: `inputs` is a fixed-length
                    // ring and `previous_position` is always inside it. Retained
                    // as fail-closed defense.
                    report_violation!(
                        ViolationSeverity::Critical,
                        ViolationKind::InputQueue,
                        "Invalid previous_position {} after gap fill",
                        previous_position
                    );
                    return Frame::NULL;
                },
            }
        }
        input_frame
    }
}

impl<T: Config> InvariantChecker for InputQueue<T> {
    /// Checks the invariants of the InputQueue.
    ///
    /// # Invariants
    ///
    /// 1. `length` must not exceed `queue_length`
    /// 2. `head` and `tail` must be valid indices (< queue_length)
    /// 3. `length` must be consistent with head/tail positions (accounting for full queue)
    /// 4. If `length > 0`, the frames in the queue should be consecutive
    /// 5. `frame_delay` must be within reasonable bounds
    /// 6. `first_incorrect_frame` should be NULL_FRAME or >= 0
    fn check_invariants(&self) -> Result<(), InvariantViolation> {
        // Invariant 1: length <= queue_length
        if self.length > self.queue_length {
            return Err(
                InvariantViolation::new("InputQueue", "length exceeds queue_length")
                    .with_bounds_violation("length", self.length, 0, self.queue_length),
            );
        }

        // Invariant 2: head and tail are valid indices
        if self.head >= self.queue_length {
            return Err(
                InvariantViolation::new("InputQueue", "head index out of bounds")
                    .with_bounds_violation("head", self.head, 0, self.queue_length - 1),
            );
        }

        if self.tail >= self.queue_length {
            return Err(
                InvariantViolation::new("InputQueue", "tail index out of bounds")
                    .with_bounds_violation("tail", self.tail, 0, self.queue_length - 1),
            );
        }

        // Invariant 3: length is consistent with head/tail positions
        // Note: In a circular buffer, when head == tail, the queue can be either empty (length=0)
        // or full (length=queue_length). We cannot distinguish these from head/tail alone.
        // The stored `length` field is the source of truth.
        //
        // We verify: if head != tail, length must match the circular distance.
        // If head == tail, length must be either 0 or queue_length.
        if self.head == self.tail {
            // When head == tail, queue is either empty or full
            if self.length != 0 && self.length != self.queue_length {
                return Err(InvariantViolation::new(
                    "InputQueue",
                    "when head==tail, length must be 0 (empty) or queue_length (full)",
                )
                .with_details(format!(
                    "length={}, queue_length={}, head={}, tail={}",
                    self.length, self.queue_length, self.head, self.tail
                )));
            }
        } else {
            // When head != tail, we can calculate the expected length
            let calculated_length = if self.head > self.tail {
                self.head - self.tail
            } else {
                self.queue_length - self.tail + self.head
            };

            if self.length != calculated_length {
                return Err(InvariantViolation::new(
                    "InputQueue",
                    "length does not match head/tail positions",
                )
                .with_details(format!(
                    "length={}, calculated={}, head={}, tail={}",
                    self.length, calculated_length, self.head, self.tail
                )));
            }
        }

        // Invariant 4: inputs vector has correct size
        if self.inputs.len() != self.queue_length {
            return Err(
                InvariantViolation::new("InputQueue", "inputs vector has incorrect size")
                    .with_bounds_violation(
                        "size",
                        self.inputs.len(),
                        self.queue_length,
                        self.queue_length,
                    ),
            );
        }

        // Invariant 5: frame_delay is reasonable (less than 256 frames)
        if self.frame_delay > 255 {
            return Err(InvariantViolation::new(
                "InputQueue",
                "frame_delay exceeds reasonable bounds",
            )
            .with_bounds_violation("frame_delay", self.frame_delay, 0, 255));
        }

        // Invariant 6: first_incorrect_frame is either NULL or a valid frame
        if !self.first_incorrect_frame.is_null() && self.first_incorrect_frame.as_i32() < 0 {
            return Err(
                InvariantViolation::new("InputQueue", "first_incorrect_frame is invalid")
                    .with_field_value("first_incorrect_frame", self.first_incorrect_frame),
            );
        }

        // Invariant 7: last_requested_frame is either NULL or a valid frame
        if !self.last_requested_frame.is_null() && self.last_requested_frame.as_i32() < 0 {
            return Err(
                InvariantViolation::new("InputQueue", "last_requested_frame is invalid")
                    .with_field_value("last_requested_frame", self.last_requested_frame),
            );
        }

        // Invariant 8: last_added_frame is either NULL or a valid frame
        if !self.last_added_frame.is_null() && self.last_added_frame.as_i32() < 0 {
            return Err(
                InvariantViolation::new("InputQueue", "last_added_frame is invalid")
                    .with_field_value("last_added_frame", self.last_added_frame),
            );
        }

        Ok(())
    }
}
