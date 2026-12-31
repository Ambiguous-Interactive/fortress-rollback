//! Hot-join feature tests for `SyncLayer`.
//!
//! Moved out of `sync_layer/mod.rs` as a behavior-preserving module split
//! (#593). The module path is unchanged.

use super::*;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Debug)]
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

/// White-box helper: is the given player's queue frozen?
fn queue_frozen(sync_layer: &SyncLayer<TestConfig>, handle: usize) -> bool {
    sync_layer
        .input_queues
        .get(handle)
        .expect("queue should exist")
        .is_frozen()
}

/// Test 8: `reactivate_player_at_frame` resets ONLY the target queue;
/// invalid handle errors.
#[test]
fn reactivate_player_at_frame_resets_only_target() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    // Give both queues some state via remote inputs.
    for i in 0..3i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        sync_layer.add_remote_input(PlayerHandle::new(0), input);
        sync_layer.add_remote_input(PlayerHandle::new(1), input);
    }

    // Freeze player 0 so we can observe reactivation unfreezing it, and
    // capture player 1's queue markers to prove they are untouched.
    sync_layer
        .freeze_player(PlayerHandle::new(0), Frame::NULL)
        .expect("freeze valid handle");
    assert!(queue_frozen(&sync_layer, 0));

    let other_queue_before = sync_layer.input_queues.get(1).expect("queue 1 exists");
    let other_last_added_before = other_queue_before.last_added_frame();
    let other_last_confirmed_before = other_queue_before.last_confirmed_input();
    let other_frozen_before = other_queue_before.is_frozen();

    let f = Frame::new(30);
    sync_layer
        .reactivate_player_at_frame(PlayerHandle::new(0), f)
        .expect("reactivate valid handle");

    // Target queue (0) was reset + unfrozen and now accepts at F. After the
    // reset the queue's last_added_frame is F + frame_delay(0) - 1 = 29, so
    // the next sequential input is for F. Adding it advances last_added_frame
    // to F, proving acceptance. (We verify via last_added_frame rather than
    // confirmed_input because confirmed_input indexes by `frame %
    // queue_length`, which only holds for queues filled contiguously from
    // frame 0; a reset queue stores frame F at slot 0. The simulation reads
    // a reset queue via input()'s tail-relative path, exercised in the
    // input-queue unit tests.)
    assert!(!queue_frozen(&sync_layer, 0));
    assert_eq!(
        sync_layer.last_added_frame(PlayerHandle::new(0)).unwrap(),
        Frame::new(29)
    );
    sync_layer.add_remote_input(
        PlayerHandle::new(0),
        PlayerInput::new(f, TestInput { inp: 77 }),
    );
    assert_eq!(
        sync_layer.last_added_frame(PlayerHandle::new(0)).unwrap(),
        f
    );

    // Other queue (1)'s markers are unchanged.
    let other_after = sync_layer.input_queues.get(1).expect("queue 1 exists");
    assert_eq!(other_after.last_added_frame(), other_last_added_before);
    assert_eq!(
        other_after.last_confirmed_input(),
        other_last_confirmed_before
    );
    assert_eq!(other_after.is_frozen(), other_frozen_before);
    assert!(!other_after.is_frozen());
    // Its frame-2 input is still confirmed (not reset away).
    assert_eq!(
        sync_layer
            .confirmed_input(PlayerHandle::new(1), Frame::new(2))
            .unwrap()
            .input
            .inp,
        2
    );

    // Invalid handle errors.
    let result = sync_layer.reactivate_player_at_frame(PlayerHandle::new(5), f);
    match result {
        Err(FortressError::InvalidPlayerHandle { handle, max_handle }) => {
            assert_eq!(handle, PlayerHandle::new(5));
            assert_eq!(max_handle, PlayerHandle::new(1));
        },
        other => panic!("Expected InvalidPlayerHandle error, got {other:?}"),
    }
}

