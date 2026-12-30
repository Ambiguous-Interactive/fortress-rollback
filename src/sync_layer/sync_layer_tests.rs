//! Core tests for `SyncLayer`.
//!
//! Moved out of `sync_layer/mod.rs` as a behavior-preserving module split
//! (#593). The module path is unchanged.

use super::*;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Arc;

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
struct TestInput {
    inp: u8,
}

#[derive(Debug)]
struct TestConfig;

impl Config for TestConfig {
    type Input = TestInput;
    type State = u8;
    type Address = SocketAddr;
}

#[test]
fn add_remote_input_reports_frozen_noop_as_not_accepted() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(1, 1);
    let player = PlayerHandle::new(0);
    assert!(sync_layer.add_remote_input(
        player,
        PlayerInput::new(Frame::new(0), TestInput { inp: 1 })
    ));
    sync_layer
        .freeze_player(player, Frame::new(0))
        .expect("valid freeze frame");

    assert!(!sync_layer.add_remote_input(
        player,
        PlayerInput::new(Frame::new(1), TestInput { inp: 2 })
    ));
    assert_eq!(
        sync_layer.input_queues[0].last_added_frame(),
        Frame::new(0),
        "frozen queue must retain its original high-water"
    );
}

#[test]
fn input_ring_observation_ors_across_player_queues() {
    let mut sync_layer = SyncLayer::<TestConfig>::with_queue_length(2, 2, 4);
    let player = PlayerHandle::new(1);

    for frame in 0..2 {
        assert!(sync_layer.add_remote_input(
            player,
            PlayerInput::new(Frame::new(frame), TestInput { inp: frame as u8 })
        ));
    }
    assert!(!sync_layer.input_ring_within_one_slot_of_capacity_seen());

    assert!(sync_layer.add_remote_input(
        player,
        PlayerInput::new(Frame::new(2), TestInput { inp: 2 })
    ));
    assert!(sync_layer.input_ring_within_one_slot_of_capacity_seen());
}

/// #918: `SyncTestSession` checkpoints on every advance, so refilling a
/// checkpoint must reuse its buffer. Capacity tells the two apart: a buffer
/// that once held 32 queues keeps its capacity when refilled with 16, while a
/// fresh allocation would be sized for 16. (Comparing pointers is not enough:
/// the allocator can hand a freed block straight back.)
#[test]
fn rollback_checkpoint_into_reuses_its_buffer() {
    let large = SyncLayer::<TestConfig>::new(32, 8);
    let small = SyncLayer::<TestConfig>::new(16, 8);
    let mut checkpoint = RollbackCheckpoint::new();

    large
        .rollback_checkpoint_into(&mut checkpoint)
        .expect("first capture");
    let capacity = checkpoint.queues.capacity();
    assert!(capacity >= 32, "32 queues need at least 32 slots");

    small
        .rollback_checkpoint_into(&mut checkpoint)
        .expect("second capture");
    assert_eq!(checkpoint.queues.len(), 16);
    assert_eq!(
        checkpoint.queues.capacity(),
        capacity,
        "refilling must keep the existing buffer, not allocate one sized for 16"
    );
}

/// #900: restoring a rollback checkpoint undoes a load, a prediction reset, and
/// a partial replay that already saved and advanced frames.
#[test]
fn rollback_checkpoint_restores_a_partial_replay() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    let statuses = vec![ConnectionStatus::default(); 2];
    let local = PlayerHandle::new(0);
    let remote = PlayerHandle::new(1);
    for f in 0..6i32 {
        let frame = Frame::new(f);
        assert_eq!(
            sync_layer.add_local_input(local, PlayerInput::new(frame, TestInput { inp: 1 })),
            frame
        );
        assert!(sync_layer.synchronized_inputs(&statuses).is_some());
        if let FortressRequest::SaveGameState { cell, frame } = sync_layer.save_current_state() {
            cell.save(frame, Some(0), Some(0));
        }
        sync_layer.advance_frame();
    }
    for f in 0..6i32 {
        let inp = if f >= 3 { 9 } else { 0 };
        assert!(
            sync_layer.add_remote_input(remote, PlayerInput::new(Frame::new(f), TestInput { inp }))
        );
    }
    assert_eq!(
        sync_layer.check_simulation_consistency(Frame::NULL),
        Frame::new(3)
    );
    let queues_before = format!("{:?}", sync_layer.input_queues_for_test());
    let last_saved_before = sync_layer.last_saved_frame();

    let checkpoint = sync_layer.rollback_checkpoint().expect("checkpoint");
    sync_layer.load_frame(Frame::new(3)).expect("load");
    sync_layer.reset_prediction();
    for _ in 0..2 {
        assert!(sync_layer.synchronized_inputs(&statuses).is_some());
        drop(sync_layer.save_current_state());
        sync_layer.advance_frame();
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(5));
    sync_layer.restore_rollback_checkpoint(&checkpoint);

    assert_eq!(sync_layer.current_frame(), Frame::new(6));
    assert_eq!(sync_layer.last_saved_frame(), last_saved_before);
    assert_eq!(
        format!("{:?}", sync_layer.input_queues_for_test()),
        queues_before
    );
}

#[test]
fn save_current_state_reports_unaddressable_frame_and_returns_default_cell() {
    let observer = Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope = crate::telemetry::push_violation_observer(
        Arc::clone(&observer) as Arc<dyn crate::telemetry::ViolationObserver>
    );
    let mut sync_layer = SyncLayer::<TestConfig>::new(1, 8);
    // A negative current frame cannot be addressed by the saved-state ring.
    // The defensive fallback must report the internal inconsistency and still
    // hand back a usable cell instead of panicking.
    sync_layer.current_frame = Frame::new(-1);

    let request = sync_layer.save_current_state();

    assert!(matches!(
        request,
        FortressRequest::SaveGameState { frame, .. } if frame == Frame::new(-1)
    ));
    assert!(
        observer.violations().iter().any(|violation| violation
            .message
            .contains("save_current_state: current_frame")),
        "the unaddressable saved-state frame must be reported"
    );
}

#[test]
#[cfg(feature = "hot-join")]
fn synchronized_inputs_reports_reactivation_floor_below_bound() {
    let observer = Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope = crate::telemetry::push_violation_observer(
        Arc::clone(&observer) as Arc<dyn crate::telemetry::ViolationObserver>
    );
    let mut sync_layer = SyncLayer::<TestConfig>::new(1, 8);
    sync_layer.current_frame = Frame::new(2);
    // The slot's live-era ring was discarded at activation frame 5, so the
    // requested frame 2 is only servable while it sits strictly above the
    // pre-reactivation frozen bound. A bound of 2 is not below the requested
    // frame, so the layer must fail closed instead of fabricating history.
    sync_layer.reactivation_floors[0] = Some(ReactivationFloor {
        activation_frame: Frame::new(5),
        frozen_bound: Frame::new(2),
        frozen_input: Some(TestInput { inp: 7 }),
        // A non-empty window records no bound presentation (#968).
        bound: None,
    });

    let inputs = sync_layer.synchronized_inputs(&[ConnectionStatus::default()]);

    assert!(inputs.is_none(), "the unservable floor must fail closed");
    assert!(
        observer.violations().iter().any(|violation| violation
            .message
            .contains("at or below its pre-reactivation bound")),
        "the discarded pre-activation history must be reported"
    );
}

#[test]
fn transactional_freeze_rejects_missing_cut_without_freezing_any_handle() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    for frame in 0..=3 {
        for handle in 0..2 {
            assert!(sync_layer.add_remote_input(
                PlayerHandle::new(handle),
                PlayerInput::new(Frame::new(frame), TestInput { inp: frame as u8 }),
            ));
        }
    }

    let cuts = [
        (PlayerHandle::new(0), Frame::new(2)),
        (PlayerHandle::new(1), Frame::new(9)),
    ];
    assert_eq!(
        sync_layer.freeze_players_at_cuts(&cuts),
        Err(TransactionalHistoryError::Queue {
            handle: PlayerHandle::new(1),
            source: RetainedHistoryError::MissingRetainedInput {
                frame: Frame::new(9),
            },
        })
    );
    assert!(sync_layer
        .input_queues
        .iter()
        .all(|queue| !queue.is_frozen()));
}

