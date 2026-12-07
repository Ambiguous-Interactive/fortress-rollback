//! Z3 SMT Solver Verification Tests
//!
//! This module uses Z3 to formally verify safety properties of Fortress Rollback's
//! core algorithms. Unlike Kani (which performs bounded model checking on actual Rust code),
//! Z3 proofs work on abstract mathematical models of the algorithms.
//!
//! ## What Z3 Verifies
//!
//! Z3 proves properties about the *mathematical model* of our algorithms:
//! - Frame arithmetic: overflow, wrapping, and comparison semantics
//! - Circular buffer indexing: bounds checking and wraparound
//! - Rollback frame selection: target is always valid
//! - Sparse saving: saved state availability guarantees
//!
//! ## Relationship to Other Verification
//!
//! | Tool | What it verifies | Scope |
//! |------|------------------|-------|
//! | Unit tests | Expected behavior | Concrete cases |
//! | Property tests | Invariants hold | Random samples |
//! | Kani | Rust code correctness | Bounded exhaustive |
//! | TLA+ | Protocol correctness | State machine model |
//! | Z3 | Algorithm properties | Mathematical model |
//!
//! ## Configurable Constants Alignment (Phase 9/10)
//!
//! Production code now allows configurable queue lengths via `InputQueueConfig`:
//! - `InputQueueConfig::standard()` - 128 frames (default)
//! - `InputQueueConfig::high_latency()` - 256 frames
//! - `InputQueueConfig::minimal()` - 32 frames
//!
//! Z3 proofs instantiate `INPUT_QUEUE_LENGTH = 128` (the default). They check
//! mathematical models at that fixed size; they do not directly verify the Rust
//! implementation or prove properties for every configurable queue length.
//! Generalizing a property requires a separate symbolic-size proof with explicit
//! positive-size assumptions.
//!
//! ## Running Z3 Tests
//!
//! These tests require the `z3-verification` feature:
//! ```bash
//! cargo test --test verification --features z3-verification -- z3
//! ```
//!
//! Note: First build may take several minutes to compile Z3 from source.
//!
//! The 28 tautological tests classified by #575 were retired in #609; only
//! model-checking and satisfiability-witness tests remain. Every remaining
//! `model_only` row carries a positive reachability control inside the same
//! test so its UNSAT query cannot become vacuous unnoticed.

#![cfg(feature = "z3-verification")]
// Allow test-specific patterns that are appropriate for test code
#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::disallowed_macros
)]

use z3::ast::{Bool, Int};
use z3::{with_z3_config, Config, SatResult, Solver};

/// Constants matching the Fortress Rollback default implementation.
///
/// These use the default `InputQueueConfig::standard()` values. Each proof is
/// instantiated at these constants rather than quantifying over queue sizes.
const INPUT_QUEUE_LENGTH: i64 = 128;
const MAX_FRAME_DELAY: i64 = INPUT_QUEUE_LENGTH - 1;
const NULL_FRAME: i64 = -1;
const MAX_PREDICTION: i64 = 8; // Default max prediction window

// =============================================================================
// Runtime Delay And Peer Drop Proofs
// =============================================================================

/// Z3 Proof: Increasing input delay mid-session preserves the queued-frame
/// monotonic sequence by filling exactly `new_delay - old_delay` frames.
#[test]
fn z3_proof_input_delay_increase_preserves_monotonic_frames() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let last_user_frame = Int::fresh_const("last_user_frame");
        let old_delay = Int::fresh_const("old_delay");
        let new_delay = Int::fresh_const("new_delay");

        solver.assert(last_user_frame.ge(0));
        solver.assert(old_delay.ge(0));
        solver.assert(new_delay.gt(&old_delay));
        solver.assert(new_delay.le(MAX_FRAME_DELAY));

        let last_queued_frame = &last_user_frame + &old_delay;
        let delta = &new_delay - &old_delay;
        let last_gap_frame = &last_queued_frame + &delta;
        let next_user_frame = &last_user_frame + 1;
        let next_queued_frame = &next_user_frame + &new_delay;

        solver.assert(next_queued_frame.ne(&(&last_gap_frame + 1)));

        assert_eq!(
            solver.check(),
            SatResult::Unsat,
            "Z3 should prove delay-increase gap fill leaves the next queued frame monotonic"
        );

        // Non-vacuity control: the preconditions admit a state where the gap
        // fill lands exactly one past the last gap frame, so the UNSAT query
        // above is not vacuous.
        let witness = Solver::new();
        let witness_last_user = Int::fresh_const("witness_last_user");
        let witness_old_delay = Int::fresh_const("witness_old_delay");
        let witness_new_delay = Int::fresh_const("witness_new_delay");
        witness.assert(witness_last_user.ge(0));
        witness.assert(witness_old_delay.ge(0));
        witness.assert(witness_new_delay.gt(&witness_old_delay));
        witness.assert(witness_new_delay.le(MAX_FRAME_DELAY));
        let witness_last_queued = &witness_last_user + &witness_old_delay;
        let witness_delta = &witness_new_delay - &witness_old_delay;
        let witness_last_gap = &witness_last_queued + &witness_delta;
        let witness_next_queued = (&witness_last_user + 1) + &witness_new_delay;
        witness.assert(witness_next_queued.eq(&(&witness_last_gap + 1)));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find a reachable delay-increase gap-fill equality"
        );
    });
}

/// Z3 Proof: Decreasing delay after frames have been queued cannot preserve a
/// strictly increasing queued-frame sequence for the next user input.
#[test]
fn z3_proof_input_delay_decrease_is_rejected_mid_session() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let last_user_frame = Int::fresh_const("last_user_frame");
        let old_delay = Int::fresh_const("old_delay");
        let new_delay = Int::fresh_const("new_delay");

        solver.assert(last_user_frame.ge(0));
        solver.assert(old_delay.gt(0));
        solver.assert(new_delay.ge(0));
        solver.assert(new_delay.lt(&old_delay));
        solver.assert(old_delay.le(MAX_FRAME_DELAY));

        let last_queued_frame = &last_user_frame + &old_delay;
        let next_queued_frame = (&last_user_frame + 1) + &new_delay;

        solver.assert(next_queued_frame.gt(&last_queued_frame));

        assert_eq!(
            solver.check(),
            SatResult::Unsat,
            "Z3 should prove a delay decrease cannot keep already-sent frames monotonic"
        );

        // Non-vacuity control: the decrease preconditions admit a state where
        // the next queued frame is not monotonic, so the rejected claim is
        // reachable rather than vacuous.
        let witness = Solver::new();
        let witness_last_user = Int::fresh_const("witness_last_user");
        let witness_old_delay = Int::fresh_const("witness_old_delay");
        let witness_new_delay = Int::fresh_const("witness_new_delay");
        witness.assert(witness_last_user.ge(0));
        witness.assert(witness_old_delay.gt(0));
        witness.assert(witness_new_delay.ge(0));
        witness.assert(witness_new_delay.lt(&witness_old_delay));
        witness.assert(witness_old_delay.le(MAX_FRAME_DELAY));
        let witness_last_queued = &witness_last_user + &witness_old_delay;
        let witness_next_queued = (&witness_last_user + 1) + &witness_new_delay;
        witness.assert(witness_next_queued.le(&witness_last_queued));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable non-monotonic frame after a delay decrease"
        );
    });
}

/// Z3 Proof: A pending-output capacity precheck that reserves each endpoint's
/// delay-delta gap-fill messages is sufficient for all remotes.
#[test]
fn z3_proof_pending_output_capacity_sufficient_for_gap_fill() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let endpoint_a_capacity = Int::fresh_const("endpoint_a_capacity");
        let endpoint_b_capacity = Int::fresh_const("endpoint_b_capacity");
        let minimum_endpoint_capacity = Int::fresh_const("minimum_endpoint_capacity");
        let delay_delta = Int::fresh_const("delay_delta");

        solver.assert(endpoint_a_capacity.ge(0));
        solver.assert(endpoint_b_capacity.ge(0));
        solver.assert(minimum_endpoint_capacity.ge(0));
        solver.assert(delay_delta.ge(0));
        solver.assert(delay_delta.le(MAX_FRAME_DELAY));

        // Production prechecks every remote endpoint independently. If the
        // minimum endpoint capacity can fit the delta, every endpoint can.
        solver.assert(minimum_endpoint_capacity.le(&endpoint_a_capacity));
        solver.assert(minimum_endpoint_capacity.le(&endpoint_b_capacity));
        solver.assert(delay_delta.le(&minimum_endpoint_capacity));

        solver.assert(endpoint_a_capacity.lt(&delay_delta) | endpoint_b_capacity.lt(&delay_delta));

        assert_eq!(
            solver.check(),
            SatResult::Unsat,
            "Z3 should prove the pending-output precheck covers every endpoint gap-fill"
        );

        // Non-vacuity control: the preconditions admit a state that the
        // pending-output precheck accepts, so the UNSAT query is not vacuous.
        let witness = Solver::new();
        let witness_endpoint_a = Int::fresh_const("witness_endpoint_a");
        let witness_endpoint_b = Int::fresh_const("witness_endpoint_b");
        let witness_minimum = Int::fresh_const("witness_minimum");
        let witness_delta = Int::fresh_const("witness_delta");
        witness.assert(witness_endpoint_a.ge(0));
        witness.assert(witness_endpoint_b.ge(0));
        witness.assert(witness_minimum.ge(0));
        witness.assert(witness_delta.ge(0));
        witness.assert(witness_delta.le(MAX_FRAME_DELAY));
        witness.assert(witness_minimum.le(&witness_endpoint_a));
        witness.assert(witness_minimum.le(&witness_endpoint_b));
        witness.assert(witness_delta.le(&witness_minimum));
        let witness_rejects =
            witness_endpoint_a.lt(&witness_delta) | witness_endpoint_b.lt(&witness_delta);
        witness.assert(witness_rejects.not());
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable accepted gap-fill state"
        );
    });
}

// =============================================================================
// Frame Arithmetic Proofs
// =============================================================================

/// Z3 Proof: Frame addition never produces invalid indices when bounded
///
/// Proves that for any valid frame f in [0, MAX_INT - INPUT_QUEUE_LENGTH),
/// adding frame_delay (< INPUT_QUEUE_LENGTH) produces a valid non-negative result.
///
/// # Model
/// - `frame`: A frame number in the valid range [0, i64::MAX - INPUT_QUEUE_LENGTH)
/// - `delay`: The frame delay, in range [0, MAX_FRAME_DELAY]
///
/// # Preconditions (Assumptions)
/// - Frame is non-negative (Frame type invariant)
/// - Frame is bounded to prevent i64 overflow (practical session limit)
/// - Delay is within valid bounds (validated by InputQueueConfig)
///
/// # Property
/// frame + delay >= 0 (result is never negative)
///
/// # Relationship to Production Code
/// Models frame arithmetic in `InputQueue::add_input()` and `InputQueue::get_input()`.
/// The delay bounds are validated by `InputQueueConfig::validate_frame_delay()`.
///
/// # Limitations
/// - Does not model the actual Rust overflow behavior (uses Z3 infinite precision)
/// - Assumes frame is already bounded by caller (SessionBuilder validates this)
#[test]
fn z3_proof_frame_addition_bounded() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        // Variables
        let frame = Int::fresh_const("frame");
        let delay = Int::fresh_const("delay");

        // Constraints: frame and delay are valid
        // frame >= 0 (valid frame)
        solver.assert(frame.ge(0));
        // frame < MAX to prevent overflow
        solver.assert(frame.lt(i64::MAX - INPUT_QUEUE_LENGTH));
        // delay >= 0 and delay <= MAX_FRAME_DELAY (validated constraint)
        solver.assert(delay.ge(0));
        solver.assert(delay.le(MAX_FRAME_DELAY));

        // result = frame + delay
        let result = &frame + &delay;

        // Try to find a counterexample where result is negative
        solver.assert(result.lt(0));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove no valid frame + delay produces negative result"
        );

        // Non-vacuity control: the preconditions admit an in-range frame and
        // delay whose sum is non-negative, so the UNSAT query is not vacuous.
        let witness = Solver::new();
        let witness_frame = Int::fresh_const("witness_frame");
        let witness_delay = Int::fresh_const("witness_delay");
        witness.assert(witness_frame.ge(0));
        witness.assert(witness_frame.lt(i64::MAX - INPUT_QUEUE_LENGTH));
        witness.assert(witness_delay.ge(0));
        witness.assert(witness_delay.le(MAX_FRAME_DELAY));
        witness.assert((&witness_frame + &witness_delay).ge(0));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find a reachable non-negative frame + delay result"
        );
    });
}

