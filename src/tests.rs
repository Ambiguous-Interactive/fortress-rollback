use super::*;
use std::net::SocketAddr;

/// A minimal test configuration for unit testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TestConfig;

impl Config for TestConfig {
    type Input = u8;
    type State = Vec<u8>;
    type Address = SocketAddr;
}

fn test_addr(port: u16) -> SocketAddr {
    use std::net::{IpAddr, Ipv4Addr};
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
}

// ==========================================
// SessionState Tests
// ==========================================

#[test]
fn session_state_default_values_exist() {
    // Verify both variants are constructible
    assert!(matches!(
        SessionState::Synchronizing,
        SessionState::Synchronizing
    ));
    assert!(matches!(SessionState::Running, SessionState::Running));
}

#[test]
fn session_state_equality() {
    assert_eq!(SessionState::Synchronizing, SessionState::Synchronizing);
    assert_eq!(SessionState::Running, SessionState::Running);
    assert_ne!(SessionState::Synchronizing, SessionState::Running);
}

#[test]
fn session_state_clone() {
    let state = SessionState::Running;
    let cloned = state;
    assert_eq!(state, cloned);
}

#[test]
fn session_state_copy() {
    let state = SessionState::Synchronizing;
    let copied: SessionState = state;
    assert_eq!(state, copied);
}

#[test]
fn session_state_debug_format() {
    let sync = SessionState::Synchronizing;
    let running = SessionState::Running;
    assert_eq!(format!("{:?}", sync), "Synchronizing");
    assert_eq!(format!("{:?}", running), "Running");
}

// ==========================================
// InputStatus Tests
// ==========================================

#[test]
fn input_status_variants_exist() {
    // Verify all variants are constructible
    assert!(matches!(InputStatus::Confirmed, InputStatus::Confirmed));
    assert!(matches!(InputStatus::Predicted, InputStatus::Predicted));
    assert!(matches!(
        InputStatus::Disconnected,
        InputStatus::Disconnected
    ));
}

#[test]
fn input_status_equality() {
    assert_eq!(InputStatus::Confirmed, InputStatus::Confirmed);
    assert_eq!(InputStatus::Predicted, InputStatus::Predicted);
    assert_eq!(InputStatus::Disconnected, InputStatus::Disconnected);
    assert_ne!(InputStatus::Confirmed, InputStatus::Predicted);
    assert_ne!(InputStatus::Confirmed, InputStatus::Disconnected);
    assert_ne!(InputStatus::Predicted, InputStatus::Disconnected);
}

#[test]
fn input_status_clone() {
    let status = InputStatus::Predicted;
    let cloned = status;
    assert_eq!(status, cloned);
}

#[test]
fn input_status_copy() {
    let status = InputStatus::Confirmed;
    let copied: InputStatus = status;
    assert_eq!(status, copied);
}

#[test]
fn input_status_debug_format() {
    assert_eq!(format!("{:?}", InputStatus::Confirmed), "Confirmed");
    assert_eq!(format!("{:?}", InputStatus::Predicted), "Predicted");
    assert_eq!(format!("{:?}", InputStatus::Disconnected), "Disconnected");
}

// ==========================================
// FortressEvent Tests
// ==========================================

#[test]
fn fortress_event_synchronizing() {
    let event: FortressEvent<TestConfig> = FortressEvent::Synchronizing {
        addr: test_addr(8080),
        total: 5,
        count: 2,
        total_requests_sent: 3,
        elapsed_ms: 100,
    };

    if let FortressEvent::Synchronizing {
        total,
        count,
        total_requests_sent,
        elapsed_ms,
        ..
    } = event
    {
        assert_eq!(total, 5);
        assert_eq!(count, 2);
        assert_eq!(total_requests_sent, 3);
        assert_eq!(elapsed_ms, 100);
    } else {
        panic!("Expected Synchronizing event");
    }
}

#[test]
fn fortress_event_synchronized() {
    let addr = test_addr(8080);
    let event: FortressEvent<TestConfig> = FortressEvent::Synchronized { addr };

    if let FortressEvent::Synchronized { addr: received } = event {
        assert_eq!(received, addr);
    } else {
        panic!("Expected Synchronized event");
    }
}

#[test]
fn fortress_event_disconnected() {
    let addr = test_addr(9000);
    let event: FortressEvent<TestConfig> = FortressEvent::Disconnected { addr };

    if let FortressEvent::Disconnected { addr: received } = event {
        assert_eq!(received, addr);
    } else {
        panic!("Expected Disconnected event");
    }
}

#[test]
fn fortress_event_network_interrupted() {
    let event: FortressEvent<TestConfig> = FortressEvent::NetworkInterrupted {
        addr: test_addr(8080),
        disconnect_timeout: 5000,
    };

    if let FortressEvent::NetworkInterrupted {
        disconnect_timeout, ..
    } = event
    {
        assert_eq!(disconnect_timeout, 5000);
    } else {
        panic!("Expected NetworkInterrupted event");
    }
}

#[test]
fn fortress_event_network_resumed() {
    let addr = test_addr(8080);
    let event: FortressEvent<TestConfig> = FortressEvent::NetworkResumed { addr };

    if let FortressEvent::NetworkResumed { addr: received } = event {
        assert_eq!(received, addr);
    } else {
        panic!("Expected NetworkResumed event");
    }
}

#[test]
fn fortress_event_wait_recommendation() {
    let event: FortressEvent<TestConfig> = FortressEvent::WaitRecommendation { skip_frames: 3 };

    if let FortressEvent::WaitRecommendation { skip_frames } = event {
        assert_eq!(skip_frames, 3);
    } else {
        panic!("Expected WaitRecommendation event");
    }
}

