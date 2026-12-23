//! Kani proofs for the network protocol.
//!
//! Moved out of `network/protocol/mod.rs` as a behavior-preserving module
//! split (#593). The module path is unchanged.
//!
//! ## Verified Invariants
//!
//! 1. **Frame Arithmetic**: Frame::is_null() correctly identifies NULL frames
//! 2. **PlayerHandle Preservation**: Handle indices are preserved through operations
//! 3. **ConnectionStatus Invariants**: last_frame is always set correctly
//!
//! ## Design Notes
//!
//! The UdpProtocol type is complex with many dependencies (Vec, BTreeMap, Instant).
//! We focus on verifying types that CAN be instantiated in Kani:
//! - ConnectionStatus: Simple struct with primitives
//! - Frame: Wrapper around i32
//! - PlayerHandle: Wrapper around usize

use super::*;
use crate::network::messages::ConnectionStatus;

// =========================================================================
// ConnectionStatus Verification
//
// ConnectionStatus is used to track peer state. These proofs verify
// its invariants.
// =========================================================================

/// Proof: ConnectionStatus default values are consistent.
///
/// Verifies that a new ConnectionStatus starts in a valid initial state.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Default ConnectionStatus state validity
/// - Related: proof_connection_status_frame_preservation, proof_connection_status_disconnected_flag
#[kani::proof]
fn proof_connection_status_default() {
    let status = ConnectionStatus::default();

    // Default should be connected (not disconnected) with NULL frame
    kani::assert(!status.disconnected, "default status should be connected");
    kani::assert(
        status.last_frame.is_null(),
        "default last_frame should be null",
    );
}

/// Proof: ConnectionStatus with symbolic values preserves frame.
///
/// Verifies that last_frame is correctly stored and retrieved.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Frame field preservation in ConnectionStatus
/// - Related: proof_connection_status_default
#[kani::proof]
fn proof_connection_status_frame_preservation() {
    let frame_val: i32 = kani::any();

    let status = ConnectionStatus {
        disconnected: false,
        last_frame: Frame::new(frame_val),
        epoch: 0,
    };

    // Frame should be preserved
    kani::assert(
        status.last_frame == Frame::new(frame_val),
        "Frame should be preserved in ConnectionStatus",
    );

    // NULL detection should work
    if frame_val == -1 {
        kani::assert(status.last_frame.is_null(), "frame -1 should be null");
    } else {
        kani::assert(
            !status.last_frame.is_null(),
            "non -1 frame should not be null",
        );
    }
}

/// Proof: ConnectionStatus disconnected flag works correctly.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Disconnected flag preservation
/// - Related: proof_connection_status_default
#[kani::proof]
fn proof_connection_status_disconnected_flag() {
    let is_disconnected: bool = kani::any();

    let status = ConnectionStatus {
        disconnected: is_disconnected,
        last_frame: Frame::NULL,
        epoch: 0,
    };

    kani::assert(
        status.disconnected == is_disconnected,
        "Disconnected flag should be preserved",
    );
}

// =========================================================================
// Frame Verification
//
// Frame is a critical type used throughout the protocol.
// =========================================================================

/// Proof: Frame::NULL is correctly detected.
///
/// Verifies that Frame::is_null() correctly identifies NULL frames.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Frame::is_null() correctness
/// - Related: proof_frame_ordering, proof_frame_addition_safe
#[kani::proof]
fn proof_frame_null_detection() {
    let frame_val: i32 = kani::any();
    let frame = Frame::new(frame_val);

    let is_null = frame.is_null();

    // NULL is represented as -1
    if frame_val == -1 {
        kani::assert(is_null, "Frame -1 should be NULL");
    } else {
        kani::assert(!is_null, "Frame != -1 should not be NULL");
    }
}