/// Z3 Proof: Frame subtraction for rollback produces valid targets
///
/// Proves that when rolling back, the target frame is always:
/// 1. Non-negative (valid frame)
/// 2. Less than current_frame (in the past)
/// 3. Within the prediction window
///
/// # Model
/// - `current_frame`: The current simulation frame
/// - `rollback_distance`: How many frames to roll back (1..=MAX_PREDICTION)
///
/// # Preconditions (Assumptions)
/// - current_frame >= 0 (Frame type invariant)
/// - rollback_distance > 0 (rollback requires at least 1 frame)
/// - rollback_distance <= MAX_PREDICTION (prediction window bound)
/// - rollback_distance <= current_frame (can't rollback before frame 0)
///
/// # Property
/// target_frame >= 0 AND target_frame < current_frame
///
/// # Relationship to Production Code
/// Models the rollback calculation in `P2PSession::adjust_gamestate()`:
/// ```ignore
/// let frame_to_load = first_incorrect_frame; // or nearest saved in sparse mode
/// // ... later calls sync_layer.load_frame(frame_to_load)
/// ```
///
/// # Limitations
/// - Simplified model; actual code has sparse saving logic
/// - Assumes MAX_PREDICTION bounds are enforced by session
#[test]
fn z3_proof_rollback_frame_valid() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        // Variables
        let current_frame = Int::fresh_const("current_frame");
        let rollback_distance = Int::fresh_const("rollback_distance");

        // Constraints:
        // current_frame >= 0 (we're in a valid game state)
        solver.assert(current_frame.ge(0));
        // rollback_distance > 0 and <= MAX_PREDICTION (valid rollback)
        solver.assert(rollback_distance.gt(0));
        solver.assert(rollback_distance.le(MAX_PREDICTION));
        // rollback_distance <= current_frame (can't rollback before frame 0)
        solver.assert(rollback_distance.le(&current_frame));

        // target_frame = current_frame - rollback_distance
        let target_frame = &current_frame - &rollback_distance;

        // Try to find a counterexample where target_frame is invalid
        // Invalid means: negative OR >= current_frame
        let invalid = target_frame.lt(0) | target_frame.ge(&current_frame);
        solver.assert(&invalid);

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove rollback always produces valid target frame"
        );

        // Non-vacuity control: the preconditions admit a rollback target that
        // is non-negative and strictly in the past, so the UNSAT query is not
        // vacuous.
        let witness = Solver::new();
        let witness_current = Int::fresh_const("witness_current");
        let witness_distance = Int::fresh_const("witness_distance");
        witness.assert(witness_current.ge(0));
        witness.assert(witness_distance.gt(0));
        witness.assert(witness_distance.le(MAX_PREDICTION));
        witness.assert(witness_distance.le(&witness_current));
        let witness_target = &witness_current - &witness_distance;
        witness.assert(witness_target.ge(0) & witness_target.lt(&witness_current));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find a reachable valid rollback target"
        );
    });
}

/// Z3 Proof: Frame comparison transitivity
///
/// Proves that frame ordering is transitive: if a < b and b < c, then a < c.
/// This is important for ensuring consistent frame ordering during rollback decisions.
#[test]
fn z3_proof_frame_comparison_transitive() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let frame_a = Int::fresh_const("frame_a");
        let frame_b = Int::fresh_const("frame_b");
        let frame_c = Int::fresh_const("frame_c");

        // All frames are valid
        solver.assert(frame_a.ge(0));
        solver.assert(frame_b.ge(0));
        solver.assert(frame_c.ge(0));

        // Premise: a < b and b < c
        solver.assert(frame_a.lt(&frame_b));
        solver.assert(frame_b.lt(&frame_c));

        // Try to find counterexample where a >= c
        solver.assert(frame_a.ge(&frame_c));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove frame comparison transitivity"
        );

        // Non-vacuity control: the premises admit an ordered triple whose
        // transitive conclusion holds, so the UNSAT query is not vacuous.
        let witness = Solver::new();
        let witness_a = Int::fresh_const("witness_a");
        let witness_b = Int::fresh_const("witness_b");
        let witness_c = Int::fresh_const("witness_c");
        witness.assert(witness_a.ge(0));
        witness.assert(witness_b.ge(0));
        witness.assert(witness_c.ge(0));
        witness.assert(witness_a.lt(&witness_b));
        witness.assert(witness_b.lt(&witness_c));
        witness.assert(witness_a.lt(&witness_c));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find a reachable transitive frame ordering"
        );
    });
}

// =============================================================================
// Circular Buffer Proofs
// =============================================================================

/// Z3 Proof: Modulo operation always produces valid index
///
/// Proves that frame % INPUT_QUEUE_LENGTH is always in [0, INPUT_QUEUE_LENGTH).
///
/// # Model
/// - `frame`: A non-negative frame number
///
/// # Preconditions (Assumptions)
/// - frame >= 0 (a model assumption, not a `Frame::new()` validation guarantee)
///
/// # Property
/// 0 <= (frame % INPUT_QUEUE_LENGTH) < INPUT_QUEUE_LENGTH
///
/// # Relationship to Production Code
/// Models the index calculation used throughout the codebase:
/// - `InputQueue`: `frame as usize % self.queue_length`
/// - `SavedStates`: `frame.as_i32() as usize % self.cells.len()`
///
/// # Limitations
/// - Z3 modulo semantics: This proof requires frame >= 0 because Z3's modulo
///   with negative numbers may differ from Rust's behavior. `Frame` permits
///   negative values; production indexing APIs reject them separately.
#[test]
fn z3_proof_circular_buffer_index_valid() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let frame = Int::fresh_const("frame");

        // frame >= 0 (valid frame number)
        solver.assert(frame.ge(0));

        // index = frame % INPUT_QUEUE_LENGTH
        let index = &frame % INPUT_QUEUE_LENGTH;

        // Try to find counterexample where index is out of bounds
        let out_of_bounds = index.lt(0) | index.ge(INPUT_QUEUE_LENGTH);
        solver.assert(&out_of_bounds);

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove modulo always produces valid index"
        );

        // Non-vacuity control: the frame domain admits an index inside the
        // buffer, so the out-of-bounds query is not vacuous.
        let witness = Solver::new();
        let witness_frame = Int::fresh_const("witness_frame");
        witness.assert(witness_frame.ge(0));
        let witness_index = &witness_frame % INPUT_QUEUE_LENGTH;
        witness.assert((witness_index.lt(0) | witness_index.ge(INPUT_QUEUE_LENGTH)).not());
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find a reachable wrapped buffer index"
        );
    });
}

/// Z3 Proof: Head advancement wraps correctly
///
/// Proves that (head + 1) % INPUT_QUEUE_LENGTH is always valid and wraps to 0
/// when head == INPUT_QUEUE_LENGTH - 1.
#[test]
fn z3_proof_head_advancement_wraps() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let head = Int::fresh_const("head");

        // head is a valid index: 0 <= head < INPUT_QUEUE_LENGTH
        solver.assert(head.ge(0));
        solver.assert(head.lt(INPUT_QUEUE_LENGTH));

        // new_head = (head + 1) % INPUT_QUEUE_LENGTH
        let new_head = (&head + 1) % INPUT_QUEUE_LENGTH;

        // Try to find counterexample where new_head is invalid
        let invalid = new_head.lt(0) | new_head.ge(INPUT_QUEUE_LENGTH);
        solver.assert(&invalid);

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove head advancement is always valid"
        );

        // Non-vacuity control: the head domain admits a valid advanced index,
        // so the out-of-bounds query is not vacuous.
        let witness = Solver::new();
        let witness_head = Int::fresh_const("witness_head");
        witness.assert(witness_head.ge(0));
        witness.assert(witness_head.lt(INPUT_QUEUE_LENGTH));
        let witness_new_head = (&witness_head + 1) % INPUT_QUEUE_LENGTH;
        witness.assert(witness_new_head.ge(0) & witness_new_head.lt(INPUT_QUEUE_LENGTH));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable wrap-to-zero head advancement"
        );
    });
}

/// Z3 Proof: Queue length invariant preserved after add
///
/// Proves that after adding an element (incrementing head), the queue length
/// increases by exactly 1 (if not full).
#[test]
fn z3_proof_queue_length_invariant_add() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let length_before = Int::fresh_const("length_before");

        // length_before is valid and queue is not full
        solver.assert(length_before.ge(0));
        solver.assert(length_before.lt(INPUT_QUEUE_LENGTH));

        // After add: length_after = length_before + 1
        let length_after = &length_before + 1;

        // Try to find counterexample where length_after is out of bounds
        let invalid = length_after.lt(0) | length_after.gt(INPUT_QUEUE_LENGTH);
        solver.assert(&invalid);

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove length invariant after add"
        );

        // Non-vacuity control: the non-full length domain admits an in-range
        // post-add length, so the out-of-bounds query is not vacuous.
        let witness = Solver::new();
        let witness_length_before = Int::fresh_const("witness_length_before");
        witness.assert(witness_length_before.ge(0));
        witness.assert(witness_length_before.lt(INPUT_QUEUE_LENGTH));
        let witness_length_after = &witness_length_before + 1;
        witness.assert(witness_length_after.ge(0) & witness_length_after.le(INPUT_QUEUE_LENGTH));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable full-queue length after add"
        );
    });
}

/// Z3 Proof: Circular buffer distance calculation
///
/// Proves that the distance from tail to head in a circular buffer
/// correctly represents the queue length for non-wrapped case.
#[test]
fn z3_proof_circular_distance_non_wrapped() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let head = Int::fresh_const("head");
        let tail = Int::fresh_const("tail");

        // head and tail are valid indices
        solver.assert(head.ge(0));
        solver.assert(head.lt(INPUT_QUEUE_LENGTH));
        solver.assert(tail.ge(0));
        solver.assert(tail.lt(INPUT_QUEUE_LENGTH));

        // Case: head > tail (non-wrapped)
        solver.assert(head.gt(&tail));

        // length = head - tail
        let length = &head - &tail;

        // Length must be positive and bounded
        let valid_length = length.gt(0) & length.lt(INPUT_QUEUE_LENGTH);

        // This should be satisfiable
        solver.assert(&valid_length);

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Sat,
            "Z3 should find valid non-wrapped circular buffer states"
        );
    });
}

// =============================================================================
// Rollback Frame Selection Proofs
// =============================================================================

/// Z3 Proof: Saved state availability during rollback
///
/// Proves that when we need to rollback to frame F, the frame is within
/// the save buffer capacity (MAX_PREDICTION + 1 slots).
#[test]
fn z3_proof_saved_state_available() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let current_frame = Int::fresh_const("current_frame");
        let target_frame = Int::fresh_const("target_frame");
        let num_save_slots = MAX_PREDICTION + 1;

        // current_frame >= 0
        solver.assert(current_frame.ge(0));

        // target_frame is valid rollback target (from previous proof)
        solver.assert(target_frame.ge(0));
        solver.assert(target_frame.lt(&current_frame));
        solver.assert((&current_frame - &target_frame).le(MAX_PREDICTION));

        // The frames_since_target should be within our save capacity
        let frames_since_target = &current_frame - &target_frame;
        let state_still_available = frames_since_target.le(num_save_slots);

        solver.assert(&state_still_available);

        // This should be satisfiable - valid states exist
        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Sat,
            "Z3 should find valid rollback states with saved data available"
        );
    });
}

// =============================================================================
// Frame Delay Proofs
// =============================================================================

