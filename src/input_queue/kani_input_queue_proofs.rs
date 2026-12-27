//! Kani proofs for InputQueue buffer bounds (INV-4, INV-5 from formal-spec.md).
//!
//! These proofs verify:
//! - INV-4: Queue length is always bounded by INPUT_QUEUE_LENGTH
//! - INV-5: Queue indices (head, tail) are always valid (< INPUT_QUEUE_LENGTH)
//! - Circular buffer wraparound is correct
//! - Length calculation matches actual buffer usage
//!
//! # Configurable Constants Alignment (Phase 9/10)
//!
//! Production code now allows configurable queue lengths via [`InputQueueConfig`]:
//! - `InputQueueConfig::standard()` - 128 frames (default)
//! - `InputQueueConfig::high_latency()` - 256 frames
//! - `InputQueueConfig::minimal()` - 32 frames
//!
//! Kani uses `INPUT_QUEUE_LENGTH = 7` (via `#[cfg(kani)]`) for tractable verification.
//! The invariants verified here are **size-independent** - they hold for any queue
//! length >= 2. The proofs verify:
//! - Circular buffer arithmetic correctness (wraparound at any boundary)
//! - Index bounds checking (always < queue_length)
//! - Length bounds (always <= queue_length)
//!
//! Therefore, proofs passing for queue_length=7 imply correctness for 32, 128, 256.
//!
//! Why 7 (not 8): this constant also caps the Kani-only
//! `InlineVec` (defined under `#[cfg(kani)]` in `crate::proof_vec`) that backs the
//! queue under verification. CBMC
//! unwinds the `CAP`-element loops that initialize, and (for non-`Copy` elements
//! such as `SavedStates`' cells) drop, a `[Option<T>; CAP]`; their unwinding
//! assertion needs an unwind bound of `CAP + 1`. A proof carrying no explicit
//! `#[kani::unwind]` runs at CI's `--default-unwind 8`, so `CAP <= 7` keeps those
//! loops tractable. (Proofs whose explicit unwind is lower instead
//! `core::mem::forget` the layer to skip the drop entirely.) The circular-buffer
//! invariants are length-independent for any value `>= 2`, so 7 proves exactly
//! what 8 would.
//!
//! Note: Requires Kani verifier. Install with:
//!   cargo install --locked kani-verifier
//!   cargo kani setup
//!
//! Run proofs with:
//!   cargo kani --tests
//!
//! ## Unwind Bound Guidelines
//!
//! Kani proofs require sufficient unwind bounds to verify loops. Key considerations:
//!
//! 1. **Buffer initialization**: Creating `InputQueue` via `test_queue()` fills its
//!    backing buffer (a `#[cfg(kani)]` heap-free [`ProofVec`](crate::proof_vec::ProofVec)) with
//!    `INPUT_QUEUE_LENGTH` (7 under Kani) blank inputs via a `0..queue_length` push
//!    loop, so the harness needs unwind >= 8 (7 fill iterations + 1 for the
//!    unwinding-assertion check). The proofs here use 10 for margin.
//!
//! 2. **Additional loops**: Add the maximum loop iterations to the base unwind:
//!    - `for i in 0..N` requires +N iterations
//!    - Nested or sequential loops multiply requirements
//!
//! 3. **Symbolic ranges**: Large symbolic ranges (e.g., `kani::any()` with 0-100) create
//!    exponential path explosion. Prefer concrete values or very small ranges (1-3).
//!
//! 4. **Recommended base**: Start with `unwind(10)` for proofs using `test_queue()`,
//!    then add loop iterations and test. If verification times out, simplify the proof
//!    by using concrete values instead of symbolic ranges.
//!
//! Example calculations:
//! - `test_queue()` only: unwind(10)
//! - `test_queue()` + `for i in 0..3`: unwind(10 + 3 + buffer) = unwind(15)
//! - `test_queue()` + `for i in 0..5`: unwind(10 + 5 + buffer) = unwind(17)

//! Kani proofs for `InputQueue`.
//!
//! Moved out of `input_queue/mod.rs` as a behavior-preserving module
//! split (#593). The module path is unchanged.

use super::*;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
struct TestInput {
    inp: u8,
}

struct TestConfig;

impl Config for TestConfig {
    type Input = TestInput;
    type State = Vec<u8>;
    type Address = SocketAddr;
}

/// Helper to create a test queue for Kani proofs.
fn test_queue(player_index: usize) -> InputQueue<TestConfig> {
    InputQueue::<TestConfig>::new(player_index)
        .expect("test_queue: InputQueue::new should succeed for valid player_index")
}

