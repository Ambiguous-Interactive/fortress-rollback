//! Isolated release-mode cost probe for the production confirmation fold.
//!
//! The fixture builds and warms a real synchronized full mesh outside the
//! timed loop. The measurement is per client: it retains the whole mesh but
//! times only one session's public `confirmed_frame()` fold.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]

use criterion::{criterion_group, criterion_main, BatchSize, BenchmarkId, Criterion};
use fortress_rollback::{
    Config, DesyncDetection, DisconnectBehavior, FortressError, FortressEvent, FortressRequest,
    Message, MessageKind, NonBlockingSocket, P2PSession, PlayerHandle, PlayerType, ProtocolConfig,
    SessionBuilder, SessionState, UdpNonBlockingSocket, NULL_FRAME,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::hint::black_box;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use web_time::{Duration, Instant};

const PLAYER_COUNTS: [usize; 4] = [2, 4, 8, 16];
const MAX_RECEIVE_BATCH: usize = 256;
const SYNC_ATTEMPTS: usize = 256;
const WARMUP_FRAMES: usize = 8;
/// Frames a post-drop fixture may take for every survivor to see the drop.
const DROP_FRAMES: usize = 2_000;
/// Frames the post-drop fixture runs after the drop before measuring.
const POST_DROP_SETTLE_FRAMES: usize = 64;
/// The prediction window of the `batched_ack` rows (#1094). While inputs
/// are held no session confirms a new frame, so its confirmed frame trails by
/// the batch and the gossip lag; 16 leaves room for `k = 4`.
const BATCHED_ACK_PREDICTION: usize = 16;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct BenchInput(u8);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct BenchState;

struct BenchConfig;

impl Config for BenchConfig {
    type Input = BenchInput;
    type State = BenchState;
    type Address = SocketAddr;
}

type Inbox = VecDeque<(SocketAddr, Message)>;
type Fabric = Arc<Mutex<BTreeMap<SocketAddr, Inbox>>>;

/// What every mesh socket keeps in its `held` inbox while a [`batched_cycle`]
/// advances. Each socket delivers what it held, ahead of newer messages, on
/// its first receive after the hold returns to [`Hold::Nothing`].
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Hold {
    Nothing = 0,
    /// `ChecksumReport`s, for the `desync_compare` rows (#1095).
    ChecksumReports = 1,
    /// `Input`s and `InputAck`s, for the `batched_ack` rows: every
    /// acknowledgement of a batch then arrives together (#1094).
    InputsAndAcks = 2,
}

/// The current [`Hold`], as its `u8` discriminant.
static HOLD: AtomicU8 = AtomicU8::new(Hold::Nothing as u8);

impl Hold {
    fn current() -> Self {
        match HOLD.load(Ordering::Relaxed) {
            1 => Self::ChecksumReports,
            2 => Self::InputsAndAcks,
            _ => Self::Nothing,
        }
    }

    fn set(self) {
        HOLD.store(self as u8, Ordering::Relaxed);
    }

    fn holds(self, kind: MessageKind) -> bool {
        match self {
            Self::Nothing => false,
            Self::ChecksumReports => kind == MessageKind::ChecksumReport,
            Self::InputsAndAcks => matches!(kind, MessageKind::Input | MessageKind::InputAck),
        }
    }
}

struct MeshSocket {
    local_addr: SocketAddr,
    fabric: Fabric,
    held: Inbox,
}

impl NonBlockingSocket<SocketAddr> for MeshSocket {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        let mut fabric = self.fabric.lock().expect("mesh fabric lock poisoned");
        fabric
            .get_mut(addr)
            .expect("destination registered before sessions start")
            .push_back((self.local_addr, msg.clone()));
    }

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        let mut fabric = self.fabric.lock().expect("mesh fabric lock poisoned");
        let inbox = fabric
            .get_mut(&self.local_addr)
            .expect("local address registered before sessions start");
        let batch_len = inbox.len().min(MAX_RECEIVE_BATCH);
        let hold = Hold::current();
        if hold != Hold::Nothing {
            let mut received = Vec::with_capacity(batch_len);
            for (from, message) in inbox.drain(..batch_len) {
                if hold.holds(fortress_rollback::__internal::message_metadata(&message).1) {
                    self.held.push_back((from, message));
                } else {
                    received.push((from, message));
                }
            }
            return received;
        }
        if !self.held.is_empty() {
            return self
                .held
                .drain(..)
                .chain(inbox.drain(..batch_len))
                .collect();
        }
        inbox.drain(..batch_len).collect()
    }
}

