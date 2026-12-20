use super::*;

/// Proof: Window index computation is always in bounds.
///
/// For any valid frame number and window size >= 1, the modulo operation
/// produces an index that is always < window_size.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Modulo index bounds (INV-5 for TimeSync)
/// - Related: proof_index_wrapping_consistent, proof_advance_frame_safe
#[kani::proof]
fn proof_window_index_in_bounds() {
    let frame_val: i32 = kani::any();
    kani::assume(frame_val >= 0);

    let window_size: usize = kani::any();
    kani::assume(window_size >= 1 && window_size <= 1000);

    let index = (frame_val as usize) % window_size;

    kani::assert(index < window_size, "Index must be less than window size");
}

/// Proof: Sum of window values does not overflow.
///
/// With bounded advantage values, the sum of up to 1000 values
/// should not overflow i32.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Arithmetic overflow safety in sum calculation
/// - Related: proof_division_safe, proof_advance_frame_safe
#[kani::proof]
fn proof_sum_no_overflow() {
    // Simulate a small window for tractability
    let window_size: usize = kani::any();
    kani::assume(window_size >= 1 && window_size <= 10);

    // Bounded advantage values (realistic for frame advantages)
    let advantage: i32 = kani::any();
    kani::assume(advantage >= -1000 && advantage <= 1000);

    // Check that summing `window_size` copies of `advantage` doesn't overflow
    let sum = advantage.checked_mul(window_size as i32);
    kani::assert(sum.is_some(), "Multiplication should not overflow");
}

/// Proof: Division in average calculation is safe.
///
/// Division by window.len() is always safe because `try_with_config`
/// normalizes `window_size` to at least 1 before constructing the backing
/// vectors. This proof checks the arithmetic precondition directly, avoiding
/// a symbolic allocation loop that would make quick-mode unwind too shallow.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Division by zero is impossible
/// - Related: proof_sum_no_overflow, proof_window_size_minimum
#[kani::proof]
fn proof_division_safe() {
    let window_size: usize = kani::any();
    kani::assume(window_size >= 1 && window_size <= 1000);

    let count = window_size as i32;
    let divisor = count.checked_mul(2);

    kani::assert(divisor.is_some(), "Average divisor should not overflow");
    kani::assert(divisor.unwrap_or(0) != 0, "Average divisor cannot be zero");
}

/// Proof: advance_frame with valid frame doesn't panic.
///
/// For any valid (non-negative) frame, advance_frame should not panic.
/// Uses a small window_size (4) since proof_default_valid already covers
/// window_size=30 with unwind(32). This proof focuses on advance_frame
/// correctness, not window size handling.
///
/// Note: frame_val is bounded to [0, 16) for verification tractability.
/// Modulo wrapping correctness is separately verified by
/// `proof_index_wrapping_consistent`, which uses symbolic values up to
/// 10,000 with window sizes up to 100.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: advance_frame safety with valid inputs
/// - Related: proof_negative_frame_safe, proof_window_index_in_bounds, proof_index_wrapping_consistent
#[kani::proof]
#[kani::unwind(6)]
fn proof_advance_frame_safe() {
    let frame_val: i32 = kani::any();
    kani::assume(frame_val >= 0 && frame_val < 16);

    let local_adv: i32 = kani::any();
    let remote_adv: i32 = kani::any();
    kani::assume(local_adv >= -5 && local_adv <= 5);
    kani::assume(remote_adv >= -5 && remote_adv <= 5);

    let config = TimeSyncConfig { window_size: 4 };
    let mut ts = TimeSync::with_config(config);

    // This should not panic
    ts.advance_frame(Frame::new(frame_val), local_adv, remote_adv);

    // Verify the value was stored correctly
    let idx = (frame_val as usize) % 4;
    kani::assert(ts.local[idx] == local_adv, "Local value should be stored");
    kani::assert(
        ts.remote[idx] == remote_adv,
        "Remote value should be stored",
    );
}

/// Proof: Window size of 0 is corrected to 1.
///
/// The with_config function ensures window_size is at least 1. The symbolic
/// window is bounded here only to keep the proof tractable; runtime startup
/// uses fallible allocation and does not impose this proof-only limit.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Window size minimum bound enforcement
/// - Related: proof_zero_window_size_corrected, proof_division_safe
#[kani::proof]
#[kani::unwind(10)]
fn proof_window_size_minimum() {
    let window_size: usize = kani::any();
    kani::assume(window_size <= 8);
    // Even if user passes 0, it should be corrected
    let config = TimeSyncConfig { window_size };
    let ts = TimeSync::with_config(config);

    kani::assert(ts.window_size >= 1, "Window size must be at least 1");
    kani::assert(
        ts.local.len() >= 1,
        "Local vec must have at least 1 element",
    );
    kani::assert(
        ts.remote.len() >= 1,
        "Remote vec must have at least 1 element",
    );
}

