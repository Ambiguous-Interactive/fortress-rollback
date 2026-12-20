use super::*;

// ==========================================================================
// Variant Construction Tests
// ==========================================================================

#[test]
fn protocol_state_initializing() {
    let state = ProtocolState::Initializing;
    assert!(matches!(state, ProtocolState::Initializing));
}

#[test]
fn protocol_state_synchronizing() {
    let state = ProtocolState::Synchronizing;
    assert!(matches!(state, ProtocolState::Synchronizing));
}

#[test]
fn protocol_state_running() {
    let state = ProtocolState::Running;
    assert!(matches!(state, ProtocolState::Running));
}

#[test]
fn protocol_state_disconnected() {
    let state = ProtocolState::Disconnected;
    assert!(matches!(state, ProtocolState::Disconnected));
}

#[test]
fn protocol_state_shutdown() {
    let state = ProtocolState::Shutdown;
    assert!(matches!(state, ProtocolState::Shutdown));
}

// ==========================================================================
// Copy Trait Tests
// ==========================================================================

#[test]
fn protocol_state_copy() {
    let state = ProtocolState::Running;
    let copied = state;
    assert_eq!(state, copied);
}

// ==========================================================================
// PartialEq Trait Tests
// ==========================================================================

#[test]
fn protocol_state_equality_same_variant() {
    assert_eq!(ProtocolState::Initializing, ProtocolState::Initializing);
    assert_eq!(ProtocolState::Synchronizing, ProtocolState::Synchronizing);
    assert_eq!(ProtocolState::Running, ProtocolState::Running);
    assert_eq!(ProtocolState::Disconnected, ProtocolState::Disconnected);
    assert_eq!(ProtocolState::Shutdown, ProtocolState::Shutdown);
}

#[test]
fn protocol_state_inequality_different_variants() {
    assert_ne!(ProtocolState::Initializing, ProtocolState::Synchronizing);
    assert_ne!(ProtocolState::Synchronizing, ProtocolState::Running);
    assert_ne!(ProtocolState::Running, ProtocolState::Disconnected);
    assert_ne!(ProtocolState::Disconnected, ProtocolState::Shutdown);
    assert_ne!(ProtocolState::Shutdown, ProtocolState::Initializing);
}

#[test]
fn protocol_state_all_variants_distinct() {
    let variants = [
        ProtocolState::Initializing,
        ProtocolState::Synchronizing,
        ProtocolState::Running,
        ProtocolState::Disconnected,
        ProtocolState::Shutdown,
    ];

    // Each variant should be different from all others
    for i in 0..variants.len() {
        for j in 0..variants.len() {
            if i == j {
                assert_eq!(variants[i], variants[j]);
            } else {
                assert_ne!(variants[i], variants[j]);
            }
        }
    }
}

// ==========================================================================
// Debug Trait Tests
// ==========================================================================

#[test]
fn protocol_state_debug_format() {
    assert_eq!(format!("{:?}", ProtocolState::Initializing), "Initializing");
    assert_eq!(
        format!("{:?}", ProtocolState::Synchronizing),
        "Synchronizing"
    );
    assert_eq!(format!("{:?}", ProtocolState::Running), "Running");
    assert_eq!(format!("{:?}", ProtocolState::Disconnected), "Disconnected");
    assert_eq!(format!("{:?}", ProtocolState::Shutdown), "Shutdown");
}

// ==========================================================================
// Display Trait Tests
// ==========================================================================

#[test]
fn protocol_state_display_all_variants() {
    assert_eq!(format!("{}", ProtocolState::Initializing), "Initializing");
    assert_eq!(format!("{}", ProtocolState::Synchronizing), "Synchronizing");
    assert_eq!(format!("{}", ProtocolState::Running), "Running");
    assert_eq!(format!("{}", ProtocolState::Disconnected), "Disconnected");
    assert_eq!(format!("{}", ProtocolState::Shutdown), "Shutdown");
}

#[test]
fn protocol_state_display_matches_as_str() {
    for state in [
        ProtocolState::Initializing,
        ProtocolState::Synchronizing,
        ProtocolState::Running,
        ProtocolState::Disconnected,
        ProtocolState::Shutdown,
    ] {
        assert_eq!(format!("{}", state), state.as_str());
    }
}