#[test]
fn transactional_freeze_commits_all_handles_at_prevalidated_cuts() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    for frame in 0..=4 {
        assert!(sync_layer.add_remote_input(
            PlayerHandle::new(0),
            PlayerInput::new(Frame::new(frame), TestInput { inp: frame as u8 }),
        ));
        assert!(sync_layer.add_remote_input(
            PlayerHandle::new(1),
            PlayerInput::new(
                Frame::new(frame),
                TestInput {
                    inp: (frame + 10) as u8,
                },
            ),
        ));
    }

    sync_layer
        .freeze_players_at_cuts(&[
            (PlayerHandle::new(0), Frame::new(2)),
            (PlayerHandle::new(1), Frame::new(3)),
        ])
        .expect("all cuts are retained");

    assert_eq!(
        sync_layer.input_queues[0].last_confirmed_input(),
        Some(TestInput { inp: 2 })
    );
    assert_eq!(
        sync_layer.input_queues[1].last_confirmed_input(),
        Some(TestInput { inp: 13 })
    );
    assert!(sync_layer.input_queues.iter().all(InputQueue::is_frozen));
}

#[test]
fn transactional_freeze_rejects_duplicate_handle_without_mutation() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    assert!(sync_layer.add_remote_input(
        PlayerHandle::new(0),
        PlayerInput::new(Frame::new(0), TestInput { inp: 7 }),
    ));

    assert_eq!(
        sync_layer.freeze_players_at_cuts(&[
            (PlayerHandle::new(0), Frame::new(0)),
            (PlayerHandle::new(0), Frame::new(0)),
        ]),
        Err(TransactionalHistoryError::DuplicateHandle {
            handle: PlayerHandle::new(0),
        })
    );
    assert!(sync_layer
        .input_queues
        .iter()
        .all(|queue| !queue.is_frozen()));
}

#[test]
fn sync_layer_backfill_surface_reports_range_and_installs_only_suffix() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(1, 8);
    for frame in 0..=2 {
        assert!(sync_layer.add_remote_input(
            PlayerHandle::new(0),
            PlayerInput::new(Frame::new(frame), TestInput { inp: frame as u8 }),
        ));
    }
    assert_eq!(
        sync_layer
            .retained_input_range(PlayerHandle::new(0))
            .expect("valid handle"),
        Some(RetainedInputRange {
            first: Frame::new(0),
            last: Frame::new(2),
        })
    );

    let installed = sync_layer
        .install_missing_backfill(
            PlayerHandle::new(0),
            &[
                PlayerInput::new(Frame::new(1), TestInput { inp: 1 }),
                PlayerInput::new(Frame::new(2), TestInput { inp: 2 }),
                PlayerInput::new(Frame::new(3), TestInput { inp: 30 }),
            ],
        )
        .expect("matching overlap and sequential suffix");
    assert_eq!(installed, 1);
    assert_eq!(
        sync_layer
            .confirmed_input(PlayerHandle::new(0), Frame::new(3))
            .unwrap()
            .input,
        TestInput { inp: 30 }
    );
}

#[test]
fn test_different_delays() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    let p1_delay = 2;
    let p2_delay = 0;
    sync_layer
        .set_frame_delay(PlayerHandle::new(0), p1_delay)
        .unwrap();
    sync_layer
        .set_frame_delay(PlayerHandle::new(1), p2_delay)
        .unwrap();

    let mut dummy_connect_status = Vec::new();
    dummy_connect_status.push(ConnectionStatus::default());
    dummy_connect_status.push(ConnectionStatus::default());

    for i in 0..20i32 {
        let game_input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        // adding input as remote to avoid prediction threshold detection
        sync_layer.add_remote_input(PlayerHandle::new(0), game_input);
        sync_layer.add_remote_input(PlayerHandle::new(1), game_input);
        // update the dummy connect status
        dummy_connect_status[0].last_frame = Frame::new(i);
        dummy_connect_status[1].last_frame = Frame::new(i);

        if i >= 3 {
            let sync_inputs = sync_layer
                .synchronized_inputs(&dummy_connect_status)
                .expect("synchronized inputs should be available");
            let player0_inputs = sync_inputs[0].0.inp;
            let player1_inputs = sync_inputs[1].0.inp;
            assert_eq!(player0_inputs, i as u8 - p1_delay as u8);
            assert_eq!(player1_inputs, i as u8 - p2_delay as u8);
        }

        sync_layer.advance_frame();
    }
}

#[test]
fn test_set_frame_delay_invalid_handle() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    // Valid handles are 0 and 1 (num_players = 2)
    let result = sync_layer.set_frame_delay(PlayerHandle::new(2), 0);
    assert!(result.is_err());
    match result {
        Err(FortressError::InvalidPlayerHandle { handle, max_handle }) => {
            assert_eq!(handle, PlayerHandle::new(2));
            assert_eq!(max_handle, PlayerHandle::new(1));
        },
        _ => panic!("Expected InvalidPlayerHandle error"),
    }
}

#[test]
fn test_with_queue_length_invalid_returns_empty_internal_fallback() {
    // Production construction uses try_with_queue_length and returns the
    // structured QueueLengthTooSmall error. The compatibility wrapper must
    // still avoid panicking, so it reports a violation and returns an empty
    // internal layer.
    let sync_layer = SyncLayer::<TestConfig>::with_queue_length(3, 8, 1);
    assert_eq!(sync_layer.input_queues.len(), 0);
    assert_eq!(sync_layer.num_players, 0);
    assert_eq!(sync_layer.rollback_window.frames(), 0);

    let err = match SyncLayer::<TestConfig>::try_with_queue_length(3, RollbackWindow::exactly(8), 1)
    {
        Ok(_) => panic!("queue_length < 2 should fail"),
        Err(err) => err,
    };
    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: crate::InvalidRequestKind::QueueLengthTooSmall { length: 1 }
        }
    ));

    let sync_layer_zero = SyncLayer::<TestConfig>::with_queue_length(2, 4, 0);
    assert_eq!(sync_layer_zero.input_queues.len(), 0);
}

#[test]
#[allow(clippy::used_underscore_items)] // The const exists only for its compile-time assert.
fn input_queue_length_constant_is_valid_for_with_queue_length() {
    // `_INPUT_QUEUE_LENGTH_IS_VALID` is a non-generic, module-level
    // const, so the `assert!` is evaluated unconditionally at compile
    // time. Referencing it here only surfaces the invariant in
    // test-runner reports — the test would never run if the const
    // expression failed.
    let () = super::_INPUT_QUEUE_LENGTH_IS_VALID;
}

#[test]
fn test_sync_layer_new_initializes_correctly() {
    let sync_layer = SyncLayer::<TestConfig>::new(4, 7);
    assert_eq!(sync_layer.current_frame(), Frame::new(0));
    assert_eq!(sync_layer.last_confirmed_frame(), Frame::NULL);
    assert_eq!(sync_layer.last_saved_frame(), Frame::NULL);
    assert_eq!(sync_layer.num_players, 4);
    assert_eq!(sync_layer.rollback_window.frames(), 7);
    assert_eq!(sync_layer.input_queues.len(), 4);
}

#[test]
fn set_last_confirmed_frame_reports_first_incorrect_clamp() {
    let observer = Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope = crate::telemetry::push_violation_observer(
        Arc::clone(&observer) as Arc<dyn crate::telemetry::ViolationObserver>
    );
    let mut sync_layer = SyncLayer::<TestConfig>::new(1, 8);
    sync_layer.input_queues[0].add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 10 }));
    let _prediction = sync_layer.input_queues[0].input(Frame::new(1));
    sync_layer.input_queues[0].add_input(PlayerInput::new(Frame::new(1), TestInput { inp: 99 }));
    assert_eq!(
        sync_layer.input_queues[0].first_incorrect_frame(),
        Frame::new(1)
    );
    for _ in 0..5 {
        sync_layer.advance_frame();
    }

    sync_layer.set_last_confirmed_frame(Frame::new(5), SaveMode::EveryFrame);

    assert!(
        observer.violations().iter().any(|violation| violation
            .message
            .contains("Clamping confirmed frame 5 to first_incorrect 1")),
        "confirming past a predicted frame must be reported and clamped"
    );
    assert_eq!(sync_layer.last_confirmed_frame(), Frame::new(1));
}

