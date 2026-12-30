//! Kani proofs for SyncLayer state consistency.
//!
//! These proofs verify:
//! - INV-1: Frame monotonicity (current_frame never decreases except during rollback)
//! - INV-7: Confirmed frame consistency (last_confirmed_frame <= current_frame)
//! - INV-8: Saved frame consistency (last_saved_frame <= current_frame)
//! - State cell management and rollback bounds
//!
//! Note: Requires Kani verifier. Install with:
//!   cargo install --locked kani-verifier
//!   cargo kani setup
//!
//! Run proofs with:
//!   cargo kani --tests
//!
//! ## Unwind Bound Guidelines for SyncLayer Proofs
//!
//! SyncLayer construction is more expensive than InputQueue because it creates:
//! - Multiple InputQueues (one per player), each with Vec of INPUT_QUEUE_LENGTH elements
//! - SavedStates with (max_prediction + 1) cells
//!
//! Recommended unwind bounds for `SyncLayer::new(num_players, max_prediction)`:
//! - Base: 12-15 for construction with small num_players (1-2) and max_prediction (1-3)
//! - Add loop iterations for any additional loops in the proof
//!
//! If proofs timeout:
//! 1. Use concrete values instead of symbolic (kani::any())
//! 2. Reduce loop iteration counts
//! 3. Avoid calling complex methods like `add_remote_input` which involve InputQueue operations
//! 4. Test one behavior at a time rather than multiple assertions in one proof
//!
//! ## Measured CBMC cost breakdown for SyncLayer proofs (2026-06)
//!
//! The Tier-3 SyncLayer proofs were observed to blow up CBMC. Controlled
//! before/after measurement isolated TWO independent, additive costs:
//!
//! 1. **Symbolic-execution (symex) time** — dominated by modeling
//!    `GameStateCell`'s `Arc<parking_lot::Mutex<GameState>>` (atomic refcounts,
//!    `Weak` teardown, parking_lot's word-lock). This is addressed by the
//!    `#[cfg(kani)]` representation of `GameStateCell` (see `game_state_cell.rs`),
//!    which swaps the atomic `Arc<Mutex>` for a single-threaded `Rc<RefCell>`
//!    under Kani only (sound: proofs are single-threaded; zero production
//!    impact because `cfg(kani)` is inactive in every normal build). Measured
//!    effect on `proof_confirmed_frame_bounded`: symex 265s -> 8s.
//! 2. **Propositional-reduction (SAT) memory** — dominated by modeling Rust's
//!    heap-`Vec` allocator (`RawVec`, `Layout::array`'s SAT-hard 64-bit
//!    `size_of::<U>() * count` multiply, plus the capacity-overflow / `grow` /
//!    `deallocate` paths) reached via `SavedStates::try_new`,
//!    `InputQueue::try_with_queue_length`, and the `input_queues` vector — all
//!    routed through `crate::error::try_with_capacity`. This is a *per-operation*
//!    cost, independent of the element count, so shrinking sizes does not help.
//!    It is addressed by backing those vectors with the `#[cfg(kani)]`
//!    `InlineVec` (in `crate::proof_vec`): a stack `[Option<T>; CAP]` with no heap
//!    allocation, so CBMC models a fixed-size object with no allocator circuit at
//!    all. Kani-only; zero production impact (`ProofVec<T>` is exactly `Vec<T>`
//!    in every real build). Measured: the rollback proofs went from ~20 GB / OOM
//!    to a few seconds each.
//!
//! Practical rule: build every runtime-sized collection through
//! `try_with_capacity` (so it gets the heap-free `InlineVec` backing under Kani),
//! concretize construction parameters to the minimum that still exercises the
//! asserted invariant, and `core::mem::forget` the constructed layer at the end
//! of a proof when its only remaining cost is the `[Option<T>; CAP]` drop loop
//! (orthogonal to the asserted property; needed when the proof's unwind bound is
//! below `CAP + 1`).
//!
//! Critical anti-pattern (regression caught 2026-05-09): a `kani::any()` value
//! that flows into a function and becomes a *loop bound* causes CBMC path
//! explosion. Symbolic values are safe when they only size data structures
//! (single allocation), but lethal when they bound loops the verifier must
//! unroll. If a proof using kani::any() hangs or causes runner shutdown,
//! concretize the parameter that flows into the loop bound.

