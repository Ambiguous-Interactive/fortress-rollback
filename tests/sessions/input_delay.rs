//! Integration tests for runtime input delay adjustment on `P2PSession`.
//!
//! Covers:
//! - `P2PSession::set_input_delay` and `P2PSession::input_delay` round-trip.
//! - Validation of error paths: non-local handles, oversized delays.
//! - Per-player isolation: changing one local player's delay does not affect
//!   another's.
//! - Mid-session **increase** of input delay succeeds end-to-end: the queue
//!   back-fills, the network protocol replays the gap-fill frames to the
//!   remote peer, and both peers continue to advance without disconnects,
//!   desyncs, or sequence violations.
//! - Stress: a large mid-session delta (0 -> 8) followed by 12 more frames.
//! - Mid-session **decrease** of input delay returns
//!   `InputDelayDecreaseUnsupported`.
//! - Mid-session increase with multiple local players returns
//!   `InputDelayMidSessionMultiLocalUnsupported`.
//! - `Display` format for `FortressEvent::InputDelayRecommendation`.

// In tests: panic/unwrap/expect/etc. are appropriate.
#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use crate::common::stubs::{GameStub, StubConfig, StubInput};
use crate::common::{
    create_channel_pair, create_chaos_channel_pair, create_filtered_channel_triple,
    create_unconnected_socket, poll_with_advance, synchronize_sessions_deterministic, SyncConfig,
    TestClock, POLL_INTERVAL_DETERMINISTIC,
};
use fortress_rollback::telemetry::{CollectingObserver, ViolationSeverity};
use fortress_rollback::{
    ChaosConfig, FortressError, FortressEvent, InputQueueConfig, InvalidRequestKind, PlayerHandle,
    PlayerType, ProtocolConfig, SessionBuilder, SessionState,
};
use std::net::SocketAddr;
use std::sync::Arc;
use web_time::Duration;

fn protocol_config(clock: &TestClock) -> ProtocolConfig {
    ProtocolConfig {
        clock: Some(clock.as_protocol_clock()),
        ..ProtocolConfig::default()
    }
}

#[test]
fn p2p_set_input_delay_changes_delay() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (socket, _addr) = create_unconnected_socket(11000);
    let remote_addr: SocketAddr = ([127, 0, 0, 1], 11001).into();

    let mut sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .with_input_delay(0)?
        .start_p2p_session(socket)?;

    // Initial delay should match the builder configuration.
    assert_eq!(sess.input_delay(PlayerHandle::new(0))?, 0);

    sess.set_input_delay(PlayerHandle::new(0), 2)?;
    assert_eq!(sess.input_delay(PlayerHandle::new(0))?, 2);

    // Setting again to a different (larger) value also works.
    sess.set_input_delay(PlayerHandle::new(0), 5)?;
    assert_eq!(sess.input_delay(PlayerHandle::new(0))?, 5);

    Ok(())
}

#[test]
fn p2p_set_input_delay_rejects_remote_player() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (socket, _addr) = create_unconnected_socket(11010);
    let remote_addr: SocketAddr = ([127, 0, 0, 1], 11011).into();

    let mut sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .start_p2p_session(socket)?;

    let err = sess
        .set_input_delay(PlayerHandle::new(1), 2)
        .expect_err("setting delay on remote player should fail");
    assert!(
        matches!(
            err,
            FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::NotLocalPlayer { .. }
            }
        ),
        "expected NotLocalPlayer error, got {err:?}"
    );

    // input_delay() should also reject remote handles.
    let err = sess
        .input_delay(PlayerHandle::new(1))
        .expect_err("reading delay on remote player should fail");
    assert!(
        matches!(
            err,
            FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::NotLocalPlayer { .. }
            }
        ),
        "expected NotLocalPlayer error, got {err:?}"
    );

    Ok(())
}