struct ManualClock {
    offset_ms: Arc<AtomicU64>,
}

impl ManualClock {
    fn new() -> (Self, fortress_rollback::ClockFn) {
        let base = Instant::now();
        let offset_ms = Arc::new(AtomicU64::new(0));
        let clock_offset = Arc::clone(&offset_ms);
        let clock =
            Arc::new(move || base + Duration::from_millis(clock_offset.load(Ordering::Relaxed)));
        (Self { offset_ms }, clock)
    }

    fn advance(&self, duration: Duration) {
        let millis = u64::try_from(duration.as_millis()).expect("benchmark duration fits u64");
        self.offset_ms.fetch_add(millis, Ordering::Relaxed);
    }
}

fn addresses(num_players: usize) -> Vec<SocketAddr> {
    (0..num_players)
        .map(|index| {
            let port = 30_000_u16
                .checked_add(u16::try_from(index).expect("player count fits u16"))
                .expect("benchmark port fits u16");
            SocketAddr::from(([127, 0, 0, 1], port))
        })
        .collect()
}

fn poll_mesh(sessions: &mut [P2PSession<BenchConfig>], clock: &ManualClock) {
    for session in sessions {
        session.poll_remote_clients();
    }
    clock.advance(Duration::from_millis(50));
}

fn handle_requests(requests: impl IntoIterator<Item = FortressRequest<BenchConfig>>) {
    handle_requests_with(requests, false);
}

/// Fulfils requests; with `checksums`, every save carries a checksum derived
/// from the frame alone, so every peer reports the same value.
fn handle_requests_with(
    requests: impl IntoIterator<Item = FortressRequest<BenchConfig>>,
    checksums: bool,
) {
    for request in requests {
        match request {
            FortressRequest::SaveGameState { cell, frame } => {
                let checksum = checksums.then(|| u128::from(frame.as_i32().unsigned_abs()));
                cell.save(frame, Some(BenchState), checksum);
            },
            FortressRequest::LoadGameState { cell, .. } => {
                black_box(cell.load());
            },
            FortressRequest::AdvanceFrame { inputs } => {
                black_box(inputs);
            },
        }
    }
}

fn synchronized_mesh(num_players: usize) -> (Vec<P2PSession<BenchConfig>>, ManualClock) {
    let (sessions, clock, _fabric) =
        mesh_fixture(num_players, DisconnectBehavior::default(), None, None);
    (sessions, clock)
}