/// Test 9: `seek_to_frame(F)` sets counters correctly, invariants hold, and
/// the layer is usable for a full save/advance cycle afterward.
#[test]
fn seek_to_frame_sets_counters_and_is_usable() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    let f = Frame::new(100);

    sync_layer.seek_to_frame(f).expect("seek to valid frame");

    assert_eq!(sync_layer.current_frame(), f);
    assert_eq!(sync_layer.last_confirmed_frame(), Frame::new(99));
    // last_saved_frame untouched by seek.
    assert_eq!(sync_layer.last_saved_frame(), Frame::NULL);
    // Every queue repositioned to accept at F.
    assert_eq!(sync_layer.input_queues.len(), 2);
    for handle in 0..2 {
        assert_eq!(
            sync_layer
                .last_added_frame(PlayerHandle::new(handle))
                .unwrap(),
            Frame::new(99)
        );
    }

    // Invariants hold post-seek.
    assert!(
        sync_layer.check_invariants().is_ok(),
        "invariants must hold after seek_to_frame"
    );

    // Full cycle: predictions, save at F, advance to F+1.
    let mut connect_status = vec![ConnectionStatus::default(); 2];
    connect_status[0].last_frame = f;
    connect_status[1].last_frame = f;

    let inputs = sync_layer
        .synchronized_inputs(&connect_status)
        .expect("synchronized inputs available after seek");
    assert_eq!(inputs.len(), 2);
    // No real inputs yet at F -> predictions.
    assert_eq!(inputs[0].1, InputStatus::Predicted);
    assert_eq!(inputs[1].1, InputStatus::Predicted);

    match sync_layer.save_current_state() {
        FortressRequest::SaveGameState { frame, .. } => assert_eq!(frame, f),
        _ => panic!("Expected SaveGameState at F"),
    }
    assert_eq!(sync_layer.last_saved_frame(), f);

    sync_layer.advance_frame();
    assert_eq!(sync_layer.current_frame(), Frame::new(101));
    assert!(
        sync_layer.check_invariants().is_ok(),
        "invariants must hold after advance"
    );
}

/// Test 9 (rollback round-trip): after `seek_to_frame(F)` the layer supports
/// a full save -> advance -> (confirmed inputs + advance) -> rollback cycle.
/// Mirrors the existing `test_save_current_state_after_rollback` /
/// `test_load_frame_success` scaffolding (populate a `GameStateCell` via
/// `cell.save`, then `load_frame`). Proves a sought layer participates in the
/// rollback machinery and remains usable afterward.
#[test]
fn seek_to_frame_save_advance_rollback_roundtrips() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    let f = Frame::new(100);

    sync_layer.seek_to_frame(f).expect("seek to valid frame");
    assert_eq!(sync_layer.current_frame(), f);

    // Save the snapshot frame F, filling the cell exactly as the production
    // save path would (the orchestration injects the loaded snapshot here).
    match sync_layer.save_current_state() {
        FortressRequest::SaveGameState { cell, frame } => {
            assert_eq!(frame, f);
            cell.save(f, Some(0xAB_u8), Some(0x1234));
            assert_eq!(cell.frame(), f);
        },
        _ => panic!("Expected SaveGameState at F"),
    }
    assert_eq!(sync_layer.last_saved_frame(), f);

    // Advance to F+1, feed confirmed inputs for F (remote inputs avoid the
    // prediction-threshold path), and advance once more.
    sync_layer.advance_frame();
    assert_eq!(sync_layer.current_frame(), Frame::new(101));
    sync_layer.add_remote_input(
        PlayerHandle::new(0),
        PlayerInput::new(f, TestInput { inp: 5 }),
    );
    sync_layer.add_remote_input(
        PlayerHandle::new(1),
        PlayerInput::new(f, TestInput { inp: 6 }),
    );

    // Save F+1 too so the rollback target's prediction window is populated.
    match sync_layer.save_current_state() {
        FortressRequest::SaveGameState { cell, frame } => {
            assert_eq!(frame, Frame::new(101));
            cell.save(Frame::new(101), Some(0xCD_u8), None);
        },
        _ => panic!("Expected SaveGameState at F+1"),
    }
    sync_layer.advance_frame();
    assert_eq!(sync_layer.current_frame(), Frame::new(102));

    // Rollback to F: load_frame restores current_frame == F and returns the
    // snapshot data we stored.
    let request = sync_layer
        .load_frame(f)
        .expect("rollback to sought frame F must succeed");
    match request {
        FortressRequest::LoadGameState { frame, cell } => {
            assert_eq!(frame, f);
            assert_eq!(cell.load(), Some(0xAB_u8));
        },
        _ => panic!("Expected LoadGameState at F"),
    }
    assert_eq!(sync_layer.current_frame(), f);
    assert!(
        sync_layer.check_invariants().is_ok(),
        "invariants must hold after rollback to sought frame"
    );

    // Layer is still usable: re-save at F, advance again, invariants intact.
    match sync_layer.save_current_state() {
        FortressRequest::SaveGameState { frame, .. } => assert_eq!(frame, f),
        _ => panic!("Expected SaveGameState at F after rollback"),
    }
    sync_layer.advance_frame();
    assert_eq!(sync_layer.current_frame(), Frame::new(101));
    assert!(
        sync_layer.check_invariants().is_ok(),
        "invariants must hold after post-rollback advance"
    );
}