#[test]
fn fortress_event_desync_detected() {
    let event: FortressEvent<TestConfig> = FortressEvent::DesyncDetected {
        frame: Frame::new(100),
        local_checksum: 0x1234,
        remote_checksum: 0x5678,
        addr: test_addr(8080),
    };

    if let FortressEvent::DesyncDetected {
        frame,
        local_checksum,
        remote_checksum,
        ..
    } = event
    {
        assert_eq!(frame, Frame::new(100));
        assert_eq!(local_checksum, 0x1234);
        assert_eq!(remote_checksum, 0x5678);
    } else {
        panic!("Expected DesyncDetected event");
    }
}

#[test]
fn fortress_event_sync_timeout() {
    let event: FortressEvent<TestConfig> = FortressEvent::SyncTimeout {
        addr: test_addr(8080),
        elapsed_ms: 10000,
    };

    if let FortressEvent::SyncTimeout { elapsed_ms, .. } = event {
        assert_eq!(elapsed_ms, 10000);
    } else {
        panic!("Expected SyncTimeout event");
    }
}

#[test]
fn fortress_event_equality() {
    let event1: FortressEvent<TestConfig> = FortressEvent::WaitRecommendation { skip_frames: 5 };
    let event2: FortressEvent<TestConfig> = FortressEvent::WaitRecommendation { skip_frames: 5 };
    let event3: FortressEvent<TestConfig> = FortressEvent::WaitRecommendation { skip_frames: 10 };

    assert_eq!(event1, event2);
    assert_ne!(event1, event3);
}

#[test]
fn fortress_event_clone() {
    let event: FortressEvent<TestConfig> = FortressEvent::Synchronized {
        addr: test_addr(8080),
    };
    let cloned = event;
    assert_eq!(event, cloned);
}

#[test]
fn fortress_event_debug_format() {
    let event: FortressEvent<TestConfig> = FortressEvent::WaitRecommendation { skip_frames: 3 };
    let debug = format!("{:?}", event);
    assert!(debug.contains("WaitRecommendation"));
    assert!(debug.contains('3'));
}

// ==========================================
// FortressEvent Display Tests
// ==========================================

/// Asserts a [`FortressEvent`]'s `Display` output against substrings derived
/// from an **exhaustive** match over the variant.
///
/// This is the Display-path drift detector that mirrors the exhaustive event
/// `match` in the network-test-peer: the `match self` below has no `_` arm, so
/// adding any new [`FortressEvent`] variant fails to compile until its expected
/// Display substrings are spelled out here. Each arm returns the leading
/// `"Variant("` prefix (checked with `starts_with`) followed by the labelled
/// field substrings that the [`Display`](std::fmt::Display) impl must emit
/// (each checked with `contains`).
///
/// Every variant's Display ends with `)`, so the helper also asserts
/// `ends_with(')')`. Combined with the per-field substrings this rejects any
/// trailing garbage appended after the closing paren, keeping the strength of
/// the cases that were originally exact-string (`assert_eq!`) comparisons
/// without re-spelling each full row.
#[track_caller]
fn check_event_display(event: &FortressEvent<TestConfig>) {
    // Exhaustive: no `_` arm. A new variant must be added here (and to the
    // sample list in the test) before the suite will compile.
    let expected: Vec<String> = match event {
        FortressEvent::Synchronizing {
            addr,
            total,
            count,
            total_requests_sent,
            elapsed_ms,
        } => vec![
            "Synchronizing(".to_string(),
            format!("{count}/{total}"),
            format!("addr={addr}"),
            format!("requests_sent={total_requests_sent}"),
            format!("elapsed={elapsed_ms}ms"),
        ],
        FortressEvent::Synchronized { addr } => {
            vec!["Synchronized(".to_string(), format!("addr={addr}")]
        },
        FortressEvent::Disconnected { addr } => {
            vec!["Disconnected(".to_string(), format!("addr={addr}")]
        },
        FortressEvent::NetworkInterrupted {
            addr,
            disconnect_timeout,
        } => vec![
            "NetworkInterrupted(".to_string(),
            format!("addr={addr}"),
            format!("timeout={disconnect_timeout}ms"),
        ],
        FortressEvent::NetworkResumed { addr } => {
            vec!["NetworkResumed(".to_string(), format!("addr={addr}")]
        },
        FortressEvent::WaitRecommendation { skip_frames } => vec![
            "WaitRecommendation(".to_string(),
            format!("skip_frames={skip_frames}"),
        ],
        FortressEvent::DesyncDetected {
            frame,
            local_checksum,
            remote_checksum,
            addr,
        } => vec![
            "DesyncDetected(".to_string(),
            format!("frame={}", frame.as_i32()),
            format!("local={local_checksum:#x}"),
            format!("remote={remote_checksum:#x}"),
            format!("addr={addr}"),
        ],
        FortressEvent::SyncTimeout { addr, elapsed_ms } => vec![
            "SyncTimeout(".to_string(),
            format!("addr={addr}"),
            format!("elapsed={elapsed_ms}ms"),
        ],
        FortressEvent::IncompatibleSession { addr, reason } => vec![
            "IncompatibleSession(".to_string(),
            format!("addr={addr}"),
            format!("reason={reason}"),
        ],
        FortressEvent::ReplayDesync {
            frame,
            expected_checksum,
            actual_checksum,
        } => vec![
            "ReplayDesync(".to_string(),
            format!("frame={}", frame.as_i32()),
            format!("expected={expected_checksum:#x}"),
            format!("actual={actual_checksum:#x}"),
        ],
        FortressEvent::SpectatorDivergence {
            frame,
            player,
            primary_addr,
            conflicting_addr,
        } => vec![
            "SpectatorDivergence(".to_string(),
            format!("frame={}", frame.as_i32()),
            format!("player={player}"),
            format!("primary_addr={primary_addr}"),
            format!("conflicting_addr={conflicting_addr}"),
        ],
        FortressEvent::InputDelayRecommendation {
            player_handle,
            current_delay,
            suggested_delay,
        } => vec![
            "InputDelayRecommendation(".to_string(),
            format!("player={player_handle}"),
            format!("current={current_delay}"),
            format!("suggested={suggested_delay}"),
        ],
        FortressEvent::PeerDropped { handle, addr } => vec![
            "PeerDropped(".to_string(),
            format!("handle={handle}"),
            format!("addr={addr}"),
        ],
        #[cfg(feature = "hot-join")]
        FortressEvent::JoinRequested { handle, addr } => vec![
            "JoinRequested(".to_string(),
            format!("handle={handle}"),
            format!("addr={addr}"),
        ],
        #[cfg(feature = "hot-join")]
        FortressEvent::PeerJoined { handle, addr } => vec![
            "PeerJoined(".to_string(),
            format!("handle={handle}"),
            format!("addr={addr}"),
        ],
    };

    let display = event.to_string();
    let (prefix, substrings) = expected
        .split_first()
        .expect("each variant must supply at least the prefix");
    // The exact string rejects reordered, missing, extra, or trailing output.
    let expected_display = format!("{prefix}{})", substrings.join(", "));
    assert_eq!(display, expected_display);
}

