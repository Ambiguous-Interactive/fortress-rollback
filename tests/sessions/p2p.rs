//! P2P session integration tests.
//!
//! # Deterministic Testing Infrastructure
//!
//! This test file uses `ChannelSocket` (in-memory sockets) and `TestClock`
//! (virtual time) for fully deterministic testing. No real UDP I/O or
//! `thread::sleep` calls are needed, eliminating port conflicts and
//! timing-related flakiness.

// Allow test-specific patterns that are appropriate for test code
#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::ip_constant
)]

use crate::common::stubs::{CorruptibleGameStub, GameStub, StubConfig, StubInput};
use crate::common::{
    create_channel_pair, create_channel_quad, create_channel_triple, create_unconnected_socket,
    drain_sync_events, poll_with_advance, synchronize_sessions_deterministic, SyncConfig,
    TestClock, POLL_INTERVAL_DETERMINISTIC,
};
use fortress_rollback::telemetry::CollectingObserver;
use fortress_rollback::{
    DesyncDetection, FortressError, FortressEvent, FortressRequest, Frame, MessageKind, P2PSession,
    PlayerHandle, PlayerType, ProtocolConfig, RequestVec, SaveMode, SessionBuilder, SessionState,
    SyncHealth,
};
use std::net::SocketAddr;
use std::sync::Arc;

/// Helper: creates a `ProtocolConfig` with the given test clock.
fn protocol_config(clock: &TestClock) -> ProtocolConfig {
    ProtocolConfig {
        clock: Some(clock.as_protocol_clock()),
        ..ProtocolConfig::default()
    }
}

#[test]
fn test_add_more_players() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (socket, _addr0) = create_unconnected_socket(10000);
    let remote_addr1: SocketAddr = ([127, 0, 0, 1], 10001).into();
    let remote_addr2: SocketAddr = ([127, 0, 0, 1], 10002).into();
    let remote_addr3: SocketAddr = ([127, 0, 0, 1], 10003).into();
    let spec_addr: SocketAddr = ([127, 0, 0, 1], 10004).into();

    let sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(4)
        .unwrap()
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr1), PlayerHandle::new(1))?
        .add_player(PlayerType::Remote(remote_addr2), PlayerHandle::new(2))?
        .add_player(PlayerType::Remote(remote_addr3), PlayerHandle::new(3))?
        .add_player(PlayerType::Spectator(spec_addr), PlayerHandle::new(4))?
        .start_p2p_session(socket)?;
    assert_eq!(sess.num_players(), 4);
    assert_eq!(sess.current_state(), SessionState::Synchronizing);
    Ok(())
}

#[test]
fn test_start_session() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (socket, _addr0) = create_unconnected_socket(10000);
    let remote_addr: SocketAddr = ([127, 0, 0, 1], 10001).into();
    let spec_addr: SocketAddr = ([127, 0, 0, 1], 10002).into();

    let sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .add_player(PlayerType::Spectator(spec_addr), PlayerHandle::new(2))?
        .start_p2p_session(socket)?;
    assert_eq!(sess.num_players(), 2, "spectators do not count as players");
    assert_eq!(sess.current_state(), SessionState::Synchronizing);
    Ok(())
}

#[test]
fn default_sync_timeout_emits_one_public_event_after_twenty_seconds() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (socket, _silent_remote, _local_addr, remote_addr) = create_channel_pair();
    let mut session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .start_p2p_session(socket)?;

    session.poll_remote_clients();
    session.events().for_each(drop);
    clock.advance(std::time::Duration::from_secs(20));
    session.poll_remote_clients();
    assert!(
        session
            .events()
            .all(|event| !matches!(event, FortressEvent::SyncTimeout { .. })),
        "the timeout boundary is exclusive"
    );

    clock.advance(std::time::Duration::from_millis(1));
    session.poll_remote_clients();
    let timeout_events: Vec<_> = session
        .events()
        .filter_map(|event| match event {
            FortressEvent::SyncTimeout { addr, elapsed_ms } => Some((addr, elapsed_ms)),
            _ => None,
        })
        .collect();
    assert_eq!(timeout_events, vec![(remote_addr, 20_001)]);
    assert_eq!(session.current_state(), SessionState::Synchronizing);

    clock.advance(std::time::Duration::from_secs(20));
    session.poll_remote_clients();
    assert!(session
        .events()
        .all(|event| !matches!(event, FortressEvent::SyncTimeout { .. })));

    Ok(())
}

#[test]
fn test_halt_and_disconnect() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (socket, _addr0) = create_unconnected_socket(10000);
    let remote_addr: SocketAddr = ([127, 0, 0, 1], 10001).into();
    let spec_addr: SocketAddr = ([127, 0, 0, 1], 10002).into();

    let mut sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .add_player(PlayerType::Spectator(spec_addr), PlayerHandle::new(2))?
        .start_p2p_session(socket)?;

    assert!(sess.halt_and_disconnect(PlayerHandle::new(5)).is_err()); // invalid handle
    assert!(sess.halt_and_disconnect(PlayerHandle::new(0)).is_err()); // for now, local players cannot be disconnected
    assert!(sess.halt_and_disconnect(PlayerHandle::new(1)).is_ok());
    assert!(sess.halt_and_disconnect(PlayerHandle::new(1)).is_err()); // already disconnected
    assert!(sess.halt_and_disconnect(PlayerHandle::new(2)).is_ok());

    Ok(())
}

#[test]
fn test_synchronize_p2p_sessions() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .start_p2p_session(s2)?;

    assert_eq!(sess1.current_state(), SessionState::Synchronizing);
    assert_eq!(sess2.current_state(), SessionState::Synchronizing);

    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
        .expect("Sessions should synchronize");

    assert_eq!(sess1.current_state(), SessionState::Running);
    assert_eq!(sess2.current_state(), SessionState::Running);

    Ok(())
}

#[test]
fn halt_and_disconnect_notifies_remote_without_timeout() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();
    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .start_p2p_session(s1)?;
    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_p2p_session(s2)?;
    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
        .expect("sessions synchronize");
    drain_sync_events(&mut sess1, &mut sess2);
    let disconnect_started = clock.now();

    sess1.halt_and_disconnect(PlayerHandle::new(1))?;
    poll_with_advance(&mut sess1, &mut sess2, &clock, 3);

    let disconnects = sess2
        .events()
        .filter(|event| matches!(event, FortressEvent::Disconnected { addr } if *addr == a1))
        .count();
    assert_eq!(disconnects, 1);
    assert!(
        clock.now() - disconnect_started < std::time::Duration::from_secs(1),
        "Goodbye must not wait for the default disconnect timeout"
    );

    Ok(())
}

/// Two synchronized peers on an in-memory link, each local in its own slot.
fn synchronized_pair(
    clock: &TestClock,
) -> Result<(P2PSession<StubConfig>, P2PSession<StubConfig>), FortressError> {
    let (s1, s2, a1, a2) = create_channel_pair();
    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .start_p2p_session(s1)?;
    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(clock))
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_p2p_session(s2)?;
    synchronize_sessions_deterministic(&mut sess1, &mut sess2, clock, &SyncConfig::default())
        .expect("Sessions should synchronize");
    drain_sync_events(&mut sess1, &mut sess2);
    Ok((sess1, sess2))
}

/// Messages of `kind` that `session` has sent to the peer owning `remote`.
fn sent(session: &P2PSession<StubConfig>, remote: usize, kind: MessageKind) -> u64 {
    session
        .peer_metrics(PlayerHandle::new(remote))
        .expect("remote peer metrics")
        .messages_sent_by_kind
        .get(kind)
}

/// One 60 fps frame of the steady game loop: time moves one frame, then each
/// peer polls and advances back to back (the advance polls again first).
fn steady_frame(
    sess1: &mut P2PSession<StubConfig>,
    sess2: &mut P2PSession<StubConfig>,
    stubs: &mut (GameStub, GameStub),
    clock: &TestClock,
    frame: u32,
) -> Result<(), FortressError> {
    clock.advance(std::time::Duration::from_millis(16));
    sess1.poll_remote_clients();
    sess2.poll_remote_clients();
    sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: frame })?;
    sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: frame })?;
    stubs.0.handle_requests(sess1.advance_frame()?);
    stubs.1.handle_requests(sess2.advance_frame()?);
    Ok(())
}