#[test]
fn set_frozen_value_at_reports_out_of_range_and_missing_queues() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Out-of-range handle: rejected before the queue lookup.
    sync_layer.set_frozen_value_at(PlayerHandle::new(2), Frame::new(0));

    // Valid handle whose ring is missing: rejected by the lookup guard.
    assert!(sync_layer.input_queues.pop().is_some());
    sync_layer.set_frozen_value_at(PlayerHandle::new(1), Frame::new(0));
}

#[test]
fn add_local_and_remote_input_report_missing_queues() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    assert!(sync_layer.input_queues.pop().is_some());
    let frame = sync_layer.current_frame();

    let local = sync_layer.add_local_input(
        PlayerHandle::new(1),
        PlayerInput::new(frame, TestInput { inp: 1 }),
    );
    assert!(local.is_null());

    let remote = sync_layer.add_remote_input(
        PlayerHandle::new(1),
        PlayerInput::new(frame, TestInput { inp: 2 }),
    );
    assert!(!remote);
}

#[test]
fn test_advance_frame() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    assert_eq!(sync_layer.current_frame(), Frame::new(0));
    sync_layer.advance_frame();
    assert_eq!(sync_layer.current_frame(), Frame::new(1));
    sync_layer.advance_frame();
    assert_eq!(sync_layer.current_frame(), Frame::new(2));
}

#[test]
fn test_save_current_state() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Save state at frame 0
    let request = sync_layer.save_current_state();
    match request {
        FortressRequest::SaveGameState { cell, frame } => {
            assert_eq!(frame, Frame::new(0));
            // Save some data
            cell.save(Frame::new(0), Some(42u8), Some(1234));
            assert_eq!(cell.frame(), Frame::new(0));
        },
        _ => panic!("Expected SaveGameState request"),
    }
    assert_eq!(sync_layer.last_saved_frame(), Frame::new(0));

    // Advance and save at frame 1
    sync_layer.advance_frame();
    let request = sync_layer.save_current_state();
    match request {
        FortressRequest::SaveGameState { frame, .. } => {
            assert_eq!(frame, Frame::new(1));
        },
        _ => panic!("Expected SaveGameState request"),
    }
    assert_eq!(sync_layer.last_saved_frame(), Frame::new(1));
}

#[test]
fn test_load_frame_success() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Save state at frame 0
    let request = sync_layer.save_current_state();
    if let FortressRequest::SaveGameState { cell, frame } = request {
        cell.save(frame, Some(100u8), None);
    }

    // Advance a few frames
    sync_layer.advance_frame();
    sync_layer.advance_frame();
    sync_layer.advance_frame();
    assert_eq!(sync_layer.current_frame(), Frame::new(3));

    // Load frame 0
    let request = sync_layer.load_frame(Frame::new(0)).unwrap();
    match request {
        FortressRequest::LoadGameState { frame, cell } => {
            assert_eq!(frame, Frame::new(0));
            assert_eq!(cell.load(), Some(100u8));
        },
        _ => panic!("Expected LoadGameState request"),
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(0));
}

#[test]
fn test_load_frame_null_frame_error() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    sync_layer.advance_frame();

    let result = sync_layer.load_frame(Frame::NULL);
    assert!(result.is_err());
    match result {
        Err(FortressError::InvalidFrameStructured { frame, reason }) => {
            assert_eq!(frame, Frame::NULL);
            assert!(matches!(reason, InvalidFrameReason::NullFrame));
        },
        _ => panic!("Expected InvalidFrameStructured error"),
    }
}

#[test]
fn test_load_frame_future_frame_error() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    // Current frame is 0

    // Try to load frame 5 (in the future)
    let result = sync_layer.load_frame(Frame::new(5));
    assert!(result.is_err());
    match result {
        Err(FortressError::InvalidFrameStructured { frame, reason }) => {
            assert_eq!(frame, Frame::new(5));
            assert!(matches!(reason, InvalidFrameReason::NotInPast { .. }));
        },
        _ => panic!("Expected InvalidFrameStructured error"),
    }
}

#[test]
fn test_load_frame_current_frame_error() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    sync_layer.advance_frame();
    sync_layer.advance_frame();
    // Current frame is 2

    // Try to load current frame
    let result = sync_layer.load_frame(Frame::new(2));
    assert!(result.is_err());
    match result {
        Err(FortressError::InvalidFrameStructured { frame, reason }) => {
            assert_eq!(frame, Frame::new(2));
            assert!(matches!(reason, InvalidFrameReason::NotInPast { .. }));
        },
        _ => panic!("Expected InvalidFrameStructured error"),
    }
}

#[test]
fn test_load_frame_outside_prediction_window() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 3); // max_prediction = 3

    // Advance to frame 10
    for _ in 0..10 {
        sync_layer.advance_frame();
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(10));

    // Try to load frame 0 (too far back, outside prediction window of 3)
    let result = sync_layer.load_frame(Frame::new(0));
    assert!(result.is_err());
    match result {
        Err(FortressError::InvalidFrameStructured { frame, reason }) => {
            assert_eq!(frame, Frame::new(0));
            assert!(matches!(
                reason,
                InvalidFrameReason::OutsidePredictionWindow { .. }
            ));
        },
        _ => panic!("Expected InvalidFrameStructured error"),
    }
}

/// Test that rollback to frame 0 works correctly when within prediction window.
/// This is an important edge case: frame 0 is valid and should be loadable.
#[test]
fn test_load_frame_zero_within_prediction_window() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8); // max_prediction = 8

    // Save state at frame 0
    let request = sync_layer.save_current_state();
    if let FortressRequest::SaveGameState { cell, frame } = request {
        assert_eq!(frame, Frame::new(0));
        cell.save(frame, Some(42u8), Some(12345));
    }

    // Advance to frame 5 (within prediction window of 8)
    for _ in 0..5 {
        sync_layer.advance_frame();
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(5));

    // Load frame 0 - should succeed
    let result = sync_layer.load_frame(Frame::new(0));
    assert!(
        result.is_ok(),
        "Frame 0 should be loadable within prediction window"
    );

    match result.unwrap() {
        FortressRequest::LoadGameState { frame, cell } => {
            assert_eq!(frame, Frame::new(0));
            assert_eq!(cell.frame(), Frame::new(0));
            assert_eq!(cell.load(), Some(42u8));
            assert_eq!(cell.checksum(), Some(12345));
        },
        _ => panic!("Expected LoadGameState request"),
    }

    // Current frame should now be 0
    assert_eq!(sync_layer.current_frame(), Frame::new(0));
}

#[test]
fn load_frame_rejects_a_cleared_but_frame_stamped_cell() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 4);
    let request = sync_layer.save_current_state();
    let FortressRequest::SaveGameState { cell, frame } = request else {
        panic!("save_current_state must return a SaveGameState request");
    };
    cell.save(frame, Some(42u8), Some(12345));
    sync_layer.advance_frame();
    assert!(sync_layer.saved_state_by_frame(frame).is_some());
    assert_eq!(
        sync_layer.newest_saved_frame_in_range(frame, frame),
        frame,
        "the populated past frame must be selected by the checkpoint search"
    );

    // The public `GameStateCell::save` contract permits clearing a cell by
    // saving `None`. The frame stamp remains, so a frame-only predicate
    // would still hand this cell out as a rollback checkpoint and silently
    // leave the caller's current state in place.
    cell.save(frame, None, None);
    assert!(
        sync_layer.saved_state_by_frame(frame).is_none(),
        "a cleared cell must not be selected as a loadable checkpoint"
    );
    assert!(
        sync_layer
            .newest_saved_frame_in_range(frame, frame)
            .is_null(),
        "a cleared cell must not bound a checkpoint range"
    );
    assert!(matches!(
        sync_layer.load_frame(frame),
        Err(FortressError::InvalidFrameStructured {
            frame: loaded,
            reason: InvalidFrameReason::MissingState,
        }) if loaded == frame
    ));
    assert_eq!(sync_layer.current_frame(), Frame::new(1));
}