#[test]
fn p2p_set_input_delay_rejects_too_large() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (socket, _addr) = create_unconnected_socket(11020);
    let remote_addr: SocketAddr = ([127, 0, 0, 1], 11021).into();

    let mut sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .start_p2p_session(socket)?;

    // Use a clearly oversized delay - the default queue length is 128, max delay 127.
    let err = sess
        .set_input_delay(PlayerHandle::new(0), 10_000)
        .expect_err("oversized delay should fail");
    assert!(
        matches!(
            err,
            FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::FrameDelayTooLarge { .. }
            }
        ),
        "expected FrameDelayTooLarge error, got {err:?}"
    );

    Ok(())
}

#[test]
fn p2p_input_delay_unaffected_by_other_player() -> Result<(), FortressError> {
    // Both players are local in a single session.
    let clock = TestClock::new();
    let (socket, _addr) = create_unconnected_socket(11030);

    let mut sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_input_delay(1)?
        .start_p2p_session(socket)?;

    assert_eq!(sess.input_delay(PlayerHandle::new(0))?, 1);
    assert_eq!(sess.input_delay(PlayerHandle::new(1))?, 1);

    sess.set_input_delay(PlayerHandle::new(0), 4)?;

    assert_eq!(
        sess.input_delay(PlayerHandle::new(0))?,
        4,
        "player 0 delay should reflect the new value"
    );
    assert_eq!(
        sess.input_delay(PlayerHandle::new(1))?,
        1,
        "player 1 delay should be unaffected"
    );

    Ok(())
}

/// Asserts that `events` contains no event variants that indicate a desync,
/// disconnect, or input-related failure. Useful for end-to-end tests that
/// drive a session through a particular code path and want to verify that
/// nothing went wrong.
#[track_caller]
fn assert_no_failure_events(events: &[FortressEvent<StubConfig>], context: &str) {
    for event in events {
        match event {
            FortressEvent::Disconnected { .. }
            | FortressEvent::DesyncDetected { .. }
            | FortressEvent::ReplayDesync { .. } => {
                panic!("[{context}] unexpected failure event: {event:?}");
            },
            _ => {},
        }
    }
}

/// Drives a synchronized session pair forward by `count` frames using the
/// supplied input generators. Polls between frames, processes requests, and
/// asserts that no failure events occur. Returns the events drained from each
/// session for further inspection.
#[allow(clippy::too_many_arguments)]
#[track_caller]
fn drive_frames<F1, F2>(
    sess1: &mut fortress_rollback::P2PSession<StubConfig>,
    sess2: &mut fortress_rollback::P2PSession<StubConfig>,
    stub1: &mut GameStub,
    stub2: &mut GameStub,
    clock: &TestClock,
    count: u32,
    mut input1: F1,
    mut input2: F2,
    context: &str,
) -> (
    Vec<FortressEvent<StubConfig>>,
    Vec<FortressEvent<StubConfig>>,
)
where
    F1: FnMut(u32) -> StubInput,
    F2: FnMut(u32) -> StubInput,
{
    let mut events1: Vec<FortressEvent<StubConfig>> = Vec::new();
    let mut events2: Vec<FortressEvent<StubConfig>> = Vec::new();

    for i in 0..count {
        poll_with_advance(sess1, sess2, clock, 3);

        sess1
            .add_local_input(PlayerHandle::new(0), input1(i))
            .expect("add_local_input on sess1");
        sess2
            .add_local_input(PlayerHandle::new(1), input2(i))
            .expect("add_local_input on sess2");

        let req1 = sess1.advance_frame().expect("advance_frame on sess1");
        let req2 = sess2.advance_frame().expect("advance_frame on sess2");
        stub1.handle_requests(req1);
        stub2.handle_requests(req2);

        events1.extend(sess1.events());
        events2.extend(sess2.events());
    }

    // Final poll + drain of any straggler events emitted on the wire.
    poll_with_advance(sess1, sess2, clock, 5);
    events1.extend(sess1.events());
    events2.extend(sess2.events());

    assert_no_failure_events(&events1, &format!("{context}/sess1"));
    assert_no_failure_events(&events2, &format!("{context}/sess2"));

    (events1, events2)
}