/// Test 9 (frame 0 variant): seek_to_frame(0) yields a NULL last_confirmed_frame.
#[test]
fn seek_to_frame_zero_confirmed_is_null() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    sync_layer.seek_to_frame(Frame::new(0)).expect("seek to 0");
    assert_eq!(sync_layer.current_frame(), Frame::new(0));
    assert_eq!(sync_layer.last_confirmed_frame(), Frame::NULL);
    assert!(sync_layer.check_invariants().is_ok());
}

/// Test 10: `seek_to_frame` with a negative frame returns an error (no panic).
#[test]
fn seek_to_frame_negative_errors() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    let result = sync_layer.seek_to_frame(Frame::NULL);
    match result {
        Err(FortressError::InvalidFrameStructured { frame, reason }) => {
            assert_eq!(frame, Frame::NULL);
            assert!(matches!(reason, InvalidFrameReason::MustBeNonNegative));
        },
        _ => panic!("Expected InvalidFrameStructured error"),
    }

    let result = sync_layer.seek_to_frame(Frame::new(-7));
    assert!(matches!(
        result,
        Err(FortressError::InvalidFrameStructured {
            reason: InvalidFrameReason::MustBeNonNegative,
            ..
        })
    ));

    // State unchanged after a rejected seek.
    assert_eq!(sync_layer.current_frame(), Frame::new(0));
    assert_eq!(sync_layer.last_confirmed_frame(), Frame::NULL);
}

/// Test 10 (saved watermark variant): `seek_to_frame` refuses to move behind
/// `last_saved_frame` because it intentionally leaves that watermark
/// untouched. This pins the precondition that keeps the post-seek invariant
/// `last_saved_frame <= current_frame` true.
#[test]
fn seek_to_frame_before_last_saved_frame_errors_without_mutation() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    for _ in 0..5 {
        sync_layer.advance_frame();
    }
    match sync_layer.save_current_state() {
        FortressRequest::SaveGameState { frame, .. } => assert_eq!(frame, Frame::new(5)),
        _ => panic!("Expected SaveGameState at frame 5"),
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(5));
    assert_eq!(sync_layer.last_saved_frame(), Frame::new(5));
    let last_confirmed_before = sync_layer.last_confirmed_frame();
    let queue_markers_before = sync_layer
        .input_queues
        .iter()
        .map(InputQueue::last_added_frame)
        .collect::<Vec<_>>();

    let result = sync_layer.seek_to_frame(Frame::new(3));

    match result {
        Err(FortressError::InvalidFrameStructured { frame, reason }) => {
            assert_eq!(frame, Frame::new(3));
            assert!(matches!(
                reason,
                InvalidFrameReason::Custom("seek target is older than last_saved_frame")
            ));
        },
        _ => panic!("Expected InvalidFrameStructured error"),
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(5));
    assert_eq!(sync_layer.last_saved_frame(), Frame::new(5));
    assert_eq!(sync_layer.last_confirmed_frame(), last_confirmed_before);
    let queue_markers_after = sync_layer
        .input_queues
        .iter()
        .map(InputQueue::last_added_frame)
        .collect::<Vec<_>>();
    assert_eq!(queue_markers_after, queue_markers_before);
    assert!(sync_layer.check_invariants().is_ok());
}

