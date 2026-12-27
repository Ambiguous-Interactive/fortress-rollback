//! Tests for `SessionBuilder`.
//!
//! Moved out of `builder.rs` as a behavior-preserving module split (#593).
//! The module keeps the same `sessions::builder::tests` path.

use super::*;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
struct TestInput {
    inp: u8,
}

struct TestConfig;

impl Config for TestConfig {
    type Input = TestInput;
    type State = Vec<u8>;
    type Address = SocketAddr;
}

struct ZeroWidthInputConfig;

impl Config for ZeroWidthInputConfig {
    type Input = ();
    type State = Vec<u8>;
    type Address = SocketAddr;
}

// ========================================================================
// SessionBuilder SaveMode Integration Tests
// ========================================================================

#[test]
fn test_with_save_mode_every_frame() {
    let builder = SessionBuilder::<TestConfig>::new().with_save_mode(SaveMode::EveryFrame);
    assert_eq!(builder.save_mode, SaveMode::EveryFrame);
}

#[test]
fn test_with_save_mode_sparse() {
    let builder = SessionBuilder::<TestConfig>::new().with_save_mode(SaveMode::Sparse);
    assert_eq!(builder.save_mode, SaveMode::Sparse);
}

#[test]
fn test_builder_default_save_mode() {
    let builder = SessionBuilder::<TestConfig>::new();
    assert_eq!(builder.save_mode, SaveMode::EveryFrame);
}

// ========================================================================
// Input Delay Bounds Tests
// These tests verify the fix for a Kani-discovered edge case where
// frame_delay >= INPUT_QUEUE_LENGTH could cause circular buffer overflow.
// ========================================================================

#[test]
fn test_with_input_delay_accepts_zero() {
    let builder = SessionBuilder::<TestConfig>::new()
        .with_input_delay(0)
        .expect("Zero delay should be valid");
    assert_eq!(builder.input_delay, 0);
}

#[test]
fn test_with_input_delay_accepts_typical_values() {
    for delay in 1..=8 {
        let builder = SessionBuilder::<TestConfig>::new()
            .with_input_delay(delay)
            .expect("Typical delay values should be valid");
        assert_eq!(builder.input_delay, delay);
    }
}

#[test]
fn test_with_input_delay_accepts_max_valid() {
    use crate::input_queue::INPUT_QUEUE_LENGTH;
    let max_delay = INPUT_QUEUE_LENGTH - 1;
    let builder = SessionBuilder::<TestConfig>::new()
        .with_input_delay(max_delay)
        .expect("Max delay should be valid");
    assert_eq!(builder.input_delay, max_delay);
}

#[test]
fn test_with_input_delay_rejects_excessive_delay() {
    use crate::input_queue::INPUT_QUEUE_LENGTH;
    let result = SessionBuilder::<TestConfig>::new().with_input_delay(INPUT_QUEUE_LENGTH);
    // Excessive delay should return an error
    assert!(result.is_err());
}

#[test]
fn test_with_input_delay_rejects_very_large_delay() {
    use crate::input_queue::INPUT_QUEUE_LENGTH;
    let result = SessionBuilder::<TestConfig>::new().with_input_delay(INPUT_QUEUE_LENGTH * 2);
    // Excessive delay should return an error
    assert!(result.is_err());
}

// ========================================================================
// SessionBuilder Config Integration Tests
// ========================================================================

#[test]
fn test_with_input_queue_config() {
    let builder =
        SessionBuilder::<TestConfig>::new().with_input_queue_config(InputQueueConfig::minimal());
    assert_eq!(builder.input_queue_config.queue_length, 32);
}

#[test]
fn test_input_queue_config_affects_max_delay() {
    // With minimal config (queue_length=32), max delay is 31
    let builder = SessionBuilder::<TestConfig>::new()
        .with_input_queue_config(InputQueueConfig::minimal())
        .with_input_delay(31)
        .expect("Delay of 31 should be valid with minimal config"); // Should succeed
    assert_eq!(builder.input_delay, 31);
}

