use super::*;
use crate::telemetry::CollectingObserver;
use std::net::SocketAddr;

/// A minimal test configuration for unit testing.
#[derive(Debug)]
struct TestConfig;

impl Config for TestConfig {
    type Input = u32;
    type State = Vec<u8>;
    type Address = SocketAddr;
}

// ==========================================
// Constructor Tests
// ==========================================

#[test]
fn sync_test_session_new_creates_valid_session() {
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 2, 2, None);

    assert_eq!(session.num_players(), 2);
    assert_eq!(session.max_prediction(), 8);
    assert_eq!(session.check_distance(), 2);
    assert_eq!(session.current_frame(), Frame::new(0));
    assert!(session.violation_observer().is_none());
}

#[test]
fn sync_test_session_with_queue_length_creates_valid_session() {
    let session: SyncTestSession<TestConfig> =
        SyncTestSession::with_queue_length(4, 16, 3, 1, None, 64);

    assert_eq!(session.num_players(), 4);
    assert_eq!(session.max_prediction(), 16);
    assert_eq!(session.check_distance(), 3);
    assert_eq!(session.current_frame(), Frame::new(0));
}

#[test]
fn construction_fails_on_an_impossible_player_count() {
    let session =
        SyncTestSession::<TestConfig>::try_with_queue_length(usize::MAX, 8, 2, 0, None, 64);
    assert!(matches!(
        session.err(),
        Some(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::AllocationFailed { .. }
        })
    ));
}

#[test]
fn sync_test_session_with_violation_observer() {
    let observer = Arc::new(CollectingObserver::new());
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 2, 2, Some(observer));

    assert!(session.violation_observer().is_some());
}

/// session-59: a `report_violation!` emitted during construction (here, a
/// failed per-player frame-delay setup) routes to the per-session observer —
/// `try_with_queue_length` installs a scoped observer for the duration of
/// construction, the same way the runtime entry points do. Before the
/// thread-local scoped-observer wiring this went only to the global
/// `TracingObserver`, so a `CollectingObserver` attached here stayed empty.
///
/// NON-VACUITY: removing the construction-time scope push leaves the observer
/// empty and fails this test.
#[test]
fn sync_test_construction_violation_routes_to_session_observer() {
    let observer = Arc::new(CollectingObserver::new());
    // queue_length 8 => max_frame_delay 7; an input_delay of 100 exceeds it,
    // so the per-player set_frame_delay fails during construction and reports
    // a violation (logged, non-fatal — construction still succeeds).
    let session: SyncTestSession<TestConfig> =
        SyncTestSession::with_queue_length(2, 4, 2, 100, Some(observer.clone()), 8);

    assert!(
        session.violation_observer().is_some(),
        "construction succeeded (the frame-delay failure is non-fatal)"
    );
    assert!(
        !observer.violations().is_empty(),
        "construction-time report_violation! must reach the per-session observer"
    );
}

#[test]
fn sync_test_session_single_player() {
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 2, 0, None);

    assert_eq!(session.num_players(), 1);
}

#[test]
fn sync_test_session_zero_check_distance() {
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 0, 2, None);

    assert_eq!(session.check_distance(), 0);
}

#[test]
fn sync_test_session_zero_input_delay() {
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 2, 0, None);

    // Just ensure construction succeeds
    assert_eq!(session.current_frame(), Frame::new(0));
}

// ==========================================
// add_local_input Tests
// ==========================================

#[test]
fn add_local_input_valid_handle_succeeds() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 0, 0, None);

    session.add_local_input(PlayerHandle::new(0), 42).unwrap();
    session.add_local_input(PlayerHandle::new(1), 100).unwrap();
}

#[test]
fn add_local_input_invalid_handle_fails() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 0, 0, None);

    let result = session.add_local_input(PlayerHandle::new(2), 42);
    assert!(result.is_err());

    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::InvalidLocalPlayerHandle { .. }
        })
    ));
}