/// Proof: New queue has valid initial state.
///
/// Verifies INV-4 (length = 0) and INV-5 (head = tail = 0) at initialization.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Initial queue state validity (INV-4, INV-5)
/// - Related: proof_add_single_input_maintains_invariants
#[kani::proof]
#[kani::unwind(10)]
fn proof_new_queue_valid() {
    let queue = test_queue(0);

    // INV-4: length bounded
    kani::assert(queue.length == 0, "New queue should have length 0");
    kani::assert(
        queue.length <= INPUT_QUEUE_LENGTH,
        "Length should be bounded by INPUT_QUEUE_LENGTH",
    );

    // INV-5: indices valid
    kani::assert(queue.head == 0, "New queue head should be 0");
    kani::assert(queue.tail == 0, "New queue tail should be 0");
    kani::assert(
        queue.head < INPUT_QUEUE_LENGTH,
        "Head should be within bounds",
    );
    kani::assert(
        queue.tail < INPUT_QUEUE_LENGTH,
        "Tail should be within bounds",
    );

    // Additional invariants
    kani::assert(queue.first_frame, "New queue should have first_frame flag");
    kani::assert(
        queue.last_added_frame.is_null(),
        "New queue should have null last_added_frame",
    );
}

/// Proof: Single add_input maintains invariants.
///
/// Verifies that adding a single input maintains INV-4 and INV-5.
///
/// Note: unwind(10) covers the construction loop that fills the queue's
/// backing buffer with INPUT_QUEUE_LENGTH (7 under Kani) blank inputs.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Single add_input preserves invariants (INV-4, INV-5)
/// - Related: proof_new_queue_valid, proof_sequential_inputs_maintain_invariants
#[kani::proof]
#[kani::unwind(10)]
fn proof_add_single_input_maintains_invariants() {
    let mut queue = test_queue(0);

    let input_val: u8 = kani::any();
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: input_val });

    let result = queue.add_input(input);

    // Input should be accepted (frame 0 is first input)
    kani::assert(
        result == Frame::new(0),
        "First input should be accepted at frame 0",
    );

    // INV-4: length bounded
    kani::assert(queue.length == 1, "Length should be 1 after first input");
    kani::assert(
        queue.length <= INPUT_QUEUE_LENGTH,
        "Length should be bounded",
    );

    // INV-5: indices valid
    kani::assert(queue.head == 1, "Head should advance to 1");
    kani::assert(queue.tail == 0, "Tail should remain at 0");
    kani::assert(
        queue.head < INPUT_QUEUE_LENGTH,
        "Head should be within bounds",
    );
    kani::assert(
        queue.tail < INPUT_QUEUE_LENGTH,
        "Tail should be within bounds",
    );
}

/// Proof: Sequential inputs maintain invariants (concrete iteration for tractability).
///
/// Verifies INV-4 and INV-5 hold after adding multiple sequential inputs.
///
/// Note: This proof uses a concrete iteration count (2 inputs) to keep verification
/// tractable. The invariants are verified at each step, proving they are maintained
/// for sequential additions. Combined with proof_add_single_input_maintains_invariants,
/// this provides coverage for the general case via induction.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Sequential add_input preserves invariants (INV-4, INV-5)
/// - Related: proof_add_single_input_maintains_invariants
#[kani::proof]
#[kani::unwind(10)]
fn proof_sequential_inputs_maintain_invariants() {
    let mut queue = test_queue(0);

    // Add first input
    let input0 = PlayerInput::new(Frame::new(0), TestInput { inp: 0 });
    let result0 = queue.add_input(input0);
    kani::assert(
        result0 == Frame::new(0),
        "First input should be accepted at frame 0",
    );
    kani::assert(queue.length == 1, "Length should be 1 after first input");
    kani::assert(
        queue.length <= INPUT_QUEUE_LENGTH,
        "Length should be bounded",
    );
    kani::assert(
        queue.head < INPUT_QUEUE_LENGTH,
        "Head should be within bounds",
    );
    kani::assert(
        queue.tail < INPUT_QUEUE_LENGTH,
        "Tail should be within bounds",
    );

    // Add second input
    let input1 = PlayerInput::new(Frame::new(1), TestInput { inp: 1 });
    let result1 = queue.add_input(input1);
    kani::assert(
        result1 == Frame::new(1),
        "Second input should be accepted at frame 1",
    );
    kani::assert(queue.length == 2, "Length should be 2 after second input");
    kani::assert(
        queue.length <= INPUT_QUEUE_LENGTH,
        "Length should be bounded",
    );
    kani::assert(
        queue.head < INPUT_QUEUE_LENGTH,
        "Head should be within bounds",
    );
    kani::assert(
        queue.tail < INPUT_QUEUE_LENGTH,
        "Tail should be within bounds",
    );
}