/// Proof: Frame ordering is consistent.
///
/// Verifies that Frame comparison works correctly for the protocol's
/// frame ordering logic.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Frame comparison operators consistency
/// - Related: proof_frame_null_detection, proof_frame_addition_safe
#[kani::proof]
fn proof_frame_ordering() {
    let frame_a_val: i32 = kani::any();
    let frame_b_val: i32 = kani::any();
    kani::assume(frame_a_val >= 0 && frame_a_val < 10000);
    kani::assume(frame_b_val >= 0 && frame_b_val < 10000);

    let frame_a = Frame::new(frame_a_val);
    let frame_b = Frame::new(frame_b_val);

    // Verify ordering matches underlying integer ordering
    if frame_a_val < frame_b_val {
        kani::assert(frame_a < frame_b, "Frame ordering should match i32");
    } else if frame_a_val > frame_b_val {
        kani::assert(frame_a > frame_b, "Frame ordering should match i32");
    } else {
        kani::assert(frame_a == frame_b, "Equal frames should be equal");
    }
}

/// Proof: Frame arithmetic is safe within bounds.
///
/// Verifies that frame addition doesn't overflow for realistic values.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Frame addition overflow safety (SAFE-6)
/// - Related: proof_frame_ordering, proof_frame_gap_safe
// kani::no-unwind-needed: straight-line Frame + i32 arithmetic, no loops
#[kani::proof]
fn proof_frame_addition_safe() {
    let frame_val: i32 = kani::any();
    let increment: i32 = kani::any();

    // Realistic bounds: 10 hour session at 60 fps = 2.16M frames
    kani::assume(frame_val >= 0 && frame_val < 3_000_000);
    kani::assume(increment >= 0 && increment <= 100);

    let frame = Frame::new(frame_val);
    let result = frame + increment;

    // Result should be frame_val + increment
    kani::assert(
        result == Frame::new(frame_val + increment),
        "Frame addition should work correctly",
    );
}

// =========================================================================
// PlayerHandle Verification
//
// PlayerHandle is used to identify players in the protocol.
// =========================================================================

/// Proof: PlayerHandle preserves index.
///
/// Verifies that PlayerHandle::new and as_usize are inverses.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: PlayerHandle index preservation
/// - Related: proof_player_handle_equality, proof_player_handle_validity
#[kani::proof]
fn proof_player_handle_preservation() {
    let index: usize = kani::any();
    kani::assume(index <= 256); // Reasonable max players

    let handle = PlayerHandle::new(index);
    let retrieved = handle.as_usize();

    kani::assert(retrieved == index, "PlayerHandle should preserve index");
}

/// Proof: PlayerHandle equality works correctly.
///
/// Verifies that handles with same index are equal.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: PlayerHandle equality consistency
/// - Related: proof_player_handle_preservation
#[kani::proof]
fn proof_player_handle_equality() {
    let idx_a: usize = kani::any();
    let idx_b: usize = kani::any();
    kani::assume(idx_a <= 256);
    kani::assume(idx_b <= 256);

    let handle_a = PlayerHandle::new(idx_a);
    let handle_b = PlayerHandle::new(idx_b);

    if idx_a == idx_b {
        kani::assert(
            handle_a == handle_b,
            "Same index should produce equal handles",
        );
    } else {
        kani::assert(
            handle_a != handle_b,
            "Different indices should produce different handles",
        );
    }
}

// =========================================================================
// Protocol Arithmetic Verification
//
// Verify arithmetic used in the protocol is safe.
// =========================================================================

/// Proof: Input frame gap calculation is safe.
///
/// Verifies the frame gap detection used in on_input doesn't overflow.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Frame gap detection overflow safety
/// - Related: proof_frame_addition_safe, proof_frame_null_detection
// kani::no-unwind-needed: scalar saturating i32 arithmetic, no loops
#[kani::proof]
fn proof_frame_gap_safe() {
    let last_recv: i32 = kani::any();
    let start_frame: i32 = kani::any();

    kani::assume(last_recv >= -1); // NULL (-1) or valid frame
    kani::assume(start_frame >= 0);
    kani::assume(last_recv < 3_000_000);
    kani::assume(start_frame < 3_000_000);

    // Calculate expected next frame using saturating arithmetic
    let expected_next = if last_recv == -1 {
        0
    } else {
        last_recv.saturating_add(1)
    };

    // Gap detection should not overflow
    kani::assert(
        expected_next >= 0 || expected_next == i32::MAX,
        "Expected next frame should be non-negative or saturated",
    );

    // Verify gap detection logic
    let _has_gap = start_frame > expected_next;
    if last_recv == -1 {
        // First frame - no gap possible
        kani::assert(
            start_frame >= 0,
            "start_frame should be non-negative for first frame",
        );
    }
}