#[test]
fn add_local_input_overwrites_previous_input() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 0, 0, None);

    // Add first input
    session
        .add_local_input(PlayerHandle::new(0), 42)
        .expect("should succeed");

    // Overwrite with second input
    session
        .add_local_input(PlayerHandle::new(0), 100)
        .expect("should succeed");

    // Advance frame to verify the latest input is used
    let requests = session.advance_frame().expect("should advance");

    // Find the AdvanceFrame request
    let advance_request = requests
        .iter()
        .find(|r| matches!(r, FortressRequest::AdvanceFrame { .. }));
    assert!(advance_request.is_some());

    if let Some(FortressRequest::AdvanceFrame { inputs }) = advance_request {
        assert_eq!(inputs[0].0, 100); // Second input should be used
    }
}

// ==========================================
// advance_frame Tests
// ==========================================

#[test]
fn advance_frame_requires_all_inputs() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 0, 0, None);

    // Only add input for player 0
    session
        .add_local_input(PlayerHandle::new(0), 42)
        .expect("should succeed");

    let result = session.advance_frame();
    assert!(result.is_err());

    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::MissingLocalInput
        })
    ));

    // A failed advance must retain already staged inputs so callers can
    // supply only the missing player and retry without changing semantics.
    session
        .add_local_input(PlayerHandle::new(1), 100)
        .expect("should add the missing input");
    let requests = session.advance_frame().expect("retry should advance");
    let inputs = requests.iter().find_map(|request| match request {
        FortressRequest::AdvanceFrame { inputs } => Some(inputs),
        _ => None,
    });
    let inputs = inputs.expect("retry should return an advance request");
    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs[0].0, 42);
    assert_eq!(inputs[1].0, 100);
}

#[test]
fn advance_frame_with_all_inputs_succeeds() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 0, 0, None);

    session
        .add_local_input(PlayerHandle::new(0), 42)
        .expect("should succeed");
    session
        .add_local_input(PlayerHandle::new(1), 100)
        .expect("should succeed");

    let requests = session.advance_frame().unwrap();
    // With check_distance 0, we should only get AdvanceFrame
    assert!(requests
        .iter()
        .any(|r| matches!(r, FortressRequest::AdvanceFrame { .. })));
}

#[test]
fn advance_frame_increments_current_frame() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 0, 0, None);

    assert_eq!(session.current_frame(), Frame::new(0));

    session
        .add_local_input(PlayerHandle::new(0), 42)
        .expect("should succeed");
    session.advance_frame().expect("should advance");

    assert_eq!(session.current_frame(), Frame::new(1));
}

#[test]
fn advance_frame_clears_inputs() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 0, 0, None);

    session
        .add_local_input(PlayerHandle::new(0), 42)
        .expect("should succeed");
    session.advance_frame().expect("should advance");

    // Next advance should fail because inputs are cleared
    let result = session.advance_frame();
    assert!(result.is_err());
}

#[test]
fn advance_frame_with_check_distance_produces_save_request() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 2, 0, None);

    session
        .add_local_input(PlayerHandle::new(0), 42)
        .expect("should succeed");

    let requests = session.advance_frame().expect("should advance");

    // With check_distance > 0, we should get a SaveGameState request
    assert!(requests
        .iter()
        .any(|r| matches!(r, FortressRequest::SaveGameState { .. })));
}

#[test]
fn advance_frame_multiple_times() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 0, 0, None);

    for frame in 1..=10 {
        session
            .add_local_input(PlayerHandle::new(0), frame as u32)
            .expect("should succeed");
        session.advance_frame().expect("should advance");
        assert_eq!(session.current_frame(), Frame::new(frame));
    }
}

#[test]
fn advance_frame_no_input_for_any_player() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 0, 0, None);

    // Don't add any inputs
    let result = session.advance_frame();
    assert!(result.is_err());

    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::MissingLocalInput
        })
    ));
}

// ==========================================
// Getter Tests
// ==========================================

#[test]
fn current_frame_starts_at_zero() {
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 2, 2, None);
    assert_eq!(session.current_frame(), Frame::new(0));
}

#[test]
fn num_players_returns_correct_value() {
    for num_players in 1..=4 {
        let session: SyncTestSession<TestConfig> = SyncTestSession::new(num_players, 8, 2, 2, None);
        assert_eq!(session.num_players(), num_players);
    }
}

#[test]
fn max_prediction_returns_correct_value() {
    for max_prediction in [4, 8, 16, 32] {
        let session: SyncTestSession<TestConfig> =
            SyncTestSession::new(2, max_prediction, 2, 2, None);
        assert_eq!(session.max_prediction(), max_prediction);
    }
}