#[test]
fn fortress_event_display_renders_every_variant() {
    // One constructed sample per FortressEvent variant. The helper derives
    // the expected substrings via an exhaustive match, so this list and the
    // helper's match must both name every variant -- a missing variant fails
    // to compile, guarding the Display path against silent drift.
    let samples: &[FortressEvent<TestConfig>] = &[
        FortressEvent::Synchronizing {
            addr: test_addr(8080),
            total: 5,
            count: 2,
            total_requests_sent: 3,
            elapsed_ms: 100,
        },
        FortressEvent::Synchronized {
            addr: test_addr(9000),
        },
        FortressEvent::Disconnected {
            addr: test_addr(7000),
        },
        FortressEvent::NetworkInterrupted {
            addr: test_addr(8080),
            disconnect_timeout: 5000,
        },
        FortressEvent::NetworkResumed {
            addr: test_addr(8080),
        },
        FortressEvent::WaitRecommendation { skip_frames: 3 },
        FortressEvent::DesyncDetected {
            frame: Frame::new(100),
            local_checksum: 0x1234,
            remote_checksum: 0x5678,
            addr: test_addr(8080),
        },
        FortressEvent::SyncTimeout {
            addr: test_addr(8080),
            elapsed_ms: 10000,
        },
        FortressEvent::IncompatibleSession {
            addr: test_addr(8081),
            reason: IncompatibleSessionReason::NumPlayers { ours: 2, theirs: 3 },
        },
        FortressEvent::ReplayDesync {
            frame: Frame::new(42),
            expected_checksum: 0xAAAA,
            actual_checksum: 0xBBBB,
        },
        FortressEvent::SpectatorDivergence {
            frame: Frame::new(7),
            player: PlayerHandle::new(1),
            primary_addr: test_addr(7000),
            conflicting_addr: test_addr(7001),
        },
        FortressEvent::InputDelayRecommendation {
            player_handle: PlayerHandle::new(2),
            current_delay: 3,
            suggested_delay: 5,
        },
        FortressEvent::PeerDropped {
            handle: PlayerHandle::new(4),
            addr: test_addr(7002),
        },
        #[cfg(feature = "hot-join")]
        FortressEvent::JoinRequested {
            handle: PlayerHandle::new(5),
            addr: test_addr(7003),
        },
        #[cfg(feature = "hot-join")]
        FortressEvent::PeerJoined {
            handle: PlayerHandle::new(6),
            addr: test_addr(7004),
        },
    ];

    for event in samples {
        check_event_display(event);
    }
}

#[test]
fn fortress_event_spectator_divergence_fields() {
    let event: FortressEvent<TestConfig> = FortressEvent::SpectatorDivergence {
        frame: Frame::new(9),
        player: PlayerHandle::new(0),
        primary_addr: test_addr(7100),
        conflicting_addr: test_addr(7101),
    };
    if let FortressEvent::SpectatorDivergence {
        frame,
        player,
        primary_addr,
        conflicting_addr,
    } = event
    {
        assert_eq!(frame, Frame::new(9));
        assert_eq!(player, PlayerHandle::new(0));
        assert_eq!(primary_addr, test_addr(7100));
        assert_eq!(conflicting_addr, test_addr(7101));
    } else {
        panic!("Expected SpectatorDivergence");
    }
}

#[test]
fn fortress_event_replay_desync_fields() {
    let event: FortressEvent<TestConfig> = FortressEvent::ReplayDesync {
        frame: Frame::new(100),
        expected_checksum: 0x1234_5678,
        actual_checksum: 0xDEAD_BEEF,
    };
    if let FortressEvent::ReplayDesync {
        frame,
        expected_checksum,
        actual_checksum,
    } = event
    {
        assert_eq!(frame, Frame::new(100));
        assert_eq!(expected_checksum, 0x1234_5678);
        assert_eq!(actual_checksum, 0xDEAD_BEEF);
    } else {
        panic!("Expected ReplayDesync");
    }
}

// ==========================================
// SessionState Display Tests
// ==========================================

