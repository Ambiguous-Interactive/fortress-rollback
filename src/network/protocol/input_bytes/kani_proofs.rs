use super::*;

// =========================================================================
// InputBytes Direct Construction and Field Access
//
// These proofs verify that InputBytes correctly stores and preserves data.
// =========================================================================

/// Proof: InputBytes construction preserves frame.
///
/// Verifies that constructing InputBytes with a frame value correctly stores it.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Frame field preservation during construction
/// - Related: proof_clone_preserves_frame, proof_null_frame_detection
#[kani::proof]
fn proof_input_bytes_frame_preserved() {
    let frame_val: i32 = kani::any();
    let frame = Frame::new(frame_val);

    let input_bytes = InputBytes {
        frame,
        bytes: Vec::new(),
    };

    // Frame should be preserved
    kani::assert(
        input_bytes.frame == frame,
        "InputBytes should preserve frame",
    );

    // NULL detection should work on the stored frame
    if frame_val == -1 {
        kani::assert(input_bytes.frame.is_null(), "Frame -1 should be NULL");
    } else {
        kani::assert(
            !input_bytes.frame.is_null(),
            "non -1 frame should not be null",
        );
    }
}

/// Proof: InputBytes construction with symbolic bytes.
///
/// Verifies that InputBytes correctly stores bytes with various lengths.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Bytes field preservation during construction
/// - Related: proof_clone_preserves_bytes, proof_empty_input_bytes_valid
#[kani::proof]
#[kani::unwind(10)]
fn proof_input_bytes_stores_bytes() {
    let len: usize = kani::any();
    kani::assume(len <= 8); // Keep tractable

    let bytes = vec![0u8; len];
    let input_bytes = InputBytes {
        frame: Frame::NULL,
        bytes,
    };

    // Bytes length should be preserved
    kani::assert(
        input_bytes.bytes.len() == len,
        "InputBytes should preserve bytes length",
    );

    // Empty bytes check should work
    kani::assert(
        input_bytes.bytes.is_empty() == (len == 0),
        "is_empty should match length",
    );
}

// =========================================================================
// Clone Verification
//
// These proofs verify that cloning InputBytes preserves all fields.
// =========================================================================

/// Proof: Clone preserves frame value.
///
/// Verifies that cloning InputBytes preserves the frame field.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Clone correctness for frame field
/// - Related: proof_input_bytes_frame_preserved, proof_clone_preserves_bytes
#[kani::proof]
fn proof_clone_preserves_frame() {
    let frame_val: i32 = kani::any();
    let frame = Frame::new(frame_val);

    let input_bytes = InputBytes {
        frame,
        bytes: Vec::new(),
    };

    let cloned = input_bytes.clone();

    kani::assert(cloned.frame == frame, "Cloned frame should equal original");
    kani::assert(
        cloned.frame == input_bytes.frame,
        "Cloned frame should match source",
    );
}

/// Proof: Clone preserves bytes.
///
/// Verifies that cloning InputBytes creates a deep copy of bytes.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Clone correctness for bytes field
/// - Related: proof_clone_preserves_frame, proof_clone_is_independent
#[kani::proof]
#[kani::unwind(10)]
fn proof_clone_preserves_bytes() {
    let len: usize = kani::any();
    kani::assume(len <= 8);

    // Create with symbolic byte values
    let byte_val: u8 = kani::any();
    let bytes = vec![byte_val; len];
    let input_bytes = InputBytes {
        frame: Frame::NULL,
        bytes,
    };

    let cloned = input_bytes.clone();

    // Length should match
    kani::assert(
        cloned.bytes.len() == input_bytes.bytes.len(),
        "Cloned bytes length should match",
    );

    // All byte values should match
    for i in 0..len {
        kani::assert(
            cloned.bytes[i] == input_bytes.bytes[i],
            "Cloned byte values should match",
        );
    }
}