#[test]
fn check_distance_returns_correct_value() {
    for check_distance in 0..=10 {
        let session: SyncTestSession<TestConfig> =
            SyncTestSession::new(2, 8, check_distance, 2, None);
        assert_eq!(session.check_distance(), check_distance);
    }
}

#[test]
fn violation_observer_none_when_not_set() {
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 2, 2, None);
    assert!(session.violation_observer().is_none());
}

#[test]
fn violation_observer_some_when_set() {
    let observer = Arc::new(CollectingObserver::new());
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 2, 2, Some(observer));

    let stored_observer = session.violation_observer();
    assert!(stored_observer.is_some());
}

// ==========================================
// Edge Case Tests
// ==========================================

#[test]
fn many_players_construction() {
    // Test with a larger number of players
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(8, 16, 4, 2, None);

    assert_eq!(session.num_players(), 8);
    assert_eq!(session.max_prediction(), 16);
}

#[test]
fn large_check_distance() {
    // Test with a check distance larger than typical
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 64, 32, 2, None);

    assert_eq!(session.check_distance(), 32);
    assert_eq!(session.max_prediction(), 64);
}

#[test]
fn small_queue_length() {
    let session: SyncTestSession<TestConfig> =
        SyncTestSession::with_queue_length(2, 8, 2, 2, None, 16);

    assert_eq!(session.num_players(), 2);
}

// ==========================================
// Checksum Validation Tests
// ==========================================

/// Helper to run a sync test session for a specified number of frames
/// while simulating game state saves with consistent checksums.
fn run_session_with_checksums(
    session: &mut SyncTestSession<TestConfig>,
    num_frames: usize,
    checksum_fn: impl Fn(Frame) -> Option<u128>,
) {
    let mut game_state: Vec<u8> = Vec::new();

    for frame_num in 0..num_frames {
        // Add inputs for all players
        for player_id in 0..session.num_players() {
            session
                .add_local_input(PlayerHandle::new(player_id), frame_num as u32)
                .expect("should succeed");
        }

        // Advance the frame and handle requests
        let requests = session.advance_frame().expect("should advance");

        for request in requests {
            match request {
                FortressRequest::SaveGameState { cell, frame } => {
                    let checksum = checksum_fn(frame);
                    cell.save(frame, Some(game_state.clone()), checksum);
                },
                FortressRequest::LoadGameState { cell, .. } => {
                    if let Some(loaded) = cell.load() {
                        game_state = loaded;
                    }
                },
                FortressRequest::AdvanceFrame { .. } => {
                    // Simulate game advancement - append frame number to state
                    game_state.push(frame_num as u8);
                },
            }
        }
    }
}

#[test]
fn sync_test_with_consistent_checksums_succeeds() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 3, 0, None);

    // Use consistent checksums - should succeed
    run_session_with_checksums(&mut session, 20, |frame| Some(frame.as_i32() as u128));

    // Should have advanced to frame 20
    assert_eq!(session.current_frame(), Frame::new(20));
}

#[test]
fn sync_test_with_no_checksums_succeeds() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 3, 0, None);

    // Use no checksums (None) - should still succeed since None == None
    run_session_with_checksums(&mut session, 15, |_| None);

    assert_eq!(session.current_frame(), Frame::new(15));
}

#[test]
fn sync_test_detects_mismatched_checksum() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 2, 0, None);

    let mut game_state: Vec<u8> = Vec::new();
    let mut call_count = 0;

    // Simulate frames until we detect a mismatch
    let mut detected_mismatch = false;
    for frame_num in 0..20 {
        session
            .add_local_input(PlayerHandle::new(0), frame_num as u32)
            .expect("should succeed");

        match session.advance_frame() {
            Ok(requests) => {
                for request in requests {
                    match request {
                        FortressRequest::SaveGameState { cell, frame } => {
                            call_count += 1;
                            // Return different checksum after many saves to trigger mismatch
                            // The check_distance is 2, so checksums are compared after 2 frames
                            let checksum = if call_count > 5 {
                                // Different checksum for resimulated states
                                Some(9999)
                            } else {
                                Some(frame.as_i32() as u128)
                            };
                            cell.save(frame, Some(game_state.clone()), checksum);
                        },
                        FortressRequest::LoadGameState { cell, .. } => {
                            if let Some(loaded) = cell.load() {
                                game_state = loaded;
                            }
                        },
                        FortressRequest::AdvanceFrame { .. } => {
                            game_state.push(frame_num as u8);
                        },
                    }
                }
            },
            Err(FortressError::MismatchedChecksum { .. }) => {
                detected_mismatch = true;
                break;
            },
            Err(e) => panic!("Unexpected error: {:?}", e),
        }
    }

    // With different checksums during resimulation, we should detect a mismatch
    assert!(
        detected_mismatch,
        "Should have detected mismatched checksums"
    );
}