#[test]
fn rollback_window_and_input_delay_must_fit_queue_storage() {
    let bounded_protocol = ProtocolConfig {
        pending_output_limit: 32,
        ..ProtocolConfig::default()
    };
    let exact = SessionBuilder::<TestConfig>::new()
        .with_input_queue_config(InputQueueConfig { queue_length: 32 })
        .with_protocol_config(bounded_protocol.clone())
        .with_max_prediction_window(30)
        .with_input_delay(1)
        .expect("individual delay bound");
    exact
        .validate_rollback_config()
        .expect("30 prediction + 1 delay fits a 32-slot ring");
    exact
        .validate_synctest_config()
        .expect("synctest uses the same exact storage bound");

    let over = SessionBuilder::<TestConfig>::new()
        .with_input_queue_config(InputQueueConfig { queue_length: 32 })
        .with_protocol_config(bounded_protocol)
        .with_max_prediction_window(30)
        .with_input_delay(2)
        .expect("individual delay bound");
    for error in [
        over.validate_rollback_config()
            .expect_err("combined span is too large"),
        over.validate_synctest_config()
            .expect_err("synctest combined span is too large"),
    ] {
        assert!(matches!(
            error,
            FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::ConfigValueOutOfRange {
                    field: "max_prediction + input_delay",
                    min: 0,
                    max: 31,
                    actual: 32,
                }
            }
        ));
    }
}

#[test]
fn test_input_queue_config_custom_queue_rejects_excessive_delay() {
    // With minimal config (queue_length=32), max delay is 31
    // Trying to set delay=32 should return an error
    let result = SessionBuilder::<TestConfig>::new()
        .with_input_queue_config(InputQueueConfig::minimal())
        .with_input_delay(32);
    assert!(result.is_err());
}

#[test]
fn with_sync_config_applies_to_builder() {
    let builder = SessionBuilder::<TestConfig>::new().with_sync_config(SyncConfig::high_latency());
    assert_eq!(builder.sync_config, SyncConfig::high_latency());
}

#[test]
fn rollback_config_rejects_nonfunctional_sync_timing() {
    let cases = [
        (
            SyncConfig {
                num_sync_packets: 0,
                ..SyncConfig::default()
            },
            "num_sync_packets",
        ),
        (
            SyncConfig {
                sync_retry_interval: Duration::ZERO,
                ..SyncConfig::default()
            },
            "sync_retry_interval",
        ),
        (
            SyncConfig {
                sync_timeout: Some(Duration::ZERO),
                ..SyncConfig::default()
            },
            "sync_timeout",
        ),
        (
            SyncConfig {
                running_retry_interval: Duration::ZERO,
                ..SyncConfig::default()
            },
            "running_retry_interval",
        ),
        (
            SyncConfig {
                keepalive_interval: Duration::ZERO,
                ..SyncConfig::default()
            },
            "keepalive_interval",
        ),
    ];

    for (sync_config, expected_field) in cases {
        let error = SessionBuilder::<TestConfig>::new()
            .with_sync_config(sync_config)
            .validate_rollback_config()
            .expect_err("nonfunctional sync timing must fail before endpoint construction");
        match error {
            FortressError::InvalidRequestStructured {
                kind:
                    InvalidRequestKind::ConfigValueOutOfRange { field, .. }
                    | InvalidRequestKind::DurationConfigOutOfRange { field, .. },
            } => assert_eq!(field, expected_field),
            other => panic!("expected structured config error, got {other:?}"),
        }
    }
}

#[test]
fn rollback_config_rejects_disconnect_notification_after_timeout() {
    let error = SessionBuilder::<TestConfig>::new()
        .with_disconnect_timeout(Duration::from_secs(1))
        .with_disconnect_notify_delay(Duration::from_secs(2))
        .validate_rollback_config()
        .expect_err("notification delay after timeout cannot produce a valid warning window");

    assert!(matches!(
        error,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::DurationConfigOutOfRange {
                field: "disconnect_notify_delay",
                min_ms: 0,
                max_ms: 1_000,
                actual_ms: 2_000,
            }
        }
    ));
}

#[cfg(feature = "trace-validation")]
#[test]
fn handshake_trace_capacity_accepts_semantic_endpoint_bound() {
    let builder = SessionBuilder::<TestConfig>::new()
        .with_handshake_trace_capacity(MAX_HANDSHAKE_TRACE_EVENTS)
        .expect("semantic endpoint bound is valid");

    assert_eq!(
        builder.handshake_trace_capacity,
        Some(MAX_HANDSHAKE_TRACE_EVENTS)
    );
}

#[cfg(feature = "trace-validation")]
#[test]
fn handshake_trace_capacity_rejects_zero_and_above_semantic_bound() {
    for invalid in [0, MAX_HANDSHAKE_TRACE_EVENTS + 1] {
        let error = SessionBuilder::<TestConfig>::new()
            .with_handshake_trace_capacity(invalid)
            .expect_err("out-of-range trace capacity must fail");

        assert_eq!(
            error,
            FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::ConfigValueOutOfRange {
                    field: "handshake_trace_capacity",
                    min: 1,
                    max: MAX_HANDSHAKE_TRACE_EVENTS as u64,
                    actual: invalid as u64,
                },
            }
        );
    }
}