#[test]
fn player_slots_reason_display_names_both_sides() {
    assert_eq!(
        IncompatibleSessionReason::PlayerSlots { ours: 1, theirs: 2 }.to_string(),
        "player slots (registered for the peer=1, played by the peer=2)"
    );
}

#[test]
fn session_state_display_synchronizing() {
    assert_eq!(SessionState::Synchronizing.to_string(), "Synchronizing");
}

#[test]
fn session_state_display_running() {
    assert_eq!(SessionState::Running.to_string(), "Running");
}

#[cfg(all(test, feature = "hot-join"))]
#[test]
fn session_state_display_hot_joining() {
    assert_eq!(SessionState::HotJoining.to_string(), "HotJoining");
}

#[cfg(all(test, feature = "hot-join"))]
#[test]
fn fortress_event_join_requested_display() {
    let handle = PlayerHandle::new(3);
    let addr = test_addr(7200);
    let event: FortressEvent<TestConfig> = FortressEvent::JoinRequested { handle, addr };
    assert_eq!(
        event.to_string(),
        format!("JoinRequested(handle={handle}, addr={addr})")
    );
}

#[cfg(all(test, feature = "hot-join"))]
#[test]
fn fortress_event_peer_joined_display() {
    let handle = PlayerHandle::new(2);
    let addr = test_addr(7201);
    let event: FortressEvent<TestConfig> = FortressEvent::PeerJoined { handle, addr };
    assert_eq!(
        event.to_string(),
        format!("PeerJoined(handle={handle}, addr={addr})")
    );
}

// ==========================================
// InputStatus Display Tests
// ==========================================

#[test]
fn input_status_display_confirmed() {
    assert_eq!(InputStatus::Confirmed.to_string(), "Confirmed");
}

#[test]
fn input_status_display_predicted() {
    assert_eq!(InputStatus::Predicted.to_string(), "Predicted");
}

#[test]
fn input_status_display_disconnected() {
    assert_eq!(InputStatus::Disconnected.to_string(), "Disconnected");
}

// ==========================================
// Frame Display Tests
// ==========================================

#[test]
fn frame_display_valid() {
    assert_eq!(Frame::new(42).to_string(), "42");
    assert_eq!(Frame::new(0).to_string(), "0");
    assert_eq!(Frame::new(12345).to_string(), "12345");
}

#[test]
fn frame_display_null() {
    assert_eq!(Frame::NULL.to_string(), "NULL_FRAME");
}

#[test]
fn frame_display_negative() {
    // Negative frames other than NULL show as-is
    assert_eq!(Frame::new(-5).to_string(), "-5");
}

// ==========================================
// DesyncDetection Display Tests
// ==========================================

#[test]
fn desync_detection_display_on() {
    let detection = DesyncDetection::On { interval: 60 };
    assert_eq!(detection.to_string(), "On(interval=60)");
}

#[test]
fn desync_detection_display_on_custom_interval() {
    let detection = DesyncDetection::On { interval: 1 };
    assert_eq!(detection.to_string(), "On(interval=1)");
}

#[test]
fn desync_detection_display_off() {
    assert_eq!(DesyncDetection::Off.to_string(), "Off");
}

// ==========================================
// PlayerType Tests
// ==========================================

#[test]
fn player_type_local() {
    let player_type: PlayerType<SocketAddr> = PlayerType::Local;
    assert!(matches!(player_type, PlayerType::Local));
}

#[test]
fn player_type_remote() {
    let addr = test_addr(8080);
    let player_type: PlayerType<SocketAddr> = PlayerType::Remote(addr);

    if let PlayerType::Remote(received) = player_type {
        assert_eq!(received, addr);
    } else {
        panic!("Expected Remote player type");
    }
}

#[test]
fn player_type_spectator() {
    let addr = test_addr(9000);
    let player_type: PlayerType<SocketAddr> = PlayerType::Spectator(addr);

    if let PlayerType::Spectator(received) = player_type {
        assert_eq!(received, addr);
    } else {
        panic!("Expected Spectator player type");
    }
}

#[test]
fn player_type_equality() {
    let addr1 = test_addr(8080);
    let addr2 = test_addr(9000);

    assert_eq!(
        PlayerType::<SocketAddr>::Local,
        PlayerType::<SocketAddr>::Local
    );
    assert_eq!(PlayerType::Remote(addr1), PlayerType::Remote(addr1));
    assert_ne!(PlayerType::Remote(addr1), PlayerType::Remote(addr2));
    assert_ne!(PlayerType::<SocketAddr>::Local, PlayerType::Remote(addr1));
}

#[test]
fn player_type_clone() {
    let player_type: PlayerType<SocketAddr> = PlayerType::Remote(test_addr(8080));
    let cloned = player_type; // PlayerType is Copy
    assert_eq!(player_type, cloned);
}

#[test]
fn player_type_debug_format() {
    let local: PlayerType<SocketAddr> = PlayerType::Local;
    assert_eq!(format!("{:?}", local), "Local");

    let remote: PlayerType<SocketAddr> = PlayerType::Remote(test_addr(8080));
    let debug = format!("{:?}", remote);
    assert!(debug.contains("Remote"));
}

// ==========================================
// PlayerHandle Tests
// ==========================================

#[test]
fn player_handle_new() {
    let handle = PlayerHandle::new(0);
    assert_eq!(handle.as_usize(), 0);

    let handle = PlayerHandle::new(5);
    assert_eq!(handle.as_usize(), 5);
}