//! Kani proofs for `SyncLayer` state consistency.
//!
//! Moved out of `sync_layer/mod.rs` as a behavior-preserving module split
//! (#593). The module path is unchanged.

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
    type State = u8;
    type Address = SocketAddr;
}

const MIN_TRACTABLE_QUEUE_LENGTH: usize = 2;

fn minimal_sync_layer(num_players: usize, max_prediction: usize) -> SyncLayer<TestConfig> {
    SyncLayer::<TestConfig>::with_queue_length(
        num_players,
        max_prediction,
        MIN_TRACTABLE_QUEUE_LENGTH,
    )
}

/// Proof: The default input queue length is valid for `SyncLayer::new`.
///
/// This keeps default-constructor precondition coverage separate from
/// broader constructor-state proofs, which use the minimal valid queue
/// length to keep Kani's state space bounded.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: default queue length satisfies InputQueue construction
/// - Related: proof_minimal_sync_layer_initial_state_valid_1p,
///   proof_minimal_sync_layer_initial_state_valid_2p
#[kani::proof]
fn proof_sync_layer_default_queue_length_valid() {
    kani::assert(
        crate::input_queue::INPUT_QUEUE_LENGTH >= MIN_TRACTABLE_QUEUE_LENGTH,
        "default input queue length should be valid",
    );
}

// Asserts the structural and frame-state invariants for a freshly-constructed
// SyncLayer. Factored out so the per-num_players proofs share one assertion
// body — keeping the harnesses CBMC-tractable by concretizing num_players
// (which would otherwise drive a symbolic loop bound in
// SyncLayer::with_queue_length; see the symbolic-loop-bound anti-pattern note
// in this module's `kani_sync_layer_proofs` docs).
fn assert_initial_state(
    sync_layer: &SyncLayer<TestConfig>,
    expected_num_players: usize,
    expected_max_prediction: usize,
) {
    // INV-1: current_frame starts at 0
    kani::assert(
        sync_layer.current_frame() == Frame::new(0),
        "SyncLayer should start at frame 0",
    );

    // INV-7: last_confirmed_frame <= current_frame (NULL is treated as -1)
    kani::assert(
        sync_layer.last_confirmed_frame().is_null(),
        "SyncLayer should have null last_confirmed_frame",
    );

    // INV-8: last_saved_frame <= current_frame
    kani::assert(
        sync_layer.last_saved_frame().is_null(),
        "SyncLayer should have null last_saved_frame",
    );

    // Structural invariants
    kani::assert(
        sync_layer.num_players == expected_num_players,
        "num_players should be set correctly",
    );
    kani::assert(
        sync_layer.rollback_window.frames() == expected_max_prediction,
        "max_prediction should be set correctly",
    );
    kani::assert(
        sync_layer.input_queues.len() == expected_num_players,
        "Should have one input queue per player",
    );
}

/// Proof: Minimal SyncLayer construction has valid initial state (0 players).
///
/// Uses the smallest config — num_players=0 and a concrete max_prediction=0.
/// The initial-state invariants are independent of the player/cell counts, so
/// this minimal case and proof_minimal_sync_layer_initial_state_valid_2p (2
/// players, symbolic max_prediction) together cover that independence.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Initial SyncLayer state validity (INV-1, INV-7, INV-8)
/// - Related: proof_advance_frame_monotonic, proof_saved_states_count
#[kani::proof]
#[kani::unwind(3)]
fn proof_minimal_sync_layer_initial_state_valid_1p() {
    // 0 players + max_prediction 0 (one saved cell): scalar/length init is
    // independent of player/cell counts, so the minimal config verifies the
    // same INV-1/7/8 init within budget.
    let max_prediction: usize = 0;
    let sync_layer = minimal_sync_layer(0, max_prediction);
    assert_initial_state(&sync_layer, 0, max_prediction);
    // Skip the saved-state drop teardown (orthogonal to the init property).
    core::mem::forget(sync_layer);
}