#[cfg(feature = "trace-validation")]
#[test]
fn coordinated_drop_trace_capacity_accepts_semantic_session_bound() {
    let bound = crate::sessions::coordinated_drop_trace::MAX_COORDINATED_DROP_TRACE_EVENTS;
    let builder = SessionBuilder::<TestConfig>::new()
        .with_coordinated_drop_trace_capacity(bound)
        .expect("semantic session bound is valid");

    assert_eq!(builder.coordinated_drop_trace_capacity, Some(bound));
}

#[cfg(feature = "trace-validation")]
#[test]
fn coordinated_drop_trace_capacity_rejects_zero_and_above_semantic_bound() {
    let bound = crate::sessions::coordinated_drop_trace::MAX_COORDINATED_DROP_TRACE_EVENTS;
    for invalid in [0, bound + 1] {
        let error = SessionBuilder::<TestConfig>::new()
            .with_coordinated_drop_trace_capacity(invalid)
            .expect_err("out-of-range trace capacity must fail");

        assert_eq!(
            error,
            FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::ConfigValueOutOfRange {
                    field: "coordinated_drop_trace_capacity",
                    min: 1,
                    max: bound as u64,
                    actual: invalid as u64,
                },
            }
        );
    }
}

#[test]
fn with_protocol_config_applies_to_builder() {
    let builder =
        SessionBuilder::<TestConfig>::new().with_protocol_config(ProtocolConfig::competitive());
    assert_eq!(builder.protocol_config, ProtocolConfig::competitive());
}

// ========================================================================
// Event Queue Size Tests
// ========================================================================

#[test]
fn test_with_event_queue_size_rejects_too_small() {
    // Values less than 10 should be rejected
    let result = SessionBuilder::<TestConfig>::new().with_event_queue_size(9);
    assert!(result.is_err());
}

#[test]
fn test_with_event_queue_size_rejects_zero() {
    let result = SessionBuilder::<TestConfig>::new().with_event_queue_size(0);
    assert!(result.is_err());
}

#[test]
fn test_with_event_queue_size_accepts_minimum() {
    // Minimum value of 10 should be accepted
    let builder = SessionBuilder::<TestConfig>::new()
        .with_event_queue_size(10)
        .expect("Event queue size of 10 should be valid");
    assert_eq!(builder.event_queue_size, 10);
}

#[test]
fn test_with_event_queue_size_accepts_valid_values() {
    // Test various valid values
    for size in [10, 50, 100, 200, 500] {
        let builder = SessionBuilder::<TestConfig>::new()
            .with_event_queue_size(size)
            .expect("Valid event queue size should be accepted");
        assert_eq!(builder.event_queue_size, size);
    }
}

#[test]
fn test_builder_default_event_queue_size() {
    // Default should be 100
    let builder = SessionBuilder::<TestConfig>::new();
    assert_eq!(builder.event_queue_size, DEFAULT_EVENT_QUEUE_SIZE);
    assert_eq!(builder.event_queue_size, 100);
}

#[cfg(feature = "hot-join")]
#[test]
fn with_hot_join_serve_timeout_polls_rejects_values_below_two() {
    for polls in [0, 1] {
        let result = SessionBuilder::<TestConfig>::new().with_hot_join_serve_timeout_polls(polls);
        assert!(matches!(
            result,
            Err(FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::NotSupported { .. }
            })
        ));
    }
}

#[cfg(feature = "hot-join")]
#[test]
fn with_hot_join_serve_timeout_polls_accepts_two() {
    let builder = SessionBuilder::<TestConfig>::new()
        .with_hot_join_serve_timeout_polls(2)
        .expect("two polls leaves a serve open across calls");
    assert_eq!(builder.hot_join_serve_timeout_polls, 2);
}

#[cfg(feature = "hot-join")]
#[test]
fn with_hot_join_max_snapshot_wire_bytes_rejects_zero() {
    let result = SessionBuilder::<TestConfig>::new().with_hot_join_max_snapshot_wire_bytes(0);
    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "hot_join_max_snapshot_wire_bytes",
                min: 1,
                actual: 0,
                ..
            }
        })
    ));
}

#[cfg(feature = "hot-join")]
#[test]
fn with_hot_join_max_snapshot_wire_bytes_accepts_positive_value() {
    let builder = SessionBuilder::<TestConfig>::new()
        .with_hot_join_max_snapshot_wire_bytes(8192)
        .expect("positive snapshot wire cap is valid");
    assert_eq!(builder.hot_join_max_snapshot_wire_bytes, 8192);
}