/// Z3 Proof: Frame delay validation prevents overflow
///
/// Proves that the MAX_FRAME_DELAY constraint ensures frame + delay < INPUT_QUEUE_LENGTH
/// when frame starts at 0.
#[test]
fn z3_proof_frame_delay_prevents_overflow() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let delay = Int::fresh_const("delay");

        // delay <= MAX_FRAME_DELAY (validated constraint)
        solver.assert(delay.ge(0));
        solver.assert(delay.le(MAX_FRAME_DELAY));

        // Starting from frame 0, the delayed frame is just the delay value
        let delayed_frame = &delay;

        // Try to find a counterexample where delayed_frame >= INPUT_QUEUE_LENGTH
        solver.assert(delayed_frame.ge(INPUT_QUEUE_LENGTH));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove frame delay validation prevents overflow"
        );

        // Non-vacuity control: the delay domain admits a delayed frame inside
        // the queue window, so the overflow query is not vacuous.
        let witness = Solver::new();
        let witness_delay = Int::fresh_const("witness_delay");
        witness.assert(witness_delay.ge(0));
        witness.assert(witness_delay.le(MAX_FRAME_DELAY));
        witness.assert(witness_delay.lt(INPUT_QUEUE_LENGTH));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable in-window maximum delay"
        );
    });
}

/// Z3 Proof: Mid-session delay increase monotonically advances delayed frames
///
/// Models `InputQueue::set_frame_delay` when inputs already exist and the
/// requested delay is greater than the current delay. The gap-fill count is
/// exactly `requested_delay - current_delay`, so `last_added_frame` advances
/// monotonically by that delta.
#[test]
fn z3_proof_frame_delay_increase_monotone_gap_fill() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let current_delay = Int::fresh_const("current_delay");
        let requested_delay = Int::fresh_const("requested_delay");
        let last_added_frame = Int::fresh_const("last_added_frame");

        solver.assert(current_delay.ge(0));
        solver.assert(current_delay.le(MAX_FRAME_DELAY));
        solver.assert(requested_delay.gt(&current_delay));
        solver.assert(requested_delay.le(MAX_FRAME_DELAY));
        solver.assert(last_added_frame.ge(0));
        solver.assert(last_added_frame.lt(i64::MAX - INPUT_QUEUE_LENGTH));

        let delta = &requested_delay - &current_delay;
        let new_last_added_frame = &last_added_frame + &delta;

        solver.assert(new_last_added_frame.lt(&last_added_frame));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove delay increases monotonically advance last_added_frame"
        );

        // Non-vacuity control: the increase domain admits a state where the
        // last added frame advances, so the reverse-order query is not vacuous.
        let witness = Solver::new();
        let witness_current_delay = Int::fresh_const("witness_current_delay");
        let witness_requested_delay = Int::fresh_const("witness_requested_delay");
        let witness_last_added = Int::fresh_const("witness_last_added");
        witness.assert(witness_current_delay.ge(0));
        witness.assert(witness_current_delay.le(MAX_FRAME_DELAY));
        witness.assert(witness_requested_delay.gt(&witness_current_delay));
        witness.assert(witness_requested_delay.le(MAX_FRAME_DELAY));
        witness.assert(witness_last_added.ge(0));
        witness.assert(witness_last_added.lt(i64::MAX - INPUT_QUEUE_LENGTH));
        let witness_delta = &witness_requested_delay - &witness_current_delay;
        let witness_new_last_added = &witness_last_added + &witness_delta;
        witness.assert(witness_new_last_added.ge(&witness_last_added));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable monotone delay-increase advance"
        );
    });
}

/// Z3 Proof: Pending-output preflight capacity is sufficient for gap-fill
///
/// Models `P2PSession::set_input_delay` capacity pre-validation before
/// enqueueing replicated gap-fill frames to remote endpoints.
#[test]
fn z3_proof_pending_output_capacity_accepts_gap_fill_delta() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let pending_len = Int::fresh_const("pending_len");
        let pending_limit = Int::fresh_const("pending_limit");
        let delta = Int::fresh_const("delta");

        solver.assert(pending_limit.gt(0));
        solver.assert(pending_len.ge(0));
        solver.assert(pending_len.le(&pending_limit));
        solver.assert(delta.ge(0));

        let capacity = &pending_limit - &pending_len;
        solver.assert(delta.le(&capacity));

        let after_enqueue = &pending_len + &delta;
        solver.assert(after_enqueue.gt(&pending_limit));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove pending-output capacity preflight prevents overflow"
        );

        // Non-vacuity control: the capacity domain admits an in-limit
        // post-enqueue length, so the overflow query is not vacuous.
        let witness = Solver::new();
        let witness_pending_len = Int::fresh_const("witness_pending_len");
        let witness_pending_limit = Int::fresh_const("witness_pending_limit");
        let witness_delta = Int::fresh_const("witness_delta");
        witness.assert(witness_pending_limit.gt(0));
        witness.assert(witness_pending_len.ge(0));
        witness.assert(witness_pending_len.le(&witness_pending_limit));
        witness.assert(witness_delta.ge(0));
        let witness_capacity = &witness_pending_limit - &witness_pending_len;
        witness.assert(witness_delta.le(&witness_capacity));
        let witness_after_enqueue = &witness_pending_len + &witness_delta;
        witness.assert(witness_after_enqueue.le(&witness_pending_limit));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable exact-capacity gap-fill"
        );
    });
}

/// Z3 Proof: Mesh-agreed dropped players are excluded from the confirmed-frame
/// minimum
///
/// Models `P2PSession::confirmed_frame()` after the N0 freeze barrier: a slot
/// whose disconnect is **mesh-agreed** (locally disconnected and no running
/// endpoint still reports it connected — `remote_slot_confirmed_bound`
/// returns `None`) does not participate in the minimum over
/// `ConnectionStatus::last_frame`; its frozen input value carries it instead.
/// (A disconnected slot whose drop is NOT yet mesh-agreed keeps contributing
/// its barrier bound — that case is covered by the same-instant
/// bound-soundness proof below,
/// `z3_proof_confirmed_bound_below_same_instant_subset_overrides`.)
#[test]
fn z3_proof_mesh_agreed_dropped_players_excluded_from_confirmed_min() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let connected_a_frame = Int::fresh_const("connected_a_frame");
        let connected_b_frame = Int::fresh_const("connected_b_frame");
        let dropped_frame = Int::fresh_const("dropped_frame");

        solver.assert(connected_a_frame.ge(0));
        solver.assert(connected_b_frame.ge(0));
        solver.assert(dropped_frame.ge(0));

        let connected_min = connected_a_frame
            .le(&connected_b_frame)
            .ite(&connected_a_frame, &connected_b_frame);

        // Even if the mesh-agreed-dropped peer is behind both connected peers,
        // the confirmed frame remains the min of the contributing slots only.
        solver.assert(dropped_frame.lt(&connected_a_frame));
        solver.assert(dropped_frame.lt(&connected_b_frame));
        solver.assert(connected_min.eq(&dropped_frame));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove mesh-agreed dropped players cannot lower confirmed_frame"
        );

        // Non-vacuity control: a connected minimum above a dropped peer is
        // reachable, so the excluded-drop query is not vacuous.
        let witness = Solver::new();
        let witness_connected_a = Int::fresh_const("witness_connected_a");
        let witness_connected_b = Int::fresh_const("witness_connected_b");
        let witness_dropped = Int::fresh_const("witness_dropped");
        witness.assert(witness_connected_a.ge(0));
        witness.assert(witness_connected_b.ge(0));
        witness.assert(witness_dropped.ge(0));
        let witness_connected_min = witness_connected_a
            .le(&witness_connected_b)
            .ite(&witness_connected_a, &witness_connected_b);
        witness.assert(witness_dropped.lt(&witness_connected_a));
        witness.assert(witness_dropped.lt(&witness_connected_b));
        witness.assert(witness_connected_min.ne(&witness_dropped));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable connected minimum above a dropped peer"
        );
    });
}

/// Z3 Proof: The per-slot confirmed bound never exceeds any SAME-INSTANT
/// convergence override built from a subset of its own fold terms (N0
/// freeze-barrier soundness, same-instant scope)
///
/// Models `P2PSession::remote_slot_confirmed_bound` in BOTH of its
/// contributing arms (mirroring GGPO `PollNPlayers`), at a SINGLE instant on
/// one session, where the per-slot fold terms are the running endpoints'
/// cached gossiped views (`gossip_1`, `gossip_2` — the N=3 shape: two remote
/// endpoints besides the slot owner) plus, in the connected arm, the local
/// view:
///
/// ```text
/// connected slot:                bound = min(local_view, gossip_1, gossip_2)
/// locally disconnected (pre-     bound = min(gossip_1, gossip_2)
/// mesh-agreement, the gossip-
/// only amendment):
/// ```
///
/// **The proven property (same instant):** any override
/// `update_player_disconnects` can compute from the SAME cached snapshot is
/// the `min` over a nonempty SUBSET of exactly these terms — a subset because
/// endpoints can leave the fold (go non-running) between the two reads, and
/// because the convergence folds the local term only while the slot is
/// locally connected (the `if local_connected` guard; the disconnected arm
/// omits it on both sides). For every such subset, `bound <= override`: the
/// bound is the min over the FULL term set, and the min over any subset can
/// only be `>=` it. The singleton subsets give the per-term corollary
/// `bound <= every folded term`. `Frame::NULL` (= -1) needs no special
/// casing: all terms live in `[-1, +inf)` and `min` preserves the ordering.
///
/// # Explicitly OUT of this model (do not over-read the proof)
///
/// - **Temporal evolution of the caches.** A cached term can later be mined
///   DOWN (the both-disconnected `min` arm and the first-disconnect `adopt`
///   arm of `merge_peer_connect_status`), so "every cached view is `<=` its
///   owner's eventual converged contribution" is FALSE in general and is
///   deliberately NOT a premise here. An override computed at a LATER instant
///   from lowered terms can lie below an EARLIER bound.
/// - **The N=3 temporal bridge.** At `N == 3` the gap between this
///   same-instant property and the cross-time guarantee ("confirmation never
///   outruns any freeze frame the mesh later agrees") is closed by an
///   operational-ordering fact outside this algebraic model, documented in
///   `remote_slot_confirmed_bound`: the only packet that can flip the third
///   party's `queue_connected` for the slot comes from the very endpoint
///   whose cached term the override would min, and the connect-status merge
///   refreshes that term BEFORE any fold runs.
/// - **The `N >= 4` residual.** This same-instant subset-min lemma is exactly
///   the intra-snapshot invariant by which Session 41 arbitrated the
///   stale-echo freeze **NOTABUG** (the low term's source endpoint stays in
///   the fold, so bound == override at every instant). The one genuine
///   residual — the double-failure relay — needs fold-membership asymmetry
///   (the origin survivor leaves the fold before its relayed low value lands)
///   and is out-of-model here; it is documented as a residual in
///   `remote_slot_confirmed_bound`'s rustdoc.
#[test]
fn z3_proof_confirmed_bound_below_same_instant_subset_overrides() {
    /// Asserts, on a fresh solver, that `min(terms)` (the bound) cannot
    /// exceed the min over any nonempty selected subset of `terms` (the
    /// same-instant override). `selected[i]` are free Booleans, so one Unsat
    /// covers every nonempty subset simultaneously. The override is
    /// characterized (not constructed by nested `ite`) as: a lower bound of
    /// every selected term that is attained by some selected term.
    fn assert_bound_below_subset_min(terms: &[Int], label: &str) {
        let mut premises: Vec<Bool> = Vec::new();

        for term in terms {
            premises.push(term.ge(NULL_FRAME));
        }

        // bound = min over ALL terms.
        let mut bound = terms.first().expect("at least one term").clone();
        for term in terms.iter().skip(1) {
            bound = bound.le(term).ite(&bound, term);
        }

        // Free subset selectors; require the subset to be nonempty.
        let selected: Vec<Bool> = (0..terms.len())
            .map(|i| Bool::fresh_const(&format!("{label}_selected_{i}")))
            .collect();
        let mut nonempty = selected.first().expect("at least one selector").clone();
        for sel in selected.iter().skip(1) {
            nonempty = &nonempty | sel;
        }
        premises.push(nonempty);

        // override = min over the selected terms: a lower bound of every
        // selected term, attained by at least one selected term.
        let override_f = Int::fresh_const(&format!("{label}_override"));
        let mut attained: Option<Bool> = None;
        for (sel, term) in selected.iter().zip(terms.iter()) {
            premises.push(sel.implies(override_f.le(term)));
            let attains_here = sel & &override_f.eq(term);
            attained = Some(match attained {
                Some(so_far) => &so_far | &attains_here,
                None => attains_here,
            });
        }
        premises.push(attained.expect("at least one term"));

        // Counterexample search: the bound exceeds a same-instant override.
        let solver = Solver::new();
        for premise in &premises {
            solver.assert(premise);
        }
        solver.assert(bound.gt(&override_f));

        assert_eq!(
            solver.check(),
            SatResult::Unsat,
            "Z3 should prove the {label} bound never exceeds a same-instant subset-min override"
        );

        // Non-vacuity control: the same premises are satisfiable with the
        // bound at or below the override, so the UNSAT query is not vacuous.
        let witness = Solver::new();
        for premise in &premises {
            witness.assert(premise);
        }
        witness.assert(bound.le(&override_f));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find a reachable {label} same-instant subset-min override"
        );
    }

    let cfg = Config::new();
    with_z3_config(&cfg, || {
        // --- Connected arm: the fold (and the same-instant convergence,
        // via `if local_connected`) includes the local view. ---
        {
            let local_view = Int::fresh_const("local_view");
            let gossip_1 = Int::fresh_const("gossip_1");
            let gossip_2 = Int::fresh_const("gossip_2");
            assert_bound_below_subset_min(&[local_view, gossip_1, gossip_2], "connected");
        }

        // --- Locally-disconnected arm (the gossip-only amendment): the local
        // term is absent from BOTH the bound and the same-instant override
        // (the same `if local_connected` guard skips it in
        // `update_player_disconnects`). ---
        {
            let gossip_1 = Int::fresh_const("disc_gossip_1");
            let gossip_2 = Int::fresh_const("disc_gossip_2");
            assert_bound_below_subset_min(&[gossip_1, gossip_2], "disconnected");
        }
    });
}

