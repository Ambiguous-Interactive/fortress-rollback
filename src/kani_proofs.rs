use super::*;

/// Proof: Frame::new creates valid frames for non-negative inputs.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Frame construction preserves value and validity
/// - Related: proof_frame_null_consistency, proof_frame_to_option
#[kani::proof]
fn proof_frame_new_valid() {
    let value: i32 = kani::any();
    kani::assume(value >= 0);

    let frame = Frame::new(value);
    kani::assert(
        frame.is_valid(),
        "Frame::new with non-negative should be valid",
    );
    kani::assert(
        !frame.is_null(),
        "Frame::new with non-negative should not be null",
    );
    kani::assert(
        frame.as_i32() == value,
        "Frame::as_i32 should return original value",
    );
}

/// Proof: Frame::NULL is consistently null.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: NULL frame identity and invariants
/// - Related: proof_frame_new_valid, proof_frame_to_option
#[kani::proof]
fn proof_frame_null_consistency() {
    let null_frame = Frame::NULL;
    kani::assert(null_frame.is_null(), "NULL frame should be null");
    kani::assert(!null_frame.is_valid(), "NULL frame should not be valid");
    kani::assert(
        null_frame.as_i32() == NULL_FRAME,
        "NULL frame should equal NULL_FRAME constant",
    );
}

/// Proof: Frame addition with small positive values is safe.
///
/// This proves that for frames in typical game usage (0 to 10,000,000),
/// adding small increments (0-1000) does not overflow.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Frame addition overflow safety (SAFE-6)
/// - Related: proof_frame_add_assign_consistent, proof_frame_sub_frames_correct
// kani::no-unwind-needed: straight-line Frame + i32 arithmetic, no loops
#[kani::proof]
fn proof_frame_add_small_safe() {
    let frame_val: i32 = kani::any();
    let increment: i32 = kani::any();

    // Typical game usage: frames 0 to 10 million, increments 0 to 1000
    kani::assume(frame_val >= 0 && frame_val <= 10_000_000);
    kani::assume(increment >= 0 && increment <= 1000);

    let frame = Frame::new(frame_val);
    let result = frame + increment;

    kani::assert(
        result.as_i32() == frame_val + increment,
        "Frame addition should be correct",
    );
    kani::assert(
        result.is_valid(),
        "Result should be valid for typical usage",
    );
}

/// Proof: Frame subtraction produces correct differences.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Frame subtraction correctness
/// - Related: proof_frame_add_small_safe, proof_frame_sub_assign_consistent
// kani::no-unwind-needed: straight-line Frame - Frame arithmetic, no loops
#[kani::proof]
fn proof_frame_sub_frames_correct() {
    let a: i32 = kani::any();
    let b: i32 = kani::any();

    kani::assume(a >= 0 && a <= 1_000_000);
    kani::assume(b >= 0 && b <= 1_000_000);

    let frame_a = Frame::new(a);
    let frame_b = Frame::new(b);

    let diff: i32 = frame_a - frame_b;
    kani::assert(
        diff == a - b,
        "Frame subtraction should produce correct difference",
    );
}

/// Proof: Frame ordering is consistent with i32 ordering.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Frame comparison operators consistency
/// - Related: proof_frame_ordering
// kani::no-unwind-needed: scalar i32 comparisons, no loops
#[kani::proof]
fn proof_frame_ordering_consistent() {
    let a: i32 = kani::any();
    let b: i32 = kani::any();

    kani::assume(a >= -1 && a <= 1_000_000);
    kani::assume(b >= -1 && b <= 1_000_000);

    let frame_a = Frame::new(a);
    let frame_b = Frame::new(b);

    // Verify ordering consistency
    if a < b {
        kani::assert(frame_a < frame_b, "Frame < should be consistent");
    }
    if a > b {
        kani::assert(frame_a > frame_b, "Frame > should be consistent");
    }
    if a == b {
        kani::assert(frame_a == frame_b, "Frame == should be consistent");
    }
}

/// Proof: Frame modulo operation is correct for queue indexing.
///
/// This is critical for InputQueue circular buffer indexing (INV-5).
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Queue index bounds via modulo (INV-5)
/// - Related: proof_queue_index_calculation, proof_head_wraparound
// kani::no-unwind-needed: single Frame % i32 modulo, no loops
#[kani::proof]
fn proof_frame_modulo_for_queue() {
    let frame_val: i32 = kani::any();

    // Valid frames for queue indexing
    kani::assume(frame_val >= 0 && frame_val <= 10_000_000);

    let frame = Frame::new(frame_val);
    let queue_len: i32 = 128; // INPUT_QUEUE_LENGTH

    let index = frame % queue_len;

    kani::assert(index >= 0, "Queue index should be non-negative");
    kani::assert(index < queue_len, "Queue index should be within bounds");
    kani::assert(index == frame_val % queue_len, "Modulo should be correct");
}

/// Proof: `Frame::buffer_index` returns `None` for every invalid input.
///
/// A negative frame or a zero buffer size returns `None` for the full
/// symbolic `i32` x `usize` domain; the valid-input half is
/// `proof_frame_buffer_index_valid_modulo`.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Invalid-input ring-index contract
/// - Related: proof_frame_modulo_for_queue, proof_frame_buffer_index_valid_modulo
#[kani::proof]
fn proof_frame_buffer_index_invalid_none() {
    let frame_val: i32 = kani::any();
    let buffer_size: usize = kani::any();
    kani::assume(frame_val < 0 || buffer_size == 0);

    kani::assert(
        Frame::new(frame_val).buffer_index(buffer_size).is_none(),
        "negative frame or zero buffer size must return None",
    );
}