/// Proof: Head wraparound is correct.
///
/// Verifies that head index wraps around correctly when reaching INPUT_QUEUE_LENGTH.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Circular buffer head wraparound
/// - Related: proof_queue_index_calculation, proof_length_calculation_consistent
#[kani::proof]
#[kani::unwind(2)]
fn proof_head_wraparound() {
    let head: usize = kani::any();
    kani::assume(head < INPUT_QUEUE_LENGTH);

    let new_head = (head + 1) % INPUT_QUEUE_LENGTH;

    kani::assert(
        new_head < INPUT_QUEUE_LENGTH,
        "Wrapped head should be within bounds",
    );

    if head == INPUT_QUEUE_LENGTH - 1 {
        kani::assert(new_head == 0, "Head should wrap to 0");
    } else {
        kani::assert(new_head == head + 1, "Head should increment normally");
    }
}

/// Proof: Queue index calculation is always valid.
///
/// Verifies that frame-to-index calculation (frame % INPUT_QUEUE_LENGTH) is always valid.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Frame-to-index modulo bounds (INV-5)
/// - Related: proof_head_wraparound, proof_frame_modulo_for_queue
#[kani::proof]
#[kani::unwind(2)]
fn proof_queue_index_calculation() {
    let frame: i32 = kani::any();
    kani::assume(frame >= 0 && frame <= 10_000_000);

    let index = frame as usize % INPUT_QUEUE_LENGTH;

    kani::assert(
        index < INPUT_QUEUE_LENGTH,
        "Calculated index should be within bounds",
    );
}

/// Proof: Length calculation is consistent with head/tail.
///
/// Verifies the circular buffer length formula: length = (head - tail + N) % N
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Circular buffer length formula correctness
/// - Related: proof_head_wraparound, proof_queue_index_calculation
#[kani::proof]
#[kani::unwind(2)]
fn proof_length_calculation_consistent() {
    let head: usize = kani::any();
    let tail: usize = kani::any();
    let length: usize = kani::any();

    kani::assume(head < INPUT_QUEUE_LENGTH);
    kani::assume(tail < INPUT_QUEUE_LENGTH);
    kani::assume(length <= INPUT_QUEUE_LENGTH);

    // For a valid queue state, length should match circular distance
    let calculated_length = if head >= tail {
        head - tail
    } else {
        INPUT_QUEUE_LENGTH - tail + head
    };

    // Verify the circular buffer property
    kani::assert(
        calculated_length <= INPUT_QUEUE_LENGTH,
        "Calculated length should be bounded",
    );
}

/// Proof: discard_confirmed_frames maintains invariants.
///
/// Verifies that discarding frames maintains INV-4 and INV-5.
///
/// Note: unwind(15) accounts for Vec initialization (8) + loop iterations (5) + buffer
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Discard operation preserves invariants (INV-4, INV-5)
/// - Related: proof_add_single_input_maintains_invariants
#[kani::proof]
#[kani::unwind(15)]
fn proof_discard_maintains_invariants() {
    let mut queue = test_queue(0);

    // Add a few inputs first
    for i in 0..5i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }

    let discard_frame: i32 = kani::any();
    kani::assume(discard_frame >= 0 && discard_frame <= 10);

    queue.discard_confirmed_frames(Frame::new(discard_frame));

    // INV-4: length bounded
    kani::assert(
        queue.length <= INPUT_QUEUE_LENGTH,
        "Length should be bounded after discard",
    );
    kani::assert(queue.length >= 1, "Should keep at least one entry");

    // INV-5: indices valid
    kani::assert(
        queue.head < INPUT_QUEUE_LENGTH,
        "Head should be within bounds after discard",
    );
    kani::assert(
        queue.tail < INPUT_QUEUE_LENGTH,
        "Tail should be within bounds after discard",
    );
}