// ========================================================================
// Convenience Method Tests (add_local_player, add_remote_player)
// ========================================================================

fn test_addr(port: u16) -> SocketAddr {
    SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), port)
}

struct DummySocket;

impl NonBlockingSocket<SocketAddr> for DummySocket {
    fn send_to(&mut self, _msg: &crate::Message, _addr: &SocketAddr) {}

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, crate::Message)> {
        Vec::new()
    }
}

fn single_local_builder() -> SessionBuilder<TestConfig> {
    SessionBuilder::<TestConfig>::new()
        .with_num_players(1)
        .unwrap()
        .add_local_player(PlayerHandle::new(0))
        .unwrap()
}

fn assert_allocation_failed(err: FortressError, expected_context: &'static str) {
    match err {
        FortressError::InvalidRequestStructured {
            kind:
                InvalidRequestKind::AllocationFailed {
                    context,
                    requested_elements,
                },
        } => {
            assert_eq!(context, expected_context);
            assert!(requested_elements > 0);
        },
        other => panic!("expected allocation failure, got {other:?}"),
    }
}

#[test]
fn with_num_players_accepts_large_user_configured_values() {
    let builder = SessionBuilder::<TestConfig>::new()
        .with_num_players(usize::MAX)
        .unwrap();

    assert_eq!(builder.num_players, usize::MAX);
}

#[test]
fn start_p2p_session_reports_not_enough_players_for_huge_player_count_quickly() {
    let err = SessionBuilder::<TestConfig>::new()
        .with_num_players(usize::MAX)
        .unwrap()
        .add_local_player(PlayerHandle::new(0))
        .unwrap()
        .start_p2p_session(DummySocket)
        .unwrap_err();

    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::NotEnoughPlayers {
                expected: usize::MAX,
                actual: 1,
            }
        }
    ));
}

#[test]
fn with_spectator_config_stores_extreme_catch_up_values() {
    for (max_frames_behind, catchup_speed) in [(usize::MAX, usize::MAX), (0, 0)] {
        let config = SpectatorConfig {
            catchup_speed,
            max_frames_behind,
            ..SpectatorConfig::default()
        };
        let builder = SessionBuilder::<TestConfig>::new().with_spectator_config(config);

        assert_eq!(builder.spectator_config, config);
    }
}

#[test]
fn start_p2p_session_rejects_max_prediction_beyond_queue_storage() {
    let err = single_local_builder()
        .with_max_prediction_window(usize::MAX)
        .start_p2p_session(DummySocket)
        .unwrap_err();

    match err {
        FortressError::InvalidRequestStructured {
            kind:
                InvalidRequestKind::ConfigValueOutOfRange {
                    field,
                    min,
                    max,
                    actual,
                },
        } => {
            assert_eq!(field, "max_prediction + input_delay");
            assert_eq!((min, max), (0, 127));
            assert_eq!(actual, u64::try_from(usize::MAX).unwrap_or(u64::MAX));
        },
        other => panic!("expected combined storage range error, got {other:?}"),
    }
}

#[test]
fn every_network_session_start_rejects_zero_desync_interval() {
    let invalid_mode = DesyncDetection::On { interval: 0 };

    let p2p_error = single_local_builder()
        .with_desync_detection_mode(invalid_mode)
        .start_p2p_session(DummySocket)
        .unwrap_err();
    assert!(matches!(
        p2p_error,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "desync_detection.interval",
                min: 1,
                actual: 0,
                ..
            }
        }
    ));

    let spectator = SessionBuilder::<TestConfig>::new()
        .with_desync_detection_mode(invalid_mode)
        .start_spectator_session(test_addr(7_502), DummySocket);
    assert!(spectator.is_err());

    let multi_spectator = SessionBuilder::<TestConfig>::new()
        .with_desync_detection_mode(invalid_mode)
        .start_spectator_session_multi(&[test_addr(7_503)], DummySocket);
    assert!(multi_spectator.is_err());
}

#[test]
fn start_spectator_session_preserves_configuration_error() {
    let result = SessionBuilder::<TestConfig>::new()
        .with_desync_detection_mode(DesyncDetection::On { interval: 0 })
        .start_spectator_session(test_addr(7_505), DummySocket);

    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "desync_detection.interval",
                min: 1,
                actual: 0,
                ..
            }
        })
    ));
}