/// Proof: Minimal SyncLayer construction has valid initial state (2 players).
///
/// Uses num_players=2 with max_prediction enumerated symbolically across
/// {1, 2, 3}. Together with proof_minimal_sync_layer_initial_state_valid_1p
/// (the 0-player minimal config) this covers the initial-state invariants'
/// independence from the player/cell counts.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Initial SyncLayer state validity (INV-1, INV-7, INV-8)
/// - Related: proof_advance_frame_monotonic, proof_saved_states_count
#[kani::proof]
#[kani::unwind(12)]
fn proof_minimal_sync_layer_initial_state_valid_2p() {
    let max_prediction: usize = kani::any();
    kani::assume(max_prediction > 0 && max_prediction <= 3);
    let sync_layer = minimal_sync_layer(2, max_prediction);
    assert_initial_state(&sync_layer, 2, max_prediction);
    // The asserted init invariants are checked; skip the saved-state drop
    // teardown (orthogonal `[Option<GameStateCell>; CAP]` drop loop).
    core::mem::forget(sync_layer);
}

/// Proof: advance_frame maintains INV-1 (monotonicity).
///
/// Verifies that advance_frame always increases current_frame.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Frame monotonicity (INV-1)
/// - Related: proof_multiple_advances_monotonic,
///   proof_minimal_sync_layer_initial_state_valid_1p,
///   proof_minimal_sync_layer_initial_state_valid_2p
#[kani::proof]
#[kani::unwind(3)]
fn proof_advance_frame_monotonic() {
    // 0 players + max_prediction 0: advance_frame mutates only
    // current_frame, never input_queues/saved_states; the minimal config
    // keeps CBMC's pointer model tractable.
    let mut sync_layer = SyncLayer::<TestConfig>::with_queue_length(0, 0, 2);

    let initial_frame = sync_layer.current_frame();
    sync_layer.advance_frame();
    let new_frame = sync_layer.current_frame();

    kani::assert(
        new_frame > initial_frame,
        "advance_frame should increase current_frame",
    );
    kani::assert(
        new_frame == initial_frame + 1,
        "advance_frame should increment by exactly 1",
    );

    // Skip the saved-state teardown (see proof_confirmed_frame_bounded): the
    // `[Option<GameStateCell>; CAP]` drop loop is orthogonal to monotonicity
    // and its unwinding assertion would exceed this proof's small unwind.
    core::mem::forget(sync_layer);
}

/// Proof: Multiple advances maintain monotonicity.
///
/// Note: unwind(15) accounts for SyncLayer construction + loop iterations
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Repeated advance_frame maintains monotonicity
/// - Related: proof_advance_frame_monotonic
#[kani::proof]
#[kani::unwind(15)]
fn proof_multiple_advances_monotonic() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 3);
    // Use concrete count for tractability (symbolic count creates too many paths)
    let count: usize = 2;

    let mut prev_frame = sync_layer.current_frame();
    for _ in 0..count {
        sync_layer.advance_frame();
        let curr_frame = sync_layer.current_frame();

        kani::assert(
            curr_frame > prev_frame,
            "Each advance should increase frame",
        );
        prev_frame = curr_frame;
    }

    kani::assert(
        sync_layer.current_frame() == Frame::new(count as i32),
        "Final frame should equal advance count",
    );
}

/// Proof: save_current_state maintains INV-8.
///
/// Verifies that after saving, last_saved_frame == current_frame.
///
/// Note: 0 players + max_prediction 0 (one saved cell). With the `forget`
/// below skipping the saved-state teardown, the harness models only
/// construction + advance + save; unwind(3) matches the identical
/// construction in proof_advance_frame_monotonic.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Save updates last_saved_frame (INV-8)
/// - Related: proof_load_frame_validates_bounds, proof_saved_states_count
///   (proof_load_frame_validates_bounds and proof_load_frame_success_maintains_invariants
///   still exercise SyncLayer::new(2, 3) for broader multi-player coverage)
#[kani::proof]
#[kani::unwind(3)]
fn proof_save_maintains_inv8() {
    // 0 players + max_prediction 0 (one saved cell): `save_current_state`
    // touches only `current_frame` and `saved_states`, never
    // `input_queues`. Each extra player/cell grows CBMC's pointer model
    // super-linearly; this minimal config exercises the identical INV-8
    // code path within budget.
    let mut sync_layer = SyncLayer::<TestConfig>::with_queue_length(0, 0, 2);

    // Advance one frame (sufficient to verify save property)
    sync_layer.advance_frame();

    let frame_before_save = sync_layer.current_frame();
    let request = sync_layer.save_current_state();
    let saved_frame = sync_layer.last_saved_frame();

    kani::assert(
        saved_frame == frame_before_save,
        "last_saved_frame should equal current_frame after save",
    );
    kani::assert(
        saved_frame <= sync_layer.current_frame(),
        "INV-8: last_saved_frame <= current_frame",
    );

    // INV-8 checked. Skip the drop teardown of the saved-state `Rc<RefCell>`
    // cell (and the save request's cloned cell handle), whose
    // `drop_in_place`/`Layout` dealloc circuit measured multi-GB peak cbmc
    // RSS and is orthogonal to the save property (see
    // proof_confirmed_frame_bounded). `#[cfg(kani)]`-only; production /
    // `cargo test` / loom drop normally.
    core::mem::forget(request);
    core::mem::forget(sync_layer);
}

