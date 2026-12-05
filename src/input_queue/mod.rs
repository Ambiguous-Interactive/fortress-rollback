//! Input queue management for rollback networking.
//!
//! This module provides [`InputQueue`] for managing player inputs in a circular buffer,
//! along with prediction strategies for handling missing inputs during rollback.
//!
//! # Prediction Strategies
//!
//! Prediction strategies determine what input to use when a player's confirmed input
//! hasn't arrived yet. The following strategies are available:
//!
//! - [`PredictionStrategy`] - Trait for custom prediction strategies
//! - [`RepeatLastConfirmed`] - Default strategy (repeats last confirmed input)
//! - [`BlankPrediction`] - Strategy that returns default input

mod prediction;

pub use prediction::{BlankPrediction, PredictionStrategy, RepeatLastConfirmed};

use crate::frame_info::PlayerInput;
use crate::proof_vec::ProofVec;
use crate::telemetry::{InvariantChecker, InvariantViolation, ViolationKind, ViolationSeverity};
use crate::{report_violation, safe_frame_add, safe_frame_sub};
use crate::{
    Config, FortressError, Frame, IndexOutOfBounds, InputStatus, InternalErrorKind,
    InvalidRequestKind,
};
use std::cmp;

/// The length of the input queue. This describes the number of inputs Fortress Rollback can hold at the same time per player.
///
/// For Kani verification, we use a smaller queue (7 elements) to keep verification tractable.
/// This is sufficient to prove the invariants hold for the circular buffer logic.
///
/// Why 7 (not 8): this constant also caps the Kani-only
/// `InlineVec` (defined under `#[cfg(kani)]` in `crate::proof_vec`) that backs the
/// queue under verification. CBMC
/// unwinds the `CAP`-element loops that initialize, and (for non-`Copy` elements
/// such as `SavedStates`' cells) drop, a `[Option<T>; CAP]`; their unwinding
/// assertion needs an unwind bound of `CAP + 1`. A proof carrying no explicit
/// `#[kani::unwind]` runs at CI's `--default-unwind 8`, so `CAP <= 7` keeps those
/// loops tractable. (Proofs whose explicit unwind is lower instead
/// `core::mem::forget` the layer to skip the drop entirely.) The circular-buffer
/// invariants are length-independent for any value `>= 2`, so 7 proves exactly
/// what 8 would.
///
/// # Note
///
/// This constant is re-exported in [`__internal`](crate::__internal) for testing and fuzzing.
/// It is not part of the stable public API.
///
/// # Formal Specification Alignment
/// - **TLA+**: `QUEUE_LENGTH` in `specs/tla/InputQueue.tla` (set to 3 for model checking)
/// - **Z3**: `INPUT_QUEUE_LENGTH` in `tests/test_z3_verification.rs` (128)
/// - **Kani**: Uses 7 for tractable verification, production uses 128
/// - **formal-spec.md**: INV-4 (queue length bounds), INV-5 (index validity)
#[cfg(kani)]
pub const INPUT_QUEUE_LENGTH: usize = 7;

/// The length of the input queue. This describes the number of inputs Fortress Rollback can hold at the same time per player.
/// At 60fps, 128 frames = ~2.1 seconds of input history.
///
/// # Note
///
/// This constant is re-exported in [`__internal`](crate::__internal) for testing and fuzzing.
/// It is not part of the stable public API.
///
/// # Formal Specification Alignment
/// - **TLA+**: `QUEUE_LENGTH` in `specs/tla/InputQueue.tla` (set to 3 for model checking)
/// - **Z3**: `INPUT_QUEUE_LENGTH` in `tests/test_z3_verification.rs` (128)
/// - **formal-spec.md**: INV-4 requires `0 ≤ q.length ≤ INPUT_QUEUE_LENGTH`
#[cfg(not(kani))]
pub const INPUT_QUEUE_LENGTH: usize = 128;

/// The maximum allowed frame delay. Must be less than [`INPUT_QUEUE_LENGTH`] to ensure
/// the circular buffer doesn't overflow when advancing the queue head.
///
/// This constraint was discovered through Kani formal verification of the `add_input` function.
///
/// # Note
///
/// This constant is re-exported in [`__internal`](crate::__internal) for testing and fuzzing.
/// It is not part of the stable public API.
///
/// # Formal Specification Alignment
/// - **Kani**: `kani_add_input_no_overflow` proof verifies this constraint
/// - **Z3**: `z3_proof_frame_delay_prevents_overflow` in `tests/test_z3_verification.rs`
/// - **formal-spec.md**: Ensures SAFE-1 (no buffer overflow) holds
///
/// Note: This constant is primarily used for testing. Production code uses
/// the configurable `max_frame_delay()` method on `InputQueueConfig` or `InputQueue`.
#[allow(dead_code)]
pub const MAX_FRAME_DELAY: usize = INPUT_QUEUE_LENGTH - 1;

fn circular_index_add(index: usize, offset: usize, modulus: usize) -> Option<usize> {
    if modulus == 0 || index >= modulus {
        return None;
    }

    let offset = offset % modulus;
    let distance_to_wrap = modulus - index;
    Some(if offset >= distance_to_wrap {
        offset - distance_to_wrap
    } else {
        index + offset
    })
}

fn frame_distance_usize(from: Frame, to: Frame) -> Option<usize> {
    usize::try_from(from.distance_to(to)?).ok()
}

/// The exact contiguous interval of confirmed inputs still queryable from an
/// [`InputQueue`]. Both endpoints are inclusive.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct RetainedInputRange {
    pub(crate) first: Frame,
    pub(crate) last: Frame,
}