/// #1035: a peer that sends an Input every frame acknowledges the inputs it
/// received on that Input (`ack_frame`), so a steady mesh needs no standalone
/// `InputAck`. Sending one per received packet doubled the datagrams of every
/// steady frame.
#[test]
fn steady_frames_send_no_standalone_input_acks() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (mut sess1, mut sess2) = synchronized_pair(&clock)?;
    let mut stubs = (GameStub::new(), GameStub::new());
    for frame in 0..10 {
        steady_frame(&mut sess1, &mut sess2, &mut stubs, &clock, frame)?;
    }
    let acks_before = [
        sent(&sess1, 1, MessageKind::InputAck),
        sent(&sess2, 0, MessageKind::InputAck),
    ];
    let inputs_before = [
        sent(&sess1, 1, MessageKind::Input),
        sent(&sess2, 0, MessageKind::Input),
    ];
    for frame in 10..110 {
        steady_frame(&mut sess1, &mut sess2, &mut stubs, &clock, frame)?;
    }
    let acks = [
        sent(&sess1, 1, MessageKind::InputAck) - acks_before[0],
        sent(&sess2, 0, MessageKind::InputAck) - acks_before[1],
    ];
    let inputs = [
        sent(&sess1, 1, MessageKind::Input) - inputs_before[0],
        sent(&sess2, 0, MessageKind::Input) - inputs_before[1],
    ];
    assert!(
        inputs.iter().all(|&count| count >= 100),
        "each peer sends an Input every frame: {inputs:?}"
    );
    assert_eq!(acks, [0, 0], "no standalone InputAck in a steady mesh");
    assert!(sess1.confirmed_frame() >= Frame::new(100));
    assert!(sess2.confirmed_frame() >= Frame::new(100));
    Ok(())
}

/// #1042: an owed ack waits for the peer's own next Input, so a peer that
/// advances every frame sends no standalone `InputAck` however often it
/// polls on a clock that moves between polls. Polling eight times a frame, peer 1 sees peer 2's Input at its
/// first poll; by the poll before its next advance the ack had been owed for
/// more than three quarters of a frame, so it went out alone every frame.
#[test]
fn frequent_polls_send_no_standalone_input_acks() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (mut sess1, mut sess2) = synchronized_pair(&clock)?;
    let mut stubs = (GameStub::new(), GameStub::new());
    let mut frame_with_polls = |sess1: &mut P2PSession<StubConfig>,
                                sess2: &mut P2PSession<StubConfig>,
                                frame: u32|
     -> Result<(), FortressError> {
        for _ in 0..8 {
            clock.advance(std::time::Duration::from_millis(2));
            sess1.poll_remote_clients();
            sess2.poll_remote_clients();
        }
        sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: frame })?;
        sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: frame })?;
        stubs.0.handle_requests(sess1.advance_frame()?);
        stubs.1.handle_requests(sess2.advance_frame()?);
        Ok(())
    };
    for frame in 0..10 {
        frame_with_polls(&mut sess1, &mut sess2, frame)?;
    }
    let acks_before = [
        sent(&sess1, 1, MessageKind::InputAck),
        sent(&sess2, 0, MessageKind::InputAck),
    ];
    let inputs_before = [
        sent(&sess1, 1, MessageKind::Input),
        sent(&sess2, 0, MessageKind::Input),
    ];
    for frame in 10..110 {
        frame_with_polls(&mut sess1, &mut sess2, frame)?;
    }
    let acks = [
        sent(&sess1, 1, MessageKind::InputAck) - acks_before[0],
        sent(&sess2, 0, MessageKind::InputAck) - acks_before[1],
    ];
    let inputs = [
        sent(&sess1, 1, MessageKind::Input) - inputs_before[0],
        sent(&sess2, 0, MessageKind::Input) - inputs_before[1],
    ];
    assert!(
        inputs.iter().all(|&count| count >= 100),
        "each peer sends an Input every frame: {inputs:?}"
    );
    assert_eq!(
        acks,
        [0, 0],
        "no standalone InputAck at eight polls a frame"
    );
    assert!(sess1.confirmed_frame() >= Frame::new(100));
    assert!(sess2.confirmed_frame() >= Frame::new(100));
    Ok(())
}

/// #1035 guard: a peer that stops advancing sends no Input to carry its acks,
/// so it must still acknowledge with standalone `InputAck`s, and the other
/// peer's retransmission queue must drain.
#[test]
fn a_peer_that_stops_advancing_still_acknowledges_inputs() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (mut sess1, mut sess2) = synchronized_pair(&clock)?;
    let mut stubs = (GameStub::new(), GameStub::new());
    for frame in 0..10 {
        steady_frame(&mut sess1, &mut sess2, &mut stubs, &clock, frame)?;
    }
    let acks_before = sent(&sess2, 0, MessageKind::InputAck);
    // Peer 2 stops advancing but keeps polling; peer 1 advances to its
    // prediction limit.
    for frame in 10..30 {
        poll_with_advance(&mut sess1, &mut sess2, &clock, 1);
        sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: frame })?;
        match sess1.advance_frame() {
            Ok(requests) => stubs.0.handle_requests(requests),
            Err(FortressError::PredictionThreshold) => {},
            Err(error) => return Err(error),
        }
    }
    poll_with_advance(&mut sess1, &mut sess2, &clock, 4);
    assert!(
        sent(&sess2, 0, MessageKind::InputAck) > acks_before,
        "the stalled peer acknowledges with standalone InputAcks"
    );
    let pending = sess1
        .peer_metrics(PlayerHandle::new(1))
        .expect("remote peer metrics")
        .pending_output_len;
    assert_eq!(
        pending, 0,
        "every input the stalled peer received is acknowledged"
    );
    Ok(())
}

/// Tests P2P frame advancement between two synchronized sessions.
///
/// Uses the generic `run_p2p_frame_advancement_test_deterministic` helper.
#[test]
fn test_advance_frame_p2p_sessions() -> Result<(), FortressError> {
    use crate::common::run_p2p_frame_advancement_test_deterministic;

    run_p2p_frame_advancement_test_deterministic::<StubConfig, GameStub>(
        |i| StubInput { inp: i },
        10,
    )
}

#[test]
fn test_desyncs_detected() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();
    let desync_mode = DesyncDetection::On { interval: 100 };

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_desync_detection_mode(desync_mode)
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_desync_detection_mode(desync_mode)
        .start_p2p_session(s2)?;

    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
        .expect("Sessions should synchronize");
    drain_sync_events(&mut sess1, &mut sess2);

    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();

    // run normally for some frames (past first desync interval)
    for i in 0..110 {
        poll_with_advance(&mut sess1, &mut sess2, &clock, 3);

        sess1
            .add_local_input(PlayerHandle::new(0), StubInput { inp: i })
            .unwrap();
        sess2
            .add_local_input(PlayerHandle::new(1), StubInput { inp: i })
            .unwrap();

        let requests1 = sess1.advance_frame().unwrap();
        let requests2 = sess2.advance_frame().unwrap();

        stub1.handle_requests(requests1);
        stub2.handle_requests(requests2);
    }

    // check that there are no unexpected events yet
    let unexpected_events1: Vec<_> = sess1.events().collect();
    let unexpected_events2: Vec<_> = sess2.events().collect();
    assert_eq!(
        unexpected_events1.len(),
        0,
        "Session 1 should have no events after normal frames. Got: {:?}",
        unexpected_events1
    );
    assert_eq!(
        unexpected_events2.len(),
        0,
        "Session 2 should have no events after normal frames. Got: {:?}",
        unexpected_events2
    );

    // run for some more frames with steady inputs
    for _ in 0..100 {
        poll_with_advance(&mut sess1, &mut sess2, &clock, 3);

        // mess up state for peer 1 BEFORE handling requests
        stub1.gs.state = 1234;

        // Use steady inputs - with RepeatLastConfirmed, after first frame predictions will match
        // and no more rollbacks occur, allowing the corrupted state to persist.
        sess1
            .add_local_input(PlayerHandle::new(0), StubInput { inp: 0 })
            .unwrap();
        sess2
            .add_local_input(PlayerHandle::new(1), StubInput { inp: 1 })
            .unwrap();

        let requests1 = sess1.advance_frame().unwrap();
        let requests2 = sess2.advance_frame().unwrap();

        stub1.handle_requests(requests1);
        stub2.handle_requests(requests2);
    }

    // check that we got desync events
    let sess1_events: Vec<_> = sess1.events().collect();
    let sess2_events: Vec<_> = sess2.events().collect();
    assert_eq!(sess1_events.len(), 1);
    assert_eq!(sess2_events.len(), 1);

    let FortressEvent::DesyncDetected {
        frame: desync_frame1,
        local_checksum: desync_local_checksum1,
        remote_checksum: desync_remote_checksum1,
        addr: desync_addr1,
    } = sess1_events[0]
    else {
        panic!("no desync for peer 1");
    };
    assert_eq!(desync_frame1, 200);
    assert_eq!(desync_addr1, a2);
    assert_ne!(desync_local_checksum1, desync_remote_checksum1);

    let FortressEvent::DesyncDetected {
        frame: desync_frame2,
        local_checksum: desync_local_checksum2,
        remote_checksum: desync_remote_checksum2,
        addr: desync_addr2,
    } = sess2_events[0]
    else {
        panic!("no desync for peer 2");
    };
    assert_eq!(desync_frame2, 200);
    assert_eq!(desync_addr2, a1);
    assert_ne!(desync_local_checksum2, desync_remote_checksum2);

    // check that checksums match
    assert_eq!(desync_remote_checksum1, desync_local_checksum2);
    assert_eq!(desync_remote_checksum2, desync_local_checksum1);

    Ok(())
}