/// A checksum divergence must be reported with only in-window frames, and
/// the two-pass probe/collect path must produce the same payload as a
/// single-pass collect would (guards the hot-path rewrite).
#[test]
fn sync_test_mismatch_error_reports_every_divergent_window_frame() {
    let check_distance: i32 = 4;
    let mut session: SyncTestSession<TestConfig> =
        SyncTestSession::new(1, 8, check_distance as usize, 0, None);

    let mut game_state: Vec<u8> = Vec::new();
    // Save-order-dependent checksums: once corruption begins, every
    // resimulated (re-saved) frame disagrees with its originally recorded
    // history value, exactly like a nondeterministic game callback.
    let mut save_count = 0_u32;
    let mut detected: Option<Vec<Frame>> = None;
    'outer: for frame_num in 0..30_i32 {
        session
            .add_local_input(PlayerHandle::new(0), frame_num as u32)
            .expect("should succeed");

        // Build the expected error payload independently from
        // `checksums_consistent`, before `advance_frame` can record any
        // previously unseen checksums. Missing history/state is consistent;
        // only an existing unequal pair belongs in the payload.
        let current = session.current_frame().as_i32();
        let expected_mismatches: Vec<_> = if current > check_distance {
            (current - check_distance..=current)
                .map(Frame::new)
                .filter(|&frame| {
                    session
                        .sync_layer
                        .saved_state_by_frame(frame)
                        .and_then(|cell| {
                            session
                                .checksum_history
                                .get(&cell.frame())
                                .map(|&recorded| recorded != cell.checksum())
                        })
                        .unwrap_or(false)
                })
                .collect()
        } else {
            Vec::new()
        };

        match session.advance_frame() {
            Ok(requests) => {
                for request in requests {
                    match request {
                        FortressRequest::SaveGameState { cell, frame } => {
                            save_count += 1;
                            let checksum = if save_count > 8 {
                                u128::from(save_count) * 1_000
                            } else {
                                u128::try_from(frame.as_i32().max(0))
                                    .expect("nonnegative frame fits u128")
                            };
                            cell.save(frame, Some(game_state.clone()), Some(checksum));
                        },
                        FortressRequest::LoadGameState { cell, .. } => {
                            if let Some(loaded) = cell.load() {
                                game_state = loaded;
                            }
                        },
                        FortressRequest::AdvanceFrame { .. } => {
                            game_state.push(frame_num as u8);
                        },
                    }
                }
            },
            Err(FortressError::MismatchedChecksum {
                mismatched_frames, ..
            }) => {
                assert!(
                    expected_mismatches.len() > 1,
                    "fixture must exercise a multi-frame mismatch"
                );
                assert_eq!(mismatched_frames, expected_mismatches);
                detected = Some(mismatched_frames);
                break 'outer;
            },
            Err(e) => panic!("Unexpected error: {:?}", e),
        }
    }

    let mismatched_frames = detected.expect("divergent checksums must be detected");
    let current = session.current_frame().as_i32();
    for frame in &mismatched_frames {
        let f = frame.as_i32();
        assert!(
            (current - check_distance..=current).contains(&f),
            "reported frame {f} outside checked window [{}, {}]",
            current - check_distance,
            current
        );
    }
}

