//! Clock reads per frame do not grow with the number of remote endpoints (#1036).
//!
//! Every endpoint used to read the protocol clock on each poll, each handled
//! message, each queued message and each Input send: about ten reads per remote
//! endpoint per frame. `Instant::now()` costs tens of nanoseconds natively and
//! more on wasm, so a 16-player session spent microseconds per frame on it.

#![allow(clippy::expect_used, clippy::indexing_slicing)]

use crate::common::stubs::{GameStub, StubConfig, StubInput};
use crate::common::{create_channel_mesh, create_channel_pair};
use fortress_rollback::{
    DesyncDetection, P2PSession, PlayerHandle, PlayerType, ProtocolConfig, SessionBuilder,
    SessionState,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// A frozen protocol clock that counts its reads. Frozen time keeps periodic
/// traffic (quality reports, keepalives, retries) out of the count, so it
/// measures only the per-frame path.
fn counting_frozen_clock(at: web_time::Instant) -> (ProtocolConfig, Arc<AtomicUsize>) {
    let reads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&reads);
    let config = ProtocolConfig {
        clock: Some(Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
            at
        })),
        ..ProtocolConfig::default()
    };
    (config, reads)
}

/// Advances every session one frame, then polls the mesh until it settles.
fn advance_mesh(sessions: &mut [P2PSession<StubConfig>], stubs: &mut [GameStub], frame: u32) {
    for (player, (session, stub)) in sessions.iter_mut().zip(stubs.iter_mut()).enumerate() {
        session
            .add_local_input(PlayerHandle::new(player), StubInput { inp: frame })
            .expect("add mesh input");
        stub.handle_requests(session.advance_frame().expect("advance mesh frame"));
    }
    for _ in 0..4 {
        for session in sessions.iter_mut() {
            session.poll_remote_clients();
        }
    }
}

/// Returns how many times peer 0 read its clock over one warmed frame: its own
/// input and advance, then the poll that receives every other peer's input for
/// that frame.
///
/// # Panics
///
/// Panics if `num_players` is outside `2..=1000` (the range
/// `create_channel_mesh` accepts), or if the mesh fails to synchronize or
/// advance.
fn clock_reads_per_warmed_frame(num_players: usize) -> usize {
    let (sockets, addrs) = create_channel_mesh(num_players);
    let at = web_time::Instant::now();
    let mut reads = Vec::with_capacity(num_players);
    let mut sessions: Vec<P2PSession<StubConfig>> = sockets
        .into_iter()
        .enumerate()
        .map(|(local, socket)| {
            let (protocol_config, clock_reads) = counting_frozen_clock(at);
            reads.push(clock_reads);
            let mut builder = SessionBuilder::<StubConfig>::new()
                .with_num_players(num_players)
                .expect("set the mesh player count")
                .with_protocol_config(protocol_config)
                .with_desync_detection_mode(DesyncDetection::Off);
            for (index, addr) in addrs.iter().enumerate() {
                let player = PlayerHandle::new(index);
                builder = if index == local {
                    builder.add_local_player(player)
                } else {
                    builder.add_remote_player(player, *addr)
                }
                .expect("add a mesh player");
            }
            builder
                .start_p2p_session(socket)
                .expect("start a mesh session")
        })
        .collect();

    for _ in 0..128 {
        for session in &mut sessions {
            session.poll_remote_clients();
        }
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
        "every mesh peer must synchronize"
    );

    let mut stubs: Vec<GameStub> = (0..num_players).map(|_| GameStub::new()).collect();
    for frame in 0..4 {
        advance_mesh(&mut sessions, &mut stubs, frame);
    }

    let packets_received = |session: &P2PSession<StubConfig>| -> Vec<u64> {
        (1..num_players)
            .map(|remote| {
                session
                    .peer_metrics(PlayerHandle::new(remote))
                    .expect("read a remote's peer metrics")
                    .packets_received
            })
            .collect()
    };
    let received_before = packets_received(&sessions[0]);
    let before = reads[0].load(Ordering::Relaxed);
    sessions[0]
        .add_local_input(PlayerHandle::new(0), StubInput { inp: 4 })
        .expect("add the measured input");
    stubs[0].handle_requests(
        sessions[0]
            .advance_frame()
            .expect("advance the measured frame"),
    );
    for (player, (session, stub)) in sessions
        .iter_mut()
        .zip(stubs.iter_mut())
        .enumerate()
        .skip(1)
    {
        session
            .add_local_input(PlayerHandle::new(player), StubInput { inp: 4 })
            .expect("add a remote input");
        stub.handle_requests(session.advance_frame().expect("advance a remote frame"));
        // An advance queues its input; the sender's next poll sends it.
        session.poll_remote_clients();
    }
    sessions[0].poll_remote_clients();
    let measured = reads[0].load(Ordering::Relaxed) - before;
    let received_after = packets_received(&sessions[0]);
    for (remote, (after, before)) in received_after.iter().zip(&received_before).enumerate() {
        assert!(
            after > before,
            "the measured frame must handle a packet from remote {}",
            remote + 1
        );
    }
    measured
}