/// Test 10 (freshness variant): even when the target is not older than
/// `last_saved_frame`, `seek_to_frame` rejects a running layer. The helper
/// resets all queues wholesale, so hot-join snapshot application must start
/// from a fresh layer.
#[test]
fn seek_to_frame_on_running_layer_errors_without_mutation() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    sync_layer.advance_frame();
    assert_eq!(sync_layer.current_frame(), Frame::new(1));
    assert_eq!(sync_layer.last_saved_frame(), Frame::NULL);

    let result = sync_layer.seek_to_frame(Frame::new(5));

    match result {
        Err(FortressError::InvalidRequestStructured { kind }) => {
            assert!(matches!(
                kind,
                InvalidRequestKind::Custom("seek_to_frame requires a fresh SyncLayer")
            ));
        },
        other => panic!("Expected InvalidRequestStructured error, got {other:?}"),
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(1));
    assert_eq!(sync_layer.last_confirmed_frame(), Frame::NULL);
    assert_eq!(sync_layer.last_saved_frame(), Frame::NULL);
    for queue in &sync_layer.input_queues {
        assert_eq!(queue.last_added_frame(), Frame::NULL);
        assert!(!queue.is_frozen());
    }
    assert!(sync_layer.check_invariants().is_ok());
}

/// Test 10 (injection-order variant): snapshot injection must happen after
/// seek positions `current_frame` at the snapshot frame. Injecting first would
/// otherwise set `last_saved_frame` ahead of `current_frame`.
#[test]
fn inject_snapshot_state_future_frame_errors_without_mutation() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);

    let result = sync_layer.inject_snapshot_state(Frame::new(5), 42_u8, Some(0xCAFE));

    match result {
        Err(FortressError::InvalidFrameStructured { frame, reason }) => {
            assert_eq!(frame, Frame::new(5));
            assert!(matches!(
                reason,
                InvalidFrameReason::Custom("snapshot injection frame must match current_frame")
            ));
        },
        other => panic!("Expected InvalidFrameStructured error, got {other:?}"),
    }
    assert_eq!(sync_layer.current_frame(), Frame::new(0));
    assert_eq!(sync_layer.last_saved_frame(), Frame::NULL);
    assert!(sync_layer.capture_snapshot_state(Frame::new(5)).is_none());
    assert!(sync_layer.check_invariants().is_ok());
}

/// Test 10 (direct injection success): after seek has positioned the layer,
/// injection writes the snapshot cell and advances `last_saved_frame` to the
/// same frame without violating invariants.
#[test]
fn inject_snapshot_state_after_seek_succeeds() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    let f = Frame::new(5);

    sync_layer.seek_to_frame(f).expect("fresh seek succeeds");
    let request = sync_layer
        .inject_snapshot_state(f, 42_u8, Some(0xCAFE))
        .expect("inject at current frame succeeds");

    match request {
        FortressRequest::LoadGameState { frame, cell } => {
            assert_eq!(frame, f);
            assert_eq!(cell.load(), Some(42_u8));
            assert_eq!(cell.checksum(), Some(0xCAFE));
        },
        _ => panic!("Expected LoadGameState"),
    }
    assert_eq!(sync_layer.current_frame(), f);
    assert_eq!(sync_layer.last_saved_frame(), f);
    assert!(sync_layer.check_invariants().is_ok());
}