#[test]
fn sync_test_zero_check_distance_skips_rollback() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 0, 0, None);

    // With check_distance 0, no SaveGameState or LoadGameState should be issued
    session
        .add_local_input(PlayerHandle::new(0), 42)
        .expect("should succeed");

    let requests = session.advance_frame().expect("should advance");

    // Only AdvanceFrame, no SaveGameState
    assert!(!requests
        .iter()
        .any(|r| matches!(r, FortressRequest::SaveGameState { .. })));
    assert!(!requests
        .iter()
        .any(|r| matches!(r, FortressRequest::LoadGameState { .. })));
    assert!(requests
        .iter()
        .any(|r| matches!(r, FortressRequest::AdvanceFrame { .. })));
}

#[test]
fn sync_test_rollback_happens_after_check_distance_frames() {
    let check_distance = 3;
    let mut session: SyncTestSession<TestConfig> =
        SyncTestSession::new(1, 8, check_distance, 0, None);

    let mut game_state: Vec<u8> = Vec::new();
    let mut saw_load_request = false;

    // Run enough frames to trigger rollback (> check_distance)
    for frame_num in 0..=(check_distance + 2) {
        session
            .add_local_input(PlayerHandle::new(0), frame_num as u32)
            .expect("should succeed");

        let requests = session.advance_frame().expect("should advance");

        for request in requests {
            match request {
                FortressRequest::SaveGameState { cell, frame } => {
                    cell.save(
                        frame,
                        Some(game_state.clone()),
                        Some(frame.as_i32() as u128),
                    );
                },
                FortressRequest::LoadGameState { cell, .. } => {
                    saw_load_request = true;
                    if let Some(loaded) = cell.load() {
                        game_state = loaded;
                    }
                },
                FortressRequest::AdvanceFrame { .. } => {
                    game_state.push(frame_num as u8);
                },
            }
        }
    }

    // After passing check_distance, we should see load requests from rollback simulation
    assert!(
        saw_load_request,
        "Should have seen LoadGameState after passing check_distance"
    );
}

#[test]
fn sync_test_many_players_with_checksums() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(4, 8, 2, 0, None);

    // Should work with multiple players
    run_session_with_checksums(&mut session, 10, |frame| Some(frame.as_i32() as u128));

    assert_eq!(session.current_frame(), Frame::new(10));
    assert_eq!(session.num_players(), 4);
}

#[test]
fn sync_test_large_check_distance() {
    let check_distance = 10;
    let mut session: SyncTestSession<TestConfig> =
        SyncTestSession::new(1, 32, check_distance, 0, None);

    run_session_with_checksums(&mut session, 30, |frame| Some(frame.as_i32() as u128));

    assert_eq!(session.current_frame(), Frame::new(30));
    assert_eq!(session.check_distance(), check_distance);
}

// ==========================================
// Request Order Tests
// ==========================================

#[test]
fn requests_contain_advance_frame_with_inputs() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 0, 0, None);

    // Add in reverse handle order; the emitted input vector must remain
    // player-index ordered.
    session
        .add_local_input(PlayerHandle::new(1), 222)
        .expect("should succeed");
    session
        .add_local_input(PlayerHandle::new(0), 111)
        .expect("should succeed");

    let requests = session.advance_frame().expect("should advance");

    let advance_request = requests
        .iter()
        .find(|r| matches!(r, FortressRequest::AdvanceFrame { .. }));
    assert!(
        advance_request.is_some(),
        "Should have AdvanceFrame request"
    );

    if let Some(FortressRequest::AdvanceFrame { inputs }) = advance_request {
        assert_eq!(inputs.len(), 2);
        assert_eq!(inputs[0].0, 111);
        assert_eq!(inputs[1].0, 222);
    }
}

#[test]
fn requests_order_save_before_advance() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 2, 0, None);

    session
        .add_local_input(PlayerHandle::new(0), 42)
        .expect("should succeed");

    let requests = session.advance_frame().expect("should advance");

    // Find positions of SaveGameState and AdvanceFrame
    let save_pos = requests
        .iter()
        .position(|r| matches!(r, FortressRequest::SaveGameState { .. }));
    let advance_pos = requests
        .iter()
        .position(|r| matches!(r, FortressRequest::AdvanceFrame { .. }));

    // SaveGameState should come before AdvanceFrame (but after any LoadGameState from rollback)
    assert!(
        save_pos.is_some(),
        "Should have SaveGameState with check_distance > 0"
    );
    assert!(advance_pos.is_some(), "Should have AdvanceFrame");

    // The last AdvanceFrame should be after the last SaveGameState
    // (The save is for the current frame, advance uses those inputs)
    assert!(
        save_pos < advance_pos,
        "SaveGameState should come before the final AdvanceFrame"
    );
}