/// Proof: Clone creates independent copy.
///
/// Verifies that cloned InputBytes is independent (modifying one doesn't affect other).
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Clone independence (deep copy semantics)
/// - Related: proof_clone_preserves_bytes
#[kani::proof]
#[kani::unwind(5)]
fn proof_clone_is_independent() {
    let frame = Frame::new(100);
    let bytes = vec![1u8, 2, 3];

    let input_bytes = InputBytes { frame, bytes };
    let mut cloned = input_bytes.clone();

    // Record original values before modification
    let original_frame = input_bytes.frame;
    let original_len = input_bytes.bytes.len();

    // Modify the clone
    cloned.frame = Frame::new(999);
    cloned.bytes.push(42);

    // Original should be unchanged (independence verified)
    kani::assert(
        input_bytes.frame == original_frame,
        "Original frame unchanged after modifying clone",
    );
    kani::assert(
        input_bytes.bytes.len() == original_len,
        "Original bytes unchanged after modifying clone",
    );

    // Clone should have the modifications
    kani::assert(cloned.frame == Frame::new(999), "Clone has modified frame");
    kani::assert(
        cloned.bytes.len() == original_len + 1,
        "Clone has modified bytes",
    );
}

// =========================================================================
// Slice Bounds Verification
//
// These proofs verify the arithmetic used in to_player_inputs is safe.
// =========================================================================

/// Proof: Player byte slice bounds are valid.
///
/// Verifies that start..end ranges for player slices are always within bounds
/// when bytes.len() is divisible by num_players.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Slice bounds safety in to_player_inputs
/// - Related: proof_divisibility_check
// kani::no-unwind-needed: vec![0u8; n] memset + scalar index check, no per-element loop
#[kani::proof]
fn proof_player_slice_bounds_valid() {
    let total_bytes: usize = kani::any();
    let num_players: usize = kani::any();

    // Preconditions from to_player_inputs validation
    kani::assume(num_players > 0);
    kani::assume(num_players <= 16);
    kani::assume(total_bytes <= 256);
    kani::assume(total_bytes % num_players == 0);

    let size_per_player = total_bytes / num_players;

    // Create InputBytes with these dimensions
    let input_bytes = InputBytes {
        frame: Frame::NULL,
        bytes: vec![0u8; total_bytes],
    };

    // Verify all player ranges are valid
    let player: usize = kani::any();
    kani::assume(player < num_players);

    let range =
        match InputBytes::player_byte_range(player, size_per_player, input_bytes.bytes.len()) {
            Ok(range) => range,
            Err(_err) => {
                kani::assert(false, "Checked player byte range should be valid");
                return;
            },
        };

    // Bounds should be valid
    kani::assert(
        range.start <= input_bytes.bytes.len(),
        "Start within bounds",
    );
    kani::assert(range.end <= input_bytes.bytes.len(), "End within bounds");
    kani::assert(range.start <= range.end, "Start <= end");

    // Should be able to slice (get would return Some)
    kani::assert(
        input_bytes.bytes.get(range).is_some(),
        "Slice should be valid",
    );
}

/// Proof: Divisibility check correctly identifies valid/invalid byte lengths.
///
/// Verifies that the modulo check in to_player_inputs works correctly.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Modulo divisibility check correctness
/// - Related: proof_player_slice_bounds_valid
#[kani::proof]
fn proof_divisibility_check() {
    let bytes_len: usize = kani::any();
    let num_players: usize = kani::any();

    kani::assume(num_players > 0);
    kani::assume(bytes_len <= 256);
    kani::assume(num_players <= 16);

    let input_bytes = InputBytes {
        frame: Frame::NULL,
        bytes: vec![0u8; bytes_len],
    };

    let is_divisible = input_bytes.bytes.len() % num_players == 0;

    if is_divisible {
        // Valid: can divide evenly among players
        let size_per_player = input_bytes.bytes.len() / num_players;
        kani::assert(
            size_per_player * num_players == bytes_len,
            "Even division should recover total",
        );
    }
    // If not divisible, to_player_inputs would return empty vec (error case)
}

/// Proof: exact protocol-input decoding rejects zero players.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: malformed player count is rejected before per-player decode
/// - Related: proof_try_to_player_inputs_rejects_non_divisible_lengths
#[kani::proof]
fn proof_try_to_player_inputs_rejects_zero_players() {
    let bytes_len: usize = kani::any();
    kani::assume(bytes_len <= 8);

    let result = InputBytes::player_input_byte_partition_size(bytes_len, 0);
    kani::assert(
        matches!(result, Err(InputBytesDecodeError::ZeroPlayers)),
        "zero players should be rejected",
    );
}