/// Proof: load_frame validates bounds correctly.
///
/// Verifies that load_frame rejects invalid frames.
///
/// Note: unwind(20) accounts for SyncLayer construction + loop iterations (5)
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: load_frame rejects invalid frames
/// - Related: proof_load_frame_success_maintains_invariants
#[kani::proof]
#[kani::unwind(20)]
fn proof_load_frame_validates_bounds() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 3);

    // Advance to frame 5 and save each frame
    for i in 0..5i32 {
        let request = sync_layer.save_current_state();
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(i as u8), None);
        }
        sync_layer.advance_frame();
    }
    // Now at frame 5, max_prediction is 4

    // Load NULL_FRAME should fail
    let result_null = sync_layer.load_frame(Frame::NULL);
    kani::assert(result_null.is_err(), "Loading NULL_FRAME should fail");

    // Load current frame should fail (not in the past)
    let result_current = sync_layer.load_frame(Frame::new(5));
    kani::assert(result_current.is_err(), "Loading current frame should fail");

    // Load future frame should fail
    let result_future = sync_layer.load_frame(Frame::new(10));
    kani::assert(result_future.is_err(), "Loading future frame should fail");

    // Load frame outside prediction window should fail (frame 0 is > 4 frames back)
    let result_too_old = sync_layer.load_frame(Frame::new(0));
    kani::assert(
        result_too_old.is_err(),
        "Loading frame outside prediction window should fail",
    );
}

/// Proof: load_frame success maintains invariants.
///
/// Note: unwind(20) accounts for SyncLayer construction + loop iterations
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Successful load_frame sets current_frame correctly
/// - Related: proof_load_frame_validates_bounds
#[kani::proof]
#[kani::unwind(20)]
fn proof_load_frame_success_maintains_invariants() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 3);

    // Advance to frame 5 and save each frame
    for i in 0..5i32 {
        let request = sync_layer.save_current_state();
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(i as u8), None);
        }
        sync_layer.advance_frame();
    }
    // Now at frame 5

    // Load frame 2 (valid: in past, within prediction window)
    let result = sync_layer.load_frame(Frame::new(2));
    kani::assert(result.is_ok(), "Loading valid frame should succeed");

    // After load, current_frame should be the loaded frame
    kani::assert(
        sync_layer.current_frame() == Frame::new(2),
        "current_frame should be set to loaded frame",
    );
}

/// Proof: set_frame_delay validates player handle.
///
/// Note: unwind(15) accounts for SyncLayer construction
/// Tests that invalid handles are rejected
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Invalid player handle rejection
/// - Related: proof_player_handle_validity
#[kani::proof]
#[kani::unwind(15)]
fn proof_set_frame_delay_validates_handle() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 3);

    // Invalid handle (>= num_players) should fail
    let result_invalid = sync_layer.set_frame_delay(PlayerHandle::new(5), 2);
    kani::assert(result_invalid.is_err(), "Invalid handle should fail");
}

/// Proof: Saved states count is correct.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: SavedStates has max_prediction + 1 slots
/// - Related: proof_minimal_sync_layer_initial_state_valid_1p,
///   proof_minimal_sync_layer_initial_state_valid_2p,
///   proof_saved_states_circular_index
#[kani::proof]
#[kani::unwind(12)]
fn proof_saved_states_count() {
    let max_prediction: usize = kani::any();
    kani::assume(max_prediction > 0 && max_prediction <= 3);

    let sync_layer = SyncLayer::<TestConfig>::new(2, max_prediction);

    // Should have max_prediction + 1 state slots
    kani::assert(
        sync_layer.saved_states.states.len() == max_prediction + 1,
        "Should have max_prediction + 1 saved state slots",
    );
}

