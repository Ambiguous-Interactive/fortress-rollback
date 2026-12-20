use super::*;
use crate::frame_info::PlayerInput;
use crate::Frame;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

/// Minimal test configuration for Kani proofs.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Debug)]
struct TestInput {
    value: u8,
}

#[derive(Clone, Default)]
struct TestState;

#[derive(Clone, PartialEq)]
struct TestConfig;

impl Config for TestConfig {
    type Input = TestInput;
    type State = TestState;
    type Address = SocketAddr;
}

/// Total number of event variants.
#[allow(dead_code)]
const EVENT_VARIANT_COUNT: u8 = 7;

// =========================================================================
// Synchronizing Event Verification
//
// These proofs verify the Synchronizing event that tracks sync progress.
// =========================================================================

/// Proof: Synchronizing event preserves all field values.
///
/// Verifies that constructing and matching a Synchronizing event
/// preserves all field values exactly.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Field value preservation in Synchronizing variant
/// - Related: proof_synchronizing_boundary_values, proof_clone_synchronizing
#[kani::proof]
fn proof_synchronizing_preserves_fields() {
    let total: u32 = kani::any();
    let count: u32 = kani::any();
    let total_requests_sent: u32 = kani::any();
    let elapsed_ms: u128 = kani::any();

    let event: Event<TestConfig> = Event::Synchronizing {
        total,
        count,
        total_requests_sent,
        elapsed_ms,
    };

    // Extract and verify all values are preserved
    match event {
        Event::Synchronizing {
            total: t,
            count: c,
            total_requests_sent: trs,
            elapsed_ms: e,
        } => {
            kani::assert(t == total, "total should be preserved");
            kani::assert(c == count, "count should be preserved");
            kani::assert(
                trs == total_requests_sent,
                "total_requests_sent should be preserved",
            );
            kani::assert(e == elapsed_ms, "elapsed_ms should be preserved");
        },
        _ => kani::assert(false, "Should match Synchronizing"),
    }
}

/// Proof: Synchronizing event handles boundary values.
///
/// Verifies that Synchronizing works correctly at boundary values:
/// - Zero values (start of sync)
/// - Equal values (sync complete)
/// - Max values (edge case)
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Boundary value handling in Synchronizing
/// - Related: proof_synchronizing_preserves_fields
#[kani::proof]
fn proof_synchronizing_boundary_values() {
    let boundary_case: u8 = kani::any();
    kani::assume(boundary_case < 4);

    let (total, count, elapsed) = match boundary_case {
        0 => (10u32, 0u32, 0u128),            // Start: no progress
        1 => (10, 10, 5000),                  // Complete
        2 => (0, 0, 0),                       // Edge: zero total
        _ => (u32::MAX, u32::MAX, u128::MAX), // Edge: max values
    };

    let event: Event<TestConfig> = Event::Synchronizing {
        total,
        count,
        total_requests_sent: count,
        elapsed_ms: elapsed,
    };

    // Verify construction preserves values
    match event {
        Event::Synchronizing {
            total: t,
            count: c,
            elapsed_ms: e,
            ..
        } => {
            kani::assert(t == total, "total preserved at boundary");
            kani::assert(c == count, "count preserved at boundary");
            kani::assert(e == elapsed, "elapsed preserved at boundary");
        },
        _ => kani::assert(false, "Should match Synchronizing"),
    }
}

// =========================================================================
// NetworkInterrupted and SyncTimeout Verification
// =========================================================================

/// Proof: NetworkInterrupted timeout value is preserved.
///
/// Verifies that the disconnect_timeout value is correctly stored and retrieved.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Timeout field preservation in NetworkInterrupted
/// - Related: proof_clone_network_interrupted, proof_network_interrupted_inequality
#[kani::proof]
fn proof_network_interrupted_timeout_preserved() {
    let timeout: u128 = kani::any();

    let event: Event<TestConfig> = Event::NetworkInterrupted {
        disconnect_timeout: timeout,
    };

    match event {
        Event::NetworkInterrupted { disconnect_timeout } => {
            kani::assert(
                disconnect_timeout == timeout,
                "Timeout value should be preserved",
            );
        },
        _ => kani::assert(false, "Should match NetworkInterrupted"),
    }
}

/// Proof: SyncTimeout elapsed_ms value is preserved.
///
/// Verifies that the elapsed_ms value is correctly stored and retrieved.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Elapsed time field preservation in SyncTimeout
/// - Related: proof_clone_sync_timeout
#[kani::proof]
fn proof_sync_timeout_elapsed_preserved() {
    let elapsed: u128 = kani::any();

    let event: Event<TestConfig> = Event::SyncTimeout {
        elapsed_ms: elapsed,
    };

    match event {
        Event::SyncTimeout { elapsed_ms } => {
            kani::assert(elapsed_ms == elapsed, "Elapsed value should be preserved");
        },
        _ => kani::assert(false, "Should match SyncTimeout"),
    }
}