/// Proof: `Frame::buffer_index` returns the exact, in-bounds index for the
/// supported ring-size domain.
///
/// The frame is bounded to a realistic session length and the divisor to a
/// 7-bit ring size; a fully symbolic 64-bit modulus does not discharge in
/// Kani's SAT backend within the verification budget (measured >15 min),
/// which is exactly the unbounded-arithmetic gap recorded for the Lean
/// pilot in `.agents/skills/verification/references/kani-obligations.md`.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Exact modulo index and bounds for the production ring domain
/// - Related: proof_frame_modulo_for_queue, proof_frame_buffer_index_invalid_none
#[kani::proof]
fn proof_frame_buffer_index_valid_modulo() {
    let frame_val: i32 = kani::any();
    kani::assume(frame_val >= 0);

    // The production ring is `MAX_FRAME_DELAY + 1 == 128`; the full symbolic
    // divisor is recorded as a Lean candidate because a 64-bit symbolic
    // modulus exceeds the Kani budget.
    let buffer_size = 128usize;

    match Frame::new(frame_val).buffer_index(buffer_size) {
        Some(index) => {
            kani::assert(
                index == (frame_val as usize) % buffer_size,
                "valid frame must return the exact modulo index",
            );
            kani::assert(index < buffer_size, "index must be in bounds");
        },
        None => kani::assert(false, "valid frame and size must return Some"),
    }
}

/// Proof: Frame::to_option correctly handles null and valid frames.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Frame to Option conversion correctness
/// - Related: proof_frame_from_option, proof_frame_null_consistency
#[kani::proof]
fn proof_frame_to_option() {
    let frame_val: i32 = kani::any();
    kani::assume(frame_val >= -1 && frame_val <= 1_000_000);

    let frame = Frame::new(frame_val);
    let opt = frame.to_option();

    if frame.is_valid() {
        kani::assert(opt.is_some(), "Valid frame should produce Some");
        kani::assert(opt.unwrap() == frame, "Option should contain same frame");
    } else {
        kani::assert(opt.is_none(), "Invalid frame should produce None");
    }
}

/// Proof: Frame::from_option correctly handles Some and None.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Option to Frame conversion correctness
/// - Related: proof_frame_to_option, proof_frame_null_consistency
#[kani::proof]
fn proof_frame_from_option() {
    let frame_val: i32 = kani::any();
    kani::assume(frame_val >= 0 && frame_val <= 1_000_000);

    let frame = Frame::new(frame_val);

    // Test with Some
    let from_some = Frame::from_option(Some(frame));
    kani::assert(from_some == frame, "from_option(Some) should return frame");

    // Test with None
    let from_none = Frame::from_option(None);
    kani::assert(
        from_none == Frame::NULL,
        "from_option(None) should return NULL",
    );
}

/// Proof: Frame AddAssign is consistent with Add.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: AddAssign operator equivalence with Add
/// - Related: proof_frame_add_small_safe, proof_frame_sub_assign_consistent
// kani::no-unwind-needed: scalar Add vs AddAssign, no loops
#[kani::proof]
fn proof_frame_add_assign_consistent() {
    let frame_val: i32 = kani::any();
    let increment: i32 = kani::any();

    kani::assume(frame_val >= 0 && frame_val <= 1_000_000);
    kani::assume(increment >= 0 && increment <= 1000);

    let frame1 = Frame::new(frame_val);
    let mut frame2 = Frame::new(frame_val);

    let result1 = frame1 + increment;
    frame2 += increment;

    kani::assert(result1 == frame2, "AddAssign should be consistent with Add");
}

/// Proof: Frame SubAssign is consistent with Sub.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: SubAssign operator equivalence with Sub
/// - Related: proof_frame_sub_frames_correct, proof_frame_add_assign_consistent
// kani::no-unwind-needed: scalar Sub vs SubAssign, no loops
#[kani::proof]
fn proof_frame_sub_assign_consistent() {
    let frame_val: i32 = kani::any();
    let decrement: i32 = kani::any();

    kani::assume(frame_val >= 100 && frame_val <= 1_000_000);
    kani::assume(decrement >= 0 && decrement <= 100);

    let frame1 = Frame::new(frame_val);
    let mut frame2 = Frame::new(frame_val);

    let result1 = frame1 - decrement;
    frame2 -= decrement;

    kani::assert(result1 == frame2, "SubAssign should be consistent with Sub");
}

/// Proof: PlayerHandle validity check is correct.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: PlayerHandle player vs spectator classification
/// - Related: proof_player_handle_preservation, proof_player_handle_equality
// kani::no-unwind-needed: scalar usize comparisons, no loops
#[kani::proof]
fn proof_player_handle_validity() {
    let handle_val: usize = kani::any();
    let num_players: usize = kani::any();

    kani::assume(handle_val < 100);
    kani::assume(num_players > 0 && num_players <= 16);

    let handle = PlayerHandle::new(handle_val);

    let is_valid_player = handle.is_valid_player_for(num_players);
    let is_spectator = handle.is_spectator_for(num_players);

    // A handle is either a valid player OR a spectator, never both
    kani::assert(
        is_valid_player != is_spectator || handle_val >= num_players,
        "Handle should be player XOR spectator",
    );

    if handle_val < num_players {
        kani::assert(
            is_valid_player,
            "Handle < num_players should be valid player",
        );
        kani::assert(
            !is_spectator,
            "Handle < num_players should not be spectator",
        );
    } else {
        kani::assert(
            !is_valid_player,
            "Handle >= num_players should not be valid player",
        );
        kani::assert(is_spectator, "Handle >= num_players should be spectator");
    }
}