#[test]
fn player_handle_is_valid_player_for() {
    let handle = PlayerHandle::new(0);
    assert!(handle.is_valid_player_for(2));
    assert!(handle.is_valid_player_for(1));
    assert!(!handle.is_valid_player_for(0));

    let handle = PlayerHandle::new(5);
    assert!(handle.is_valid_player_for(6));
    assert!(!handle.is_valid_player_for(5));
    assert!(!handle.is_valid_player_for(4));
}

#[test]
fn player_handle_is_spectator_for() {
    let handle = PlayerHandle::new(0);
    assert!(!handle.is_spectator_for(2));

    let handle = PlayerHandle::new(2);
    assert!(handle.is_spectator_for(2));
    assert!(!handle.is_spectator_for(3));
}

#[test]
fn player_handle_equality() {
    let handle1 = PlayerHandle::new(1);
    let handle2 = PlayerHandle::new(1);
    let handle3 = PlayerHandle::new(2);

    assert_eq!(handle1, handle2);
    assert_ne!(handle1, handle3);
}

#[test]
fn player_handle_hash() {
    use std::collections::HashSet;
    let mut set = HashSet::new();
    set.insert(PlayerHandle::new(0));
    set.insert(PlayerHandle::new(1));
    set.insert(PlayerHandle::new(0)); // duplicate

    assert_eq!(set.len(), 2);
}

#[test]
fn player_handle_ordering() {
    let h0 = PlayerHandle::new(0);
    let h1 = PlayerHandle::new(1);
    let h2 = PlayerHandle::new(2);

    assert!(h0 < h1);
    assert!(h1 < h2);
    assert!(h0 < h2);
}

#[test]
fn player_handle_debug_format() {
    let handle = PlayerHandle::new(3);
    let debug = format!("{:?}", handle);
    assert!(debug.contains('3'));
}

#[test]
fn player_handle_display_format() {
    let handle = PlayerHandle::new(0);
    assert_eq!(format!("{}", handle), "PlayerHandle(0)");

    let handle = PlayerHandle::new(5);
    assert_eq!(format!("{}", handle), "PlayerHandle(5)");

    let handle = PlayerHandle::new(42);
    assert_eq!(format!("{}", handle), "PlayerHandle(42)");
}

// ==========================================
// PlayerType Display Tests
// ==========================================

#[test]
fn player_type_display_local() {
    let player: PlayerType<SocketAddr> = PlayerType::Local;
    assert_eq!(format!("{}", player), "Local");
}

#[test]
fn player_type_display_remote() {
    let addr = test_addr(8080);
    let player: PlayerType<SocketAddr> = PlayerType::Remote(addr);
    let display = format!("{}", player);
    assert!(display.starts_with("Remote("));
    assert!(display.contains("127.0.0.1:8080"));
}

#[test]
fn player_type_display_spectator() {
    let addr = test_addr(9000);
    let player: PlayerType<SocketAddr> = PlayerType::Spectator(addr);
    let display = format!("{}", player);
    assert!(display.starts_with("Spectator("));
    assert!(display.contains("127.0.0.1:9000"));
}

// ==========================================
// FortressRequest Display Tests
// ==========================================

#[test]
fn fortress_request_display_save_game_state() {
    let cell = GameStateCell::<Vec<u8>>::default();
    let request: FortressRequest<TestConfig> = FortressRequest::SaveGameState {
        cell,
        frame: Frame::new(100),
    };
    let display = format!("{}", request);
    assert_eq!(display, "SaveGameState(frame=100)");
}

#[test]
fn fortress_request_display_load_game_state() {
    let cell = GameStateCell::<Vec<u8>>::default();
    let request: FortressRequest<TestConfig> = FortressRequest::LoadGameState {
        cell,
        frame: Frame::new(50),
    };
    let display = format!("{}", request);
    assert_eq!(display, "LoadGameState(frame=50)");
}

#[test]
fn fortress_request_display_advance_frame() {
    use crate::InputVec;
    let inputs: InputVec<u8> = smallvec::smallvec![
        (1_u8, InputStatus::Confirmed),
        (2_u8, InputStatus::Predicted),
    ];
    let request: FortressRequest<TestConfig> = FortressRequest::AdvanceFrame { inputs };
    let display = format!("{}", request);
    assert_eq!(display, "AdvanceFrame(inputs=2)");
}

#[test]
fn fortress_request_display_advance_frame_empty() {
    use crate::InputVec;
    let inputs: InputVec<u8> = smallvec::smallvec![];
    let request: FortressRequest<TestConfig> = FortressRequest::AdvanceFrame { inputs };
    let display = format!("{}", request);
    assert_eq!(display, "AdvanceFrame(inputs=0)");
}

// ==========================================
// Frame Tests (additional tests beyond kani)
// ==========================================

#[test]
fn frame_null_constant() {
    assert_eq!(Frame::NULL.as_i32(), -1);
    assert!(Frame::NULL.is_null());
    assert!(!Frame::NULL.is_valid());
}

#[test]
fn frame_new() {
    let frame = Frame::new(0);
    assert_eq!(frame.as_i32(), 0);
    assert!(!frame.is_null());
    assert!(frame.is_valid());

    let frame = Frame::new(100);
    assert_eq!(frame.as_i32(), 100);
}

#[test]
fn frame_arithmetic() {
    let frame = Frame::new(10);

    // Addition with i32
    assert_eq!((frame + 5).as_i32(), 15);

    // Subtraction with i32
    assert_eq!((frame - 3).as_i32(), 7);

    // Subtraction between frames
    assert_eq!(Frame::new(10) - Frame::new(5), 5);
}

#[test]
fn frame_add_assign() {
    let mut frame = Frame::new(10);
    frame += 5;
    assert_eq!(frame.as_i32(), 15);
}