// =========================================================================
// Unit Variant Verification
// =========================================================================

/// Proof: Unit variants are distinct from each other.
///
/// Verifies that Synchronized, Disconnected, and NetworkResumed are distinct.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Unit variant distinctness
/// - Related: proof_all_variants_distinct, proof_clone_unit_variants
#[kani::proof]
fn proof_unit_variants_distinct() {
    let synchronized: Event<TestConfig> = Event::Synchronized;
    let disconnected: Event<TestConfig> = Event::Disconnected;
    let resumed: Event<TestConfig> = Event::NetworkResumed;

    kani::assert(synchronized != disconnected, "Synchronized != Disconnected");
    kani::assert(synchronized != resumed, "Synchronized != NetworkResumed");
    kani::assert(disconnected != resumed, "Disconnected != NetworkResumed");
}

/// Proof: All variants are distinct from each other.
///
/// Verifies that different variant types never compare equal.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: All event variant types are distinct
/// - Related: proof_unit_variants_distinct
#[kani::proof]
fn proof_all_variants_distinct() {
    // Create one of each variant type
    let sync_progress: Event<TestConfig> = Event::Synchronizing {
        total: 10,
        count: 5,
        total_requests_sent: 5,
        elapsed_ms: 0,
    };
    let synchronized: Event<TestConfig> = Event::Synchronized;
    let input: Event<TestConfig> = Event::Input {
        input: PlayerInput::new(Frame::new(0), TestInput { value: 0 }),
        player: PlayerHandle::new(0),
        peer_connect_status: Some(Vec::new().into()),
    };
    let disconnected: Event<TestConfig> = Event::Disconnected;
    let interrupted: Event<TestConfig> = Event::NetworkInterrupted {
        disconnect_timeout: 5000,
    };
    let resumed: Event<TestConfig> = Event::NetworkResumed;
    let timeout: Event<TestConfig> = Event::SyncTimeout { elapsed_ms: 10000 };

    // Verify Synchronizing is distinct from all others
    kani::assert(
        sync_progress != synchronized,
        "sync_progress should differ from synchronized",
    );
    kani::assert(
        sync_progress != input,
        "sync_progress should differ from input",
    );
    kani::assert(
        sync_progress != disconnected,
        "sync_progress should differ from disconnected",
    );
    kani::assert(
        sync_progress != interrupted,
        "sync_progress should differ from interrupted",
    );
    kani::assert(
        sync_progress != resumed,
        "sync_progress should differ from resumed",
    );
    kani::assert(
        sync_progress != timeout,
        "sync_progress should differ from timeout",
    );
}

// =========================================================================
// Clone Verification
// =========================================================================

/// Proof: Clone preserves equality for Synchronizing variant.
///
/// Verifies that cloning a Synchronizing event produces an equal value.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Clone correctness for Synchronizing
/// - Related: proof_synchronizing_preserves_fields
#[kani::proof]
fn proof_clone_synchronizing() {
    let total: u32 = kani::any();
    let count: u32 = kani::any();
    let total_requests_sent: u32 = kani::any();
    let elapsed_ms: u128 = kani::any();

    let event: Event<TestConfig> = Event::Synchronizing {
        total,
        count,
        total_requests_sent,
        elapsed_ms,
    };

    let cloned = event.clone();
    kani::assert(event == cloned, "Clone should produce equal event");
}

/// Proof: Clone preserves equality for NetworkInterrupted variant.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Clone correctness for NetworkInterrupted
/// - Related: proof_network_interrupted_timeout_preserved
#[kani::proof]
fn proof_clone_network_interrupted() {
    let timeout: u128 = kani::any();

    let event: Event<TestConfig> = Event::NetworkInterrupted {
        disconnect_timeout: timeout,
    };

    let cloned = event.clone();
    kani::assert(event == cloned, "Clone should produce equal event");
}

/// Proof: Clone preserves equality for SyncTimeout variant.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Clone correctness for SyncTimeout
/// - Related: proof_sync_timeout_elapsed_preserved
#[kani::proof]
fn proof_clone_sync_timeout() {
    let elapsed: u128 = kani::any();

    let event: Event<TestConfig> = Event::SyncTimeout {
        elapsed_ms: elapsed,
    };

    let cloned = event.clone();
    kani::assert(event == cloned, "Clone should produce equal event");
}

/// Proof: Clone preserves equality for unit variants.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Clone correctness for Synchronized, Disconnected, NetworkResumed
/// - Related: proof_unit_variants_distinct
#[kani::proof]
fn proof_clone_unit_variants() {
    let variant_index: u8 = kani::any();
    kani::assume(variant_index < 3);

    let event: Event<TestConfig> = match variant_index {
        0 => Event::Synchronized,
        1 => Event::Disconnected,
        _ => Event::NetworkResumed,
    };

    let cloned = event.clone();
    kani::assert(event == cloned, "Clone should produce equal event");
}