#[test]
fn start_spectator_session_multi_preserves_configuration_error() {
    let result = SessionBuilder::<TestConfig>::new()
        .with_desync_detection_mode(DesyncDetection::On { interval: 0 })
        .start_spectator_session_multi(&[test_addr(7_506)], DummySocket);

    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "desync_detection.interval",
                min: 1,
                actual: 0,
                ..
            }
        })
    ));
}

#[test]
fn start_spectator_session_preserves_zero_width_input_error() {
    let result = SessionBuilder::<ZeroWidthInputConfig>::new()
        .start_spectator_session(test_addr(7_507), DummySocket);

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured {
            kind: crate::SerializationErrorKind::InputSerializedSizeZero
        })
    ));
}

#[test]
fn start_spectator_session_multi_rejects_empty_hosts_before_configuration() {
    let result = SessionBuilder::<TestConfig>::new()
        .with_spectator_config(SpectatorConfig {
            buffer_size: 0,
            ..SpectatorConfig::default()
        })
        .start_spectator_session_multi(&[], DummySocket);

    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::NoSpectatorHosts
        })
    ));
}

#[test]
fn start_spectator_session_multi_rejects_duplicate_hosts_before_endpoint_creation() {
    let cases = [
        (vec![test_addr(7_510), test_addr(7_510)], (0usize, 1usize)),
        (
            vec![test_addr(7_511), test_addr(7_512), test_addr(7_511)],
            (0, 2),
        ),
        (
            vec![test_addr(7_513), test_addr(7_514), test_addr(7_514)],
            (1, 2),
        ),
        (
            vec![
                test_addr(7_520),
                test_addr(7_519),
                test_addr(7_520),
                test_addr(7_519),
            ],
            (0, 2),
        ),
    ];

    for (host_addrs, (expected_first, expected_duplicate)) in cases {
        let clock_calls = Arc::new(AtomicUsize::new(0));
        let clock_calls_for_config = Arc::clone(&clock_calls);
        let result = SessionBuilder::<TestConfig>::new()
            .with_protocol_config(ProtocolConfig {
                clock: Some(Arc::new(move || {
                    clock_calls_for_config.fetch_add(1, Ordering::SeqCst);
                    web_time::Instant::now()
                })),
                ..ProtocolConfig::default()
            })
            .start_spectator_session_multi(&host_addrs, DummySocket);

        assert!(matches!(
            result,
            Err(FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::DuplicateSpectatorHost {
                    first_index,
                    duplicate_index,
                }
            }) if first_index == expected_first && duplicate_index == expected_duplicate
        ));
        assert_eq!(
            clock_calls.load(Ordering::SeqCst),
            0,
            "duplicate validation must precede endpoint construction"
        );
    }
}

#[cfg(feature = "hot-join")]
#[test]
fn hot_join_session_start_rejects_zero_desync_interval_without_remote_endpoints() {
    let error = single_local_builder()
        .with_desync_detection_mode(DesyncDetection::On { interval: 0 })
        .start_hot_join_session(DummySocket, test_addr(7_504))
        .unwrap_err();

    assert!(matches!(
        error,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "desync_detection.interval",
                min: 1,
                actual: 0,
                ..
            }
        }
    ));
}

#[test]
fn start_p2p_session_reports_event_queue_allocation_failure() {
    let err = single_local_builder()
        .with_event_queue_size(usize::MAX)
        .expect("configuration accepts platform-sized caps")
        .start_p2p_session(DummySocket)
        .unwrap_err();

    assert_allocation_failed(err, "p2p.event_queue");
}

#[test]
fn start_p2p_session_reports_time_sync_allocation_failure() {
    let err = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_time_sync_config(TimeSyncConfig {
            window_size: usize::MAX,
        })
        .add_local_player(PlayerHandle::new(0))
        .unwrap()
        .add_remote_player(PlayerHandle::new(1), test_addr(7_000))
        .unwrap()
        .start_p2p_session(DummySocket)
        .unwrap_err();

    assert_allocation_failed(err, "time_sync.local");
}

#[test]
fn start_p2p_session_reports_input_queue_allocation_failure() {
    let err = single_local_builder()
        .with_input_queue_config(InputQueueConfig {
            queue_length: usize::MAX,
        })
        .start_p2p_session(DummySocket)
        .unwrap_err();

    assert_allocation_failed(err, "input_queue.inputs");
}

#[test]
fn start_spectator_session_reports_buffer_reservation_failure() {
    let result = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(SpectatorConfig {
            buffer_size: usize::MAX,
            stream_delay: 0,
            ..SpectatorConfig::default()
        })
        .start_spectator_session(test_addr(7_516), DummySocket);

    let Err(error) = result else {
        panic!("oversized spectator buffer unexpectedly succeeded");
    };
    assert_allocation_failed(error, "spectator.inputs");
}