/// A coordinated drop of a slot that died before any of its input at or above
/// `F` spread cuts at `F - 1`, inside the slot's floor window (#964). The
/// window is `[f0 + 1, F - 1]`; the reset's seeded `F - 1` entry equals the
/// floor value, and the drop's transactional freeze at such a cut freezes the
/// queue with the floor's value. A cut at or below `f0` stays unservable, and
/// a failing handle leaves every queue untouched.
#[test]
fn a_cut_in_the_reactivation_floor_window_freezes_through_the_floor() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    let slot = PlayerHandle::new(0);
    for i in 0..=4i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 40 + i as u8 });
        assert!(sync_layer.add_remote_input(slot, input));
        assert!(sync_layer.add_remote_input(PlayerHandle::new(1), input));
    }
    sync_layer
        .freeze_player(slot, Frame::new(4))
        .expect("freeze the slot at f0");
    sync_layer
        .reopen_player(slot, Frame::new(10), Frame::new(4))
        .expect("reopen the slot at F");
    let frozen = sync_layer
        .input_queues
        .first()
        .and_then(InputQueue::last_confirmed_input)
        .expect("the reopen preserves the frozen value");
    assert_eq!(frozen, TestInput { inp: 44 });

    assert_eq!(
        sync_layer.reactivation_floor_last_served(slot),
        Some(Frame::new(9)),
        "the window (f0, F) serves F - 1"
    );
    assert_eq!(
        sync_layer.reactivation_floor_last_served(PlayerHandle::new(1)),
        None,
        "a slot with no floor serves nothing"
    );

    assert!(
        sync_layer.confirmed_input(slot, Frame::new(5)).is_err(),
        "the reopen blanked the ring below F"
    );
    assert_eq!(
        sync_layer
            .confirmed_input(slot, Frame::new(9))
            .expect("the reset seeds F - 1")
            .input,
        frozen,
        "a drop cutting at F - 1 digests the seeded entry, which must equal the floor value"
    );
    for frame in [5, 9] {
        assert_eq!(
            sync_layer.reactivation_floor_input(slot, Frame::new(frame)),
            Some(frozen),
            "the floor serves its whole window"
        );
    }
    assert_eq!(
        sync_layer.reactivation_floor_input(slot, Frame::new(4)),
        None,
        "a second drop cannot cut at or below f0"
    );
    assert_eq!(
        sync_layer.reactivation_floor_input(slot, Frame::new(10)),
        None,
        "F itself belongs to the reopened ring, not the floor"
    );

    assert!(
        sync_layer
            .input_queues
            .first()
            .expect("slot queue")
            .validate_freeze_at_cut(Frame::new(9))
            .is_err(),
        "the ring retains nothing below F, so a freeze at F - 1 must go through the floor"
    );
    assert!(sync_layer
        .freeze_players_at_cuts(&[(slot, Frame::new(4))])
        .is_err());
    assert!(
        sync_layer
            .freeze_players_at_cuts(&[(slot, Frame::new(9)), (PlayerHandle::new(1), Frame::new(7))])
            .is_err(),
        "player 1 holds no frame 7"
    );
    assert!(
        !queue_frozen(&sync_layer, 0),
        "a failed transactional freeze must not freeze the floor slot"
    );

    sync_layer
        .freeze_players_at_cuts(&[(slot, Frame::new(9))])
        .expect("a cut in the floor window freezes through the floor");
    assert!(queue_frozen(&sync_layer, 0));
    assert_eq!(
        sync_layer
            .input_queues
            .first()
            .and_then(InputQueue::last_confirmed_input),
        Some(frozen)
    );
}