/// A checked retained-history or backfill operation could not be applied.
///
/// Kept internal because the coordinated-drop session layer translates these
/// storage failures into its public operation failure vocabulary.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum RetainedHistoryError {
    InvalidFrame {
        frame: Frame,
    },
    TooManyInputs {
        count: usize,
        maximum: usize,
    },
    NonSequential {
        expected: Frame,
        actual: Frame,
    },
    MissingRetainedInput {
        frame: Frame,
    },
    ConflictingOverlap {
        frame: Frame,
    },
    GapBeforeBackfill {
        expected: Frame,
        actual: Frame,
    },
    Frozen,
    CapacityExhausted {
        oldest: Frame,
        reclaim_before: Frame,
    },
    Invariant,
}

/// `InputQueue` handles inputs for a single player and saves them in a circular array.
/// Valid inputs are between `head` and `tail`.
///
/// This is the core circular buffer for managing player inputs in rollback networking.
/// It handles:
/// - Input storage with configurable queue length
/// - Frame delay support
/// - Input prediction when actual inputs haven't arrived
/// - Tracking of incorrect predictions for rollback
///
/// # Note
///
/// This type is re-exported in [`__internal`](crate::__internal) for testing and fuzzing.
/// It is not part of the stable public API.
///
/// # Formal Specification
///
/// - **TLA+**: `specs/tla/InputQueue.tla`
/// - **Kani**: `kani_input_queue_proofs` module (invariant verification)
/// - **Z3**: `tests/test_z3_verification.rs` (circular buffer arithmetic)
#[derive(Debug, Clone)]
pub struct InputQueue<T>
where
    T: Config,
{
    /// The head of the queue. The newest `PlayerInput` is saved here
    head: usize,
    /// The tail of the queue. The oldest `PlayerInput` still valid is saved here.
    tail: usize,
    /// The current length of the queue.
    length: usize,
    /// Denotes if we still are in the first frame, an edge case to be considered by some methods.
    first_frame: bool,

    /// The last frame added by the user
    last_added_frame: Frame,
    /// The first frame in the queue that is known to be an incorrect prediction
    first_incorrect_frame: Frame,
    /// The last frame that has been requested. We make sure to never delete anything after this, as we would throw away important data.
    last_requested_frame: Frame,

    /// The delay in frames by which inputs are sent back to the user. This can be set during initialization.
    frame_delay: usize,

    /// The player index this queue is for (used for prediction strategy)
    player_index: usize,

    /// The length of the input queue (circular buffer).
    /// This is configurable at construction time. Default is INPUT_QUEUE_LENGTH (128).
    queue_length: usize,

    /// Monotonic observation bit for the stable sometimes-state registry:
    /// retained ring occupancy has reached exactly `queue_length - 1`.
    /// Observation only; it never participates in queue behavior.
    within_one_slot_of_capacity_seen: bool,

    /// Our cyclic input queue
    inputs: ProofVec<PlayerInput<T::Input>>,
    /// A pre-allocated prediction we are going to use to return predictions from.
    prediction: PlayerInput<T::Input>,

    /// The last confirmed input for this player. This is deterministic across all peers
    /// because confirmed inputs are synchronized via the network protocol.
    /// Used as the basis for predictions to ensure determinism.
    last_confirmed_input: Option<T::Input>,

    /// One confirmed input at the global rollback-window floor displaced by a
    /// full recovery batch. The bounded side slot keeps that floor queryable
    /// for cross-player rollback while the ring holds the arriving batch.
    reclaimed_floor_input: Option<PlayerInput<T::Input>>,

    /// Whether this queue is frozen. A frozen queue silently ignores
    /// [`Self::add_input`] calls, leaving the most recently added input as the
    /// final confirmed value forever. Used by the session layer to support
    /// graceful peer drop: when a remote peer disconnects with the
    /// `ContinueWithout` policy, the dropped peer's queue is frozen so
    /// remaining peers can keep simulating using the dropped peer's last
    /// confirmed input.
    frozen: bool,
}

impl<T: Config> InputQueue<T> {
    /// Creates a new input queue with the default queue length (INPUT_QUEUE_LENGTH).
    ///
    /// Note: This function exists for backward compatibility and testing.
    /// The main construction path uses `with_queue_length` via `SyncLayer::with_queue_length`.
    ///
    /// # Returns
    /// Returns `None` if the default queue length is invalid (should never happen).
    #[allow(dead_code)]
    #[must_use]
    pub fn new(player_index: usize) -> Option<Self> {
        Self::with_queue_length(player_index, INPUT_QUEUE_LENGTH)
    }

