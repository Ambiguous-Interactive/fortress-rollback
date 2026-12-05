//! Allocation contract for the periodic quality-report path (#674).
//!
//! This binary intentionally holds a single test. `stats_alloc` measures the
//! process-wide allocator, so a second test in the same process could allocate
//! inside a measured region - including from libtest's own harness under plain
//! `cargo test`. One test per binary keeps both runners correct, which is the
//! same reason `tests/allocation_contract.rs` exists separately.
//!
//! #666 froze the protocol clock in the per-frame fixtures so wall-clock-gated
//! traffic could not land inside a measured region. That removed the periodic
//! path from the allocation contract entirely; this fixture puts it back with an
//! *advanceable* clock.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]
#![forbid(unsafe_code)]

use std::alloc::System;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use fortress_rollback::{
    Config, DesyncDetection, FortressRequest, Message, NonBlockingSocket, P2PSession, PlayerHandle,
    ProtocolConfig, SessionBuilder, SessionState, SyncConfig,
};
use stats_alloc::{Region, Stats, StatsAlloc, INSTRUMENTED_SYSTEM};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

#[derive(Clone)]
struct AllocationConfig;

impl Config for AllocationConfig {
    type Input = u32;
    type State = u32;
    type Address = SocketAddr;
}

struct SwitchableSocket {
    local_addr: SocketAddr,
    peer_addr: SocketAddr,
    sender: mpsc::Sender<(SocketAddr, Message)>,
    receiver: Mutex<mpsc::Receiver<(SocketAddr, Message)>>,
    sends: Arc<AtomicUsize>,
}

impl NonBlockingSocket<SocketAddr> for SwitchableSocket {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        if *addr != self.peer_addr {
            return;
        }
        self.sends.fetch_add(1, Ordering::Relaxed);
        let _result = self.sender.send((self.local_addr, msg.clone()));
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
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
) {
    let addr_a = SocketAddr::from(([127, 0, 0, 1], 31_011));
    let addr_b = SocketAddr::from(([127, 0, 0, 1], 31_012));
    let (to_a, from_b) = mpsc::channel();
    let (to_b, from_a) = mpsc::channel();
    let sends_a = Arc::new(AtomicUsize::new(0));
    let sends_b = Arc::new(AtomicUsize::new(0));

    (
        SwitchableSocket {
            local_addr: addr_a,
            peer_addr: addr_b,
            sender: to_b,
            receiver: Mutex::new(from_b),
            sends: Arc::clone(&sends_a),
        },
        SwitchableSocket {
            local_addr: addr_b,
            peer_addr: addr_a,
            sender: to_a,
            receiver: Mutex::new(from_a),
            sends: Arc::clone(&sends_b),
        },
        sends_a,
        sends_b,
    )
}