/// A serve whose snapshot sits at the slot's freeze frame reopens it with an
/// empty window: `f0 == F - 1` (#968). The floor records how frame `f0` was
/// first presented, the slot's real input as `Confirmed`, and serves exactly
/// that to a re-simulation, a confirmed-input read, and a drop that cuts
/// there.
#[test]
fn an_empty_reactivation_window_serves_its_bound_frame_as_first_presented() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    let slot = PlayerHandle::new(0);
    for i in 0..=4i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 40 + i as u8 });
        assert!(sync_layer.add_remote_input(slot, input));
        assert!(sync_layer.add_remote_input(PlayerHandle::new(1), input));
    }
    sync_layer
        .freeze_player(slot, Frame::new(4))
        .expect("freeze the slot at f0");
    sync_layer
        .reopen_player(slot, Frame::new(5), Frame::new(4))
        .expect("reopen the slot at F = f0 + 1");
    let live = TestInput { inp: 44 };

    assert_eq!(
        sync_layer.reactivation_floor_last_served(slot),
        Some(Frame::new(4)),
        "the empty window's bound frame is F - 1, and the floor serves it"
    );
    assert_eq!(
        sync_layer.reactivation_floor_input(slot, Frame::new(4)),
        Some(live)
    );
    assert_eq!(
        sync_layer.reactivation_floor_input(slot, Frame::new(3)),
        None,
        "a second drop cannot cut below f0"
    );
    assert_eq!(
        sync_layer.reactivation_floor_input(slot, Frame::new(5)),
        None,
        "F itself belongs to the reopened ring, not the floor"
    );

    let connect_status = vec![ConnectionStatus::default(); 2];
    sync_layer.current_frame = Frame::new(4);
    let inputs = sync_layer
        .synchronized_inputs(&connect_status)
        .expect("the bound frame is servable");
    assert_eq!(
        inputs[0],
        (live, InputStatus::Confirmed),
        "frame f0 presents as first simulated: the real input, confirmed"
    );
    let confirmed = sync_layer
        .confirmed_inputs(Frame::new(4), &connect_status)
        .expect("the bound frame is confirmed");
    assert_eq!(confirmed[0], PlayerInput::new(Frame::new(4), live));
    assert!(sync_layer.add_remote_input(slot, PlayerInput::new(Frame::new(5), live)));
    assert_eq!(
        sync_layer.oldest_servable_input_frame(&connect_status),
        Frame::new(0),
        "a rollback to an earlier frame is servable, so it must not be raised to F"
    );

    sync_layer
        .freeze_players_at_cuts(&[(slot, Frame::new(4))])
        .expect("a cut at the bound frame freezes through the floor");
    assert!(queue_frozen(&sync_layer, 0));
    assert_eq!(
        sync_layer
            .input_queues
            .first()
            .and_then(InputQueue::last_confirmed_input),
        Some(live)
    );
}

/// The bound frame keeps the presentation an earlier floor gave it (#968).
/// A drop cut inside a non-empty window (#964) leaves its last frame
/// presented as the frozen value with `Disconnected`. A re-arm over that
/// frame with an empty window must serve it that way, not as a live frame.
/// Survivors reject a reopen at or below a committed activation frame, so
/// this is defense in depth at the sync layer. With no captured value the
/// bound frame stays unservable.
#[test]
fn an_empty_reactivation_window_inherits_or_withholds_its_bound_presentation() {
    let mut sync_layer = SyncLayer::<TestConfig>::new(2, 8);
    let slot = PlayerHandle::new(0);
    for i in 0..=5i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 40 + i as u8 });
        if i <= 2 {
            assert!(sync_layer.add_remote_input(slot, input));
        }
        assert!(sync_layer.add_remote_input(PlayerHandle::new(1), input));
    }
    sync_layer
        .freeze_player(slot, Frame::new(2))
        .expect("freeze the slot at f0");
    sync_layer
        .reopen_player(slot, Frame::new(6), Frame::new(2))
        .expect("first reopen");
    sync_layer
        .freeze_players_at_cuts(&[(slot, Frame::new(5))])
        .expect("the joiner died: cut at F - 1 inside the window");
    sync_layer
        .reopen_player(slot, Frame::new(6), Frame::new(5))
        .expect("second reopen at the same F");

    let frozen = TestInput { inp: 42 };
    assert_eq!(
        sync_layer.reactivation_floor_last_served(slot),
        Some(Frame::new(5))
    );
    sync_layer.current_frame = Frame::new(5);
    let inputs = sync_layer
        .synchronized_inputs(&[ConnectionStatus::default(); 2])
        .expect("the bound frame is servable");
    assert_eq!(
        inputs[0],
        (frozen, InputStatus::Disconnected),
        "frame 5 keeps the earlier floor's frozen presentation"
    );

    let mut fresh = SyncLayer::<TestConfig>::new(2, 8);
    fresh
        .set_reactivation_floor(slot, Frame::new(5), Frame::new(4))
        .expect("arm a floor over a slot that never confirmed an input");
    assert_eq!(
        fresh.reactivation_floor_last_served(slot),
        None,
        "with no captured value the bound frame stays unservable"
    );
}

