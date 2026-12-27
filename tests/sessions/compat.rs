//! Public-session protocol-v1 compatibility regressions.

#![allow(clippy::expect_used)]

use crate::common::stubs::StubConfig;
use crate::common::{create_channel_pair, TestClock, POLL_INTERVAL_DETERMINISTIC};
use fortress_rollback::{
    FortressError, FortressEvent, IncompatibleSessionReason, InputQueueConfig, PlayerHandle,
    PlayerType, ProtocolConfig, SessionBuilder, SessionState,
};
use std::time::{Duration, Instant};

fn protocol_config(clock: &TestClock, seed: u64) -> ProtocolConfig {
    ProtocolConfig {
        clock: Some(clock.as_protocol_clock()),
        protocol_rng_seed: Some(seed),
        ..ProtocolConfig::default()
    }
}

#[test]
fn mismatched_player_counts_fail_both_handshakes_once_without_timeout() -> Result<(), FortressError>
{
    let clock = TestClock::new();
    let (socket_a, socket_b, addr_a, addr_b) = create_channel_pair();
    let mut session_a = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock, 1))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(addr_b), PlayerHandle::new(1))?
        .start_p2p_session(socket_a)?;
    let mut session_b = SessionBuilder::<StubConfig>::new()
        .with_num_players(3)?
        .with_protocol_config(protocol_config(&clock, 2))
        .add_player(PlayerType::Remote(addr_a), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .add_player(PlayerType::Local, PlayerHandle::new(2))?
        .start_p2p_session(socket_b)?;

    for _ in 0..6 {
        session_a.poll_remote_clients();
        session_b.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    let events_a: Vec<_> = session_a.events().collect();
    let events_b: Vec<_> = session_b.events().collect();
    assert_eq!(
        events_a
            .iter()
            .filter(|event| matches!(event, FortressEvent::IncompatibleSession { .. }))
            .count(),
        1
    );
    assert_eq!(
        events_b
            .iter()
            .filter(|event| matches!(event, FortressEvent::IncompatibleSession { .. }))
            .count(),
        1
    );
    assert!(events_a.iter().any(|event| matches!(
        event,
        FortressEvent::IncompatibleSession {
            addr,
            reason: IncompatibleSessionReason::NumPlayers { ours: 2, theirs: 3 },
        } if *addr == addr_b
    )));
    assert!(events_b.iter().any(|event| matches!(
        event,
        FortressEvent::IncompatibleSession {
            addr,
            reason: IncompatibleSessionReason::NumPlayers { ours: 3, theirs: 2 },
        } if *addr == addr_a
    )));
    assert!(events_a
        .iter()
        .all(|event| !matches!(event, FortressEvent::Synchronized { .. })));
    assert!(events_b
        .iter()
        .all(|event| !matches!(event, FortressEvent::Synchronized { .. })));
    assert_eq!(session_a.current_state(), SessionState::Synchronizing);
    assert_eq!(session_b.current_state(), SessionState::Synchronizing);

    clock.advance(std::time::Duration::from_secs(21));
    for _ in 0..3 {
        session_a.poll_remote_clients();
        session_b.poll_remote_clients();
    }
    assert!(session_a.events().all(|event| !matches!(
        event,
        FortressEvent::SyncTimeout { .. } | FortressEvent::Synchronized { .. }
    )));
    assert!(session_b.events().all(|event| !matches!(
        event,
        FortressEvent::SyncTimeout { .. } | FortressEvent::Synchronized { .. }
    )));
    assert_eq!(session_a.current_state(), SessionState::Synchronizing);
    assert_eq!(session_b.current_state(), SessionState::Synchronizing);

    Ok(())
}

#[test]
fn spectator_translates_host_config_mismatch_and_remains_synchronizing() -> Result<(), FortressError>
{
    let clock = TestClock::new();
    let (host_socket, spectator_socket, host_addr, spectator_addr) = create_channel_pair();
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock, 3))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .add_player(PlayerType::Spectator(spectator_addr), PlayerHandle::new(2))?
        .start_p2p_session(host_socket)?;
    let mut spectator = SessionBuilder::<StubConfig>::new()
        .with_num_players(3)?
        .with_protocol_config(protocol_config(&clock, 4))
        .start_spectator_session(host_addr, spectator_socket)
        .expect("valid spectator configuration should start");

    for _ in 0..6 {
        spectator.poll_remote_clients();
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    let events: Vec<_> = spectator.events().collect();
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, FortressEvent::IncompatibleSession { .. }))
            .count(),
        1
    );
    assert!(events.iter().any(|event| matches!(
        event,
        FortressEvent::IncompatibleSession {
            addr,
            reason: IncompatibleSessionReason::NumPlayers { ours: 3, theirs: 2 },
        } if *addr == host_addr
    )));
    assert!(events
        .iter()
        .all(|event| !matches!(event, FortressEvent::Synchronized { .. })));
    assert_eq!(spectator.current_state(), SessionState::Synchronizing);

    Ok(())
}