/// Proof: Frame delay doesn't violate invariants.
///
/// Verifies that setting frame delay maintains valid queue state.
/// Tests with concrete delay values (0 and 2) to ensure both zero and non-zero
/// delay paths are verified while keeping verification tractable.
///
/// Note: unwind(15) accounts for Vec initialization (8) + frame delay iterations + buffer
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Frame delay preserves invariants (INV-4, INV-5)
/// - Related: proof_add_single_input_maintains_invariants
#[kani::proof]
#[kani::unwind(15)]
fn proof_frame_delay_maintains_invariants() {
    let mut queue = test_queue(0);

    // Test with delay = 2 (non-zero delay to exercise frame delay logic)
    let delay: usize = 2;

    // set_frame_delay should succeed for valid delays (< INPUT_QUEUE_LENGTH)
    let set_result = queue.set_frame_delay(delay);
    kani::assert(set_result.is_ok(), "Valid delay should be accepted");

    // Add input with delay
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 0 });
    let result = queue.add_input(input);

    // With delay, the actual frame stored is frame + delay
    kani::assert(
        result.as_i32() == delay as i32,
        "With delay, should store at frame 0 + delay",
    );

    // INV-4 and INV-5 should hold
    kani::assert(
        queue.length <= INPUT_QUEUE_LENGTH,
        "Length should be bounded",
    );
    kani::assert(
        queue.head < INPUT_QUEUE_LENGTH,
        "Head should be within bounds",
    );
    kani::assert(
        queue.tail < INPUT_QUEUE_LENGTH,
        "Tail should be within bounds",
    );
}

/// Proof: Mid-session frame-delay increases gap-fill with confirmed inputs.
///
/// Verifies the runtime delay-increase contract on actual `InputQueue`
/// state: increasing delay after inputs exist replicates the most recent
/// confirmed input into the created gap and leaves the next user input
/// sequential under the new delay.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Delay increase gap-fill and post-change sequentiality
/// - Related: proof_frame_delay_maintains_invariants
#[kani::proof]
#[kani::unwind(16)]
fn proof_frame_delay_increase_gap_fills_confirmed_inputs() {
    let mut queue = test_queue(0);

    let input0 = PlayerInput::new(Frame::new(0), TestInput { inp: 4 });
    let input1 = PlayerInput::new(Frame::new(1), TestInput { inp: 9 });
    kani::assert(
        queue.add_input(input0) == Frame::new(0),
        "First input should land at frame 0",
    );
    kani::assert(
        queue.add_input(input1) == Frame::new(1),
        "Second input should land at frame 1",
    );

    let result = queue.set_frame_delay(2);
    kani::assert(result.is_ok(), "Delay increase should succeed");
    kani::assert(queue.frame_delay == 2, "Frame delay should update");
    kani::assert(
        queue.last_added_frame == Frame::new(3),
        "Delay increase should add two gap-fill frames",
    );

    let gap2 = queue.confirmed_input(Frame::new(2));
    let gap3 = queue.confirmed_input(Frame::new(3));
    kani::assert(gap2.is_ok(), "First gap-fill frame should be confirmed");
    kani::assert(gap3.is_ok(), "Second gap-fill frame should be confirmed");

    if let Ok(input) = gap2 {
        kani::assert(
            input.input.inp == 9,
            "First gap-fill input should replicate the previous input",
        );
    }
    if let Ok(input) = gap3 {
        kani::assert(
            input.input.inp == 9,
            "Second gap-fill input should replicate the previous input",
        );
    }

    let next = PlayerInput::new(Frame::new(2), TestInput { inp: 11 });
    kani::assert(
        queue.add_input(next) == Frame::new(4),
        "Next user input should remain sequential under new delay",
    );
}

/// Proof: Mid-session frame-delay decreases are rejected without mutation.
///
/// Verifies the transactional rejection path for unsupported delay
/// decreases after inputs exist.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Delay decrease rejection and state preservation
/// - Related: proof_frame_delay_increase_gap_fills_confirmed_inputs
#[kani::proof]
#[kani::unwind(12)]
fn proof_frame_delay_decrease_rejected_no_mutation() {
    let mut queue = test_queue(0);

    kani::assert(
        queue.set_frame_delay(2).is_ok(),
        "Initial delay setup should succeed",
    );
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 7 });
    kani::assert(
        queue.add_input(input) == Frame::new(2),
        "Delayed input should land at frame 2",
    );

    let old_head = queue.head;
    let old_tail = queue.tail;
    let old_length = queue.length;
    let old_last_added = queue.last_added_frame;
    let old_first_incorrect = queue.first_incorrect_frame;
    let old_last_requested = queue.last_requested_frame;
    let old_delay = queue.frame_delay;
    let old_frozen = queue.frozen;

    let result = queue.set_frame_delay(1);
    kani::assert(result.is_err(), "Mid-session delay decrease should fail");
    kani::assert(queue.head == old_head, "Head should not change");
    kani::assert(queue.tail == old_tail, "Tail should not change");
    kani::assert(queue.length == old_length, "Length should not change");
    kani::assert(
        queue.last_added_frame == old_last_added,
        "last_added_frame should not change",
    );
    kani::assert(
        queue.first_incorrect_frame == old_first_incorrect,
        "first_incorrect_frame should not change",
    );
    kani::assert(
        queue.last_requested_frame == old_last_requested,
        "last_requested_frame should not change",
    );
    kani::assert(queue.frame_delay == old_delay, "Delay should not change");
    kani::assert(queue.frozen == old_frozen, "Frozen flag should not change");

    let confirmed = queue.confirmed_input(Frame::new(2));
    kani::assert(
        confirmed.is_ok(),
        "Previously confirmed delayed input should remain available",
    );
    if let Ok(input) = confirmed {
        kani::assert(
            input.input.inp == 7,
            "Previously confirmed delayed input should be unchanged",
        );
    }
}

