//! Player inputs in a ring, and what to predict for a frame whose input has not arrived.
//!
//! [`InputQueue`] holds one player's inputs. [`PredictionStrategy`] is the trait for a
//! prediction, with [`RepeatLastConfirmed`] (the default) and [`BlankPrediction`].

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

/// The number of inputs a queue holds: 7 under Kani, to keep the proofs tractable.
///
/// Re-exported in [`__internal`](crate::__internal) for tests and fuzzing. Not part of the
/// stable public API.
#[cfg(kani)]
pub const INPUT_QUEUE_LENGTH: usize = 7;

/// The number of inputs a queue holds by default: about 2.1 s at 60 fps.
///
/// `QUEUE_LENGTH` in `specs/tla/InputQueue.tla` (3 there), `INPUT_QUEUE_LENGTH` in
/// `tests/verification/z3.rs`, INV-4 and INV-5 in `docs/specs/formal-spec.md`.
///
/// Re-exported in [`__internal`](crate::__internal) for tests and fuzzing. Not part of the
/// stable public API.
#[cfg(not(kani))]
pub const INPUT_QUEUE_LENGTH: usize = 128;

/// The largest frame delay for a queue of the default length.
///
/// Up to this, the first delayed input fits into the ring
/// (`z3_proof_frame_delay_prevents_overflow`). Sessions use the limit of their own configured
/// length.
///
/// Re-exported in [`__internal`](crate::__internal) for tests and fuzzing. Not part of the
/// stable public API.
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

/// The contiguous confirmed inputs that an [`InputQueue`] still holds, both ends included.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct RetainedInputRange {
    pub(crate) first: Frame,
    pub(crate) last: Frame,
}

/// Why a retained-history or backfill operation was refused. The coordinated-drop layer turns it
/// into its own error.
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

/// The inputs of one player in a ring: storage, input delay, prediction, and the first wrong
/// prediction. `specs/tla/InputQueue.tla` models it.
///
/// Re-exported in [`__internal`](crate::__internal) for tests and fuzzing. Not part of the
/// stable public API.
#[derive(Debug, Clone)]
pub struct InputQueue<T>
where
    T: Config,
{
    /// The slot of the next input. The newest input is one before it.
    head: usize,
    /// The slot of the oldest input.
    tail: usize,
    length: usize,
    /// Whether the next input is the first one, so that the frames before it are filled from 0.
    first_frame: bool,

    /// The frame of the newest input, with the delay applied.
    last_added_frame: Frame,
    /// The first frame that is known to be predicted wrongly.
    first_incorrect_frame: Frame,
    /// The last frame that was requested. Nothing from there on may be discarded.
    last_requested_frame: Frame,

    /// The input delay in frames.
    frame_delay: usize,

    /// For the prediction strategy.
    player_index: usize,

    /// The slots of the ring.
    queue_length: usize,

    /// The length that input delays are checked against. A P2P ring holds twice as many frames
    /// (#894); see `SyncLayer::try_for_p2p`.
    configured_length: usize,

    /// Whether the ring ever held `configured_length - 1` inputs. For the sometimes-state
    /// registry only.
    within_one_slot_of_capacity_seen: bool,

    /// The same for `queue_length - 1`, one below what the ring can hold.
    within_one_slot_of_physical_capacity_seen: bool,

    inputs: ProofVec<PlayerInput<T::Input>>,
    /// The open prediction. Its frame is NULL when there is none.
    prediction: PlayerInput<T::Input>,

    /// The newest confirmed input, or in a frozen queue the one at the agreed frame. Every peer
    /// confirms the same inputs, so predictions from the same one agree.
    last_confirmed_input: Option<T::Input>,

    /// The input at the rollback-window floor, when a full recovery batch took its slot in the
    /// ring. Another player's rollback may still ask for it.
    reclaimed_floor_input: Option<PlayerInput<T::Input>>,

    /// A frozen queue ignores [`Self::add_input`], so a removed player repeats its last
    /// confirmed input.
    frozen: bool,
}

/// Predictions, retained history and backfill.
mod query;
pub(crate) use query::PredictionCheckpoint;

/// Adding inputs, and the invariants.
mod admission;

impl<T: Config> InputQueue<T> {
    /// A queue of the default length, for tests. `None` if it cannot be reserved.
    #[must_use]
    pub fn new(player_index: usize) -> Option<Self> {
        Self::with_queue_length(player_index, INPUT_QUEUE_LENGTH)
    }