#[test]
fn p2p_set_input_delay_mid_session_increase_succeeds() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_input_delay(0)?
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_input_delay(0)?
        .start_p2p_session(s2)?;

    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
        .expect("Sessions should synchronize");
    assert_eq!(sess1.current_state(), SessionState::Running);
    assert_eq!(sess2.current_state(), SessionState::Running);

    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();

    // Phase 1: drive 5 frames at delay = 0 with mutually consistent inputs.
    drive_frames(
        &mut sess1,
        &mut sess2,
        &mut stub1,
        &mut stub2,
        &clock,
        5,
        |i| StubInput { inp: i },
        |i| StubInput { inp: i },
        "phase1@delay=0",
    );

    let frame_before_change_1 = sess1.current_frame();
    let frame_before_change_2 = sess2.current_frame();

    // Mid-session delay increase from 0 -> 3. This bumps `last_added_frame`
    // forward by 3 inside sess1's input queue and must keep both peers
    // consistent (no desync, no sequence violation, no disconnect).
    sess1.set_input_delay(PlayerHandle::new(0), 3)?;
    assert_eq!(sess1.input_delay(PlayerHandle::new(0))?, 3);

    // Phase 2: drive 10 more frames after the change. Inputs continue to be
    // consistent so the local prediction matches the remote input -- if the
    // protocol replays the gap-fill correctly there is no rollback either.
    drive_frames(
        &mut sess1,
        &mut sess2,
        &mut stub1,
        &mut stub2,
        &clock,
        10,
        |i| StubInput { inp: i + 100 },
        |i| StubInput { inp: i + 100 },
        "phase2@delay=3",
    );

    // Both sessions remained Running with no disconnect/desync events.
    assert_eq!(sess1.current_state(), SessionState::Running);
    assert_eq!(sess2.current_state(), SessionState::Running);

    // Both peers advanced past the change by exactly 10 frames.
    assert_eq!(
        sess1.current_frame(),
        frame_before_change_1 + 10,
        "sess1 should have advanced 10 frames after the delay change"
    );
    assert_eq!(
        sess2.current_frame(),
        frame_before_change_2 + 10,
        "sess2 should have advanced 10 frames after the delay change"
    );

    // sess2 must have observed sess1's inputs (otherwise we'd have stalled).
    // confirmed_frame is the min of all peers' last_frame values; with delay=3
    // on sess1 and delay=0 on sess2, sess2 lags by 3 in its view of sess1.
    assert!(
        sess2.confirmed_frame().as_i32() >= frame_before_change_2.as_i32(),
        "sess2.confirmed_frame() should have progressed past the mid-session change \
         (got {:?}, change at {:?})",
        sess2.confirmed_frame(),
        frame_before_change_2
    );

    // Final delay is still 3.
    assert_eq!(sess1.input_delay(PlayerHandle::new(0))?, 3);

    Ok(())
}

/// Stress test: transition from delay=0 to a large delay (8) mid-session and
/// drive 12 more frames, verifying both peers stay consistent.
#[test]
fn p2p_set_input_delay_mid_session_increase_works_with_large_delta() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_input_delay(0)?
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_input_delay(0)?
        .start_p2p_session(s2)?;

    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
        .expect("Sessions should synchronize");

    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();

    // Phase 1: 4 frames at delay=0.
    drive_frames(
        &mut sess1,
        &mut sess2,
        &mut stub1,
        &mut stub2,
        &clock,
        4,
        |i| StubInput { inp: i },
        |i| StubInput { inp: i },
        "phase1@delay=0",
    );

    let frame_before_change_1 = sess1.current_frame();
    let frame_before_change_2 = sess2.current_frame();

    // Large delta: 0 -> 8.
    sess1.set_input_delay(PlayerHandle::new(0), 8)?;
    assert_eq!(sess1.input_delay(PlayerHandle::new(0))?, 8);

    // Phase 2: 12 more frames.
    drive_frames(
        &mut sess1,
        &mut sess2,
        &mut stub1,
        &mut stub2,
        &clock,
        12,
        |i| StubInput { inp: i + 200 },
        |i| StubInput { inp: i + 200 },
        "phase2@delay=8",
    );

    assert_eq!(sess1.current_state(), SessionState::Running);
    assert_eq!(sess2.current_state(), SessionState::Running);
    assert_eq!(sess1.current_frame(), frame_before_change_1 + 12);
    assert_eq!(sess2.current_frame(), frame_before_change_2 + 12);
    assert_eq!(sess1.input_delay(PlayerHandle::new(0))?, 8);

    Ok(())
}