/// Builds and warms a synchronized mesh. `desync`, when set, overrides the
/// builder's detection mode; with `On`, every save carries a checksum.
/// `max_prediction`, when set, overrides the builder's prediction window.
fn mesh_fixture(
    num_players: usize,
    disconnect_behavior: DisconnectBehavior,
    desync: Option<DesyncDetection>,
    max_prediction: Option<usize>,
) -> (Vec<P2PSession<BenchConfig>>, ManualClock, Fabric) {
    let checksums = matches!(desync, Some(DesyncDetection::On { .. }));
    let addresses = addresses(num_players);
    let fabric: Fabric = Arc::new(Mutex::new(
        addresses
            .iter()
            .copied()
            .map(|addr| (addr, VecDeque::new()))
            .collect(),
    ));
    let (clock, protocol_clock) = ManualClock::new();

    let mut sessions = Vec::with_capacity(num_players);
    for local_index in 0..num_players {
        let protocol_config = ProtocolConfig {
            protocol_rng_seed: Some(
                0x4831_3650_0000_0000_u64
                    .checked_add(u64::try_from(local_index).expect("player index fits u64"))
                    .expect("benchmark seed fits u64"),
            ),
            clock: Some(Arc::clone(&protocol_clock)),
            ..ProtocolConfig::default()
        };
        let mut builder = SessionBuilder::<BenchConfig>::new()
            .with_num_players(num_players)
            .expect("supported benchmark player count")
            .with_protocol_config(protocol_config)
            .with_disconnect_behavior(disconnect_behavior);
        if let Some(mode) = desync {
            builder = builder.with_desync_detection_mode(mode);
        }
        if let Some(window) = max_prediction {
            builder = builder.with_max_prediction_window(window);
        }
        for (player_index, &addr) in addresses.iter().enumerate() {
            let player_type = if player_index == local_index {
                PlayerType::Local
            } else {
                PlayerType::Remote(addr)
            };
            builder = builder
                .add_player(player_type, PlayerHandle::new(player_index))
                .expect("add benchmark player");
        }
        sessions.push(
            builder
                .start_p2p_session(MeshSocket {
                    local_addr: addresses[local_index],
                    fabric: Arc::clone(&fabric),
                    held: Inbox::new(),
                })
                .expect("start benchmark P2P session"),
        );
    }

    for _ in 0..SYNC_ATTEMPTS {
        poll_mesh(&mut sessions, &clock);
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
        "all benchmark sessions must synchronize"
    );

    for frame in 0..WARMUP_FRAMES {
        for (player_index, session) in sessions.iter_mut().enumerate() {
            session
                .add_local_input(
                    PlayerHandle::new(player_index),
                    BenchInput(u8::try_from(frame).expect("warmup frame fits u8")),
                )
                .expect("add warmup input");
        }
        for session in &mut sessions {
            let requests = session.advance_frame().expect("advance warmup frame");
            handle_requests_with(requests, checksums);
        }
        for _ in 0..3 {
            poll_mesh(&mut sessions, &clock);
        }
    }
    for _ in 0..8 {
        poll_mesh(&mut sessions, &clock);
    }

    assert!(
        sessions
            .iter()
            .all(|session| session.current_state() == SessionState::Running),
        "warmed benchmark sessions must remain running"
    );
    assert!(
        sessions
            .iter()
            .all(|session| session.confirmed_frame() > NULL_FRAME),
        "benchmark confirmation fold must be populated"
    );
    assert_eq!(
        fabric
            .lock()
            .expect("mesh fabric lock poisoned")
            .values()
            .map(VecDeque::len)
            .sum::<usize>(),
        0,
        "network work must be drained before measurement"
    );

    (sessions, clock, fabric)
}

/// Discards everything sent to a peer that no longer polls.
fn drain_inbox(fabric: &Fabric, addr: SocketAddr) {
    fabric
        .lock()
        .expect("mesh fabric lock poisoned")
        .get_mut(&addr)
        .expect("address registered before sessions start")
        .clear();
}