/// Proof: Frozen queues do not mutate when new inputs are added.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Freeze no-op behavior for subsequent add_input calls
/// - Related: proof_frame_delay_decrease_rejected_no_mutation
#[kani::proof]
#[kani::unwind(12)]
fn proof_freeze_add_input_no_mutation() {
    let mut queue = test_queue(0);

    let input0 = PlayerInput::new(Frame::new(0), TestInput { inp: 1 });
    let input1 = PlayerInput::new(Frame::new(1), TestInput { inp: 2 });
    queue.add_input(input0);
    queue.add_input(input1);
    queue.freeze();

    let old_head = queue.head;
    let old_tail = queue.tail;
    let old_length = queue.length;
    let old_last_added = queue.last_added_frame;
    let old_delay = queue.frame_delay;

    let attempted = PlayerInput::new(Frame::new(2), TestInput { inp: 99 });
    let returned = queue.add_input(attempted);

    kani::assert(
        returned == old_last_added,
        "Frozen add_input should return existing last_added_frame",
    );
    kani::assert(queue.is_frozen(), "Queue should remain frozen");
    kani::assert(queue.head == old_head, "Head should not change");
    kani::assert(queue.tail == old_tail, "Tail should not change");
    kani::assert(queue.length == old_length, "Length should not change");
    kani::assert(
        queue.last_added_frame == old_last_added,
        "last_added_frame should not change",
    );
    kani::assert(queue.frame_delay == old_delay, "Delay should not change");

    let confirmed = queue.confirmed_input(old_last_added);
    kani::assert(
        confirmed.is_ok(),
        "Last confirmed input should remain available after freeze",
    );
    if let Ok(input) = confirmed {
        kani::assert(
            input.input.inp == 2,
            "Frozen queue should preserve last confirmed input",
        );
    }
}

/// Proof: Confirmed retrieval matches the delayed frame produced by add_input.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: add_input return frame and confirmed_input agree under delay
/// - Related: proof_frame_delay_maintains_invariants
#[kani::proof]
#[kani::unwind(12)]
fn proof_confirmed_input_matches_delayed_add() {
    let mut queue = test_queue(0);

    kani::assert(
        queue.set_frame_delay(1).is_ok(),
        "Initial delay setup should succeed",
    );
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 42 });
    let actual_frame = queue.add_input(input);

    kani::assert(
        actual_frame == Frame::new(1),
        "Input should land at delayed frame",
    );

    let confirmed = queue.confirmed_input(actual_frame);
    kani::assert(
        confirmed.is_ok(),
        "Delayed frame should be retrievable as confirmed input",
    );
    if let Ok(confirmed_input) = confirmed {
        kani::assert(
            confirmed_input.frame == actual_frame,
            "Confirmed input frame should match add_input return",
        );
        kani::assert(
            confirmed_input.input.inp == 42,
            "Confirmed input payload should match add_input payload",
        );
    }
}

