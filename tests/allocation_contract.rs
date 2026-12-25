//! Deterministic heap-allocation contracts for documented and warmed hot paths.
//!
//! This integration test is intentionally a single test in its own process,
//! run by `harness = false` on the process's only thread (#823). The
//! process-global allocator therefore cannot observe allocations from another
//! test or from libtest's own main thread, and every measured operation
//! excludes construction and warm-up.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]
#![forbid(unsafe_code)]

use std::alloc::System;
use std::hint::black_box;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use fortress_rollback::__internal::{ConnectionStatus, Event, PlayerInput};
use fortress_rollback::codec;
use fortress_rollback::{
    Config, DesyncDetection, FortressRequest, Frame, Message, MessageKind, NonBlockingSocket,
    P2PSession, PlayerHandle, ProtocolConfig, SessionBuilder, SessionState, SyncTestSession,
};
use stats_alloc::{Region, Stats, StatsAlloc, INSTRUMENTED_SYSTEM};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

#[path = "common/single_thread_harness.rs"]
#[macro_use]
mod single_thread_harness;

single_thread_main!(warmed_hot_paths_obey_allocation_contracts);

#[derive(Clone)]
struct AllocationConfig;

impl Config for AllocationConfig {
    type Input = u32;
    type State = u32;
    type Address = SocketAddr;
}

struct AllocationSocket;

impl NonBlockingSocket<SocketAddr> for AllocationSocket {
    fn send_to(&mut self, _msg: &Message, _addr: &SocketAddr) {}

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        Vec::new()
    }
}

struct SwitchableSocket {
    local_addr: SocketAddr,
    peer_addr: SocketAddr,
    sender: mpsc::Sender<(SocketAddr, Message)>,
    receiver: Mutex<mpsc::Receiver<(SocketAddr, Message)>>,
    drop_outbound: Arc<AtomicBool>,
    sends: Arc<AtomicUsize>,
}

impl NonBlockingSocket<SocketAddr> for SwitchableSocket {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        if *addr != self.peer_addr {
            return;
        }
        self.sends.fetch_add(1, Ordering::Relaxed);
        if !self.drop_outbound.load(Ordering::Relaxed) {
            let _result = self.sender.send((self.local_addr, msg.clone()));
        }
    }

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        self.receiver
            .lock()
            .expect("allocation socket mutex poisoned")
            .try_iter()
            .collect()
    }
}

fn switchable_socket_pair() -> (
    SwitchableSocket,
    SwitchableSocket,
    Arc<AtomicBool>,
    Arc<AtomicUsize>,
) {
    let addr_a = SocketAddr::from(([127, 0, 0, 1], 31_001));
    let addr_b = SocketAddr::from(([127, 0, 0, 1], 31_002));
    let (to_a, from_b) = mpsc::channel();
    let (to_b, from_a) = mpsc::channel();
    let drop_a = Arc::new(AtomicBool::new(false));
    let sends_a = Arc::new(AtomicUsize::new(0));

    (
        SwitchableSocket {
            local_addr: addr_a,
            peer_addr: addr_b,
            sender: to_b,
            receiver: Mutex::new(from_b),
            drop_outbound: Arc::clone(&drop_a),
            sends: Arc::clone(&sends_a),
        },
        SwitchableSocket {
            local_addr: addr_b,
            peer_addr: addr_a,
            sender: to_a,
            receiver: Mutex::new(from_a),
            drop_outbound: Arc::new(AtomicBool::new(false)),
            sends: Arc::new(AtomicUsize::new(0)),
        },
        drop_a,
        sends_a,
    )
}

type MeshInbox = std::collections::VecDeque<(SocketAddr, Message)>;
type MeshFabric = Arc<Mutex<std::collections::BTreeMap<SocketAddr, MeshInbox>>>;

/// One peer's socket in an in-memory full mesh. While `drop_outbound` is set,
/// sends are counted and discarded without touching the allocator, so a
/// measured frame observes only the session's own send path (#893).
/// `gate`, when set, controls one class of inbound messages (#1094, #1095).
struct MeshSocket {
    local_addr: SocketAddr,
    fabric: MeshFabric,
    drop_outbound: Arc<AtomicBool>,
    sends: Arc<AtomicUsize>,
    gate: Option<InboundGate>,
}

/// How one mesh socket receives the messages whose kind is in `kinds`
/// (#1094, #1095). Every other message passes straight through.
///
/// `advance_frame` polls the socket itself, so a peer otherwise receives each
/// endpoint's messages one advance at a time. Holding them back while the
/// mesh advances, then releasing them together, delivers several per endpoint
/// in one receive batch, as a link that delays them would.
struct InboundGate {
    kinds: &'static [MessageKind],
    /// Discard every gated message, so the session never sees one.
    withhold: bool,
    /// While set, keep gated messages in `held`. Once cleared, the next
    /// receive delivers them ahead of any newer message.
    hold: Arc<AtomicBool>,
    held: MeshInbox,
}

/// The gated kinds that hold back a peer's checksum reports (#1095).
const REPORT_KINDS: &[MessageKind] = &[MessageKind::ChecksumReport];

/// The gated kinds that hold back every acknowledgement of a peer's input:
/// each `Input` carries the sender's newest ack, and an `InputAck` carries
/// only that (#1094).
const ACK_KINDS: &[MessageKind] = &[MessageKind::Input, MessageKind::InputAck];

impl NonBlockingSocket<SocketAddr> for MeshSocket {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        self.sends.fetch_add(1, Ordering::Relaxed);
        if self.drop_outbound.load(Ordering::Relaxed) {
            return;
        }
        self.fabric
            .lock()
            .expect("allocation mesh mutex poisoned")
            .get_mut(addr)
            .expect("mesh destination registered before sessions start")
            .push_back((self.local_addr, msg.clone()));
    }

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        let mut fabric = self.fabric.lock().expect("allocation mesh mutex poisoned");
        let inbox = fabric
            .get_mut(&self.local_addr)
            .expect("mesh source registered before sessions start");
        let Some(gate) = self.gate.as_mut() else {
            return inbox.drain(..).collect();
        };
        let mut received = Vec::new();
        for (from, message) in inbox.drain(..) {
            if !gate.kinds.contains(&message_kind(&message)) {
                received.push((from, message));
            } else if !gate.withhold {
                gate.held.push_back((from, message));
            }
        }
        if gate.hold.load(Ordering::Relaxed) {
            return received;
        }
        gate.held.drain(..).chain(received).collect()
    }
}

fn message_kind(message: &Message) -> MessageKind {
    fortress_rollback::__internal::message_metadata(message).1
}

fn measure<T>(operation: impl FnOnce() -> T) -> (T, Stats) {
    single_thread_harness::assert_single_threaded();
    let region = Region::new(GLOBAL);
    let result = operation();
    let stats = region.change();
    (result, stats)
}

/// A protocol configuration whose clock never advances, plus a counter of how
/// often the protocol read that injected clock.
///
/// Quality reports, keepalives, and disconnect timers are gated by
/// `Instant::now()`. On a loaded runner the wall clock can cross a report or
/// keepalive boundary between the fixture's warm-up polls and the measured
/// frame, so the peer's already-queued periodic message is drained inside the
/// measurement. That is not per-frame work; it is what made the exact
/// repetition assertion flake in the merge queue (#666). A frozen clock keeps
/// periodic protocol work out of every measured region without changing the
/// measured exchange, its ceilings, or any production code.
///
/// The counter is the deterministic witness that the fixture actually applied
/// the configuration (#676). Deleting `.with_protocol_config(...)` falls back to
/// `Instant::now()`, so the counter stays zero and the fixture fails on every
/// run instead of only when runner load happens to cross a timer boundary.
fn frozen_protocol_config() -> (ProtocolConfig, Arc<AtomicUsize>) {
    frozen_protocol_config_at(web_time::Instant::now())
}

/// Builds a frozen clock at `frozen_instant` with its own read counter.
///
/// A fixture with two sessions needs one counter per builder: a shared counter
/// stays nonzero when only the peer's or spectator's `.with_protocol_config(...)`
/// call is deleted, and that peer then keeps the real clock that can emit the
/// periodic traffic #666 fixed into a measured region under load.
fn frozen_protocol_config_at(
    frozen_instant: web_time::Instant,
) -> (ProtocolConfig, Arc<AtomicUsize>) {
    let clock_reads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&clock_reads);
    let config = ProtocolConfig {
        clock: Some(Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
            frozen_instant
        })),
        ..ProtocolConfig::default()
    };
    (config, clock_reads)
}

/// Asserts that a fixture's injected protocol clock was read.
///
/// The exact-repetition and allocation assertions cannot distinguish an
/// injected clock from the platform clock on an idle machine: both keep periodic
/// traffic out of the measured region most of the time. The counter can, so a
/// measured session, or a peer/spectator endpoint inside the fixture, that loses
/// its injection fails deterministically.
#[track_caller]
fn assert_injected_clock_read(label: &str, clock_reads: usize) {
    assert!(
        clock_reads > 0,
        "{label} did not read the injected protocol clock; \
         the fixture lost its frozen-clock injection (#676)"
    );
}

/// A recursive state type whose every level is a sequence: the shape that
/// lets a hostile snapshot nest one preallocation per level.
#[cfg(feature = "hot-join")]
#[derive(serde::Deserialize)]
#[allow(dead_code)]
enum HostileNest {
    Leaf,
    Node(Vec<Self>),
}