/// The user guide's desync check, read once per frame right after `advance_frame`, reports a real
/// desync from the first `DesyncDetected` event on. The `NetworkStats` checksum fields it replaced
/// were empty on every such check (#1196).
#[test]
fn sync_health_reports_a_real_desync_on_every_check() -> Result<(), FortressError> {
    for interval in [1_u32, 10, 60] {
        let clock = TestClock::new();
        let (s1, s2, a1, a2) = create_channel_pair();
        let desync_mode = DesyncDetection::On { interval };
        let mut sess1 = SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .add_player(PlayerType::Local, PlayerHandle::new(0))?
            .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
            .with_desync_detection_mode(desync_mode)
            .start_p2p_session(s1)?;
        let mut sess2 = SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
            .add_player(PlayerType::Local, PlayerHandle::new(1))?
            .with_desync_detection_mode(desync_mode)
            .start_p2p_session(s2)?;
        synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
            .expect("Sessions should synchronize");
        drain_sync_events(&mut sess1, &mut sess2);

        let mut stub1 = CorruptibleGameStub::with_corruption_from(100);
        let mut stub2 = GameStub::new();
        let (mut checks, mut desynced) = (0, false);
        for frame in 0..200 {
            poll_with_advance(&mut sess1, &mut sess2, &clock, 3);
            sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: frame })?;
            sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: frame })?;
            stub1.handle_requests(sess1.advance_frame()?);
            stub2.handle_requests(sess2.advance_frame()?);

            desynced |= sess1
                .events()
                .any(|event| matches!(event, FortressEvent::DesyncDetected { .. }));
            let health = sess1.sync_health(PlayerHandle::new(1));
            assert_eq!(
                matches!(health, Some(SyncHealth::DesyncDetected { .. })),
                desynced,
                "interval {interval}, frame {frame}: {health:?}"
            );
            checks += usize::from(desynced);
        }
        assert!(checks > 50, "interval {interval}: only {checks} checks");

        // The last scheduled frame before the corruption, for this peer and for the session.
        let interval = i32::try_from(interval).expect("small interval");
        let verified = Some(Frame::new((100 - 1) / interval * interval));
        assert_eq!(
            sess1
                .peer_metrics(PlayerHandle::new(1))?
                .last_verified_frame,
            verified
        );
        assert_eq!(sess1.last_verified_frame(), verified);
    }
    Ok(())
}

/// Outcome of one two-peer desync-detection run (#892, #905).
struct DesyncRun {
    desyncs: usize,
    compared: [u64; 2],
    cell_misses: usize,
    frames: [Frame; 2],
    /// Frames peer 0 was asked to save (recorded by the lockstep helper only).
    saved_frames: Vec<Frame>,
    /// Misses whose message tells the application how to fix them.
    actionable_misses: usize,
    /// `SaveGameState` requests peer 0 got between a `LoadGameState` and the
    /// next `AdvanceFrame` (recorded by the Sparse helper only).
    saves_after_load: usize,
    /// Rollbacks peer 0 performed (recorded by the Sparse helper only).
    loads: usize,
}

/// Runs two `SaveMode::Sparse` peers for 200 frames with inputs that change
/// every frame, so both roll back constantly. When `corrupt_from` is set, peer
/// 1 reports corrupted checksums from that frame on; this divergence survives
/// rollbacks, unlike mutating the live state.
fn run_sparse_desync_session(
    interval: u32,
    corrupt_from: Option<i32>,
) -> Result<DesyncRun, FortressError> {
    run_sparse_session(interval, corrupt_from, 0)
}

/// [`run_sparse_desync_session`] with both peers at `input_delay`. With a
/// delay, inputs arrive before they are needed, so no peer predicts and
/// Sparse saves its anchor on the forward path without rolling back.
fn run_sparse_session(
    interval: u32,
    corrupt_from: Option<i32>,
    input_delay: usize,
) -> Result<DesyncRun, FortressError> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();
    let desync_mode = DesyncDetection::On { interval };
    let observer = Arc::new(CollectingObserver::new());

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_violation_observer(observer.clone())
        .with_save_mode(SaveMode::Sparse)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_input_delay(input_delay)?
        .with_desync_detection_mode(desync_mode)
        .start_p2p_session(s1)?;
    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_violation_observer(observer.clone())
        .with_save_mode(SaveMode::Sparse)
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_input_delay(input_delay)?
        .with_desync_detection_mode(desync_mode)
        .start_p2p_session(s2)?;

    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
        .expect("Sessions should synchronize");
    drain_sync_events(&mut sess1, &mut sess2);

    let mut stub1 = match corrupt_from {
        Some(frame) => CorruptibleGameStub::with_corruption_from(frame),
        None => CorruptibleGameStub::new(),
    };
    let mut stub2 = GameStub::new();
    let mut saves_after_load = 0;
    let mut loads = 0;
    for frame in 0..200 {
        poll_with_advance(&mut sess1, &mut sess2, &clock, 3);
        sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: frame })?;
        sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: frame })?;
        let requests = sess1.advance_frame()?;
        let mut after_load = false;
        for request in requests.iter() {
            match request {
                FortressRequest::LoadGameState { .. } => {
                    loads += 1;
                    after_load = true;
                },
                FortressRequest::SaveGameState { .. } => {
                    if after_load {
                        saves_after_load += 1;
                    }
                },
                FortressRequest::AdvanceFrame { .. } => after_load = false,
            }
        }
        stub1.handle_requests(requests);
        stub2.handle_requests(sess2.advance_frame()?);
    }

    let desyncs = sess1
        .events()
        .chain(sess2.events())
        .filter(|event| matches!(event, FortressEvent::DesyncDetected { .. }))
        .count();
    let cell_misses = observer
        .violations()
        .iter()
        .filter(|violation| violation.message.contains("Cell not found"))
        .count();
    Ok(DesyncRun {
        desyncs,
        compared: [
            sess1.metrics().checksums_compared,
            sess2.metrics().checksums_compared,
        ],
        cell_misses,
        frames: [sess1.current_frame(), sess2.current_frame()],
        saved_frames: Vec::new(),
        actionable_misses: 0,
        saves_after_load,
        loads,
    })
}

/// #892: `SaveMode::Sparse` saves only its rollback anchor, so a scheduled
/// checksum frame was almost never saved. The cursor then stalled on a lost
/// cell for the rest of the session and a real divergence went undetected.
#[test]
fn sparse_save_mode_still_detects_desync() -> Result<(), FortressError> {
    for interval in [1_u32, 10] {
        let run = run_sparse_desync_session(interval, Some(100))?;
        assert!(
            run.desyncs > 0,
            "Sparse save mode with DesyncDetection::On {{ interval: {interval} }} must detect \
             a divergence that persists for 100 frames (compared {:?}, {} checksum-cell misses)",
            run.compared,
            run.cell_misses
        );
    }
    Ok(())
}

/// #892 companion: with no divergence, both Sparse peers still compare
/// checksums, and none of those comparisons is a false `DesyncDetected`.
#[test]
fn sparse_save_mode_compares_checksums_without_false_desync() -> Result<(), FortressError> {
    for interval in [1_u32, 10] {
        let run = run_sparse_desync_session(interval, None)?;
        assert_eq!(
            run.desyncs, 0,
            "interval {interval}: matching Sparse peers must not report a desync"
        );
        assert!(
            run.compared.iter().all(|&compared| compared > 0),
            "interval {interval}: both Sparse peers must compare checksums, got {:?}",
            run.compared
        );
        assert_eq!(
            run.cell_misses, 0,
            "interval {interval}: in steady play the cursor stays inside the checksum ring, \
             so no scheduled frame may be skipped"
        );
    }
    Ok(())
}

/// #913 (missed mutant in `adjust_gamestate`): a Sparse rollback loads its
/// anchor and re-simulates from it. The loaded frame is not re-simulated, so
/// it keeps its checksum cell. `adjust_gamestate` may still save the loaded
/// frame back as the new anchor when it equals the confirmed frame; this run
/// never loads the confirmed frame, so no save at all may come between the
/// load and the first re-simulated frame.
#[test]
fn sparse_rollback_does_not_resave_the_loaded_frame() -> Result<(), FortressError> {
    let run = run_sparse_desync_session(1, None)?;
    assert!(run.loads > 0, "changing inputs must make peer 0 roll back");
    assert_eq!(
        run.saves_after_load, 0,
        "the loaded frame keeps its cell ({} rollbacks)",
        run.loads
    );
    Ok(())
}