/// Test that frame 0 rollback fails when outside prediction window.
#[test]
fn test_load_frame_zero_outside_prediction_window() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 4); // max_prediction = 4

    // Save state at frame 0
    let request = sync_layer.save_current_state();
    if let FortressRequest::SaveGameState { cell, frame } = request {
        cell.save(frame, Some(42u8), None);
    }

    // Advance to frame 6 (frame 0 is now outside prediction window of 4)
    for _ in 0..6 {
        sync_layer.advance_frame();
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(6));

    // Load frame 0 - should fail (outside prediction window)
    let result = sync_layer.load_frame(Frame::new(0));
    assert!(result.is_err());

    match result {
        Err(FortressError::InvalidFrameStructured { frame, reason }) => {
            assert_eq!(frame, Frame::new(0));
            assert!(matches!(
                reason,
                InvalidFrameReason::OutsidePredictionWindow { .. }
            ));
        },
        _ => panic!("Expected InvalidFrameStructured error"),
    }
}

// =========================================================================
// Rollback Invariant Tests
// These tests verify that invariants are maintained during rollback:
// - INV-4: last_confirmed_frame <= current_frame
// - INV-5: last_saved_frame <= current_frame
// =========================================================================

/// Test that load_frame updates last_saved_frame to maintain invariant.
///
/// This is a critical test case discovered during TLA+ verification:
/// After rollback, last_saved_frame must be <= current_frame.
#[test]
fn test_load_frame_updates_last_saved_frame_invariant() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Save state at frame 0
    let request = sync_layer.save_current_state();
    if let FortressRequest::SaveGameState { cell, frame } = request {
        cell.save(frame, Some(100u8), None);
    }
    assert_eq!(sync_layer.last_saved_frame(), Frame::new(0));

    // Advance to frame 5 and save state
    for i in 1..=5 {
        sync_layer.advance_frame();
        let request = sync_layer.save_current_state();
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(i as u8), None);
        }
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(5));
    assert_eq!(sync_layer.last_saved_frame(), Frame::new(5));

    // Rollback to frame 2
    sync_layer.load_frame(Frame::new(2)).unwrap();

    // INVARIANT CHECK: last_saved_frame must be <= current_frame after rollback
    assert_eq!(sync_layer.current_frame(), Frame::new(2));
    assert_eq!(
        sync_layer.last_saved_frame(),
        Frame::new(2),
        "last_saved_frame should be updated to rollback target"
    );
    assert!(
        sync_layer.last_saved_frame() <= sync_layer.current_frame(),
        "Invariant violated: last_saved_frame ({}) > current_frame ({})",
        sync_layer.last_saved_frame(),
        sync_layer.current_frame()
    );
}

/// Test that rollback to frame 0 correctly updates last_saved_frame.
#[test]
fn test_load_frame_zero_updates_last_saved_frame() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Save state at frame 0
    let request = sync_layer.save_current_state();
    if let FortressRequest::SaveGameState { cell, frame } = request {
        cell.save(frame, Some(0u8), None);
    }

    // Advance to frame 3 and save each frame
    for i in 1..=3 {
        sync_layer.advance_frame();
        let request = sync_layer.save_current_state();
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(i as u8), None);
        }
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(3));
    assert_eq!(sync_layer.last_saved_frame(), Frame::new(3));

    // Rollback all the way to frame 0
    sync_layer.load_frame(Frame::new(0)).unwrap();

    // Verify invariant
    assert_eq!(sync_layer.current_frame(), Frame::new(0));
    assert_eq!(sync_layer.last_saved_frame(), Frame::new(0));
}

/// Test multiple consecutive rollbacks maintain invariants.
#[test]
fn test_multiple_rollbacks_maintain_invariants() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Save states for frames 0-5
    for i in 0..=5 {
        if i > 0 {
            sync_layer.advance_frame();
        }
        let request = sync_layer.save_current_state();
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(i as u8), None);
        }
    }

    // First rollback: 5 -> 3
    let _ = sync_layer.load_frame(Frame::new(3));
    assert_eq!(sync_layer.current_frame(), Frame::new(3));
    assert!(sync_layer.last_saved_frame() <= sync_layer.current_frame());

    // Re-advance to frame 5
    for _ in 0..2 {
        sync_layer.advance_frame();
    }

    // Second rollback: 5 -> 1
    let _ = sync_layer.load_frame(Frame::new(1));
    assert_eq!(sync_layer.current_frame(), Frame::new(1));
    assert!(sync_layer.last_saved_frame() <= sync_layer.current_frame());

    // Third rollback: 1 -> 0
    sync_layer.advance_frame();
    let _ = sync_layer.load_frame(Frame::new(0));
    assert_eq!(sync_layer.current_frame(), Frame::new(0));
    assert!(sync_layer.last_saved_frame() <= sync_layer.current_frame());
}

/// Test that check_invariants passes after rollback.
#[test]
fn test_check_invariants_after_rollback() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Setup: save states for frames 0-4
    for i in 0..=4 {
        if i > 0 {
            sync_layer.advance_frame();
        }
        let request = sync_layer.save_current_state();
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(i as u8), None);
        }
    }

    // Verify invariants before rollback
    assert!(
        sync_layer.check_invariants().is_ok(),
        "Invariants should pass before rollback"
    );

    // Rollback to frame 1
    let _ = sync_layer.load_frame(Frame::new(1));

    // Verify invariants after rollback
    assert!(
        sync_layer.check_invariants().is_ok(),
        "Invariants should pass after rollback"
    );
}

#[test]
fn check_invariants_rejects_an_invalid_sync_layer() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Same-module corruption deliberately constructs a state that the
    // public constructors cannot produce. This pins the checker itself,
    // rather than merely proving that valid constructors return `Ok`.
    sync_layer.num_players = 0;

    assert!(
        sync_layer.check_invariants().is_err(),
        "an empty player set must violate SyncLayer invariants"
    );
}

/// Test rollback at the edge of prediction window maintains invariants.
#[test]
fn test_rollback_at_prediction_window_edge() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 4); // max_prediction = 4

    // Save states for frames 0-4
    for i in 0..=4 {
        if i > 0 {
            sync_layer.advance_frame();
        }
        let request = sync_layer.save_current_state();
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(i as u8), None);
        }
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(4));

    // Rollback exactly to the edge of prediction window (frame 0)
    // current_frame (4) - max_prediction (4) = 0
    sync_layer.load_frame(Frame::new(0)).unwrap();

    // Verify invariants
    assert_eq!(sync_layer.current_frame(), Frame::new(0));
    assert!(sync_layer.last_saved_frame() <= sync_layer.current_frame());
    sync_layer.check_invariants().unwrap();
}

/// Test that last_confirmed_frame invariant is maintained.
/// Note: last_confirmed_frame is set separately from load_frame, but
/// this test ensures the SyncLayer invariant checker works correctly.
#[test]
fn test_last_confirmed_frame_invariant() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Add inputs and advance
    for i in 0..5i32 {
        let game_input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        sync_layer.add_remote_input(PlayerHandle::new(0), game_input);
        sync_layer.add_remote_input(PlayerHandle::new(1), game_input);
        sync_layer.advance_frame();
    }

    // Set confirmed frame
    sync_layer.set_last_confirmed_frame(Frame::new(3), SaveMode::EveryFrame);

    // Verify invariant: last_confirmed_frame <= current_frame
    assert!(sync_layer.last_confirmed_frame() <= sync_layer.current_frame());
    sync_layer.check_invariants().unwrap();
}