#[test]
fn frame_sub_assign() {
    let mut frame = Frame::new(10);
    frame -= 3;
    assert_eq!(frame.as_i32(), 7);
}

#[test]
fn frame_comparison() {
    let f1 = Frame::new(5);
    let f2 = Frame::new(10);
    let f3 = Frame::new(5);

    assert!(f1 < f2);
    assert!(f2 > f1);
    assert!(f1 <= f3);
    assert!(f1 >= f3);
    assert_eq!(f1, f3);
}

#[test]
fn frame_modulo() {
    let frame = Frame::new(135);
    let remainder = frame % 128;
    assert_eq!(remainder, 7);
}

#[test]
fn frame_operators_are_total_at_numeric_boundaries() {
    assert_eq!(Frame::new(i32::MAX) + 1, Frame::new(i32::MAX));
    assert_eq!(Frame::new(i32::MAX) + Frame::new(1), Frame::new(i32::MAX));

    let mut added = Frame::new(i32::MAX);
    added += 1;
    assert_eq!(added, Frame::new(i32::MAX));

    assert_eq!(Frame::new(i32::MIN) - 1, Frame::new(i32::MIN));
    assert_eq!(Frame::new(i32::MIN) - Frame::new(1), i32::MIN);

    let mut subtracted = Frame::new(i32::MIN);
    subtracted -= 1;
    assert_eq!(subtracted, Frame::new(i32::MIN));

    assert_eq!(Frame::new(7) % 0, 0);
    let negative_one = std::hint::black_box(-1);
    assert_eq!(Frame::new(i32::MIN) % negative_one, 0);
}

#[test]
fn legacy_usize_conversion_saturates_instead_of_truncating() {
    let too_large = (i32::MAX as usize).saturating_add(1);
    assert_eq!(Frame::from(too_large), Frame::new(i32::MAX));
    assert_eq!(Frame::from(usize::MAX), Frame::new(i32::MAX));
}

#[test]
fn frame_to_option() {
    assert!(Frame::NULL.to_option().is_none());
    assert_eq!(Frame::new(5).to_option(), Some(Frame::new(5)));
}

#[test]
fn frame_from_option() {
    assert_eq!(Frame::from_option(None), Frame::NULL);
    assert_eq!(Frame::from_option(Some(Frame::new(5))), Frame::new(5));
}

#[test]
fn frame_debug_format() {
    let frame = Frame::new(42);
    let debug = format!("{:?}", frame);
    // Use multi-char string to avoid single_char_pattern lint
    assert!(debug.contains("42"));
}

// ==========================================
// Frame Checked/Saturating Arithmetic Tests
// ==========================================

#[test]
fn frame_checked_add_normal() {
    let frame = Frame::new(100);
    assert_eq!(frame.checked_add(50), Some(Frame::new(150)));
    assert_eq!(frame.checked_add(-50), Some(Frame::new(50)));
    assert_eq!(frame.checked_add(0), Some(frame));
}

#[test]
fn frame_checked_add_overflow() {
    let frame = Frame::new(i32::MAX);
    assert_eq!(frame.checked_add(1), None);
    assert_eq!(frame.checked_add(100), None);

    // Underflow case
    let frame = Frame::new(i32::MIN);
    assert_eq!(frame.checked_add(-1), None);
}

#[test]
fn frame_checked_sub_normal() {
    let frame = Frame::new(100);
    assert_eq!(frame.checked_sub(50), Some(Frame::new(50)));
    assert_eq!(frame.checked_sub(-50), Some(Frame::new(150)));
    assert_eq!(frame.checked_sub(0), Some(frame));
}

#[test]
fn frame_checked_sub_overflow() {
    let frame = Frame::new(i32::MIN);
    assert_eq!(frame.checked_sub(1), None);

    let frame = Frame::new(i32::MAX);
    assert_eq!(frame.checked_sub(-1), None);
}

#[test]
fn frame_saturating_add_normal() {
    let frame = Frame::new(100);
    assert_eq!(frame.saturating_add(50), Frame::new(150));
    assert_eq!(frame.saturating_add(-50), Frame::new(50));
}

#[test]
fn frame_saturating_add_clamps_at_max() {
    let frame = Frame::new(i32::MAX);
    assert_eq!(frame.saturating_add(1), Frame::new(i32::MAX));
    assert_eq!(frame.saturating_add(100), Frame::new(i32::MAX));
}

#[test]
fn frame_saturating_add_clamps_at_min() {
    let frame = Frame::new(i32::MIN);
    assert_eq!(frame.saturating_add(-1), Frame::new(i32::MIN));
    assert_eq!(frame.saturating_add(-100), Frame::new(i32::MIN));
}

#[test]
fn frame_saturating_sub_normal() {
    let frame = Frame::new(100);
    assert_eq!(frame.saturating_sub(50), Frame::new(50));
    assert_eq!(frame.saturating_sub(-50), Frame::new(150));
}

#[test]
fn frame_saturating_sub_clamps_at_min() {
    let frame = Frame::new(i32::MIN);
    assert_eq!(frame.saturating_sub(1), Frame::new(i32::MIN));
}

#[test]
fn frame_saturating_sub_clamps_at_max() {
    let frame = Frame::new(i32::MAX);
    assert_eq!(frame.saturating_sub(-1), Frame::new(i32::MAX));
}

#[test]
fn frame_abs_diff_basic() {
    let f1 = Frame::new(10);
    let f2 = Frame::new(15);

    // Order-independent
    assert_eq!(f1.abs_diff(f2), 5);
    assert_eq!(f2.abs_diff(f1), 5);

    // Same frame
    assert_eq!(f1.abs_diff(f1), 0);
}