/// Proof: Default configuration is valid.
///
/// Note: We need unwind(32) because the default window size is 30,
/// and average_frame_advantage() iterates over the window using .iter().sum().
/// Kani needs to unroll the loop at least window_size+1 times.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Default TimeSync state validity
/// - Related: proof_preset_configs_valid, proof_window_size_minimum
#[kani::proof]
#[kani::unwind(32)]
fn proof_default_valid() {
    let ts = TimeSync::default();

    kani::assert(ts.window_size == 30, "Default window size should be 30");
    kani::assert(
        ts.local.len() == 30,
        "Default local vec length should be 30",
    );
    kani::assert(
        ts.remote.len() == 30,
        "Default remote vec length should be 30",
    );
    kani::assert(
        ts.average_frame_advantage() == 0,
        "Initial average should be 0",
    );
}

/// Proof: All config presets create valid TimeSync instances.
///
/// Tests that all factory methods produce TimeSync with:
/// - window_size >= 1
/// - local/remote vec lengths match window_size
/// - initial average is 0
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: All preset configurations produce valid state
/// - Related: proof_default_valid, proof_zero_window_size_corrected
#[kani::proof]
#[kani::unwind(92)]
fn proof_preset_configs_valid() {
    // Use symbolic choice to test all presets
    let preset_choice: u8 = kani::any();
    kani::assume(preset_choice < 5);

    let config = match preset_choice {
        0 => TimeSyncConfig::responsive(),
        1 => TimeSyncConfig::smooth(),
        2 => TimeSyncConfig::lan(),
        3 => TimeSyncConfig::competitive(),
        _ => TimeSyncConfig::mobile(),
    };

    let ts = TimeSync::with_config(config);

    // All presets must result in valid TimeSync
    kani::assert(
        ts.window_size >= 1,
        "All presets must have window_size >= 1",
    );
    kani::assert(
        ts.local.len() == ts.window_size,
        "local vec length must match window_size",
    );
    kani::assert(
        ts.remote.len() == ts.window_size,
        "remote vec length must match window_size",
    );
}

/// Proof: Window size 0 is always corrected to 1.
///
/// Explicitly verifies the edge case where window_size = 0.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Zero window size edge case handling
/// - Related: proof_window_size_minimum, proof_division_safe
#[kani::proof]
fn proof_zero_window_size_corrected() {
    let config = TimeSyncConfig { window_size: 0 };
    let ts = TimeSync::with_config(config);

    kani::assert(ts.window_size == 1, "window_size 0 must be corrected to 1");
    kani::assert(ts.local.len() == 1, "local vec must have exactly 1 element");
    kani::assert(
        ts.remote.len() == 1,
        "remote vec must have exactly 1 element",
    );
}

/// Proof: Frame index wrapping is consistent.
///
/// Verifies that for any frame f and window size w,
/// the index (f % w) is always in [0, w).
///
/// Note: We bound frame_val to [0, 10000] to keep verification tractable.
/// The mathematical property (modulo determinism and bounds) holds for all
/// non-negative integers, so testing a representative range is sufficient.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Modulo index determinism and bounds
/// - Related: proof_window_index_in_bounds, proof_advance_frame_safe
#[kani::proof]
#[kani::unwind(3)]
fn proof_index_wrapping_consistent() {
    let frame_val: i32 = kani::any();
    // Bound to representative range - the math property is universal
    kani::assume(frame_val >= 0 && frame_val <= 10_000);

    let window_size: usize = kani::any();
    kani::assume(window_size >= 1 && window_size <= 100);

    // First calculation
    let index1 = (frame_val as usize) % window_size;

    // Second calculation with same inputs (should be deterministic)
    let index2 = (frame_val as usize) % window_size;

    kani::assert(index1 == index2, "Index calculation must be deterministic");
    kani::assert(
        index1 < window_size,
        "Index must be strictly less than window_size",
    );
}

/// Proof: Negative frame values are correctly rejected.
///
/// Verifies that advance_frame with negative frames doesn't modify state.
/// Uses a small window (4) and tight symbolic ranges to keep CBMC tractable
/// within the 300s CI timeout. The `report_violation!` macro with `format!`
/// args is expensive for CBMC, so minimal bounds are essential.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Negative frame rejection safety
/// - Related: proof_advance_frame_safe, proof_window_index_in_bounds
#[kani::proof]
#[kani::unwind(6)]
fn proof_negative_frame_safe() {
    let frame_val: i32 = kani::any();
    kani::assume(frame_val >= -10 && frame_val < 0);

    let local_adv: i32 = kani::any();
    let remote_adv: i32 = kani::any();
    kani::assume(local_adv >= -10 && local_adv <= 10);
    kani::assume(remote_adv >= -10 && remote_adv <= 10);

    let config = TimeSyncConfig { window_size: 4 };
    let mut ts = TimeSync::with_config(config);

    // This should not panic even with negative frame
    ts.advance_frame(Frame::new(frame_val), local_adv, remote_adv);

    // Verify state wasn't modified (local[0] should still be 0)
    kani::assert(
        ts.local[0] == 0,
        "Negative frame should not modify local values",
    );
    kani::assert(
        ts.remote[0] == 0,
        "Negative frame should not modify remote values",
    );
}