// ==========================================
// SessionBuilder Integration Tests
// ==========================================

#[test]
fn sync_test_via_session_builder() {
    use crate::SessionBuilder;

    let session: SyncTestSession<TestConfig> = SessionBuilder::new()
        .with_num_players(2)
        .unwrap()
        .with_max_prediction_window(8)
        .with_check_distance(3)
        .start_synctest_session()
        .expect("should create session");

    assert_eq!(session.num_players(), 2);
    assert_eq!(session.max_prediction(), 8);
    assert_eq!(session.check_distance(), 3);
}

#[test]
fn sync_test_builder_with_input_delay() {
    use crate::SessionBuilder;

    let session: SyncTestSession<TestConfig> = SessionBuilder::new()
        .with_num_players(2)
        .unwrap()
        .with_input_delay(3)
        .unwrap()
        .with_check_distance(2)
        .start_synctest_session()
        .expect("should create session");

    assert_eq!(session.num_players(), 2);
}

#[test]
fn sync_test_builder_with_observer() {
    use crate::SessionBuilder;

    let observer = Arc::new(CollectingObserver::new());
    let session: SyncTestSession<TestConfig> = SessionBuilder::new()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer)
        .start_synctest_session()
        .expect("should create session");

    assert!(session.violation_observer().is_some());
}

// ==========================================
// Checksum History Retention Tests
// ==========================================

#[test]
fn checksum_history_is_pruned_over_time() {
    // This test verifies that old checksums are removed from history
    // to prevent unbounded memory growth
    let check_distance = 2;
    let mut session: SyncTestSession<TestConfig> =
        SyncTestSession::new(1, 8, check_distance, 0, None);

    let mut game_state: Vec<u8> = Vec::new();

    // Run for many frames
    for frame_num in 0..50 {
        session
            .add_local_input(PlayerHandle::new(0), frame_num as u32)
            .expect("should succeed");

        let requests = session.advance_frame().expect("should advance");

        for request in requests {
            match request {
                FortressRequest::SaveGameState { cell, frame } => {
                    cell.save(
                        frame,
                        Some(game_state.clone()),
                        Some(frame.as_i32() as u128),
                    );
                },
                FortressRequest::LoadGameState { cell, .. } => {
                    if let Some(loaded) = cell.load() {
                        game_state = loaded;
                    }
                },
                FortressRequest::AdvanceFrame { .. } => {
                    game_state.push(frame_num as u8);
                },
            }
        }
    }

    // The session should complete successfully even with many frames
    // because old checksums are pruned
    assert_eq!(session.current_frame(), Frame::new(50));
    // Pruning happens before the final advance, so its bound is based on
    // the frame immediately preceding `current_frame()`.
    let oldest_allowed = session.current_frame() - check_distance as i32 - 1;
    assert!(
        session
            .checksum_history
            .keys()
            .all(|&frame| frame >= oldest_allowed),
        "checksum history retained a frame older than {oldest_allowed}"
    );
    assert!(
        session.checksum_history.len() <= check_distance + 1,
        "checksum history exceeded the inclusive rollback window"
    );
}

// ==========================================
// Input Status Tests
// ==========================================

#[test]
fn advance_frame_returns_confirmed_input_status() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 0, 0, None);

    session
        .add_local_input(PlayerHandle::new(0), 42)
        .expect("should succeed");

    let requests = session.advance_frame().expect("should advance");

    if let Some(FortressRequest::AdvanceFrame { inputs }) = requests
        .iter()
        .find(|r| matches!(r, FortressRequest::AdvanceFrame { .. }))
    {
        // In sync test, all inputs should be confirmed
        assert_eq!(inputs[0].1, crate::InputStatus::Confirmed);
    } else {
        panic!("Should have AdvanceFrame request");
    }
}

// ==========================================
// local_player_handles Tests
// ==========================================