/// One reading per session call: `advance_frame` (whose own poll shares its
/// call's reading) and `poll_remote_clients`. `add_local_input` reads none.
#[test]
fn clock_reads_per_frame_do_not_grow_with_the_remote_count() {
    let two = clock_reads_per_warmed_frame(2);
    let eight = clock_reads_per_warmed_frame(8);
    assert_eq!(
        (two, eight),
        (2, 2),
        "a warmed frame must read the clock once per session call, not once \
         per remote endpoint, message and send"
    );
}

/// A spectator shares one reading per call too: its poll and its advance each
/// read the clock once, however many messages the poll handles.
#[test]
fn a_spectator_reads_the_clock_once_per_call() {
    let (host_socket, spectator_socket, host_addr, spectator_addr) = create_channel_pair();
    let at = web_time::Instant::now();
    let (host_config, _host_reads) = counting_frozen_clock(at);
    let (spectator_config, spectator_reads) = counting_frozen_clock(at);
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_num_players(1)
        .expect("set the host player count")
        .with_protocol_config(host_config)
        .add_player(PlayerType::Local, PlayerHandle::new(0))
        .expect("add the host's local player")
        .add_player(PlayerType::Spectator(spectator_addr), PlayerHandle::new(1))
        .expect("add the spectator")
        .start_p2p_session(host_socket)
        .expect("start the host");
    let mut spectator = SessionBuilder::<StubConfig>::new()
        .with_num_players(1)
        .expect("set the spectator's player count")
        .with_protocol_config(spectator_config)
        .start_spectator_session(host_addr, spectator_socket)
        .expect("start the spectator");

    for _ in 0..128 {
        host.poll_remote_clients();
        spectator.poll_remote_clients();
        if host.current_state() == SessionState::Running
            && spectator.current_state() == SessionState::Running
        {
            break;
        }
    }
    assert_eq!(host.current_state(), SessionState::Running);
    assert_eq!(spectator.current_state(), SessionState::Running);

    let mut host_stub = GameStub::new();
    let mut spectator_stub = GameStub::new();
    for frame in 0..4 {
        host.add_local_input(PlayerHandle::new(0), StubInput { inp: frame })
            .expect("add a host input");
        host_stub.handle_requests(host.advance_frame().expect("advance the host"));
        for _ in 0..4 {
            host.poll_remote_clients();
            spectator.poll_remote_clients();
        }
    }
    for _ in 0..8 {
        if spectator.frames_behind_host() == 0 {
            break;
        }
        spectator_stub.handle_requests(spectator.advance_frame().expect("catch the spectator up"));
    }
    assert_eq!(spectator.frames_behind_host(), 0, "the spectator caught up");

    // The host's new frames reach the spectator in one poll.
    for frame in 4..7 {
        host.add_local_input(PlayerHandle::new(0), StubInput { inp: frame })
            .expect("add a host input");
        host_stub.handle_requests(host.advance_frame().expect("advance the host"));
        // An advance queues the spectator stream; the host's next poll sends it.
        host.poll_remote_clients();
    }
    let before = spectator_reads.load(Ordering::Relaxed);
    spectator.poll_remote_clients();
    let after_poll = spectator_reads.load(Ordering::Relaxed);
    let behind_after_poll = spectator.frames_behind_host();
    spectator_stub.handle_requests(spectator.advance_frame().expect("advance the spectator"));
    let after_advance = spectator_reads.load(Ordering::Relaxed);
    assert_eq!(
        (after_poll - before, after_advance - after_poll),
        (1, 1),
        "the spectator's poll and advance must each read the clock once"
    );
    assert!(
        behind_after_poll >= 2,
        "the measured poll must receive the host's new frames (behind by {behind_after_poll})"
    );
}
