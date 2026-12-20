use super::*;

/// Total number of current protocol-state variants.
const PROTOCOL_STATE_COUNT: usize = 5;

/// Helper to convert any u8 to a ProtocolState (for exhaustive testing).
/// Returns None for values outside the valid range.
fn state_from_index(index: u8) -> Option<ProtocolState> {
    match index {
        0 => Some(ProtocolState::Initializing),
        1 => Some(ProtocolState::Synchronizing),
        2 => Some(ProtocolState::Running),
        3 => Some(ProtocolState::Disconnected),
        4 => Some(ProtocolState::Shutdown),
        _ => None,
    }
}

/// Helper to convert a ProtocolState to its index.
fn state_to_index(state: &ProtocolState) -> u8 {
    match state {
        ProtocolState::Initializing => 0,
        ProtocolState::Synchronizing => 1,
        ProtocolState::Running => 2,
        ProtocolState::Disconnected => 3,
        ProtocolState::Shutdown => 4,
    }
}

/// Proof: the index helper accepts exactly the five current variant indices.
///
/// This proof keeps the helper's accepted index domain explicit. The exhaustive matches below
/// make a newly added enum variant a compile error until the helper is updated.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: State-helper index domain
/// - Related: proof_state_index_bijection, proof_exhaustive_match
#[kani::proof]
fn proof_state_index_domain() {
    let index: u8 = kani::any();

    // Only indices 0-4 should produce valid states
    if index < PROTOCOL_STATE_COUNT as u8 {
        let state = state_from_index(index);
        kani::assert(state.is_some(), "Valid index should produce a state");
    } else {
        let state = state_from_index(index);
        kani::assert(state.is_none(), "Invalid index should produce None");
    }
}

/// Proof: State-to-index conversion is bijective (one-to-one and onto).
///
/// Verifies that state_to_index and state_from_index are inverses.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Index round-trip correctness
/// - Related: proof_state_index_domain, proof_variants_distinct
#[kani::proof]
fn proof_state_index_bijection() {
    let index: u8 = kani::any();
    kani::assume(index < PROTOCOL_STATE_COUNT as u8);

    // Round-trip: index -> state -> index should preserve the value
    let state = state_from_index(index);
    kani::assert(state.is_some(), "Valid index should produce a state");

    if let Some(s) = state {
        let recovered_index = state_to_index(&s);
        kani::assert(
            recovered_index == index,
            "Round-trip through state should preserve index",
        );
    }
}

/// Proof: Clone produces equal state.
///
/// Verifies that cloning a ProtocolState produces a value equal to the original.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Clone trait correctness
/// - Related: proof_partial_eq_symmetric
#[kani::proof]
fn proof_clone_correctness() {
    let index: u8 = kani::any();
    kani::assume(index < PROTOCOL_STATE_COUNT as u8);

    if let Some(state) = state_from_index(index) {
        let cloned = state.clone();
        kani::assert(state == cloned, "Cloned state should equal original");
    }
}

/// Proof: PartialEq is symmetric for ProtocolState.
///
/// Verifies that if state_a == state_b, then state_b == state_a.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Equality symmetry property
/// - Related: proof_clone_correctness, proof_variants_distinct
#[kani::proof]
fn proof_protocol_state_partial_eq_symmetric() {
    let index_a: u8 = kani::any();
    let index_b: u8 = kani::any();
    kani::assume(index_a < PROTOCOL_STATE_COUNT as u8);
    kani::assume(index_b < PROTOCOL_STATE_COUNT as u8);

    if let (Some(state_a), Some(state_b)) = (state_from_index(index_a), state_from_index(index_b)) {
        if state_a == state_b {
            kani::assert(state_b == state_a, "Equality should be symmetric");
        }
    }
}

/// Proof: Different indices produce unequal states.
///
/// Verifies that each state variant is distinct from all others.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Variant distinctness
/// - Related: proof_state_index_bijection, proof_partial_eq_symmetric
#[kani::proof]
fn proof_variants_distinct() {
    let index_a: u8 = kani::any();
    let index_b: u8 = kani::any();
    kani::assume(index_a < PROTOCOL_STATE_COUNT as u8);
    kani::assume(index_b < PROTOCOL_STATE_COUNT as u8);
    kani::assume(index_a != index_b);

    if let (Some(state_a), Some(state_b)) = (state_from_index(index_a), state_from_index(index_b)) {
        kani::assert(
            state_a != state_b,
            "Different indices should produce different states",
        );
    }
}

/// Proof: Exhaustive pattern matching covers all variants.
///
/// Verifies that every valid state can be matched. This proof implicitly
/// verifies that no new variants have been added without updating the match.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Match exhaustiveness for all state variants
/// - Related: proof_state_index_domain
#[kani::proof]
fn proof_exhaustive_match() {
    let index: u8 = kani::any();
    kani::assume(index < PROTOCOL_STATE_COUNT as u8);

    if let Some(state) = state_from_index(index) {
        // This match must be exhaustive - compiler will fail if variant is missing
        let matched_index = match state {
            ProtocolState::Initializing => 0u8,
            ProtocolState::Synchronizing => 1,
            ProtocolState::Running => 2,
            ProtocolState::Disconnected => 3,
            ProtocolState::Shutdown => 4,
        };

        kani::assert(
            matched_index == index,
            "Exhaustive match should return correct index",
        );
    }
}

/// Proof: Shutdown uses the documented helper index.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Shutdown helper index
/// - Related: proof_initializing_variant_index
#[kani::proof]
fn proof_shutdown_variant_index() {
    let shutdown = ProtocolState::Shutdown;
    let index = state_to_index(&shutdown);

    kani::assert(index == 4, "Shutdown should use index 4");
}

/// Proof: Initializing uses the documented helper index.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Initializing helper index
/// - Related: proof_shutdown_variant_index
#[kani::proof]
fn proof_initializing_variant_index() {
    let initializing = ProtocolState::Initializing;
    let index = state_to_index(&initializing);

    kani::assert(index == 0, "Initializing should use index 0");
}