    /// Creates a new input queue with a custom queue length.
    ///
    /// # Arguments
    /// * `player_index` - The index of the player this queue is for
    /// * `queue_length` - The size of the circular buffer. Must be at least 2.
    ///
    /// # Returns
    /// Returns `None` if `queue_length < 2` or the requested buffer cannot be reserved.
    #[must_use]
    pub fn with_queue_length(player_index: usize, queue_length: usize) -> Option<Self> {
        match Self::try_with_queue_length(player_index, queue_length) {
            Ok(queue) => Some(queue),
            Err(error) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InputQueue,
                    "Failed to create input queue for player {}: {}",
                    player_index,
                    error
                );
                None
            },
        }
    }

    pub(crate) fn try_with_queue_length(
        player_index: usize,
        queue_length: usize,
    ) -> Result<Self, FortressError> {
        // Return the structured error WITHOUT logging: this fallible constructor
        // is wrapped by the infallible `with_queue_length`, which reports the
        // violation. Logging here too would emit duplicate telemetry for the
        // same invalid input. (Matches `SavedStates::try_new`,
        // `TimeSync::try_with_config`, and `SyncLayer::try_with_queue_length`,
        // which all stay silent and let their wrapper report.)
        if queue_length < 2 {
            return Err(InvalidRequestKind::QueueLengthTooSmall {
                length: queue_length,
            }
            .into());
        }

        let mut inputs = crate::error::try_with_capacity(queue_length, "input_queue.inputs")?;
        for _ in 0..queue_length {
            inputs.push(PlayerInput::blank_input(Frame::NULL));
        }

        Ok(Self {
            head: 0,
            tail: 0,
            length: 0,
            frame_delay: 0,
            first_frame: true,
            last_added_frame: Frame::NULL,
            first_incorrect_frame: Frame::NULL,
            last_requested_frame: Frame::NULL,
            prediction: PlayerInput::blank_input(Frame::NULL),
            inputs,
            player_index,
            queue_length,
            within_one_slot_of_capacity_seen: false,
            last_confirmed_input: None,
            reclaimed_floor_input: None,
            frozen: false,
        })
    }

    /// Returns the queue length (size of the circular buffer).
    pub fn queue_length(&self) -> usize {
        self.queue_length
    }

    /// Returns whether retained ring occupancy has ever reached one slot below
    /// this queue's fixed capacity.
    pub(crate) fn within_one_slot_of_capacity_seen(&self) -> bool {
        self.within_one_slot_of_capacity_seen
    }

    /// Returns the maximum allowed frame delay for this queue.
    /// This is always `queue_length - 1`.
    pub fn max_frame_delay(&self) -> usize {
        self.queue_length.saturating_sub(1)
    }

    /// Returns the first frame in the queue that is known to be an incorrect prediction.
    pub fn first_incorrect_frame(&self) -> Frame {
        self.first_incorrect_frame
    }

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

    fn retained_confirmed_input(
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

    /// Checks that `cut` names an input retained by a live queue and can
    /// therefore be used by a later transactional freeze.
    pub(crate) fn validate_freeze_at_cut(&self, cut: Frame) -> Result<(), RetainedHistoryError> {
        if !cut.is_valid() {
            return Err(RetainedHistoryError::InvalidFrame { frame: cut });
        }
        if self.frozen {
            return Err(RetainedHistoryError::Frozen);
        }
        self.retained_confirmed_input(cut)
            .map(|_input| ())
            .map_err(|_error| RetainedHistoryError::MissingRetainedInput { frame: cut })
    }

    /// Applies a freeze whose cut was successfully checked by
    /// [`Self::validate_freeze_at_cut`] without introducing a second fallible
    /// phase.
    pub(crate) fn freeze_at_prevalidated_cut(&mut self, cut: Frame) {
        let Ok(()) = self.validate_freeze_at_cut(cut) else {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::InputQueue,
                "freeze_at_prevalidated_cut called with invalid cut {}",
                cut
            );
            return;
        };
        let Ok(input) = self.retained_confirmed_input(cut) else {
            // Unreachable by construction: `validate_freeze_at_cut` succeeded at
            // the top of this call and nothing mutates the queue in between.
            // Retained as fail-closed defense.
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::InputQueue,
                "prevalidated freeze cut {} was no longer retained",
                cut
            );
            return;
        };
        self.last_confirmed_input = Some(input.input);
        self.frozen = true;
    }

    /// Discards confirmed frames **before** the given `frame` from the queue.
    /// All confirmed frames are guaranteed to be synchronized between players,
    /// so there is no need to save the inputs anymore.
    ///
    /// Note: After calling `discard_confirmed_frames(5)`, frames 0-4 are discarded
    /// and frame 5 becomes the new tail (oldest frame in queue).
    pub fn discard_confirmed_frames(&mut self, mut frame: Frame) {
        // An EMPTY queue holds nothing to discard — return quietly (chunk-N5
        // noise downgrade, S34 residual 5). A hot-join reactivated queue
        // (`reset_to_frame`: blanked ring, `length == 0`) is legitimately
        // empty while the session's confirmed frame still trails the slot's
        // first post-reactivation input, and every survivor advance in that
        // window used to land in the offset arm below with an Error-severity
        // "Discard offset N exceeds queue length 0" violation. Neither arm
        // below is meaningful on an empty ring: the `frame >=
        // last_added_frame` arm would fabricate `length = 1` out of a
        // blanked slot, and the offset arm's `checked_sub(length == 0)`
        // failure was the reported noise. Skipping is vacuously correct in
        // every shape (there are no confirmed entries to drop).
        if self.length == 0 {
            #[cfg(not(kani))] // Kani: tracing macros explode CBMC state space.
            tracing::trace!(
                "discard_confirmed_frames({}): the queue is empty; nothing to discard",
                frame
            );
            return;
        }

        // we only drop frames until the last frame that was requested, otherwise we might delete data still needed
        if !self.last_requested_frame.is_null() {
            frame = cmp::min(frame, self.last_requested_frame);
        }
        if self
            .reclaimed_floor_input
            .is_some_and(|input| input.frame < frame)
        {
            self.reclaimed_floor_input = None;
        }

        // move the tail to "delete inputs", wrap around if necessary
        if frame >= self.last_added_frame {
            // delete all but most recent - set tail to the position of the most recent input
            // The most recent input is at (head - 1), so tail should point there
            // This maintains the circular buffer invariant: length = (head - tail) mod queue_length
            self.tail = if self.head == 0 {
                self.queue_length - 1
            } else {
                self.head - 1
            };
            self.length = 1;
        } else if let Some(tail_input) = self.inputs.get(self.tail) {
            if frame <= tail_input.frame {
                // The target frame is at or before the current tail - nothing to delete
                // (frames before tail don't exist in the queue)
            } else {
                // Discard frames from tail up to (but not including) 'frame'
                // After this, 'frame' becomes the new tail
                let tail_frame = tail_input.frame;
                let Some(offset) = frame_distance_usize(tail_frame, frame) else {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::InputQueue,
                        "Discard frame distance from {} to {} overflowed",
                        tail_frame,
                        frame
                    );
                    return;
                };
                let Some(new_length) = self.length.checked_sub(offset) else {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::InputQueue,
                        "Discard offset {} exceeds queue length {}",
                        offset,
                        self.length
                    );
                    return;
                };
                let Some(new_tail) = circular_index_add(self.tail, offset, self.queue_length)
                else {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::InputQueue,
                        "Failed to advance tail {} by {} within queue length {}",
                        self.tail,
                        offset,
                        self.queue_length
                    );
                    return;
                };
                self.tail = new_tail;
                self.length = new_length;
            }
        }
    }

    /// Returns the game input of a single player for a given frame.
    /// If that input does not exist, returns a prediction instead.
    ///
    /// # Determinism
    ///
    /// When predicting, this method uses `RepeatLastConfirmed` strategy, which returns
    /// the last confirmed input for this player (or default if none confirmed yet).
    ///
    /// This is deterministic because:
    /// - `last_confirmed_input` is only updated when confirmed inputs arrive
    /// - Confirmed inputs are synchronized across all peers via the network protocol
    /// - Therefore all peers have the same `last_confirmed_input` for any given player
    ///
    /// This is DIFFERENT from the original GGPO approach of using "last added" input,
    /// which depended on local timing and caused desyncs.
    ///
    /// # Returns
    /// Returns `None` if called when a prediction error exists or if the requested frame
    /// is before the oldest frame in the queue. In normal operation, this should not happen.
    pub fn input(&mut self, requested_frame: Frame) -> Option<(T::Input, InputStatus)> {
        // No one should ever try to grab any input when we have a prediction error.
        // Doing so means that we're just going further down the wrong path.
        if !self.first_incorrect_frame.is_null() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InputQueue,
                "Attempted to get input while prediction error exists (first_incorrect_frame={})",
                self.first_incorrect_frame
            );
            return None;
        }

        // Remember the last requested frame number for later. We'll need this in add_input() to drop out of prediction mode.
        self.last_requested_frame = requested_frame;

        if let Some(input) = self.reclaimed_floor_input {
            if input.frame == requested_frame {
                return Some((input.input, InputStatus::Confirmed));
            }
        }

        // Verify that we request a frame that still exists
        let tail_input = self.inputs.get(self.tail)?;
        if requested_frame < tail_input.frame {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InputQueue,
                "Requested frame {} is before oldest frame {} in queue",
                requested_frame,
                tail_input.frame
            );
            return None;
        }

        // We currently don't have a prediction frame
        if self.prediction.frame.as_i32() < 0 {
            //  If the frame requested is in our range, fetch it out of the queue and return it.
            let Some(mut offset) = frame_distance_usize(tail_input.frame, requested_frame) else {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InputQueue,
                    "Requested frame distance from {} to {} overflowed",
                    tail_input.frame,
                    requested_frame
                );
                return None;
            };

            if offset < self.length {
                let Some(index) = circular_index_add(self.tail, offset, self.queue_length) else {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::InputQueue,
                        "Failed to map requested-frame offset {} from tail {} within queue length {}",
                        offset,
                        self.tail,
                        self.queue_length
                    );
                    return None;
                };
                offset = index;
                // Verify circular buffer indexing correctness
                let input_at_offset = self.inputs.get(offset)?;
                if input_at_offset.frame != requested_frame {
                    report_violation!(
                        ViolationSeverity::Critical,
                        ViolationKind::InputQueue,
                        "Circular buffer index mismatch: expected frame {}, got frame {} at offset {}",
                        requested_frame,
                        input_at_offset.frame,
                        offset
                    );
                    return None;
                }
                return Some((input_at_offset.input, InputStatus::Confirmed));
            }

            // The requested frame isn't in the queue. This means we need to return a prediction frame.
            // Use RepeatLastConfirmed strategy with the synchronized last_confirmed_input.
            // This is deterministic because last_confirmed_input is only updated when
            // confirmed inputs arrive, which are synchronized across all peers.
            let predicted_input = RepeatLastConfirmed.predict(
                requested_frame,
                self.last_confirmed_input,
                self.player_index,
            );
            // A prediction episode always begins at the queue's FIRST MISSING
            // frame: `last_added_frame + 1`, or frame 0 on a queue that has
            // never accepted an input (`advance_queue_head` gap-fills a virgin
            // queue from frame 0, so frame 0 is always its first physical add).
            // Inputs are added strictly sequentially, so this keeps
            // `prediction.frame` equal to the next arrival's frame for the
            // whole episode: every arrival is compared against the episode's
            // frozen value in `add_input_by_frame`, and no arrival can land
            // below `prediction.frame`. Entering at `requested_frame` instead
            // would let a rollback re-simulation that starts above this queue's
            // missing window (ordinary N>=3 cross-endpoint jitter) skip the
            // misprediction comparison for every frame in
            // `[last_added_frame + 1, requested_frame)`, permanently swallowing
            // rollback for that window (finding F17). Mirrors `AddRemoteInput`
            // in `specs/tla/InputQueue.tla`, which compares every sequential
            // arrival unconditionally. Only the episode's frame bookkeeping
            // starts at the first missing frame; the returned VALUE covers any
            // requested frame at or beyond it.
            // The single expression covers the virgin case: `Frame::NULL` is
            // -1, so `last_added_frame + 1` evaluates to frame 0 — the first
            // frame a virgin queue physically adds — without overflow.
            let entry_frame = safe_frame_add!(
                self.last_added_frame,
                1,
                "InputQueue::input prediction entry"
            );
            self.prediction = PlayerInput {
                frame: entry_frame,
                input: predicted_input,
            };
        }

        // We must be predicting, so we return the prediction frame contents.
        if self.prediction.frame.is_null() {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::InputQueue,
                "Prediction frame is null when it should be set"
            );
            return None;
        }
        let prediction_to_return = self.prediction; // PlayerInput has copy semantics
        Some((prediction_to_return.input, InputStatus::Predicted))
    }

    /// Freezes this input queue. After this call, [`Self::add_input`] becomes a
    /// no-op (silently dropping subsequent inputs without advancing the queue),
    /// and the most recently added input remains the queue's permanent
    /// confirmed value.
    ///
    /// Used by the session layer to support graceful peer drop. The
    /// `Disconnected` status reported to game code for a frozen player is
    /// produced by the `connect_status.disconnected` flag at the
    /// [`crate::sync_layer::SyncLayer`] level, not by this queue. This method
    /// only stops further mutations to the queue so remaining peers can keep
    /// reading the last confirmed value deterministically.
    pub fn freeze(&mut self) {
        self.frozen = true;
    }

    /// Freezes this input queue at a specific **agreed freeze frame**, rolling
    /// the queue's `last_confirmed_input` back to the value confirmed at
    /// `freeze_frame` before freezing.
    ///
    /// # Why this exists (graceful peer drop under packet loss)
    ///
    /// When a peer drops in an N≥3 full-mesh session using
    /// `DisconnectBehavior::ContinueWithout`, every survivor freezes the dropped
    /// slot so it repeats the dropped peer's last good input forever. Without
    /// coordination, each survivor would repeat *its own* last received input —
    /// but under packet loss survivors may have received the dropped peer's
    /// inputs through **different** frames (per-link delivery; a now-terminal
    /// endpoint never re-supplies them). One survivor freezing at frame 10's
    /// value while another freezes at frame 8's value yields divergent confirmed
    /// history — a silent desync.
    ///
    /// The session layer computes a single **agreed freeze frame** `F` as the
    /// global minimum across all peers of each peer's received frame for the
    /// dropped slot (see `update_player_disconnects` /
    /// `remote_disconnect_snapshot` in `p2p_session.rs`). Because `F` is a global
    /// min, every survivor has a confirmed input *at* `F` (each received at least
    /// through `F`), and that value is identical across survivors. Rolling
    /// `last_confirmed_input` back to the value at `F` therefore makes every
    /// survivor repeat the **same** deterministic value. The existing
    /// `disconnect_frame` rollback then re-simulates any survivor's extra frames
    /// (`F+1..received`) using that agreed value, converging confirmed history.
    ///
    /// # Behavior
    ///
    /// While the queue is **not yet frozen**:
    /// - If `freeze_frame` is [`Frame::NULL`], there is no agreed freeze frame to
    ///   roll back to — the expected case for a reserved hot-join slot frozen
    ///   from frame 0 (no confirmed inputs yet) or a peer dropped before any
    ///   confirmed input. Leave `last_confirmed_input` **unchanged** and freeze
    ///   **silently**: this is a normal "no agreed frame" signal, *not* a
    ///   violation (mirroring [`Self::set_frozen_value_at`]'s NULL no-op).
    /// - If `freeze_frame` is non-NULL and a confirmed input exists at that frame
    ///   in the ring buffer (via [`Self::confirmed_input`]), set
    ///   `last_confirmed_input` to that input's value, then freeze.
    /// - If `freeze_frame` is non-NULL but no confirmed input exists at that frame
    ///   (e.g. evicted from the ring buffer, or never received), leave
    ///   `last_confirmed_input` **unchanged** (fail-safe), report a
    ///   [`ViolationSeverity::Warning`] violation describing the miss, and still
    ///   freeze. This never panics.
    ///
    /// If the queue is already frozen, this is a no-op (mirrors [`Self::freeze`]
    /// idempotence and avoids mutating an already-settled frozen value).
    pub(crate) fn freeze_at(&mut self, freeze_frame: Frame) {
        if self.frozen {
            return;
        }

        // Best-effort initial value-set, then freeze. The convergence guarantee
        // — rolling the frozen value DOWN to the global-min agreed frame `F` on
        // the direct-detection / re-adjust paths — is provided separately by
        // [`Self::set_frozen_value_at`], driven from
        // `P2PSession::disconnect_player_at_frames`. Here we seed an initial
        // value and flip the frozen flag.
        //
        // `Frame::NULL` is the expected "no agreed freeze frame" case (a reserved
        // hot-join slot frozen from frame 0; a drop before any confirmed input):
        // `roll_confirmed_input_to` is already a no-op for it and there is no
        // value to seed, so freeze silently — not a violation, mirroring
        // `set_frozen_value_at`. Only a *non-NULL* frame missing from the ring
        // (evicted or never received) is unexpected and warrants the `Warning`.
        if !freeze_frame.is_null() && !self.roll_confirmed_input_to(freeze_frame) {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InputQueue,
                "freeze_at: no confirmed input at agreed freeze frame {}; leaving last_confirmed_input unchanged",
                freeze_frame
            );
        }

        self.frozen = true;
    }

    /// Rolls an **already-frozen** queue's `last_confirmed_input` to the value
    /// confirmed at `frame`, if one exists. This is the non-idempotent
    /// counterpart to [`Self::freeze_at`]: where `freeze_at` only seeds a value
    /// while transitioning *into* the frozen state (and no-ops once frozen),
    /// this method intentionally *updates* a queue that is already frozen.
    ///
    /// # Why this exists (closing the under-loss desync on the direct paths)
    ///
    /// `freeze_at` rolls the frozen value to the agreed freeze frame `F` only on
    /// the gossip-propagation path, where the session supplies a global-min `F`.
    /// On the **direct-detection** paths (own-endpoint timeout, `remove_player`),
    /// the survivor that detected the drop freezes at its OWN locally-received
    /// frame, which under asymmetric packet loss can be HIGHER than the global
    /// min. The disconnect machinery later converges every survivor's
    /// `local_connect_status[handle].last_frame` DOWN to the same global-min `F`
    /// (`disconnect_player_at_frames` mins it on the re-adjust branch), but
    /// `freeze_at` is idempotent and would never lower the already-frozen value.
    ///
    /// This method is the chokepoint fix: whenever the disconnect machinery
    /// sets/lowers `status.last_frame` for a frozen handle, the session calls
    /// this with the new `last_frame`, re-rolling the frozen value to track `F`
    /// **down**. Because every survivor converges `status.last_frame` to the
    /// identical global min, and every survivor received the dropped peer's
    /// input at `F` (`F` is the min, hence `<=` each survivor's received frame),
    /// the re-rolled value is byte-identical across survivors — closing the
    /// desync.
    ///
    /// # Behavior (fail-safe)
    ///
    /// - If the queue is **not** frozen, this is a no-op (it never seeds a value
    ///   on a live queue; only the freeze transition may do that).
    /// - If `frame` is [`Frame::NULL`], this is a no-op (no agreed frame yet).
    /// - If the queue is frozen and a confirmed input exists at `frame`, sets
    ///   `last_confirmed_input` to that value.
    /// - If the queue is frozen, `frame` is non-NULL, but no confirmed input
    ///   exists at `frame` (evicted from the ring buffer, or never received),
    ///   the value is left **unchanged** (fail-safe) and a
    ///   [`ViolationSeverity::Warning`] is reported. This never panics.
    pub(crate) fn set_frozen_value_at(&mut self, frame: Frame) {
        if !self.frozen {
            return;
        }
        if frame.is_null() {
            return;
        }
        if !self.roll_confirmed_input_to(frame) {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InputQueue,
                "set_frozen_value_at: no confirmed input at agreed freeze frame {}; leaving last_confirmed_input at its last agreed value",
                frame
            );
        }
    }

    /// Sets `last_confirmed_input` to the value confirmed at `frame`, returning
    /// whether a confirmed input was found and applied.
    ///
    /// Shared lookup helper for [`Self::freeze_at`] and
    /// [`Self::set_frozen_value_at`]. Returns `false` (leaving
    /// `last_confirmed_input` unchanged) when `frame` is [`Frame::NULL`] or when
    /// no confirmed input exists at `frame` (evicted or never received). Never
    /// panics. The caller decides whether and how to report a violation, since
    /// the two callers want different wording.
    fn roll_confirmed_input_to(&mut self, frame: Frame) -> bool {
        if frame.is_null() {
            return false;
        }
        match self.confirmed_input(frame) {
            Ok(input) => {
                self.last_confirmed_input = Some(input.input);
                true
            },
            Err(_) => false,
        }
    }

    /// Returns whether this queue has been frozen via [`Self::freeze`].
    #[must_use]
    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    /// Re-freezes a queue that was reopened by [`Self::reset_to_frame`],
    /// restoring `value` (the caller-captured **pre-reopen**
    /// `last_confirmed_input`) as the frozen value.
    ///
    /// This is the **abort-path inverse** of `reset_to_frame` for the N-peer
    /// hot-join survivor: on a coordinator `JoinAborted`, a survivor that
    /// already reopened the dropped slot at the activation frame `F` must
    /// return it to the reserved/frozen state, repeating the identical agreed
    /// value every survivor shares. The value must be captured by the caller
    /// **before** the reopen: `reset_to_frame` itself preserves
    /// `last_confirmed_input`, but any real joiner input confirmed by the
    /// reopened queue before the abort arrives overwrites it (`add_input`
    /// tracks the latest confirmed input) — restoring whatever the queue
    /// currently holds could therefore leak the aborted attempt's input into
    /// the frozen stream, diverging from survivors that never received it.
    /// The session separately restores the pre-reopen connection status.
    ///
    /// [`Self::freeze_at`] cannot be used for this: a frame-targeted re-freeze
    /// would look up `confirmed_input` in the ring buffer that
    /// `reset_to_frame` blanked (or that now holds the aborted attempt's
    /// frames `>= F`), fail, and report a spurious violation for what is a
    /// deliberate, specified restore. Any post-reopen ring contents become
    /// unreachable (a frozen disconnected slot is served from
    /// `last_confirmed_input` past its connection status `last_frame`, and a
    /// future re-serve repositions the queue through `reset_to_frame` again,
    /// which re-blanks the ring). Idempotent given the same `value`.
    #[cfg(feature = "hot-join")]
    pub(crate) fn refreeze_with_value(&mut self, value: Option<T::Input>) {
        self.last_confirmed_input = value;
        self.frozen = true;
    }

    /// Unfreezes this queue, re-enabling [`Self::add_input`].
    ///
    /// This is the counterpart to [`Self::freeze`]. It is used when a slot that
    /// was gracefully dropped (and therefore frozen, repeating its last
    /// confirmed input forever) is reactivated by a hot-joining peer: the slot
    /// must stop auto-confirming the frozen value and resume accepting that
    /// peer's real inputs.
    ///
    /// Unfreezing alone does **not** reposition the queue. Because the queue's
    /// `last_added_frame` is still whatever it was when the slot froze, the very
    /// next [`Self::add_input`] would have to be the immediately sequential
    /// frame. Callers reactivating a slot at a non-zero activation frame should
    /// therefore follow this with [`Self::reset_to_frame`], which both unfreezes
    /// and repositions the queue to accept inputs from the activation frame
    /// onward.
    // dead_code: consumed by chunk 5's session orchestration (host reactivation
    // of a reserved/dropped slot). Only the input-queue primitive lands here.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub fn unfreeze(&mut self) {
        self.frozen = false;
    }

    /// Repositions the queue so that its **next accepted input is for game frame
    /// `frame`**, exactly as if the queue had just finished confirming every
    /// frame before `frame`.
    ///
    /// This is the core hot-join primitive. It is used in two places:
    /// - On a **host** reactivating a frozen/reserved slot, where
    ///   `last_confirmed_input` holds the frozen value (the deterministic
    ///   prediction base for frames `>= frame` until the joiner's real inputs
    ///   arrive).
    /// - On a **fresh joiner** layer fast-forwarded to a snapshot's activation
    ///   frame, where `last_confirmed_input` is `None` (the queue has never seen
    ///   an input).
    ///
    /// In both cases `last_confirmed_input` is **preserved** — it is the value
    /// [`Self::input`] predicts with, and clearing it would change the
    /// deterministic prediction seen by other peers.
    ///
    /// # Postconditions (on success, i.e. `frame` is non-negative)
    /// - [`Self::is_frozen`] returns `false`.
    /// - The next [`Self::add_input`] whose effective frame (`frame +
    ///   frame_delay`) equals `frame + frame_delay` is accepted (returns a real
    ///   frame, not [`Frame::NULL`]); concretely, with the queue's current
    ///   `frame_delay`, `add_input(input @ frame)` is accepted and subsequent
    ///   sequential inputs (`frame + 1`, `frame + 2`, …) are accepted too.
    /// - Until a real input for `frame` arrives, [`Self::input`] for `frame` (or
    ///   any later frame) returns a prediction built from the preserved
    ///   `last_confirmed_input` via [`RepeatLastConfirmed`].
    /// - The circular buffer is realigned so that [`Self::confirmed_input`] —
    ///   which indexes absolutely as `inputs[f % queue_length]` — keeps working
    ///   after the reset: once `add_input(input @ frame)` is accepted,
    ///   `confirmed_input(frame + frame_delay)` returns that input.
    ///
    /// # Pre-activation `confirmed_input` surface
    /// After a reset to `F`, the only confirmed slot that exists before the first
    /// real input is the phantom predecessor: `confirmed_input(last_added_frame)`
    /// (i.e. `F + frame_delay - 1`, the frame just before the first accepted
    /// input) returns the preserved `last_confirmed_input` (the frozen value on a
    /// reactivated host queue, or `T::Input::default()` if none was preserved) —
    /// semantically correct for that pre-activation frame. [`Self::confirmed_input`]
    /// for any frame *below* that returns
    /// [`InvalidRequestKind::NoConfirmedInput`](crate::error::InvalidRequestKind::NoConfirmedInput).
    /// Callers (the chunk-5 session orchestration) must therefore never request a
    /// reactivated slot's `confirmed_input` for frames below its activation frame
    /// minus one.
    ///
    /// For `frame == 0` with `frame_delay == 0` this reproduces fresh-queue
    /// behavior: `last_added_frame` becomes [`Frame::NULL`] and `first_frame`
    /// becomes `true`, so the first-input path of [`Self::add_input`] is taken.
    ///
    /// # No-op on invalid input
    /// `frame` must be non-negative. On a negative or [`Frame::NULL`] frame this
    /// reports a violation and leaves the queue **unchanged** (it does not
    /// panic).
    // dead_code: consumed by chunk 5's session orchestration; the public session
    // API that drives reactivation/seek lands there.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub(crate) fn reset_to_frame(&mut self, frame: Frame) {
        if frame.as_i32() < 0 {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InputQueue,
                "reset_to_frame called with negative frame {} (frames must be non-negative)",
                frame
            );
            return;
        }

        // `last_added_frame` is the frame stamp of the most recently accepted
        // input *with frame delay applied*. After this reset the next accepted
        // input is for game `frame`, so its delayed stamp is `frame +
        // frame_delay`. `add_input` requires `input.frame + frame_delay ==
        // last_added_frame + 1` (unless `last_added_frame.is_null()`), so we set
        // `last_added_frame = frame + frame_delay - 1`. Compute it with checked
        // arithmetic and bail (leaving the queue unchanged) on overflow, matching
        // the file's arithmetic-safety idiom. We do this *before* mutating any
        // field so the early return preserves the queue's prior state.
        let Some(delayed) = frame.checked_add(self.frame_delay as i32) else {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InputQueue,
                "reset_to_frame frame {} + frame_delay {} overflowed",
                frame,
                self.frame_delay
            );
            return;
        };
        let Some(new_last_added) = delayed.checked_sub(1) else {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InputQueue,
                "reset_to_frame last_added_frame underflowed for frame {} (delay {})",
                frame,
                self.frame_delay
            );
            return;
        };

        // Re-blank every slot so `input(frame)` predicts cleanly: `input`
        // errors if the requested frame is before `inputs[tail].frame`, and a
        // NULL tail-slot frame (slot `tail == 0` below) is always `<=` any
        // valid requested frame.
        for slot in self.inputs.iter_mut() {
            *slot = PlayerInput::blank_input(Frame::NULL);
        }

        // Align the empty circular buffer so the *next* accepted write lands at
        // the absolute slot `confirmed_input` reads for that frame.
        // `confirmed_input(f)` indexes absolutely as `inputs[f % queue_length]`;
        // a normally-filled queue upholds "frame X lives at slot X %
        // queue_length" because it starts at `head == 0` and advances one slot
        // per sequential add. The next add here is for the delayed frame `frame
        // + frame_delay` (== `new_last_added + 1` == `delayed`), so we must place
        // `head`/`tail` at `delayed % queue_length`. (The previous `head = tail =
        // 0` broke this: a write for frame F landed at slot 0 but
        // `confirmed_input(F)` looked at slot `F % queue_length`.)
        //
        // `delayed` is known non-negative here: `frame >= 0` (guarded above) and
        // `self.frame_delay` is a `usize`, so `frame + frame_delay >= 0`. The
        // `as usize` cast is therefore lossless for the in-range value.
        let next_slot = (delayed.as_i32() as usize) % self.queue_length;
        self.head = next_slot;
        self.tail = next_slot;
        self.length = 0;
        self.last_added_frame = new_last_added;
        // For `frame == 0, frame_delay == 0`, `new_last_added == Frame::NULL`,
        // which puts the queue back on the fresh-queue first-input path.
        self.first_frame = self.last_added_frame.is_null();
        self.first_incorrect_frame = Frame::NULL;
        self.last_requested_frame = Frame::NULL;
        self.prediction = PlayerInput::blank_input(Frame::NULL);
        self.reclaimed_floor_input = None;
        self.frozen = false;
        // `last_confirmed_input` is intentionally preserved: it is the
        // deterministic prediction base (frozen value on a reactivated host
        // queue, `None` on a fresh joiner queue).

        // Seed the "phantom previous input" slot when the queue is *not* on the
        // first-input path. `add_input(frame)` routes through
        // `advance_queue_head`, which (with `first_frame == false`) derives its
        // expected next frame from the slot just behind `head` — i.e. the
        // most-recently-added position. With `head == next_slot`, that slot is
        // `next_slot - 1` (wrapping to `queue_length - 1` when `next_slot == 0`).
        // The circular-buffer contract `add_input_by_frame` upholds is that this
        // slot's frame equals `last_added_frame`; without restoring it the
        // (just-blanked, NULL-framed) slot would make `advance_queue_head`
        // expect frame 0 and attempt a spurious gap-fill, dropping the input. We
        // stamp it with `last_added_frame` and the preserved confirmed value
        // (the value is never read for this empty queue — `input` predicts via
        // `last_confirmed_input` — but keeping it consistent avoids surprises).
        // When `last_added_frame.is_null()` (`first_frame == true`, the frame-0
        // path) `advance_queue_head` ignores this slot entirely, so we leave it
        // blank.
        if !self.last_added_frame.is_null() {
            let phantom = PlayerInput {
                frame: self.last_added_frame,
                input: self.last_confirmed_input.unwrap_or_default(),
            };
            // Phantom predecessor lives at `head - 1`, wrapping. `next_slot` and
            // `queue_length` are both valid here, so this is a plain modular
            // predecessor (no `saturating_sub` masking an out-of-range index).
            let phantom_position = if next_slot == 0 {
                self.queue_length - 1
            } else {
                next_slot - 1
            };
            if let Some(slot) = self.inputs.get_mut(phantom_position) {
                *slot = phantom;
            } else {
                report_violation!(
                    ViolationSeverity::Critical,
                    ViolationKind::InputQueue,
                    "reset_to_frame: phantom previous slot index {} out of bounds (queue_length {})",
                    phantom_position,
                    self.queue_length
                );
            }
        }
    }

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
    fn add_input_by_frame(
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
        if self.length == self.queue_length.saturating_sub(1) {
            self.within_one_slot_of_capacity_seen = true;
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
    fn advance_queue_head(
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

// #########
// # TESTS #
// #########

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod input_queue_tests;

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod property_tests;

// ###################
// # KANI PROOFS     #
// ###################

/// Kani proofs for InputQueue buffer bounds (INV-4, INV-5 from formal-spec.md).
///
/// These proofs verify:
/// - INV-4: Queue length is always bounded by INPUT_QUEUE_LENGTH
/// - INV-5: Queue indices (head, tail) are always valid (< INPUT_QUEUE_LENGTH)
/// - Circular buffer wraparound is correct
/// - Length calculation matches actual buffer usage
///
/// # Configurable Constants Alignment (Phase 9/10)
///
/// Production code now allows configurable queue lengths via [`InputQueueConfig`]:
/// - `InputQueueConfig::standard()` - 128 frames (default)
/// - `InputQueueConfig::high_latency()` - 256 frames
/// - `InputQueueConfig::minimal()` - 32 frames
///
/// Kani uses `INPUT_QUEUE_LENGTH = 7` (via `#[cfg(kani)]`) for tractable verification.
/// The invariants verified here are **size-independent** - they hold for any queue
/// length >= 2. The proofs verify:
/// - Circular buffer arithmetic correctness (wraparound at any boundary)
/// - Index bounds checking (always < queue_length)
/// - Length bounds (always <= queue_length)
///
/// Therefore, proofs passing for queue_length=7 imply correctness for 32, 128, 256.
///
/// Note: Requires Kani verifier. Install with:
///   cargo install --locked kani-verifier
///   cargo kani setup
///
/// Run proofs with:
///   cargo kani --tests
///
/// ## Unwind Bound Guidelines
///
/// Kani proofs require sufficient unwind bounds to verify loops. Key considerations:
///
/// 1. **Buffer initialization**: Creating `InputQueue` via `test_queue()` fills its
///    backing buffer (a `#[cfg(kani)]` heap-free [`ProofVec`](crate::proof_vec::ProofVec)) with
///    `INPUT_QUEUE_LENGTH` (7 under Kani) blank inputs via a `0..queue_length` push
///    loop, so the harness needs unwind >= 8 (7 fill iterations + 1 for the
///    unwinding-assertion check). The proofs here use 10 for margin.
///
/// 2. **Additional loops**: Add the maximum loop iterations to the base unwind:
///    - `for i in 0..N` requires +N iterations
///    - Nested or sequential loops multiply requirements
///
/// 3. **Symbolic ranges**: Large symbolic ranges (e.g., `kani::any()` with 0-100) create
///    exponential path explosion. Prefer concrete values or very small ranges (1-3).
///
/// 4. **Recommended base**: Start with `unwind(10)` for proofs using `test_queue()`,
///    then add loop iterations and test. If verification times out, simplify the proof
///    by using concrete values instead of symbolic ranges.
///
/// Example calculations:
/// - `test_queue()` only: unwind(10)
/// - `test_queue()` + `for i in 0..3`: unwind(10 + 3 + buffer) = unwind(15)
/// - `test_queue()` + `for i in 0..5`: unwind(10 + 5 + buffer) = unwind(17)
#[cfg(kani)]
// Syntax-only cargo-mutants skip marker; Kani owns this cfg-disabled proof module.
#[cfg_attr(any(), mutants::skip)]
mod kani_input_queue_proofs;

#[cfg(all(test, feature = "hot-join"))]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod hot_join_input_queue_tests;