#[test]
fn p2p_set_input_delay_mid_session_survives_seeded_chaos() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let config1 = ChaosConfig::builder()
        .latency_ms(15)
        .jitter_ms(5)
        .reorder_buffer_size(3)
        .reorder_rate(0.15)
        .duplication_rate(0.05)
        .seed(1_337)
        .build();
    let config2 = ChaosConfig::builder()
        .latency_ms(10)
        .jitter_ms(5)
        .reorder_buffer_size(2)
        .reorder_rate(0.10)
        .duplication_rate(0.05)
        .seed(7_331)
        .build();
    let (s1, s2, a1, a2) = create_chaos_channel_pair(config1, config2, &clock);

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_input_delay(0)?
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_input_delay(0)?
        .start_p2p_session(s2)?;

    for _ in 0..300 {
        sess1.poll_remote_clients();
        sess2.poll_remote_clients();
        if sess1.current_state() == SessionState::Running
            && sess2.current_state() == SessionState::Running
        {
            break;
        }
        clock.advance(Duration::from_millis(20));
    }
    assert_eq!(sess1.current_state(), SessionState::Running);
    assert_eq!(sess2.current_state(), SessionState::Running);

    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();

    drive_frames(
        &mut sess1,
        &mut sess2,
        &mut stub1,
        &mut stub2,
        &clock,
        6,
        |i| StubInput { inp: i * 3 },
        |i| StubInput { inp: i * 5 },
        "chaos-phase1@delay=0",
    );

    let frame_before_change_1 = sess1.current_frame();
    let frame_before_change_2 = sess2.current_frame();
    sess1.set_input_delay(PlayerHandle::new(0), 3)?;
    assert_eq!(sess1.input_delay(PlayerHandle::new(0))?, 3);

    drive_frames(
        &mut sess1,
        &mut sess2,
        &mut stub1,
        &mut stub2,
        &clock,
        12,
        |i| StubInput { inp: 100 + i },
        |i| StubInput { inp: 200 + i },
        "chaos-phase2@delay=3",
    );

    assert_eq!(sess1.current_state(), SessionState::Running);
    assert_eq!(sess2.current_state(), SessionState::Running);
    assert_eq!(sess1.current_frame(), frame_before_change_1 + 12);
    assert_eq!(sess2.current_frame(), frame_before_change_2 + 12);

    Ok(())
}

#[test]
fn p2p_set_input_delay_pending_output_full_preserves_delay() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();
    let protocol_config = ProtocolConfig {
        clock: Some(clock.as_protocol_clock()),
        pending_output_limit: 1,
        ..ProtocolConfig::default()
    };

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config.clone())
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_input_delay(0)?
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config)
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_input_delay(0)?
        .start_p2p_session(s2)?;

    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
        .expect("Sessions should synchronize");

    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();
    poll_with_advance(&mut sess1, &mut sess2, &clock, 3);
    sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: 10 })?;
    sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: 20 })?;
    let req1 = sess1.advance_frame()?;
    let req2 = sess2.advance_frame()?;
    stub1.handle_requests(req1);
    stub2.handle_requests(req2);

    // Do not poll sess2 again. sess1's one unacked frame occupies the only
    // pending-output slot, so a mid-session delay increase would need more
    // protocol capacity than is available.
    let frame_before = sess1.current_frame();
    let confirmed_before = sess1.confirmed_frame();
    let err = sess1
        .set_input_delay(PlayerHandle::new(0), 1)
        .expect_err("pending-output capacity should reject the delay increase");
    assert!(
        matches!(
            err,
            FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::InputDelayMidSessionPendingOutputFull {
                    delta: 1,
                    capacity: 0,
                }
            }
        ),
        "expected InputDelayMidSessionPendingOutputFull, got {err:?}"
    );

    assert_eq!(sess1.input_delay(PlayerHandle::new(0))?, 0);
    assert_eq!(
        sess1.current_frame(),
        frame_before,
        "failed delay increase must not advance the session"
    );
    assert_eq!(
        sess1.confirmed_frame(),
        confirmed_before,
        "failed delay increase must not mutate confirmation state"
    );

    Ok(())
}