/// Builds a synchronized mesh of `num_players`, removes the last player, and
/// drives the survivors until each has seen `PeerDropped` and the mesh has
/// settled. The removed peer stops polling; what is sent to it is discarded.
///
/// After a drop, the relay topology of the double-failure floor round stays
/// engaged for the rest of the session (#986), so this is the steady state a
/// mesh that lost one player runs in.
fn post_drop_mesh(
    num_players: usize,
) -> (
    Vec<P2PSession<BenchConfig>>,
    ManualClock,
    Fabric,
    SocketAddr,
) {
    let (mut sessions, clock, fabric) =
        mesh_fixture(num_players, DisconnectBehavior::ContinueWithout, None, None);
    let victim = num_players - 1;
    let dead = addresses(num_players)[victim];
    sessions.pop();
    drain_inbox(&fabric, dead);
    sessions[0]
        .remove_player(PlayerHandle::new(victim))
        .expect("remove the last player");

    let mut saw_drop = vec![false; sessions.len()];
    let mut input = 0_u8;
    for _ in 0..DROP_FRAMES {
        // While the removal commits, confirmation holds, so a survivor may
        // reach the prediction threshold and refuse input or an advance for a
        // few frames. That is the only error the fixture tolerates.
        for (player_index, session) in sessions.iter_mut().enumerate() {
            match session.add_local_input(PlayerHandle::new(player_index), BenchInput(input)) {
                Ok(()) | Err(FortressError::PredictionThreshold) => {},
                Err(error) => panic!("stage input during the drop: {error:?}"),
            }
        }
        input = input.wrapping_add(1);
        for _ in 0..2 {
            poll_mesh(&mut sessions, &clock);
            drain_inbox(&fabric, dead);
        }
        for (session, saw) in sessions.iter_mut().zip(&mut saw_drop) {
            match session.advance_frame() {
                Ok(requests) => handle_requests(requests),
                Err(FortressError::PredictionThreshold) => {},
                Err(error) => panic!("advance during the drop: {error:?}"),
            }
            *saw |= session
                .events()
                .any(|event| matches!(event, FortressEvent::PeerDropped { .. }));
        }
        if saw_drop.iter().all(|saw| *saw) {
            break;
        }
    }
    assert!(
        saw_drop.iter().all(|saw| *saw),
        "every survivor must apply the drop"
    );

    for _ in 0..POST_DROP_SETTLE_FRAMES {
        for (player_index, session) in sessions.iter_mut().enumerate() {
            session
                .add_local_input(PlayerHandle::new(player_index), BenchInput(input))
                .expect("stage settle input");
        }
        input = input.wrapping_add(1);
        for _ in 0..2 {
            poll_mesh(&mut sessions, &clock);
            drain_inbox(&fabric, dead);
        }
        for session in &mut sessions {
            handle_requests(session.advance_frame().expect("advance settle frame"));
            session.events().for_each(drop);
        }
    }
    assert!(
        sessions
            .iter()
            .all(|session| session.current_state() == SessionState::Running),
        "survivors must keep running after the drop"
    );

    (sessions, clock, fabric, dead)
}

fn bench_confirmed_frame(c: &mut Criterion) {
    let mut group = c.benchmark_group("H-16P confirmed_frame");
    for num_players in PLAYER_COUNTS {
        let (sessions, _clock) = synchronized_mesh(num_players);
        group.bench_with_input(
            BenchmarkId::new("steady_mesh", format!("N={num_players}")),
            &num_players,
            |b, _| {
                b.iter(|| black_box(black_box(&sessions[0]).confirmed_frame()));
            },
        );
    }
    group.finish();
}