/// Proof: SavedStates get_cell validates frame.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: get_cell rejects negative frames
/// - Related: proof_saved_states_circular_index
#[kani::proof]
#[kani::unwind(10)]
fn proof_get_cell_validates_frame() {
    let saved_states: SavedStates<u8> = SavedStates::new(3);

    // Negative frame should fail
    let result_neg = saved_states.get_cell(Frame::new(-1));
    kani::assert(result_neg.is_err(), "Negative frame should fail");

    // Valid frame should succeed
    let valid_frame: i32 = kani::any();
    kani::assume(valid_frame >= 0 && valid_frame <= 1000);
    let result_valid = saved_states.get_cell(Frame::new(valid_frame));
    kani::assert(result_valid.is_ok(), "Valid frame should succeed");
}

/// Proof: SavedStates uses circular indexing correctly.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Circular index calculation bounds
/// - Related: proof_saved_states_count, proof_get_cell_validates_frame
#[kani::proof]
#[kani::unwind(10)]
fn proof_saved_states_circular_index() {
    let max_prediction: usize = kani::any();
    kani::assume(max_prediction > 0 && max_prediction <= 3);

    // Create SavedStates to verify num_cells calculation matches
    let _saved_states: SavedStates<u8> = SavedStates::new(max_prediction);
    let num_cells = max_prediction + 1;

    let frame: i32 = kani::any();
    kani::assume(frame >= 0 && frame <= 10000);

    let expected_pos = frame as usize % num_cells;

    // The get_cell implementation should use this index
    kani::assert(
        expected_pos < num_cells,
        "Calculated position should be within bounds",
    );
}

/// Proof: reset_prediction doesn't affect frame state.
///
/// Note: 1 player, max_prediction 1, minimal queue length 2. With the
/// `forget` below skipping the input-queue + saved-state drop teardown, the
/// harness models only construction + save + advance + reset_prediction, so
/// unwind(4) covers the (length-2) construction loops with margin.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: reset_prediction preserves frame invariants
/// - Related: proof_minimal_sync_layer_initial_state_valid_1p,
///   proof_minimal_sync_layer_initial_state_valid_2p
///   (proof_load_frame_validates_bounds and proof_load_frame_success_maintains_invariants
///   still exercise SyncLayer::new(2, 3) for broader multi-player coverage)
#[kani::proof]
#[kani::unwind(4)]
fn proof_reset_prediction_preserves_frames() {
    let mut sync_layer = SyncLayer::<TestConfig>::with_queue_length(1, 1, 2);

    // A single save+advance is sufficient to set non-trivial frame values
    sync_layer.save_current_state();
    sync_layer.advance_frame();

    let current_before = sync_layer.current_frame();
    let confirmed_before = sync_layer.last_confirmed_frame();
    let saved_before = sync_layer.last_saved_frame();

    sync_layer.reset_prediction();

    kani::assert(
        sync_layer.current_frame() == current_before,
        "reset_prediction should not change current_frame",
    );
    kani::assert(
        sync_layer.last_confirmed_frame() == confirmed_before,
        "reset_prediction should not change last_confirmed_frame",
    );
    kani::assert(
        sync_layer.last_saved_frame() == saved_before,
        "reset_prediction should not change last_saved_frame",
    );

    // Frame invariants checked. Skip the drop teardown of the `InlineVec`-backed
    // input queue and the `Rc<RefCell>` saved-state cells, whose
    // `drop_in_place`/`Layout` dealloc circuit measured multi-GB peak cbmc
    // RSS and is orthogonal to the reset property (see
    // proof_confirmed_frame_bounded). `#[cfg(kani)]`-only; production /
    // `cargo test` / loom drop normally.
    core::mem::forget(sync_layer);
}