#[test]
fn p2p_set_input_delay_mid_session_decrease_returns_error() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_input_delay(2)?
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_input_delay(2)?
        .start_p2p_session(s2)?;

    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
        .expect("Sessions should synchronize");

    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();

    // Advance a few frames so the input queue has data; this triggers the
    // mid-session check in InputQueue::set_frame_delay.
    for i in 0..3u32 {
        poll_with_advance(&mut sess1, &mut sess2, &clock, 3);

        sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: i })?;
        sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: i })?;

        let req1 = sess1.advance_frame()?;
        let req2 = sess2.advance_frame()?;
        stub1.handle_requests(req1);
        stub2.handle_requests(req2);
    }

    // Attempt to decrease the delay. This must be rejected.
    let err = sess1
        .set_input_delay(PlayerHandle::new(0), 0)
        .expect_err("decreasing input delay mid-session should return an error");

    assert!(
        matches!(
            err,
            FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::InputDelayDecreaseUnsupported {
                    current: 2,
                    requested: 0,
                }
            }
        ),
        "expected InputDelayDecreaseUnsupported error, got {err:?}"
    );

    // Delay stays unchanged.
    assert_eq!(sess1.input_delay(PlayerHandle::new(0))?, 2);

    Ok(())
}

/// Multi-local mid-session input-delay increases must be rejected with
/// `InputDelayMidSessionMultiLocalUnsupported` so we never silently emit
/// inconsistent gap-fill bytes for the unchanged local players. We use a
/// 2-local-player session (no remote, so the session reaches `Running`
/// trivially) and exercise the mid-session branch by manually populating
/// the queue via `__internal` test hooks indirectly through the public
/// API: each `add_local_input` + `advance_frame` adds one input to every
/// queue.
#[test]
fn p2p_set_input_delay_mid_session_multi_local_returns_error() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, _a1, a2) = create_channel_pair();

    // Use the standard 2-peer setup but place 2 local players on sess1.
    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_num_players(3)?
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(2))?
        .with_input_delay(0)?
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_num_players(3)?
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Remote(_a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(_a1), PlayerHandle::new(1))?
        .add_player(PlayerType::Local, PlayerHandle::new(2))?
        .with_input_delay(0)?
        .start_p2p_session(s2)?;

    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
        .expect("Sessions should synchronize");

    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();

    // Drive a few frames so we're "mid-session".
    for i in 0..3u32 {
        poll_with_advance(&mut sess1, &mut sess2, &clock, 3);
        sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: i })?;
        sess1.add_local_input(PlayerHandle::new(1), StubInput { inp: i })?;
        sess2.add_local_input(PlayerHandle::new(2), StubInput { inp: i })?;
        let req1 = sess1.advance_frame()?;
        let req2 = sess2.advance_frame()?;
        stub1.handle_requests(req1);
        stub2.handle_requests(req2);
    }

    // Now attempt to increase delay for a single local player on sess1 while
    // there are still 2 local players. Must be rejected.
    let err = sess1
        .set_input_delay(PlayerHandle::new(0), 2)
        .expect_err("multi-local mid-session increase should be rejected");

    assert!(
        matches!(
            err,
            FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::InputDelayMidSessionMultiLocalUnsupported {
                    local_players: 2,
                }
            }
        ),
        "expected InputDelayMidSessionMultiLocalUnsupported, got {err:?}"
    );

    // Delay stays at 0 after the rejected attempt.
    assert_eq!(sess1.input_delay(PlayerHandle::new(0))?, 0);
    assert_eq!(sess1.input_delay(PlayerHandle::new(1))?, 0);

    Ok(())
}