#[test]
fn local_player_handles_returns_all_players() {
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(3, 8, 2, 0, None);

    let handles = session.local_player_handles();
    assert_eq!(handles.len(), 3);
    assert_eq!(handles[0], PlayerHandle::new(0));
    assert_eq!(handles[1], PlayerHandle::new(1));
    assert_eq!(handles[2], PlayerHandle::new(2));
}

#[test]
fn local_player_handles_single_player() {
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 2, 0, None);

    let handles = session.local_player_handles();
    assert_eq!(handles.len(), 1);
    assert_eq!(handles[0], PlayerHandle::new(0));
}

// ==========================================
// local_player_handle Tests
// ==========================================

#[test]
fn local_player_handle_returns_the_first_player() {
    for (num_players, expected) in [
        (0, None),
        (1, Some(PlayerHandle::new(0))),
        (2, Some(PlayerHandle::new(0))),
    ] {
        let session: SyncTestSession<TestConfig> =
            SyncTestSession::with_queue_length(num_players, 8, 0, 0, None, 16);
        assert_eq!(
            session.local_player_handle(),
            expected,
            "{num_players} players"
        );
    }
}

// ==========================================
// local_player_handle_required Tests
// ==========================================

#[test]
fn local_player_handle_required_with_one_player_succeeds() {
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 2, 0, None);

    let handle = session.local_player_handle_required();
    assert!(handle.is_ok());
    assert_eq!(handle.unwrap(), PlayerHandle::new(0));
}

#[test]
fn local_player_handle_required_with_zero_players_returns_error() {
    // Create a session with 0 players (unusual but possible for edge case testing)
    let session: SyncTestSession<TestConfig> = SyncTestSession::with_queue_length(
        0, // num_players
        8, // max_prediction
        0, // check_distance
        0, // input_delay
        None, 16, // queue_length
    );

    let result = session.local_player_handle_required();
    assert!(result.is_err());

    let err = result.unwrap_err();
    match err {
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::NoLocalPlayers,
        } => (), // Expected
        _ => panic!("Expected NoLocalPlayers error, got: {:?}", err),
    }
}

#[test]
fn local_player_handle_required_with_multiple_players_returns_error() {
    let session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 2, 0, None);

    let result = session.local_player_handle_required();
    assert!(result.is_err());

    let err = result.unwrap_err();
    match err {
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::MultipleLocalPlayers { count },
        } => {
            assert_eq!(count, 2);
        },
        _ => panic!("Expected MultipleLocalPlayers error, got: {:?}", err),
    }
}

// ==========================================
// events() Tests
// ==========================================

#[test]
fn events_returns_empty_drain_on_new_session() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 2, 0, None);
    assert!(session.events().next().is_none());
}

#[test]
fn events_returns_empty_after_advance_frame() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(1, 8, 0, 0, None);
    session
        .add_local_input(PlayerHandle::new(0), 42)
        .expect("should succeed");
    session.advance_frame().expect("should advance");

    assert!(session.events().next().is_none());
}

#[test]
fn events_drain_is_zero_len() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 2, 0, None);
    let drain = session.events();
    assert_eq!(drain.len(), 0);
}

#[test]
fn events_can_be_called_multiple_times() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 2, 0, None);

    // Calling events multiple times should always return empty
    assert!(session.events().next().is_none());
    assert!(session.events().next().is_none());
    assert!(session.events().next().is_none());
}

/// #918: a rollback whose replay fails must leave the session where it
/// started. `adjust_gamestate` loads the target and resets predictions
/// before the replay can fail; without a checkpoint the session was left
/// at the rollback target while the application, which never receives
/// the requests, stayed at the start frame. This fails on the first replay
/// step; a failure part-way through is covered at the `SyncLayer` level by
/// `rollback_checkpoint_restores_a_partial_replay`.
#[test]
fn failed_rollback_replay_restores_frame_cursors() {
    let mut session: SyncTestSession<TestConfig> = SyncTestSession::new(2, 8, 2, 0, None);
    run_session_with_checksums(&mut session, 6, |frame| Some(frame.as_i32() as u128));
    assert_eq!(session.current_frame(), Frame::new(6));
    let last_saved_before = session.sync_layer.last_saved_frame();

    // Drop a queue so the replay cannot assemble inputs.
    session.sync_layer.truncate_input_queues_for_test(1);
    let queues_before = format!("{:?}", session.sync_layer.input_queues_for_test());
    for player in 0..2 {
        session
            .add_local_input(PlayerHandle::new(player), 6)
            .expect("valid handle");
    }

    let result = session.advance_frame();

    assert!(
        matches!(
            result,
            Err(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::SynchronizedInputsFailed { frame }
            }) if frame == Frame::new(4)
        ),
        "the replay must fail at the rollback target, got {result:?}"
    );
    assert_eq!(
        session.current_frame(),
        Frame::new(6),
        "a failed replay must leave the session at the frame it started from"
    );
    assert_eq!(session.sync_layer.last_saved_frame(), last_saved_before);
    assert_eq!(
        format!("{:?}", session.sync_layer.input_queues_for_test()),
        queues_before,
        "a failed replay must restore every queue's prediction state"
    );
}