/// #913 (missed mutant in `push_checksum_cell_save`): with input delay no
/// peer predicts, so Sparse never rolls back and no re-simulation refreshes a
/// checksum cell. Once the checksum ring wraps, a scheduled frame's slot still
/// holds an older frame's data, and the forward advance must save over it or
/// the comparisons stall.
#[test]
fn sparse_save_mode_without_rollbacks_saves_over_stale_checksum_cells() -> Result<(), FortressError>
{
    for interval in [1_u32, 10] {
        let run = run_sparse_session(interval, None, 4)?;
        assert_eq!(
            run.loads, 0,
            "interval {interval}: with input delay peer 0 must not roll back"
        );
        assert_eq!(run.desyncs, 0, "interval {interval}");
        assert_eq!(
            run.cell_misses, 0,
            "interval {interval}: every scheduled frame must be saved and compared"
        );
        let expected = u64::from(150 / interval);
        assert!(
            run.compared.iter().all(|&compared| compared >= expected),
            "interval {interval}: both peers must keep comparing after the checksum ring \
             wraps, got {:?}",
            run.compared
        );
    }
    Ok(())
}

/// Executes `requests` like [`GameStub::handle_requests`], except that a save
/// of frame `bare` carries no checksum.
fn handle_requests_without_checksum_at(
    stub: &mut GameStub,
    requests: RequestVec<StubConfig>,
    bare: Frame,
) {
    for request in requests {
        if let FortressRequest::SaveGameState { cell, frame } = &request {
            if *frame == bare {
                assert!(cell.save(*frame, Some(stub.gs), None));
                continue;
            }
        }
        let mut one = RequestVec::new();
        one.push(request);
        stub.handle_requests(one);
    }
}

/// Two synchronized peers with `DesyncDetection::On { interval: 2 }`, both
/// reporting violations to `observer`.
fn checksum_interval_two_pair(
    clock: &TestClock,
    observer: &Arc<CollectingObserver>,
    save_mode: SaveMode,
    max_prediction: usize,
) -> Result<(P2PSession<StubConfig>, P2PSession<StubConfig>), FortressError> {
    let (s1, s2, a1, a2) = create_channel_pair();
    let desync_mode = DesyncDetection::On { interval: 2 };
    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(clock))
        .with_violation_observer(observer.clone())
        .with_save_mode(save_mode)
        .with_max_prediction_window(max_prediction)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_desync_detection_mode(desync_mode)
        .start_p2p_session(s1)?;
    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(clock))
        .with_violation_observer(observer.clone())
        .with_save_mode(save_mode)
        .with_max_prediction_window(max_prediction)
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_desync_detection_mode(desync_mode)
        .start_p2p_session(s2)?;
    synchronize_sessions_deterministic(&mut sess1, &mut sess2, clock, &SyncConfig::default())
        .expect("Sessions should synchronize");
    drain_sync_events(&mut sess1, &mut sess2);
    Ok((sess1, sess2))
}

/// Asserts that each peer counted and reported the bare frame 4 once as a
/// skip, and that no cell miss was reported for it.
fn assert_bare_frame_four_skipped(
    label: &str,
    observer: &CollectingObserver,
    sessions: [&P2PSession<StubConfig>; 2],
) {
    assert_eq!(
        sessions.map(|sess| sess.metrics().checksum_frames_saved_without_checksum),
        [1, 1],
        "{label}: each peer counts the bare frame once"
    );
    let violations = observer.violations();
    let skipped = violations
        .iter()
        .filter(|violation| {
            violation
                .message
                .contains("Checksum frame 4 was saved without a checksum")
        })
        .count();
    assert_eq!(skipped, 2, "{label}: each peer reports the bare frame once");
    assert!(
        !violations
            .iter()
            .any(|violation| violation.message.contains("Cell not found")),
        "{label}: the bare frame's cell was present, so it is not a cell miss"
    );
}

/// #1069: a scheduled checksum frame saved without a checksum must not block
/// later reports. The send cursor advanced only past a cell that held a
/// checksum, so it stayed on the bare frame until that cell was overwritten.
/// `recover_confirmed_inputs` confirms frames without advancing, so nothing
/// overwrites it: frame 6 was confirmed and saved on both peers but never
/// reported, and desync detection stopped.
#[test]
fn a_checksumless_save_does_not_block_later_checksum_reports() -> Result<(), FortressError> {
    let bare = Frame::new(4);
    for save_mode in [SaveMode::EveryFrame, SaveMode::Sparse] {
        let clock = TestClock::new();
        let observer = Arc::new(CollectingObserver::new());
        let (mut sess1, mut sess2) = checksum_interval_two_pair(&clock, &observer, save_mode, 8)?;

        let (mut stub1, mut stub2) = (GameStub::new(), GameStub::new());
        for frame in 0..8 {
            poll_with_advance(&mut sess1, &mut sess2, &clock, 3);
            sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: frame })?;
            sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: frame })?;
            handle_requests_without_checksum_at(&mut stub1, sess1.advance_frame()?, bare);
            handle_requests_without_checksum_at(&mut stub2, sess2.advance_frame()?, bare);
        }
        assert_eq!(
            [sess1.current_frame(), sess2.current_frame()],
            [Frame::new(8); 2]
        );

        // Hold both peers at frame 8: recovery confirms and reports, but
        // never advances, so no checksum cell is overwritten.
        for _ in 0..40 {
            poll_with_advance(&mut sess1, &mut sess2, &clock, 3);
            handle_requests_without_checksum_at(
                &mut stub1,
                sess1.recover_confirmed_inputs()?,
                bare,
            );
            handle_requests_without_checksum_at(
                &mut stub2,
                sess2.recover_confirmed_inputs()?,
                bare,
            );
        }
        assert_eq!(
            [sess1.current_frame(), sess2.current_frame()],
            [Frame::new(8); 2],
            "{save_mode:?}: recovery must not advance"
        );
        assert!(
            sess1.confirmed_frame() >= Frame::new(7) && sess2.confirmed_frame() >= Frame::new(7),
            "{save_mode:?}: recovery must confirm through frame 7, got {:?}",
            [sess1.confirmed_frame(), sess2.confirmed_frame()]
        );
        assert_eq!(
            [sess1.last_verified_frame(), sess2.last_verified_frame()],
            [Some(Frame::new(6)); 2],
            "{save_mode:?}: frame 6 is confirmed and saved with a checksum on both peers, so \
             it must be reported and verified past the bare frame 4"
        );
        assert_bare_frame_four_skipped(&format!("{save_mode:?}"), &observer, [&sess1, &sess2]);
    }
    Ok(())
}

/// #1069, lockstep: a scheduled frame saved without a checksum used to hold
/// the cursor until its cell was overwritten, then report a lockstep cell
/// miss. It is now skipped at once, and the next scheduled frame verifies.
#[test]
fn a_checksumless_lockstep_save_is_skipped_not_reported_missing() -> Result<(), FortressError> {
    let bare = Frame::new(4);
    let clock = TestClock::new();
    let observer = Arc::new(CollectingObserver::new());
    let (mut sess1, mut sess2) =
        checksum_interval_two_pair(&clock, &observer, SaveMode::EveryFrame, 0)?;
    assert!(sess1.in_lockstep_mode() && sess2.in_lockstep_mode());

    let (mut stub1, mut stub2) = (GameStub::new(), GameStub::new());
    let target = Frame::new(12);
    for step in 0..200_u32 {
        if sess1.current_frame() >= target && sess2.current_frame() >= target {
            break;
        }
        sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: step })?;
        sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: step })?;
        poll_with_advance(&mut sess1, &mut sess2, &clock, 3);
        handle_requests_without_checksum_at(&mut stub1, sess1.advance_frame()?, bare);
        handle_requests_without_checksum_at(&mut stub2, sess2.advance_frame()?, bare);
        poll_with_advance(&mut sess1, &mut sess2, &clock, 2);
    }
    assert!(
        sess1.current_frame() >= target && sess2.current_frame() >= target,
        "both lockstep peers must reach frame {target:?}"
    );
    let verified = [sess1.last_verified_frame(), sess2.last_verified_frame()];
    assert!(
        verified
            .iter()
            .all(|frame| frame.is_some_and(|frame| frame >= Frame::new(6))),
        "lockstep peers must verify past the bare frame 4, got {verified:?}"
    );
    assert_bare_frame_four_skipped("lockstep", &observer, [&sess1, &sess2]);
    Ok(())
}

