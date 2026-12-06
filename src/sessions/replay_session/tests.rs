//! Tests for `ReplaySession`.
//!
//! Moved out of `replay_session.rs` as a behavior-preserving module split
//! (#593). The module keeps the same `sessions::replay_session::tests` path.

use super::*;
use crate::metrics::EventKind;
use crate::replay::ReplayMetadata;
use crate::telemetry::CollectingObserver;
use crate::SessionBuilder;
use std::net::SocketAddr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TestConfig;

impl Config for TestConfig {
    type Input = u8;
    type State = Vec<u8>;
    type Address = SocketAddr;
}

fn make_replay(num_frames: usize, num_players: usize) -> Replay<u8> {
    let frames: Vec<Vec<u8>> = (0..num_frames)
        .map(|f| {
            (0..num_players)
                .map(|p| (f * num_players + p) as u8)
                .collect()
        })
        .collect();
    Replay {
        num_players,
        frames,
        // alloc-bound: test Replay allocates one checksum slot per constructed frame.
        checksums: vec![None; num_frames],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players,
            total_frames: num_frames,
            skipped_frames: 0,
        },
    }
}

#[test]
fn new_session_starts_at_null_frame() {
    let session = ReplaySession::<TestConfig>::new(make_replay(5, 2)).unwrap();
    assert_eq!(session.current_frame(), Frame::NULL);
    assert!(!session.is_complete());
}

#[test]
fn advance_frame_returns_correct_inputs() {
    let mut session = ReplaySession::<TestConfig>::new(make_replay(3, 2)).unwrap();

    // Frame 0
    let requests = session.advance_frame().unwrap();
    assert_eq!(requests.len(), 1);
    match &requests[0] {
        FortressRequest::AdvanceFrame { inputs } => {
            assert_eq!(inputs.len(), 2);
            assert_eq!(inputs[0], (0, InputStatus::Confirmed));
            assert_eq!(inputs[1], (1, InputStatus::Confirmed));
        },
        _ => panic!("Expected AdvanceFrame request"),
    }
    assert_eq!(session.current_frame(), Frame::new(0));

    // Frame 1
    let requests = session.advance_frame().unwrap();
    match &requests[0] {
        FortressRequest::AdvanceFrame { inputs } => {
            assert_eq!(inputs[0], (2, InputStatus::Confirmed));
            assert_eq!(inputs[1], (3, InputStatus::Confirmed));
        },
        _ => panic!("Expected AdvanceFrame request"),
    }
    assert_eq!(session.current_frame(), Frame::new(1));
}

#[test]
fn advance_past_end_returns_replay_exhausted() {
    let mut session = ReplaySession::<TestConfig>::new(make_replay(1, 1)).unwrap();
    session.advance_frame().unwrap();
    assert!(session.is_complete());

    let result = session.advance_frame();
    match result {
        Err(FortressError::InvalidFrameStructured { frame, reason }) => {
            assert_eq!(frame, Frame::new(1));
            assert!(
                matches!(reason, crate::InvalidFrameReason::ReplayExhausted { last_frame } if last_frame == Frame::new(0)),
                "Expected ReplayExhausted, got {reason:?}"
            );
        },
        other => panic!("Expected InvalidFrameStructured with ReplayExhausted, got {other:?}"),
    }
}

#[test]
fn is_complete_empty_replay() {
    let session = ReplaySession::<TestConfig>::new(make_replay(0, 1)).unwrap();
    assert!(session.is_complete());
}

#[test]
fn is_complete_after_all_frames() {
    let mut session = ReplaySession::<TestConfig>::new(make_replay(3, 1)).unwrap();
    for _ in 0..3 {
        assert!(!session.is_complete());
        session.advance_frame().unwrap();
    }
    assert!(session.is_complete());
}

#[test]
fn total_frames_matches_replay() {
    let session = ReplaySession::<TestConfig>::new(make_replay(42, 2)).unwrap();
    assert_eq!(session.total_frames(), 42);
}

#[test]
fn local_player_handle_required_not_supported() {
    let session = ReplaySession::<TestConfig>::new(make_replay(1, 1)).unwrap();
    let result = session.local_player_handle_required();
    assert!(result.is_err());
}