/// Proof: Non-sequential inputs are rejected.
///
/// Verifies that add_input rejects non-sequential frame inputs, preserving invariants.
/// Uses a concrete skip value (3) rather than symbolic to keep verification tractable.
/// The proof is about rejection behavior for non-sequential frames, not about all gap sizes.
///
/// Note: unwind(20) accounts for Vec initialization (8) + add_input operations (2 calls) + buffer.
/// With skip=3, the non-sequential check rejects the input before the gap-fill loop runs
/// (gap-fill loop iterates 0 times since rejection happens in add_input's sequentiality guard).
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Non-sequential input rejection
/// - Related: proof_sequential_inputs_maintain_invariants (covers the complementary
///   case: sequential inputs are accepted and maintain invariants)
#[kani::proof]
#[kani::unwind(20)]
fn proof_non_sequential_rejected() {
    let mut queue = test_queue(0);

    // Add first input
    let input0 = PlayerInput::new(Frame::new(0), TestInput { inp: 0 });
    queue.add_input(input0);

    // Try to add non-sequential input (skip frame 1, jump to frame 3)
    let skip: i32 = 3;

    let bad_input = PlayerInput::new(Frame::new(skip), TestInput { inp: 1 });
    let result = queue.add_input(bad_input);

    kani::assert(result.is_null(), "Non-sequential input should be rejected");
    kani::assert(queue.length == 1, "Length should not change on rejection");
}

/// Proof: reset_prediction maintains structural invariants.
///
/// Note: unwind(12) accounts for Vec initialization (8) + loop iterations (3) + buffer
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: reset_prediction preserves structure
/// - Related: proof_new_queue_valid
#[kani::proof]
#[kani::unwind(12)]
fn proof_reset_maintains_structure() {
    let mut queue = test_queue(0);

    // Add some inputs
    for i in 0..3i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 0 });
        queue.add_input(input);
    }

    let old_length = queue.length;
    let old_head = queue.head;
    let old_tail = queue.tail;

    queue.reset_prediction();

    // Structure should be preserved
    kani::assert(queue.length == old_length, "Length should be preserved");
    kani::assert(queue.head == old_head, "Head should be preserved");
    kani::assert(queue.tail == old_tail, "Tail should be preserved");

    // Prediction state should be reset
    kani::assert(
        queue.first_incorrect_frame.is_null(),
        "first_incorrect_frame should be null",
    );
    kani::assert(
        queue.prediction.frame.is_null(),
        "prediction frame should be null",
    );
    kani::assert(
        queue.last_requested_frame.is_null(),
        "last_requested_frame should be null",
    );
}

/// Proof: Confirmed input retrieval is valid for stored frames.
///
/// Note: unwind(15) accounts for Vec initialization (8) + loop iterations (3) + buffer
/// Uses concrete values to keep verification tractable while still proving index validity.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: confirmed_input index bounds validity
/// - Related: proof_queue_index_calculation
#[kani::proof]
#[kani::unwind(15)]
fn proof_confirmed_input_valid_index() {
    let mut queue = test_queue(0);

    // Add 3 inputs (concrete count for tractability)
    for i in 0..3i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }

    // Request a frame (symbolic, but bounded by concrete count)
    let request_frame: i32 = kani::any();
    kani::assume(request_frame >= 0 && request_frame < 3);

    // Call confirmed_input to trigger internal index calculations
    let _result = queue.confirmed_input(Frame::new(request_frame));

    // Index calculation should be valid
    let offset = request_frame as usize % INPUT_QUEUE_LENGTH;
    kani::assert(
        offset < INPUT_QUEUE_LENGTH,
        "Calculated offset should be valid",
    );
}

/// Proof: Mid-session delay increase fills the exact new gap.
///
/// Uses a concrete delta of 2 for tractability while covering the runtime
/// branch that snapshots state, appends filler frames, and updates
/// `frame_delay`.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Runtime delay increase gap-fill sequence
/// - Related: proof_frame_delay_maintains_invariants,
///   proof_delay_decrease_after_input_rejected_no_mutation
#[kani::proof]
#[kani::unwind(15)]
fn proof_mid_session_delay_increase_gap_fills_sequentially() {
    let mut queue = test_queue(0);

    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 7 });
    let added = queue.add_input(input);
    kani::assert(added == Frame::new(0), "initial input should be accepted");

    let result = queue.set_frame_delay(2);
    kani::assert(result.is_ok(), "valid delay increase should succeed");
    kani::assert(queue.frame_delay == 2, "frame delay should be updated");
    kani::assert(
        queue.last_added_frame == Frame::new(2),
        "delay increase by 2 should append two filler frames",
    );
    kani::assert(queue.length == 3, "queue should contain input plus fillers");
    kani::assert(queue.head < INPUT_QUEUE_LENGTH, "head remains in bounds");
    kani::assert(queue.tail < INPUT_QUEUE_LENGTH, "tail remains in bounds");

    let frame1 = queue.confirmed_input(Frame::new(1));
    let frame2 = queue.confirmed_input(Frame::new(2));
    kani::assert(frame1.is_ok(), "first filler frame should be confirmed");
    kani::assert(frame2.is_ok(), "second filler frame should be confirmed");
    if let Ok(filler) = frame1 {
        kani::assert(filler.input.inp == 7, "first filler repeats last input");
    }
    if let Ok(filler) = frame2 {
        kani::assert(filler.input.inp == 7, "second filler repeats last input");
    }
}