#[test]
fn frame_abs_diff_extremes() {
    // Large positive difference
    let f1 = Frame::new(0);
    let f2 = Frame::new(i32::MAX);
    assert_eq!(f1.abs_diff(f2), i32::MAX as u32);

    // With NULL frame (-1)
    let null = Frame::NULL;
    let zero = Frame::new(0);
    assert_eq!(null.abs_diff(zero), 1);
}

// ==========================================
// Safe Frame Macro Tests
// ==========================================

#[test]
fn safe_frame_add_normal_operation() {
    let frame = Frame::new(100);
    let result = safe_frame_add!(frame, 50, "test_normal_add");
    assert_eq!(result, Frame::new(150));
}

#[test]
fn safe_frame_add_returns_saturated_on_overflow() {
    let frame = Frame::new(i32::MAX);
    let result = safe_frame_add!(frame, 1, "test_overflow_add");
    // Should return saturated value (max) instead of panicking
    assert_eq!(result, Frame::new(i32::MAX));
}

#[test]
fn safe_frame_sub_normal_operation() {
    let frame = Frame::new(100);
    let result = safe_frame_sub!(frame, 50, "test_normal_sub");
    assert_eq!(result, Frame::new(50));
}

#[test]
fn safe_frame_sub_returns_saturated_on_underflow() {
    let frame = Frame::new(i32::MIN);
    let result = safe_frame_sub!(frame, 1, "test_underflow_sub");
    // Should return saturated value (min) instead of panicking
    assert_eq!(result, Frame::new(i32::MIN));
}

#[test]
fn safe_frame_macros_accept_negative_deltas() {
    let frame = Frame::new(100);

    // Negative add = subtract
    let result = safe_frame_add!(frame, -25, "test_negative_add");
    assert_eq!(result, Frame::new(75));

    // Negative sub = add
    let result = safe_frame_sub!(frame, -25, "test_negative_sub");
    assert_eq!(result, Frame::new(125));
}

// ==========================================
// Frame Ergonomic Methods Tests
// ==========================================

#[test]
fn frame_as_usize_positive() {
    assert_eq!(Frame::new(0).as_usize(), Some(0));
    assert_eq!(Frame::new(42).as_usize(), Some(42));
    assert_eq!(Frame::new(i32::MAX).as_usize(), Some(i32::MAX as usize));
}

#[test]
fn frame_as_usize_negative() {
    assert_eq!(Frame::NULL.as_usize(), None);
    assert_eq!(Frame::new(-1).as_usize(), None);
    assert_eq!(Frame::new(-100).as_usize(), None);
    assert_eq!(Frame::new(i32::MIN).as_usize(), None);
}

#[test]
fn frame_try_as_usize_positive() {
    assert_eq!(Frame::new(0).try_as_usize().unwrap(), 0);
    assert_eq!(Frame::new(42).try_as_usize().unwrap(), 42);
}

#[test]
fn frame_try_as_usize_negative_returns_error() {
    let err = Frame::NULL.try_as_usize().unwrap_err();
    assert!(matches!(
        err,
        FortressError::InvalidFrameStructured {
            reason: InvalidFrameReason::MustBeNonNegative,
            ..
        }
    ));
}

#[test]
fn frame_buffer_index_basic() {
    assert_eq!(Frame::new(0).buffer_index(4), Some(0));
    assert_eq!(Frame::new(1).buffer_index(4), Some(1));
    assert_eq!(Frame::new(4).buffer_index(4), Some(0));
    assert_eq!(Frame::new(7).buffer_index(4), Some(3));
    assert_eq!(Frame::new(100).buffer_index(8), Some(4)); // 100 % 8 = 4
}

#[test]
fn frame_buffer_index_negative_frame() {
    assert_eq!(Frame::NULL.buffer_index(4), None);
    assert_eq!(Frame::new(-5).buffer_index(4), None);
}

#[test]
fn frame_buffer_index_zero_size() {
    assert_eq!(Frame::new(5).buffer_index(0), None);
    assert_eq!(Frame::new(0).buffer_index(0), None);
}

#[test]
fn frame_try_buffer_index_success() {
    assert_eq!(Frame::new(0).try_buffer_index(4).unwrap(), 0);
    assert_eq!(Frame::new(1).try_buffer_index(4).unwrap(), 1);
    assert_eq!(Frame::new(4).try_buffer_index(4).unwrap(), 0);
    assert_eq!(Frame::new(7).try_buffer_index(4).unwrap(), 3);
    assert_eq!(Frame::new(100).try_buffer_index(8).unwrap(), 4); // 100 % 8 = 4
}

#[test]
fn frame_try_buffer_index_negative_frame() {
    let err = Frame::NULL.try_buffer_index(4).unwrap_err();
    assert!(matches!(err, FortressError::InvalidFrameStructured { .. }));

    let err = Frame::new(-5).try_buffer_index(4).unwrap_err();
    assert!(matches!(err, FortressError::InvalidFrameStructured { .. }));
}

#[test]
fn frame_try_buffer_index_zero_size() {
    let err = Frame::new(5).try_buffer_index(0).unwrap_err();
    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ZeroBufferSize
        }
    ));

    // Verify ZeroBufferSize error takes precedence even with Frame::new(0)
    let err = Frame::new(0).try_buffer_index(0).unwrap_err();
    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ZeroBufferSize
        }
    ));
}

#[test]
fn frame_try_add_success() {
    let frame = Frame::new(100);
    assert_eq!(frame.try_add(50).unwrap(), Frame::new(150));
    assert_eq!(frame.try_add(-50).unwrap(), Frame::new(50));
    assert_eq!(frame.try_add(0).unwrap(), Frame::new(100));
}