#[test]
fn input_delay_recommendation_event_display() {
    let event: FortressEvent<StubConfig> = FortressEvent::InputDelayRecommendation {
        player_handle: PlayerHandle::new(2),
        current_delay: 1,
        suggested_delay: 4,
    };
    let formatted = event.to_string();
    assert!(
        formatted.contains("InputDelayRecommendation"),
        "Display should include the variant name: {formatted}"
    );
    assert!(
        formatted.contains("player=PlayerHandle(2)"),
        "Display should include the player handle: {formatted}"
    );
    assert!(
        formatted.contains("current=1"),
        "Display should include the current delay: {formatted}"
    );
    assert!(
        formatted.contains("suggested=4"),
        "Display should include the suggested delay: {formatted}"
    );
}

/// #894: input delay is validated only against the local queue
/// (`max_prediction + delay <= queue_length - 1`), and the handshake carries
/// neither the delay nor the queue length. Both peers here use a 32-frame queue
/// and an 8-frame prediction window, so 23 is each peer's maximum legal delay.
/// When peer A stalls, B can confirm A's inputs up to A's frame + `d_A`, runs
/// on to its prediction cap, and sends inputs up to about A's frame + `d_A` +
/// 8 + `d_B`. A's ring for B must hold those beside the frames it still keeps
/// below its own frame: up to `2 * 8 + d_A + d_B - 1` frames, so a ring of
/// `queue_length + max_prediction` is not enough once A has a delay too.
/// Lockstep (`max_prediction` 0, both delays 31) is the tightest legal span:
/// B still runs one frame past its confirmed frame.
/// Every delay pair the builders accept must interoperate: A must not fail
/// closed, and both peers must carry on once A resumes.
#[test]
fn asymmetric_legal_input_delays_survive_a_stalled_peer() -> Result<(), FortressError> {
    // The last field: whether A's ring reaches one slot below its physical
    // capacity (twice the queue length). Of these pairs, which all share one
    // `InputQueueConfig` (#912), only the tightest legal span does, and it
    // fills the ring exactly: the targeted witness for the physical-capacity
    // sometimes-state.
    for (max_prediction, a_delay, b_delay, reaches_physical_boundary) in [
        (8, 0, 23, false),
        (8, 13, 23, false),
        (8, 23, 23, false),
        (8, 23, 0, false),
        (0, 31, 31, true),
    ] {
        stalled_peer_case(max_prediction, a_delay, b_delay, reaches_physical_boundary)?;
    }
    Ok(())
}