#[test]
fn add_local_input_not_supported() {
    let mut session = ReplaySession::<TestConfig>::new(make_replay(1, 1)).unwrap();
    let result = session.add_local_input(PlayerHandle::new(0), 42);
    assert!(result.is_err());
}

#[test]
fn events_returns_empty_drain() {
    let mut session = ReplaySession::<TestConfig>::new(make_replay(1, 1)).unwrap();
    assert!(session.events().next().is_none());
}

#[test]
fn current_state_always_running() {
    let session = ReplaySession::<TestConfig>::new(make_replay(1, 1)).unwrap();
    assert_eq!(session.current_state(), SessionState::Running);
}

#[test]
fn replay_accessor() {
    let session = ReplaySession::<TestConfig>::new(make_replay(5, 3)).unwrap();
    assert_eq!(session.replay().num_players, 3);
    assert_eq!(session.replay().total_frames(), 5);
}

#[test]
fn debug_format() {
    let session = ReplaySession::<TestConfig>::new(make_replay(10, 2)).unwrap();
    let debug_str = format!("{:?}", session);
    assert!(debug_str.contains("ReplaySession"));
    assert!(debug_str.contains("total_frames"));
}

#[test]
fn session_trait_advance_frame() {
    let mut session: Box<dyn Session<TestConfig>> =
        Box::new(ReplaySession::<TestConfig>::new(make_replay(2, 1)).unwrap());
    let requests = session.advance_frame().unwrap();
    assert_eq!(requests.len(), 1);
}

#[test]
fn full_playback_single_player() {
    let num_frames = 10;
    let mut session = ReplaySession::<TestConfig>::new(make_replay(num_frames, 1)).unwrap();

    for expected_frame in 0..num_frames {
        let requests = session.advance_frame().unwrap();
        assert_eq!(requests.len(), 1);
        match &requests[0] {
            FortressRequest::AdvanceFrame { inputs } => {
                assert_eq!(inputs.len(), 1);
                assert_eq!(inputs[0].0, expected_frame as u8);
                assert_eq!(inputs[0].1, InputStatus::Confirmed);
            },
            _ => panic!("Expected AdvanceFrame"),
        }
        assert_eq!(session.current_frame(), Frame::new(expected_frame as i32));
    }
    assert!(session.is_complete());
}

fn make_replay_with_checksums(
    num_frames: usize,
    num_players: usize,
    checksums: Vec<Option<u128>>,
) -> Replay<u8> {
    let frames: Vec<Vec<u8>> = (0..num_frames)
        .map(|f| {
            (0..num_players)
                .map(|p| (f * num_players + p) as u8)
                .collect()
        })
        .collect();
    Replay {
        num_players,
        frames,
        checksums,
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players,
            total_frames: num_frames,
            skipped_frames: 0,
        },
    }
}

#[test]
fn validation_mode_emits_save_game_state() {
    let replay = make_replay_with_checksums(3, 1, vec![Some(100), Some(200), Some(300)]);
    let mut session = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();

    let requests = session.advance_frame().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(
        matches!(&requests[0], FortressRequest::SaveGameState { frame, .. } if *frame == Frame::new(0))
    );
    assert!(matches!(&requests[1], FortressRequest::AdvanceFrame { .. }));
}

#[test]
fn validation_mode_detects_checksum_mismatch() {
    let replay = make_replay_with_checksums(2, 1, vec![Some(0xAAAA), Some(0xBBBB)]);
    let mut session = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();

    // Frame 0: get SaveGameState, fill with wrong checksum
    let requests = session.advance_frame().unwrap();
    if let FortressRequest::SaveGameState { cell, frame } = &requests[0] {
        cell.save(*frame, Some(vec![1u8]), Some(0xDEAD));
    } else {
        panic!("Expected SaveGameState");
    }

    // Frame 1: triggers validation of frame 0
    let _requests = session.advance_frame().unwrap();

    // Check for desync event
    let events: Vec<_> = session.events().collect();
    assert_eq!(events.len(), 1);
    match &events[0] {
        FortressEvent::ReplayDesync {
            frame,
            expected_checksum,
            actual_checksum,
        } => {
            assert_eq!(*frame, Frame::new(0));
            assert_eq!(*expected_checksum, 0xAAAA);
            assert_eq!(*actual_checksum, 0xDEAD);
        },
        other => panic!("Expected ReplayDesync, got {:?}", other),
    }
}