/// What slot 0 shows in each of `frames`, as a simulation sees it. The game must read the same.
fn shown(
    layer: &mut SyncLayer<TestConfig>,
    frames: std::ops::Range<i32>,
) -> Vec<(u8, InputStatus)> {
    let connected = [ConnectionStatus::default(); 2];
    let now = layer.current_frame;
    let shown = frames
        .map(|frame| {
            layer.current_frame = Frame::new(frame);
            let simulated = layer.synchronized_inputs(&connected).unwrap();
            let read = layer
                .confirmed_inputs(Frame::new(frame), &connected)
                .unwrap();
            assert_eq!(read[0].input, simulated[0].0, "frame {frame}");
            (simulated[0].0.inp, simulated[0].1)
        })
        .collect();
    layer.current_frame = now;
    shown
}

/// Slot 0 has the inputs 40, 41, ... up to `last`, slot 1 has enough for every test. Then the player
/// of slot 0 leaves.
fn left_after(last: i32) -> SyncLayer<TestConfig> {
    let mut layer = SyncLayer::<TestConfig>::new(2, 8);
    for i in 0..=20 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 40 + i as u8 });
        if i <= last {
            assert!(layer.add_remote_input(PlayerHandle::new(0), input));
        }
        assert!(layer.add_remote_input(PlayerHandle::new(1), input));
    }
    layer
        .freeze_player(PlayerHandle::new(0), Frame::new(last))
        .unwrap();
    layer
}

const fn live(inp: u8) -> (u8, InputStatus) {
    (inp, InputStatus::Confirmed)
}

const fn frozen(inp: u8) -> (u8, InputStatus) {
    (inp, InputStatus::Disconnected)
}

/// An input of another player can still be missing when a slot is reopened. The session then
/// simulates frames from before the cut once more (#1338).
#[test]
fn a_reopened_slot_still_shows_every_earlier_frame() {
    let mut layer = left_after(2);
    let slot = PlayerHandle::new(0);
    let first = layer.reopen_player(slot, Frame::new(5), Frame::new(2));

    assert_eq!(first, Ok(Frame::new(5)), "no earlier frame was wrong");
    let before = [live(40), live(41), live(42), frozen(42), frozen(42)];
    assert_eq!(shown(&mut layer, 0..5), before);
    assert!(layer.add_remote_input(slot, PlayerInput::new(Frame::new(5), TestInput { inp: 7 })));
    assert_eq!(shown(&mut layer, 0..6), [&before[..], &[live(7)]].concat());
}