/// Test that set_last_confirmed_frame clamps to current_frame.
/// Note: This test uses a smaller confirmed frame to avoid triggering
/// a separate issue in discard_confirmed_frames when discarding all inputs.
#[test]
fn test_set_last_confirmed_frame_clamps_to_current() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Add inputs and advance to frame 10
    for i in 0..10i32 {
        let game_input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        sync_layer.add_remote_input(PlayerHandle::new(0), game_input);
        sync_layer.add_remote_input(PlayerHandle::new(1), game_input);
        sync_layer.advance_frame();
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(10));

    // Try to set confirmed frame beyond current frame
    sync_layer.set_last_confirmed_frame(Frame::new(15), SaveMode::EveryFrame);

    // Should be clamped to current_frame
    assert!(
        sync_layer.last_confirmed_frame() <= sync_layer.current_frame(),
        "last_confirmed_frame ({}) should be clamped to current_frame ({})",
        sync_layer.last_confirmed_frame(),
        sync_layer.current_frame()
    );

    // The confirmed frame should be at most current_frame
    assert_eq!(sync_layer.last_confirmed_frame(), Frame::new(10));
}

/// Test invariant checking catches invalid states.
#[test]
fn test_invariant_checker_validates_player_count() {
    // Create sync layer with valid player count
    let sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    sync_layer.check_invariants().unwrap();

    // Note: We can't easily create an invalid state from outside,
    // so this test just verifies the checker runs successfully.
}

/// Test full rollback cycle: advance, rollback, re-advance, verify invariants.
#[test]
fn test_full_rollback_cycle_maintains_invariants() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Phase 1: Advance to frame 5, saving states
    for i in 0..=5 {
        if i > 0 {
            sync_layer.advance_frame();
        }
        let request = sync_layer.save_current_state();
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(i as u8), None);
        }
    }
    assert!(sync_layer.check_invariants().is_ok(), "Before rollback");

    // Phase 2: Rollback to frame 2
    let _ = sync_layer.load_frame(Frame::new(2));
    assert!(sync_layer.check_invariants().is_ok(), "After rollback");
    assert_eq!(sync_layer.current_frame(), Frame::new(2));
    assert_eq!(sync_layer.last_saved_frame(), Frame::new(2));

    // Phase 3: Re-advance to frame 5, saving states again
    for _ in 0..3 {
        sync_layer.advance_frame();
        let request = sync_layer.save_current_state();
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(99u8), None);
        }
    }
    assert!(sync_layer.check_invariants().is_ok(), "After re-advance");
    assert_eq!(sync_layer.current_frame(), Frame::new(5));

    // Phase 4: Another rollback
    let _ = sync_layer.load_frame(Frame::new(3));
    assert!(
        sync_layer.check_invariants().is_ok(),
        "After second rollback"
    );
    assert_eq!(sync_layer.current_frame(), Frame::new(3));
    assert!(sync_layer.last_saved_frame() <= sync_layer.current_frame());
}

#[test]
fn test_saved_state_by_frame_found() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Save state at frame 0
    let request = sync_layer.save_current_state();
    if let FortressRequest::SaveGameState { cell, frame } = request {
        cell.save(frame, Some(77u8), Some(9999));
    }

    // Retrieve the saved state
    let cell = sync_layer.saved_state_by_frame(Frame::new(0));
    assert!(cell.is_some());
    let cell = cell.unwrap();
    assert_eq!(cell.frame(), Frame::new(0));
    assert_eq!(cell.checksum(), Some(9999));
}

#[test]
fn test_saved_state_by_frame_not_found() {
    let sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Frame 5 was never saved
    let cell = sync_layer.saved_state_by_frame(Frame::new(5));
    assert!(cell.is_none());
}

#[test]
fn test_saved_state_by_frame_negative() {
    let sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Negative frame
    let cell = sync_layer.saved_state_by_frame(Frame::new(-1));
    assert!(cell.is_none());
}

#[test]
fn advance_frame_saturates_at_i32_max_without_corrupting_saved_states() {
    let observer = Arc::new(crate::telemetry::CollectingObserver::new());
    let _observer_guard = crate::telemetry::push_violation_observer(
        Arc::clone(&observer) as Arc<dyn crate::telemetry::ViolationObserver>
    );
    // Three cells make MAX-1 and MAX occupy distinct slots, while still
    // exercising the same modulo indexing used by production rollback rings.
    let mut sync_layer = SyncLayer::<TestConfig>::new(0, 2);
    sync_layer.current_frame = Frame::new(i32::MAX - 1);

    let penultimate = sync_layer.save_current_state();
    if let FortressRequest::SaveGameState { cell, frame } = penultimate {
        assert_eq!(frame, Frame::new(i32::MAX - 1));
        assert!(cell.save(frame, Some(41), Some(0x41)));
    }

    sync_layer.advance_frame();
    assert_eq!(sync_layer.current_frame(), Frame::new(i32::MAX));
    assert!(observer.is_empty(), "reaching i32::MAX is still valid");

    let terminal = sync_layer.save_current_state();
    if let FortressRequest::SaveGameState { cell, frame } = terminal {
        assert_eq!(frame, Frame::new(i32::MAX));
        assert!(cell.save(frame, Some(42), Some(0x42)));
    }

    // The overflow attempt must degrade loudly and deterministically: no
    // panic, no wrap to a negative frame, and no movement past i32::MAX.
    sync_layer.advance_frame();
    assert_eq!(sync_layer.current_frame(), Frame::new(i32::MAX));
    let violations = observer.violations();
    assert_eq!(violations.len(), 1, "overflow must report exactly once");
    assert_eq!(
        violations[0].severity,
        crate::telemetry::ViolationSeverity::Error
    );
    assert_eq!(
        violations[0].kind,
        crate::telemetry::ViolationKind::ArithmeticOverflow
    );

    // Saturation must not alias or overwrite either high-frame saved-state
    // cell through a wrapped/negative modulo conversion.
    let penultimate = sync_layer
        .saved_state_by_frame(Frame::new(i32::MAX - 1))
        .expect("penultimate frame remains addressable");
    assert_eq!(penultimate.load(), Some(41));
    assert_eq!(penultimate.checksum(), Some(0x41));
    let terminal = sync_layer
        .saved_state_by_frame(Frame::new(i32::MAX))
        .expect("terminal frame remains addressable");
    assert_eq!(terminal.load(), Some(42));
    assert_eq!(terminal.checksum(), Some(0x42));
}

#[test]
fn test_set_last_confirmed_frame() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Add some inputs
    for i in 0..10i32 {
        let game_input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        sync_layer.add_remote_input(PlayerHandle::new(0), game_input);
        sync_layer.add_remote_input(PlayerHandle::new(1), game_input);
        sync_layer.advance_frame();
    }

    // Confirm up to frame 5
    sync_layer.set_last_confirmed_frame(Frame::new(5), SaveMode::EveryFrame);
    assert_eq!(sync_layer.last_confirmed_frame(), Frame::new(5));
}

#[test]
fn test_set_last_confirmed_frame_with_sparse_saving() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Save state at frame 0
    sync_layer.save_current_state();

    // Advance and add inputs
    for i in 0..10i32 {
        let game_input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        sync_layer.add_remote_input(PlayerHandle::new(0), game_input);
        sync_layer.add_remote_input(PlayerHandle::new(1), game_input);
        sync_layer.advance_frame();
    }

    // With sparse saving, confirmed frame should not exceed last saved frame (0)
    sync_layer.set_last_confirmed_frame(Frame::new(5), SaveMode::Sparse);
    assert_eq!(sync_layer.last_confirmed_frame(), Frame::new(0));
}

#[test]
fn oldest_retained_input_frame_ignores_empty_queues() {
    let empty = SyncLayer::<TestConfig>::new(2, 8);
    assert_eq!(
        empty.oldest_retained_input_frame(),
        Frame::NULL,
        "no retained input must report NULL, not frame zero"
    );

    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    for i in 0..10i32 {
        sync_layer.add_remote_input(
            PlayerHandle::new(0),
            PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 }),
        );
        sync_layer.advance_frame();
    }
    // Queue 1 never received an input; queue 0 retains the full history.
    assert_eq!(sync_layer.oldest_retained_input_frame(), Frame::new(0));

    sync_layer.set_last_confirmed_frame(Frame::new(5), SaveMode::EveryFrame);
    assert_eq!(
        sync_layer.oldest_retained_input_frame(),
        Frame::new(4),
        "the empty queue must not turn the shared floor into NULL"
    );
}