/// Times one warmed full-mesh `advance_frame` pass at N>=8.
///
/// Construction, synchronization, input staging, and the network poll all run
/// in `iter_batched`'s unmeasured setup. The measured routine is exactly the
/// per-frame session work the issue #443 audit flagged: every session's
/// `advance_frame` (including `update_player_disconnects` and
/// `max_frame_advantage` mesh scans) plus request handling. The test fabric's
/// `Message` clones therefore cannot dominate the number.
///
/// Absolute budgets (median, shared CI runner, debug-assertion-free release):
/// - N=8: 300 us per mesh pass (measured ~33 us locally).
/// - N=16: 1.5 ms per mesh pass (measured ~158 us locally).
///
/// Enforced by `scripts/ci/check-mesh-advance-budget.py`. These are guardrails
/// against an order-of-magnitude regression in the per-frame mesh folds, not a
/// hardware-independent performance claim.
fn bench_advance_frame(c: &mut Criterion) {
    let mut group = c.benchmark_group("H-16P advance_frame");
    for num_players in [8, 16] {
        let (sessions, clock) = synchronized_mesh(num_players);
        let sessions = std::cell::RefCell::new(sessions);
        let mut input = 0_u8;
        group.bench_with_input(
            BenchmarkId::new("warmed_mesh", format!("N={num_players}")),
            &num_players,
            |b, _| {
                b.iter_batched(
                    || {
                        let mut sessions = sessions.borrow_mut();
                        for (player_index, session) in sessions.iter_mut().enumerate() {
                            session
                                .add_local_input(PlayerHandle::new(player_index), BenchInput(input))
                                .expect("stage warm input");
                        }
                        input = input.wrapping_add(1);
                        poll_mesh(&mut sessions, &clock);
                        poll_mesh(&mut sessions, &clock);
                    },
                    |()| {
                        let mut sessions = sessions.borrow_mut();
                        for session in sessions.iter_mut() {
                            let requests =
                                session.advance_frame().expect("advance warmed mesh frame");
                            handle_requests(requests);
                        }
                    },
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

/// A fixture timed by `bench_post_drop_advance_frame`: the advancing
/// sessions, their clock, and the removed peer's inbox to discard (if any).
type PostDropFixture = (
    std::cell::RefCell<Vec<P2PSession<BenchConfig>>>,
    ManualClock,
    Option<(Fabric, SocketAddr)>,
);

/// Times one warmed `advance_frame` pass over the survivors of a mesh that
/// lost one player (#986), next to a healthy mesh of the same survivor count.
///
/// `post_drop_mesh/N=16` is a 16-player session after one drop (15 sessions
/// advancing); `survivor_mesh/N=15` is a healthy 15-player session. The
/// measured routine matches `warmed_mesh`: polls and input staging run in the
/// unmeasured setup. Informational: no budget is enforced. The group name is
/// deliberately not `H-16P advance_frame`, which the CI budget job selects,
/// and each fixture is built on the routine's first call, which Criterion
/// makes only for a selected id, so the gated run builds none of them.
fn bench_post_drop_advance_frame(c: &mut Criterion) {
    let mut group = c.benchmark_group("H-16P post-drop advance_frame");
    for num_players in [8, 16] {
        let survivors = num_players - 1;
        for post_drop in [true, false] {
            let id = if post_drop {
                BenchmarkId::new("post_drop_mesh", format!("N={num_players}"))
            } else {
                BenchmarkId::new("survivor_mesh", format!("N={survivors}"))
            };
            let mut fixture: Option<PostDropFixture> = None;
            let mut input = 0_u8;
            group.bench_function(id, |b| {
                let (sessions, clock, dead) = fixture.get_or_insert_with(|| {
                    if post_drop {
                        let (sessions, clock, fabric, dead) = post_drop_mesh(num_players);
                        (
                            std::cell::RefCell::new(sessions),
                            clock,
                            Some((fabric, dead)),
                        )
                    } else {
                        let (sessions, clock) = synchronized_mesh(survivors);
                        (std::cell::RefCell::new(sessions), clock, None)
                    }
                });
                b.iter_batched(
                    || {
                        let mut sessions = sessions.borrow_mut();
                        for (player_index, session) in sessions.iter_mut().enumerate() {
                            session
                                .add_local_input(PlayerHandle::new(player_index), BenchInput(input))
                                .expect("stage warm input");
                        }
                        input = input.wrapping_add(1);
                        for _ in 0..2 {
                            poll_mesh(&mut sessions, clock);
                            if let Some((fabric, dead)) = dead.as_ref() {
                                drain_inbox(fabric, *dead);
                            }
                        }
                    },
                    |()| {
                        let mut sessions = sessions.borrow_mut();
                        for session in sessions.iter_mut() {
                            let requests =
                                session.advance_frame().expect("advance warmed mesh frame");
                            handle_requests(requests);
                        }
                    },
                    BatchSize::PerIteration,
                );
            });
        }
    }
    group.finish();
}

/// Builds a synchronized, warmed mesh of `num_players` sessions over real
/// loopback UDP sockets on ephemeral ports.
fn udp_mesh(num_players: usize) -> (Vec<P2PSession<BenchConfig>>, ManualClock) {
    let sockets: Vec<UdpNonBlockingSocket> = (0..num_players)
        .map(|_| UdpNonBlockingSocket::bind_to_port(0).expect("bind loopback UDP socket"))
        .collect();
    let addresses: Vec<SocketAddr> = sockets
        .iter()
        .map(|socket| {
            let port = socket.local_addr().expect("bound UDP address").port();
            SocketAddr::from(([127, 0, 0, 1], port))
        })
        .collect();
    let (clock, protocol_clock) = ManualClock::new();
    let mut sessions = Vec::with_capacity(num_players);
    for (local_index, socket) in sockets.into_iter().enumerate() {
        let protocol_config = ProtocolConfig {
            protocol_rng_seed: Some(
                0x5544_5000_0000_0000_u64
                    .checked_add(u64::try_from(local_index).expect("player index fits u64"))
                    .expect("benchmark seed fits u64"),
            ),
            clock: Some(Arc::clone(&protocol_clock)),
            ..ProtocolConfig::default()
        };
        let mut builder = SessionBuilder::<BenchConfig>::new()
            .with_num_players(num_players)
            .expect("supported benchmark player count")
            .with_protocol_config(protocol_config);
        for (player_index, &addr) in addresses.iter().enumerate() {
            let player_type = if player_index == local_index {
                PlayerType::Local
            } else {
                PlayerType::Remote(addr)
            };
            builder = builder
                .add_player(player_type, PlayerHandle::new(player_index))
                .expect("add benchmark player");
        }
        sessions.push(
            builder
                .start_p2p_session(socket)
                .expect("start benchmark UDP session"),
        );
    }
    for _ in 0..SYNC_ATTEMPTS {
        poll_mesh(&mut sessions, &clock);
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
        "all UDP benchmark sessions must synchronize"
    );
    let mut input = 0_u8;
    for _ in 0..WARMUP_FRAMES {
        full_frame(&mut sessions, &clock, &mut input);
    }
    (sessions, clock)
}

/// One 60 fps frame of the game loop on every session: stage the local
/// input, poll twice 8 ms apart, then advance (which polls once more).
fn full_frame(sessions: &mut [P2PSession<BenchConfig>], clock: &ManualClock, input: &mut u8) {
    for (player_index, session) in sessions.iter_mut().enumerate() {
        session
            .add_local_input(PlayerHandle::new(player_index), BenchInput(*input))
            .expect("stage full-frame input");
    }
    *input = input.wrapping_add(1);
    for _ in 0..2 {
        clock.advance(Duration::from_millis(8));
        for session in sessions.iter_mut() {
            session.poll_remote_clients();
        }
    }
    for session in sessions.iter_mut() {
        handle_requests(session.advance_frame().expect("advance full frame"));
    }
}

/// Times a whole frame of the mesh, polls and network included (#1035):
/// `advance_frame` alone cannot see what a poll sends, such as the
/// standalone acknowledgements every received input packet used to trigger.
/// `udp` runs over real loopback sockets, where every datagram is a system
/// call; `memory` runs over the in-process fabric. Informational: no budget,
/// and the group name stays clear of the gated `H-16P advance_frame`.
fn bench_full_frame(c: &mut Criterion) {
    let mut group = c.benchmark_group("H-16P full frame");
    for num_players in [8, 16] {
        for transport in ["memory", "udp"] {
            let mut fixture: Option<(Vec<P2PSession<BenchConfig>>, ManualClock)> = None;
            let mut input = 0_u8;
            group.bench_function(
                BenchmarkId::new(transport, format!("N={num_players}")),
                |b| {
                    let (sessions, clock) = fixture.get_or_insert_with(|| {
                        if transport == "udp" {
                            udp_mesh(num_players)
                        } else {
                            synchronized_mesh(num_players)
                        }
                    });
                    b.iter(|| full_frame(sessions, clock, &mut input));
                },
            );
        }
    }
    group.finish();
}

/// One timed cycle of the hot-path rows: `batch` frames of constant input and
/// `advance_frame` while the sockets hold `hold` back, then two polls. A
/// constant input keeps every prediction right, so no rollback adds noise.
///
/// `advance_frame` polls the socket itself, so whatever the hold lets through
/// still flows between the batch's advances. Holding checksum reports makes
/// each session compare each endpoint's `batch` reports in one pass at its
/// next advance (#1095). Holding inputs and acks makes each endpoint's `batch`
/// frames arrive, and be acknowledged, together after the batch (#1094).
fn batched_cycle(
    sessions: &mut [P2PSession<BenchConfig>],
    clock: &ManualClock,
    batch: usize,
    checksums: bool,
    hold: Hold,
) {
    advance_held_batch(sessions, batch, checksums, hold);
    release_batch(sessions, clock);
}

/// The advances of a [`batched_cycle`], with the sockets holding `hold`.
fn advance_held_batch(
    sessions: &mut [P2PSession<BenchConfig>],
    batch: usize,
    checksums: bool,
    hold: Hold,
) {
    hold.set();
    for _ in 0..batch {
        for (player_index, session) in sessions.iter_mut().enumerate() {
            session
                .add_local_input(PlayerHandle::new(player_index), BenchInput(0))
                .expect("stage hot-path input");
        }
        for session in sessions.iter_mut() {
            handle_requests_with(
                session.advance_frame().expect("advance hot-path frame"),
                checksums,
            );
        }
    }
}

/// The end of a [`batched_cycle`]: release the hold, then poll twice.
fn release_batch(sessions: &mut [P2PSession<BenchConfig>], clock: &ManualClock) {
    Hold::Nothing.set();
    for _ in 0..2 {
        clock.advance(Duration::from_millis(8));
        for session in sessions.iter_mut() {
            session.poll_remote_clients();
        }
    }
}

/// Session 0's pending output to each remote endpoint, in player order.
fn pending_output_lens(sessions: &[P2PSession<BenchConfig>]) -> Vec<u64> {
    (1..sessions.len())
        .map(|remote| {
            sessions[0]
                .peer_metrics(PlayerHandle::new(remote))
                .expect("read benchmark peer metrics")
                .pending_output_len
        })
        .collect()
}

/// Witness for the `batched_ack` rows: every release of a held
/// [`batched_cycle`] retires a whole batch from every endpoint of session 0
/// at once (#1094). An owed ack rides on the peer's next `Input` (#1035),
/// which the next batch holds, so a batch's acks land with the next release:
/// once the cycle is steady, session 0 has one batch pending before the
/// advances, two before the release, and one after it. Without the hold each
/// advance receives the acks sent since the last, and about one frame per
/// endpoint is pending. Every session must also advance the whole batch,
/// which a prediction window that the hold outruns would refuse.
fn assert_acks_batched(
    sessions: &mut [P2PSession<BenchConfig>],
    clock: &ManualClock,
    batch: usize,
) {
    let batch_frames = i32::try_from(batch).expect("batch fits i32");
    let batch_len = u64::try_from(batch).expect("batch fits u64");
    for cycle in 0..4 {
        let frames: Vec<i32> = sessions
            .iter()
            .map(|session| session.current_frame().as_i32())
            .collect();
        let before = pending_output_lens(sessions);
        advance_held_batch(sessions, batch, false, Hold::InputsAndAcks);
        let held = pending_output_lens(sessions);
        release_batch(sessions, clock);
        let released = pending_output_lens(sessions);
        assert!(
            sessions
                .iter()
                .zip(&frames)
                .all(|(session, &frame)| session.current_frame().as_i32() == frame + batch_frames),
            "batched_ack k={batch} cycle {cycle}: every session must advance {batch} frames"
        );
        if cycle == 0 {
            continue;
        }
        let steady = |lens: &[u64], expected: u64| lens.iter().all(|&len| len == expected);
        assert!(
            steady(&before, batch_len)
                && steady(&held, 2 * batch_len)
                && steady(&released, batch_len),
            "batched_ack k={batch} cycle {cycle}: each release must retire one whole batch \
             per endpoint (pending before {before:?}, held {held:?}, released {released:?})"
        );
    }
}

/// Witness for the `desync_compare` rows: after one held [`batched_cycle`],
/// session 0 has at least `batch - 1` reports pending from every endpoint, all
/// for its next advance to compare in one pass. Without the hold each advance
/// compares the reports that have arrived so far, and about one per endpoint
/// is left.
fn assert_reports_batched(
    sessions: &mut [P2PSession<BenchConfig>],
    clock: &ManualClock,
    batch: usize,
) {
    batched_cycle(sessions, clock, batch, true, Hold::ChecksumReports);
    let fewest = u64::try_from(batch.saturating_sub(1).max(1)).expect("batch fits u64");
    let pending: Vec<u64> = (1..sessions.len())
        .map(|remote| {
            sessions[0]
                .peer_metrics(PlayerHandle::new(remote))
                .expect("read benchmark peer metrics")
                .pending_checksums_len
        })
        .collect();
    assert!(
        pending.iter().all(|&count| count >= fewest),
        "desync_compare batch={batch} must leave at least {fewest} reports per endpoint \
         for one comparison pass: {pending:?}"
    );
}

/// Rows for the 2026-12-16 hot-path hunt (#1094, #1095), timing one
/// [`batched_cycle`] over a whole mesh.
///
/// - `batched_receive/N=*/k=1`: desync detection off and nothing held, the
///   control for `desync_compare`.
/// - `batched_ack/N=*/k=*`: desync detection off. Inputs and acks are held
///   for the batch, so every release retires `k` frames from each endpoint at
///   once (#1094; checked by [`assert_acks_batched`]). The rows use a
///   prediction window of [`BATCHED_ACK_PREDICTION`]. `k = 1` is the control:
///   one kept input buffer covered it before #1094.
/// - `desync_compare/N=*/batch=*`: desync detection on at interval 1 with a
///   checksum on every save, so every peer's report is compared. Reports are
///   held for the batch, so each comparison pass covers about `batch` reports
///   per endpoint (#1095). The hold also checks the kind of every message
///   received during the batch, in both arms of a comparison.
///
/// Informational: no budget is enforced, and the group name is not the one
/// the CI budget job selects. Each fixture is built on its row's first call.
fn bench_hot_path(c: &mut Criterion) {
    let mut group = c.benchmark_group("H-16P hot path");
    let rows: [(&str, &[usize], Option<DesyncDetection>, Hold); 3] = [
        ("batched_receive", &[1], None, Hold::Nothing),
        ("batched_ack", &[1, 2, 4], None, Hold::InputsAndAcks),
        (
            "desync_compare",
            &[1, 4],
            Some(DesyncDetection::On { interval: 1 }),
            Hold::ChecksumReports,
        ),
    ];
    for num_players in [8, 16] {
        for (name, batches, desync, hold) in rows {
            for &batch in batches {
                let label = if desync.is_some() { "batch" } else { "k" };
                let mut fixture: Option<(Vec<P2PSession<BenchConfig>>, ManualClock)> = None;
                group.bench_function(
                    BenchmarkId::new(name, format!("N={num_players}/{label}={batch}")),
                    |b| {
                        let (sessions, clock) = fixture.get_or_insert_with(|| {
                            let mode = desync.unwrap_or(DesyncDetection::Off);
                            let (mut sessions, clock, _fabric) = mesh_fixture(
                                num_players,
                                DisconnectBehavior::default(),
                                Some(mode),
                                (hold == Hold::InputsAndAcks).then_some(BATCHED_ACK_PREDICTION),
                            );
                            match hold {
                                Hold::Nothing => {},
                                Hold::ChecksumReports => {
                                    assert_reports_batched(&mut sessions, &clock, batch);
                                },
                                Hold::InputsAndAcks => {
                                    assert_acks_batched(&mut sessions, &clock, batch);
                                },
                            }
                            (sessions, clock)
                        });
                        let checksums = desync.is_some();
                        b.iter(|| batched_cycle(sessions, clock, batch, checksums, hold));
                    },
                );
            }
        }
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_confirmed_frame,
    bench_advance_frame,
    bench_post_drop_advance_frame,
    bench_full_frame,
    bench_hot_path
);
criterion_main!(benches);