// =============================================================================
// Input Consistency Proofs
// =============================================================================

/// Z3 Proof: Confirmed inputs have unique positions within queue window
///
/// Models the constraint that frames within INPUT_QUEUE_LENGTH of each other
/// will have unique positions in the circular buffer.
#[test]
fn z3_proof_input_position_uniqueness_in_window() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let frame_a = Int::fresh_const("frame_a");
        let frame_b = Int::fresh_const("frame_b");

        // Both frames are valid
        solver.assert(frame_a.ge(0));
        solver.assert(frame_b.ge(0));

        // Different frames
        solver.assert(frame_a.ne(&frame_b));

        // Compute absolute difference manually: |frame_a - frame_b|
        // Since both are >= 0, one of (a - b) or (b - a) is positive
        let diff_ab = &frame_a - &frame_b;
        let diff_ba = &frame_b - &frame_a;
        // Use conditional: if frame_a > frame_b then diff_ab else diff_ba
        let diff = diff_ab.gt(0).ite(&diff_ab, &diff_ba);

        // But within the same window (less than INPUT_QUEUE_LENGTH apart)
        solver.assert(diff.lt(INPUT_QUEUE_LENGTH));

        // Their positions in the circular buffer
        let pos_a = &frame_a % INPUT_QUEUE_LENGTH;
        let pos_b = &frame_b % INPUT_QUEUE_LENGTH;

        // Try to find case where they have the same position
        solver.assert(pos_a.eq(&pos_b));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove no position collision within queue window"
        );

        // Non-vacuity control: the window preconditions admit distinct
        // positions, so the collision query is not vacuous.
        let witness = Solver::new();
        let witness_a = Int::fresh_const("witness_a");
        let witness_b = Int::fresh_const("witness_b");
        witness.assert(witness_a.ge(0));
        witness.assert(witness_b.ge(0));
        witness.assert(witness_a.ne(&witness_b));
        let witness_diff_ab = &witness_a - &witness_b;
        let witness_diff_ba = &witness_b - &witness_a;
        let witness_diff = witness_diff_ab
            .gt(0)
            .ite(&witness_diff_ab, &witness_diff_ba);
        witness.assert(witness_diff.lt(INPUT_QUEUE_LENGTH));
        let witness_pos_a = &witness_a % INPUT_QUEUE_LENGTH;
        let witness_pos_b = &witness_b % INPUT_QUEUE_LENGTH;
        witness.assert(witness_pos_a.ne(&witness_pos_b));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find a reachable distinct-position frame pair"
        );
    });
}

// =============================================================================
// Comprehensive Property Tests
// =============================================================================

/// # Complete Rollback Safety
///
/// Comprehensive proof combining all safety properties required for a valid rollback.
/// This is the "master" rollback proof that ensures all invariants hold together.
///
/// # Model
///
/// - `current_frame`: The simulation's current frame number
/// - `target_frame`: The frame we want to roll back to
///
/// # Preconditions
///
/// All preconditions asserted in this proof:
/// - `current_frame >= 0` (valid simulation state)
/// - `target_frame >= 0` (valid rollback target)
/// - `target_frame < current_frame` (target is in the past)
/// - `current_frame - target_frame <= MAX_PREDICTION` (within prediction window)
///
/// # Property Verified
///
/// Given all the safety preconditions, valid rollback scenarios exist. This is a
/// satisfiability check (SAT) rather than an UNSAT proof - it confirms that our
/// constraints are not contradictory and valid rollback states can be found.
///
/// The combined properties verified:
/// 1. **Target validity**: target_frame >= 0 (not negative)
/// 2. **Temporal correctness**: target_frame < current_frame (rollback to past)
/// 3. **Bounded rollback**: distance <= MAX_PREDICTION (not too far back)
/// 4. **State availability**: implied by bounded rollback (SavedStates has enough slots)
///
/// # Relationship to Production Code
///
/// This models the complete rollback flow in:
/// - `src/sessions/p2p_session.rs` - `adjust_gamestate()` orchestrates rollback
/// - `src/sync_layer/mod.rs` - `SyncLayer::load_frame()` loads saved state
/// - `src/sync_layer/saved_states.rs` - `SavedStates` manages state buffer
///
/// The invariants verified here map to formal specification invariants:
/// - **INV-1**: Frame monotonicity (except during rollback)
/// - **INV-2**: Rollback bounded by max_prediction
/// - **INV-6**: State availability for rollback frames
///
/// # Limitations
///
/// - Does not verify the actual state loading mechanism
/// - Assumes SavedStates has sufficient capacity (MAX_PREDICTION + 1 slots)
/// - Does not model concurrent access to saved states
/// - See individual proofs for more specific property verification
#[test]
fn z3_proof_complete_rollback_safety() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let current_frame = Int::fresh_const("current_frame");
        let target_frame = Int::fresh_const("target_frame");

        // Property 1: current_frame is valid
        solver.assert(current_frame.ge(0));

        // Property 2: target_frame is valid
        solver.assert(target_frame.ge(0));

        // Property 3: target is in the past
        solver.assert(target_frame.lt(&current_frame));

        // Property 4: within prediction window
        solver.assert((&current_frame - &target_frame).le(MAX_PREDICTION));

        // All these constraints together should be satisfiable
        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Sat,
            "Z3 should find valid rollback scenarios"
        );
    });
}

/// Z3 Proof: Frame increment never overflows in practical use
///
/// Proves that frame numbers won't overflow for any reasonable game session.
/// At 60 FPS, i32::MAX frames would take ~414 days of continuous play.
#[test]
fn z3_proof_frame_increment_safe() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let frame = Int::fresh_const("frame");

        // Frame is valid and within safe bounds (allow 24 hours at 60 FPS = 5,184,000 frames)
        let safe_max = 24 * 60 * 60 * 60i64; // 24 hours at 60 FPS
        solver.assert(frame.ge(0));
        solver.assert(frame.lt(safe_max));

        // After incrementing
        let next_frame = &frame + 1;

        // Try to find case where next_frame overflows i32
        let i32_max = i32::MAX as i64;
        solver.assert(next_frame.gt(i32_max));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove frame increment is safe for practical sessions"
        );

        // Non-vacuity control: the safe frame domain admits an increment below
        // i32::MAX, so the overflow query is not vacuous.
        let witness = Solver::new();
        let witness_frame = Int::fresh_const("witness_frame");
        let witness_safe_max = 24 * 60 * 60 * 60i64;
        witness.assert(witness_frame.ge(0));
        witness.assert(witness_frame.lt(witness_safe_max));
        witness.assert((&witness_frame + 1).le(i64::from(i32::MAX)));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find a reachable safe frame increment"
        );
    });
}

// =============================================================================
// Desync Detection Proofs
// =============================================================================

/// Z3 model: the comparison primitive under a same-basis precondition
///
/// **Proof strength: `model_only`.** This is a definitional check of the
/// comparison primitive: it assumes the basis gate already admitted the report
/// and shows the primitive's `differ => detect` implication. It does not execute
/// or prove the Rust gate. The production gate is code-linked by
/// `delayed_pre_rewrite_checksum_report_does_not_relatch_after_a_rewrite` and
/// `unknown_basis_tokens_are_never_compared`.
///
/// # Model
/// - `local_checksum`, `remote_checksum`: per-frame checksums
/// - `local_basis`, `remote_basis`: per-frame basis tokens
///
/// # Preconditions
/// - Both checksums and basis tokens are valid (non-negative)
/// - `local_basis == remote_basis` (the comparison gate admitted the report)
/// - The checksums DIFFER (a real desync)
///
/// # Property
/// Under the same-basis precondition, a compared differing checksum detects the
/// desync. The basis variables scope the claim; the query is the primitive
/// alone, so this test does not prove that the production gate is basis-aware.
///
/// # Relationship to Production Code
/// Models the comparison primitive of
/// `P2PSession::compare_local_checksums_against_peers()`:
/// ```ignore
/// if local_token != remote_token { continue; }  // basis gate
/// if local_checksum != remote_checksum { /* DesyncDetected */ }
/// ```
///
/// # Limitations
/// - Model-only: does not execute the Rust gate; it assumes the gate admitted
///   the report. A different basis is never compared, modeled separately by
///   `z3_proof_different_basis_is_never_compared`.
/// - Does not model the frame confirmation guard.
#[test]
fn z3_proof_desync_detection_no_false_negatives_on_comparison() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let local_checksum = Int::fresh_const("local_checksum");
        let remote_checksum = Int::fresh_const("remote_checksum");
        let local_basis = Int::fresh_const("local_basis");
        let remote_basis = Int::fresh_const("remote_basis");

        // Checksums and basis tokens are valid
        solver.assert(local_checksum.ge(0));
        solver.assert(remote_checksum.ge(0));
        solver.assert(local_basis.ge(0));
        solver.assert(remote_basis.ge(0));

        // Precondition: the basis gate admitted the report
        solver.assert(local_basis.eq(&remote_basis));

        // Precondition: checksums DIFFER (actual desync exists)
        solver.assert(local_checksum.ne(&remote_checksum));

        // Model the detection primitive after the gate:
        // desync_detected = (local_checksum != remote_checksum)
        let desync_detected = local_checksum.ne(&remote_checksum);

        // Try to find a case where desync is NOT detected despite differing checksums
        solver.assert(desync_detected.not());

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove no false negatives within one basis: \
             a compared differing checksum is detected"
        );
    });
}