#[test]
fn frame_try_add_overflow() {
    let err = Frame::new(i32::MAX).try_add(1).unwrap_err();
    assert!(matches!(
        err,
        FortressError::FrameArithmeticOverflow {
            operation: "add",
            operand: 1,
            ..
        }
    ));
}

#[test]
fn frame_try_sub_success() {
    let frame = Frame::new(100);
    assert_eq!(frame.try_sub(50).unwrap(), Frame::new(50));
    assert_eq!(frame.try_sub(-50).unwrap(), Frame::new(150));
}

#[test]
fn frame_try_sub_overflow() {
    let err = Frame::new(i32::MIN).try_sub(1).unwrap_err();
    assert!(matches!(
        err,
        FortressError::FrameArithmeticOverflow {
            operation: "sub",
            operand: 1,
            ..
        }
    ));
}

#[test]
fn frame_next_success() {
    assert_eq!(Frame::new(0).next().unwrap(), Frame::new(1));
    assert_eq!(Frame::new(100).next().unwrap(), Frame::new(101));
}

#[test]
fn frame_next_overflow() {
    assert!(Frame::new(i32::MAX).next().is_err());
}

#[test]
fn frame_prev_success() {
    assert_eq!(Frame::new(1).prev().unwrap(), Frame::new(0));
    assert_eq!(Frame::new(100).prev().unwrap(), Frame::new(99));
}

#[test]
fn frame_prev_overflow() {
    assert!(Frame::new(i32::MIN).prev().is_err());
}

#[test]
fn frame_saturating_next() {
    assert_eq!(Frame::new(0).saturating_next(), Frame::new(1));
    assert_eq!(Frame::new(100).saturating_next(), Frame::new(101));
    assert_eq!(Frame::new(i32::MAX).saturating_next(), Frame::new(i32::MAX));
}

#[test]
fn frame_saturating_prev() {
    assert_eq!(Frame::new(1).saturating_prev(), Frame::new(0));
    assert_eq!(Frame::new(100).saturating_prev(), Frame::new(99));
    assert_eq!(Frame::new(i32::MIN).saturating_prev(), Frame::new(i32::MIN));
}

#[test]
fn frame_from_usize_valid() {
    assert_eq!(Frame::from_usize(0), Some(Frame::new(0)));
    assert_eq!(Frame::from_usize(42), Some(Frame::new(42)));
    assert_eq!(
        Frame::from_usize(i32::MAX as usize),
        Some(Frame::new(i32::MAX))
    );
}

#[test]
fn frame_from_usize_too_large() {
    let too_large = (i32::MAX as usize) + 1;
    assert_eq!(Frame::from_usize(too_large), None);
    assert_eq!(Frame::from_usize(usize::MAX), None);
}

#[test]
fn frame_try_from_usize_valid() {
    assert_eq!(Frame::try_from_usize(0).unwrap(), Frame::new(0));
    assert_eq!(Frame::try_from_usize(42).unwrap(), Frame::new(42));
}

#[test]
fn frame_try_from_usize_too_large() {
    let too_large = (i32::MAX as usize) + 1;
    let err = Frame::try_from_usize(too_large).unwrap_err();
    assert!(matches!(
        err,
        FortressError::FrameValueTooLarge { value } if value == too_large
    ));
}

#[test]
fn frame_distance_to_basic() {
    let a = Frame::new(100);
    let b = Frame::new(150);

    assert_eq!(a.distance_to(b), Some(50));
    assert_eq!(b.distance_to(a), Some(-50));
    assert_eq!(a.distance_to(a), Some(0));
}

#[test]
fn frame_distance_to_with_negative_frames() {
    let a = Frame::new(-10);
    let b = Frame::new(10);
    assert_eq!(a.distance_to(b), Some(20));
    assert_eq!(b.distance_to(a), Some(-20));
}

#[test]
fn frame_distance_to_overflow() {
    // This would overflow: i32::MAX - i32::MIN
    assert_eq!(Frame::new(i32::MIN).distance_to(Frame::new(i32::MAX)), None);
    assert_eq!(Frame::new(i32::MAX).distance_to(Frame::new(i32::MIN)), None);
}

#[test]
fn frame_is_within_inside() {
    let reference = Frame::new(100);
    assert!(Frame::new(100).is_within(5, reference)); // diff = 0
    assert!(Frame::new(98).is_within(5, reference)); // diff = 2
    assert!(Frame::new(102).is_within(5, reference)); // diff = 2
    assert!(Frame::new(95).is_within(5, reference)); // diff = 5 (boundary)
    assert!(Frame::new(105).is_within(5, reference)); // diff = 5 (boundary)
}

#[test]
fn frame_is_within_outside() {
    let reference = Frame::new(100);
    assert!(!Frame::new(94).is_within(5, reference)); // diff = 6
    assert!(!Frame::new(106).is_within(5, reference)); // diff = 6
    assert!(!Frame::new(0).is_within(5, reference)); // diff = 100
}

#[test]
fn frame_is_within_zero_window() {
    let reference = Frame::new(100);
    assert!(Frame::new(100).is_within(0, reference)); // exact match
    assert!(!Frame::new(99).is_within(0, reference)); // any diff is outside
    assert!(!Frame::new(101).is_within(0, reference));
}

#[test]
fn frame_is_within_max_window() {
    let reference = Frame::new(0);
    // With max window, everything should be within
    assert!(Frame::new(i32::MAX).is_within(u32::MAX, reference));
    assert!(Frame::new(i32::MIN).is_within(u32::MAX, reference));
}