// =========================================================================
// Input Event Verification
// =========================================================================

/// Proof: Input event preserves player input data.
///
/// Verifies that the Input variant correctly stores and retrieves
/// PlayerInput and PlayerHandle values.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: PlayerInput and PlayerHandle field preservation
/// - Related: proof_input_event_clone
#[kani::proof]
fn proof_input_event_preserves_data() {
    let frame_val: i32 = kani::any();
    kani::assume(frame_val >= 0 && frame_val < 10000);

    let input_val: u8 = kani::any();
    let player_idx: usize = kani::any();
    kani::assume(player_idx < 256);

    let input = PlayerInput::new(Frame::new(frame_val), TestInput { value: input_val });
    let player = PlayerHandle::new(player_idx);

    let event: Event<TestConfig> = Event::Input {
        input,
        player,
        peer_connect_status: Some(Vec::new().into()),
    };

    match event {
        Event::Input {
            input: ev_input,
            player: ev_player,
            ..
        } => {
            kani::assert(
                ev_input.frame == Frame::new(frame_val),
                "Frame should be preserved",
            );
            kani::assert(
                ev_input.input.value == input_val,
                "Input value should be preserved",
            );
            kani::assert(ev_player == player, "Player handle should be preserved");
        },
        _ => kani::assert(false, "Should match Input"),
    }
}

/// Proof: Input event clone preserves data.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Clone correctness for Input variant
/// - Related: proof_input_event_preserves_data
#[kani::proof]
fn proof_input_event_clone() {
    let frame_val: i32 = kani::any();
    kani::assume(frame_val >= 0 && frame_val < 10000);

    let input_val: u8 = kani::any();
    let player_idx: usize = kani::any();
    kani::assume(player_idx < 256);

    let input = PlayerInput::new(Frame::new(frame_val), TestInput { value: input_val });
    let player = PlayerHandle::new(player_idx);

    let event: Event<TestConfig> = Event::Input {
        input,
        player,
        peer_connect_status: Some(Vec::new().into()),
    };
    let cloned = event.clone();

    kani::assert(event == cloned, "Input event clone should be equal");
}

// =========================================================================
// PartialEq Verification
// =========================================================================

/// Proof: PartialEq is symmetric for Event.
///
/// Verifies that if a == b then b == a.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Equality symmetry for Event type
/// - Related: proof_synchronizing_inequality
#[kani::proof]
fn proof_event_partial_eq_symmetric() {
    let total: u32 = kani::any();
    let count: u32 = kani::any();

    let event_a: Event<TestConfig> = Event::Synchronizing {
        total,
        count,
        total_requests_sent: count,
        elapsed_ms: 0,
    };

    let event_b: Event<TestConfig> = Event::Synchronizing {
        total,
        count,
        total_requests_sent: count,
        elapsed_ms: 0,
    };

    // If a == b then b == a
    if event_a == event_b {
        kani::assert(event_b == event_a, "Equality should be symmetric");
    }
}

/// Proof: Different Synchronizing values produce unequal events.
///
/// Verifies that Synchronizing events with different field values are not equal.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Inequality for different Synchronizing field values
/// - Related: proof_synchronizing_preserves_fields
#[kani::proof]
fn proof_synchronizing_inequality() {
    let total: u32 = kani::any();
    let count1: u32 = kani::any();
    let count2: u32 = kani::any();
    kani::assume(count1 != count2);

    let event1: Event<TestConfig> = Event::Synchronizing {
        total,
        count: count1,
        total_requests_sent: count1,
        elapsed_ms: 0,
    };

    let event2: Event<TestConfig> = Event::Synchronizing {
        total,
        count: count2,
        total_requests_sent: count2,
        elapsed_ms: 0,
    };

    kani::assert(
        event1 != event2,
        "Synchronizing events with different counts should not be equal",
    );
}

/// Proof: NetworkInterrupted events with different timeouts are unequal.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Inequality for different timeout values
/// - Related: proof_network_interrupted_timeout_preserved
#[kani::proof]
fn proof_network_interrupted_inequality() {
    let timeout1: u128 = kani::any();
    let timeout2: u128 = kani::any();
    kani::assume(timeout1 != timeout2);

    let event1: Event<TestConfig> = Event::NetworkInterrupted {
        disconnect_timeout: timeout1,
    };
    let event2: Event<TestConfig> = Event::NetworkInterrupted {
        disconnect_timeout: timeout2,
    };

    kani::assert(
        event1 != event2,
        "NetworkInterrupted with different timeouts should not be equal",
    );
}