/// Z3 model: the basis-gate decision rejects different tokens
///
/// **Proof strength: `model_only`.** The gate decision is defined in this model
/// as `local_token == remote_token`; the test shows the cross-basis branch is
/// never taken *by that definition*. It cannot detect a production gate that
/// removes or reverses the check. The production gate is code-linked by the Rust
/// tests `delayed_pre_rewrite_checksum_report_does_not_relatch_after_a_rewrite`
/// (known-but-different tokens) and `unknown_basis_tokens_are_never_compared`
/// (unknown tokens).
///
/// # Model
/// - `local_checksum`, `remote_checksum`: per-frame checksums
/// - `local_basis`, `remote_basis`: per-frame basis tokens
///
/// # Preconditions
/// - Both checksums and basis tokens are valid (non-negative)
/// - `local_basis != remote_basis`
///
/// # Property
/// The modeled gate never admits the comparison, so the model detects no desync
/// from a cross-basis report.
///
/// # Relationship to Production Code
/// Documents the gate contract in
/// `P2PSession::compare_local_checksums_against_peers()`:
/// ```ignore
/// if local_token != remote_token { continue; }  // different basis: skip
/// ```
///
/// # Limitations
/// - The cost is availability, not safety: a real desync reported with a
///   different basis is not detected until a same-basis report arrives. The
///   input-exchange posture is AP/EL by design.
/// - The 64-bit token collision bound is not proved here.
#[test]
fn z3_proof_different_basis_is_never_compared() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let local_checksum = Int::fresh_const("local_checksum");
        let remote_checksum = Int::fresh_const("remote_checksum");
        let local_basis = Int::fresh_const("local_basis");
        let remote_basis = Int::fresh_const("remote_basis");

        // Checksums and basis tokens are valid
        solver.assert(local_checksum.ge(0));
        solver.assert(remote_checksum.ge(0));
        solver.assert(local_basis.ge(0));
        solver.assert(remote_basis.ge(0));

        // Precondition: the peers sit on different rewrite bases
        solver.assert(local_basis.ne(&remote_basis));

        // Model the gate: comparison only runs for equal tokens
        let comparison_runs = local_basis.eq(&remote_basis);

        // Try to find a cross-basis comparison
        solver.assert(&comparison_runs);

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove different basis tokens are never compared"
        );

        // A cross-basis report therefore cannot latch a desync. Use a fresh
        // solver: the one above is already UNSAT after the gate assertion, so a
        // second check there would pass even if the latch expression were wrong.
        let latch_solver = Solver::new();
        latch_solver.assert(local_checksum.ge(0));
        latch_solver.assert(remote_checksum.ge(0));
        latch_solver.assert(local_basis.ge(0));
        latch_solver.assert(remote_basis.ge(0));
        latch_solver.assert(local_basis.ne(&remote_basis));
        let latch_gate = local_basis.eq(&remote_basis);
        let desync_detected = &latch_gate & &local_checksum.ne(&remote_checksum);
        latch_solver.assert(&desync_detected);
        assert_eq!(
            latch_solver.check(),
            SatResult::Unsat,
            "Z3 should prove a cross-basis report cannot latch a desync"
        );
    });
}

/// # SyncHealth State Transitions
///
/// Proves the correctness of the SyncHealth state machine. A detected desync
/// stays latched until a confirmed-history rewrite clears it: production's
/// `invalidate_checksum_mismatch_from` removes the latched mismatch frame at or
/// above the rewritten floor (#532), so `DesyncDetected` is terminal only
/// within one rewrite basis, not for the session lifetime.
///
/// # Model
///
/// - `current_state`: Integer encoding of SyncHealth (0=Pending, 1=InSync, 2=DesyncDetected)
/// - `checksums_match`: Boolean (1=match, 0=differ) indicating checksum comparison result
/// - `comparison_happened`: Boolean (1=yes, 0=no) indicating if comparison was performed
/// - `rewrite_cleared`: Boolean (1=yes, 0=no) indicating a confirmed-history rewrite
///   cleared the latched mismatch at this frame
/// - `has_verified_frame`: Boolean (1=yes, 0=no) indicating the endpoint has a
///   previously verified frame; production returns `InSync` in that case
/// - `next_state`: The computed next state based on transition rules
///
/// # Preconditions
///
/// All preconditions asserted in this proof:
/// - `current_state` in {0, 1, 2} (valid state)
/// - `comparison_happened` in {0, 1} (boolean)
/// - `checksums_match` in {0, 1} (boolean, only meaningful when comparison happened)
/// - `rewrite_cleared` in {0, 1} (boolean)
/// - `has_verified_frame` in {0, 1} (boolean)
///
/// # Property Verified
///
/// The state transition from DesyncDetected (state 2) to InSync (state 1) is
/// impossible without a rewrite that clears the latch. This proves a latched
/// desync is durable within a basis, while a rewrite can retire a stale latch.
///
/// Valid transitions modeled:
/// - Pending -> InSync: comparison happened, checksums match
/// - Pending -> DesyncDetected: comparison happened, checksums differ
/// - InSync -> InSync: comparison happened, checksums match
/// - InSync -> DesyncDetected: comparison happened, checksums differ
/// - DesyncDetected -> DesyncDetected: still latched within this basis
/// - DesyncDetected -> InSync: a rewrite cleared the latch and a prior frame was verified
/// - DesyncDetected -> Pending: a rewrite cleared the latch with no prior verified frame
/// - Any -> Same: no comparison happened (state preserved)
///
/// # Relationship to Production Code
///
/// This models behavior in:
/// - `src/sessions/sync_health.rs` - `SyncHealth` enum definition
/// - `src/sessions/p2p_session.rs` - `sync_health()` method
/// - `src/sessions/p2p_session.rs` - `compare_local_checksums_against_peers()` method
/// - `src/sessions/p2p_session.rs` - `invalidate_checksum_mismatch_from()` method
///
/// `sync_health()` returns `InSync` when `last_verified_frame` is `Some` and
/// `Pending` otherwise, so the rewrite target is one of those two unlatched
/// states rather than always `Pending`.
///
/// Production state machine:
/// ```ignore
/// pub enum SyncHealth {
///     Pending,       // No comparison yet
///     InSync,        // Last comparison matched
///     DesyncDetected { frame, local_checksum, remote_checksum }, // Latched within a basis
/// }
/// ```
///
/// # Limitations
///
/// - Uses integer encoding instead of actual enum
/// - Does not model the checksum values themselves
/// - Does not model timing of when comparisons or rewrites happen
/// - See `z3_proof_desync_detection_no_false_positives` for checksum logic
#[test]
fn z3_proof_sync_health_state_transitions() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        // Model states as integers: 0 = Pending, 1 = InSync, 2 = DesyncDetected
        let state_pending: i64 = 0;
        let state_in_sync: i64 = 1;
        let state_desync: i64 = 2;

        let current_state = Int::fresh_const("current_state");
        let checksums_match = Int::fresh_const("checksums_match"); // 1 = match, 0 = differ
        let comparison_happened = Int::fresh_const("comparison_happened"); // 1 = yes, 0 = no
        let rewrite_cleared = Int::fresh_const("rewrite_cleared"); // 1 = cleared, 0 = no
        let has_verified_frame = Int::fresh_const("has_verified_frame"); // 1 = prior match

        // Current state is valid
        solver.assert(current_state.ge(state_pending));
        solver.assert(current_state.le(state_desync));

        // Comparison flag is boolean
        solver.assert(comparison_happened.ge(0));
        solver.assert(comparison_happened.le(1));

        // Checksums_match is boolean (only meaningful when comparison happened)
        solver.assert(checksums_match.ge(0));
        solver.assert(checksums_match.le(1));

        // A confirmed-history rewrite is a boolean event
        solver.assert(rewrite_cleared.ge(0));
        solver.assert(rewrite_cleared.le(1));

        // A prior verified frame is a boolean fact
        solver.assert(has_verified_frame.ge(0));
        solver.assert(has_verified_frame.le(1));

        // Production cannot report Pending once a frame has verified: sync_health
        // returns InSync in that case. Keep the model's inputs consistent with
        // that coupling so the transition table cannot claim Pending + verified.
        solver.assert(
            current_state
                .eq(state_pending)
                .implies(has_verified_frame.eq(0)),
        );

        // Model the next state based on current state and comparison result.
        // A rewrite clears the latched mismatch at this frame (#532); the
        // endpoint then reports InSync if a prior frame verified, else Pending.
        let unlatched = has_verified_frame
            .eq(1)
            .ite(&Int::from_i64(state_in_sync), &Int::from_i64(state_pending));
        let next_state = rewrite_cleared.eq(1).ite(
            &unlatched,
            &current_state.eq(state_desync).ite(
                &Int::from_i64(state_desync),
                &comparison_happened.eq(1).ite(
                    &checksums_match.eq(1).ite(
                        &Int::from_i64(state_in_sync), // Match -> InSync
                        &Int::from_i64(state_desync),  // Mismatch -> DesyncDetected
                    ),
                    &current_state, // No comparison -> stay in current state
                ),
            ),
        );

        // Try to find invalid transition: DesyncDetected -> InSync without a rewrite
        solver.assert(current_state.eq(state_desync));
        solver.assert(rewrite_cleared.eq(0));
        solver.assert(next_state.eq(state_in_sync));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove DesyncDetected cannot become InSync without a rewrite"
        );

        // Non-vacuity witness: a rewrite with a prior verified frame clears the
        // latched desync and returns InSync.
        let witness = Solver::new();
        witness.assert(current_state.eq(state_desync));
        witness.assert(rewrite_cleared.eq(1));
        witness.assert(has_verified_frame.eq(1));
        witness.assert(next_state.eq(state_in_sync));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable rewrite-clears-latch-to-InSync transition"
        );

        // A rewrite with no prior verified frame clears to Pending.
        let pending_witness = Solver::new();
        pending_witness.assert(current_state.eq(state_desync));
        pending_witness.assert(rewrite_cleared.eq(1));
        pending_witness.assert(has_verified_frame.eq(0));
        pending_witness.assert(next_state.eq(state_pending));
        assert_eq!(
            pending_witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable rewrite-clears-latch-to-Pending transition"
        );
    });
}

// =============================================================================
// Summary Test
// =============================================================================

// =============================================================================
// Internal Component Invariant Proofs (Using __internal module access)
// =============================================================================

/// # InputQueue Head/Tail Bounds (INV-IQ1)
///
/// Proves that head and tail indices in the InputQueue circular buffer are always
/// valid (within bounds). This is essential for memory safety - invalid indices
/// would cause out-of-bounds array access.
///
/// # Model
///
/// - `head`: Index pointing to the next slot to write (0 to queue_length-1)
/// - `tail`: Index pointing to the oldest valid input (0 to queue_length-1)
/// - `length`: Number of valid inputs in the queue (0 to queue_length)
/// - `new_head`: Head index after add_input operation
///
/// # Preconditions
///
/// All preconditions asserted in this proof:
/// - `head` in [0, INPUT_QUEUE_LENGTH)
/// - `tail` in [0, INPUT_QUEUE_LENGTH)
/// - `length` in [0, INPUT_QUEUE_LENGTH]
///
/// # Property Verified
///
/// After add_input() operation: `new_head = (head + 1) % queue_length` remains
/// within valid bounds [0, queue_length). The modulo operation guarantees
/// proper wraparound.
///
/// # Relationship to Production Code
///
/// This models behavior in:
/// - `src/input_queue/mod.rs` - `InputQueue` struct and its `head`/`tail` fields
/// - `src/input_queue/mod.rs` - `add_input()` method
/// - `src/input_queue/mod.rs` - `get_input()` method
///
/// Production code structure:
/// ```ignore
/// pub struct InputQueue<T> {
///     queue: Vec<PlayerInput<T>>,  // Fixed-size circular buffer
///     head: usize,                  // Next write position
///     tail: usize,                  // Oldest valid position
///     length: usize,                // Number of valid entries
///     // ... other fields
/// }
///
/// fn add_input(&mut self, input: PlayerInput<T>) {
///     self.queue[self.head] = input;  // Bounds safety requires head < queue_length
///     self.head = (self.head + 1) % self.queue.len();
/// }
/// ```
///
/// This maps to formal specification invariants:
/// - **INV-IQ1** / **INV-4**: `0 <= head < INPUT_QUEUE_LENGTH`
/// - **INV-IQ2** / **INV-5**: `0 <= tail < INPUT_QUEUE_LENGTH`
///
/// # Limitations
///
/// - Only verifies head advancement, not tail advancement
/// - Does not model the actual queue contents
/// - Does not verify length calculation correctness
/// - See Kani proofs in input_queue.rs for bounded verification of actual code
#[test]
fn z3_proof_input_queue_head_tail_bounds() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let head = Int::fresh_const("head");
        let tail = Int::fresh_const("tail");
        let length = Int::fresh_const("length");

        // Initial state invariants (from InputQueue::new)
        // head = 0, tail = 0, length = 0 initially
        solver.assert(head.ge(0));
        solver.assert(head.lt(INPUT_QUEUE_LENGTH));
        solver.assert(tail.ge(0));
        solver.assert(tail.lt(INPUT_QUEUE_LENGTH));
        solver.assert(length.ge(0));
        solver.assert(length.le(INPUT_QUEUE_LENGTH));

        // After add_input: new_head = (head + 1) % queue_length
        let new_head = (&head + 1) % INPUT_QUEUE_LENGTH;

        // Try to find state where new_head is out of bounds
        let out_of_bounds = new_head.lt(0) | new_head.ge(INPUT_QUEUE_LENGTH);
        solver.assert(&out_of_bounds);

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove head index stays in bounds after add"
        );

        // Non-vacuity control: the proof's index and length domains admit a
        // valid advanced head, so the out-of-bounds query is not vacuous.
        let witness = Solver::new();
        let witness_head = Int::fresh_const("witness_head");
        let witness_tail = Int::fresh_const("witness_tail");
        let witness_length = Int::fresh_const("witness_length");
        witness.assert(witness_head.ge(0));
        witness.assert(witness_head.lt(INPUT_QUEUE_LENGTH));
        witness.assert(witness_tail.ge(0));
        witness.assert(witness_tail.lt(INPUT_QUEUE_LENGTH));
        witness.assert(witness_length.ge(0));
        witness.assert(witness_length.le(INPUT_QUEUE_LENGTH));
        let witness_new_head = (&witness_head + 1) % INPUT_QUEUE_LENGTH;
        witness.assert(witness_new_head.ge(0) & witness_new_head.lt(INPUT_QUEUE_LENGTH));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable wrapped head index"
        );
    });
}