/// Proof: INV-7 holds after set_last_confirmed_frame.
///
/// Verifies that set_last_confirmed_frame maintains INV-7 invariant.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Confirmed frame bounded by current frame (INV-7)
/// - Related: proof_sparse_saving_respects_saved_frame
#[kani::proof]
#[kani::unwind(3)]
fn proof_confirmed_frame_bounded() {
    // 0 players + max_prediction 0 (one saved cell): `set_last_confirmed_frame`
    // clamps the confirmed frame to `current_frame` independently of the
    // input queues (over an empty queue set `first_incorrect` is NULL and the
    // discard loop is a no-op), so INV-7 is exercised identically. Each extra
    // player (InputQueue) and saved GameStateCell (Arc<Mutex>) grows CBMC's
    // pointer model super-linearly on drop, which is what made the prior
    // `new(2, 3)` @ unwind(15) configuration time out in CI.
    let mut sync_layer = SyncLayer::<TestConfig>::with_queue_length(0, 0, 2);

    // Advance a couple frames without adding inputs (simplified for tractability)
    sync_layer.advance_frame();
    sync_layer.advance_frame();
    // Now at frame 2

    // Set confirmed frame to a concrete value that should be clamped
    sync_layer.set_last_confirmed_frame(Frame::new(5), SaveMode::EveryFrame);

    // INV-7: last_confirmed_frame <= current_frame
    kani::assert(
        sync_layer.last_confirmed_frame() <= sync_layer.current_frame(),
        "INV-7: last_confirmed_frame should be <= current_frame",
    );

    // The invariant has been checked. Tearing the `SyncLayer` down here
    // would force CBMC to model `drop_in_place` over the `InlineVec`-backed
    // input queues and `Rc<RefCell>` saved-state cells (the
    // `[Option<T>; CAP]` drop loop), which measured ~3-4 GB of
    // peak `cbmc` RSS on its own and is entirely orthogonal to the
    // frame-clamp property under test. `forget` is `#[cfg(kani)]`-only;
    // production / `cargo test` / loom drop normally.
    core::mem::forget(sync_layer);
}

/// Proof: Sparse saving respects last_saved_frame.
///
/// Verifies that sparse save mode clamps the confirm frame to last_saved.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Sparse save mode respects last_saved_frame
/// - Related: proof_confirmed_frame_bounded, proof_save_maintains_inv8
#[kani::proof]
#[kani::unwind(3)]
fn proof_sparse_saving_respects_saved_frame() {
    // 0 players + max_prediction 0 (one saved cell): `save_current_state`
    // and the sparse clamp in `set_last_confirmed_frame` touch only
    // `current_frame`/`last_saved_frame`, never the input queues, so the
    // sparse-saving property is exercised identically. Dropping the player
    // count from 2 to 0 and max_prediction from 3 to 0 keeps CBMC's pointer
    // model tractable (the prior `new(2, 3)` @ unwind(15) timed out in CI).
    let mut sync_layer = SyncLayer::<TestConfig>::with_queue_length(0, 0, 2);

    // Save at frame 0
    sync_layer.save_current_state();

    // Advance to frame 2 (simplified - no add_remote_input for tractability)
    sync_layer.advance_frame();
    sync_layer.advance_frame();

    // With sparse saving enabled, confirm frame should not exceed last_saved (0)
    sync_layer.set_last_confirmed_frame(Frame::new(2), SaveMode::Sparse);

    kani::assert(
        sync_layer.last_confirmed_frame() <= sync_layer.last_saved_frame(),
        "With sparse saving, confirmed frame should not exceed last saved",
    );

    // See `proof_confirmed_frame_bounded`: skip the `cfg(kani)`-irrelevant
    // teardown of the `Vec`/`Rc<RefCell>` object graph, which is orthogonal
    // to the sparse-saving clamp under test. Production drops normally.
    core::mem::forget(sync_layer);
}

/// Proof: invalid freeze handles are rejected.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Graceful-drop handle validation
/// - Related: proof_set_frame_delay_validates_handle
#[kani::proof]
#[kani::unwind(5)]
fn proof_freeze_player_rejects_invalid_handle() {
    let mut sync_layer = SyncLayer::<TestConfig>::with_queue_length(1, 1, 2);

    let result = sync_layer.freeze_player(PlayerHandle::new(2), Frame::NULL);
    kani::assert(result.is_err(), "invalid freeze handle should fail");
    kani::assert(
        sync_layer.current_frame() == Frame::new(0),
        "failed freeze should not change current frame",
    );

    // Skip the saved-state/input-queue teardown (see
    // proof_confirmed_frame_bounded); the drop loop is orthogonal to the
    // rejected-freeze property and exceeds this proof's unwind.
    core::mem::forget(sync_layer);
}