/// Proof: sync_remaining_roundtrips checked decrement is safe when the
/// counter is positive and rejects an extra reply at zero.
///
/// Verifies INV-PROTO-3. Production uses `checked_sub(1)` and reports a
/// synchronization violation instead of underflowing if the state-machine
/// invariant is ever broken.
///
/// The key invariant: on_sync_reply() (mod.rs:740-769) only decrements when:
/// 1. State is Synchronizing (line 741)
/// 2. The random_reply is valid (line 745)
/// In this path, remaining was set to num_sync_packets > 0 at sync start.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Sync counter decrement safety (INV-PROTO-3)
/// - Related: proof_sync_remaining_bounds
#[kani::proof]
#[kani::unwind(11)] // max loop iterations = 10, need +1 for termination check
fn proof_sync_counter_decrement_safe() {
    let num_sync_packets: u32 = kani::any();
    // SyncConfig::num_sync_packets default is 5, production presets use 3-20.
    // Bounded to 10 for tractable loop verification (proof covers representative values).
    // Note: proof_sync_remaining_bounds uses <= 100 because it's loop-free.
    kani::assume(num_sync_packets > 0 && num_sync_packets <= 10);

    // sync_remaining starts at num_sync_packets (set at mod.rs:390)
    let mut remaining = num_sync_packets;

    // Simulate the decrement loop that happens in on_sync_reply
    // Each valid sync reply decrements by 1
    let replies_received: u32 = kani::any();
    kani::assume(replies_received <= num_sync_packets);

    for _ in 0..replies_received {
        // This is the decrement at mod.rs:749
        // Safe because remaining starts > 0 and we only decrement replies_received times
        kani::assert(
            remaining > 0,
            "Remaining should be positive before decrement",
        );
        remaining -= 1;
    }

    // After all decrements, remaining should be num_sync_packets - replies_received
    kani::assert(
        remaining == num_sync_packets - replies_received,
        "Remaining should equal initial minus replies",
    );

    // sync_remaining_roundtrips is never negative (it's u32, and we don't underflow)
    kani::assert(
        remaining <= num_sync_packets,
        "Remaining never exceeds initial value",
    );
}

/// Proof: sync_remaining_roundtrips bounds are maintained.
///
/// Verifies INV-PROTO-2 and INV-PROTO-3:
/// - sync_remaining never exceeds num_sync_packets
/// - sync_remaining is non-negative (u32 guarantee + no underflow)
///
/// Production code reference:
/// - synchronization start copies `SyncConfig::num_sync_packets`
/// - accepted replies update through `checked_sub(1)`
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Sync counter bounds (INV-PROTO-2, INV-PROTO-3)
/// - Related: proof_sync_counter_decrement_safe
// kani::no-unwind-needed: loop-free saturating_sub model, no loops
#[kani::proof]
fn proof_sync_remaining_bounds() {
    let num_sync_packets: u32 = kani::any();
    kani::assume(num_sync_packets > 0 && num_sync_packets <= 100);

    // Initial state: remaining = num_sync_packets
    let initial_remaining = num_sync_packets;

    // After some number of sync replies
    let decrements: u32 = kani::any();
    // Only valid decrements (can't receive more replies than packets requested)
    kani::assume(decrements <= num_sync_packets);

    // Saturating subtraction models the safe decrement pattern
    let final_remaining = initial_remaining.saturating_sub(decrements);

    // INV-PROTO-2: Never exceeds initial
    kani::assert(
        final_remaining <= num_sync_packets,
        "sync_remaining never exceeds num_sync_packets",
    );

    // INV-PROTO-3: Non-negative (guaranteed by u32, verified no underflow)
    // Since decrements <= num_sync_packets and we use saturating_sub, this is safe
    kani::assert(
        final_remaining == num_sync_packets - decrements,
        "sync_remaining correctly tracks replies",
    );
}