#[test]
fn validation_overflow_is_bounded_counted_and_retains_newest_desyncs() {
    const CAP: usize = 10;
    const FRAMES: usize = CAP + 2;

    // alloc-bound: test replay uses the bounded CAP+2 frame count.
    let replay = make_replay_with_checksums(FRAMES, 1, vec![Some(0xCAFE); FRAMES]);
    let observer = Arc::new(CollectingObserver::new());
    let mut session = SessionBuilder::<TestConfig>::new()
        .with_event_queue_size(CAP)
        .expect("minimum queue cap is valid")
        .with_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>)
        .start_replay_session_with_validation(replay)
        .expect("valid replay builds");

    for _ in 0..FRAMES {
        let requests = session.advance_frame().expect("replay frame advances");
        match requests.first() {
            Some(FortressRequest::SaveGameState { cell, frame }) => {
                cell.save(*frame, Some(vec![1u8]), Some(0xBAD));
            },
            other => panic!("expected SaveGameState first, got {other:?}"),
        }
    }
    assert!(
        session.advance_frame().is_err(),
        "the exhausted advance flushes final-frame validation"
    );

    let metrics = session.metrics();
    assert_eq!(
        metrics.event_queue_high_water,
        u64::try_from(CAP).expect("small test cap fits u64")
    );
    assert_eq!(metrics.events_discarded_total, 2);
    assert_eq!(
        metrics
            .events_discarded_by_kind
            .get(EventKind::ReplayDesync),
        2,
        "a durable-only overflow honestly counts its oldest-event fallback"
    );

    let events: Vec<_> = session.events().collect();
    assert_eq!(events.len(), CAP, "builder-configured cap must be enforced");
    let frames: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            FortressEvent::ReplayDesync { frame, .. } => Some(*frame),
            _ => None,
        })
        .collect();
    assert_eq!(frames.len(), CAP);
    assert_eq!(frames.first(), Some(&Frame::new(2)));
    assert_eq!(
        frames.last(),
        Some(&Frame::new(
            i32::try_from(FRAMES - 1).expect("small test frame fits i32")
        ))
    );

    let warnings = observer
        .violations()
        .iter()
        .filter(|violation| {
            violation.severity == ViolationSeverity::Warning
                && violation.kind == ViolationKind::NetworkProtocol
                && violation.message.contains("replay event queue overflow")
        })
        .count();
    assert_eq!(warnings, 1, "one drain gap emits one overflow warning");
}

#[test]
fn direct_constructors_use_shared_default_event_queue_size() {
    let replay = make_replay(1, 1);
    let normal = ReplaySession::<TestConfig>::new(replay.clone()).expect("normal replay");
    let validating =
        ReplaySession::<TestConfig>::new_with_validation(replay).expect("validating replay");

    assert_eq!(normal.max_event_queue_size, DEFAULT_EVENT_QUEUE_SIZE);
    assert_eq!(validating.max_event_queue_size, DEFAULT_EVENT_QUEUE_SIZE);
}

#[test]
fn validation_mode_no_event_on_matching_checksums() {
    let replay = make_replay_with_checksums(2, 1, vec![Some(0x1234), Some(0x5678)]);
    let mut session = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();

    // Frame 0: fill with matching checksum
    let requests = session.advance_frame().unwrap();
    if let FortressRequest::SaveGameState { cell, frame } = &requests[0] {
        cell.save(*frame, Some(vec![1u8]), Some(0x1234));
    }

    // Frame 1: triggers validation of frame 0
    let _requests = session.advance_frame().unwrap();

    // No desync events should be emitted
    assert!(session.events().next().is_none());
}

#[test]
fn validation_mode_skips_frames_without_checksums() {
    let replay = make_replay_with_checksums(2, 1, vec![None, None]);
    let mut session = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();

    // Frame 0: fill with a checksum (but replay has None)
    let requests = session.advance_frame().unwrap();
    if let FortressRequest::SaveGameState { cell, frame } = &requests[0] {
        cell.save(*frame, Some(vec![1u8]), Some(0xBEEF));
    }

    // Frame 1: triggers validation of frame 0, but replay checksum is None
    let _requests = session.advance_frame().unwrap();

    // No desync events -- replay has no checksum to compare against
    assert!(session.events().next().is_none());
}