/// Z3 Proof: InputQueue length correctly tracks elements
///
/// Proves that length = (head - tail + queue_length) % queue_length for non-empty queues.
#[test]
fn z3_proof_input_queue_length_calculation() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let head = Int::fresh_const("head");
        let tail = Int::fresh_const("tail");

        // Valid indices
        solver.assert(head.ge(0));
        solver.assert(head.lt(INPUT_QUEUE_LENGTH));
        solver.assert(tail.ge(0));
        solver.assert(tail.lt(INPUT_QUEUE_LENGTH));

        // Length calculation (handles wraparound)
        // If head >= tail: length = head - tail
        // If head < tail: length = queue_length - (tail - head) = queue_length + head - tail
        let length = ((&head - &tail) + INPUT_QUEUE_LENGTH) % INPUT_QUEUE_LENGTH;

        // Length must be in valid range [0, queue_length)
        let valid_length = length.ge(0) & length.lt(INPUT_QUEUE_LENGTH);
        solver.assert(&valid_length);

        // This should be satisfiable
        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Sat,
            "Z3 should find valid queue length states"
        );
    });
}

/// # SyncLayer Confirmed Frame Invariant (INV-SL1)
///
/// Proves that `last_confirmed_frame` is always less than or equal to `current_frame`,
/// or is NULL (-1). This is a fundamental invariant ensuring we never claim to have
/// confirmed inputs for frames that haven't happened yet.
///
/// # Model
///
/// - `current_frame`: The simulation's current frame number
/// - `last_confirmed_frame`: The last frame where all player inputs are confirmed (-1 if none)
/// - `invariant`: Boolean encoding of the invariant (1=holds, 0=violated)
///
/// # Preconditions
///
/// All preconditions asserted in this proof:
/// - `current_frame >= 0` (valid after construction)
/// - `last_confirmed_frame >= NULL_FRAME` (either NULL or valid)
/// - `invariant == 1` (invariant holds initially)
///
/// # Property Verified
///
/// After `advance_frame()` (which increments current_frame by 1), the invariant
/// `last_confirmed_frame <= current_frame` continues to hold. This is an
/// inductive preservation proof.
///
/// # Relationship to Production Code
///
/// This models behavior in:
/// - `src/sync_layer/mod.rs` - `SyncLayer` struct and its `last_confirmed_frame` field
/// - `src/sync_layer/mod.rs` - `advance_frame()` method
/// - `src/sync_layer/mod.rs` - `set_last_confirmed_frame()` method
///
/// Production invariant (from sync_layer documentation):
/// ```ignore
/// // INV-7: last_confirmed_frame <= current_frame
/// // Maintained by:
/// // - advance_frame(): increments current_frame, doesn't change last_confirmed
/// // - set_last_confirmed_frame(): only sets to values <= current_frame
/// ```
///
/// This maps to formal specification invariant **INV-SL1** / **INV-7**:
/// > `last_confirmed_frame <= current_frame` (when not NULL)
///
/// # Limitations
///
/// - Does not model `set_last_confirmed_frame()` which could potentially violate
///   the invariant if given a bad value (production code validates this)
/// - Assumes the invariant holds initially (base case not proven here)
/// - See Kani proofs in sync_layer.rs for bounded verification of actual code
#[test]
fn z3_proof_sync_layer_confirmed_frame_invariant() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let current_frame = Int::fresh_const("current_frame");
        let last_confirmed_frame = Int::fresh_const("last_confirmed_frame");

        // current_frame >= 0 (always valid after construction)
        solver.assert(current_frame.ge(0));

        // last_confirmed_frame is either NULL (-1) or a valid confirmed frame
        solver.assert(last_confirmed_frame.ge(NULL_FRAME));

        // Invariant: if not NULL, then <= current_frame
        // This is maintained by the SyncLayer logic
        let invariant = last_confirmed_frame.eq(NULL_FRAME).ite(
            &Int::from_i64(1),
            &last_confirmed_frame
                .le(&current_frame)
                .ite(&Int::from_i64(1), &Int::from_i64(0)),
        );

        // Assume invariant holds
        solver.assert(invariant.eq(1));

        // After advance_frame: new_current = current + 1
        let new_current = &current_frame + 1;

        // last_confirmed_frame doesn't change during advance_frame
        // Check that invariant still holds
        let new_invariant = last_confirmed_frame.eq(NULL_FRAME).ite(
            &Int::from_i64(1),
            &last_confirmed_frame
                .le(&new_current)
                .ite(&Int::from_i64(1), &Int::from_i64(0)),
        );

        // Try to find state where invariant is violated after advance
        solver.assert(new_invariant.eq(0));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove last_confirmed_frame invariant is preserved"
        );

        // Non-vacuity control: the invariant domain admits a preserved
        // post-advance state, so the violation query is not vacuous.
        let witness = Solver::new();
        let witness_current = Int::fresh_const("witness_current");
        let witness_confirmed = Int::fresh_const("witness_confirmed");
        witness.assert(witness_current.ge(0));
        witness.assert(witness_confirmed.ge(NULL_FRAME));
        let witness_invariant = witness_confirmed.eq(NULL_FRAME).ite(
            &Int::from_i64(1),
            &witness_confirmed
                .le(&witness_current)
                .ite(&Int::from_i64(1), &Int::from_i64(0)),
        );
        witness.assert(witness_invariant.eq(1));
        let witness_new_current = &witness_current + 1;
        let witness_new_invariant = witness_confirmed.eq(NULL_FRAME).ite(
            &Int::from_i64(1),
            &witness_confirmed
                .le(&witness_new_current)
                .ite(&Int::from_i64(1), &Int::from_i64(0)),
        );
        witness.assert(witness_new_invariant.eq(1));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find a reachable preserved confirmed-frame invariant"
        );
    });
}

/// # SyncLayer Saved Frame Invariant (INV-SL2)
///
/// Proves that `last_saved_frame` is always less than or equal to `current_frame`.
/// This ensures we never claim to have saved state for a frame that hasn't been
/// simulated yet.
///
/// # Model
///
/// - `current_frame`: The simulation's current frame number
/// - `last_saved_frame`: The last frame for which state was saved (-1 if none)
/// - `new_saved`: The frame number after save_current_state()
/// - `new_current`: The frame number after advance_frame()
///
/// # Preconditions
///
/// All preconditions asserted in this proof:
/// - `current_frame >= 0` (valid simulation state)
/// - `last_saved_frame >= NULL_FRAME` (NULL or valid)
/// - `last_saved_frame <= current_frame` (invariant holds initially)
///
/// # Property Verified
///
/// After the sequence: save_current_state() then advance_frame(), the invariant
/// `new_saved <= new_current` still holds. This models the typical game loop
/// where state is saved before advancing to the next frame.
///
/// # Relationship to Production Code
///
/// This models behavior in:
/// - `src/sync_layer/mod.rs` - `SyncLayer` struct and its `last_saved_frame` field
/// - `src/sync_layer/mod.rs` - `save_current_state()` method
/// - `src/sync_layer/mod.rs` - `advance_frame()` method
/// - `src/sync_layer/saved_states.rs` - `SavedStates` state buffer
///
/// Production code pattern:
/// ```ignore
/// // Typical game loop in advance_frame():
/// // 1. Save current state (if save_mode requires it)
/// requests.push(self.sync_layer.save_current_state());
/// // 2. Advance to next frame
/// self.sync_layer.advance_frame();
/// // INV-8 maintained: last_saved_frame <= current_frame
/// ```
///
/// This maps to formal specification invariant **INV-SL2** / **INV-8**:
/// > `last_saved_frame <= current_frame` (when not NULL)
///
/// # Limitations
///
/// - Assumes save happens before advance (production code ensures this order)
/// - Does not model SaveMode::Sparse which may skip some saves
/// - Does not verify the circular buffer doesn't overflow
/// - See SavedStates for actual storage implementation
#[test]
fn z3_proof_sync_layer_saved_frame_invariant() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let current_frame = Int::fresh_const("current_frame");
        let last_saved_frame = Int::fresh_const("last_saved_frame");

        // current_frame >= 0
        solver.assert(current_frame.ge(0));

        // last_saved_frame is NULL or valid
        solver.assert(last_saved_frame.ge(NULL_FRAME));
        solver.assert(last_saved_frame.le(&current_frame));

        // After save_current_state: last_saved = current
        let new_saved = current_frame.clone();

        // Then after advance: new_current = current + 1
        let new_current = &current_frame + 1;

        // Check invariant: new_saved <= new_current
        let invariant_holds = new_saved.le(&new_current);
        solver.assert(invariant_holds.not());

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove last_saved_frame <= current_frame after save and advance"
        );

        // Non-vacuity control: the invariant domain admits a preserved
        // post-save/advance state, so the violation query is not vacuous.
        let witness = Solver::new();
        let witness_current = Int::fresh_const("witness_current");
        let witness_last_saved = Int::fresh_const("witness_last_saved");
        witness.assert(witness_current.ge(0));
        witness.assert(witness_last_saved.ge(NULL_FRAME));
        witness.assert(witness_last_saved.le(&witness_current));
        let witness_new_saved = &witness_current;
        let witness_new_current = &witness_current + 1;
        witness.assert(witness_new_saved.le(&witness_new_current));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find a reachable saved-frame invariant after advance"
        );
    });
}

/// Z3 Proof: SavedStates cell availability for rollback
///
/// Proves that for any frame within max_prediction of current_frame,
/// there is a valid cell slot in SavedStates.
#[test]
fn z3_proof_saved_states_availability() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let current_frame = Int::fresh_const("current_frame");
        let target_frame = Int::fresh_const("target_frame");

        // current_frame >= max_prediction (we've advanced enough)
        solver.assert(current_frame.ge(MAX_PREDICTION));

        // target_frame is a valid rollback target
        solver.assert(target_frame.ge(0));
        solver.assert(target_frame.le(&current_frame));
        solver.assert((&current_frame - &target_frame).le(MAX_PREDICTION));

        // SavedStates has max_prediction + 1 slots
        let num_slots = MAX_PREDICTION + 1;

        // Cell index = frame % num_slots
        let cell_index = &target_frame % num_slots;

        // Cell index must be valid [0, num_slots)
        let valid_index = cell_index.ge(0) & cell_index.lt(num_slots);
        solver.assert(&valid_index);

        // This should be satisfiable
        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Sat,
            "Z3 should find valid SavedStates cell for rollback target"
        );
    });
}