/// Runs two lockstep peers (`max_prediction == 0`) with `desync_mode` until
/// both reach frame 200. With `ignore_saves`, both applications drop every
/// `SaveGameState`, like the old empty-handler lockstep pattern. Each step both
/// peers add input, poll, and advance; a lockstep peer only advances once the
/// remote input for its frame has arrived, so it never predicts. When
/// `corrupt_from` is set, peer 0 (handle 0, `sess1`) reports corrupted
/// checksums from that frame on.
fn run_lockstep_session(
    desync_mode: DesyncDetection,
    corrupt_from: Option<i32>,
    ignore_saves: bool,
) -> Result<DesyncRun, FortressError> {
    let keep = |request: &FortressRequest<StubConfig>| {
        !(ignore_saves && matches!(request, FortressRequest::SaveGameState { .. }))
    };
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();
    let observer = Arc::new(CollectingObserver::new());

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_violation_observer(observer.clone())
        .with_max_prediction_window(0)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_desync_detection_mode(desync_mode)
        .start_p2p_session(s1)?;
    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_violation_observer(observer.clone())
        .with_max_prediction_window(0)
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_desync_detection_mode(desync_mode)
        .start_p2p_session(s2)?;

    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
        .expect("Sessions should synchronize");
    drain_sync_events(&mut sess1, &mut sess2);

    let mut stub1 = match corrupt_from {
        Some(frame) => CorruptibleGameStub::with_corruption_from(frame),
        None => CorruptibleGameStub::new(),
    };
    let mut stub2 = GameStub::new();
    let target = Frame::new(200);
    let mut saved_frames = Vec::new();
    for step in 0..1000_u32 {
        if sess1.current_frame() >= target && sess2.current_frame() >= target {
            break;
        }
        sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: step })?;
        sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: step })?;
        poll_with_advance(&mut sess1, &mut sess2, &clock, 3);
        let requests = sess1.advance_frame()?;
        saved_frames.extend(requests.iter().filter_map(|request| match request {
            FortressRequest::SaveGameState { frame, .. } => Some(*frame),
            _ => None,
        }));
        stub1.handle_requests(requests.into_iter().filter(keep).collect());
        stub2.handle_requests(sess2.advance_frame()?.into_iter().filter(keep).collect());
        poll_with_advance(&mut sess1, &mut sess2, &clock, 2);
    }

    let desyncs = sess1
        .events()
        .chain(sess2.events())
        .filter(|event| matches!(event, FortressEvent::DesyncDetected { .. }))
        .count();
    let cell_misses = observer
        .violations()
        .iter()
        .filter(|violation| violation.message.contains("Cell not found"))
        .count();
    Ok(DesyncRun {
        desyncs,
        compared: [
            sess1.metrics().checksums_compared,
            sess2.metrics().checksums_compared,
        ],
        cell_misses,
        frames: [sess1.current_frame(), sess2.current_frame()],
        saved_frames,
        actionable_misses: observer
            .violations()
            .iter()
            .filter(|violation| violation.message.contains("or set DesyncDetection::Off"))
            .count(),
        saves_after_load: 0,
        loads: 0,
    })
}

/// #905: lockstep forces `SaveMode::EveryFrame` but never saves, so the
/// checksum cursor never found a saved frame and desync detection silently did
/// nothing. A divergence that persists for 150 frames must be reported.
#[test]
fn lockstep_still_detects_desync() -> Result<(), FortressError> {
    for interval in [1_u32, 10] {
        let run = run_lockstep_session(DesyncDetection::On { interval }, Some(50), false)?;
        assert!(
            run.frames.iter().all(|&frame| frame >= Frame::new(200)),
            "both lockstep peers must reach frame 200, got {:?}",
            run.frames
        );
        assert!(
            run.desyncs > 0,
            "lockstep with DesyncDetection::On {{ interval: {interval} }} must detect a \
             divergence that persists for 150 frames (compared {:?})",
            run.compared
        );
    }
    Ok(())
}

/// #905 companion: with no divergence, both lockstep peers compare checksums,
/// and none of those comparisons is a false `DesyncDetected`.
#[test]
fn lockstep_compares_checksums_without_false_desync() -> Result<(), FortressError> {
    for interval in [1_u32, 10] {
        let run = run_lockstep_session(DesyncDetection::On { interval }, None, false)?;
        assert!(
            run.frames.iter().all(|&frame| frame >= Frame::new(200)),
            "both lockstep peers must reach frame 200, got {:?}",
            run.frames
        );
        assert_eq!(
            run.desyncs, 0,
            "interval {interval}: matching lockstep peers must not report a desync"
        );
        assert!(
            run.compared.iter().all(|&compared| compared > 0),
            "interval {interval}: both lockstep peers must compare checksums, got {:?}",
            run.compared
        );
        assert_eq!(
            run.cell_misses, 0,
            "interval {interval}: lockstep never skips a scheduled checksum frame"
        );
    }
    Ok(())
}

/// #905 acceptance: lockstep with desync detection off requests no saves, and
/// with it on requests exactly one checksum save per scheduled frame.
#[test]
fn lockstep_saves_only_scheduled_checksum_frames() -> Result<(), FortressError> {
    let off = run_lockstep_session(DesyncDetection::Off, None, false)?;
    assert!(
        off.saved_frames.is_empty(),
        "lockstep without desync detection must not save, got {:?}",
        off.saved_frames
    );

    let on = run_lockstep_session(DesyncDetection::On { interval: 10 }, None, false)?;
    let scheduled: Vec<Frame> = (1..=19).map(|step| Frame::new(step * 10)).collect();
    assert_eq!(
        on.saved_frames.get(..scheduled.len()),
        Some(scheduled.as_slice()),
        "lockstep must save each scheduled frame once, in order"
    );
    assert!(
        on.saved_frames.len() <= scheduled.len() + 1,
        "at most frame 200 may follow, got {:?}",
        on.saved_frames
    );
    Ok(())
}

/// #905 migration: a lockstep application that still ignores saves gets an
/// actionable Warning per scheduled frame instead of silent non-detection, and
/// no false desync.
#[test]
fn lockstep_ignoring_checksum_saves_is_reported() -> Result<(), FortressError> {
    let run = run_lockstep_session(DesyncDetection::On { interval: 10 }, None, true)?;
    assert_eq!(run.desyncs, 0, "ignored saves must not look like a desync");
    assert_eq!(
        run.compared,
        [0, 0],
        "nothing to compare without saved checksums"
    );
    assert!(
        run.cell_misses >= 2 * 19,
        "each peer reports each scheduled frame it could not checksum, got {}",
        run.cell_misses
    );
    assert_eq!(
        run.actionable_misses, run.cell_misses,
        "every lockstep miss must say how to fix it"
    );
    Ok(())
}

#[test]
fn test_desyncs_and_input_delay_no_panic() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();
    let desync_mode = DesyncDetection::On { interval: 100 };

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_input_delay(5)
        .unwrap()
        .with_desync_detection_mode(desync_mode)
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_input_delay(5)
        .unwrap()
        .with_desync_detection_mode(desync_mode)
        .start_p2p_session(s2)?;

    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
        .expect("Sessions should synchronize");
    drain_sync_events(&mut sess1, &mut sess2);

    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();

    // run normally for some frames (past first desync interval)
    for i in 0..150 {
        poll_with_advance(&mut sess1, &mut sess2, &clock, 3);

        sess1
            .add_local_input(PlayerHandle::new(0), StubInput { inp: i })
            .unwrap();
        sess2
            .add_local_input(PlayerHandle::new(1), StubInput { inp: i })
            .unwrap();

        let requests1 = sess1.advance_frame().unwrap();
        let requests2 = sess2.advance_frame().unwrap();

        stub1.handle_requests(requests1);
        stub2.handle_requests(requests2);
    }

    Ok(())
}

/// Test 3-player P2P session synchronization and frame advancement.
/// This tests the multi-player scenario with 3 independent peers.
#[test]
fn test_three_player_session() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, s3, a1, a2, a3) = create_channel_triple();
    let pc = protocol_config(&clock);

    // Player 1: local=0, remote=1,2
    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(pc.clone())
        .with_num_players(3)
        .unwrap()
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .add_player(PlayerType::Remote(a3), PlayerHandle::new(2))?
        .start_p2p_session(s1)?;

    // Player 2: local=1, remote=0,2
    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(pc.clone())
        .with_num_players(3)
        .unwrap()
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .add_player(PlayerType::Remote(a3), PlayerHandle::new(2))?
        .start_p2p_session(s2)?;

    // Player 3: local=2, remote=0,1
    let mut sess3 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(pc)
        .with_num_players(3)
        .unwrap()
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .add_player(PlayerType::Local, PlayerHandle::new(2))?
        .start_p2p_session(s3)?;

    // All sessions should start in Synchronizing state
    assert_eq!(sess1.current_state(), SessionState::Synchronizing);
    assert_eq!(sess2.current_state(), SessionState::Synchronizing);
    assert_eq!(sess3.current_state(), SessionState::Synchronizing);

    // Synchronize all peers
    for _ in 0..100 {
        sess1.poll_remote_clients();
        sess2.poll_remote_clients();
        sess3.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // All sessions should now be Running
    assert_eq!(sess1.current_state(), SessionState::Running);
    assert_eq!(sess2.current_state(), SessionState::Running);
    assert_eq!(sess3.current_state(), SessionState::Running);

    // Create game stubs for each player
    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();
    let mut stub3 = GameStub::new();

    // Advance frames
    let reps = 20;
    for i in 0..reps {
        // Poll with virtual time advancement
        for _ in 0..3 {
            sess1.poll_remote_clients();
            sess2.poll_remote_clients();
            sess3.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }

        // Each player adds their local input
        sess1
            .add_local_input(PlayerHandle::new(0), StubInput { inp: i })
            .unwrap();
        sess2
            .add_local_input(PlayerHandle::new(1), StubInput { inp: i })
            .unwrap();
        sess3
            .add_local_input(PlayerHandle::new(2), StubInput { inp: i })
            .unwrap();

        // Advance frames
        let requests1 = sess1.advance_frame().unwrap();
        let requests2 = sess2.advance_frame().unwrap();
        let requests3 = sess3.advance_frame().unwrap();

        stub1.handle_requests(requests1);
        stub2.handle_requests(requests2);
        stub3.handle_requests(requests3);

        // All game states should have advanced
        assert_eq!(stub1.gs.frame, i as i32 + 1);
        assert_eq!(stub2.gs.frame, i as i32 + 1);
        assert_eq!(stub3.gs.frame, i as i32 + 1);
    }

    Ok(())
}