/// #912: P2P input rings hold `2 * queue_length` inputs (#894), which covers
/// every legal delay pair only when both peers use the same `queue_length`.
/// Peer A uses `InputQueueConfig::minimal()` (32, a 64-slot ring) and peer B
/// the default 128 with its prediction window of 8, so B can legally run
/// delay 119 and outgrow A's ring. The handshake must reject the pair before
/// either session runs, naming the mismatch on both sides.
#[test]
fn mismatched_queue_lengths_fail_the_handshake_before_running() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (socket_a, socket_b, addr_a, addr_b) = create_channel_pair();
    let mut session_a = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock, 5))
        .with_input_queue_config(InputQueueConfig::minimal())
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(addr_b), PlayerHandle::new(1))?
        .start_p2p_session(socket_a)?;
    let mut session_b = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock, 6))
        .with_max_prediction_window(8)
        .add_player(PlayerType::Remote(addr_a), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .with_input_delay(119)?
        .start_p2p_session(socket_b)?;

    for _ in 0..6 {
        session_a.poll_remote_clients();
        session_b.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    let events_a: Vec<_> = session_a.events().collect();
    let events_b: Vec<_> = session_b.events().collect();
    for (events, addr, ours, theirs) in [(&events_a, addr_b, 32, 128), (&events_b, addr_a, 128, 32)]
    {
        let incompatible: Vec<_> = events
            .iter()
            .filter(|event| matches!(event, FortressEvent::IncompatibleSession { .. }))
            .collect();
        assert_eq!(
            incompatible.len(),
            1,
            "exactly one incompatibility: {events:?}"
        );
        assert!(
            matches!(
                incompatible[0],
                FortressEvent::IncompatibleSession {
                    addr: from,
                    reason: IncompatibleSessionReason::QueueLength { ours: o, theirs: t },
                } if *from == addr && *o == ours && *t == theirs
            ),
            "queue length {ours} against {theirs}: {incompatible:?}"
        );
        assert!(events
            .iter()
            .all(|event| !matches!(event, FortressEvent::Synchronized { .. })));
    }
    assert_eq!(session_a.current_state(), SessionState::Synchronizing);
    assert_eq!(session_b.current_state(), SessionState::Synchronizing);
    Ok(())
}

/// #1044: player peers on different `pending_output_limit`s fail the
/// handshake. A receiver acks at once only when a batch shows half of its own
/// limit unacknowledged, so a sender whose limit is under half its peer's
/// could lose up to about a frame and three quarters of its round-trip budget
/// to a deferred ack and disconnect sooner. The handshake must reject the pair
/// before either session runs, naming the mismatch on both sides.
#[test]
fn mismatched_pending_output_limits_fail_the_handshake_before_running() -> Result<(), FortressError>
{
    let clock = TestClock::new();
    let (socket_a, socket_b, addr_a, addr_b) = create_channel_pair();
    let mut session_a = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(ProtocolConfig {
            pending_output_limit: 16,
            ..protocol_config(&clock, 9)
        })
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(addr_b), PlayerHandle::new(1))?
        .start_p2p_session(socket_a)?;
    let mut session_b = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock, 10))
        .add_player(PlayerType::Remote(addr_a), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_p2p_session(socket_b)?;

    for _ in 0..6 {
        session_a.poll_remote_clients();
        session_b.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    let events_a: Vec<_> = session_a.events().collect();
    let events_b: Vec<_> = session_b.events().collect();
    for (events, addr, ours, theirs) in [(&events_a, addr_b, 16, 256), (&events_b, addr_a, 256, 16)]
    {
        let incompatible: Vec<_> = events
            .iter()
            .filter(|event| matches!(event, FortressEvent::IncompatibleSession { .. }))
            .collect();
        assert_eq!(
            incompatible.len(),
            1,
            "exactly one incompatibility: {events:?}"
        );
        assert!(
            matches!(
                incompatible[0],
                FortressEvent::IncompatibleSession {
                    addr: from,
                    reason: IncompatibleSessionReason::PendingOutputLimit { ours: o, theirs: t },
                } if *from == addr && *o == ours && *t == theirs
            ),
            "pending output limit {ours} against {theirs}: {incompatible:?}"
        );
        assert!(events
            .iter()
            .all(|event| !matches!(event, FortressEvent::Synchronized { .. })));
    }
    assert_eq!(session_a.current_state(), SessionState::Synchronizing);
    assert_eq!(session_b.current_state(), SessionState::Synchronizing);
    Ok(())
}

/// #1044: only player links compare `pending_output_limit`, as with the
/// input-queue length (#912). Both ends of a spectator link send `0`, so a
/// host and spectator on different limits still synchronize.
#[test]
fn spectator_link_ignores_the_pending_output_limit() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, spectator_socket, host_addr, spectator_addr) = create_channel_pair();
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(ProtocolConfig {
            pending_output_limit: 16,
            ..protocol_config(&clock, 11)
        })
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .add_player(PlayerType::Spectator(spectator_addr), PlayerHandle::new(2))?
        .start_p2p_session(host_socket)?;
    let mut spectator = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock, 12))
        .start_spectator_session(host_addr, spectator_socket)
        .expect("valid spectator configuration should start");

    let mut host_events = Vec::new();
    let mut spectator_events = Vec::new();
    for _ in 0..12 {
        spectator.poll_remote_clients();
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        host_events.extend(host.events());
        spectator_events.extend(spectator.events());
    }

    for events in [&host_events, &spectator_events] {
        assert!(
            events
                .iter()
                .all(|event| !matches!(event, FortressEvent::IncompatibleSession { .. })),
            "{events:?}"
        );
    }
    assert!(spectator_events.iter().any(|event| matches!(
        event,
        FortressEvent::Synchronized { addr } if *addr == host_addr
    )));
    assert!(host_events.iter().any(|event| matches!(
        event,
        FortressEvent::Synchronized { addr } if *addr == spectator_addr
    )));
    assert_eq!(spectator.current_state(), SessionState::Running);
    Ok(())
}