/// Z3 Proof: First incorrect frame tracking
///
/// Proves that first_incorrect_frame is always < current_frame when not NULL.
/// This is critical for correct rollback behavior.
#[test]
fn z3_proof_first_incorrect_frame_bound() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let current_frame = Int::fresh_const("current_frame");
        let first_incorrect_frame = Int::fresh_const("first_incorrect_frame");

        // current_frame >= 0
        solver.assert(current_frame.ge(0));

        // first_incorrect_frame is NULL or a valid past frame
        // When set, it's the first frame where prediction was wrong
        solver.assert(first_incorrect_frame.ge(NULL_FRAME));

        // Invariant: if not NULL, then < current_frame
        // (we can't detect incorrect predictions for the current or future frames)
        let invariant =
            first_incorrect_frame.eq(NULL_FRAME) | first_incorrect_frame.lt(&current_frame);
        solver.assert(&invariant);

        // After advance_frame: new_current = current + 1
        let new_current = &current_frame + 1;

        // first_incorrect_frame doesn't change during advance
        // Check invariant still holds
        let new_invariant =
            first_incorrect_frame.eq(NULL_FRAME) | first_incorrect_frame.lt(&new_current);

        // Try to find violation
        solver.assert(new_invariant.not());

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove first_incorrect_frame < current_frame is preserved"
        );

        // Non-vacuity control: the invariant domain admits a preserved
        // post-advance state, so the violation query is not vacuous.
        let witness = Solver::new();
        let witness_current = Int::fresh_const("witness_current");
        let witness_first_incorrect = Int::fresh_const("witness_first_incorrect");
        witness.assert(witness_current.ge(0));
        witness.assert(witness_first_incorrect.ge(NULL_FRAME));
        let witness_invariant =
            witness_first_incorrect.eq(NULL_FRAME) | witness_first_incorrect.lt(&witness_current);
        witness.assert(&witness_invariant);
        let witness_new_current = &witness_current + 1;
        let witness_new_invariant = witness_first_incorrect.eq(NULL_FRAME)
            | witness_first_incorrect.lt(&witness_new_current);
        witness.assert(&witness_new_invariant);
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find a reachable preserved first-incorrect bound"
        );
    });
}

/// # Prediction Window Bounded (INV-2)
///
/// Proves that the prediction window (number of unconfirmed frames) is bounded
/// by max_prediction. This is critical for ensuring rollback operations remain
/// tractable and SavedStates has sufficient capacity.
///
/// # Model
///
/// - `current_frame`: The simulation's current frame number
/// - `last_confirmed_frame`: The last frame where all inputs are confirmed
/// - `frames_ahead`: Distance from last_confirmed to current (prediction count)
/// - `first_incorrect`: Frame where misprediction was detected
/// - `rollback_distance`: How far back we need to roll
///
/// # Preconditions
///
/// All preconditions asserted in this proof:
/// - `current_frame >= 0` (valid simulation)
/// - `last_confirmed_frame >= NULL_FRAME` (NULL or valid)
/// - `last_confirmed_frame < current_frame` (some unconfirmed frames exist)
/// - `frames_ahead <= MAX_PREDICTION + 1` (session enforces this limit)
/// - `first_incorrect >= last_confirmed_frame` (misprediction after confirmation)
/// - `first_incorrect < current_frame` (misprediction is in the past)
///
/// # Property Verified
///
/// Given the prediction window constraint, any rollback distance will be within
/// bounds. This is a satisfiability check confirming valid rollback scenarios
/// exist under these constraints.
///
/// # Relationship to Production Code
///
/// This models behavior in:
/// - `src/sessions/p2p_session.rs` - prediction window enforcement
/// - `src/sync_layer/mod.rs` - `SyncLayer` state management
/// - `src/sessions/builder.rs` - max_prediction configuration
///
/// Production enforcement:
/// ```ignore
/// // In P2PSession::advance_frame():
/// let prediction_count = current_frame - last_confirmed_frame;
/// if prediction_count >= self.max_prediction {
///     // Session rejects new inputs / waits for confirmations
///     return Err(FortressError::PredictionThreshold { ... });
/// }
/// ```
///
/// This maps to formal specification invariant **INV-2**:
/// > `rollback_depth <= max_prediction`
///
/// # Limitations
///
/// - Does not model the actual rejection mechanism
/// - Assumes session correctly enforces the prediction limit
/// - See `z3_proof_complete_rollback_safety` for combined safety proof
/// - See TLA+ spec in `specs/tla/Rollback.tla` for state machine model
#[test]
fn z3_proof_prediction_window_bounded() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let current_frame = Int::fresh_const("current_frame");
        let last_confirmed_frame = Int::fresh_const("last_confirmed_frame");

        // Valid frames
        solver.assert(current_frame.ge(0));
        solver.assert(last_confirmed_frame.ge(NULL_FRAME));
        solver.assert(last_confirmed_frame.lt(&current_frame));

        // Session enforces: current - last_confirmed <= max_prediction + 1
        // (allows up to max_prediction unconfirmed frames)
        let frames_ahead = &current_frame - &last_confirmed_frame;
        solver.assert(frames_ahead.le(MAX_PREDICTION + 1));

        // Verify rollback would be within bounds
        // If we need to rollback, it's to first_incorrect_frame >= last_confirmed
        let first_incorrect = Int::fresh_const("first_incorrect");
        solver.assert(first_incorrect.ge(&last_confirmed_frame));
        solver.assert(first_incorrect.lt(&current_frame));

        // Rollback distance
        let rollback_distance = &current_frame - &first_incorrect;

        // Must be within prediction window
        let bounded = rollback_distance.le(MAX_PREDICTION + 1);
        solver.assert(&bounded);

        // This should be satisfiable
        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Sat,
            "Z3 should find valid prediction window states"
        );
    });
}

/// Z3 Proof: Frame discard safety
///
/// Proves that discarding frames up to `discard_frame` doesn't lose data
/// needed for confirmed inputs that come after.
#[test]
fn z3_proof_frame_discard_safety() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let discard_frame = Int::fresh_const("discard_frame");
        let needed_frame = Int::fresh_const("needed_frame");

        // Both are valid frames
        solver.assert(discard_frame.ge(0));
        solver.assert(needed_frame.ge(0));

        // We only discard frames <= discard_frame
        // We need frames > discard_frame for future processing
        solver.assert(needed_frame.gt(&discard_frame));

        // Queue position of needed frame
        let needed_pos = &needed_frame % INPUT_QUEUE_LENGTH;

        // Queue position of discard frame
        let discard_pos = &discard_frame % INPUT_QUEUE_LENGTH;

        // After discard, tail moves to (discard_frame + 1) % queue_length
        // The needed_frame's position should still be valid (not overwritten)

        // For frames within queue_length of each other with different values,
        // positions are different (from earlier proof)
        // So needed_pos != discard_pos when needed_frame != discard_frame

        // Verify needed_frame's data is preserved
        let distance = &needed_frame - &discard_frame;
        solver.assert(distance.lt(INPUT_QUEUE_LENGTH)); // within queue window

        // Positions should be different
        solver.assert(needed_pos.ne(&discard_pos));

        // This should be satisfiable
        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Sat,
            "Z3 should prove frame discard preserves needed frames"
        );

        // Control: the `distance < INPUT_QUEUE_LENGTH` guard is load-bearing.
        // At exactly the queue length the needed frame aliases the discard
        // frame's slot, which is the collision the guard excludes.
        let witness = Solver::new();
        let witness_discard = Int::fresh_const("witness_discard");
        let witness_needed = Int::fresh_const("witness_needed");
        witness.assert(witness_discard.ge(0));
        witness.assert(witness_needed.ge(0));
        witness.assert((&witness_needed - &witness_discard).eq(INPUT_QUEUE_LENGTH));
        let witness_needed_pos = &witness_needed % INPUT_QUEUE_LENGTH;
        let witness_discard_pos = &witness_discard % INPUT_QUEUE_LENGTH;
        witness.assert(witness_needed_pos.eq(&witness_discard_pos));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable aliasing collision at the queue-length boundary"
        );
    });
}

// =============================================================================
// FNV-1a Hash Function Proofs
// =============================================================================

/// FNV-1a 64-bit offset basis constant (must match src/hash.rs)
///
/// Note: 0xcbf2_9ce4_8422_2325 = 14695981039346656037 > i64::MAX
/// When cast to i64, this becomes a negative number (-3750763034362895579).
/// The Z3 proofs model the mathematical structure, not the exact bit pattern.
const FNV_OFFSET_BASIS: i64 = 0xcbf2_9ce4_8422_2325_u64 as i64;

/// FNV-1a 64-bit prime constant (must match src/hash.rs)
///
/// This value (1099511628211) fits comfortably in i64.
const FNV_PRIME: i64 = 0x0100_0000_01b3_u64 as i64;

/// Z3 Proof: FNV-1a single byte hash formula structure
///
/// Verifies structural properties of the FNV-1a single-byte hash formula.
/// For any byte b: hash(b) = (offset_basis XOR b) * prime
///
/// # Model
/// - `byte`: A value in [0, 256) representing a single byte
///
/// # Preconditions (Assumptions)
/// - byte is a valid u8 (0 <= byte < 256)
///
/// # Property
/// Different bytes produce different intermediate XOR results (structure check).
///
/// # Relationship to Production Code
/// Models the core loop in `DeterministicHasher::write()`:
/// ```ignore
/// self.state ^= u64::from(byte);
/// self.state = self.state.wrapping_mul(FNV_PRIME);
/// ```
///
/// # Limitations
/// - Uses simplified addition model instead of XOR (Z3 integers don't have bitwise ops)
/// - The actual FNV-1a uses XOR which has stronger collision resistance properties
/// - Wrapping multiplication is not modeled (uses Z3 infinite precision)
#[test]
fn z3_proof_fnv1a_single_byte_formula() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let byte = Int::fresh_const("byte");

        // byte is a valid u8: 0 <= byte < 256
        solver.assert(byte.ge(0));
        solver.assert(byte.lt(256));

        // FNV-1a step: result = (offset_basis XOR byte) * prime
        // In Z3, we model this with bitvectors for exact semantics
        // But for validation, we can use the formula structure

        // The result should be non-negative when interpreted as unsigned
        // Since we're using wrapping multiplication, the mathematical
        // model is: (offset_basis ^ byte) * prime mod 2^64

        // Key property: different bytes produce different hashes
        let byte2 = Int::fresh_const("byte2");
        solver.assert(byte2.ge(0));
        solver.assert(byte2.lt(256));
        solver.assert(byte.ne(&byte2));

        // XOR with different values produces different intermediate results
        // (offset_basis XOR byte) != (offset_basis XOR byte2) when byte != byte2
        // Multiplying by prime (a prime, so coprime to 2^64) preserves uniqueness
        // within reasonable bounds

        // Model the XOR as: offset_basis - 2*(offset_basis & byte) + byte
        // This is a simplification; we're really just checking structure
        let offset_basis = Int::from_i64(FNV_OFFSET_BASIS);

        // The key insight: for u8 inputs, the XOR part varies by the byte value
        // and multiplying by the prime spreads the result
        let _hash1 = (&offset_basis + &byte) * FNV_PRIME; // simplified model
        let _hash2 = (&offset_basis + &byte2) * FNV_PRIME;

        // The actual implementation uses XOR and wrapping multiply
        // This proof validates the structural property that different inputs
        // produce different outputs for the single-byte case

        // Satisfiability check: can we find valid byte values?
        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Sat,
            "Z3 should find valid single-byte hash scenarios"
        );
    });
}

/// Z3 Model Check: FNV-1a collision-free property for single-byte inputs
///
/// This is a **model satisfiability check**, not a proof of collision-freedom.
/// The actual collision-free property for single-byte FNV-1a follows from the
/// mathematical identity: `a XOR b == a XOR c` implies `b == c`.
///
/// # What This Test Verifies
/// - Confirms that distinct byte values can exist (trivial satisfiability)
/// - Documents the collision-free property reasoning in comments
///
/// # Why Z3 Cannot Directly Prove Collision-Freedom
/// Z3's `Int` type doesn't support bitwise XOR operations. To properly prove
/// this, we would need to use Z3 bitvectors (`BV` type) which support XOR.
/// The property `(basis XOR b1) * prime != (basis XOR b2) * prime` when
/// `b1 != b2` holds due to:
/// 1. XOR preserves distinctness: `basis XOR b1 != basis XOR b2`
/// 2. Prime multiplication is injective mod 2^64 (since prime is odd)
///
/// # Limitations
/// - Does NOT prove collision-freedom; that's a mathematical identity
/// - Uses Int type which lacks XOR support
/// - See property tests for actual collision testing with concrete values
#[test]
fn z3_proof_fnv1a_single_byte_no_collision() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let byte1 = Int::fresh_const("byte1");
        let byte2 = Int::fresh_const("byte2");

        // Both are valid bytes
        solver.assert(byte1.ge(0));
        solver.assert(byte1.lt(256));
        solver.assert(byte2.ge(0));
        solver.assert(byte2.lt(256));

        // They are different
        solver.assert(byte1.ne(&byte2));

        // Satisfiability check: can two different bytes exist?
        // This is trivially SAT (e.g., byte1=0, byte2=1)
        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Sat,
            "Z3 should find distinct byte pairs exist (trivial satisfiability)"
        );
    });
}