/// Proof: exact protocol-input decoding rejects non-divisible byte lengths.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: malformed byte/player partitioning is rejected atomically
/// - Related: proof_divisibility_check, proof_player_slice_bounds_valid
#[kani::proof]
fn proof_try_to_player_inputs_rejects_non_divisible_lengths() {
    for (byte_len, num_players) in [
        (1_usize, 2_usize),
        (2_usize, 3_usize),
        (5_usize, 4_usize),
        (7_usize, 8_usize),
    ] {
        let result = InputBytes::player_input_byte_partition_size(byte_len, num_players);
        kani::assert(
            matches!(
                result,
                Err(InputBytesDecodeError::ByteLengthNotDivisible { .. })
            ),
            "non-divisible input byte lengths should be rejected",
        );
    }
}

// =========================================================================
// Frame Selection Logic
//
// These proofs verify the frame selection logic used in from_inputs.
// =========================================================================

/// Proof: First non-NULL frame is selected.
///
/// Verifies the frame selection algorithm that picks the first non-NULL frame.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Frame selection logic in from_inputs
/// - Related: proof_null_frame_detection
// kani::no-unwind-needed: two-branch scalar frame selection, no loops
#[kani::proof]
fn proof_first_non_null_frame_selection() {
    let frame_val1: i32 = kani::any();
    let frame_val2: i32 = kani::any();

    let frame1 = Frame::new(frame_val1);
    let frame2 = Frame::new(frame_val2);

    // Simulate the frame selection logic from from_inputs
    let mut result_frame = Frame::NULL;

    // First input
    if result_frame == Frame::NULL && frame1 != Frame::NULL {
        result_frame = frame1;
    }

    // Second input
    if result_frame == Frame::NULL && frame2 != Frame::NULL {
        result_frame = frame2;
    }

    // Verify the selection logic
    if frame1 != Frame::NULL {
        kani::assert(result_frame == frame1, "Should use first non-NULL frame");
    } else if frame2 != Frame::NULL {
        kani::assert(result_frame == frame2, "Should use second if first is NULL");
    } else {
        kani::assert(result_frame.is_null(), "Should be NULL if both are NULL");
    }
}

/// Proof: NULL frame detection is consistent.
///
/// Verifies that Frame::NULL is correctly identified.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Frame::is_null() consistency with value -1
/// - Related: proof_input_bytes_frame_preserved, proof_first_non_null_frame_selection
#[kani::proof]
fn proof_null_frame_detection() {
    let frame_val: i32 = kani::any();
    let frame = Frame::new(frame_val);

    let input_bytes = InputBytes {
        frame,
        bytes: Vec::new(),
    };

    // NULL detection should be consistent
    let is_null = input_bytes.frame.is_null();
    let expected_null = frame_val == -1;

    kani::assert(
        is_null == expected_null,
        "is_null() should match frame value -1",
    );
}

// =========================================================================
// Edge Cases
//
// These proofs verify edge cases and boundary conditions.
// =========================================================================

/// Proof: Empty InputBytes is valid.
///
/// Verifies that InputBytes with empty bytes is a valid state.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Empty bytes edge case handling
/// - Related: proof_input_bytes_stores_bytes
#[kani::proof]
fn proof_empty_input_bytes_valid() {
    let input_bytes = InputBytes {
        frame: Frame::NULL,
        bytes: Vec::new(),
    };

    kani::assert(input_bytes.bytes.is_empty(), "Bytes should be empty");
    kani::assert(input_bytes.frame.is_null(), "Frame should be NULL");
    kani::assert(input_bytes.bytes.len() == 0, "Length should be 0");
}

/// Proof: InputBytes with max frame value.
///
/// Verifies that extreme frame values are handled correctly.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Extreme frame value handling (i32::MAX, i32::MIN)
/// - Related: proof_input_bytes_frame_preserved, proof_null_frame_detection
#[kani::proof]
fn proof_extreme_frame_values() {
    // Test max positive frame
    let max_input = InputBytes {
        frame: Frame::new(i32::MAX),
        bytes: Vec::new(),
    };
    kani::assert(!max_input.frame.is_null(), "max frame should not be null");
    kani::assert(
        max_input.frame == Frame::new(i32::MAX),
        "max frame should equal i32::MAX",
    );

    // Test min negative frame (not NULL)
    let min_input = InputBytes {
        frame: Frame::new(i32::MIN),
        bytes: Vec::new(),
    };
    kani::assert(!min_input.frame.is_null(), "min frame should not be null");

    // Test NULL frame
    let null_input = InputBytes {
        frame: Frame::NULL,
        bytes: Vec::new(),
    };
    kani::assert(null_input.frame.is_null(), "NULL frame should be null");
}