/// Test 4-player P2P session synchronization and frame advancement.
#[test]
fn test_four_player_session() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, s3, s4, a1, a2, a3, a4) = create_channel_quad();
    let pc = protocol_config(&clock);

    // Player 1
    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(pc.clone())
        .with_num_players(4)
        .unwrap()
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .add_player(PlayerType::Remote(a3), PlayerHandle::new(2))?
        .add_player(PlayerType::Remote(a4), PlayerHandle::new(3))?
        .start_p2p_session(s1)?;

    // Player 2
    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(pc.clone())
        .with_num_players(4)
        .unwrap()
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .add_player(PlayerType::Remote(a3), PlayerHandle::new(2))?
        .add_player(PlayerType::Remote(a4), PlayerHandle::new(3))?
        .start_p2p_session(s2)?;

    // Player 3
    let mut sess3 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(pc.clone())
        .with_num_players(4)
        .unwrap()
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .add_player(PlayerType::Local, PlayerHandle::new(2))?
        .add_player(PlayerType::Remote(a4), PlayerHandle::new(3))?
        .start_p2p_session(s3)?;

    // Player 4
    let mut sess4 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(pc)
        .with_num_players(4)
        .unwrap()
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .add_player(PlayerType::Remote(a3), PlayerHandle::new(2))?
        .add_player(PlayerType::Local, PlayerHandle::new(3))?
        .start_p2p_session(s4)?;

    // Synchronize all peers
    for _ in 0..150 {
        sess1.poll_remote_clients();
        sess2.poll_remote_clients();
        sess3.poll_remote_clients();
        sess4.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // All sessions should be Running
    assert_eq!(sess1.current_state(), SessionState::Running);
    assert_eq!(sess2.current_state(), SessionState::Running);
    assert_eq!(sess3.current_state(), SessionState::Running);
    assert_eq!(sess4.current_state(), SessionState::Running);

    // Create game stubs for each player
    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();
    let mut stub3 = GameStub::new();
    let mut stub4 = GameStub::new();

    // Advance frames
    let reps = 15;
    for i in 0..reps {
        // Poll with virtual time advancement
        for _ in 0..3 {
            sess1.poll_remote_clients();
            sess2.poll_remote_clients();
            sess3.poll_remote_clients();
            sess4.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }

        // Each player adds their local input
        sess1
            .add_local_input(PlayerHandle::new(0), StubInput { inp: i })
            .unwrap();
        sess2
            .add_local_input(PlayerHandle::new(1), StubInput { inp: i })
            .unwrap();
        sess3
            .add_local_input(PlayerHandle::new(2), StubInput { inp: i })
            .unwrap();
        sess4
            .add_local_input(PlayerHandle::new(3), StubInput { inp: i })
            .unwrap();

        // Advance frames
        let requests1 = sess1.advance_frame().unwrap();
        let requests2 = sess2.advance_frame().unwrap();
        let requests3 = sess3.advance_frame().unwrap();
        let requests4 = sess4.advance_frame().unwrap();

        stub1.handle_requests(requests1);
        stub2.handle_requests(requests2);
        stub3.handle_requests(requests3);
        stub4.handle_requests(requests4);

        // All game states should have advanced
        assert_eq!(stub1.gs.frame, i as i32 + 1);
        assert_eq!(stub2.gs.frame, i as i32 + 1);
        assert_eq!(stub3.gs.frame, i as i32 + 1);
        assert_eq!(stub4.gs.frame, i as i32 + 1);
    }

    Ok(())
}

/// Regression test for frame 0 rollback edge case.
///
/// This test verifies that when a misprediction is detected at frame 0
/// (the first frame), the session handles it gracefully without crashing.
#[test]
fn test_misprediction_at_frame_0_no_crash() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();

    // Create sessions with 0 input delay to maximize prediction window
    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_input_delay(0)
        .unwrap()
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_input_delay(0)
        .unwrap()
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_p2p_session(s2)?;

    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
        .expect("Sessions should synchronize");

    assert_eq!(sess1.current_state(), SessionState::Running);
    assert_eq!(sess2.current_state(), SessionState::Running);

    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();

    // Add local inputs at frame 0
    // Use different inputs to force a misprediction when input arrives
    sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: 100 })?;
    sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: 200 })?;

    // Advance sess1 before inputs are exchanged - this should predict sess2's input
    sess1.poll_remote_clients();
    let requests1 = sess1.advance_frame()?;
    stub1.handle_requests(requests1);

    // Now exchange messages with virtual time to allow proper message processing
    // sess2's actual input (200) will differ from sess1's prediction (0)
    poll_with_advance(&mut sess1, &mut sess2, &clock, 10);

    // Advance sess2 normally
    let requests2 = sess2.advance_frame()?;
    stub2.handle_requests(requests2);

    // Continue exchanging - this may trigger the misprediction correction at frame 0
    // The key is that advance_frame should NOT panic with "must load frame in the past"
    poll_with_advance(&mut sess1, &mut sess2, &clock, 50);

    // Continue advancing frames to verify the session remains stable
    for i in 1..10 {
        poll_with_advance(&mut sess1, &mut sess2, &clock, 1);

        sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: i })?;
        sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: i })?;

        let requests1 = sess1.advance_frame()?;
        let requests2 = sess2.advance_frame()?;

        stub1.handle_requests(requests1);
        stub2.handle_requests(requests2);

        poll_with_advance(&mut sess1, &mut sess2, &clock, 5);
    }

    // Both sessions should have advanced past frame 0 without crashing
    assert!(stub1.gs.frame >= 10);
    assert!(stub2.gs.frame >= 10);

    Ok(())
}

// ============================================================================
// Data-Driven Tests for Session Synchronization
// ============================================================================

/// Test case configuration for data-driven synchronization tests.
#[derive(Debug, Clone)]
struct SyncTestCase {
    /// Name of the test case for error reporting
    name: &'static str,
    /// Input delay for session 1
    input_delay_1: usize,
    /// Input delay for session 2
    input_delay_2: usize,
    /// Number of frames to advance after sync
    frames_to_advance: u32,
    /// Whether to expect successful sync
    expect_success: bool,
}

/// Data-driven tests for session synchronization with various configurations.
#[test]
fn test_synchronization_data_driven() {
    let test_cases = [
        SyncTestCase {
            name: "zero_input_delay",
            input_delay_1: 0,
            input_delay_2: 0,
            frames_to_advance: 20,
            expect_success: true,
        },
        SyncTestCase {
            name: "symmetric_input_delay_2",
            input_delay_1: 2,
            input_delay_2: 2,
            frames_to_advance: 20,
            expect_success: true,
        },
        SyncTestCase {
            name: "symmetric_input_delay_5",
            input_delay_1: 5,
            input_delay_2: 5,
            frames_to_advance: 20,
            expect_success: true,
        },
        SyncTestCase {
            name: "asymmetric_input_delay_0_3",
            input_delay_1: 0,
            input_delay_2: 3,
            frames_to_advance: 20,
            expect_success: true,
        },
        SyncTestCase {
            name: "asymmetric_input_delay_3_0",
            input_delay_1: 3,
            input_delay_2: 0,
            frames_to_advance: 20,
            expect_success: true,
        },
        SyncTestCase {
            name: "asymmetric_input_delay_2_5",
            input_delay_1: 2,
            input_delay_2: 5,
            frames_to_advance: 20,
            expect_success: true,
        },
        SyncTestCase {
            name: "high_input_delay_8",
            input_delay_1: 8,
            input_delay_2: 8,
            frames_to_advance: 30,
            expect_success: true,
        },
    ];

    for case in test_cases.iter() {
        let result = run_sync_test_case(case);

        if case.expect_success {
            assert!(
                result.is_ok(),
                "Test case '{}' should succeed but got error: {:?}",
                case.name,
                result.err()
            );
        } else {
            assert!(
                result.is_err(),
                "Test case '{}' should fail but succeeded",
                case.name
            );
        }
    }
}