#[test]
fn non_validation_mode_no_save_requests() {
    let replay = make_replay_with_checksums(3, 1, vec![Some(100), Some(200), Some(300)]);
    let mut session = ReplaySession::<TestConfig>::new(replay).unwrap();

    for _ in 0..3 {
        let requests = session.advance_frame().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(matches!(&requests[0], FortressRequest::AdvanceFrame { .. }));
    }
    assert!(session.events().next().is_none());
}

#[test]
fn validation_mode_skips_when_actual_checksum_is_none() {
    let replay = make_replay_with_checksums(2, 1, vec![Some(0x1234), Some(0x5678)]);
    let mut session = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();

    // Frame 0: save without providing a checksum
    let requests = session.advance_frame().unwrap();
    if let FortressRequest::SaveGameState { cell, frame } = &requests[0] {
        cell.save(*frame, Some(vec![1u8]), None);
    }

    // Frame 1: triggers validation of frame 0, but actual checksum is None
    let _requests = session.advance_frame().unwrap();

    // No desync events -- actual checksum is None
    assert!(session.events().next().is_none());
}

#[test]
fn validation_mode_naive_completion_loop_surfaces_final_frame_desync_on_events_drain() {
    let replay = make_replay_with_checksums(2, 1, vec![Some(0xAAAA), Some(0xBBBB)]);
    let mut session = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();

    // Common usage pattern: stop when complete, then drain events.
    while !session.is_complete() {
        let requests = session.advance_frame().unwrap();
        if let FortressRequest::SaveGameState { cell, frame } = &requests[0] {
            let checksum = if *frame == Frame::new(1) {
                0xDEAD
            } else {
                0xAAAA
            };
            cell.save(*frame, Some(vec![1u8]), Some(checksum));
        } else {
            panic!("Expected SaveGameState");
        }
    }

    let events: Vec<_> = session.events().collect();
    assert_eq!(events.len(), 1);
    match &events[0] {
        FortressEvent::ReplayDesync {
            frame,
            expected_checksum,
            actual_checksum,
        } => {
            assert_eq!(*frame, Frame::new(1));
            assert_eq!(*expected_checksum, 0xBBBB);
            assert_eq!(*actual_checksum, 0xDEAD);
        },
        other => panic!("Expected ReplayDesync, got {:?}", other),
    }

    // No duplicate desync should be emitted on a later exhausted advance.
    let result = session.advance_frame();
    assert!(result.is_err());
    assert!(session.events().next().is_none());
}

#[test]
fn validation_mode_naive_completion_loop_flushes_last_frame_across_lengths() {
    for num_frames in [1usize, 2, 4, 8] {
        // alloc-bound: test replay uses the small loop-provided frame count.
        let mut checksums = vec![Some(0x1000); num_frames];
        checksums[num_frames - 1] = Some(0xCAFE);

        let replay = make_replay_with_checksums(num_frames, 1, checksums);
        let mut session = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();

        while !session.is_complete() {
            let requests = session.advance_frame().unwrap();
            if let FortressRequest::SaveGameState { cell, frame } = &requests[0] {
                let checksum = if *frame == Frame::new((num_frames - 1) as i32) {
                    0xBAD
                } else {
                    0x1000
                };
                cell.save(*frame, Some(vec![1u8]), Some(checksum));
            } else {
                panic!("Expected SaveGameState");
            }
        }

        let events: Vec<_> = session.events().collect();
        assert_eq!(events.len(), 1, "num_frames={num_frames}");
        match &events[0] {
            FortressEvent::ReplayDesync {
                frame,
                expected_checksum,
                actual_checksum,
            } => {
                assert_eq!(*frame, Frame::new((num_frames - 1) as i32));
                assert_eq!(*expected_checksum, 0xCAFE);
                assert_eq!(*actual_checksum, 0xBAD);
            },
            other => panic!("Expected ReplayDesync, got {:?}", other),
        }

        // Draining again should not duplicate events.
        assert!(session.events().next().is_none());
    }
}