/// A recursive state type whose sequences hold 32 KiB elements: one granted
/// element of size hint already reserves 32 KiB, so an element-count budget
/// does not bound the bytes reserved (#1002).
#[cfg(feature = "hot-join")]
#[derive(serde::Deserialize)]
#[allow(dead_code)]
// The 32 KiB `Leaf` is the point: it is the large element a size hint would
// reserve before any of it arrives.
#[allow(clippy::large_enum_variant)]
enum HostileWideNest {
    Leaf([[[u64; 32]; 32]; 4]),
    Node(Vec<Self>),
}

/// #983: a hot-join snapshot decodes through the bounded state decode, which
/// must allocate in proportion to the bytes it was given, not to the lengths
/// those bytes declare.
#[cfg(feature = "hot-join")]
fn hostile_snapshot_decodes_allocate_in_proportion_to_their_bytes() {
    use fortress_rollback::__internal::decode_bounded_state;

    // An 8-byte `String` length prefix with no bytes after it, declaring the
    // largest length the 64 MiB limit admits after the prefix's own 8 bytes.
    let string_prefix = (0x0400_0000_u64 - 8).to_le_bytes();
    let (decoded, string_stats) =
        measure(|| decode_bounded_state::<String>(black_box(&string_prefix)));
    assert!(
        decoded.is_err(),
        "a truncated 64 MiB string must not decode"
    );
    drop(decoded);
    // Only the error message allocates (1 allocation and 2 reallocations, 91
    // bytes measured); main allocated the declared 64 MiB first.
    assert_allocation_ceiling(
        "hot_join_snapshot_string_prefix_allocation_ceiling",
        string_stats,
        4,
        512,
    );

    // 60 nested `Node`s (120 of the 128 permitted nesting levels), each
    // declaring 2^32 - 1 elements and holding only the next level, then the
    // end of the input. Every level's vector is live when the decode fails.
    // The count is a valid length on 32-bit targets too (a 2^40 count was
    // rejected there before any hint, passing vacuously), though CI runs this
    // row only on 64-bit hosts.
    let mut nested = Vec::new();
    for _ in 0..60 {
        nested.extend_from_slice(&1_u32.to_le_bytes());
        nested.extend_from_slice(&u64::from(u32::MAX).to_le_bytes());
    }
    let (decoded, nested_stats) =
        measure(|| decode_bounded_state::<HostileNest>(black_box(&nested)));
    assert!(decoded.is_err(), "a truncated nest must not decode");
    drop(decoded);
    // Input-sized sequences offer no size hint (#1002), so nothing is
    // preallocated before an element arrives: only the error message allocates
    // (1 allocation and 2 reallocations, 91 bytes measured). #983's element
    // budget preallocated 17,371 bytes here, and main before it about 1 MiB
    // per level, 62,913,691 bytes in all.
    assert_allocation_ceiling(
        "hot_join_snapshot_nested_sequence_allocation_ceiling",
        nested_stats,
        4,
        512,
    );
    // #1002: four `Node`s of 32 KiB elements, each declaring 32 elements and
    // holding only the next level, then the end of the input. No element is
    // ever present, so only the error message allocates (91 bytes measured).
    // #983's element budget let one granted element reserve its whole 32 KiB:
    // 1,540,563 bytes in all.
    let mut wide = Vec::new();
    for _ in 0..4 {
        wide.extend_from_slice(&1_u32.to_le_bytes());
        wide.extend_from_slice(&32_u64.to_le_bytes());
    }
    let (decoded, wide_stats) =
        measure(|| decode_bounded_state::<HostileWideNest>(black_box(&wide)));
    assert!(decoded.is_err(), "a truncated wide nest must not decode");
    drop(decoded);
    assert_allocation_ceiling(
        "hot_join_snapshot_wide_element_allocation_ceiling",
        wide_stats,
        4,
        512,
    );
}

#[track_caller]
fn assert_zero_allocations(label: &str, stats: Stats) {
    assert_eq!(stats.allocations, 0, "{label} allocation stats: {stats:?}");
    assert_eq!(
        stats.reallocations, 0,
        "{label} allocation stats: {stats:?}"
    );
    assert_eq!(
        stats.bytes_allocated, 0,
        "{label} allocation stats: {stats:?}"
    );
    assert_eq!(
        stats.bytes_reallocated, 0,
        "{label} allocation stats: {stats:?}"
    );
}

fn allocated_and_grown_bytes(stats: Stats) -> usize {
    let reallocation_growth = usize::try_from(stats.bytes_reallocated.max(0))
        .expect("nonnegative reallocation growth fits usize");
    stats.bytes_allocated.saturating_add(reallocation_growth)
}

#[track_caller]
fn assert_allocation_ceiling(
    label: &str,
    stats: Stats,
    maximum_operations: usize,
    maximum_bytes: usize,
) {
    let operations = stats.allocations.saturating_add(stats.reallocations);
    let allocated_bytes = allocated_and_grown_bytes(stats);
    assert!(
        operations <= maximum_operations,
        "{label} used {operations} allocation operations (ceiling {maximum_operations}): {stats:?}"
    );
    assert!(
        allocated_bytes <= maximum_bytes,
        "{label} allocated or grew by {allocated_bytes} bytes (ceiling {maximum_bytes}): {stats:?}"
    );
}

fn warmed_synctest_frame_stats(num_players: usize) -> [(Frame, Stats); 3] {
    warmed_synctest_frame_stats_at(num_players, 0)
}

fn warmed_synctest_frame_stats_at(
    num_players: usize,
    check_distance: usize,
) -> [(Frame, Stats); 3] {
    let mut session: SyncTestSession<AllocationConfig> = SessionBuilder::new()
        .with_num_players(num_players)
        .expect("configure allocation-contract player count")
        .with_check_distance(check_distance)
        .start_synctest_session()
        .expect("construct allocation-contract sync test");
    // Only a checking session rolls back; at distance 0 keep the handler that
    // panics on a load, so an unexpected rollback still fails the contract.
    let fulfill = |requests| {
        if check_distance == 0 {
            fulfill_save_requests(requests);
        } else {
            fulfill_synctest_requests(requests);
        }
    };

    for player in 0..num_players {
        session
            .add_local_input(
                PlayerHandle::new(player),
                u32::try_from(player).expect("allocation-contract handle fits u32"),
            )
            .expect("add warm-up input");
    }
    fulfill(session.advance_frame().expect("advance warm-up frame"));
    // A checking session rolls back every frame once it passes the check
    // distance, and its first checked frames still grow one-time storage.
    // Warm past them so the measured frames are the steady state.
    let extra_warm_up = if check_distance == 0 { 0 } else { 6 };
    for _ in 0..extra_warm_up {
        for player in 0..num_players {
            session
                .add_local_input(
                    PlayerHandle::new(player),
                    u32::try_from(player).expect("allocation-contract handle fits u32"),
                )
                .expect("add checking warm-up input");
        }
        fulfill(
            session
                .advance_frame()
                .expect("advance checking warm-up frame"),
        );
    }

    std::array::from_fn(|_| {
        let (requests, stats) = measure(|| {
            for player in 0..num_players {
                session
                    .add_local_input(
                        PlayerHandle::new(player),
                        u32::try_from(player).expect("allocation-contract handle fits u32"),
                    )
                    .expect("add measured input");
            }
            black_box(session.advance_frame().expect("advance measured frame"))
        });
        // Captured outside the measured region, as in the all-local P2P row,
        // so a failure names the repetition and the absolute frame (#826).
        let frame = session.current_frame();
        if check_distance > 0 {
            // The load, the replay, and the frame's own save and advance.
            assert_eq!(
                requests.len(),
                2 * check_distance + 2,
                "requests at frame {frame}"
            );
        }
        fulfill(requests);
        (frame, stats)
    })
}

fn warmed_all_local_p2p_frame_stats(num_players: usize) -> [(Frame, Stats); 3] {
    let mut builder = SessionBuilder::new()
        .with_num_players(num_players)
        .expect("configure allocation-contract P2P player count")
        .with_desync_detection_mode(DesyncDetection::Off);
    for player in 0..num_players {
        builder = builder
            .add_local_player(PlayerHandle::new(player))
            .expect("add allocation-contract P2P local player");
    }
    let mut session: P2PSession<AllocationConfig> = builder
        .start_p2p_session(AllocationSocket)
        .expect("construct allocation-contract P2P session");

    // Keep the original single warm-up frame so the measured repetitions still
    // include the frame #823 observed flaking; the assertion below now reports
    // the absolute frame so a recurrence is diagnosable. All-local
    // construction starts in `Running` and creates no protocol endpoint, so
    // `poll_remote_clients` returns before any protocol poll and the injected
    // protocol clock is never read (unlike the networked fixtures).
    for player in 0..num_players {
        session
            .add_local_input(
                PlayerHandle::new(player),
                u32::try_from(player).expect("allocation-contract handle fits u32"),
            )
            .expect("add P2P warm-up input");
    }
    fulfill_save_requests(session.advance_frame().expect("advance P2P warm-up frame"));

    std::array::from_fn(|_| {
        let (requests, stats) = measure(|| {
            for player in 0..num_players {
                session
                    .add_local_input(
                        PlayerHandle::new(player),
                        u32::try_from(player).expect("allocation-contract handle fits u32"),
                    )
                    .expect("add measured P2P input");
            }
            black_box(session.advance_frame().expect("advance measured P2P frame"))
        });
        // Capture the frame outside the measured region so a future flake can
        // report the repetition and the absolute frame.
        let frame = session.current_frame();
        fulfill_save_requests(requests);
        (frame, stats)
    })
}