fn stalled_peer_case(
    max_prediction: usize,
    a_delay: usize,
    b_delay: usize,
    reaches_physical_boundary: bool,
) -> Result<(), FortressError> {
    let case = format!("max_prediction {max_prediction}, A delay {a_delay}, B delay {b_delay}");
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();
    let observer = Arc::new(CollectingObserver::new());

    let mut sess_a = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_violation_observer(observer.clone())
        .with_input_queue_config(InputQueueConfig::minimal())
        .with_max_prediction_window(max_prediction)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_input_delay(a_delay)?
        .start_p2p_session(s1)?;
    let mut sess_b = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_violation_observer(observer.clone())
        .with_input_queue_config(InputQueueConfig::minimal())
        .with_max_prediction_window(max_prediction)
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_input_delay(b_delay)?
        .start_p2p_session(s2)?;
    synchronize_sessions_deterministic(&mut sess_a, &mut sess_b, &clock, &SyncConfig::default())
        .expect("Sessions should synchronize");

    let mut stub_a = GameStub::new();
    let mut stub_b = GameStub::new();
    drive_frames(
        &mut sess_a,
        &mut sess_b,
        &mut stub_a,
        &mut stub_b,
        &clock,
        20,
        |i| StubInput { inp: i },
        |i| StubInput { inp: i + 100 },
        "warm-up",
    );

    // Stall A: it keeps polling, so it receives and acknowledges B's inputs,
    // but adds no input and does not advance. B advances until its prediction
    // window is full and then keeps sending.
    let a_frame = sess_a.current_frame();
    let mut events_a: Vec<FortressEvent<StubConfig>> = Vec::new();
    for i in 0..40_u32 {
        poll_with_advance(&mut sess_a, &mut sess_b, &clock, 3);
        events_a.extend(sess_a.events());
        sess_b.add_local_input(PlayerHandle::new(1), StubInput { inp: 200 + i })?;
        match sess_b.advance_frame() {
            Ok(requests) => stub_b.handle_requests(requests),
            Err(FortressError::PredictionThreshold) => {},
            Err(other) => return Err(other),
        }
    }
    // On main with delays (0, 23): A at frame 20 (confirmed 19) still retains
    // B's frames 17-19, so B's inputs for frames up to 26 + 23 = 49 need 33
    // slots in a 32-slot ring.
    let b_lead = sess_b.current_frame().as_i32() - sess_b.confirmed_frame().as_i32();
    assert_eq!(
        usize::try_from(b_lead).unwrap(),
        max_prediction.max(1),
        "{case}: B must run to its prediction cap (one frame in lockstep) while A stalls"
    );
    assert_eq!(
        sess_a.current_frame(),
        a_frame,
        "{case}: A must not advance while stalled"
    );
    let critical: Vec<_> = observer
        .violations()
        .into_iter()
        .filter(|violation| violation.severity == ViolationSeverity::Critical)
        .collect();
    assert!(
        critical.is_empty(),
        "{case}: a legal delay pair must not raise a Critical violation: {critical:?}"
    );
    assert_eq!(
        sess_a.current_state(),
        SessionState::Running,
        "{case}: A must not fail closed on B's legal delay"
    );
    assert_no_failure_events(&events_a, &format!("{case}: stalled A"));
    assert!(
        sess_a.diagnostic_sometimes_state_vector()[4],
        "{case}: A's ring must pass the configured boundary"
    );
    assert_eq!(
        sess_a.diagnostic_input_ring_physical_capacity_seen(),
        reaches_physical_boundary,
        "{case}: of these pairs, only the tightest span reaches one slot below A's physical capacity"
    );

    // Resume A: both peers must keep advancing without a failure.
    let b_frame = sess_b.current_frame();
    let mut events_b: Vec<FortressEvent<StubConfig>> = Vec::new();
    for i in 0..40_u32 {
        poll_with_advance(&mut sess_a, &mut sess_b, &clock, 3);
        sess_a.add_local_input(PlayerHandle::new(0), StubInput { inp: 300 + i })?;
        match sess_a.advance_frame() {
            Ok(requests) => stub_a.handle_requests(requests),
            Err(FortressError::PredictionThreshold) => {},
            Err(other) => return Err(other),
        }
        sess_b.add_local_input(PlayerHandle::new(1), StubInput { inp: 400 + i })?;
        match sess_b.advance_frame() {
            Ok(requests) => stub_b.handle_requests(requests),
            Err(FortressError::PredictionThreshold) => {},
            Err(other) => return Err(other),
        }
        events_a.extend(sess_a.events());
        events_b.extend(sess_b.events());
    }
    assert_no_failure_events(&events_a, &format!("{case}: resumed A"));
    assert_no_failure_events(&events_b, &format!("{case}: resumed B"));
    assert!(
        sess_a.current_frame() > a_frame,
        "{case}: A must advance again after resuming"
    );
    assert!(
        sess_b.current_frame() > b_frame,
        "{case}: B must leave its prediction cap once A resumes"
    );
    Ok(())
}