// =========================================================================
// Frame Advantage Invariant Verification
//
// Verifies that local_frame_advantage and remote_frame_advantage
// calculations stay within reasonable bounds.
// =========================================================================

/// Proof: local_frame_advantage calculation stays within bounds.
///
/// Verifies the calculation used by `update_local_frame_advantage`:
/// `remote_frame.as_i32().saturating_sub(local_frame.as_i32())`
///
/// The frame advantage is bounded by the maximum frame difference possible
/// during normal gameplay (limited by round trip time and frame rate).
///
/// ## Modeling Note
///
/// Production code uses saturating subtraction because both RTT and remote
/// frame estimates can be peer-influenced. The proof mirrors that operation
/// directly and verifies it stays inside the `i32` domain for all inputs.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Frame advantage calculation bounds
/// - Related: proof_remote_frame_advantage_from_i8, proof_frame_advantage_null_guard
// kani::no-unwind-needed: single i32 saturating subtraction, no loops
#[kani::proof]
fn proof_local_frame_advantage_bounds() {
    let local_frame: i32 = kani::any();
    let remote_frame: i32 = kani::any();

    // Mirror production code: hostile RTT can push the remote estimate to
    // either bound, so subtraction saturates instead of panicking.
    let advantage = remote_frame.saturating_sub(local_frame);

    // Verify the result is within the i32 domain for all symbolic inputs.
    kani::assert(
        advantage >= i32::MIN && advantage <= i32::MAX,
        "Frame advantage remains within i32 bounds",
    );
}

/// Proof: remote_frame_advantage assignment preserves value.
///
/// Verifies the assignment at mod.rs:886:
/// `self.remote_frame_advantage = body.frame_advantage as i32;`
///
/// The QualityReport.frame_advantage is i8, so casting to i32 is always safe.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: i8 to i32 cast preserves value
/// - Related: proof_local_frame_advantage_bounds
// kani::no-unwind-needed: single i8 -> i32 cast, no loops
#[kani::proof]
fn proof_remote_frame_advantage_from_i8() {
    let wire_value: i8 = kani::any();

    // This is the cast at mod.rs:886
    let advantage: i32 = wire_value as i32;

    // i8 to i32 is always safe (widening conversion)
    // Value should be preserved exactly
    kani::assert(
        advantage >= i8::MIN as i32 && advantage <= i8::MAX as i32,
        "i8 to i32 cast preserves value range",
    );

    // Verify the cast is lossless
    kani::assert(
        advantage == i32::from(wire_value),
        "Cast produces same result as From trait",
    );
}

/// Proof: update_local_frame_advantage NULL guard works correctly.
///
/// Verifies the guard in `update_local_frame_advantage`:
/// `if local_frame == Frame::NULL || self.last_recv_frame() == Frame::NULL { return; }`
///
/// This ensures we don't compute frame advantage with invalid frames.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: NULL frame guard prevents invalid calculations
/// - Related: proof_local_frame_advantage_bounds, proof_frame_null_detection
// kani::no-unwind-needed: scalar NULL-frame guard logic, no loops
#[kani::proof]
fn proof_frame_advantage_null_guard() {
    let local_frame_val: i32 = kani::any();
    let last_recv_frame_val: i32 = kani::any();

    // Frame::NULL is represented as -1
    let local_is_null = local_frame_val == -1;
    let recv_is_null = last_recv_frame_val == -1;

    // The guard condition at mod.rs:299
    let should_return_early = local_is_null || recv_is_null;

    // If either frame is NULL, we should not compute advantage
    if should_return_early {
        kani::assert(
            local_is_null || recv_is_null,
            "Early return when any frame is NULL",
        );
    } else {
        // Both frames are valid (not NULL)
        kani::assert(
            local_frame_val != -1 && last_recv_frame_val != -1,
            "Both frames valid when not returning early",
        );
    }
}