/// Runs a single synchronization test case using deterministic infrastructure.
#[track_caller]
fn run_sync_test_case(case: &SyncTestCase) -> Result<(), Box<dyn std::error::Error>> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_input_delay(case.input_delay_1)
        .unwrap()
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_input_delay(case.input_delay_2)
        .unwrap()
        .start_p2p_session(s2)?;

    // Synchronize using deterministic helper
    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())?;

    // Drain sync events
    drain_sync_events(&mut sess1, &mut sess2);

    // Advance frames
    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();

    for i in 0..case.frames_to_advance {
        poll_with_advance(&mut sess1, &mut sess2, &clock, 3);

        sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: i })?;
        sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: i })?;

        let requests1 = sess1.advance_frame()?;
        let requests2 = sess2.advance_frame()?;

        stub1.handle_requests(requests1);
        stub2.handle_requests(requests2);
    }

    // Verify frames advanced
    assert!(
        stub1.gs.frame >= case.frames_to_advance as i32,
        "[{}] stub1 should have advanced to at least frame {}, got {} (input_delay_1: {}, input_delay_2: {})",
        case.name,
        case.frames_to_advance,
        stub1.gs.frame,
        case.input_delay_1,
        case.input_delay_2
    );
    assert!(
        stub2.gs.frame >= case.frames_to_advance as i32,
        "[{}] stub2 should have advanced to at least frame {}, got {} (input_delay_1: {}, input_delay_2: {})",
        case.name,
        case.frames_to_advance,
        stub2.gs.frame,
        case.input_delay_1,
        case.input_delay_2
    );

    // Verify no unexpected events
    let events1: Vec<_> = sess1.events().collect();
    let events2: Vec<_> = sess2.events().collect();
    assert!(
        events1.is_empty(),
        "[{}] Session 1 should have no unexpected events, got: {:?}",
        case.name,
        events1
    );
    assert!(
        events2.is_empty(),
        "[{}] Session 2 should have no unexpected events, got: {:?}",
        case.name,
        events2
    );

    Ok(())
}

/// Test that the synchronization helper correctly handles edge cases.
///
/// This test specifically verifies the fix for the original bug where
/// using `&&` instead of `||` in the synchronization condition could
/// cause the loop to exit prematurely when only one session was Running.
#[test]
fn test_sync_helper_both_sessions_must_be_running() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_p2p_session(s2)?;

    // Initial state should be Synchronizing
    assert_eq!(
        sess1.current_state(),
        SessionState::Synchronizing,
        "Session 1 should start in Synchronizing state"
    );
    assert_eq!(
        sess2.current_state(),
        SessionState::Synchronizing,
        "Session 2 should start in Synchronizing state"
    );

    // Use the deterministic helper to synchronize
    let result =
        synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default());

    // Should succeed
    assert!(
        result.is_ok(),
        "Synchronization should succeed: {:?}",
        result
    );

    // CRITICAL: Both sessions MUST be Running after the helper returns
    assert_eq!(
        sess1.current_state(),
        SessionState::Running,
        "Session 1 MUST be Running after synchronize_sessions returns"
    );
    assert_eq!(
        sess2.current_state(),
        SessionState::Running,
        "Session 2 MUST be Running after synchronize_sessions returns"
    );

    Ok(())
}

/// Test desync detection with various checksum intervals (data-driven).
///
/// Uses `CorruptibleGameStub` which corrupts checksums during save operations
/// rather than corrupting state before `handle_requests`.
#[test]
fn test_desync_detection_intervals_data_driven() -> Result<(), FortressError> {
    struct DesyncTestCase {
        name: &'static str,
        interval: u32,
        max_prediction: usize,
        corrupt_from_frame: i32,
        total_frames: u32,
        expected_desync_frame: i32,
    }

    let test_cases = [
        DesyncTestCase {
            name: "interval_10_quick_detection",
            interval: 10,
            max_prediction: 16,
            corrupt_from_frame: 15,
            total_frames: 50,
            expected_desync_frame: 20,
        },
        DesyncTestCase {
            name: "interval_25_medium_detection",
            interval: 25,
            max_prediction: 32,
            corrupt_from_frame: 30,
            total_frames: 80,
            expected_desync_frame: 50,
        },
        DesyncTestCase {
            name: "interval_20_corruption_just_after_checksum",
            interval: 20,
            max_prediction: 24,
            corrupt_from_frame: 21,
            total_frames: 70,
            expected_desync_frame: 40,
        },
        DesyncTestCase {
            name: "interval_20_corruption_just_before_checksum",
            interval: 20,
            max_prediction: 24,
            corrupt_from_frame: 19,
            total_frames: 50,
            expected_desync_frame: 20,
        },
        DesyncTestCase {
            name: "interval_15_corruption_at_boundary",
            interval: 15,
            max_prediction: 20,
            corrupt_from_frame: 30,
            total_frames: 60,
            expected_desync_frame: 30,
        },
        DesyncTestCase {
            name: "interval_10_corruption_from_start",
            interval: 10,
            max_prediction: 16,
            corrupt_from_frame: 0,
            total_frames: 30,
            expected_desync_frame: 10,
        },
        DesyncTestCase {
            name: "interval_40_large_detection",
            interval: 40,
            max_prediction: 48,
            corrupt_from_frame: 45,
            total_frames: 100,
            expected_desync_frame: 80,
        },
        DesyncTestCase {
            name: "interval_12_corruption_at_first_checksum",
            interval: 12,
            max_prediction: 16,
            corrupt_from_frame: 12,
            total_frames: 40,
            expected_desync_frame: 12,
        },
    ];

    for case in test_cases.iter() {
        let clock = TestClock::new();
        let (s1, s2, a1, a2) = create_channel_pair();
        let desync_mode = DesyncDetection::On {
            interval: case.interval,
        };

        let mut sess1 = SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .add_player(PlayerType::Local, PlayerHandle::new(0))?
            .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
            .with_desync_detection_mode(desync_mode)
            .with_max_prediction_window(case.max_prediction)
            .start_p2p_session(s1)?;

        let mut sess2 = SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
            .add_player(PlayerType::Local, PlayerHandle::new(1))?
            .with_desync_detection_mode(desync_mode)
            .with_max_prediction_window(case.max_prediction)
            .start_p2p_session(s2)?;

        // Synchronize
        synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())
            .unwrap_or_else(|e| panic!("[{}] sync failed: {}", case.name, e));
        drain_sync_events(&mut sess1, &mut sess2);

        // Use CorruptibleGameStub for peer 1
        let mut stub1 = CorruptibleGameStub::with_corruption_from(case.corrupt_from_frame);
        let mut stub2 = GameStub::new();

        // Run all frames
        for frame_num in 0..case.total_frames {
            poll_with_advance(&mut sess1, &mut sess2, &clock, 3);

            sess1
                .add_local_input(PlayerHandle::new(0), StubInput { inp: frame_num })
                .unwrap();
            sess2
                .add_local_input(PlayerHandle::new(1), StubInput { inp: frame_num })
                .unwrap();

            let requests1 = sess1.advance_frame().unwrap();
            let requests2 = sess2.advance_frame().unwrap();

            stub1.handle_requests(requests1);
            stub2.handle_requests(requests2);
        }

        // Check for desync events
        let events1: Vec<_> = sess1.events().collect();
        let events2: Vec<_> = sess2.events().collect();

        assert!(
            !events1.is_empty(),
            "[{}] Expected desync event for Session 1, got none. \
             Config: interval={}, max_pred={}, corrupt_from={}, total_frames={}, \
             expected_desync_frame={}",
            case.name,
            case.interval,
            case.max_prediction,
            case.corrupt_from_frame,
            case.total_frames,
            case.expected_desync_frame
        );
        assert!(
            !events2.is_empty(),
            "[{}] Expected desync event for Session 2, got none. \
             Config: interval={}, max_pred={}, corrupt_from={}, total_frames={}, \
             expected_desync_frame={}",
            case.name,
            case.interval,
            case.max_prediction,
            case.corrupt_from_frame,
            case.total_frames,
            case.expected_desync_frame
        );

        // Verify the desync frame matches expectation
        if let FortressEvent::DesyncDetected {
            frame,
            local_checksum,
            remote_checksum,
            ..
        } = &events1[0]
        {
            assert_eq!(
                *frame,
                case.expected_desync_frame,
                "[{}] Desync frame mismatch. \
                 Expected frame {} (first checksum frame >= corrupt_from {}). \
                 Got frame {}. local_checksum={:#x}, remote_checksum={:#x}. \
                 Config: interval={}, max_pred={}, total_frames={}",
                case.name,
                case.expected_desync_frame,
                case.corrupt_from_frame,
                frame,
                local_checksum,
                remote_checksum,
                case.interval,
                case.max_prediction,
                case.total_frames
            );
            assert_ne!(
                local_checksum, remote_checksum,
                "[{}] Checksums should differ in DesyncDetected event",
                case.name
            );
        } else {
            panic!(
                "[{}] Expected DesyncDetected event as first event, got {:?}. \
                 All events: {:?}.",
                case.name, events1[0], events1,
            );
        }

        // Verify Session 2 also detected at the same frame
        if let FortressEvent::DesyncDetected { frame, .. } = &events2[0] {
            assert_eq!(
                *frame, case.expected_desync_frame,
                "[{}] Session 2 desync frame mismatch. All Session 2 events: {:?}.",
                case.name, events2,
            );
        } else if !events2.is_empty() {
            panic!(
                "[{}] Session 2: Expected DesyncDetected event as first event, got {:?}.",
                case.name, events2[0],
            );
        }
    }

    Ok(())
}