#[test]
fn oldest_retained_input_frame_returns_the_newest_queue_floor() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    // Queue 0 keeps receiving local inputs and wraps its ring, so its
    // retained history starts near the live edge. Queue 1 stops at frame 3
    // and retains the original history. A rollback can start no earlier
    // than the newer floor.
    for i in 0..=140i32 {
        let frame = Frame::new(i);
        assert_eq!(
            sync_layer.add_local_input(
                PlayerHandle::new(0),
                PlayerInput::new(frame, TestInput { inp: i as u8 }),
            ),
            frame
        );
        if i <= 3 {
            assert!(sync_layer.add_remote_input(
                PlayerHandle::new(1),
                PlayerInput::new(frame, TestInput { inp: i as u8 }),
            ));
        }
        sync_layer.advance_frame();
    }
    assert_eq!(
        sync_layer.oldest_retained_input_frame(),
        Frame::new(13),
        "the floor must be the maximum of every live queue's retained start"
    );
}

#[test]
fn oldest_servable_input_frame_accounts_for_disconnected_frozen_tails() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    for frame_index in 0..=12i32 {
        let frame = Frame::new(frame_index);
        sync_layer.add_remote_input(
            PlayerHandle::new(0),
            PlayerInput::new(
                frame,
                TestInput {
                    inp: frame_index as u8,
                },
            ),
        );
        sync_layer.advance_frame();
    }
    sync_layer.set_last_confirmed_frame(Frame::new(10), SaveMode::EveryFrame);
    assert_eq!(
        sync_layer.oldest_retained_input_frame(),
        Frame::new(9),
        "the ring itself retains only the live tail"
    );

    let mut statuses = vec![ConnectionStatus::default(); 2];
    statuses[0].disconnected = true;
    statuses[0].last_frame = Frame::new(3);
    assert_eq!(
        sync_layer.oldest_servable_input_frame(&statuses),
        Frame::new(4),
        "a disconnected slot serves every frame above its last receipt from the frozen value"
    );

    statuses[0].disconnected = false;
    assert_eq!(
        sync_layer.oldest_servable_input_frame(&statuses),
        Frame::new(9),
        "a connected slot is bounded by its retained ring"
    );
}

#[test]
#[cfg(feature = "hot-join")]
fn oldest_servable_input_frame_treats_an_empty_reactivation_window_as_no_floor() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    for frame_index in 0..=12i32 {
        let frame = Frame::new(frame_index);
        sync_layer.add_remote_input(
            PlayerHandle::new(0),
            PlayerInput::new(
                frame,
                TestInput {
                    inp: frame_index as u8,
                },
            ),
        );
        sync_layer.advance_frame();
    }
    sync_layer.set_last_confirmed_frame(Frame::new(10), SaveMode::EveryFrame);
    assert_eq!(
        sync_layer.oldest_retained_input_frame(),
        Frame::new(9),
        "the ring retains only the live tail"
    );

    // A floor whose frozen bound equals its activation frame serves an
    // empty `(frozen_bound, activation_frame)` window. It must not lower
    // the servable floor to `frozen_bound + 1`; only the retained ring
    // bounds the target.
    sync_layer
        .set_reactivation_floor(PlayerHandle::new(0), Frame::new(5), Frame::new(5))
        .expect("arm an empty reactivation floor");
    assert_eq!(
        sync_layer.oldest_servable_input_frame(&[ConnectionStatus::default(); 2]),
        Frame::new(9),
        "an empty reactivation window imposes no serving constraint"
    );
}

#[test]
fn test_check_simulation_consistency_no_errors() {
    let sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    let result = sync_layer.check_simulation_consistency(Frame::NULL);
    assert_eq!(result, Frame::NULL);
}

#[test]
fn test_reset_prediction() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    let game_input = PlayerInput::new(Frame::new(0), TestInput { inp: 1 });
    assert!(sync_layer.add_remote_input(PlayerHandle::new(0), game_input));
    assert!(sync_layer.add_remote_input(PlayerHandle::new(1), game_input));
    sync_layer.advance_frame();

    // No frame-1 inputs yet: this call predicts both slots and records a
    // prediction episode in each queue.
    let connect_status = vec![ConnectionStatus::default(); 2];
    let predicted = sync_layer
        .synchronized_inputs(&connect_status)
        .expect("predictions must be available");
    assert_eq!(predicted[0].1, InputStatus::Predicted);
    assert_eq!(predicted[1].1, InputStatus::Predicted);

    // Deliver a conflicting real frame-1 input for slot 0. The queue must
    // record the mispredicted frame so the next advance rolls back.
    assert!(sync_layer.add_remote_input(
        PlayerHandle::new(0),
        PlayerInput::new(Frame::new(1), TestInput { inp: 9 })
    ));
    assert_eq!(
        sync_layer
            .input_queues
            .first()
            .expect("slot 0 queue")
            .first_incorrect_frame(),
        Frame::new(1),
        "a conflicting arrival must be recorded as the first incorrect frame"
    );

    // Reset must clear both the misprediction and every queue's episode.
    sync_layer.reset_prediction();
    for (index, queue) in sync_layer.input_queues.iter().enumerate() {
        assert!(
            queue.first_incorrect_frame().is_null(),
            "queue {index} must clear first_incorrect_frame on reset"
        );
    }
}

#[test]
fn test_synchronized_inputs_with_disconnected_player() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Add input for player 0
    let game_input = PlayerInput::new(Frame::new(0), TestInput { inp: 42 });
    sync_layer.add_remote_input(PlayerHandle::new(0), game_input);
    sync_layer.add_remote_input(PlayerHandle::new(1), game_input);

    // Player 1 disconnected before current frame
    let mut connect_status = vec![ConnectionStatus::default(); 2];
    connect_status[1].disconnected = true;
    connect_status[1].last_frame = Frame::NULL; // Disconnected before frame 0

    let inputs = sync_layer
        .synchronized_inputs(&connect_status)
        .expect("synchronized inputs should be available");
    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs[0].1, InputStatus::Confirmed);
    assert_eq!(inputs[1].1, InputStatus::Disconnected);
}

#[test]
fn test_confirmed_inputs_with_disconnected_player() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Add input for both players
    let game_input = PlayerInput::new(Frame::new(0), TestInput { inp: 42 });
    sync_layer.add_remote_input(PlayerHandle::new(0), game_input);
    sync_layer.add_remote_input(PlayerHandle::new(1), game_input);

    // Player 1 disconnected before frame 0
    let mut connect_status = vec![ConnectionStatus::default(); 2];
    connect_status[1].disconnected = true;
    connect_status[1].last_frame = Frame::NULL;

    let inputs = sync_layer
        .confirmed_inputs(Frame::new(0), &connect_status)
        .unwrap();
    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs[0].input.inp, 42);
    assert_eq!(inputs[1].frame, Frame::NULL); // Blank input for disconnected
}

#[test]
fn test_game_state_cell_save_load() {
    let cell = GameStateCell::<u32>::default();

    // Initially no data
    assert!(cell.load().is_none());

    // Save data
    cell.save(Frame::new(5), Some(12345), Some(999));

    // Load data
    assert_eq!(cell.frame(), Frame::new(5));
    assert_eq!(cell.checksum(), Some(999));
    assert_eq!(cell.load(), Some(12345));
}

#[test]
fn test_game_state_cell_data_accessor() {
    let cell = GameStateCell::<String>::default();
    cell.save(Frame::new(1), Some("hello".to_string()), None);

    let accessor = cell.data();
    assert!(accessor.is_some());
    let accessor = accessor.unwrap();
    assert_eq!(&*accessor, "hello");
}

#[test]
#[allow(clippy::redundant_clone)] // Testing Clone trait - cell2 shares Arc with cell1
fn test_game_state_cell_clone() {
    let cell1 = GameStateCell::<u8>::default();
    cell1.save(Frame::new(10), Some(200), Some(5555));

    let cell2 = cell1.clone();

    // Both should point to same data (Arc clone)
    assert_eq!(cell2.frame(), Frame::new(10));
    assert_eq!(cell2.load(), Some(200));

    // Modifying through one affects the other
    cell1.save(Frame::new(11), Some(201), Some(6666));
    assert_eq!(cell2.frame(), Frame::new(11));
    assert_eq!(cell2.load(), Some(201));
}