#[test]
fn start_spectator_session_reports_event_queue_reservation_failure() {
    let result = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_event_queue_size(usize::MAX)
        .unwrap()
        .start_spectator_session(test_addr(7_517), DummySocket);

    let Err(error) = result else {
        panic!("oversized spectator event queue unexpectedly succeeded");
    };
    assert_allocation_failed(error, "spectator.event_queue");
}

#[test]
fn replay_builders_report_event_queue_allocation_failure() {
    use crate::replay::{Replay, ReplayMetadata};

    for validate_checksums in [false, true] {
        let replay = Replay::<TestInput> {
            num_players: 1,
            frames: vec![vec![TestInput { inp: 0 }]],
            checksums: vec![Some(1)],
            metadata: ReplayMetadata {
                library_version: "test".to_string(),
                num_players: 1,
                total_frames: 1,
                skipped_frames: 0,
            },
        };
        let builder = SessionBuilder::<TestConfig>::new()
            .with_event_queue_size(usize::MAX)
            .unwrap();
        let err = if validate_checksums {
            builder.start_replay_session_with_validation(replay)
        } else {
            builder.start_replay_session(replay)
        }
        .unwrap_err();

        assert_allocation_failed(err, "replay.event_queue");
    }
}

#[test]
fn test_add_local_player_behaves_like_add_player_local() {
    // Arrange
    let builder_convenience = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .add_local_player(PlayerHandle::new(0))
        .expect("add_local_player should succeed");

    let builder_explicit = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .add_player(PlayerType::Local, PlayerHandle::new(0))
        .expect("add_player should succeed");

    // Assert - both builders should have the same player configuration
    assert_eq!(
        builder_convenience.local_players,
        builder_explicit.local_players
    );
    assert_eq!(
        builder_convenience.player_reg.handles.len(),
        builder_explicit.player_reg.handles.len()
    );
    assert!(builder_convenience
        .player_reg
        .handles
        .contains_key(&PlayerHandle::new(0)));
}

#[test]
fn test_add_remote_player_behaves_like_add_player_remote() {
    // Arrange
    let addr = test_addr(7000);

    let builder_convenience = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .add_remote_player(PlayerHandle::new(0), addr)
        .expect("add_remote_player should succeed");

    let builder_explicit = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .add_player(PlayerType::Remote(addr), PlayerHandle::new(0))
        .expect("add_player should succeed");

    // Assert - both builders should have the same player configuration
    assert_eq!(
        builder_convenience.player_reg.handles.len(),
        builder_explicit.player_reg.handles.len()
    );
    assert!(builder_convenience
        .player_reg
        .handles
        .contains_key(&PlayerHandle::new(0)));
}

#[test]
fn test_add_local_player_propagates_handle_in_use_error() {
    // Arrange - add a player at handle 0
    let builder = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .add_local_player(PlayerHandle::new(0))
        .expect("First add should succeed");

    // Act - try to add another player at the same handle
    let result = builder.add_local_player(PlayerHandle::new(0));

    // Assert - should return an error
    assert!(result.is_err());
}

#[test]
fn test_add_local_player_propagates_invalid_handle_error() {
    // Arrange - create a builder with 2 players
    let builder = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap();

    // Act - try to add a player at an invalid handle (out of range)
    let result = builder.add_local_player(PlayerHandle::new(5));

    // Assert - should return an error
    assert!(result.is_err());
}

#[test]
fn test_add_remote_player_propagates_handle_in_use_error() {
    // Arrange - add a player at handle 0
    let addr = test_addr(7000);
    let builder = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .add_remote_player(PlayerHandle::new(0), addr)
        .expect("First add should succeed");

    // Act - try to add another player at the same handle
    let result = builder.add_remote_player(PlayerHandle::new(0), addr);

    // Assert - should return an error
    assert!(result.is_err());
}

#[test]
fn test_add_remote_player_propagates_invalid_handle_error() {
    // Arrange - create a builder with 2 players
    let addr = test_addr(7000);
    let builder = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap();

    // Act - try to add a player at an invalid handle (out of range)
    let result = builder.add_remote_player(PlayerHandle::new(5), addr);

    // Assert - should return an error
    assert!(result.is_err());
}