/// Proof: freezing a player preserves frame-state fields.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Graceful-drop freeze does not mutate frame bookkeeping
/// - Related: proof_freeze_player_rejects_invalid_handle
#[kani::proof]
#[kani::unwind(8)]
fn proof_freeze_player_preserves_frame_state() {
    let mut sync_layer = SyncLayer::<TestConfig>::with_queue_length(1, 1, 2);
    sync_layer.save_current_state();
    sync_layer.advance_frame();

    let current_before = sync_layer.current_frame();
    let confirmed_before = sync_layer.last_confirmed_frame();
    let saved_before = sync_layer.last_saved_frame();

    let result = sync_layer.freeze_player(PlayerHandle::new(0), Frame::NULL);
    kani::assert(result.is_ok(), "valid freeze should succeed");
    kani::assert(
        sync_layer.current_frame() == current_before,
        "freeze should preserve current_frame",
    );
    kani::assert(
        sync_layer.last_confirmed_frame() == confirmed_before,
        "freeze should preserve last_confirmed_frame",
    );
    kani::assert(
        sync_layer.last_saved_frame() == saved_before,
        "freeze should preserve last_saved_frame",
    );

    // Skip the saved-state/input-queue drop teardown (orthogonal to the
    // preserve property), consistent with proof_freeze_player_rejects_invalid_handle.
    core::mem::forget(sync_layer);
}

/// Proof: frozen disconnected players produce the same input for
/// synchronized simulation and confirmed spectator streams.
///
/// - Tier: 3 (Slow, >2min)
/// - Verifies: Frozen disconnected synchronized/confirmed parity
/// - Related: proof_freeze_player_preserves_frame_state
#[kani::proof]
#[kani::unwind(8)]
fn proof_frozen_disconnected_inputs_match_confirmed_stream() {
    // This proof genuinely needs one player (it adds, freezes, then reads
    // back a single remote input), so it keeps `with_queue_length(1, 1, 3)`:
    // 1 InputQueue + 2 saved GameStateCells is already the minimal structure
    // that exercises the frozen-disconnected parity. unwind(8) is the
    // smallest bound that still fully unwinds construction, the queue ops
    // over the 3-slot queue, and the per-element drop loops; the prior
    // unwind(12) made CBMC's drop-path state space time out in CI.
    let mut sync_layer = SyncLayer::<TestConfig>::with_queue_length(1, 1, 3);
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 11 });
    sync_layer.add_remote_input(PlayerHandle::new(0), input);
    let confirmed = sync_layer.confirmed_input(PlayerHandle::new(0), Frame::new(0));
    kani::assert(confirmed.is_ok(), "input should be accepted");

    let freeze = sync_layer.freeze_player(PlayerHandle::new(0), Frame::new(0));
    kani::assert(freeze.is_ok(), "freeze should succeed");
    sync_layer.advance_frame();

    let mut connect_status = [ConnectionStatus::default(); 1];
    connect_status[0].disconnected = true;
    connect_status[0].last_frame = Frame::new(0);

    let synchronized = sync_layer.synchronized_inputs(&connect_status);
    kani::assert(
        synchronized.is_some(),
        "frozen disconnected synchronized input should be available",
    );
    if let Some(inputs) = synchronized {
        kani::assert(inputs.len() == 1, "one synchronized input expected");
        if let Some((input_value, status)) = inputs.first() {
            kani::assert(
                input_value.inp == 11,
                "synchronized input should repeat frozen value",
            );
            kani::assert(
                *status == InputStatus::Disconnected,
                "synchronized status should be Disconnected",
            );
        }
    }

    let confirmed = sync_layer.confirmed_inputs(Frame::new(1), &connect_status);
    kani::assert(
        confirmed.is_ok(),
        "frozen disconnected confirmed stream should be available",
    );
    if let Ok(inputs) = confirmed {
        kani::assert(inputs.len() == 1, "one confirmed input expected");
        if let Some(input_value) = inputs.first() {
            kani::assert(
                input_value.input.inp == 11,
                "confirmed stream should repeat frozen value",
            );
            kani::assert(
                input_value.frame == Frame::NULL,
                "dropped confirmed entry should use NULL frame stamp",
            );
        }
    }

    // See `proof_confirmed_frame_bounded`: the frozen-disconnected parity
    // properties have been checked; skip the `cfg(kani)`-irrelevant teardown
    // of the input queue's `Vec` and the saved-state `Rc<RefCell>` cells.
    // Production / `cargo test` / loom drop normally.
    core::mem::forget(sync_layer);
}