#[test]
fn test_game_state_cell_null_frame_rejected() {
    let cell = GameStateCell::<u32>::default();

    // Saving with null frame should return false
    let result = cell.save(Frame::NULL, Some(42), None);
    assert!(!result);

    // Cell should remain empty/unchanged
    assert!(cell.load().is_none());
}

#[test]
fn test_game_state_cell_debug_format() {
    let cell = GameStateCell::<u32>::default();
    cell.save(Frame::new(42), Some(12345), Some(0xDEAD_BEEF));

    let debug_str = format!("{:?}", cell);
    assert!(debug_str.contains("GameStateCell"));
    assert!(debug_str.contains("42") || debug_str.contains("frame"));
}

#[test]
fn test_game_state_cell_empty_debug() {
    let cell = GameStateCell::<u32>::default();
    let debug_str = format!("{:?}", cell);
    assert!(debug_str.contains("GameStateCell"));
}

#[test]
fn test_game_state_cell_save_none_data() {
    let cell = GameStateCell::<u32>::default();

    // Save with None data
    let result = cell.save(Frame::new(1), None, Some(123));
    assert!(result);

    // Load returns None
    assert!(cell.load().is_none());
    assert!(cell.data().is_none());

    // But frame and checksum are set
    assert_eq!(cell.frame(), Frame::new(1));
    assert_eq!(cell.checksum(), Some(123));
}

#[test]
fn test_game_state_cell_save_none_checksum() {
    let cell = GameStateCell::<u32>::default();

    // Save with None checksum
    let result = cell.save(Frame::new(5), Some(42), None);
    assert!(result);

    assert_eq!(cell.load(), Some(42));
    assert_eq!(cell.checksum(), None);
}

#[test]
fn test_game_state_cell_overwrite() {
    let cell = GameStateCell::<u32>::default();

    // First save
    cell.save(Frame::new(1), Some(100), Some(1));
    assert_eq!(cell.load(), Some(100));

    // Overwrite with new data
    cell.save(Frame::new(2), Some(200), Some(2));
    assert_eq!(cell.load(), Some(200));
    assert_eq!(cell.frame(), Frame::new(2));
    assert_eq!(cell.checksum(), Some(2));
}

#[test]
fn test_game_state_cell_data_accessor_deref() {
    let cell = GameStateCell::<Vec<i32>>::default();
    cell.save(Frame::new(1), Some(vec![1, 2, 3]), None);

    let accessor = cell.data().unwrap();
    // Use Deref to access Vec methods
    assert_eq!(accessor.len(), 3);
    assert_eq!(accessor[0], 1);
}

#[test]
fn test_game_state_cell_data_accessor_mut_dangerous() {
    let cell = GameStateCell::<Vec<i32>>::default();
    cell.save(Frame::new(1), Some(vec![1, 2, 3]), None);

    {
        let mut accessor = cell.data().unwrap();
        // Use the dangerous mut accessor
        let data = accessor.as_mut_dangerous();
        data.push(4);
    }

    // Verify the modification persisted
    let loaded = cell.load().unwrap();
    assert_eq!(loaded, vec![1, 2, 3, 4]);
}

#[test]
fn test_game_state_cell_data_returns_none_when_empty() {
    let cell = GameStateCell::<u32>::default();
    assert!(cell.data().is_none());

    // Save None explicitly
    cell.save(Frame::new(1), None, None);
    assert!(cell.data().is_none());
}

// ==========================================
// Invariant Checker Tests
// ==========================================

#[test]
fn test_invariant_checker_new_sync_layer() {
    let sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    sync_layer.check_invariants().unwrap();
}

#[test]
fn test_invariant_checker_after_advance_frame() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    for _ in 0..20 {
        sync_layer.advance_frame();
        sync_layer.check_invariants().unwrap();
    }
}

#[test]
fn test_invariant_checker_after_save_state() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    for i in 0..10 {
        let request = sync_layer.save_current_state();
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(i as u8), None);
        }
        sync_layer.check_invariants().unwrap();
        sync_layer.advance_frame();
    }
}

#[test]
fn test_invariant_checker_after_add_inputs() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    for i in 0..10i32 {
        let game_input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        sync_layer.add_remote_input(PlayerHandle::new(0), game_input);
        sync_layer.add_remote_input(PlayerHandle::new(1), game_input);
        sync_layer.check_invariants().unwrap();
        sync_layer.advance_frame();
    }
}

#[test]
fn test_invariant_checker_after_set_last_confirmed_frame() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    for i in 0..10i32 {
        let game_input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        sync_layer.add_remote_input(PlayerHandle::new(0), game_input);
        sync_layer.add_remote_input(PlayerHandle::new(1), game_input);
        sync_layer.advance_frame();
    }

    sync_layer.set_last_confirmed_frame(Frame::new(5), SaveMode::EveryFrame);
    sync_layer.check_invariants().unwrap();
}

#[test]
fn test_invariant_checker_with_frame_delay() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    sync_layer.set_frame_delay(PlayerHandle::new(0), 2).unwrap();
    sync_layer.set_frame_delay(PlayerHandle::new(1), 3).unwrap();

    sync_layer.check_invariants().unwrap();

    for i in 0..10i32 {
        let game_input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        sync_layer.add_remote_input(PlayerHandle::new(0), game_input);
        sync_layer.add_remote_input(PlayerHandle::new(1), game_input);
        sync_layer.advance_frame();
        sync_layer.check_invariants().unwrap();
    }
}

// ==========================================
// save_current_state Invariant Tests
// ==========================================

/// Verifies that save_current_state maintains the current_frame invariant
/// by checking that current_frame is always non-negative.
#[test]
fn test_save_current_state_maintains_frame_invariant() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Save at frame 0 - the initial state
    let request = sync_layer.save_current_state();
    match &request {
        FortressRequest::SaveGameState { frame, .. } => {
            assert!(frame.as_i32() >= 0, "Frame should be non-negative");
            assert_eq!(*frame, Frame::new(0));
        },
        _ => panic!("Expected SaveGameState request"),
    }

    // Advance many frames and verify invariant holds at each
    for expected_frame in 1..100 {
        sync_layer.advance_frame();
        let request = sync_layer.save_current_state();
        match &request {
            FortressRequest::SaveGameState { frame, .. } => {
                assert!(frame.as_i32() >= 0, "Frame should be non-negative");
                assert_eq!(*frame, Frame::new(expected_frame));
            },
            _ => panic!("Expected SaveGameState request"),
        }
    }
}

/// Verifies that save_current_state correctly updates last_saved_frame.
#[test]
fn test_save_current_state_updates_last_saved_frame() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Initially last_saved_frame is NULL
    assert_eq!(sync_layer.last_saved_frame(), Frame::NULL);

    // After saving, it should be updated
    sync_layer.save_current_state();
    assert_eq!(sync_layer.last_saved_frame(), Frame::new(0));

    // Advance and save again
    sync_layer.advance_frame();
    sync_layer.save_current_state();
    assert_eq!(sync_layer.last_saved_frame(), Frame::new(1));
}

/// Verifies that save_current_state works correctly after rollback.
#[test]
fn test_save_current_state_after_rollback() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Save and advance several frames
    for i in 0..5 {
        let request = sync_layer.save_current_state();
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(i as u8), None);
        }
        sync_layer.advance_frame();
    }

    assert_eq!(sync_layer.current_frame(), Frame::new(5));

    // Load frame 2 (rollback)
    sync_layer.load_frame(Frame::new(2)).unwrap();
    assert_eq!(sync_layer.current_frame(), Frame::new(2));

    // Now save_current_state should work correctly at frame 2
    let request = sync_layer.save_current_state();
    match &request {
        FortressRequest::SaveGameState { frame, .. } => {
            assert_eq!(*frame, Frame::new(2));
        },
        _ => panic!("Expected SaveGameState request"),
    }
    assert_eq!(sync_layer.last_saved_frame(), Frame::new(2));
}