/// #1203: every registered handle must still fit the new player count, whichever way it moves.
#[test]
fn with_num_players_rejects_a_count_that_a_registered_handle_does_not_fit() {
    let kind = |count, player, handle, then| {
        let result = SessionBuilder::<TestConfig>::new()
            .with_num_players(count)
            .unwrap()
            .add_player(player, PlayerHandle::new(handle))
            .unwrap()
            .with_num_players(then);
        match result {
            Err(FortressError::InvalidRequestStructured { kind }) => Some(kind),
            Err(other) => panic!("unexpected error: {other:?}"),
            Ok(builder) => {
                assert_eq!(builder.num_players, then);
                None
            },
        }
    };
    let remote = PlayerType::Remote(test_addr(7_000));
    let spectator = PlayerType::Spectator(test_addr(7_001));

    assert_eq!(
        kind(2, spectator, 2, 3),
        Some(InvalidRequestKind::InvalidSpectatorHandle {
            handle: PlayerHandle::new(2),
            num_players: 3,
        })
    );
    assert_eq!(
        kind(4, remote, 2, 2),
        Some(InvalidRequestKind::InvalidRemotePlayerHandle {
            handle: PlayerHandle::new(2),
            num_players: 2,
        })
    );
    assert_eq!(
        kind(4, PlayerType::Local, 3, 2),
        Some(InvalidRequestKind::InvalidLocalPlayerHandle {
            handle: PlayerHandle::new(3),
            num_players: 2,
        })
    );

    assert_eq!(kind(2, spectator, 3, 3), None);
    assert_eq!(kind(4, spectator, 4, 2), None);
    assert_eq!(kind(4, remote, 1, 2), None);
    assert_eq!(kind(2, PlayerType::Local, 1, 4), None);
}

/// #1203: no session could ever serve this joiner.
#[cfg(feature = "hot-join")]
#[test]
fn start_hot_join_session_rejects_a_host_that_is_not_a_remote_player() {
    let start = |host_port| {
        SessionBuilder::<TestConfig>::new()
            .add_local_player(PlayerHandle::new(0))
            .unwrap()
            .add_remote_player(PlayerHandle::new(1), test_addr(7_001))
            .unwrap()
            .add_player(
                PlayerType::Spectator(test_addr(7_002)),
                PlayerHandle::new(2),
            )
            .unwrap()
            .start_hot_join_session(DummySocket, test_addr(host_port))
    };
    // A spectator's address is no more use than an unknown one.
    for port in [7_002, 7_003] {
        let error = start(port).expect_err("this address serves no snapshot");
        assert!(
            matches!(
                error,
                FortressError::InvalidRequestStructured {
                    kind: InvalidRequestKind::NotSupported { operation }
                } if operation.contains("host_addr")
            ),
            "port {port}: {error:?}"
        );
    }
    assert!(start(7_001).is_ok());
}

#[test]
fn test_add_local_player_and_add_remote_player_can_be_combined() {
    // Arrange & Act - add local player then remote player
    let addr = test_addr(7000);
    let builder = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .add_local_player(PlayerHandle::new(0))
        .expect("add_local_player should succeed")
        .add_remote_player(PlayerHandle::new(1), addr)
        .expect("add_remote_player should succeed");

    // Assert
    assert_eq!(builder.local_players, 1);
    assert_eq!(builder.player_reg.handles.len(), 2);
    assert!(builder
        .player_reg
        .handles
        .contains_key(&PlayerHandle::new(0)));
    assert!(builder
        .player_reg
        .handles
        .contains_key(&PlayerHandle::new(1)));
}

// ========================================================================
// Session Preset Tests
// ========================================================================

#[test]
fn with_lan_defaults_returns_valid_builder() {
    // Arrange & Act: Create builder with LAN preset
    let builder = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_lan_defaults();

    // Assert: Builder is in a valid state and can accept players
    let result = builder.add_local_player(PlayerHandle::new(0));
    assert!(result.is_ok());
}

#[test]
fn with_internet_defaults_returns_valid_builder() {
    // Arrange & Act: Create builder with internet preset
    let builder = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_internet_defaults()
        .expect("with_internet_defaults should succeed");

    // Assert: Builder is in a valid state and can accept players
    let result = builder.add_local_player(PlayerHandle::new(0));
    assert!(result.is_ok());
}

#[test]
fn with_high_latency_defaults_returns_valid_builder() {
    // Arrange & Act: Create builder with high-latency preset
    let builder = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_high_latency_defaults()
        .expect("with_high_latency_defaults should succeed");

    // Assert: Builder is in a valid state and can accept players
    let result = builder.add_local_player(PlayerHandle::new(0));
    assert!(result.is_ok());
}

