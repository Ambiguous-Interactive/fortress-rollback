//! Clock reads per frame do not grow with the number of remote endpoints (#1036).
//!
//! Every endpoint used to read the protocol clock on each poll, each handled
//! message, each queued message and each Input send: about ten reads per remote
//! endpoint per frame. `Instant::now()` costs tens of nanoseconds natively and
//! more on wasm, so a 16-player session spent microseconds per frame on it.

#![allow(clippy::expect_used, clippy::indexing_slicing)]

use crate::common::create_channel_mesh;
use crate::common::stubs::{GameStub, StubConfig, StubInput};
use fortress_rollback::{
    DesyncDetection, P2PSession, PlayerHandle, ProtocolConfig, SessionBuilder, SessionState,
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
/// input and advance, the other peers' advances, and the poll that receives
/// their inputs.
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
            for (player, addr) in addrs.iter().enumerate() {
                builder = if player == local {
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
    }
    sessions[0].poll_remote_clients();
    reads[0].load(Ordering::Relaxed) - before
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