/// Like [`fulfill_save_requests`], but a checking `SyncTestSession` requests a
/// `LoadGameState` every frame by design, so loads are accepted here.
fn fulfill_synctest_requests(requests: fortress_rollback::RequestVec<AllocationConfig>) {
    for request in requests {
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(0), Some(0));
        }
    }
}

fn fulfill_save_requests(requests: fortress_rollback::RequestVec<AllocationConfig>) {
    for request in requests {
        match request {
            FortressRequest::SaveGameState { cell, frame } => {
                cell.save(frame, Some(0), Some(0));
            },
            FortressRequest::AdvanceFrame { .. } => {},
            FortressRequest::LoadGameState { frame, .. } => {
                panic!("allocation fixture unexpectedly requested rollback to {frame}");
            },
        }
    }
}

fn warmed_networked_p2p_send_stats(num_players: usize) -> Stats {
    warmed_networked_p2p_send_settled_stats(num_players, Duration::ZERO).0
}

/// Measures the same warmed send path after optionally letting wall-clock time
/// pass and polling the peer once. Periodic protocol traffic is suppressed by
/// [`frozen_protocol_config`], so the settle delay must not change the stats.
///
/// Returns the stats and the number of settle polls performed. The count is the
/// witness that the settle scenario actually ran: without it, deleting the
/// branch below would leave the #666 regression vacuously green.
fn warmed_networked_p2p_send_settled_stats(num_players: usize, settle: Duration) -> (Stats, usize) {
    let (socket_a, socket_b, drop_a, sends_a) = switchable_socket_pair();
    let addr_a = socket_a.local_addr;
    let addr_b = socket_b.local_addr;
    let remote_handle = PlayerHandle::new(num_players.saturating_sub(1));
    // The send fixture's witness is the settle-poll comparison below, not the
    // clock counter: a settle poll must produce the same measured frame.
    let (protocol_config, _clock_reads) = frozen_protocol_config();

    let mut builder_a = SessionBuilder::new()
        .with_num_players(num_players)
        .expect("configure networked allocation-contract player count")
        .with_protocol_config(protocol_config.clone())
        .with_desync_detection_mode(DesyncDetection::Off);
    let mut builder_b = SessionBuilder::new()
        .with_num_players(num_players)
        .expect("configure networked allocation-contract player count")
        .with_protocol_config(protocol_config)
        .with_desync_detection_mode(DesyncDetection::Off);
    for player in 0..num_players {
        if player + 1 == num_players {
            builder_a = builder_a
                .add_remote_player(PlayerHandle::new(player), addr_b)
                .expect("add allocation-contract remote player to A");
            builder_b = builder_b
                .add_local_player(PlayerHandle::new(player))
                .expect("add allocation-contract local player to B");
        } else {
            builder_a = builder_a
                .add_local_player(PlayerHandle::new(player))
                .expect("add allocation-contract local player to A");
            builder_b = builder_b
                .add_remote_player(PlayerHandle::new(player), addr_a)
                .expect("add allocation-contract remote player to B");
        }
    }
    let mut session_a: P2PSession<AllocationConfig> = builder_a
        .start_p2p_session(socket_a)
        .expect("construct networked allocation-contract session A");
    let mut session_b: P2PSession<AllocationConfig> = builder_b
        .start_p2p_session(socket_b)
        .expect("construct networked allocation-contract session B");

    for _ in 0..64 {
        session_a.poll_remote_clients();
        session_b.poll_remote_clients();
        if session_a.current_state() == SessionState::Running
            && session_b.current_state() == SessionState::Running
        {
            break;
        }
    }
    assert_eq!(session_a.current_state(), SessionState::Running);
    assert_eq!(session_b.current_state(), SessionState::Running);

    for warm_up_frame in 0..2 {
        for player in 0..num_players.saturating_sub(1) {
            session_a
                .add_local_input(PlayerHandle::new(player), 0)
                .expect("add networked warm-up input to A");
        }
        session_b
            .add_local_input(remote_handle, 0)
            .expect("add networked warm-up input to B");
        fulfill_save_requests(
            session_a
                .advance_frame()
                .expect("advance networked warm-up frame on A"),
        );
        fulfill_save_requests(
            session_b
                .advance_frame()
                .expect("advance networked warm-up frame on B"),
        );
        for _ in 0..4 {
            session_a.poll_remote_clients();
            session_b.poll_remote_clients();
        }
        assert_eq!(
            session_a
                .peer_metrics(remote_handle)
                .expect("read A peer metrics")
                .pending_output_len,
            0,
            "warm-up input {warm_up_frame} must be acknowledged before measuring"
        );
    }

    // Simulate the runner descheduling this thread between the warm-up polls
    // and the measured frame. With a real clock the peer would emit a quality
    // report or keepalive here and the measured frame would drain it; the
    // frozen protocol clock must suppress that periodic traffic.
    let mut settle_polls = 0;
    if !settle.is_zero() {
        std::thread::sleep(settle);
        session_b.poll_remote_clients();
        settle_polls += 1;
    }

    drop_a.store(true, Ordering::Relaxed);
    let sends_before = sends_a.load(Ordering::Relaxed);
    let metrics_before = session_a
        .peer_metrics(remote_handle)
        .expect("read A peer metrics before measurement");
    let (requests, stats) = measure(|| {
        for player in 0..num_players.saturating_sub(1) {
            session_a
                .add_local_input(PlayerHandle::new(player), 0)
                .expect("add measured networked input to A");
        }
        black_box(
            session_a
                .advance_frame()
                .expect("advance measured networked frame on A"),
        )
    });
    assert_eq!(
        requests
            .iter()
            .filter(|request| matches!(request, FortressRequest::AdvanceFrame { .. }))
            .count(),
        1,
        "the measured frame must request exactly one application advance"
    );
    assert!(
        requests
            .iter()
            .all(|request| !matches!(request, FortressRequest::LoadGameState { .. })),
        "the measured steady-state frame must not include rollback work"
    );
    black_box(requests);
    assert_eq!(
        sends_a.load(Ordering::Relaxed),
        sends_before + 1,
        "measured frame must exercise one endpoint send"
    );
    let metrics_after = session_a
        .peer_metrics(remote_handle)
        .expect("read A peer metrics after measurement");
    assert_eq!(
        metrics_after.messages_sent_by_kind.get(MessageKind::Input),
        metrics_before.messages_sent_by_kind.get(MessageKind::Input) + 1,
        "the measured endpoint message must be an Input packet"
    );
    assert_eq!(
        metrics_after.input_bytes_pre_compression,
        metrics_before.input_bytes_pre_compression
            + u64::try_from(num_players.saturating_sub(1) * size_of::<u32>())
                .expect("bounded input bytes fit u64"),
        "the measured Input packet must include every local player's bytes"
    );
    assert!(
        metrics_after.input_bytes_post_compression > metrics_before.input_bytes_post_compression,
        "the measured Input packet must exercise delta/RLE compression"
    );
    assert_eq!(
        metrics_after.pending_output_len, 1,
        "the non-allocating sink must leave exactly one bounded frame awaiting acknowledgement"
    );
    (stats, settle_polls)
}

/// An in-memory full mesh of synchronized sessions, one local player each.
/// `drop_first` and `sends_first` control and count peer 0's outbound sends;
/// `hold_first` holds back peer 0's inbound gated messages (see
/// [`InboundGate`]).
struct Mesh {
    sessions: Vec<P2PSession<AllocationConfig>>,
    fabric: MeshFabric,
    addresses: Vec<SocketAddr>,
    drop_first: Arc<AtomicBool>,
    sends_first: Arc<AtomicUsize>,
    hold_first: Arc<AtomicBool>,
}