/// A host can end a join and try again later. The queue is empty then, so only the first reopen saw
/// the inputs of the player that left.
#[test]
fn a_second_reopen_keeps_what_the_first_one_kept() {
    let mut layer = left_after(2);
    let slot = PlayerHandle::new(0);
    layer
        .reopen_player(slot, Frame::new(4), Frame::new(2))
        .unwrap();
    // The joiner's inputs for a join that then ends.
    assert!(layer.add_remote_input(slot, PlayerInput::new(Frame::new(4), TestInput { inp: 9 })));
    layer
        .refreeze_player_with_value(slot, Some(TestInput { inp: 42 }))
        .unwrap();
    layer
        .reopen_player(slot, Frame::new(6), Frame::new(2))
        .unwrap();
    let before = [
        live(40),
        live(41),
        live(42),
        frozen(42),
        frozen(42),
        frozen(42),
    ];
    assert_eq!(shown(&mut layer, 0..6), before);

    // This time the joiner plays, leaves too, and somebody else joins.
    for frame in 6..=7 {
        let input = PlayerInput::new(Frame::new(frame), TestInput { inp: frame as u8 });
        assert!(layer.add_remote_input(slot, input));
    }
    layer.freeze_player(slot, Frame::new(7)).unwrap();
    layer
        .reopen_player(slot, Frame::new(9), Frame::new(7))
        .unwrap();
    let after = [live(6), live(7), frozen(7)];
    assert_eq!(shown(&mut layer, 0..9), [&before[..], &after[..]].concat());
}

/// The queue knows that a frame was simulated with a wrong input. A reopen empties the queue, so the
/// session has to take that over, or the wrong state stays and nobody notices.
#[test]
fn a_reopen_says_which_earlier_frame_is_still_wrong() {
    for (right, first_wrong) in [(41, 5), (99, 1)] {
        let mut layer = SyncLayer::<TestConfig>::new(2, 8);
        let slot = PlayerHandle::new(0);
        let input = |frame, inp| PlayerInput::new(Frame::new(frame), TestInput { inp });
        assert!(layer.add_remote_input(slot, input(0, 41)));
        for frame in 0..5 {
            assert!(layer.add_remote_input(PlayerHandle::new(1), input(frame, 0)));
            layer
                .synchronized_inputs(&[ConnectionStatus::default(); 2])
                .unwrap();
            layer.advance_frame();
        }
        assert!(layer.add_remote_input(slot, input(1, right)));
        assert!(layer.add_remote_input(slot, input(2, right)));
        layer.freeze_player(slot, Frame::new(2)).unwrap();

        let first = layer.reopen_player(slot, Frame::new(5), Frame::new(2));

        assert_eq!(first, Ok(Frame::new(first_wrong)), "input {right}");
    }
}

/// What the ring had lost before the reopen stays unknown, and so does everything before a gap.
#[test]
fn a_reopen_keeps_no_more_than_the_ring_held() {
    let mut layer = left_after(20);
    let slot = PlayerHandle::new(0);
    layer
        .reopen_player(slot, Frame::new(22), Frame::new(20))
        .unwrap();
    let ring = i32::try_from(layer.input_ring_slots()).unwrap();
    assert!(ring > 21, "every input is in the ring");
    assert_eq!(
        layer.reactivation_floors[0].as_ref().unwrap().first(),
        Frame::new(0)
    );

    let mut layer = SyncLayer::<TestConfig>::with_queue_length(2, 8, 16);
    for i in 0..=30 {
        layer.set_last_confirmed_frame(Frame::new((i - 4).max(-1)), SaveMode::EveryFrame);
        for player in 0..2 {
            let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
            assert!(layer.add_remote_input(PlayerHandle::new(player), input));
        }
        layer.advance_frame();
    }
    layer.freeze_player(slot, Frame::new(30)).unwrap();
    layer
        .reopen_player(slot, Frame::new(32), Frame::new(30))
        .unwrap();
    let floor = layer.reactivation_floors[0].as_ref().unwrap();
    assert_eq!((floor.history.len(), floor.first()), (16, Frame::new(15)));
    let shown = [14, 15, 30].map(|frame| floor.presentation(Frame::new(frame)));
    let kept = |inp| Some((TestInput { inp }, InputStatus::Confirmed));
    assert_eq!(shown, [None, kept(15), kept(30)]);
}