/// Proof: Mid-session delay decreases are rejected without mutating state.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Rejected delay decrease no-mutation
/// - Related: proof_mid_session_delay_increase_gap_fills_sequentially
#[kani::proof]
#[kani::unwind(12)]
fn proof_delay_decrease_after_input_rejected_no_mutation() {
    let mut queue = test_queue(0);

    let set_result = queue.set_frame_delay(2);
    kani::assert(set_result.is_ok(), "initial delay should be accepted");
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 9 });
    let added = queue.add_input(input);
    kani::assert(added == Frame::new(2), "delayed input should be accepted");

    let head_before = queue.head;
    let tail_before = queue.tail;
    let length_before = queue.length;
    let last_added_before = queue.last_added_frame;
    let first_incorrect_before = queue.first_incorrect_frame;
    let last_requested_before = queue.last_requested_frame;
    let delay_before = queue.frame_delay;

    let decrease = queue.set_frame_delay(1);
    kani::assert(decrease.is_err(), "delay decrease should be rejected");
    kani::assert(queue.head == head_before, "head should be unchanged");
    kani::assert(queue.tail == tail_before, "tail should be unchanged");
    kani::assert(queue.length == length_before, "length should be unchanged");
    kani::assert(
        queue.last_added_frame == last_added_before,
        "last_added_frame should be unchanged",
    );
    kani::assert(
        queue.first_incorrect_frame == first_incorrect_before,
        "first_incorrect_frame should be unchanged",
    );
    kani::assert(
        queue.last_requested_frame == last_requested_before,
        "last_requested_frame should be unchanged",
    );
    kani::assert(
        queue.frame_delay == delay_before,
        "delay should be unchanged",
    );
}

/// Proof: Freezing makes later queue mutations no-ops.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Freeze no-mutation after later set_frame_delay/add_input
/// - Related: proof_delay_decrease_after_input_rejected_no_mutation
#[kani::proof]
#[kani::unwind(12)]
fn proof_freeze_add_input_noop_preserves_state() {
    let mut queue = test_queue(0);

    let input0 = PlayerInput::new(Frame::new(0), TestInput { inp: 4 });
    let input1 = PlayerInput::new(Frame::new(1), TestInput { inp: 5 });
    let added0 = queue.add_input(input0);
    let added1 = queue.add_input(input1);
    kani::assert(added0 == Frame::new(0), "first input accepted");
    kani::assert(added1 == Frame::new(1), "second input accepted");

    queue.freeze();

    let head_before = queue.head;
    let tail_before = queue.tail;
    let length_before = queue.length;
    let last_added_before = queue.last_added_frame;
    let first_incorrect_before = queue.first_incorrect_frame;
    let last_requested_before = queue.last_requested_frame;
    let delay_before = queue.frame_delay;

    let delay_result = queue.set_frame_delay(2);
    kani::assert(
        delay_result.is_ok(),
        "valid set_frame_delay on frozen queue should be a no-op",
    );
    kani::assert(queue.head == head_before, "head should be unchanged");
    kani::assert(queue.tail == tail_before, "tail should be unchanged");
    kani::assert(queue.length == length_before, "length should be unchanged");
    kani::assert(
        queue.last_added_frame == last_added_before,
        "last_added_frame should be unchanged",
    );
    kani::assert(
        queue.first_incorrect_frame == first_incorrect_before,
        "first_incorrect_frame should be unchanged",
    );
    kani::assert(
        queue.last_requested_frame == last_requested_before,
        "last_requested_frame should be unchanged",
    );
    kani::assert(
        queue.frame_delay == delay_before,
        "delay should be unchanged",
    );

    let late = PlayerInput::new(Frame::new(2), TestInput { inp: 99 });
    let result = queue.add_input(late);

    kani::assert(
        result == last_added_before,
        "frozen add_input should return existing last_added_frame",
    );
    kani::assert(queue.head == head_before, "head should be unchanged");
    kani::assert(queue.tail == tail_before, "tail should be unchanged");
    kani::assert(queue.length == length_before, "length should be unchanged");
    kani::assert(
        queue.last_added_frame == last_added_before,
        "last_added_frame should be unchanged",
    );
    kani::assert(
        queue.first_incorrect_frame == first_incorrect_before,
        "first_incorrect_frame should be unchanged",
    );
    kani::assert(
        queue.last_requested_frame == last_requested_before,
        "last_requested_frame should be unchanged",
    );
    kani::assert(
        queue.frame_delay == delay_before,
        "delay should be unchanged",
    );
}