#[test]
fn with_lan_defaults_applies_expected_configs() {
    // Arrange & Act
    let builder = SessionBuilder::<TestConfig>::new().with_lan_defaults();

    // Assert: Verify the preset applied the expected configuration
    assert_eq!(builder.sync_config, SyncConfig::lan());
    assert_eq!(builder.protocol_config, ProtocolConfig::competitive());
    assert_eq!(builder.time_sync_config, TimeSyncConfig::lan());
}

#[test]
fn with_internet_defaults_applies_expected_configs() {
    // Arrange & Act
    let builder = SessionBuilder::<TestConfig>::new()
        .with_internet_defaults()
        .expect("with_internet_defaults should succeed");

    // Assert: Verify the preset applied the expected configuration
    assert_eq!(builder.sync_config, SyncConfig::default());
    assert_eq!(builder.protocol_config, ProtocolConfig::default());
    assert_eq!(builder.time_sync_config, TimeSyncConfig::default());
    assert_eq!(builder.input_delay, 2);
}

#[test]
fn with_high_latency_defaults_applies_expected_configs() {
    // Arrange & Act
    let builder = SessionBuilder::<TestConfig>::new()
        .with_high_latency_defaults()
        .expect("with_high_latency_defaults should succeed");

    // Assert: Verify the preset applied the expected configuration
    assert_eq!(builder.sync_config, SyncConfig::mobile());
    assert_eq!(builder.protocol_config, ProtocolConfig::mobile());
    assert_eq!(builder.time_sync_config, TimeSyncConfig::mobile());
    // The handshake compares the queue length, so no preset changes it (#1173).
    assert_eq!(builder.input_queue_config, InputQueueConfig::default());
    assert_eq!(builder.input_delay, 4);
}

#[test]
fn presets_are_chainable_with_other_methods() {
    // Arrange & Act: Chain preset with additional configuration
    let builder = SessionBuilder::<TestConfig>::new()
        .with_num_players(4)
        .unwrap()
        .with_lan_defaults()
        .with_max_prediction_window(6)
        .with_desync_detection_mode(DesyncDetection::Off);

    // Assert: Both preset and subsequent configs applied
    assert_eq!(builder.sync_config, SyncConfig::lan());
    assert_eq!(builder.max_prediction, 6);
    assert_eq!(builder.desync_detection, DesyncDetection::Off);
}

#[test]
fn builder_start_replay_session_with_validation() {
    use crate::replay::{Replay, ReplayMetadata};

    let replay = Replay::<TestInput> {
        num_players: 2,
        frames: vec![
            vec![TestInput { inp: 0 }, TestInput { inp: 1 }],
            vec![TestInput { inp: 2 }, TestInput { inp: 3 }],
        ],
        checksums: vec![Some(0x1234), Some(0x5678)],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 2,
            total_frames: 2,
            skipped_frames: 0,
        },
    };

    let mut session = SessionBuilder::<TestConfig>::new()
        .start_replay_session_with_validation(replay)
        .unwrap();

    assert!(!session.is_complete());

    // Validation mode should emit SaveGameState before AdvanceFrame
    let requests = session.advance_frame().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(matches!(
        &requests[0],
        crate::FortressRequest::SaveGameState { .. }
    ));
    assert!(matches!(
        &requests[1],
        crate::FortressRequest::AdvanceFrame { .. }
    ));
}

// Methods that only tests call. They live here because the package leaves this file out (#1269).

#[cfg(feature = "hot-join")]
impl<T: Config> SessionBuilder<T> {
    /// Starts a P2P session without the hot-join checks of
    /// [`start_p2p_session`](Self::start_p2p_session), so tests can reach the runtime gates.
    pub(crate) fn start_p2p_session_skip_hot_join_build_guards_for_test(
        self,
        socket: impl NonBlockingSocket<T::Address> + 'static,
    ) -> Result<P2PSession<T>, FortressError> {
        self.validate_rollback_config()?;
        self.start_p2p_session_after_mesh_guard(socket)
    }

    /// Starts a hot-joiner without the input-delay and lockstep checks of
    /// [`start_hot_join_session`](Self::start_hot_join_session), for tests. The checks in
    /// [`finish_hot_join_session`](Self::finish_hot_join_session) still apply.
    pub(crate) fn start_hot_join_session_skip_build_guards_for_test(
        self,
        socket: impl NonBlockingSocket<T::Address> + 'static,
        host_addr: T::Address,
    ) -> Result<P2PSession<T>, FortressError> {
        self.validate_rollback_config()?;
        let local_handle = self.player_reg.local_player_handle_required()?;
        self.finish_hot_join_session(socket, host_addr, local_handle)
    }
}