    /// A queue of `queue_length` slots. `None` if that is below 2 or cannot be reserved.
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
        Self::try_with_ring_capacity(player_index, queue_length, queue_length)
    }

    /// A queue whose delay limit comes from `configured_length`, and whose ring holds
    /// `ring_capacity` frames, or `configured_length` if that is more (#894; see
    /// `SyncLayer::try_for_p2p`).
    pub(crate) fn try_with_ring_capacity(
        player_index: usize,
        configured_length: usize,
        ring_capacity: usize,
    ) -> Result<Self, FortressError> {
        // Not reported here: `with_queue_length` reports it, and twice would be noise.
        if configured_length < 2 {
            return Err(InvalidRequestKind::QueueLengthTooSmall {
                length: configured_length,
            }
            .into());
        }
        let queue_length = ring_capacity.max(configured_length);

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
            configured_length,
            within_one_slot_of_capacity_seen: false,
            within_one_slot_of_physical_capacity_seen: false,
            last_confirmed_input: None,
            reclaimed_floor_input: None,
            frozen: false,
        })
    }

    /// The slots of the ring.
    pub fn queue_length(&self) -> usize {
        self.queue_length
    }

    /// Whether the ring ever held one input less than the configured length.
    pub(crate) fn within_one_slot_of_capacity_seen(&self) -> bool {
        self.within_one_slot_of_capacity_seen
    }

    /// Whether the ring ever held one input less than it has slots.
    pub(crate) fn within_one_slot_of_physical_capacity_seen(&self) -> bool {
        self.within_one_slot_of_physical_capacity_seen
    }

    /// The largest input delay: the configured length minus one, although a P2P ring holds more
    /// (#894).
    pub fn max_frame_delay(&self) -> usize {
        self.configured_length.saturating_sub(1)
    }

    /// The first frame that is known to be predicted wrongly.
    pub fn first_incorrect_frame(&self) -> Frame {
        self.first_incorrect_frame
    }

    /// Checks that a freeze at `cut` can succeed: the queue is live and holds that input.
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

    /// Freezes at a cut that [`Self::validate_freeze_at_cut`] accepted.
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
            // Cannot happen: the check above succeeded, and nothing changed since.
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

    /// Discards the inputs before `frame`, but never the newest one or what may still be
    /// requested. Confirmed inputs are the same everywhere, so nobody needs them again.
    pub fn discard_confirmed_frames(&mut self, mut frame: Frame) {
        // Nothing to discard. A reopened queue ([`Self::reset_to_frame`]) is empty while the
        // confirmed frame still trails its first input, and the arms below would report that or
        // invent an entry.
        if self.length == 0 {
            return;
        }

        // Never discard what may still be requested.
        if !self.last_requested_frame.is_null() {
            frame = cmp::min(frame, self.last_requested_frame);
        }
        if self
            .reclaimed_floor_input
            .is_some_and(|input| input.frame < frame)
        {
            self.reclaimed_floor_input = None;
        }

        if frame >= self.last_added_frame {
            // Keep only the newest input, one before `head`.
            self.tail = if self.head == 0 {
                self.queue_length - 1
            } else {
                self.head - 1
            };
            self.length = 1;
        } else if let Some(tail_input) = self.inputs.get(self.tail) {
            if frame <= tail_input.frame {
                // Nothing that old is left.
            } else {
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

    /// The input for `requested_frame`, or a prediction from the last confirmed input if it has
    /// not arrived. Peers with the same confirmed input predict the same. GGPO predicts from the
    /// last added input, which depends on local timing.
    ///
    /// `None` if a wrong prediction is still open, or if the frame is older than the queue.
    pub fn input(&mut self, requested_frame: Frame) -> Option<(T::Input, InputStatus)> {
        // Going on would only simulate further from a wrong input.
        if !self.first_incorrect_frame.is_null() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InputQueue,
                "Attempted to get input while prediction error exists (first_incorrect_frame={})",
                self.first_incorrect_frame
            );
            return None;
        }

        // `add_input` ends the prediction with it.
        self.last_requested_frame = requested_frame;

        if let Some(input) = self.reclaimed_floor_input {
            if input.frame == requested_frame {
                return Some((input.input, InputStatus::Confirmed));
            }
        }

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

        if self.prediction.frame.as_i32() < 0 {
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

            let predicted_input = RepeatLastConfirmed.predict(
                requested_frame,
                self.last_confirmed_input,
                self.player_index,
            );
            // A prediction starts at the first missing frame, even if a later one was requested.
            // Then every input that arrives is compared with it. A rollback that begins above
            // this queue's gap requests such a later frame. Starting there would skip the
            // comparison for the frames before it, and they would never be corrected (F17).
            // `AddRemoteInput` in `specs/tla/InputQueue.tla` compares every arrival too.
            // `Frame::NULL` is -1, so a queue without inputs starts at frame 0.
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

    /// Freezes the queue: [`Self::add_input`] does nothing from now on, and the newest input
    /// stays the confirmed one. The sync layer, not the queue, reports the player as
    /// `Disconnected`.
    pub fn freeze(&mut self) {
        self.frozen = true;
    }

    /// Freezes the queue with the value confirmed at the agreed `freeze_frame`.
    ///
    /// Survivors may have received a removed player's inputs up to different frames. If each
    /// repeated its own last one, their histories would differ. Every survivor received the
    /// agreed frame, so its value is the same for all.
    ///
    /// Without an input at that frame the value stays and a warning is reported. [`Frame::NULL`]
    /// means that no frame was agreed (a slot reserved from the start, or a player removed
    /// before its first input), so it reports nothing. A frozen queue does not change; see
    /// [`Self::set_frozen_value_at`].
    pub(crate) fn freeze_at(&mut self, freeze_frame: Frame) {
        if self.frozen {
            return;
        }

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

    /// Moves the value of a frozen queue to the one confirmed at `frame`.
    ///
    /// A survivor that detects the loss itself freezes at the last frame it received. The
    /// survivors then agree on a lower one, and [`Self::freeze_at`] does not change a frozen
    /// queue. So the session calls this whenever it sets or lowers the slot's `last_frame`.
    ///
    /// Does nothing on a live queue or for [`Frame::NULL`]. Without an input at `frame` the
    /// value stays and a warning is reported.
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

    /// Sets `last_confirmed_input` to the input at `frame`. Returns whether there was one; the
    /// callers report a miss in their own words.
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

    /// Whether the queue is frozen.
    #[must_use]
    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    /// Freezes the queue with `value`: when a join is aborted, for a drop at a frame that only
    /// the reactivation floor knows, and for a joiner's empty slots.
    ///
    /// After an aborted join, `value` must be from before the reopen, because an input of the
    /// joiner that was confirmed since then replaced it, and other survivors may never have
    /// received that input. [`Self::freeze_at`] cannot do this: the reset emptied the ring.
    #[cfg(feature = "hot-join")]
    pub(crate) fn refreeze_with_value(&mut self, value: Option<T::Input>) {
        self.last_confirmed_input = value;
        self.frozen = true;
    }

    /// Lets the queue accept inputs again. The next one must still follow `last_added_frame`;
    /// `Self::reset_to_frame` also moves the queue to another frame.
    #[cfg(feature = "hot-join")]
    pub fn unfreeze(&mut self) {
        self.frozen = false;
    }

    /// Moves the queue so that its next input is the one for `frame`, as if all earlier ones
    /// were confirmed. A hot-join uses it when a slot is reopened, and for a joiner that starts
    /// at a snapshot.
    ///
    /// The queue is live and empty afterwards. `last_confirmed_input` stays: on a reopened slot
    /// it is the frozen value, from which every peer predicts. A new joiner has none.
    ///
    /// [`Self::confirmed_input`] then knows one earlier frame, the one just before the first
    /// input. It returns the kept value, or the default input. Any frame below gives
    /// [`InvalidRequestKind::NoConfirmedInput`].
    ///
    /// At frame 0 without a delay the next input counts as the first one. A negative frame is
    /// reported and changes nothing.
    #[cfg(feature = "hot-join")]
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

        // The next input is stamped `frame + frame_delay` and must follow `last_added_frame`.
        // Computed first, so that an overflow changes nothing.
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

        // `input` refuses frames before the oldest one, and NULL is before every frame.
        for slot in self.inputs.iter_mut() {
            *slot = PlayerInput::blank_input(Frame::NULL);
        }

        // `confirmed_input` reads frame `f` from slot `f % queue_length`, so the next input must
        // go there. `delayed` is not negative, so the cast is lossless.
        let next_slot = (delayed.as_i32() as usize) % self.queue_length;
        self.head = next_slot;
        self.tail = next_slot;
        self.length = 0;
        self.last_added_frame = new_last_added;
        self.first_frame = self.last_added_frame.is_null();
        self.first_incorrect_frame = Frame::NULL;
        self.last_requested_frame = Frame::NULL;
        self.prediction = PlayerInput::blank_input(Frame::NULL);
        self.reclaimed_floor_input = None;
        self.frozen = false;

        // `advance_queue_head` takes the next expected frame from the slot before `head`.
        // Without this entry it would expect frame 0 and drop the input. A coordinated drop that
        // cuts just before the first input reads the entry too. It must equal the frozen value
        // of the reactivation floor, which comes from the same input (#964). At frame 0 without
        // a delay it is not needed.
        if !self.last_added_frame.is_null() {
            let phantom = PlayerInput {
                frame: self.last_added_frame,
                input: self.last_confirmed_input.unwrap_or_default(),
            };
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