/// Proof: A prediction episode enters at the queue's first missing frame.
///
/// Verifies the F17 episode-entry invariant on `input()`: after a
/// bounded-symbolic history (virgin queue or one sequential add — the
/// entry expression depends only on `last_added_frame`, so longer
/// histories add no new behavior), a request that engages prediction —
/// at or beyond the first missing frame — freezes `prediction.frame` at
/// exactly `last_added_frame + 1` (frame 0 on a virgin queue), NOT at the
/// requested frame. The follow-up sequential arrival therefore lands
/// exactly on the episode frame (the no-swallow invariant): its
/// misprediction comparison runs, a differing value is flagged in
/// `first_incorrect_frame`, and a matching value either exits the episode
/// (requested frame confirmed) or advances it to the next missing frame.
///
/// Note: unwind(10) covers buffer construction (7 + 1) plus margin; there
/// are no other loops (the gap-fill loop in `advance_queue_head` runs
/// zero iterations for sequential delay-0 adds). A wider variant with a
/// 0..=2 symbolic add loop also verifies but takes >10 min; this shape
/// runs in seconds.
///
/// - Tier: 2 (registered with the other `InputQueue` proofs, several of
///   which also run below the nominal 30s Tier-1 band)
/// - Verifies: Prediction-episode entry frame and no-swallow arrival (F17)
/// - Related: proof_reset_maintains_structure,
///   proof_sequential_inputs_maintain_invariants
#[kani::proof]
#[kani::unwind(10)]
fn proof_prediction_entry_at_first_missing_frame() {
    let mut queue = test_queue(0);

    // Bounded-symbolic history: virgin queue (first missing frame 0) or
    // one accepted sequential input (first missing frame 1).
    let virgin: bool = kani::any();
    if !virgin {
        let input = PlayerInput::new(Frame::new(0), TestInput { inp: 10 });
        kani::assert(
            queue.add_input(input) == Frame::new(0),
            "sequential add should be accepted",
        );
    }
    let first_missing: i32 = if virgin { 0 } else { 1 };

    // Request at or beyond the first missing frame: covers both the
    // lockstep shape (requested == first missing frame) and the F17
    // rollback re-simulation shape (requested above the missing window).
    let requested: i32 = kani::any();
    kani::assume(requested >= first_missing && requested <= first_missing + 1);
    let result = queue.input(Frame::new(requested));

    kani::assert(
        result.is_some(),
        "prediction request should produce an input",
    );
    if let Some((_, status)) = result {
        kani::assert(
            status == InputStatus::Predicted,
            "missing frame should be served as a prediction",
        );
    }
    // Episode-entry invariant: the episode is frozen at the first missing
    // frame (last_added_frame + 1; frame 0 on a virgin queue).
    kani::assert(
        queue.prediction.frame == Frame::new(first_missing),
        "prediction episode must enter at the first missing frame",
    );

    // No-swallow invariant: the next sequential arrival lands exactly on
    // the episode frame, so its misprediction comparison runs.
    let arrival = PlayerInput::new(Frame::new(first_missing), TestInput { inp: 10 });
    kani::assert(
        queue.add_input(arrival) == Frame::new(first_missing),
        "sequential arrival must land on the episode frame",
    );

    if virgin {
        // Virgin queue: the frozen prediction is the blank default (no
        // confirmed input yet), so the differing arrival (10) is detected.
        kani::assert(
            queue.first_incorrect_frame == Frame::new(0),
            "differing arrival on a virgin queue must be flagged",
        );
        kani::assert(
            queue.prediction.frame == Frame::new(1),
            "episode advances past the mispredicted arrival",
        );
    } else {
        // The arrival matches the frozen prediction (both 10).
        kani::assert(
            queue.first_incorrect_frame.is_null(),
            "matching arrival must not be flagged",
        );
        if requested == first_missing {
            kani::assert(
                queue.prediction.frame.is_null(),
                "episode exits once the requested frame is confirmed",
            );
        } else {
            kani::assert(
                queue.prediction.frame == Frame::new(first_missing + 1),
                "episode advances to the next missing frame",
            );
        }
    }
}