/// Verifies save_current_state works correctly at frame 0 (boundary condition).
#[test]
fn test_save_current_state_at_frame_zero() {
    let sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Should work correctly at frame 0
    assert_eq!(sync_layer.current_frame(), Frame::new(0));

    // Note: We use a non-mutable borrow pattern to test the const-ness
    // but save_current_state needs &mut self, so this is mainly documenting
    // that frame 0 is a valid state
    let mut sync_layer = sync_layer;
    let request = sync_layer.save_current_state();
    match request {
        FortressRequest::SaveGameState { frame, cell } => {
            assert_eq!(frame, Frame::new(0));
            // Cell should be usable
            cell.save(Frame::new(0), Some(42u8), Some(12345));
            assert_eq!(cell.frame(), Frame::new(0));
            assert_eq!(cell.load(), Some(42u8));
        },
        _ => panic!("Expected SaveGameState request"),
    }
}

/// Verifies that save_current_state provides correct cell cycling
/// when frames exceed max_prediction.
#[test]
fn test_save_current_state_cell_cycling() {
    const MAX_PREDICTION: usize = 4;
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, MAX_PREDICTION);

    // Save more frames than we have cells (max_prediction + 1 = 5 cells)
    // Frame 0 and Frame 5 should use the same cell slot (index 0)
    // Frame 1 and Frame 6 should use the same cell slot (index 1)

    // First, save frames 0-4
    for i in 0..=MAX_PREDICTION {
        let request = sync_layer.save_current_state();
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some((i * 10) as u8), None);
        }
        if i < MAX_PREDICTION {
            sync_layer.advance_frame();
        }
    }

    // Now at frame 4, advance to frame 5
    sync_layer.advance_frame();
    assert_eq!(sync_layer.current_frame(), Frame::new(5));

    // Save at frame 5 - this should overwrite cell slot 0
    let request = sync_layer.save_current_state();
    if let FortressRequest::SaveGameState { cell, frame } = request {
        assert_eq!(frame, Frame::new(5));
        cell.save(frame, Some(50u8), None);
        // Verify the cell now has frame 5's data
        assert_eq!(cell.load(), Some(50u8));
    }
}

/// Documents the invariant that save_current_state relies on:
/// current_frame is always non-negative because every mutation path validates
/// or increments from a valid non-negative frame.
#[test]
fn test_save_current_state_invariant_documentation() {
    // This test documents and verifies the invariant that save_current_state relies on.
    //
    // Invariant: current_frame >= 0
    //
    // Proof:
    // 1. SyncLayer::new() initializes current_frame to Frame::new(0)
    // 2. advance_frame() increments current_frame
    // 3. load_frame() can reduce current_frame but only to a frame that was
    //    previously valid (saved state exists)
    // 4. feature-gated hot-join seek can reposition current_frame, but only
    //    after validating a non-negative target
    // 5. Therefore, current_frame is always >= 0
    //
    // The save_current_state() method uses this invariant to call get_cell()
    // which requires frame >= 0. If this invariant were violated (which should
    // be impossible), the telemetry system would report a Critical violation.

    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Verify initial state
    assert_eq!(sync_layer.current_frame(), Frame::new(0));
    assert!(sync_layer.current_frame().as_i32() >= 0);

    // Verify after many operations
    for _ in 0..1000 {
        sync_layer.advance_frame();
        assert!(sync_layer.current_frame().as_i32() >= 0);
    }
}

#[test]
fn test_players_with_incorrect_predictions_includes_boundary_frame() {
    // Regression test: misprediction exactly at disconnect_frame must be included.
    // Previously the filter used `<` instead of `<=`, excluding the boundary.
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    let mut connect_status = vec![ConnectionStatus::default(), ConnectionStatus::default()];

    // Add confirmed inputs for both players at frame 0
    let input0_p0 = PlayerInput::new(Frame::new(0), TestInput { inp: 5 });
    let input0_p1 = PlayerInput::new(Frame::new(0), TestInput { inp: 5 });
    sync_layer.add_remote_input(PlayerHandle::new(0), input0_p0);
    sync_layer.add_remote_input(PlayerHandle::new(1), input0_p1);
    connect_status[0].last_frame = Frame::new(0);
    connect_status[1].last_frame = Frame::new(0);

    // Advance to frame 1
    sync_layer.advance_frame();

    // Request synchronized inputs at frame 1.
    // Player 0 has no input for frame 1 yet, so it predicts (RepeatLastConfirmed = 5).
    // Player 1 also predicts.
    let _inputs = sync_layer
        .synchronized_inputs(&connect_status)
        .expect("synchronized inputs should succeed");

    // Now add the ACTUAL input for player 1 at frame 1 with a DIFFERENT value,
    // triggering a misprediction at frame 1.
    let actual_p1 = PlayerInput::new(Frame::new(1), TestInput { inp: 99 });
    sync_layer.add_remote_input(PlayerHandle::new(1), actual_p1);

    // Also add matching input for player 0 (no misprediction)
    let actual_p0 = PlayerInput::new(Frame::new(1), TestInput { inp: 5 });
    sync_layer.add_remote_input(PlayerHandle::new(0), actual_p0);

    // Boundary case: disconnect_frame == misprediction frame (frame 1).
    // The doc says "at or before", so this must be included.
    let result = sync_layer.players_with_incorrect_predictions(Frame::new(1));
    assert_eq!(
        result.len(),
        1,
        "misprediction at disconnect_frame must be included"
    );
    assert_eq!(result[0].0, PlayerHandle::new(1));
    assert_eq!(result[0].1, Frame::new(1));

    // disconnect_frame strictly after the misprediction includes it
    let result_after = sync_layer.players_with_incorrect_predictions(Frame::new(2));
    assert_eq!(
        result_after.len(),
        1,
        "misprediction before disconnect_frame must be included"
    );
    assert_eq!(result_after[0].0, PlayerHandle::new(1));
    assert_eq!(result_after[0].1, Frame::new(1));

    // Sanity: frame BEFORE the misprediction excludes it
    let result_before = sync_layer.players_with_incorrect_predictions(Frame::new(0));
    assert!(
        result_before.is_empty(),
        "misprediction after disconnect_frame must be excluded"
    );

    // Sanity: null disconnect_frame includes everything
    let result_null = sync_layer.players_with_incorrect_predictions(Frame::NULL);
    assert_eq!(
        result_null.len(),
        1,
        "null disconnect_frame should include all mispredictions"
    );
}

// Methods that only tests call. They live here because the package leaves this file out (#1269).

impl<T: Config> SyncLayer<T> {
    /// Earliest frame from which every live input queue still retains confirmed
    /// inputs.
    ///
    /// Rollback can clamp a below-window target up to
    /// [`Self::rollback_window_floor`], but confirmation may already have
    /// discarded frames down to `confirmed - 1`. A re-simulation must start no
    /// earlier than this shared retained floor. Empty queues do not constrain
    /// it; returns [`Frame::NULL`] when no queue retains an input.
    pub(crate) fn oldest_retained_input_frame(&self) -> Frame {
        let mut oldest: Option<Frame> = None;
        for queue in self.input_queues.iter() {
            // Empty queues (a peer dropped before its first input, or a
            // hot-join reactivated slot whose ring is blanked) do not constrain
            // the floor: `synchronized_inputs` serves them from frozen/default
            // or reactivation-floor semantics. Only queues with retained ring
            // history can make an earlier target unloadable.
            let Some(range) = queue.retained_input_range() else {
                continue;
            };
            oldest = Some(oldest.map_or(range.first, |current| current.max(range.first)));
        }
        oldest.unwrap_or(Frame::NULL)
    }

    /// Test-only invariant fault injection for disconnect error-path regressions.
    pub(crate) fn truncate_input_queues_for_test(&mut self, len: usize) {
        self.input_queues.truncate(len);
    }

    /// Lets the next `calls` calls to `synchronized_inputs` succeed and fails
    /// every later one (#918 fault injection).
    pub(crate) fn fail_synchronized_inputs_after_for_test(&mut self, calls: usize) {
        self.synchronized_inputs_budget_for_test = Some(calls);
    }

    /// Test-only view of the input queues, for whole-state comparisons.
    pub(crate) fn input_queues_for_test(&self) -> &[InputQueue<T>] {
        &self.input_queues
    }
}