fn measure<T>(operation: impl FnOnce() -> T) -> (T, Stats) {
    let region = Region::new(GLOBAL);
    let result = operation();
    let stats = region.change();
    (result, stats)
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

/// Asserts that a fixture's injected protocol clock was read (#676).
#[track_caller]
fn assert_injected_clock_read(label: &str, clock_reads: usize) {
    assert!(
        clock_reads > 0,
        "{label} did not read the injected protocol clock; \
         the fixture lost its frozen-clock injection (#676)"
    );
}

/// A protocol clock the fixture can advance, plus a read counter.
///
/// [`frozen_protocol_config`] deliberately keeps periodic traffic out of the
/// measured regions (#666). That leaves the periodic path itself without an
/// allocation contract (#674). This clock is the opposite tool: it starts
/// frozen and is advanced past the quality-report and keepalive intervals on
/// demand, so the fixture can measure exactly one report exchange. The counter
/// is the same injection witness as [`assert_injected_clock_read`] (#676).
struct AdvancedClock {
    base: web_time::Instant,
    offset_micros: Arc<AtomicU64>,
    reads: Arc<AtomicUsize>,
}

impl AdvancedClock {
    fn new() -> Self {
        Self {
            base: web_time::Instant::now(),
            offset_micros: Arc::new(AtomicU64::new(0)),
            reads: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn protocol_config(&self) -> ProtocolConfig {
        let base = self.base;
        let offset = Arc::clone(&self.offset_micros);
        let reads = Arc::clone(&self.reads);
        ProtocolConfig {
            clock: Some(Arc::new(move || {
                reads.fetch_add(1, Ordering::Relaxed);
                let elapsed = Duration::from_micros(offset.load(Ordering::Relaxed));
                base + elapsed
            })),
            ..ProtocolConfig::default()
        }
    }

    /// Moves the injected clock forward by `delta`.
    fn advance(&self, delta: Duration) {
        let micros = u64::try_from(delta.as_micros()).expect("clock advance fits u64 microseconds");
        self.offset_micros.fetch_add(micros, Ordering::Relaxed);
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::Relaxed)
    }
}

/// Suppresses keepalives so the only periodic traffic is the quality report.
///
/// Without this the send-count witness cannot tell a processed quality report
/// from a keepalive (and its response), so the fixture could pass while the
/// report path was broken.
fn quality_report_only_sync_config() -> SyncConfig {
    SyncConfig {
        keepalive_interval: Duration::MAX,
        ..SyncConfig::default()
    }
}

/// Builds a two-player networked pair whose protocol clocks are advanced on demand.
///
/// Each session gets its **own** clock so the fixture can make only the peer
/// due for a quality report. With a shared clock both sessions become due at the
/// same instant, and the receiving session's measured poll would emit its own
/// report, which would satisfy a plain send-count witness even if the reply path
/// were broken.
fn advanced_clock_session_pair() -> (
    P2PSession<AllocationConfig>,
    P2PSession<AllocationConfig>,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
    AdvancedClock,
    AdvancedClock,
) {
    let (socket_a, socket_b, sends_a, sends_b) = switchable_socket_pair();
    let addr_a = socket_a.local_addr;
    let addr_b = socket_b.local_addr;
    let clock_a = AdvancedClock::new();
    let clock_b = AdvancedClock::new();

    let builder_a = SessionBuilder::new()
        .with_num_players(2)
        .expect("configure quality-report allocation player count")
        .with_protocol_config(clock_a.protocol_config())
        .with_sync_config(quality_report_only_sync_config())
        .with_desync_detection_mode(DesyncDetection::Off)
        .add_local_player(0)
        .expect("add local player 0 to the quality-report fixture")
        .add_remote_player(1, addr_b)
        .expect("add remote player 1 to the quality-report fixture");
    let builder_b = SessionBuilder::new()
        .with_num_players(2)
        .expect("configure quality-report allocation player count")
        .with_protocol_config(clock_b.protocol_config())
        .with_sync_config(quality_report_only_sync_config())
        .with_desync_detection_mode(DesyncDetection::Off)
        .add_remote_player(0, addr_a)
        .expect("add remote player 0 to the quality-report fixture")
        .add_local_player(1)
        .expect("add local player 1 to the quality-report fixture");

    let mut session_a: P2PSession<AllocationConfig> = builder_a
        .start_p2p_session(socket_a)
        .expect("construct quality-report session A");
    let mut session_b: P2PSession<AllocationConfig> = builder_b
        .start_p2p_session(socket_b)
        .expect("construct quality-report session B");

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

    for _ in 0..2 {
        session_a
            .add_local_input(PlayerHandle::new(0), 0)
            .expect("add quality-report warm-up input to A");
        session_b
            .add_local_input(PlayerHandle::new(1), 0)
            .expect("add quality-report warm-up input to B");
        fulfill_save_requests(
            session_a
                .advance_frame()
                .expect("advance the quality-report warm-up frame on A"),
        );
        fulfill_save_requests(
            session_b
                .advance_frame()
                .expect("advance the quality-report warm-up frame on B"),
        );
        for _ in 0..4 {
            session_a.poll_remote_clients();
            session_b.poll_remote_clients();
        }
    }
    assert_eq!(
        session_a
            .peer_metrics(PlayerHandle::new(1))
            .expect("read the fixture's A-side peer metrics")
            .pending_output_len,
        0,
        "warm-up input must be acknowledged before measuring periodic traffic"
    );

    (session_a, session_b, sends_a, sends_b, clock_a, clock_b)
}

/// Measures one periodic quality-report exchange on the receiving session.
///
/// `session_b` is polled outside the measured region so it emits its due
/// report; the returned stats cover only `session_a`'s poll that drains and
/// answers it. Two properties make `sends_delta` a report-specific witness:
/// keepalives are suppressed by [`quality_report_only_sync_config`], and the
/// sessions have independent clocks advanced only on `session_b`, so
/// `session_a` is never due to emit its own periodic message. Without a
/// processed report there is no reply, and a fixture that stopped crossing the
/// interval fails instead of measuring an empty region.
fn measure_one_quality_report_exchange(
    session_a: &mut P2PSession<AllocationConfig>,
    session_b: &mut P2PSession<AllocationConfig>,
    sends_a: &Arc<AtomicUsize>,
) -> (Stats, usize) {
    let sends_before = sends_a.load(Ordering::Relaxed);
    session_b.poll_remote_clients();
    let ((), stats) = measure(|| session_a.poll_remote_clients());
    let sends_delta = sends_a.load(Ordering::Relaxed).saturating_sub(sends_before);
    (stats, sends_delta)
}

#[test]
fn periodic_quality_report_allocations_are_bounded_and_do_not_accumulate() {
    // #666 froze the protocol clock in the per-frame fixtures so wall-clock
    // gated traffic cannot land inside a measured region. That removed the
    // periodic path from the allocation contract entirely (#674): one processed
    // quality report was observed to add ~960 bytes for N=2. This fixture puts
    // the periodic path back under contract without touching the per-frame
    // fixtures, which keep their frozen clock.
    let (mut session_a, mut session_b, sends_a, sends_b, clock_a, clock_b) =
        advanced_clock_session_pair();

    // Only the peer's clock moves, so only the peer becomes due to send. A
    // shared clock would make the receiving session due too, and its own report
    // would satisfy the send-count witness without the reply path working.
    //
    // Discard one exchange: the first report can allocate one-time scratch, the
    // same #527 first-use shape every other fixture in this file warms away.
    clock_b.advance(Duration::from_millis(500));
    let (warm_up, warm_up_sends) =
        measure_one_quality_report_exchange(&mut session_a, &mut session_b, &sends_a);
    assert!(
        warm_up_sends > 0,
        "the warm-up poll processed no quality report, so the fixture never \
         crossed the report interval: {warm_up:?}"
    );

    // Two measured exchanges must have the same shape. A growing journal or a
    // per-report scratch vector would make the second exchange strictly larger.
    let mut measured = Vec::new();
    for cycle in 0..2 {
        clock_b.advance(Duration::from_millis(500));
        let (stats, sends) =
            measure_one_quality_report_exchange(&mut session_a, &mut session_b, &sends_a);
        assert!(
            sends > 0,
            "cycle {cycle} processed no quality report: {stats:?}"
        );
        measured.push((cycle, stats));
    }

    let (_, first) = measured[0];
    for (cycle, stats) in &measured {
        assert!(
            stats.allocations <= first.allocations,
            "cycle {cycle} allocated more operations than the first measured \
             exchange ({stats:?} vs {first:?}), which means per-report scratch \
             accumulates"
        );
        assert!(
            allocated_and_grown_bytes(*stats) <= allocated_and_grown_bytes(first),
            "cycle {cycle} allocated more bytes than the first measured exchange \
             ({stats:?} vs {first:?}), which means per-report scratch accumulates"
        );
    }

    // One processed quality report is exactly one 960-byte allocation on the
    // current tree for N=2, which is the shape #674 recorded. The operation
    // bound is exact and the byte bound leaves one 64-byte step of headroom.
    for (cycle, stats) in &measured {
        assert_allocation_ceiling(&format!("cycle {cycle} quality report"), *stats, 1, 1_024);
    }

    // Cost must not grow with the number of processed reports. Queue three due
    // reports into one receiving poll and require the same bound: a regression
    // that allocates once per report would exceed it, and a regression that
    // accumulates per-report scratch would exceed it on the bytes.
    let peer_sends_before = sends_b.load(Ordering::Relaxed);
    for _ in 0..3 {
        clock_b.advance(Duration::from_millis(500));
        session_b.poll_remote_clients();
    }
    let queued = sends_b
        .load(Ordering::Relaxed)
        .saturating_sub(peer_sends_before);
    assert!(
        queued >= 3,
        "only {queued} of the three due reports were queued, so the batch \
         would measure fewer reports than intended"
    );
    let (batched, batched_sends) =
        measure_one_quality_report_exchange(&mut session_a, &mut session_b, &sends_a);
    assert!(
        batched_sends >= queued,
        "the batched poll answered {batched_sends} of {queued} queued quality reports, \
         so it did not process the intended batch: {batched:?}"
    );
    assert_allocation_ceiling("three queued quality reports", batched, 1, 1_024);

    assert_injected_clock_read("quality-report sender", clock_b.reads());
    assert_injected_clock_read("quality-report receiver", clock_a.reads());
}