/// #912: only player links compare the input-queue length. A spectator's
/// buffering does not depend on the players' rings, so both ends of a
/// spectator link send `0` and a host and spectator on different queue
/// lengths still synchronize.
#[test]
fn spectator_link_ignores_the_input_queue_length() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, spectator_socket, host_addr, spectator_addr) = create_channel_pair();
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock, 7))
        .with_input_queue_config(InputQueueConfig::minimal())
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .add_player(PlayerType::Spectator(spectator_addr), PlayerHandle::new(2))?
        .start_p2p_session(host_socket)?;
    let mut spectator = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock, 8))
        .with_input_queue_config(InputQueueConfig::high_latency())
        .start_spectator_session(host_addr, spectator_socket)
        .expect("valid spectator configuration should start");

    let mut host_events = Vec::new();
    let mut spectator_events = Vec::new();
    for _ in 0..12 {
        spectator.poll_remote_clients();
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        host_events.extend(host.events());
        spectator_events.extend(spectator.events());
    }

    for events in [&host_events, &spectator_events] {
        assert!(
            events
                .iter()
                .all(|event| !matches!(event, FortressEvent::IncompatibleSession { .. })),
            "{events:?}"
        );
    }
    assert!(spectator_events.iter().any(|event| matches!(
        event,
        FortressEvent::Synchronized { addr } if *addr == host_addr
    )));
    assert!(host_events.iter().any(|event| matches!(
        event,
        FortressEvent::Synchronized { addr } if *addr == spectator_addr
    )));
    assert_eq!(spectator.current_state(), SessionState::Running);
    Ok(())
}

/// #1173: the presets describe one player's own link, so a player on mobile data must be able to
/// join a player on a LAN. Every pair of builder presets has to complete the handshake.
#[test]
fn every_pair_of_builder_presets_can_play_together() -> Result<(), FortressError> {
    type Preset =
        fn(SessionBuilder<StubConfig>) -> Result<SessionBuilder<StubConfig>, FortressError>;
    let presets: [(&str, Preset); 4] = [
        ("none", Ok),
        ("lan", |builder| Ok(builder.with_lan_defaults())),
        ("internet", SessionBuilder::with_internet_defaults),
        ("high latency", SessionBuilder::with_high_latency_defaults),
    ];
    for (name_a, preset_a) in presets {
        for (name_b, preset_b) in presets {
            let (socket_a, socket_b, addr_a, addr_b) = create_channel_pair();
            let mut session_a = preset_a(SessionBuilder::<StubConfig>::new())?
                .add_player(PlayerType::Local, PlayerHandle::new(0))?
                .add_player(PlayerType::Remote(addr_b), PlayerHandle::new(1))?
                .start_p2p_session(socket_a)?;
            let mut session_b = preset_b(SessionBuilder::<StubConfig>::new())?
                .add_player(PlayerType::Remote(addr_a), PlayerHandle::new(0))?
                .add_player(PlayerType::Local, PlayerHandle::new(1))?
                .start_p2p_session(socket_b)?;
            // The channel answers each poll at once, but the start waits for one more trip in real time.
            let deadline = Instant::now() + Duration::from_secs(1);
            while Instant::now() < deadline
                && (session_a.current_state(), session_b.current_state())
                    != (SessionState::Running, SessionState::Running)
            {
                session_a.poll_remote_clients();
                session_b.poll_remote_clients();
            }
            let events: Vec<_> = session_a.events().chain(session_b.events()).collect();
            assert_eq!(
                (session_a.current_state(), session_b.current_state()),
                (SessionState::Running, SessionState::Running),
                "{name_a} with {name_b}: {events:?}"
            );
        }
    }
    Ok(())
}