#[test]
fn validation_mode_events_before_checksum_write_does_not_drop_pending_validation() {
    let replay = make_replay_with_checksums(1, 1, vec![Some(0xCAFE)]);
    let mut session = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();

    let requests = session.advance_frame().unwrap();
    assert!(session.is_complete());

    // Calling events before the app writes checksum should not consume pending validation.
    assert!(session.events().next().is_none());

    if let FortressRequest::SaveGameState { cell, frame } = &requests[0] {
        cell.save(*frame, Some(vec![1u8]), Some(0xBAD));
    } else {
        panic!("Expected SaveGameState");
    }

    let events: Vec<_> = session.events().collect();
    assert_eq!(events.len(), 1);
    match &events[0] {
        FortressEvent::ReplayDesync {
            frame,
            expected_checksum,
            actual_checksum,
        } => {
            assert_eq!(*frame, Frame::new(0));
            assert_eq!(*expected_checksum, 0xCAFE);
            assert_eq!(*actual_checksum, 0xBAD);
        },
        other => panic!("Expected ReplayDesync, got {:?}", other),
    }
}

#[test]
fn single_frame_replay_validation_detects_last_frame_desync() {
    // MAJOR #4: Single-frame replay with validation.
    // The last (and only) frame's checksum must be validated when
    // the user calls advance_frame() again (which returns an error).
    let replay = make_replay_with_checksums(1, 1, vec![Some(0xCAFE)]);
    let mut session = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();
    assert!(!session.is_complete());

    // Frame 0: get SaveGameState + AdvanceFrame
    let requests = session.advance_frame().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(matches!(
        &requests[0],
        FortressRequest::SaveGameState { .. }
    ));
    assert!(matches!(&requests[1], FortressRequest::AdvanceFrame { .. }));

    // Fill with a mismatched checksum
    if let FortressRequest::SaveGameState { cell, frame } = &requests[0] {
        cell.save(*frame, Some(vec![1u8]), Some(0xBAD));
    }
    assert!(session.is_complete());

    // Next advance_frame() should return error (no more frames),
    // but first it validates the pending checksum from frame 0.
    let result = session.advance_frame();
    assert!(result.is_err());

    // The desync event should be available
    let events: Vec<_> = session.events().collect();
    assert_eq!(events.len(), 1);
    match &events[0] {
        FortressEvent::ReplayDesync {
            frame,
            expected_checksum,
            actual_checksum,
        } => {
            assert_eq!(*frame, Frame::new(0));
            assert_eq!(*expected_checksum, 0xCAFE);
            assert_eq!(*actual_checksum, 0xBAD);
        },
        other => panic!("Expected ReplayDesync, got {:?}", other),
    }
}

#[test]
fn single_frame_replay_validation_matching_checksum() {
    // Verify no desync event when last-frame checksum matches.
    let replay = make_replay_with_checksums(1, 1, vec![Some(0xCAFE)]);
    let mut session = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();

    let requests = session.advance_frame().unwrap();
    if let FortressRequest::SaveGameState { cell, frame } = &requests[0] {
        cell.save(*frame, Some(vec![1u8]), Some(0xCAFE));
    }

    // Next call returns error but no desync event
    let result = session.advance_frame();
    assert!(result.is_err());
    assert!(session.events().next().is_none());
}

#[test]
fn empty_replay_with_validation() {
    // MAJOR #5: 0-frame replay with validation.
    let replay = make_replay_with_checksums(0, 1, vec![]);
    let session = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();
    assert!(session.is_complete());
    assert!(session.is_validating());
    assert_eq!(session.total_frames(), 0);
    assert_eq!(session.current_frame(), Frame::NULL);
}

#[test]
fn empty_replay_with_validation_advance_returns_error() {
    let replay = make_replay_with_checksums(0, 1, vec![]);
    let mut session = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();

    // Advancing past the empty replay should error
    let result = session.advance_frame();
    assert!(result.is_err());
    // No events since there were no frames to validate
    assert!(session.events().next().is_none());
}

#[test]
fn is_validating_returns_correct_value() {
    let replay = make_replay(3, 1);
    let normal = ReplaySession::<TestConfig>::new(replay).unwrap();
    assert!(!normal.is_validating());

    let replay = make_replay(3, 1);
    let validating = ReplaySession::<TestConfig>::new_with_validation(replay).unwrap();
    assert!(validating.is_validating());
}