/// #894, three peers: A stalls while C's packets stop reaching it. Gossiped
/// connect status keeps B's and C's confirmed frames at A's view, so B (delay
/// 23, the maximum legal value for a 32-frame queue and an 8-frame window)
/// runs to its prediction cap above that shared confirmed frame, exactly as in
/// the two-peer case. A's ring for B must hold B's inputs up to
/// `confirmed + 8 + 23` beside what A retains below its confirmed frame.
#[test]
fn asymmetric_legal_input_delays_survive_a_stalled_three_peer_partition(
) -> Result<(), FortressError> {
    const MAX_PREDICTION: usize = 8;
    let clock = TestClock::new();
    let (s1, s2, s3, a1, a2, a3, blocked) = create_filtered_channel_triple();
    let observer = Arc::new(CollectingObserver::new());
    let build = |local: PlayerHandle,
                 delay: usize,
                 socket,
                 remotes: [(PlayerHandle, SocketAddr); 2]|
     -> Result<fortress_rollback::P2PSession<StubConfig>, FortressError> {
        let mut builder = SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .with_violation_observer(observer.clone())
            .with_num_players(3)?
            .with_input_queue_config(InputQueueConfig::minimal())
            .with_max_prediction_window(MAX_PREDICTION)
            .with_disconnect_timeout(Duration::from_secs(600))
            .with_disconnect_notify_delay(Duration::from_secs(300))
            .add_player(PlayerType::Local, local)?;
        for (handle, addr) in remotes {
            builder = builder.add_player(PlayerType::Remote(addr), handle)?;
        }
        builder.with_input_delay(delay)?.start_p2p_session(socket)
    };
    let (a, b, c) = (
        PlayerHandle::new(0),
        PlayerHandle::new(1),
        PlayerHandle::new(2),
    );
    let mut sessions = [
        build(a, 0, s1, [(b, a2), (c, a3)])?,
        build(b, 23, s2, [(a, a1), (c, a3)])?,
        build(c, 0, s3, [(a, a1), (b, a2)])?,
    ];
    let poll = |sessions: &mut [fortress_rollback::P2PSession<StubConfig>; 3], rounds: usize| {
        for _ in 0..rounds {
            for session in sessions.iter_mut() {
                session.poll_remote_clients();
            }
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }
    };
    for _ in 0..500 {
        poll(&mut sessions, 1);
        if sessions
            .iter()
            .all(|session| session.current_state() == SessionState::Running)
        {
            break;
        }
    }
    assert!(
        sessions
            .iter()
            .all(|session| session.current_state() == SessionState::Running),
        "three sessions must synchronize"
    );
    for session in &mut sessions {
        let _ = session.events().count();
    }

    let mut stubs = [GameStub::new(), GameStub::new(), GameStub::new()];
    let mut step = |sessions: &mut [fortress_rollback::P2PSession<StubConfig>; 3],
                    i: u32,
                    first: usize|
     -> Result<(), FortressError> {
        for (index, (session, stub)) in sessions
            .iter_mut()
            .zip(stubs.iter_mut())
            .enumerate()
            .skip(first)
        {
            let handle = PlayerHandle::new(index);
            session.add_local_input(
                handle,
                StubInput {
                    inp: i * 3 + u32::try_from(index).unwrap(),
                },
            )?;
            match session.advance_frame() {
                Ok(requests) => stub.handle_requests(requests),
                Err(FortressError::PredictionThreshold) => {},
                Err(other) => return Err(other),
            }
        }
        Ok(())
    };
    for i in 0..20 {
        poll(&mut sessions, 3);
        step(&mut sessions, i, 0)?;
    }

    // A stalls (it keeps polling but does not advance) and C's packets stop
    // reaching it. B and C keep trying to advance.
    blocked.block(a3, a1);
    for i in 20..60 {
        poll(&mut sessions, 3);
        step(&mut sessions, i, 1)?;
    }
    // The cut must put the intended pressure on A's ring: B runs to its
    // prediction cap, and A retains more of B's inputs than the 32 slots a
    // ring of `queue_length` holds.
    let b_lead = sessions[1].current_frame().as_i32() - sessions[1].confirmed_frame().as_i32();
    assert_eq!(
        usize::try_from(b_lead).unwrap(),
        MAX_PREDICTION,
        "B must run to its prediction cap during the cut"
    );
    let (first, last) = sessions[0]
        .diagnostic_player_retained_input_range(b)
        .expect("A retains B's inputs");
    assert!(
        last.as_i32() - first.as_i32() + 1 > 32,
        "A must retain B's inputs across the old 32-slot boundary: {first:?}..={last:?}"
    );
    let critical: Vec<_> = observer
        .violations()
        .into_iter()
        .filter(|violation| violation.severity == ViolationSeverity::Critical)
        .collect();
    assert!(
        critical.is_empty(),
        "a legal delay mix must not raise a Critical violation under a partition: {critical:?}"
    );
    assert!(
        sessions
            .iter()
            .all(|session| session.current_state() == SessionState::Running),
        "no peer may fail closed on a legal delay mix"
    );
    Ok(())
}