// ============================================================================
// Polling Robustness Tests
// ============================================================================

/// Test case for timing robustness testing.
#[derive(Debug, Clone)]
struct TimingTestCase {
    /// Name of the test case for error reporting
    name: &'static str,
    /// Number of poll iterations per frame
    polls_per_frame: usize,
    /// Number of frames to advance
    frames: u32,
    /// Input delay for both sessions
    input_delay: usize,
}

/// Data-driven tests for polling robustness.
#[test]
fn test_polling_robustness_data_driven() {
    let test_cases = [
        TimingTestCase {
            name: "single_poll_many_frames",
            polls_per_frame: 1,
            frames: 30,
            input_delay: 0,
        },
        TimingTestCase {
            name: "triple_poll_many_frames",
            polls_per_frame: 3,
            frames: 30,
            input_delay: 0,
        },
        TimingTestCase {
            name: "heavy_poll_few_frames",
            polls_per_frame: 10,
            frames: 10,
            input_delay: 0,
        },
        TimingTestCase {
            name: "single_poll_with_delay",
            polls_per_frame: 1,
            frames: 20,
            input_delay: 3,
        },
        TimingTestCase {
            name: "triple_poll_with_delay",
            polls_per_frame: 3,
            frames: 20,
            input_delay: 3,
        },
        TimingTestCase {
            name: "high_delay_triple_poll",
            polls_per_frame: 3,
            frames: 25,
            input_delay: 7,
        },
    ];

    for case in test_cases.iter() {
        let result = run_timing_test_case(case);

        assert!(
            result.is_ok(),
            "Test case '{}' should succeed but got error: {:?}",
            case.name,
            result.err()
        );
    }
}

/// Runs a single timing robustness test case using deterministic infrastructure.
#[track_caller]
fn run_timing_test_case(case: &TimingTestCase) -> Result<(), Box<dyn std::error::Error>> {
    let clock = TestClock::new();
    let (s1, s2, a1, a2) = create_channel_pair();

    let mut sess1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(a2), PlayerHandle::new(1))?
        .with_input_delay(case.input_delay)
        .unwrap()
        .start_p2p_session(s1)?;

    let mut sess2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Remote(a1), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_input_delay(case.input_delay)
        .unwrap()
        .start_p2p_session(s2)?;

    // Synchronize using deterministic helper
    synchronize_sessions_deterministic(&mut sess1, &mut sess2, &clock, &SyncConfig::default())?;

    // Drain sync events
    drain_sync_events(&mut sess1, &mut sess2);

    // Advance frames with the specified polling pattern
    let mut stub1 = GameStub::new();
    let mut stub2 = GameStub::new();

    for i in 0..case.frames {
        // Poll with the specified number of iterations using virtual time
        for _ in 0..case.polls_per_frame {
            sess1.poll_remote_clients();
            sess2.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }

        sess1.add_local_input(PlayerHandle::new(0), StubInput { inp: i })?;
        sess2.add_local_input(PlayerHandle::new(1), StubInput { inp: i })?;

        let requests1 = sess1.advance_frame()?;
        let requests2 = sess2.advance_frame()?;

        stub1.handle_requests(requests1);
        stub2.handle_requests(requests2);
    }

    // Verify frames advanced
    assert!(
        stub1.gs.frame >= case.frames as i32,
        "[{}] stub1 should have advanced to at least frame {}, got {} \
         (polls_per_frame: {}, input_delay: {})",
        case.name,
        case.frames,
        stub1.gs.frame,
        case.polls_per_frame,
        case.input_delay
    );
    assert!(
        stub2.gs.frame >= case.frames as i32,
        "[{}] stub2 should have advanced to at least frame {}, got {} \
         (polls_per_frame: {}, input_delay: {})",
        case.name,
        case.frames,
        stub2.gs.frame,
        case.polls_per_frame,
        case.input_delay
    );

    Ok(())
}

// ==========================================
// P2PSession local_player_handle_required Tests
// ==========================================

#[test]
fn p2p_session_local_player_handle_required_with_one_local_returns_ok() -> Result<(), FortressError>
{
    let clock = TestClock::new();
    let (socket, _addr0) = create_unconnected_socket(10000);
    let remote_addr: SocketAddr = ([127, 0, 0, 1], 10001).into();

    let sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .start_p2p_session(socket)?;

    let result = sess.local_player_handle_required();
    assert!(result.is_ok());
    assert_eq!(result.unwrap(), PlayerHandle::new(0));
    Ok(())
}

#[test]
fn p2p_session_local_player_handle_required_with_zero_local_returns_error(
) -> Result<(), FortressError> {
    use fortress_rollback::InvalidRequestKind;

    let clock = TestClock::new();
    let (socket, _addr0) = create_unconnected_socket(10000);
    let remote_addr1: SocketAddr = ([127, 0, 0, 1], 10001).into();
    let remote_addr2: SocketAddr = ([127, 0, 0, 1], 10002).into();

    let sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(remote_addr1), PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr2), PlayerHandle::new(1))?
        .start_p2p_session(socket)?;

    let result = sess.local_player_handle_required();
    assert!(result.is_err());

    let err = result.unwrap_err();
    match err {
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::NoLocalPlayers,
        } => (), // Expected
        _ => panic!("Expected NoLocalPlayers error, got: {:?}", err),
    }
    Ok(())
}

#[test]
fn p2p_session_local_player_handle_required_with_multiple_local_returns_error(
) -> Result<(), FortressError> {
    use fortress_rollback::InvalidRequestKind;

    let clock = TestClock::new();
    let (socket, _addr0) = create_unconnected_socket(10000);

    let sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_p2p_session(socket)?;

    let result = sess.local_player_handle_required();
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
    Ok(())
}

// ==========================================
// P2PSession remote_player_handle_required Tests
// ==========================================

#[test]
fn p2p_session_remote_player_handle_required_with_one_remote_returns_ok(
) -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (socket, _addr0) = create_unconnected_socket(10000);
    let remote_addr: SocketAddr = ([127, 0, 0, 1], 10001).into();

    let sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .start_p2p_session(socket)?;

    let result = sess.remote_player_handle_required();
    assert!(result.is_ok());
    assert_eq!(result.unwrap(), PlayerHandle::new(1));
    Ok(())
}

#[test]
fn p2p_session_remote_player_handle_required_with_zero_remote_returns_error(
) -> Result<(), FortressError> {
    use fortress_rollback::InvalidRequestKind;

    let clock = TestClock::new();
    let (socket, _addr0) = create_unconnected_socket(10000);

    let sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_p2p_session(socket)?;

    let result = sess.remote_player_handle_required();
    assert!(result.is_err());

    let err = result.unwrap_err();
    match err {
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::NoRemotePlayers,
        } => (), // Expected
        _ => panic!("Expected NoRemotePlayers error, got: {:?}", err),
    }
    Ok(())
}

#[test]
fn p2p_session_remote_player_handle_required_with_multiple_remote_returns_error(
) -> Result<(), FortressError> {
    use fortress_rollback::InvalidRequestKind;

    let clock = TestClock::new();
    let (socket, _addr0) = create_unconnected_socket(10000);
    let remote_addr1: SocketAddr = ([127, 0, 0, 1], 10001).into();
    let remote_addr2: SocketAddr = ([127, 0, 0, 1], 10002).into();

    let sess = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(3)?
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr1), PlayerHandle::new(1))?
        .add_player(PlayerType::Remote(remote_addr2), PlayerHandle::new(2))?
        .start_p2p_session(socket)?;

    let result = sess.remote_player_handle_required();
    assert!(result.is_err());

    let err = result.unwrap_err();
    match err {
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::MultipleRemotePlayers { count },
        } => {
            assert_eq!(count, 2);
        },
        _ => panic!("Expected MultipleRemotePlayers error, got: {:?}", err),
    }
    Ok(())
}