/// Builds and synchronizes a `num_players`-peer [`Mesh`] on a frozen protocol
/// clock. Peer 0's inbound messages of the `gated` kinds pass through
/// [`InboundGate`]; with `withhold_first`, peer 0 discards them all.
/// `max_prediction` overrides the builder's prediction window.
fn synchronized_mesh(
    num_players: usize,
    desync_detection: DesyncDetection,
    gated: &'static [MessageKind],
    withhold_first: bool,
    max_prediction: Option<usize>,
) -> Mesh {
    let addresses: Vec<SocketAddr> = (0..num_players)
        .map(|index| {
            SocketAddr::from((
                [127, 0, 0, 1],
                31_100 + u16::try_from(index).expect("mesh size fits u16"),
            ))
        })
        .collect();
    let fabric: MeshFabric = Arc::new(Mutex::new(
        addresses
            .iter()
            .map(|addr| (*addr, MeshInbox::new()))
            .collect(),
    ));
    let (protocol_config, _clock_reads) = frozen_protocol_config();
    let drop_first = Arc::new(AtomicBool::new(false));
    let sends_first = Arc::new(AtomicUsize::new(0));
    let hold_first = Arc::new(AtomicBool::new(false));
    let mut sessions: Vec<P2PSession<AllocationConfig>> = (0..num_players)
        .map(|local| {
            let mut builder = SessionBuilder::new()
                .with_num_players(num_players)
                .expect("configure mesh allocation-contract player count")
                .with_protocol_config(protocol_config.clone())
                .with_desync_detection_mode(desync_detection);
            if let Some(window) = max_prediction {
                builder = builder.with_max_prediction_window(window);
            }
            for (player, addr) in addresses.iter().enumerate() {
                builder = if player == local {
                    builder.add_local_player(PlayerHandle::new(player))
                } else {
                    builder.add_remote_player(PlayerHandle::new(player), *addr)
                }
                .expect("add mesh allocation-contract player");
            }
            let (drop_outbound, sends, gate) = if local == 0 {
                (
                    Arc::clone(&drop_first),
                    Arc::clone(&sends_first),
                    Some(InboundGate {
                        kinds: gated,
                        withhold: withhold_first,
                        hold: Arc::clone(&hold_first),
                        held: MeshInbox::new(),
                    }),
                )
            } else {
                (
                    Arc::new(AtomicBool::new(false)),
                    Arc::new(AtomicUsize::new(0)),
                    None,
                )
            };
            builder
                .start_p2p_session(MeshSocket {
                    local_addr: addresses[local],
                    fabric: Arc::clone(&fabric),
                    drop_outbound,
                    sends,
                    gate,
                })
                .expect("construct mesh allocation-contract session")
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
    Mesh {
        sessions,
        fabric,
        addresses,
        drop_first,
        sends_first,
        hold_first,
    }
}

/// Asserts that nothing waits in peer 0's inbox, so a measured frame cannot
/// charge decoding to the operation it measures.
#[track_caller]
fn assert_first_inbox_drained(mesh: &Mesh) {
    assert!(
        mesh.fabric
            .lock()
            .expect("lock the mesh fabric")
            .get(&mesh.addresses[0])
            .is_some_and(MeshInbox::is_empty),
        "peer 0's inbox must be drained before the measured frame"
    );
}

/// Measures one warmed `advance_frame` on peer 0 of an `num_players`-peer
/// full mesh: one local player and `num_players - 1` remote endpoints, every
/// endpoint sending one Input packet. This is the per-endpoint cost #893
/// targets; the two-peer fixture above pins only a single endpoint.
fn warmed_mesh_p2p_send_stats(num_players: usize) -> Stats {
    let mut mesh = synchronized_mesh(num_players, DesyncDetection::Off, &[], false, None);
    let sessions = &mut mesh.sessions;

    for _warm_up_frame in 0..3 {
        for (player, session) in sessions.iter_mut().enumerate() {
            session
                .add_local_input(PlayerHandle::new(player), 0)
                .expect("add mesh warm-up input");
            fulfill_save_requests(session.advance_frame().expect("advance mesh warm-up frame"));
        }
        for _ in 0..4 {
            for session in sessions.iter_mut() {
                session.poll_remote_clients();
            }
        }
    }
    for remote in 1..num_players {
        assert_eq!(
            sessions[0]
                .peer_metrics(PlayerHandle::new(remote))
                .expect("read mesh peer metrics")
                .pending_output_len,
            0,
            "every warm-up input to remote {remote} must be acknowledged before measuring"
        );
    }
    // Nothing may wait in peer 0's inbox, or the measured poll would charge its
    // decoding to the send.
    assert_first_inbox_drained(&mesh);

    mesh.drop_first.store(true, Ordering::Relaxed);
    let sends_before = mesh.sends_first.load(Ordering::Relaxed);
    let first = &mut mesh.sessions[0];
    let (requests, stats) = measure(|| {
        first
            .add_local_input(PlayerHandle::new(0), 0)
            .expect("add measured mesh input");
        black_box(first.advance_frame().expect("advance measured mesh frame"))
    });
    assert_eq!(
        requests
            .iter()
            .filter(|request| matches!(request, FortressRequest::AdvanceFrame { .. }))
            .count(),
        1,
        "the measured mesh frame must request exactly one application advance"
    );
    black_box(requests);
    assert_eq!(
        mesh.sends_first.load(Ordering::Relaxed),
        sends_before + num_players - 1,
        "the measured mesh frame must send one packet to every remote endpoint"
    );
    stats
}

/// Measures one warmed `advance_frame` on peer 0 of a `num_players`-peer mesh
/// with desync detection on at interval 1, right after a poll that delivered
/// `batch` checksum reports from every remote endpoint (#1095). Every save
/// carries the same checksum, so every report matches.
///
/// Each cycle advances every peer `batch` frames while peer 0 holds its inbound
/// reports back, then releases them and polls the mesh, so each endpoint's
/// `batch` reports arrive in one receive batch and peer 0's next advance
/// compares them all. With `deliver_reports` false, peer 0 discards every
/// inbound report instead, and the run is otherwise the same: identical
/// inputs, saves, local checksum history, and checksum sends. The two runs'
/// measured frames therefore differ only in the comparison's own work.
///
/// Returns the measured stats and how many reports peer 0 compared from each
/// remote endpoint in that frame, the witness that the comparison ran.
fn warmed_mesh_desync_compare_stats(
    num_players: usize,
    batch: usize,
    deliver_reports: bool,
) -> (Stats, Vec<u64>) {
    let mut mesh = synchronized_mesh(
        num_players,
        DesyncDetection::On { interval: 1 },
        REPORT_KINDS,
        !deliver_reports,
        None,
    );
    let sessions = &mut mesh.sessions;

    // A peer's first checksum report goes out a few frames after the session
    // starts, so the first cycles compare nothing. Twelve cycles leave several
    // full comparisons to warm every container the measured one can touch.
    for _warm_up_cycle in 0..12 {
        mesh.hold_first.store(true, Ordering::Relaxed);
        for _ in 0..batch {
            for (player, session) in sessions.iter_mut().enumerate() {
                session
                    .add_local_input(PlayerHandle::new(player), 0)
                    .expect("add desync-compare warm-up input");
                fulfill_save_requests(
                    session
                        .advance_frame()
                        .expect("advance desync-compare warm-up frame"),
                );
            }
        }
        mesh.hold_first.store(false, Ordering::Relaxed);
        for _ in 0..4 {
            for session in sessions.iter_mut() {
                session.poll_remote_clients();
            }
        }
    }
    assert_first_inbox_drained(&mesh);

    mesh.drop_first.store(true, Ordering::Relaxed);
    let compared_before = mesh.sessions[0].metrics().checksums_compared;
    let pending_before = pending_report_counts(&mesh.sessions[0], num_players);
    assert!(
        !deliver_reports || compared_before > 0,
        "the warm-up must compare reports, or the measured frame is the first comparison"
    );
    let first = &mut mesh.sessions[0];
    let (requests, stats) = measure(|| {
        first
            .add_local_input(PlayerHandle::new(0), 0)
            .expect("add measured desync-compare input");
        black_box(
            first
                .advance_frame()
                .expect("advance measured desync-compare frame"),
        )
    });
    assert!(
        requests
            .iter()
            .all(|request| !matches!(request, FortressRequest::LoadGameState { .. })),
        "the measured desync-compare frame must not include rollback work"
    );
    black_box(requests);
    let metrics = mesh.sessions[0].metrics();
    assert_eq!(
        metrics.checksums_mismatched, 0,
        "every desync-compare report must match"
    );
    let compared = metrics.checksums_compared - compared_before;
    // Each compared report is removed from its endpoint's pending reports.
    let consumed: Vec<u64> = pending_before
        .iter()
        .zip(pending_report_counts(&mesh.sessions[0], num_players))
        .map(|(before, after)| before - after)
        .collect();
    assert_eq!(
        consumed.iter().sum::<u64>(),
        compared,
        "every report the measured frame consumed must have been compared"
    );
    (stats, consumed)
}

/// Each remote endpoint's pending checksum-report count, in player order.
fn pending_report_counts(session: &P2PSession<AllocationConfig>, num_players: usize) -> Vec<u64> {
    (1..num_players)
        .map(|remote| {
            session
                .peer_metrics(PlayerHandle::new(remote))
                .expect("read desync-compare peer metrics")
                .pending_checksums_len
        })
        .collect()
}

/// #1095: comparing peer checksum reports reuses one session-owned removal
/// scratch, so a warmed comparison allocates nothing. Before the fix each
/// endpoint's pass allocated its own list of compared frames and dropped it:
/// one 16-byte allocation per remote endpoint per comparing frame, so 1, 3,
/// and 7 at N=2, 4, and 8, whether each endpoint had 1 report or 2 to 4 in one
/// receive batch.
///
/// The measured frame also stores and sends a local checksum and sends the
/// Input packets, so its stats are compared with the same frame in a run whose
/// peer 0 withholds every report: the difference is the comparison's own
/// allocation. That difference cannot see an allocation the comparison makes
/// whether or not a report arrived, so the control is also held to the
/// desync-off send ceilings above: checksum sends and the local history add
/// nothing to a warmed frame. A batch of 4 must compare more than one report
/// from every endpoint in one pass. Report timing depends on each peer's place
/// in the advance order, so the batch's last report is not always comparable
/// yet.
fn checksum_comparison_reuses_removal_scratch() {
    for (players, operation_ceiling, byte_ceiling) in [(2, 2, 54), (4, 6, 162), (8, 15, 666)] {
        for batch in [1_u64, 4] {
            let label = format!("warmed {players}-peer desync comparison of {batch} reports");
            let reports = usize::try_from(batch).expect("batch fits usize");
            black_box(warmed_mesh_desync_compare_stats(players, reports, true));
            let (withheld, withheld_consumed) =
                warmed_mesh_desync_compare_stats(players, reports, false);
            let (delivered, consumed) = warmed_mesh_desync_compare_stats(players, reports, true);
            let repeated = warmed_mesh_desync_compare_stats(players, reports, true);
            assert!(
                withheld_consumed.iter().all(|&count| count == 0),
                "{label}: the control compared reports: {withheld_consumed:?}"
            );
            assert_allocation_ceiling(
                &format!("{label}, control"),
                withheld,
                operation_ceiling,
                byte_ceiling,
            );
            let fewest = if batch > 1 { 2 } else { 1 };
            assert!(
                consumed
                    .iter()
                    .all(|count| (fewest..=batch).contains(count)),
                "{label}: every endpoint must compare {fewest} to {batch} reports: {consumed:?}"
            );
            assert_eq!(repeated, (delivered, consumed), "{label} repetition");
            assert_eq!(
                (
                    delivered.allocations,
                    delivered.reallocations,
                    delivered.bytes_allocated,
                    delivered.bytes_reallocated,
                ),
                (
                    withheld.allocations,
                    withheld.reallocations,
                    withheld.bytes_allocated,
                    withheld.bytes_reallocated,
                ),
                "{label}: comparing reports must not allocate \
                 (delivered {delivered:?}, withheld {withheld:?})"
            );
        }
    }
}

/// Each remote endpoint's pending-output length on `session`, in player order.
fn pending_output_lens(session: &P2PSession<AllocationConfig>, num_players: usize) -> Vec<u64> {
    (1..num_players)
        .map(|remote| {
            session
                .peer_metrics(PlayerHandle::new(remote))
                .expect("read batched-ack peer metrics")
                .pending_output_len
        })
        .collect()
}

/// The prediction window of the batched-ack mesh (#1094). A peer's confirmed
/// frame waits on every other peer's gossip, so after a released cycle it
/// trails the current frame by `k + 1`, and the hold keeps peer 0 from
/// confirming anything new. Peer 0's `k`-th advance of a cycle therefore runs
/// `2k` frames ahead, which the default window of 8 refuses at `k = 4`.
const BATCHED_ACK_PREDICTION: usize = 16;

/// Adds one input to `session` and advances it.
fn advance_batched_ack_frame(
    session: &mut P2PSession<AllocationConfig>,
    player: usize,
) -> fortress_rollback::RequestVec<AllocationConfig> {
    session
        .add_local_input(PlayerHandle::new(player), 0)
        .expect("add batched-ack input");
    session.advance_frame().expect("advance batched-ack frame")
}

/// Asserts that a batched-ack advance advanced one frame, and fulfills its
/// saves.
#[track_caller]
fn complete_batched_ack_frame(
    requests: fortress_rollback::RequestVec<AllocationConfig>,
    player: usize,
) {
    assert_eq!(
        requests
            .iter()
            .filter(|request| matches!(request, FortressRequest::AdvanceFrame { .. }))
            .count(),
        1,
        "batched-ack peer {player} must advance one frame"
    );
    fulfill_save_requests(requests);
}

/// Advances peer 0 `batch` frames while its inbound acks are held, then every
/// remote `batch` frames, then releases the acks and polls the mesh (#1094).
///
/// Each remote receives peer 0's `batch` frames at its first advance, so its
/// first `Input` acknowledges them all. Peer 0 receives that cumulative ack
/// in one receive batch, which retires `batch` frames from every endpoint at
/// once. Returns peer 0's per-endpoint pending output before the release, the
/// witness that the hold kept every ack back.
fn batched_ack_cycle(mesh: &mut Mesh, num_players: usize, batch: usize) -> Vec<u64> {
    mesh.hold_first.store(true, Ordering::Relaxed);
    for (player, session) in mesh.sessions.iter_mut().enumerate() {
        for _ in 0..batch {
            complete_batched_ack_frame(advance_batched_ack_frame(session, player), player);
        }
    }
    let held = pending_output_lens(&mesh.sessions[0], num_players);
    mesh.hold_first.store(false, Ordering::Relaxed);
    for _ in 0..4 {
        for session in &mut mesh.sessions {
            session.poll_remote_clients();
        }
    }
    held
}

/// Measures each of peer 0's `batch` advances right after one receive batch
/// retired `batch` frames from every remote endpoint (#1094). Peer 0's acks
/// are held across those advances, as in every warm-up cycle, so the measured
/// sends start from the buffers the batched ack freed.
fn warmed_mesh_batched_ack_send_stats(num_players: usize, batch: usize) -> Vec<Stats> {
    let mut mesh = synchronized_mesh(
        num_players,
        DesyncDetection::Off,
        ACK_KINDS,
        false,
        Some(BATCHED_ACK_PREDICTION),
    );
    let batch_len = u64::try_from(batch).expect("batch fits u64");
    for _warm_up_cycle in 0..6 {
        let held = batched_ack_cycle(&mut mesh, num_players, batch);
        assert!(
            held.iter().all(|&len| len == batch_len),
            "the hold must keep every ack of the batch back: {held:?}"
        );
        let released = pending_output_lens(&mesh.sessions[0], num_players);
        assert!(
            released.iter().all(|&len| len == 0),
            "the released acks must retire every frame of the batch: {released:?}"
        );
    }
    assert_first_inbox_drained(&mesh);

    mesh.hold_first.store(true, Ordering::Relaxed);
    mesh.drop_first.store(true, Ordering::Relaxed);
    let sends_before = mesh.sends_first.load(Ordering::Relaxed);
    let first = &mut mesh.sessions[0];
    let stats = (0..batch)
        .map(|_| {
            let (requests, stats) = measure(|| black_box(advance_batched_ack_frame(first, 0)));
            complete_batched_ack_frame(requests, 0);
            stats
        })
        .collect();
    assert_eq!(
        mesh.sends_first.load(Ordering::Relaxed),
        sends_before + batch * (num_players - 1),
        "every measured frame must send one packet to every remote endpoint"
    );
    stats
}

/// #1094: an endpoint keeps every input buffer a batched acknowledgement
/// frees, so the sends after a `k`-frame cumulative ack allocate no input
/// buffer. Before the fix an endpoint kept only one of the `k` freed buffers.
/// Its first send after the ack reused it, and each later send allocated a new
/// 4-byte buffer and kept it queued: one more allocation and 4 more retained
/// bytes per remote endpoint in every advance after the first (3 / 4 instead
/// of 2 / 0 at N=2, 22 / 92 instead of 15 / 64 at N=8). `k = 1`, which one
/// spare buffer covered, is held to the ceilings alone.
///
/// The first advance after the ack is held to the desync-off mesh send
/// ceilings above, so a send that allocated its input buffer every time
/// would fail there. Each later advance encodes one more pending frame per
/// endpoint, so its packets are a few bytes longer; their buffers are freed
/// within the advance. Each later advance must therefore match the first in
/// allocation operations and in bytes still allocated when it returns.
fn batched_acks_reuse_every_input_buffer() {
    let retained = |stats: &Stats| {
        isize::try_from(allocated_and_grown_bytes(*stats)).expect("allocated bytes fit isize")
            - isize::try_from(stats.bytes_deallocated).expect("deallocated bytes fit isize")
    };
    let mut allocating = Vec::new();
    for (players, operation_ceiling, byte_ceiling) in [(2, 2, 54), (4, 6, 162), (8, 15, 666)] {
        for batch in [1, 2, 4] {
            black_box(warmed_mesh_batched_ack_send_stats(players, batch));
            let stats = warmed_mesh_batched_ack_send_stats(players, batch);
            assert_eq!(
                warmed_mesh_batched_ack_send_stats(players, batch),
                stats,
                "warmed {players}-peer sends after a {batch}-frame batched ack repetition"
            );
            let first = &stats[0];
            assert_allocation_ceiling(
                &format!("warmed {players}-peer first send after a {batch}-frame batched ack"),
                *first,
                operation_ceiling,
                byte_ceiling,
            );
            for (advance, later) in stats.iter().enumerate().skip(1) {
                if (later.allocations, later.reallocations, retained(later))
                    != (first.allocations, first.reallocations, retained(first))
                {
                    allocating.push(format!(
                        "N={players} k={batch} advance {advance}: {later:?} (first {first:?})"
                    ));
                }
            }
        }
    }
    assert!(
        allocating.is_empty(),
        "every send after a batched ack must reuse a freed input buffer:\n{}",
        allocating.join("\n")
    );
}

/// Returns the measured stats and how many times the protocol read the injected
/// clock. The count is the witness that the fixture's frozen clock is applied:
/// without the injection the protocol uses `Instant::now()` and the count stays
/// zero, which fails deterministically instead of waiting for runner load to
/// cross a periodic boundary. The peer keeps its own counter so losing only the
/// peer's injection is caught here rather than as an intermittent ceiling
/// failure.
fn warmed_networked_p2p_receive_stats(num_players: usize) -> (Stats, usize) {
    warmed_networked_p2p_receive_batch_stats(num_players, 0, false)
}

/// [`warmed_networked_p2p_receive_stats`] with `stale_frames` frames that A
/// already holds ahead of the new one in the measured packet (#898). A's acks
/// are dropped while B advances `stale_frames` more frames and A receives
/// each packet, so B keeps resending every unacked frame: the measured packet
/// carries `stale_frames + 1` frames, of which only the last is new to A. That
/// is the redundant batch a link with RTT of `stale_frames` frames delivers.
/// `drop_acks` drops A's outbound packets from staging on, including the
/// measured poll's ack, so runs compared against each other send the same
/// messages; it must be set whenever `stale_frames > 0`.
fn warmed_networked_p2p_receive_batch_stats(
    num_players: usize,
    stale_frames: usize,
    drop_acks: bool,
) -> (Stats, usize) {
    let (socket_a, socket_b, drop_a, _sends_a) = switchable_socket_pair();
    let addr_a = socket_a.local_addr;
    let addr_b = socket_b.local_addr;
    let remote_handle = PlayerHandle::new(num_players.saturating_sub(1));

    let frozen_instant = web_time::Instant::now();
    let (protocol_config, clock_reads) = frozen_protocol_config_at(frozen_instant);
    let (peer_protocol_config, peer_clock_reads) = frozen_protocol_config_at(frozen_instant);
    let mut builder_a = SessionBuilder::new()
        .with_num_players(num_players)
        .expect("configure receive-contract player count")
        .with_protocol_config(protocol_config)
        .with_desync_detection_mode(DesyncDetection::Off);
    let mut builder_b = SessionBuilder::new()
        .with_num_players(num_players)
        .expect("configure receive-contract player count")
        .with_protocol_config(peer_protocol_config)
        .with_desync_detection_mode(DesyncDetection::Off);
    for player in 0..num_players {
        if player + 1 == num_players {
            builder_a = builder_a
                .add_remote_player(PlayerHandle::new(player), addr_b)
                .expect("add receive-contract remote player to A");
            builder_b = builder_b
                .add_local_player(PlayerHandle::new(player))
                .expect("add receive-contract local player to B");
        } else {
            builder_a = builder_a
                .add_local_player(PlayerHandle::new(player))
                .expect("add receive-contract local player to A");
            builder_b = builder_b
                .add_remote_player(PlayerHandle::new(player), addr_a)
                .expect("add receive-contract remote player to B");
        }
    }
    let mut session_a: P2PSession<AllocationConfig> = builder_a
        .start_p2p_session(socket_a)
        .expect("construct receive-contract session A");
    let mut session_b: P2PSession<AllocationConfig> = builder_b
        .start_p2p_session(socket_b)
        .expect("construct receive-contract session B");

    for _ in 0..64 {
        session_a.poll_remote_clients();
        session_b.poll_remote_clients();
        if session_a.current_state() == SessionState::Running
            && session_b.current_state() == SessionState::Running
        {
            break;
        }
    }
    assert_eq!(session_a.current_state(), SessionState::Running);
    assert_eq!(session_b.current_state(), SessionState::Running);

    for _ in 0..4 {
        for player in 0..num_players.saturating_sub(1) {
            session_a
                .add_local_input(PlayerHandle::new(player), 0)
                .expect("add receive-contract warm-up input to A");
        }
        session_b
            .add_local_input(remote_handle, 0)
            .expect("add receive-contract warm-up input to B");
        fulfill_save_requests(
            session_a
                .advance_frame()
                .expect("advance receive-contract warm-up frame on A"),
        );
        fulfill_save_requests(
            session_b
                .advance_frame()
                .expect("advance receive-contract warm-up frame on B"),
        );
        for _ in 0..4 {
            session_a.poll_remote_clients();
            session_b.poll_remote_clients();
        }
    }

    // The peer runs its own injected clock. Without this witness, deleting only
    // builder B's injection leaves the measured-session counter nonzero and the
    // peer's real 200 ms quality reports can land in the measured drain under
    // load instead of failing here.
    assert_injected_clock_read(
        "networked P2P receive peer B",
        peer_clock_reads.load(Ordering::Relaxed),
    );

    // Hide A's acks from B so B keeps resending frames A already holds.
    assert!(
        drop_acks || stale_frames == 0,
        "stale frames need dropped acks"
    );
    drop_a.store(drop_acks, Ordering::Relaxed);
    for _ in 0..stale_frames {
        session_b
            .add_local_input(remote_handle, 0)
            .expect("add receive-contract stale input to B");
        fulfill_save_requests(
            session_b
                .advance_frame()
                .expect("advance receive-contract stale frame on B"),
        );
        session_a.poll_remote_clients();
    }

    // Stage exactly one B -> A Input packet outside the measured region.
    session_b
        .add_local_input(remote_handle, 0)
        .expect("add receive-contract measured input to B");
    fulfill_save_requests(
        session_b
            .advance_frame()
            .expect("advance receive-contract measured frame on B"),
    );
    let reads_before = clock_reads.load(Ordering::Relaxed);
    let ((), stats) = measure(|| {
        session_a.poll_remote_clients();
        black_box(());
    });
    let measured_reads = clock_reads
        .load(Ordering::Relaxed)
        .saturating_sub(reads_before);
    (stats, measured_reads)
}

fn warmed_spectator_poll_stats(num_hosts: usize) -> (Stats, usize) {
    let hosts: Vec<_> = (0..num_hosts)
        .map(|index| {
            let port = 32_001_u16
                .checked_add(u16::try_from(index).expect("allocation host index fits u16"))
                .expect("allocation host port stays in range");
            SocketAddr::from(([127, 0, 0, 1], port))
        })
        .collect();
    let (protocol_config, clock_reads) = frozen_protocol_config();
    let mut session = SessionBuilder::<AllocationConfig>::new()
        .with_num_players(2)
        .expect("configure allocation-contract spectator player count")
        .with_protocol_config(protocol_config)
        .start_spectator_session_multi(&hosts, AllocationSocket)
        .expect("construct allocation-contract spectator session");

    session.poll_remote_clients();
    let reads_before = clock_reads.load(Ordering::Relaxed);
    let ((), stats) = measure(|| {
        session.poll_remote_clients();
        black_box(())
    });
    let measured_reads = clock_reads
        .load(Ordering::Relaxed)
        .saturating_sub(reads_before);
    (stats, measured_reads)
}

fn warmed_spectator_host_frame_stats() -> ([Stats; 2], usize) {
    use fortress_rollback::PlayerType;

    let (host_socket, spectator_socket, _drop, _sends) = switchable_socket_pair();
    let host_addr = host_socket.local_addr;
    let spectator_addr = spectator_socket.local_addr;

    let frozen_instant = web_time::Instant::now();
    let (protocol_config, clock_reads) = frozen_protocol_config_at(frozen_instant);
    let (spectator_protocol_config, spectator_clock_reads) =
        frozen_protocol_config_at(frozen_instant);
    let mut host: P2PSession<AllocationConfig> = SessionBuilder::new()
        .with_num_players(1)
        .expect("configure allocation-contract host player count")
        .with_protocol_config(protocol_config)
        .with_desync_detection_mode(DesyncDetection::Off)
        .add_player(PlayerType::Local, PlayerHandle::new(0))
        .expect("add allocation-contract host player")
        .add_player(PlayerType::Spectator(spectator_addr), PlayerHandle::new(1))
        .expect("add allocation-contract spectator")
        .start_p2p_session(host_socket)
        .expect("construct allocation-contract host session");
    let mut spectator = SessionBuilder::<AllocationConfig>::new()
        .with_num_players(1)
        .expect("configure allocation-contract spectator player count")
        .with_protocol_config(spectator_protocol_config)
        .with_desync_detection_mode(DesyncDetection::Off)
        .start_spectator_session(host_addr, spectator_socket)
        .expect("construct allocation-contract spectator session");

    for _ in 0..256 {
        host.poll_remote_clients();
        spectator.poll_remote_clients();
        if host.current_state() == SessionState::Running
            && spectator.current_state() == SessionState::Running
        {
            break;
        }
    }
    assert_eq!(host.current_state(), SessionState::Running, "host synced");
    assert_eq!(
        spectator.current_state(),
        SessionState::Running,
        "spectator synced"
    );
    // The spectator runs its own injected clock. Without this witness, deleting
    // only the spectator builder's injection leaves the host counter nonzero and
    // the spectator's real timers live during the measured frames.
    assert_injected_clock_read(
        "spectator-host peer spectator",
        spectator_clock_reads.load(Ordering::Relaxed),
    );

    for _ in 0..2 {
        host.add_local_input(PlayerHandle::new(0), 0)
            .expect("add spectator-host warm-up input");
        fulfill_save_requests(
            host.advance_frame()
                .expect("advance spectator-host warm-up frame"),
        );
        for _ in 0..4 {
            host.poll_remote_clients();
            spectator.poll_remote_clients();
        }
    }

    let mut measured_clock_reads = 0;
    let frames = std::array::from_fn(|_| {
        host.add_local_input(PlayerHandle::new(0), 0)
            .expect("add spectator-host measured input");
        let inputs_before = host
            .peer_metrics(PlayerHandle::new(1))
            .expect("read spectator peer metrics before measurement")
            .messages_sent_by_kind
            .get(MessageKind::Input);
        let reads_before = clock_reads.load(Ordering::Relaxed);
        let (requests, stats) = measure(|| {
            black_box(
                host.advance_frame()
                    .expect("advance spectator-host measured frame"),
            )
        });
        measured_clock_reads += clock_reads
            .load(Ordering::Relaxed)
            .saturating_sub(reads_before);
        let inputs_after = host
            .peer_metrics(PlayerHandle::new(1))
            .expect("read spectator peer metrics after measurement")
            .messages_sent_by_kind
            .get(MessageKind::Input);
        assert_eq!(
            inputs_after,
            inputs_before + 1,
            "the measured frame must forward one confirmed input packet to the spectator"
        );
        fulfill_save_requests(requests);
        for _ in 0..4 {
            host.poll_remote_clients();
            spectator.poll_remote_clients();
        }
        stats
    });
    (frames, measured_clock_reads)
}

fn input_event_snapshot_clone_stats(num_players: usize) -> Stats {
    let event: Event<AllocationConfig> = Event::Input {
        input: PlayerInput::new(Frame::new(0), 0),
        player: PlayerHandle::new(0),
        peer_connect_status: Some(vec![ConnectionStatus::default(); num_players].into()),
    };
    let mut clones = Vec::with_capacity(num_players);
    let ((), stats) = measure(|| {
        for _ in 0..num_players {
            clones.push(black_box(&event).clone());
        }
    });
    black_box(clones);
    stats
}

/// Allocation contracts are measured together, on the only thread of this
/// `harness = false` process, so the instrumented allocator observes nothing
/// but the measured operations (#823).
fn warmed_hot_paths_obey_allocation_contracts() {
    // On the macOS hosted runner the first measured region was once charged six
    // allocations (956 bytes beyond the known 4 KiB) before the control ran,
    // failing the exact sensitivity assertion. That was most likely libtest's
    // main-thread bookkeeping (#823), which `harness = false` now rules out.
    // Keep one unasserted region first anyway, to absorb any one-time
    // first-use cost.
    let (warmup, _warmup_stats) = measure(|| vec![0_u8; 4_096]);
    black_box(&warmup);
    drop(warmup);

    // Counter sensitivity: this must detect one known allocation or every
    // zero-allocation assertion below would be capable of passing vacuously.
    let (allocation, control) = measure(|| vec![0_u8; 4_096]);
    black_box(&allocation);
    assert_eq!(
        control.allocations, 1,
        "known-allocation control: {control:?}"
    );
    assert_eq!(
        control.reallocations, 0,
        "known-allocation control: {control:?}"
    );
    assert_eq!(
        control.bytes_allocated, 4_096,
        "known-allocation control: {control:?}"
    );
    drop(allocation);

    // The zero-allocation helper deliberately permits deallocation: its
    // contract is about newly allocated memory, not every allocator event.
    let deallocation = vec![0_u8; 4_096];
    let ((), deallocation_control) = measure(|| drop(deallocation));
    assert_eq!(
        deallocation_control.deallocations, 1,
        "known-deallocation control: {deallocation_control:?}"
    );
    assert_zero_allocations("known-deallocation control", deallocation_control);

    // Synthetic counter sensitivity ensures positive reallocation growth is
    // charged to the byte ceiling even when no fresh allocation is recorded.
    let reallocation_control = Stats {
        reallocations: 1,
        bytes_reallocated: 4_096,
        ..Stats::default()
    };
    assert_eq!(
        allocated_and_grown_bytes(reallocation_control),
        4_096,
        "known-reallocation-growth control: {reallocation_control:?}"
    );
    assert_allocation_ceiling(
        "known-reallocation-growth control",
        reallocation_control,
        1,
        4_096,
    );

    // `encode_into` publicly documents that a caller-provided buffer avoids
    // allocation on the successful path. The first call in a loaded test
    // process can still initialize process-wide lazy diagnostics (the
    // #527/#767 class), so discard one full call before measuring the warmed
    // steady state; the documented ceiling is unchanged. A fresh-process probe
    // measured zero allocations on the very first call, so the one-off
    // 2x72-byte event recorded on #767 is load-sensitive rather than a
    // deterministic first-use allocation, and a process-level witness is not a
    // practical regression test.
    let mut warmup_buffer = [0_u8; 64];
    codec::encode_into(black_box(&0_u32), black_box(&mut warmup_buffer))
        .expect("warm up encode into fixed buffer");
    let mut buffer = [0_u8; 64];
    let (encoded_len, encode_stats) =
        measure(|| codec::encode_into(black_box(&42_u32), black_box(&mut buffer)));
    assert_eq!(encoded_len.expect("encode into fixed buffer"), 4);
    assert_zero_allocations("codec::encode_into", encode_stats);

    // #982: a length prefix alone reserves nothing. A peer that declares a
    // 64 MiB frame and stalls must not hold memory it never sent.
    let mut frame_decoder = codec::FrameDecoder::new();
    let prefix = 0x0400_0000_u32.to_le_bytes();
    let (pushed, prefix_stats) = measure(|| frame_decoder.push(black_box(&prefix)));
    assert_eq!(pushed.expect("prefix-only push"), (None, 4));
    assert_zero_allocations("codec::FrameDecoder prefix-only push", prefix_stats);

    #[cfg(feature = "hot-join")]
    hostile_snapshot_decodes_allocate_in_proportion_to_their_bytes();

    // A handle list allocates nothing up to HandleVec's inline capacity of eight, and may spill
    // once above it.
    let session: SyncTestSession<AllocationConfig> = SessionBuilder::new()
        .with_num_players(8)
        .expect("configure eight-player allocation contract")
        .start_synctest_session()
        .expect("construct eight-player allocation contract");
    let (handles, inline_stats) = measure(|| black_box(&session).local_player_handles());
    assert_eq!(handles.len(), 8);
    assert_zero_allocations("eight-player HandleVec", inline_stats);

    let session: SyncTestSession<AllocationConfig> = SessionBuilder::new()
        .with_num_players(16)
        .expect("configure sixteen-player allocation contract")
        .start_synctest_session()
        .expect("construct sixteen-player allocation contract");
    let (handles, collecting_stats) = measure(|| session.local_player_handles());
    assert_eq!(handles.len(), 16);
    assert_allocation_ceiling("sixteen-player HandleVec spill", collecting_stats, 1, 256);
    drop(handles);

    // Warmed frame input staging reuses constructor-owned storage at every
    // scale. N=2 and N=4 therefore touch no allocator; N=16 retains one exact
    // 128-byte spill for the returned 16-player InputVec above inline capacity.
    for (players, operation_ceiling, byte_ceiling) in [(2, 0, 0), (4, 0, 0), (16, 1, 128)] {
        // A first call can initialize lazy process-wide diagnostics that are not
        // part of the per-frame contract. Charge that one-time work outside the
        // measured repetitions; the contract is about the warmed steady state.
        black_box(warmed_synctest_frame_stats(players));
        let repeated = warmed_synctest_frame_stats(players);
        let first = repeated[0];
        for (repetition, (frame, stats)) in repeated.iter().enumerate().skip(1) {
            assert_eq!(
                *stats, first.1,
                "warmed {players}-player sync-test frame repetition {repetition} at frame {frame}"
            );
        }
        assert_allocation_ceiling(
            &format!("warmed {players}-player sync-test frame"),
            first.1,
            operation_ceiling,
            byte_ceiling,
        );
    }

    // The default check distance (2) rolls back every frame. A warmed frame
    // returns six requests (the load; the replay's advance, save, and advance;
    // and the frame's own save and advance), which spill `RequestVec`'s four inline
    // slots: one 384-byte allocation per frame, the only one at N=2 and N=4.
    // Removing it would need a larger public `RequestVec` inline capacity
    // (#901). N=16 adds the 128-byte InputVec spill for each of the three
    // AdvanceFrame requests: four allocations, 768 bytes.
    for (players, operation_ceiling, byte_ceiling) in [(2, 1, 384), (4, 1, 384), (16, 4, 768)] {
        black_box(warmed_synctest_frame_stats_at(players, 2));
        let repeated = warmed_synctest_frame_stats_at(players, 2);
        let first = repeated[0];
        for (repetition, (frame, stats)) in repeated.iter().enumerate().skip(1) {
            assert_eq!(
                *stats, first.1,
                "warmed {players}-player default-distance sync-test frame repetition {repetition} at frame {frame}"
            );
        }
        assert_allocation_ceiling(
            &format!("warmed {players}-player default-distance sync-test frame"),
            first.1,
            operation_ceiling,
            byte_ceiling,
        );
    }

    for (players, operation_ceiling, byte_ceiling) in [(2, 0, 0), (4, 0, 0), (16, 1, 128)] {
        // A first call can initialize lazy process-wide diagnostics that are not
        // part of the per-frame contract. Charge that one-time work outside the
        // measured repetitions; the contract is about the warmed steady state.
        black_box(warmed_all_local_p2p_frame_stats(players));
        let repeated = warmed_all_local_p2p_frame_stats(players);
        let first = repeated[0];
        for (repetition, (frame, stats)) in repeated.iter().enumerate().skip(1) {
            assert_eq!(
                *stats, first.1,
                "warmed {players}-player all-local P2P frame repetition {repetition} at frame {frame}"
            );
        }
        assert_allocation_ceiling(
            &format!("warmed {players}-player all-local P2P frame"),
            first.1,
            operation_ceiling,
            byte_ceiling,
        );
    }

    // This real synchronized one-endpoint path includes Fortress's internal
    // receive/control poll plus input serialization, delta/RLE compression,
    // status gossip, and request construction. The switchable socket counts
    // submission but deliberately excludes adapter buffering and cloning. Its
    // allocation contract is bounded rather than zero: the delta/RLE output and
    // the Input body's connect-status copy are per packet, and are released
    // after submission. The input itself is encoded into a session buffer that
    // is reused every frame, and the endpoint's retained copy reuses the buffer
    // its last acknowledgment freed (#893); before that, each frame also
    // allocated the retained input buffer (3 / 64, 3 / 84, 4 / 440). The byte
    // ceilings also prevent the empty graceful-drop poll from restoring its
    // former 28 KiB reservation.
    for (players, operation_ceiling, byte_ceiling) in [(2, 2, 54), (4, 2, 66), (16, 3, 362)] {
        black_box(warmed_networked_p2p_send_stats(players));
        let first = warmed_networked_p2p_send_stats(players);
        for repetition in 1..3 {
            assert_eq!(
                warmed_networked_p2p_send_stats(players),
                first,
                "warmed {players}-player networked P2P send repetition {repetition}"
            );
        }
        assert_allocation_ceiling(
            &format!("warmed {players}-player networked P2P send"),
            first,
            operation_ceiling,
            byte_ceiling,
        );
    }

    // #666 regression: a loaded runner can deschedule this thread between the
    // warm-up polls and the measured frame. With a real clock the peer then
    // emits a quality report or keepalive, and the measured `advance_frame`
    // drains it, charging non-per-frame work to the contract (the merge queue
    // observed 7 allocations / 958 bytes against the then steady state of 3 / 58).
    // The frozen protocol clock must keep the settled and unsettled
    // measurements identical at the documented ceiling.
    let (steady_state, unsettled_polls) =
        warmed_networked_p2p_send_settled_stats(2, Duration::ZERO);
    assert_eq!(
        unsettled_polls, 0,
        "the unsettled baseline must not poll the peer"
    );
    let (settled, settle_polls) =
        warmed_networked_p2p_send_settled_stats(2, Duration::from_millis(400));
    assert_eq!(
        settle_polls, 1,
        "the regression must exercise exactly one settle poll"
    );
    assert_eq!(
        settled, steady_state,
        "a 400 ms peer settle must not add periodic protocol work to the measured frame"
    );
    assert_allocation_ceiling("settled 2-player networked P2P send", settled, 2, 54);

    // #893: in a full mesh every remote endpoint sends the same local input.
    // The session encodes it once per frame into a reused buffer, and each
    // endpoint's retained copy reuses the buffer its last acknowledgment freed,
    // so what remains per endpoint is its own delta/RLE output and connect-status
    // copy: two allocations, plus one shared growth from N=8. Before #893 each
    // endpoint also encoded and allocated the input: 9 / 174, 22 / 694, and
    // 46 / 2438 at N=4, 8, and 16.
    for (players, operation_ceiling, byte_ceiling) in [(4, 6, 162), (8, 15, 666), (16, 31, 2378)] {
        black_box(warmed_mesh_p2p_send_stats(players));
        let first = warmed_mesh_p2p_send_stats(players);
        for repetition in 1..3 {
            assert_eq!(
                warmed_mesh_p2p_send_stats(players),
                first,
                "warmed {players}-peer mesh send repetition {repetition}"
            );
        }
        assert_allocation_ceiling(
            &format!("warmed {players}-peer mesh send"),
            first,
            operation_ceiling,
            byte_ceiling,
        );
    }

    checksum_comparison_reuses_removal_scratch();
    batched_acks_reuse_every_input_buffer();

    // A warmed receive poll that consumes one remote Input packet must not
    // allocate per-frame staging containers: the decode staging frame and its
    // per-player input vector stay inline for the common <=4 case. A P2P
    // endpoint builds no connect-status snapshot for its input events (#899),
    // so the cost no longer grows with the player count. Baselines: 8/1408 at
    // N=2 before the staging change, then 5/1024 at N=2 before #899.
    let mut receive_by_players = Vec::new();
    for players in [2, 4, 16] {
        black_box(warmed_networked_p2p_receive_stats(players));
        let (first, clock_reads) = warmed_networked_p2p_receive_stats(players);
        assert_injected_clock_read(
            &format!("warmed {players}-player networked P2P receive"),
            clock_reads,
        );
        for repetition in 1..3 {
            let (stats, repeated_reads) = warmed_networked_p2p_receive_stats(players);
            assert_injected_clock_read(
                &format!("warmed {players}-player networked P2P receive repetition {repetition}"),
                repeated_reads,
            );
            assert_eq!(
                stats, first,
                "warmed {players}-player networked P2P receive repetition {repetition}"
            );
        }
        assert_allocation_ceiling(
            &format!("warmed {players}-player networked P2P receive"),
            first,
            4,
            992,
        );
        receive_by_players.push((players, first.allocations, first.bytes_allocated));
    }
    // #899: no per-player snapshot, so the cost is the same at every N.
    let n2 = receive_by_players[0];
    for &(players, allocations, bytes) in &receive_by_players {
        assert_eq!(
            (allocations, bytes),
            (n2.1, n2.2),
            "the {players}-player receive must cost the same as 2 players"
        );
    }

    // #898: a link with an RTT of k frames delivers each Input packet with k
    // frames the receiver already holds ahead of the new one. The decoder
    // skips those by offset, so a stale batch costs the same allocations as a
    // single-frame packet. Its bytes grow only by the shared RLE buffer, one
    // encoded `u32` per frame, which also witnesses that the batch
    // really carried the stale frames. Before the fix every stale frame cost
    // its own buffer: 6/1056 at k=1, 8/1120 at k=3, and 14/2768 at k=6. k=6 is
    // skipped because there the measured insert is A's 12th `recv_inputs`
    // entry (the NULL seed, 4 warm-up frames, 6 stale, the new one), which
    // splits the B-tree leaf: 2 retained nodes, a one-time history growth
    // unrelated to the batch. That depends on the fixture's 4 warm-up frames
    // and on no entry being pruned yet. k=8 would stall B at its prediction
    // window, so nothing would be measured. Every run drops A's acks, the
    // k=0 baseline included, so all of them send the same messages.
    let (no_stale, _) = warmed_networked_p2p_receive_batch_stats(2, 0, true);
    for stale in [1_usize, 3, 5, 7] {
        black_box(warmed_networked_p2p_receive_batch_stats(2, stale, true));
        let (first, clock_reads) = warmed_networked_p2p_receive_batch_stats(2, stale, true);
        let label = format!("2-player networked P2P receive with {stale} stale frames");
        assert_injected_clock_read(&label, clock_reads);
        let (again, _) = warmed_networked_p2p_receive_batch_stats(2, stale, true);
        assert_eq!(again, first, "{label} repetition");
        assert_eq!(
            (first.allocations, first.reallocations),
            (no_stale.allocations, no_stale.reallocations),
            "{label}: stale frames must not allocate ({first:?} vs {no_stale:?})"
        );
        assert_eq!(
            first.bytes_allocated,
            no_stale.bytes_allocated + size_of::<u32>() * stale,
            "{label}: only the shared RLE buffer may grow, by 4 bytes per frame \
             ({first:?} vs {no_stale:?})"
        );
    }

    // An input-idle spectator still polls every render/network tick. Once its
    // host-indexed scratch space is warmed, that no-message/no-event path must
    // retain and reuse the bounded storage instead of allocating per poll.
    for hosts in [1, 4] {
        black_box(warmed_spectator_poll_stats(hosts));
        let (first, clock_reads) = warmed_spectator_poll_stats(hosts);
        assert_injected_clock_read(&format!("warmed {hosts}-host spectator poll"), clock_reads);
        for repetition in 1..3 {
            let (stats, repeated_reads) = warmed_spectator_poll_stats(hosts);
            assert_injected_clock_read(
                &format!("warmed {hosts}-host spectator poll repetition {repetition}"),
                repeated_reads,
            );
            assert_eq!(
                stats, first,
                "warmed {hosts}-host spectator poll repetition {repetition}"
            );
        }
        assert_zero_allocations(&format!("warmed {hosts}-host spectator poll"), first);
    }

    // A built-in adapter poll that finds no queued datagram must not allocate a
    // batch reservation: applications poll every frame even when the socket is
    // idle. The first decoded message still gets the typical four-slot batch.
    let mut idle_socket = fortress_rollback::UdpNonBlockingSocket::bind_to_port(0)
        .expect("bind allocation-contract UDP socket");
    let ((), idle_poll_stats) = measure(|| {
        black_box(idle_socket.receive_all_messages());
    });
    assert_zero_allocations("idle built-in UDP receive poll", idle_poll_stats);

    // A serving host sends the confirmed frame's inputs to every spectator once
    // per advance. The ordered confirmed-input vector now serializes directly,
    // so this path must retain only the send's own encode buffers instead of a
    // per-frame handle map (the byte ceiling is the map-regression guard;
    // operations keep a little headroom for allocator/compression growth).
    black_box(warmed_spectator_host_frame_stats());
    let (spectator_host_frames, spectator_host_clock_reads) = warmed_spectator_host_frame_stats();
    assert_injected_clock_read("warmed spectator-host frame", spectator_host_clock_reads);
    for (repetition, stats) in spectator_host_frames.iter().enumerate() {
        assert_allocation_ceiling(
            &format!("warmed spectator-host frame repetition {repetition}"),
            *stats,
            6,
            128,
        );
    }
    assert_eq!(
        spectator_host_frames[0], spectator_host_frames[1],
        "warmed spectator-host frame repetitions"
    );

    // Small RLE inputs take the conservative single-pass reservation (one
    // allocation sized for the worst-case encoding). The exact two-pass
    // fallback would reserve only the two-byte encoded output, so checking the
    // reservation keeps the small-input fast path mutation-visible.
    let (rle_encoded, rle_stats) = measure(|| {
        fortress_rollback::rle::try_encode([0_u8; 32])
            .expect("encode an allocation-contract RLE run")
    });
    assert_eq!(rle_encoded.len(), 2);
    assert_eq!(
        rle_stats.allocations, 1,
        "single-pass RLE encoding must allocate once: {rle_stats:?}"
    );
    assert!(
        allocated_and_grown_bytes(rle_stats) >= 32,
        "small RLE encoding must use the conservative single-pass reservation: {rle_stats:?}"
    );

    // Every player event decoded from one Input frame observes the same
    // immutable connection-status snapshot. Cloning that internal event must
    // share the snapshot instead of duplicating its player-count-sized buffer.
    for players in [2, 4, 16] {
        assert_zero_allocations(
            &format!("{players}-player input-event snapshot clones"),
            input_event_snapshot_clone_stats(players),
        );
    }
}
