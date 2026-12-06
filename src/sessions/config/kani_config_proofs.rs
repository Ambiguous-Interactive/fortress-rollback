//! Kani proofs for `InputQueueConfig` validation.
//!
//! Moved out of `sessions/config.rs` as a behavior-preserving module
//! split (#593). The module path is unchanged.

use super::*;

/// Proof: validate() accepts all queue_length >= 2.
///
/// Verifies that InputQueueConfig.validate() returns Ok for any queue_length >= 2
/// and Err for queue_length < 2.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Queue length validation correctness
/// - Related: proof_validate_boundary_at_two, proof_all_presets_valid
#[kani::proof]
#[kani::unwind(2)]
fn proof_validate_accepts_valid_queue_lengths() {
    let queue_length: usize = kani::any();
    // Focus on boundary region for tractability
    kani::assume(queue_length <= 512);

    let config = InputQueueConfig { queue_length };
    let result = config.validate();

    if queue_length >= 2 {
        kani::assert(result.is_ok(), "validate() should accept queue_length >= 2");
    } else {
        kani::assert(result.is_err(), "validate() should reject queue_length < 2");
    }
}

/// Proof: validate() boundary condition at queue_length = 2.
///
/// Specifically verifies the minimum valid queue_length.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Boundary condition at minimum queue length
/// - Related: proof_validate_accepts_valid_queue_lengths
#[kani::proof]
#[kani::unwind(2)]
fn proof_validate_boundary_at_two() {
    // queue_length = 1 should fail
    let config_one = InputQueueConfig { queue_length: 1 };
    kani::assert(
        config_one.validate().is_err(),
        "queue_length=1 should be invalid",
    );

    // queue_length = 2 should succeed
    let config_two = InputQueueConfig { queue_length: 2 };
    kani::assert(
        config_two.validate().is_ok(),
        "queue_length=2 should be valid",
    );
}

/// Proof: validate_frame_delay() enforces frame_delay < queue_length.
///
/// Verifies that validate_frame_delay returns Ok when frame_delay < queue_length
/// and Err when frame_delay >= queue_length.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Frame delay validation constraint
/// - Related: proof_max_frame_delay_is_valid_delay, proof_max_frame_delay_derivation
#[kani::proof]
#[kani::unwind(10)]
fn proof_validate_frame_delay_constraint() {
    let queue_length: usize = kani::any();
    let frame_delay: usize = kani::any();

    // Keep bounds tractable
    kani::assume(queue_length >= 2 && queue_length <= 256);
    kani::assume(frame_delay <= 256);

    let config = InputQueueConfig { queue_length };
    let result = config.validate_frame_delay(frame_delay);

    if frame_delay < queue_length {
        kani::assert(
            result.is_ok(),
            "validate_frame_delay should accept delay < queue_length",
        );
    } else {
        kani::assert(
            result.is_err(),
            "validate_frame_delay should reject delay >= queue_length",
        );
    }
}

/// Proof: max_frame_delay() returns queue_length - 1 (with saturation).
///
/// Verifies that max_frame_delay() correctly computes queue_length - 1,
/// using saturating_sub to handle the edge case of queue_length = 0.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Max frame delay derivation correctness
/// - Related: proof_max_frame_delay_is_valid_delay, proof_validate_frame_delay_constraint
#[kani::proof]
#[kani::unwind(2)]
fn proof_max_frame_delay_derivation() {
    let queue_length: usize = kani::any();
    kani::assume(queue_length <= 512);

    let config = InputQueueConfig { queue_length };
    let max_delay = config.max_frame_delay();

    // Should be queue_length - 1, or 0 if queue_length is 0
    let expected = queue_length.saturating_sub(1);
    kani::assert(
        max_delay == expected,
        "max_frame_delay should equal queue_length.saturating_sub(1)",
    );
}

/// Proof: max_frame_delay() is always a valid frame_delay.
///
/// Verifies that validate_frame_delay(max_frame_delay()) always succeeds
/// for valid configurations (queue_length >= 2).
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Max delay is always valid for valid configs
/// - Related: proof_max_frame_delay_derivation, proof_validate_frame_delay_constraint
#[kani::proof]
#[kani::unwind(2)]
fn proof_max_frame_delay_is_valid_delay() {
    let queue_length: usize = kani::any();
    kani::assume(queue_length >= 2 && queue_length <= 256);

    let config = InputQueueConfig { queue_length };
    let max_delay = config.max_frame_delay();
    let result = config.validate_frame_delay(max_delay);

    kani::assert(
        result.is_ok(),
        "max_frame_delay() should always be a valid frame_delay for valid configs",
    );
}

/// Proof: All presets are valid configurations.
///
/// Verifies that standard(), high_latency(), and minimal() presets
/// all pass validate().
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: All factory presets pass validation
/// - Related: proof_preset_values, proof_validate_accepts_valid_queue_lengths
#[kani::proof]
#[kani::unwind(2)]
fn proof_all_presets_valid() {
    let standard = InputQueueConfig::standard();
    let high_latency = InputQueueConfig::high_latency();
    let minimal = InputQueueConfig::minimal();

    kani::assert(
        standard.validate().is_ok(),
        "standard() preset should be valid",
    );
    kani::assert(
        high_latency.validate().is_ok(),
        "high_latency() preset should be valid",
    );
    kani::assert(
        minimal.validate().is_ok(),
        "minimal() preset should be valid",
    );
}

/// Proof: Presets have correct queue_length values.
///
/// Verifies that preset implementations return their expected values.
/// Note: `standard()` uses `INPUT_QUEUE_LENGTH` which varies between
/// Kani (8) and production (128) builds. The other presets use
/// hardcoded values that don't change.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Preset queue length values match specifications
/// - Related: proof_all_presets_valid
#[kani::proof]
#[kani::unwind(2)]
fn proof_preset_values() {
    let standard = InputQueueConfig::standard();
    let high_latency = InputQueueConfig::high_latency();
    let minimal = InputQueueConfig::minimal();

    // standard() uses Self::default() which returns INPUT_QUEUE_LENGTH
    kani::assert(
        standard.queue_length == INPUT_QUEUE_LENGTH,
        "standard() should have queue_length=INPUT_QUEUE_LENGTH",
    );
    // high_latency() returns a hardcoded value
    kani::assert(
        high_latency.queue_length == 256,
        "high_latency() should have queue_length=256",
    );
    // minimal() returns a hardcoded value
    kani::assert(
        minimal.queue_length == 32,
        "minimal() should have queue_length=32",
    );
}