/// #933: the frame's inputs are queued and its save is pushed before the
/// final input assembly. When that assembly fails, the `Err` drops the
/// save and the frame does not advance, so the session must restore
/// `last_saved_frame` and keep the staged inputs: a retry then simulates
/// the inputs already queued for the frame, as a P2P retry does.
#[test]
fn failed_tail_input_assembly_keeps_the_frame_retryable() {
    const CHECK_DISTANCE: usize = 2;
    let mut session: SyncTestSession<TestConfig> =
        SyncTestSession::new(2, 8, CHECK_DISTANCE, 0, None);
    run_session_with_checksums(&mut session, 6, |frame| Some(frame.as_i32() as u128));
    let last_saved_before = session.sync_layer.last_saved_frame();

    // The rollback's replay succeeds; the frame's own assembly fails.
    session
        .sync_layer
        .fail_synchronized_inputs_after_for_test(CHECK_DISTANCE);
    for player in 0..2 {
        session
            .add_local_input(PlayerHandle::new(player), 6)
            .expect("valid handle");
    }
    let result = session.advance_frame();
    assert!(
        matches!(
            result,
            Err(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::SynchronizedInputsFailed { frame }
            }) if frame == Frame::new(6)
        ),
        "{result:?}"
    );
    assert_eq!(session.current_frame(), Frame::new(6));
    assert_eq!(
        session.sync_layer.last_saved_frame(),
        last_saved_before,
        "the dropped save must not count as saved"
    );

    // The failure was transient: lift the fault and retry without
    // staging the inputs again.
    session
        .sync_layer
        .fail_synchronized_inputs_after_for_test(usize::MAX);
    let requests = session.advance_frame().expect("the retry advances");
    let saved: Vec<Frame> = requests
        .iter()
        .filter_map(|request| match request {
            FortressRequest::SaveGameState { frame, .. } => Some(*frame),
            _ => None,
        })
        .collect();
    assert!(saved.contains(&Frame::new(6)), "{saved:?}");
    let advanced: Vec<Vec<u32>> = requests
        .iter()
        .filter_map(|request| match request {
            FortressRequest::AdvanceFrame { inputs } => {
                Some(inputs.iter().map(|(input, _)| *input).collect())
            },
            _ => None,
        })
        .collect();
    assert_eq!(advanced.last(), Some(&vec![6, 6]), "{advanced:?}");
    assert_eq!(session.current_frame(), Frame::new(7));
}

impl<T: Config> SyncTestSession<T> {
    fn new(
        num_players: usize,
        max_prediction: usize,
        check_distance: usize,
        input_delay: usize,
        violation_observer: Option<Arc<dyn ViolationObserver>>,
    ) -> Self {
        Self::with_queue_length(
            num_players,
            max_prediction,
            check_distance,
            input_delay,
            violation_observer,
            crate::input_queue::INPUT_QUEUE_LENGTH,
        )
    }

    fn with_queue_length(
        num_players: usize,
        max_prediction: usize,
        check_distance: usize,
        input_delay: usize,
        violation_observer: Option<Arc<dyn ViolationObserver>>,
        queue_length: usize,
    ) -> Self {
        Self::try_with_queue_length(
            num_players,
            max_prediction,
            check_distance,
            input_delay,
            violation_observer,
            queue_length,
        )
        .expect("session")
    }
}