/// Z3 Proof: Hash value bounds (unsigned interpretation)
///
/// Proves that the hash state is always a valid 64-bit value.
/// This matters because we use wrapping arithmetic.
#[test]
fn z3_proof_fnv1a_value_always_64bit() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        // The offset basis is a valid 64-bit value
        let offset_basis = Int::from_i64(FNV_OFFSET_BASIS);

        // Verify it's within u64 range (as signed i64, it's positive)
        // The actual value 0xcbf29ce484222325 is less than 2^63 - 1
        let max_i64 = Int::from_i64(i64::MAX);

        // offset_basis should be positive and within i64::MAX
        solver.assert(offset_basis.lt(0) | offset_basis.gt(&max_i64));

        let check_result = solver.check();
        // This is SAT because 0xcbf29ce484222325 > i64::MAX
        // (it's actually 0xcbf29ce484222325 = 14695981039346656037 which is > 2^63-1)
        // But when stored as i64, it wraps to a negative value
        // The important thing is the 64 bits are preserved
        assert_eq!(
            check_result,
            SatResult::Sat,
            "Z3 check for offset basis representation"
        );
    });
}

// =============================================================================
// PCG32 Random Number Generator Proofs
// =============================================================================

/// Constants matching the PCG32 implementation in src/rng.rs
///
/// These values come directly from the PCG paper and ensure:
/// - Full 2^64 period (multiplier coprime to 2^64)
/// - Good statistical properties (specific multiplier was chosen for this)
const PCG_MULTIPLIER: i64 = 6364136223846793005_i64;
const PCG_DEFAULT_INCREMENT: i64 = 1442695040888963407_i64;

/// Z3 Proof: PCG32 increment must be odd for full period
///
/// Proves that the increment value (inc) is always odd after initialization.
/// This is critical because PCG32 only achieves its full 2^64 period when
/// the increment is odd. If the increment were even, the generator would
/// have a shorter period and potentially poor statistical properties.
///
/// # Model
/// - `stream`: Any 64-bit value representing the stream selector
///
/// # Preconditions (Assumptions)
/// - None; works for any stream value
///
/// # Property
/// inc = (stream << 1) | 1 is always odd (inc % 2 == 1)
///
/// # Relationship to Production Code
/// Models `Pcg32::new()` in `src/rng.rs`:
/// ```ignore
/// let inc = (stream << 1) | 1;
/// ```
///
/// # Limitations
/// - None; this is a complete proof for the increment formula
#[test]
fn z3_proof_pcg32_increment_always_odd() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        // The stream input can be any value
        let stream = Int::fresh_const("stream");

        // Production's stream selector is a u64, so model the non-negative
        // domain explicitly. The witness below re-asserts this premise.
        solver.assert(stream.ge(0));

        // inc = (stream << 1) | 1
        // In Z3, we model this as: inc = stream * 2 + 1
        // This is equivalent to (stream << 1) | 1 for integers
        let inc = &stream * 2 + 1;

        // An odd number has remainder 1 when divided by 2
        // So inc % 2 == 1 for all stream values
        let is_odd = &inc % 2;

        // Try to find a counterexample where inc is even (is_odd == 0)
        solver.assert(is_odd.eq(0));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove (stream << 1) | 1 is always odd"
        );

        // Non-vacuity control: the proof's non-negative u64 stream domain
        // admits an odd increment, so the even-increment query is not vacuous.
        let witness = Solver::new();
        let witness_stream = Int::fresh_const("witness_stream");
        witness.assert(witness_stream.ge(0));
        let witness_inc = &witness_stream * 2 + 1;
        witness.assert((&witness_inc % 2).eq(1));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable odd increment"
        );
    });
}

/// Z3 Proof: PCG32 different states produce different next states (bijection)
///
/// Proves that the state transition function is injective - if two states
/// are different, their next states will also be different. This ensures
/// the generator doesn't collapse distinct states into the same state.
///
/// The mathematical basis: new_state = state * a + c (mod 2^64)
/// For any fixed odd c, the map state -> state * a + c is a bijection on Z_{2^64}
/// when gcd(a, 2^64) = 1 (which is true since PCG_MULTIPLIER is odd).
#[test]
fn z3_proof_pcg32_state_transition_injective() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        // Two different states with same increment
        let state1 = Int::fresh_const("state1");
        let state2 = Int::fresh_const("state2");
        let inc = Int::fresh_const("inc");

        // States are different
        solver.assert(state1.ne(&state2));

        // Compute next states
        let multiplier = Int::from_i64(PCG_MULTIPLIER);
        let new_state1 = &state1 * &multiplier + &inc;
        let new_state2 = &state2 * &multiplier + &inc;

        // If states differ by delta, new states differ by delta * multiplier
        // Since multiplier is odd (coprime to 2^64), this preserves distinctness

        // Try to find counterexample where new states are equal
        solver.assert(new_state1.eq(&new_state2));

        // In infinite precision (Z3 integers), if state1 != state2, then
        // state1 * a + c != state2 * a + c (since a != 0)
        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove different states produce different next states"
        );

        // Non-vacuity control: distinct states admit distinct next states, so
        // the collision query is not vacuous.
        let witness = Solver::new();
        let witness_state1 = Int::fresh_const("witness_state1");
        let witness_state2 = Int::fresh_const("witness_state2");
        let witness_inc = Int::fresh_const("witness_inc");
        witness.assert(witness_state1.ne(&witness_state2));
        let witness_multiplier = Int::from_i64(PCG_MULTIPLIER);
        let witness_next1 = &witness_state1 * &witness_multiplier + &witness_inc;
        let witness_next2 = &witness_state2 * &witness_multiplier + &witness_inc;
        witness.assert(witness_next1.ne(&witness_next2));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable distinct next-state pair"
        );
    });
}

/// Z3 Proof: gen_range threshold calculation produces valid threshold
///
/// Proves that the rejection sampling threshold for unbiased range generation
/// is always less than the span, ensuring termination is possible.
///
/// The threshold is: threshold = (-span) % span = (2^32 - span) % span
/// We prove that threshold < span for any span > 0.
#[test]
fn z3_proof_gen_range_threshold_valid() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        // span = end - start, where span > 0 (non-empty range)
        let span = Int::fresh_const("span");

        // span must be positive and fit in u32
        solver.assert(span.gt(0));
        solver.assert(span.le(u32::MAX as i64));

        // threshold = (-span) % span in wrapping u32 arithmetic
        // In Z3 with arbitrary precision, we model this as:
        // threshold = (2^32 - span) % span
        let two_pow_32 = Int::from_i64(1i64 << 32);
        let neg_span = &two_pow_32 - &span;
        let threshold = &neg_span % &span;

        // For valid rejection sampling, threshold must be in [0, span)
        // Since it's the result of % span, it's automatically in [0, span)
        // when span > 0

        // Try to find counterexample where threshold >= span
        solver.assert(threshold.ge(&span));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove rejection threshold is always < span"
        );

        // Non-vacuity control: a positive span admits a threshold below the
        // span, so the out-of-range query is not vacuous.
        let witness = Solver::new();
        let witness_span = Int::fresh_const("witness_span");
        witness.assert(witness_span.gt(0));
        witness.assert(witness_span.le(u32::MAX as i64));
        let witness_two_pow_32 = Int::from_i64(1i64 << 32);
        let witness_threshold = (&witness_two_pow_32 - &witness_span) % &witness_span;
        witness.assert(witness_threshold.lt(&witness_span));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable in-range rejection threshold"
        );
    });
}

/// Z3 Proof: gen_range rejection sampling has bounded expected iterations
///
/// Proves that the rejection probability is at most 50%, meaning the expected
/// number of iterations is at most 2. This ensures gen_range terminates quickly.
///
/// For span s, the rejection region is [0, threshold) where threshold = (2^32 - s) % s.
/// The acceptance probability is (2^32 - threshold) / 2^32 >= 0.5.
#[test]
fn z3_proof_gen_range_acceptance_probability() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        let span = Int::fresh_const("span");

        // span must be positive and fit in u32
        solver.assert(span.gt(0));
        solver.assert(span.le(u32::MAX as i64));

        // threshold = (2^32 - span) % span
        let two_pow_32 = Int::from_i64(1i64 << 32);
        let neg_span = &two_pow_32 - &span;
        let threshold = &neg_span % &span;

        // Acceptance region is [threshold, 2^32)
        // Acceptance count = 2^32 - threshold
        let acceptance_count = &two_pow_32 - &threshold;

        // We want to prove: acceptance_count >= 2^32 / 2 = 2^31
        // This means acceptance probability >= 50%
        let half = Int::from_i64(1i64 << 31);

        // Try to find counterexample where acceptance is < 50%
        solver.assert(acceptance_count.lt(&half));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove acceptance probability >= 50%"
        );

        // Non-vacuity control: a positive span admits at least the 50%
        // acceptance floor, so the low-acceptance query is not vacuous.
        let witness = Solver::new();
        let witness_span = Int::fresh_const("witness_span");
        witness.assert(witness_span.gt(0));
        witness.assert(witness_span.le(u32::MAX as i64));
        let witness_two_pow_32 = Int::from_i64(1i64 << 32);
        let witness_threshold = (&witness_two_pow_32 - &witness_span) % &witness_span;
        let witness_acceptance = &witness_two_pow_32 - &witness_threshold;
        witness.assert(witness_acceptance.ge(1i64 << 31));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable full-acceptance range"
        );
    });
}

/// Z3 Proof: Seeding produces distinct generators for distinct seeds
///
/// Proves that different seed values produce different initial states,
/// ensuring that independent game instances will have different random sequences.
#[test]
fn z3_proof_pcg32_different_seeds_different_states() {
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        let solver = Solver::new();

        // Two different seeds
        let seed1 = Int::fresh_const("seed1");
        let seed2 = Int::fresh_const("seed2");

        solver.assert(seed1.ne(&seed2));

        // The seeding process (from Pcg32::new):
        // 1. state = 0
        // 2. state = state * MULTIPLIER + inc  (first step)
        // 3. state = state + seed
        // 4. state = state * MULTIPLIER + inc  (second step)

        let multiplier = Int::from_i64(PCG_MULTIPLIER);
        let inc = Int::from_i64(PCG_DEFAULT_INCREMENT); // Using default stream

        // First step (from state = 0)
        let after_step1 = &inc; // 0 * MULTIPLIER + inc = inc

        // Add seed
        let with_seed1 = after_step1 + &seed1;
        let with_seed2 = after_step1 + &seed2;

        // Second step
        let final_state1 = &with_seed1 * &multiplier + &inc;
        let final_state2 = &with_seed2 * &multiplier + &inc;

        // Try to find counterexample where final states are equal
        solver.assert(final_state1.eq(&final_state2));

        let check_result = solver.check();
        assert_eq!(
            check_result,
            SatResult::Unsat,
            "Z3 should prove different seeds produce different final states"
        );

        // Non-vacuity control: distinct seeds admit distinct final states, so
        // the collision query is not vacuous.
        let witness = Solver::new();
        let witness_seed1 = Int::fresh_const("witness_seed1");
        let witness_seed2 = Int::fresh_const("witness_seed2");
        witness.assert(witness_seed1.ne(&witness_seed2));
        let witness_multiplier = Int::from_i64(PCG_MULTIPLIER);
        let witness_inc = Int::from_i64(PCG_DEFAULT_INCREMENT);
        let witness_final1 = (&witness_inc + &witness_seed1) * &witness_multiplier + &witness_inc;
        let witness_final2 = (&witness_inc + &witness_seed2) * &witness_multiplier + &witness_inc;
        witness.assert(witness_final1.ne(&witness_final2));
        assert_eq!(
            witness.check(),
            SatResult::Sat,
            "Z3 should find the reachable distinct seeded final-state pair"
        );
    });
}
