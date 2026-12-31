//! Integration tests for hot join (Feature 6), reserved-slot model.
//!
//! These tests cover the end-to-end host-mediated, 2-peer hot-join flow:
//! - A host runs solo with a reserved (frozen/disconnected) slot.
//! - A joiner synchronizes, requests a state snapshot, loads it, and resumes
//!   contributing real inputs for the reserved slot from an activation frame.
//! - Both peers then advance in lockstep with no desync.
//!
//! N-peer (3+ machine) hot-join is also supported; its build-time
//! requirement mirrors are pinned at the bottom of this file, and the full
//! N-peer mesh end-to-end suite lives in-crate
//! (`sessions::p2p_session::tests::npeer_mesh`, which drives 3- and 4-peer
//! meshes over a deterministic in-memory bus).
//!
//! All tests use `ChannelSocket` + `TestClock` for fully deterministic behavior.
#![cfg(feature = "hot-join")]
// In tests: tests intentionally use unwrap/expect for clarity.
#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::ip_constant
)]

use std::collections::BTreeMap;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

use crate::common::stubs::{GameStub, StateStub, StubConfig, StubInput};
use crate::common::{
    drain_sync_events, poll_with_advance, synchronize_sessions_deterministic, RoutingBus,
    SyncConfig, TestClock, POLL_INTERVAL_DETERMINISTIC,
};
use fortress_rollback::{
    telemetry::{CollectingObserver, ViolationKind, ViolationSeverity},
    DesyncDetection, DisconnectBehavior, FortressError, FortressEvent, FortressRequest, Frame,
    InputStatus, InputVec, Message, NonBlockingSocket, P2PSession, PlayerHandle, PlayerType,
    ProtocolConfig, SessionBuilder, SessionState,
};
use web_time::Duration;

/// Local mirror of the crate-private `DEFAULT_HOT_JOIN_SERVE_TIMEOUT_POLLS`
/// constant in `src/sessions/p2p_session.rs`. The Phase-4 serve-timeout tests
/// size their poll budgets as multiples of this; if the production default
/// changes, update this to match (the tests assert behavior, not the exact
/// value, so a small drift only over-/under-drives the loop).
const HOT_JOIN_SERVE_TIMEOUT_POLLS_TEST: usize = 600;

/// Helper: creates a `ProtocolConfig` with the given test clock.
fn protocol_config(clock: &TestClock) -> ProtocolConfig {
    ProtocolConfig {
        clock: Some(clock.as_protocol_clock()),
        ..ProtocolConfig::default()
    }
}

/// The tag of the message's body: the first byte after the eight-byte header.
///
/// `Message`'s fields are `pub(crate)`, so a test cannot match on the body directly.
fn body_tag(msg: &Message) -> u8 {
    fortress_rollback::codec::encode(msg).expect("a message must encode")[8]
}

/// Returns `true` if `msg` is a hot-join `StateSnapshot` message.
fn is_state_snapshot(msg: &Message) -> bool {
    body_tag(msg) == 11
}

/// Returns `true` if `msg` is a hot-join `StateSnapshotAck` message.
fn is_state_snapshot_ack(msg: &Message) -> bool {
    body_tag(msg) == 12
}

/// A deterministic [`NonBlockingSocket`] wrapper that COUNTS the hot-join
/// `StateSnapshot` and `StateSnapshotAck` messages its owner *sends* (delegating
/// the actual transport to the inner [`ChannelSocket`]) and, optionally, drops
/// every outgoing `StateSnapshot` so a join never completes.
///
/// Used to pin the "exactly one send per poll" fixes: by snapshotting the
/// counters around each `poll_remote_clients` call a test can assert that a host
/// sends at most one snapshot per poll, and a joiner at most one ack per poll,
/// even when duplicate snapshots are arriving.
struct CountingSocket {
    inner: crate::common::ChannelSocket,
    /// Count of `StateSnapshot` messages this socket has sent.
    snapshots_sent: Arc<AtomicUsize>,
    /// Count of `StateSnapshotAck` messages this socket has sent.
    acks_sent: Arc<AtomicUsize>,
    /// When `true`, every outgoing `StateSnapshot` is silently dropped (the
    /// counter still increments, recording the *attempt*). Lets a host-side test
    /// keep a serve from ever completing while still counting per-poll sends.
    drop_outgoing_snapshots: bool,
    /// When `true`, every outgoing `StateSnapshotAck` is silently dropped (the
    /// counter still increments). Lets a joiner-side test keep the host's serve
    /// open (no ack ever lands) so the joiner keeps receiving duplicate snapshots
    /// and re-acking, while the per-poll ack count is still measured.
    drop_outgoing_acks: bool,
}

impl NonBlockingSocket<std::net::SocketAddr> for CountingSocket {
    fn send_to(&mut self, msg: &Message, addr: &std::net::SocketAddr) {
        if is_state_snapshot(msg) {
            self.snapshots_sent.fetch_add(1, Ordering::Relaxed);
            if self.drop_outgoing_snapshots {
                return;
            }
        } else if is_state_snapshot_ack(msg) {
            self.acks_sent.fetch_add(1, Ordering::Relaxed);
            if self.drop_outgoing_acks {
                return;
            }
        }
        self.inner.send_to(msg, addr);
    }

    fn receive_all_messages(&mut self) -> Vec<(std::net::SocketAddr, Message)> {
        self.inner.receive_all_messages()
    }
}

/// A deterministic [`NonBlockingSocket`] wrapper that DROPS the first
/// `drops_remaining` `StateSnapshot` messages it would otherwise deliver, then
/// behaves exactly like the inner [`ChannelSocket`].
///
/// Used to pin MAJOR-1: if the host's first snapshot is lost, the host's
/// reliable retransmit must still let the join complete. All other traffic
/// (sync, input, quality, acks) passes through untouched, and message ordering
/// is otherwise preserved.
struct DropSnapshotSocket {
    inner: crate::common::ChannelSocket,
    drops_remaining: usize,
    /// Shared counter of snapshots actually dropped, so the test can confirm the
    /// drop fired (non-vacuity) and a retransmit was genuinely required.
    dropped: Arc<AtomicUsize>,
}

impl NonBlockingSocket<std::net::SocketAddr> for DropSnapshotSocket {
    fn send_to(&mut self, msg: &Message, addr: &std::net::SocketAddr) {
        self.inner.send_to(msg, addr);
    }

    fn receive_all_messages(&mut self) -> Vec<(std::net::SocketAddr, Message)> {
        let mut out = Vec::new();
        for (from, msg) in self.inner.receive_all_messages() {
            if self.drops_remaining > 0 && is_state_snapshot(&msg) {
                // Deterministically drop this snapshot delivery (simulated loss).
                self.drops_remaining -= 1;
                self.dropped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            out.push((from, msg));
        }
        out
    }
}

/// A deterministic [`NonBlockingSocket`] wrapper that drops EVERY incoming
/// `StateSnapshot` while a shared `dropping` flag is set, and passes everything
/// else (sync, input, quality reports, keepalives, acks) through untouched.
///
/// The flag is externally toggleable so a test can drop snapshots for a window
/// (forcing the host's Phase-4 serve timeout) and then re-enable delivery to
/// verify an in-session retry completes. Used to pin FIX 2 (Phase-4 timeout) and
/// FIX 3 (no disconnect spam + in-session retry).
struct GatedDropSnapshotSocket {
    inner: crate::common::ChannelSocket,
    /// While `true`, all `StateSnapshot` deliveries are dropped.
    dropping: Arc<AtomicBool>,
    /// Count of snapshots actually dropped (non-vacuity).
    dropped: Arc<AtomicUsize>,
}

impl NonBlockingSocket<std::net::SocketAddr> for GatedDropSnapshotSocket {
    fn send_to(&mut self, msg: &Message, addr: &std::net::SocketAddr) {
        self.inner.send_to(msg, addr);
    }

    fn receive_all_messages(&mut self) -> Vec<(std::net::SocketAddr, Message)> {
        let mut out = Vec::new();
        for (from, msg) in self.inner.receive_all_messages() {
            if self.dropping.load(Ordering::Relaxed) && is_state_snapshot(&msg) {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            out.push((from, msg));
        }
        out
    }
}

/// A deterministic [`NonBlockingSocket`] wrapper for a joiner. While
/// `dropping_acks` is set it drops every OUTGOING `StateSnapshotAck`; while
/// `silent` is set it drops everything it sends. Receiving is untouched, so the
/// joiner applies the snapshot and runs while its host never learns it did.
struct GatedJoinerSocket {
    inner: crate::common::ChannelSocket,
    /// While `true`, every outgoing `StateSnapshotAck` is dropped.
    dropping_acks: Arc<AtomicBool>,
    /// While `true`, every outgoing message is dropped.
    silent: Arc<AtomicBool>,
    /// Count of acks dropped (non-vacuity).
    dropped_acks: Arc<AtomicUsize>,
}

impl NonBlockingSocket<std::net::SocketAddr> for GatedJoinerSocket {
    fn send_to(&mut self, msg: &Message, addr: &std::net::SocketAddr) {
        let ack = is_state_snapshot_ack(msg);
        if ack
            && (self.silent.load(Ordering::Relaxed) || self.dropping_acks.load(Ordering::Relaxed))
        {
            self.dropped_acks.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if self.silent.load(Ordering::Relaxed) {
            return;
        }
        self.inner.send_to(msg, addr);
    }

    fn receive_all_messages(&mut self) -> Vec<(std::net::SocketAddr, Message)> {
        self.inner.receive_all_messages()
    }
}

/// Advances a running session by one frame with the given local input, routing
/// the resulting requests through the game stub. Records the game state after
/// **every** `AdvanceFrame` (including rollback re-simulations within a single
/// call), keyed by the simulated frame. Because a confirmed frame's *last*
/// re-simulation uses the corrected (rolled-back) inputs, the final recorded
/// value for any confirmed frame is its confirmed state — making cross-peer
/// equality at confirmed frames a sound no-desync check.
fn advance_and_record(
    session: &mut P2PSession<StubConfig>,
    stub: &mut GameStub,
    handle: PlayerHandle,
    value: u32,
    states: &mut BTreeMap<i32, StateStub>,
) -> Result<(), FortressError> {
    session.add_local_input(handle, StubInput { inp: value })?;
    let requests = session.advance_frame()?;
    stub.handle_requests_recording(requests, states);
    Ok(())
}

/// Advances a running session by one frame with the given local input.
fn advance_session(
    session: &mut P2PSession<StubConfig>,
    stub: &mut GameStub,
    handle: PlayerHandle,
    value: u32,
) -> Result<(), FortressError> {
    session.add_local_input(handle, StubInput { inp: value })?;
    let requests = session.advance_frame()?;
    stub.handle_requests(requests);
    Ok(())
}

/// Drains all currently buffered events from a session.
fn drain_events(sess: &mut P2PSession<StubConfig>) -> Vec<FortressEvent<StubConfig>> {
    sess.events().collect()
}

/// Drives a 2-peer join to completion and asserts `hot_join_metrics()` captures
/// the joiner's latency on the injectable clock: `None` for the host, present
/// but incomplete while `HotJoining`, then completed with a positive
/// poll/millisecond latency once the joiner reaches `Running`.
#[test]
fn hot_join_metrics_records_joiner_latency() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    // A host never hot-joins, so it has no hot-join metrics.
    assert_eq!(host.hot_join_metrics(), None);

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;
    assert_eq!(joiner.current_state(), SessionState::HotJoining);

    // While HotJoining the metrics exist but the join is not yet complete.
    let before = joiner
        .hot_join_metrics()
        .expect("a joiner has hot-join metrics");
    assert!(!before.completed, "join not complete yet: {before:?}");
    assert_eq!(before.millis_to_running, 0);

    let mut host_stub = GameStub::new();
    for _ in 0..200 {
        host.poll_remote_clients();
        if host.current_state() == SessionState::Running {
            // The host is paused (returns `NotSynchronized`) while serving the
            // joiner's snapshot; tolerate that, but surface any other error.
            match advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 7) {
                Ok(()) | Err(FortressError::NotSynchronized) => {},
                Err(e) => return Err(e),
            }
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if joiner.current_state() == SessionState::Running {
            break;
        }
    }
    assert_eq!(
        joiner.current_state(),
        SessionState::Running,
        "joiner should complete the join within the poll budget"
    );

    let after = joiner
        .hot_join_metrics()
        .expect("a joiner has hot-join metrics");
    assert!(
        after.completed,
        "join should be marked completed: {after:?}"
    );
    // A 2-peer join spans multiple polls (sync handshake, then snapshot serve
    // and ack on later polls), and the clock advances each poll — so the latency
    // is a positive multiple of the poll step. Asserting `polls > 1` makes that
    // precondition explicit rather than relying on `millis > 0` directly (which
    // the type documents can be 0 for a hypothetical <=1-poll join).
    assert!(
        after.polls_to_running > 1,
        "a 2-peer join should span multiple HotJoining polls: {after:?}"
    );
    assert!(
        after.millis_to_running > 0,
        "the clock advanced across those polls, so latency is positive: {after:?}"
    );

    // The completed metric is stable — later polls/reads do not move it.
    joiner.poll_remote_clients();
    clock.advance(POLL_INTERVAL_DETERMINISTIC);
    assert_eq!(
        joiner.hot_join_metrics().expect("metrics"),
        after,
        "a completed hot-join metric must not change on later polls"
    );

    Ok(())
}

// ============================================================================
// Checkpoint A: host with a reserved slot runs solo
// ============================================================================

/// A host built with one local player and one reserved player reaches
/// `Running` immediately and advances solo for several frames, with the
/// reserved slot reporting `Disconnected`/frozen-default input.
#[test]
fn add_reserved_player_without_join_keeps_running() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, _joiner_socket, _host_addr, joiner_addr) =
        crate::common::create_channel_pair();

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    // The host reaches Running immediately: the reserved endpoint does not gate
    // synchronization (it is skipped by check_initial_sync).
    host.poll_remote_clients();
    assert_eq!(
        host.current_state(),
        SessionState::Running,
        "host with a reserved slot should reach Running solo"
    );
    let _ = drain_events(&mut host);

    let mut stub = GameStub::new();
    let mut observed_reserved: Vec<(u32, InputStatus)> = Vec::new();

    // Advance solo for several frames, feeding only the local player's input.
    for i in 0..8_u32 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        host.add_local_input(PlayerHandle::new(0), StubInput { inp: i })?;
        let requests = host.advance_frame()?;
        for request in &*requests {
            if let FortressRequest::AdvanceFrame { inputs } = request {
                let inputs: &InputVec<StubInput> = inputs;
                if let Some(&(input, status)) = inputs.get(1) {
                    observed_reserved.push((input.inp, status));
                }
            }
        }
        stub.handle_requests(requests);
    }

    assert!(
        host.current_frame().as_i32() >= 5,
        "host should advance solo past several frames; got {}",
        host.current_frame()
    );
    // The reserved slot must be frozen at the default input (0) and eventually
    // report Disconnected, exactly like a Feature-5 dropped slot.
    assert!(
        !observed_reserved.is_empty(),
        "expected to observe the reserved slot in AdvanceFrame inputs"
    );
    for (value, _status) in &observed_reserved {
        assert_eq!(
            *value, 0,
            "reserved slot must report the frozen default input (0); got {observed_reserved:?}"
        );
    }
    assert!(
        observed_reserved
            .iter()
            .any(|(_, status)| *status == InputStatus::Disconnected),
        "reserved slot must eventually report Disconnected; got {observed_reserved:?}"
    );

    Ok(())
}

// ============================================================================
// hot_join_joiner_advance_before_snapshot_errs
// ============================================================================

/// A joiner in `HotJoining` returns `Err(NotSynchronized)` from `advance_frame`
/// until it has applied the snapshot.
#[test]
fn hot_join_joiner_advance_before_snapshot_errs() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    assert_eq!(joiner.current_state(), SessionState::HotJoining);

    // Before any sync/snapshot, advancing the joiner errors.
    joiner.add_local_input(PlayerHandle::new(1), StubInput { inp: 1 })?;
    assert!(
        matches!(joiner.advance_frame(), Err(FortressError::NotSynchronized)),
        "joiner must return NotSynchronized before applying a snapshot"
    );

    // Get the host running and producing saved states (so a snapshot can be served).
    let mut host_stub = GameStub::new();
    let mut became_running = false;
    for _ in 0..200 {
        host.poll_remote_clients();
        if host.current_state() == SessionState::Running {
            let _ = advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 7);
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);

        // While still HotJoining, the joiner must keep returning NotSynchronized.
        if joiner.current_state() == SessionState::HotJoining {
            joiner.add_local_input(PlayerHandle::new(1), StubInput { inp: 1 })?;
            assert!(
                matches!(joiner.advance_frame(), Err(FortressError::NotSynchronized)),
                "joiner must return NotSynchronized while still HotJoining"
            );
        } else {
            became_running = true;
            break;
        }
    }

    assert!(
        became_running,
        "joiner should eventually transition to Running after applying a snapshot"
    );

    Ok(())
}

/// A joiner applies the snapshot with input delay 0, as the builder requires.
/// A delay raised while it is still `HotJoining` used to be accepted, and the
/// join then broke: the 2-peer joiner's first advance after the load failed,
/// and an N-peer joiner failed its apply after the commit (#963, #965). The
/// setter now rejects it until the joiner runs; delay 0 stays a no-op, and
/// once the joiner runs an increase is accepted again.
#[test]
fn hot_join_joiner_rejects_a_raised_input_delay_until_it_runs() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;
    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;
    assert_eq!(joiner.current_state(), SessionState::HotJoining);

    assert!(
        matches!(
            joiner.set_input_delay(2),
            Err(FortressError::InvalidRequestStructured {
                kind: fortress_rollback::InvalidRequestKind::NotSupported { .. }
            })
        ),
        "a raised input delay must be rejected while the joiner is HotJoining"
    );
    joiner.set_input_delay(0)?;

    let mut host_stub = GameStub::new();
    let mut joiner_stub = GameStub::new();
    let mut joiner_frames = 0;
    for _ in 0..400 {
        host.poll_remote_clients();
        if host.current_state() == SessionState::Running {
            advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 7)?;
        }
        joiner.poll_remote_clients();
        if joiner.current_state() == SessionState::Running {
            if joiner_frames == 0 {
                // Running, before the first input: an increase takes the
                // ordinary gap-fill path again.
                joiner.set_input_delay(2)?;
            }
            advance_session(&mut joiner, &mut joiner_stub, PlayerHandle::new(1), 3)?;
            joiner_frames += 1;
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if joiner_frames >= 20 {
            break;
        }
    }
    assert!(
        joiner_frames >= 20,
        "the join must complete and the joiner keep advancing (state {:?})",
        joiner.current_state()
    );
    Ok(())
}

// ============================================================================
// MINOR-3: lockstep (max_prediction == 0) hot-join is rejected at build time
// ============================================================================

/// A hot-join host or joiner configured with `max_prediction == 0` (lockstep)
/// must be rejected at build time: in lockstep the host never saves a loadable state and so
/// can never serve a snapshot, which would hang a joiner forever. Both
/// `start_p2p_session` (host serving) and `start_hot_join_session` (joiner) must
/// return an error.
#[test]
fn lockstep_hot_join_is_rejected_at_build_time() {
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    // Host serving hot-joins in lockstep must be rejected.
    let host_result = SessionBuilder::<StubConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_max_prediction_window(0)
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))
        .unwrap()
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)
        .unwrap()
        .start_p2p_session(host_socket);
    assert!(
        matches!(
            host_result,
            Err(FortressError::InvalidRequestStructured { .. })
        ),
        "lockstep hot-join host must be rejected at build time"
    );

    // Joiner in lockstep must be rejected.
    let joiner_result = SessionBuilder::<StubConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_max_prediction_window(0)
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))
        .unwrap()
        .add_player(PlayerType::Local, PlayerHandle::new(1))
        .unwrap()
        .start_hot_join_session(joiner_socket, host_addr);
    assert!(
        matches!(
            joiner_result,
            Err(FortressError::InvalidRequestStructured { .. })
        ),
        "lockstep hot-join joiner must be rejected at build time"
    );

    // A non-hot-join lockstep session must STILL be allowed (the guard is scoped
    // strictly to hot-join hosts/joiners).
    let (plain_socket, _s2, _a1, plain_remote) = crate::common::create_channel_pair();
    let plain = SessionBuilder::<StubConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_max_prediction_window(0)
        .add_player(PlayerType::Local, PlayerHandle::new(0))
        .unwrap()
        .add_player(PlayerType::Remote(plain_remote), PlayerHandle::new(1))
        .unwrap()
        .start_p2p_session(plain_socket);
    // Assert the concrete expected outcome, not merely `is_ok()`: the session
    // must build AND start in `Synchronizing` (it has an unsynchronized remote
    // peer and no reserved slots, so it cannot be `Running` yet). This pins the
    // exact post-build state rather than accepting any `Ok` value.
    let plain = plain.expect("a normal (non-hot-join) lockstep session must still build");
    assert_eq!(
        plain.current_state(),
        SessionState::Synchronizing,
        "a normal (non-hot-join) lockstep session with a remote peer must start Synchronizing"
    );
}

// ============================================================================
// Negative: a join request for a non-reserved handle is ignored
// ============================================================================

/// A joiner that requests a handle the host did not reserve is ignored: the
/// host never serves a snapshot and the joiner stays in `HotJoining`.
#[test]
fn hot_join_non_reserved_handle_is_ignored() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    // Host reserves handle 1, and uses handle 0 as local. The joiner below will
    // (incorrectly) ask to fill handle 0 — a non-reserved (local) handle.
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    // Joiner declares its local handle as 0 (the host's local slot, NOT reserved).
    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    let mut host_stub = GameStub::new();
    for _ in 0..60 {
        host.poll_remote_clients();
        if host.current_state() == SessionState::Running {
            let _ = advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 3);
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // The host must never have emitted PeerJoined for the bogus request, and the
    // joiner must still be HotJoining (no snapshot served for handle 0).
    let host_events = drain_events(&mut host);
    assert!(
        !host_events
            .iter()
            .any(|e| matches!(e, FortressEvent::PeerJoined { .. })),
        "host must not emit PeerJoined for a non-reserved handle; got {host_events:?}"
    );
    assert_eq!(
        joiner.current_state(),
        SessionState::HotJoining,
        "joiner requesting a non-reserved handle must stay HotJoining"
    );

    Ok(())
}

// ============================================================================
// Headline: host runs solo, then accepts a join without desync
// ============================================================================

/// The headline end-to-end test: a host runs solo with a reserved slot, a peer
/// hot-joins, loads the snapshot, and both advance in lockstep with no desync.
#[test]
fn host_with_reserved_slot_runs_solo_then_accepts_join_without_desync() -> Result<(), FortressError>
{
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    // Host: player 0 local, player 1 reserved for the joiner; serve hot-joins.
    // Desync detection interval is set LOW so the built-in checksum-comparison
    // `DesyncDetected` path actually runs across the post-join range (makes the
    // desync gate non-vacuous), in addition to the independent byte-equal check.
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    host.poll_remote_clients();
    assert_eq!(host.current_state(), SessionState::Running);
    let _ = drain_events(&mut host);

    let mut host_stub = GameStub::new();
    // Per-frame state recorded on each side; compared at overlapping frames.
    let mut host_states: BTreeMap<i32, StateStub> = BTreeMap::new();
    let mut joiner_states: BTreeMap<i32, StateStub> = BTreeMap::new();

    // Advance ~5 frames solo, feeding deterministic host inputs.
    for i in 0..5_u32 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        advance_and_record(
            &mut host,
            &mut host_stub,
            PlayerHandle::new(0),
            10 + i,
            &mut host_states,
        )?;
    }
    assert!(host.current_frame().as_i32() >= 5);

    // Build the joiner: player 1 local (the reserved slot), host as remote.
    // Same low desync interval so the joiner side also runs the checksum gate.
    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;
    assert_eq!(joiner.current_state(), SessionState::HotJoining);

    let mut joiner_stub = GameStub::new();
    let mut host_peer_joined = false;
    // MAJOR-3 closure assertion: the host must never emit `Disconnected` during
    // a normal join (the pause makes joiner-endpoint pending_output overflow
    // structurally impossible). Tracked across the whole join below.
    let mut host_disconnected = false;

    // Drive both sessions' poll+advance loop until the joiner loads the snapshot.
    let mut snapshot_frame: Option<Frame> = None;
    for _ in 0..200 {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            if matches!(e, FortressEvent::PeerJoined { .. }) {
                host_peer_joined = true;
            }
            if matches!(e, FortressEvent::Disconnected { .. }) {
                host_disconnected = true;
            }
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        // Host keeps advancing solo while waiting for the join to complete.
        if host.current_state() == SessionState::Running {
            let v = 100 + (host.current_frame().as_i32() as u32 % 7);
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                v,
                &mut host_states,
            )?;
        }

        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);

        if joiner.current_state() == SessionState::Running {
            // The first advance_frame must return exactly the LoadGameState.
            let requests = joiner.advance_frame()?;
            let mut load_count = 0;
            let mut other_count = 0;
            let mut loaded_frame = None;
            for request in &*requests {
                match request {
                    FortressRequest::LoadGameState { frame, .. } => {
                        load_count += 1;
                        loaded_frame = Some(*frame);
                    },
                    _ => other_count += 1,
                }
            }
            assert_eq!(
                load_count, 1,
                "joiner's first advance_frame must return exactly one LoadGameState"
            );
            assert_eq!(
                other_count, 0,
                "joiner's first advance_frame must return ONLY the LoadGameState"
            );
            joiner_stub.handle_requests(requests);
            snapshot_frame = loaded_frame;
            joiner_states.insert(joiner_stub.gs.frame, joiner_stub.gs);
            break;
        }
    }

    let snapshot_frame = snapshot_frame.expect("joiner must load a snapshot");

    // The joiner's loaded state must equal the host's recorded state at the
    // snapshot frame (byte-equal: same StateStub).
    let host_state_at_snapshot = host_states
        .get(&snapshot_frame.as_i32())
        .copied()
        .expect("host recorded a state at the snapshot frame");
    assert_eq!(
        joiner_stub.gs.frame,
        snapshot_frame.as_i32(),
        "joiner must be positioned at the snapshot frame after load"
    );
    assert_eq!(
        joiner_stub.gs, host_state_at_snapshot,
        "joiner's loaded state must byte-equal the host's state at the snapshot frame"
    );

    // Now advance BOTH ~20 more frames with deterministic local inputs on each
    // side; route packets; advance the clock.
    for i in 0..20_u32 {
        for _ in 0..3 {
            host.poll_remote_clients();
            for e in drain_events(&mut host) {
                if matches!(e, FortressEvent::PeerJoined { .. }) {
                    host_peer_joined = true;
                }
                if matches!(e, FortressEvent::Disconnected { .. }) {
                    host_disconnected = true;
                }
            }
            joiner.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }

        if host.current_state() == SessionState::Running {
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                1000 + i,
                &mut host_states,
            )?;
        }
        if joiner.current_state() == SessionState::Running {
            // NOTE: StateStub folds inputs by parity (even sum -> +2, odd -> -1),
            // so the joiner's frame-F input must differ in parity from the frozen
            // value the bug would fold instead. This reserved slot was NEVER
            // occupied, so its frozen value is the default `StubInput { inp: 0 }`
            // (parity EVEN). We therefore feed the joiner ALWAYS-ODD inputs
            // (`2001 + 2*i`): if the activation-frame fix regresses and the host
            // folds the stale even default instead of the joiner's real odd
            // input, StateStub's parity flips and the state diverges — keeping
            // this test non-vacuous w.r.t. the reactivation activation-frame fix.
            advance_and_record(
                &mut joiner,
                &mut joiner_stub,
                PlayerHandle::new(1),
                2001 + 2 * i,
                &mut joiner_states,
            )?;
        }
    }

    // Drain remaining packets AND keep advancing both sides so each side both
    // exchanges checksums and then runs the checksum comparison (which only
    // happens inside `advance_frame`). This both converges the confirmed frame
    // and makes the desync gate non-vacuous (`last_verified_frame` advances).
    for i in 0..40_u32 {
        for _ in 0..3 {
            host.poll_remote_clients();
            for e in drain_events(&mut host) {
                if matches!(e, FortressEvent::PeerJoined { .. }) {
                    host_peer_joined = true;
                }
                if matches!(e, FortressEvent::Disconnected { .. }) {
                    host_disconnected = true;
                }
            }
            joiner.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }
        if host.current_state() == SessionState::Running {
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                3000 + i,
                &mut host_states,
            )?;
        }
        if joiner.current_state() == SessionState::Running {
            // Keep the joiner's entire input stream ALWAYS-ODD (see NOTE above):
            // whichever frame turns out to be the activation frame, the joiner's
            // real input there is odd and the frozen even default would flip
            // StateStub's parity if the fix regressed.
            advance_and_record(
                &mut joiner,
                &mut joiner_stub,
                PlayerHandle::new(1),
                4001 + 2 * i,
                &mut joiner_states,
            )?;
        }
    }
    // A final pure-poll drain so any last in-flight inputs/checksums land.
    for _ in 0..30 {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            if matches!(e, FortressEvent::PeerJoined { .. }) {
                host_peer_joined = true;
            }
            if matches!(e, FortressEvent::Disconnected { .. }) {
                host_disconnected = true;
            }
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // MAJOR-3: the host must not have emitted a Disconnected event at any point
    // during the normal join. The pause prevents the joiner-endpoint
    // pending_output from growing while the joiner withholds acks, so the
    // pending-output-overflow disconnect is structurally impossible.
    let final_host_events = drain_events(&mut host);
    if final_host_events
        .iter()
        .any(|e| matches!(e, FortressEvent::Disconnected { .. }))
    {
        host_disconnected = true;
    }
    assert!(
        !host_disconnected,
        "host must NOT emit Disconnected during a normal join (MAJOR-3); got {final_host_events:?}"
    );

    // No DesyncDetected event may have fired on either side.
    let host_events = final_host_events;
    let joiner_events = drain_events(&mut joiner);
    assert!(
        !host_events
            .iter()
            .any(|e| matches!(e, FortressEvent::DesyncDetected { .. })),
        "host must not detect a desync; got {host_events:?}"
    );
    assert!(
        !joiner_events
            .iter()
            .any(|e| matches!(e, FortressEvent::DesyncDetected { .. })),
        "joiner must not detect a desync; got {joiner_events:?}"
    );

    // NON-VACUOUS desync gate (N1): with interval 2, the built-in checksum
    // comparison must have actually RUN and verified matching checksums on BOTH
    // sides past the snapshot frame. If verification never happened, the
    // "no DesyncDetected" assertions above would be vacuously true; these checks
    // prove the checksum path executed and agreed across the post-join range.
    let host_verified = host
        .last_verified_frame()
        .expect("host must have verified at least one checksum frame post-join");
    let joiner_verified = joiner
        .last_verified_frame()
        .expect("joiner must have verified at least one checksum frame post-join");
    assert!(
        host_verified.as_i32() > snapshot_frame.as_i32(),
        "host must verify checksums past the snapshot frame (non-vacuous desync gate); \
         verified={host_verified:?}, snapshot={snapshot_frame:?}"
    );
    assert!(
        joiner_verified.as_i32() > snapshot_frame.as_i32(),
        "joiner must verify checksums past the snapshot frame (non-vacuous desync gate); \
         verified={joiner_verified:?}, snapshot={snapshot_frame:?}"
    );

    // The host must have emitted PeerJoined for the reserved handle at some point.
    assert!(
        host_peer_joined,
        "host must emit PeerJoined after the joiner completes the handshake"
    );

    // Both must have advanced past the snapshot frame.
    assert!(
        host.current_frame().as_i32() > snapshot_frame.as_i32(),
        "host should have advanced past the snapshot frame"
    );
    assert!(
        joiner.current_frame().as_i32() > snapshot_frame.as_i32(),
        "joiner should have advanced past the snapshot frame"
    );

    // CORRECTNESS GATE (no-desync proof): for every CONFIRMED frame at or after
    // the snapshot frame that both sides recorded, the byte-level StateStub must
    // be identical. A confirmed frame's last simulation used the real (rolled-
    // back-and-corrected) inputs from both peers, so equality here proves the
    // rollback machinery reconciled both peers into a single shared simulation.
    // Frames above min_confirmed may still hold predicted state on one side and
    // are deliberately excluded.
    let min_confirmed = std::cmp::min(
        host.confirmed_frame().as_i32(),
        joiner.confirmed_frame().as_i32(),
    );
    assert!(
        min_confirmed > snapshot_frame.as_i32(),
        "both peers should have confirmed frames past the snapshot frame; \
         min_confirmed={min_confirmed}, snapshot={snapshot_frame:?}"
    );
    let mut compared = 0;
    for (frame, host_state) in &host_states {
        if *frame < snapshot_frame.as_i32() || *frame > min_confirmed {
            continue;
        }
        if let Some(joiner_state) = joiner_states.get(frame) {
            assert_eq!(
                host_state, joiner_state,
                "host and joiner game state must byte-equal at confirmed frame {frame}"
            );
            compared += 1;
        }
    }
    assert!(
        compared >= 5,
        "expected at least 5 overlapping confirmed frames to compare; got {compared}"
    );

    Ok(())
}

// ============================================================================
// MAJOR-1: loss tolerance — a dropped first snapshot still completes the join
// ============================================================================

/// The host's first `StateSnapshot` delivery to the joiner is DROPPED, yet the
/// join still completes (the host's reliable retransmit re-sends the cached
/// snapshot), the joiner loads it, and post-join states match with no desync.
/// This pins MAJOR-1 (a lost serve must not wedge the joiner forever).
#[test]
fn hot_join_completes_when_first_snapshot_is_dropped() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    // Wrap the joiner's socket so the FIRST snapshot it would receive is dropped.
    let dropped = Arc::new(AtomicUsize::new(0));
    let joiner_socket = DropSnapshotSocket {
        inner: joiner_socket,
        drops_remaining: 1,
        dropped: Arc::clone(&dropped),
    };

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    host.poll_remote_clients();
    assert_eq!(host.current_state(), SessionState::Running);
    let _ = drain_events(&mut host);

    let mut host_stub = GameStub::new();
    let mut host_states: BTreeMap<i32, StateStub> = BTreeMap::new();
    let mut joiner_states: BTreeMap<i32, StateStub> = BTreeMap::new();

    // Host advances a few frames solo so a snapshot can be served.
    for i in 0..5_u32 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        advance_and_record(
            &mut host,
            &mut host_stub,
            PlayerHandle::new(0),
            10 + i,
            &mut host_states,
        )?;
    }

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    let mut joiner_stub = GameStub::new();
    let mut snapshot_frame: Option<Frame> = None;
    let mut snapshots_seen = 0_u32;

    // Drive until the joiner loads the snapshot. It must take MORE than one
    // snapshot send (the first was dropped), proving the retransmit fired.
    for _ in 0..400 {
        host.poll_remote_clients();
        let _ = drain_events(&mut host);
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if host.current_state() == SessionState::Running {
            let v = 100 + (host.current_frame().as_i32() as u32 % 7);
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                v,
                &mut host_states,
            )?;
        }

        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);

        if joiner.current_state() == SessionState::Running {
            let requests = joiner.advance_frame()?;
            for request in &*requests {
                if let FortressRequest::LoadGameState { frame, .. } = request {
                    snapshot_frame = Some(*frame);
                    snapshots_seen += 1;
                }
            }
            joiner_stub.handle_requests(requests);
            joiner_states.insert(joiner_stub.gs.frame, joiner_stub.gs);
            break;
        }
    }

    let snapshot_frame = snapshot_frame.expect("join must complete despite the dropped snapshot");
    assert_eq!(
        snapshots_seen, 1,
        "exactly one LoadGameState should be issued"
    );
    // Non-vacuity: the first snapshot was genuinely dropped, so the join could
    // only have completed via the host's reliable retransmit (this is the MAJOR-1
    // fix; without it the joiner would be wedged in HotJoining forever).
    assert_eq!(
        dropped.load(Ordering::Relaxed),
        1,
        "exactly one snapshot must have been dropped (otherwise the test is vacuous)"
    );

    // The loaded state must byte-equal the host's state at the snapshot frame.
    let host_state_at_snapshot = host_states
        .get(&snapshot_frame.as_i32())
        .copied()
        .expect("host recorded a state at the snapshot frame");
    assert_eq!(
        joiner_stub.gs, host_state_at_snapshot,
        "joiner's loaded state must byte-equal the host's state at the snapshot frame"
    );

    // Advance both and confirm no desync post-join.
    for i in 0..20_u32 {
        for _ in 0..3 {
            host.poll_remote_clients();
            let _ = drain_events(&mut host);
            joiner.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }
        if host.current_state() == SessionState::Running {
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                1000 + i,
                &mut host_states,
            )?;
        }
        if joiner.current_state() == SessionState::Running {
            advance_and_record(
                &mut joiner,
                &mut joiner_stub,
                PlayerHandle::new(1),
                2000 + i,
                &mut joiner_states,
            )?;
        }
    }
    for _ in 0..120 {
        host.poll_remote_clients();
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    let host_events = drain_events(&mut host);
    let joiner_events = drain_events(&mut joiner);
    assert!(
        !host_events
            .iter()
            .any(|e| matches!(e, FortressEvent::DesyncDetected { .. })),
        "host must not detect a desync after a lossy join; got {host_events:?}"
    );
    assert!(
        !joiner_events
            .iter()
            .any(|e| matches!(e, FortressEvent::DesyncDetected { .. })),
        "joiner must not detect a desync after a lossy join; got {joiner_events:?}"
    );

    let min_confirmed = std::cmp::min(
        host.confirmed_frame().as_i32(),
        joiner.confirmed_frame().as_i32(),
    );
    assert!(
        min_confirmed > snapshot_frame.as_i32(),
        "both peers should confirm past the snapshot frame; min_confirmed={min_confirmed}, snapshot={snapshot_frame:?}"
    );
    let mut compared = 0;
    for (frame, host_state) in &host_states {
        if *frame < snapshot_frame.as_i32() || *frame > min_confirmed {
            continue;
        }
        if let Some(joiner_state) = joiner_states.get(frame) {
            assert_eq!(
                host_state, joiner_state,
                "host and joiner state must byte-equal at confirmed frame {frame} after a lossy join"
            );
            compared += 1;
        }
    }
    assert!(
        compared >= 3,
        "expected at least 3 overlapping confirmed frames; got {compared}"
    );

    Ok(())
}

// ============================================================================
// #1194: checksum reports must not postpone a lost SyncRequest's retry
// ============================================================================

/// Returns `true` if `msg` is a `SyncRequest`.
fn is_sync_request(msg: &Message) -> bool {
    body_tag(msg) == 0
}

/// Drops the first outgoing `SyncRequest` and counts all of them.
struct DropFirstSyncRequestSocket {
    inner: crate::common::ChannelSocket,
    sync_requests: Arc<AtomicUsize>,
}

impl NonBlockingSocket<std::net::SocketAddr> for DropFirstSyncRequestSocket {
    fn send_to(&mut self, msg: &Message, addr: &std::net::SocketAddr) {
        if is_sync_request(msg) && self.sync_requests.fetch_add(1, Ordering::Relaxed) == 0 {
            return;
        }
        self.inner.send_to(msg, addr);
    }

    fn receive_all_messages(&mut self) -> Vec<(std::net::SocketAddr, Message)> {
        self.inner.receive_all_messages()
    }
}

/// A host already runs, and reports checksums, while the endpoint of a reserved slot still
/// synchronizes. With a report every frame, a lost first `SyncRequest` used to stay lost, and
/// nobody could ever join that slot.
#[test]
fn a_lost_first_sync_request_is_retried_at_any_checksum_interval() -> Result<(), FortressError> {
    for mode in [
        DesyncDetection::Off,
        DesyncDetection::On { interval: 60 },
        DesyncDetection::On { interval: 1 },
    ] {
        let clock = TestClock::new();
        let (host_socket, joiner_socket, host_addr, joiner_addr) =
            crate::common::create_channel_pair();
        let sync_requests = Arc::new(AtomicUsize::new(0));
        let mut host = SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .with_num_players(2)?
            .with_hot_join(true)
            .with_desync_detection_mode(mode)
            .add_player(PlayerType::Local, PlayerHandle::new(0))?
            .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
            .start_p2p_session(DropFirstSyncRequestSocket {
                inner: host_socket,
                sync_requests: Arc::clone(&sync_requests),
            })?;
        let mut joiner = SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .with_num_players(2)?
            .with_desync_detection_mode(mode)
            .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
            .add_player(PlayerType::Local, PlayerHandle::new(1))?
            .start_hot_join_session(joiner_socket, host_addr)?;

        let mut host_stub = GameStub::new();
        let mut joined = false;
        // About three seconds, many times the 200 ms retry interval.
        for frame in 0..200_u32 {
            host.poll_remote_clients();
            joiner.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
            try_advance(&mut host, &mut host_stub, PlayerHandle::new(0), frame)?;
            if joiner.current_state() == SessionState::Running {
                joined = true;
                break;
            }
        }
        assert!(
            joined,
            "{mode:?}: the joiner must get in after the host's first SyncRequest is lost; the host sent {} in all",
            sync_requests.load(Ordering::Relaxed)
        );
        // Without this, a socket that recognizes no `SyncRequest`, and so drops none, would pass.
        assert!(
            sync_requests.load(Ordering::Relaxed) > 1,
            "{mode:?}: the host's first SyncRequest must be lost and sent again"
        );
    }
    Ok(())
}

/// Who asks for the slot after a joiner went silent in the middle of its handshake.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NextJoiner {
    /// A new process, after the disconnect timeout.
    FreshLater,
    /// A new process, at once.
    FreshAtOnce,
    /// The same process, which only stalled for longer than the disconnect timeout.
    Stalled,
}

/// #1219: a joiner that goes silent in the middle of the handshake must not close the slot. The
/// host's endpoint stayed locked to that joiner's connection ID, and refused every other one.
#[test]
fn a_joiner_that_goes_silent_mid_handshake_leaves_the_slot_joinable() -> Result<(), FortressError> {
    let roundtrips = fortress_rollback::SyncConfig::default().num_sync_packets;
    for next in [
        NextJoiner::FreshLater,
        NextJoiner::FreshAtOnce,
        NextJoiner::Stalled,
    ] {
        for completed in 0..roundtrips {
            check_join_after_a_silent_joiner(next, completed)?;
        }
    }
    Ok(())
}

/// The first joiner goes silent once the host has counted `completed` of its replies.
#[track_caller]
fn check_join_after_a_silent_joiner(next: NextJoiner, completed: u32) -> Result<(), FortressError> {
    let clock = TestClock::new();
    let bus = RoutingBus::new();
    let host_addr: std::net::SocketAddr = ([127, 0, 0, 1], 12191).into();
    let joiner_addr: std::net::SocketAddr = ([127, 0, 0, 1], 12192).into();
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(bus.socket(host_addr))?;
    let new_joiner = || {
        SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .with_num_players(2)?
            .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
            .add_player(PlayerType::Local, PlayerHandle::new(1))?
            .start_hot_join_session(bus.socket(joiner_addr), host_addr)
    };
    let mut host_stub = GameStub::new();
    let mut frame = 0;

    let mut joiner = new_joiner()?;
    let mut counted = 0;
    for _ in 0..200 {
        if counted == completed {
            break;
        }
        joiner.poll_remote_clients();
        host.poll_remote_clients();
        for event in drain_events(&mut host) {
            if let FortressEvent::Synchronizing { count, .. } = event {
                counted = count;
            }
        }
        try_advance(&mut host, &mut host_stub, PlayerHandle::new(0), frame)?;
        frame += 1;
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }
    assert_eq!(counted, completed, "the joiner must stop mid-handshake");

    let silence = match next {
        NextJoiner::FreshAtOnce => Duration::ZERO,
        // The default disconnect timeout is 2 s.
        NextJoiner::FreshLater | NextJoiner::Stalled => Duration::from_secs(3),
    };
    let silent_from = clock.now();
    while clock.now() - silent_from < silence {
        host.poll_remote_clients();
        for event in drain_events(&mut host) {
            assert!(
                matches!(event, FortressEvent::Synchronizing { .. }),
                "{next:?} after {completed} roundtrips: unexpected {event:?}"
            );
        }
        try_advance(&mut host, &mut host_stub, PlayerHandle::new(0), frame)?;
        frame += 1;
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }
    if next != NextJoiner::Stalled {
        // A new process does not receive the packets sent to the old one.
        let _ = bus.socket(joiner_addr).receive_all_messages();
        joiner = new_joiner()?;
    }

    let retry_from = clock.now();
    while clock.now() - retry_from < Duration::from_secs(6) {
        host.poll_remote_clients();
        joiner.poll_remote_clients();
        let joined = drain_events(&mut host)
            .iter()
            .any(|event| matches!(event, FortressEvent::PeerJoined { .. }));
        if joined {
            return Ok(());
        }
        try_advance(&mut host, &mut host_stub, PlayerHandle::new(0), frame)?;
        frame += 1;
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }
    panic!(
        "{next:?} after {completed} roundtrips: must join, but the joiner is {:?}",
        joiner.current_state()
    );
}

// ============================================================================
// Oversized snapshot: a rejected capture must not wedge the host
// ============================================================================

/// A host whose configured `hot_join_max_snapshot_wire_bytes` is smaller than
/// its own encoded state rejects every capture before allocating the serialized
/// snapshot buffer. The rejection is reported as a violation, no `StateSnapshot`
/// reaches the wire, the joiner never leaves `HotJoining` while the cap rejects
/// every serve, and the host keeps advancing solo instead of pausing for a
/// serve that never opens.
#[test]
fn hot_join_oversized_snapshot_capture_failure_keeps_host_running() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    let snapshots_sent = Arc::new(AtomicUsize::new(0));
    let host_socket = CountingSocket {
        inner: host_socket,
        snapshots_sent: Arc::clone(&snapshots_sent),
        acks_sent: Arc::new(AtomicUsize::new(0)),
        drop_outgoing_snapshots: false,
        drop_outgoing_acks: false,
    };

    // A one-byte cap cannot fit even the empty snapshot skeleton, so every
    // capture fails the wire-size validation.
    let observer = Arc::new(CollectingObserver::new());
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_hot_join_max_snapshot_wire_bytes(1)?
        .with_violation_observer(observer.clone())
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    host.poll_remote_clients();
    assert_eq!(host.current_state(), SessionState::Running);

    let mut host_stub = GameStub::new();
    let mut host_states: BTreeMap<i32, StateStub> = BTreeMap::new();
    for i in 0..5_u32 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        advance_and_record(
            &mut host,
            &mut host_stub,
            PlayerHandle::new(0),
            10 + i,
            &mut host_states,
        )?;
    }

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    let start_frame = host.current_frame().as_i32();
    let mut capture_failure_seen = false;
    // Bounded polling: the first rejected capture lands within a handful of
    // polls. The remaining iterations prove the host keeps advancing at its
    // normal pace for the whole window rather than pausing for a serve.
    for _ in 0..120 {
        host.poll_remote_clients();
        let _ = drain_events(&mut host);
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if host.current_state() == SessionState::Running {
            let value = 100 + (host.current_frame().as_i32() as u32 % 7);
            // The host pauses only while a serve is open; a rejected capture
            // never opens one, so every advance must succeed.
            advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), value)?;
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if !capture_failure_seen
            && observer.violations().iter().any(|violation| {
                violation
                    .message
                    .starts_with("Failed to capture hot-join snapshot")
            })
        {
            capture_failure_seen = true;
            // Checked at the moment the rejection is observed, before the
            // joiner's own bounded attempt can time out and retry.
            assert_eq!(
                joiner.current_state(),
                SessionState::HotJoining,
                "a rejected capture must not complete or tear down the join attempt"
            );
        }
    }

    assert_eq!(
        host.current_state(),
        SessionState::Running,
        "a rejected snapshot capture must not disable the host"
    );
    assert!(
        capture_failure_seen,
        "the host must observe at least one rejected capture"
    );
    assert_eq!(
        snapshots_sent.load(Ordering::Relaxed),
        0,
        "no snapshot may reach the wire when its capture was rejected"
    );

    let violations = observer.violations();
    let capture_failures: Vec<_> = violations
        .iter()
        .filter(|violation| {
            violation
                .message
                .starts_with("Failed to capture hot-join snapshot")
        })
        .collect();
    assert!(
        !capture_failures.is_empty(),
        "the host must report the capture failure; got {violations:?}"
    );
    for violation in &capture_failures {
        assert_eq!(violation.kind, ViolationKind::InternalError);
        assert_eq!(violation.severity, ViolationSeverity::Error);
    }

    // The host stayed live through every rejected capture: it advanced once per
    // poll instead of pausing for a serve that never opened. A paused host would
    // return an empty request batch and leave `current_frame` unchanged.
    assert!(
        host.current_frame().as_i32() >= start_frame + 100,
        "the host must keep advancing solo while every capture is rejected; \
         start={start_frame}, now={}",
        host.current_frame()
    );

    Ok(())
}

// ============================================================================
// MAJOR-2: an abandoned join must not kill the host
// ============================================================================

/// A joiner sends a `JoinRequest` (after syncing) and then goes SILENT (the test
/// stops polling/routing it). The host must (a) never fall back to
/// `Synchronizing`, (b) resume advancing solo after the serve times out, and (c)
/// keep the slot frozen/`Disconnected`. Pins MAJOR-2.
#[test]
fn hot_join_abandoned_join_does_not_kill_host() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    host.poll_remote_clients();
    assert_eq!(host.current_state(), SessionState::Running);
    let _ = drain_events(&mut host);

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    let mut host_stub = GameStub::new();

    // Phase A: drive both until the host has begun serving (emits JoinRequested),
    // i.e. the joiner synced and requested. The moment the host serves, we BREAK
    // *before polling the joiner again* — so the joiner never receives/processes
    // the snapshot and never acks. This models a joiner that sends a JoinRequest
    // and then goes silent mid-handshake (the worst case for the host).
    let mut serve_started = false;
    for _ in 0..200 {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            if matches!(e, FortressEvent::JoinRequested { .. }) {
                serve_started = true;
            }
        }
        if serve_started {
            // Do NOT poll the joiner again: it abandons the join here.
            break;
        }
        if host.current_state() == SessionState::Running {
            let _ = advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 7);
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }
    assert!(
        serve_started,
        "host should have started serving (emitted JoinRequested) before the joiner abandons"
    );
    // Sanity: the host is actively serving (paused) and the slot is still reserved.
    assert_eq!(
        host.current_state(),
        SessionState::Running,
        "host should still be Running (paused) right after starting the serve"
    );

    // The host is now PAUSED (serving). Record the frame it paused at.
    let paused_frame = host.current_frame().as_i32();

    // Phase B: the joiner is SILENT. Drive the host alone for MORE than the
    // serve timeout (600 polls). The host must keep running and eventually
    // resume advancing once the serve aborts.
    let mut became_synchronizing = false;
    for _ in 0..900 {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            // A Disconnected event would mean the host halted the slot/session.
            if matches!(e, FortressEvent::Disconnected { .. }) {
                became_synchronizing = true;
            }
        }
        if host.current_state() == SessionState::Synchronizing {
            became_synchronizing = true;
        }
        // The host keeps trying to advance; while paused this is Ok(empty), and
        // once the serve aborts it resumes advancing.
        if host.current_state() == SessionState::Running {
            let _ = advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 9);
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // (a) The host never fell back to Synchronizing (and emitted no Disconnected).
    assert!(
        !became_synchronizing,
        "host must NOT fall back to Synchronizing when a join is abandoned (MAJOR-2)"
    );
    assert_eq!(
        host.current_state(),
        SessionState::Running,
        "host must remain Running after an abandoned join"
    );

    // (b) The host resumed advancing solo after the serve timed out.
    assert!(
        host.current_frame().as_i32() > paused_frame,
        "host should resume advancing solo after the serve aborts; paused_frame={paused_frame}, now={}",
        host.current_frame()
    );

    // (c) The reserved slot is still frozen/Disconnected (frozen default input 0).
    let mut observed_reserved: Vec<(u32, InputStatus)> = Vec::new();
    for _ in 0..6 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        host.add_local_input(PlayerHandle::new(0), StubInput { inp: 5 })?;
        let requests = host.advance_frame()?;
        for request in &*requests {
            if let FortressRequest::AdvanceFrame { inputs } = request {
                let inputs: &InputVec<StubInput> = inputs;
                if let Some(&(input, status)) = inputs.get(1) {
                    observed_reserved.push((input.inp, status));
                }
            }
        }
        host_stub.handle_requests(requests);
    }
    assert!(
        !observed_reserved.is_empty(),
        "expected to observe the still-reserved slot in AdvanceFrame inputs"
    );
    for (value, _status) in &observed_reserved {
        assert_eq!(
            *value, 0,
            "abandoned reserved slot must still report the frozen default input (0); got {observed_reserved:?}"
        );
    }
    assert!(
        observed_reserved
            .iter()
            .any(|(_, status)| *status == InputStatus::Disconnected),
        "abandoned reserved slot must still report Disconnected; got {observed_reserved:?}"
    );

    Ok(())
}

// ============================================================================
// FIX 1: checksum schedule must align to the host's interval grid for a
// MISALIGNED activation frame (F % interval != 0)
// ============================================================================

/// Hot-join with a desync-detection interval that does NOT divide the activation
/// frame `F`. Checksum comparison is by exact frame-number match and the host
/// (running from frame 0) only sends/stores checksums at multiples of `interval`.
/// If the joiner anchored its checksum schedule at `F` (the old code), its grid
/// would be `F+interval, F+2*interval, …` — offset from the host's grid by
/// `F % interval` and NEVER overlapping it, so neither side could ever compare a
/// checksum and `last_verified_frame()` would stay `None`. The fix re-roots the
/// joiner onto the host's global grid (first send at the first multiple of
/// `interval` that is >= F), so both sides verify matching checksums past `F`.
///
/// This test FAILS against the old `last_sent_checksum_frame = F` code (verified
/// by temporary revert) and PASSES with the grid-aligned fix.
#[test]
fn hot_join_misaligned_interval_still_verifies_checksums() -> Result<(), FortressError> {
    // Interval 3 is deliberately chosen NOT to divide the activation frame this
    // scenario produces (asserted non-vacuously below).
    const INTERVAL: u32 = 3;

    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_desync_detection_mode(DesyncDetection::On { interval: INTERVAL })
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    host.poll_remote_clients();
    assert_eq!(host.current_state(), SessionState::Running);
    let _ = drain_events(&mut host);

    let mut host_stub = GameStub::new();
    let mut host_states: BTreeMap<i32, StateStub> = BTreeMap::new();
    let mut joiner_states: BTreeMap<i32, StateStub> = BTreeMap::new();

    // Advance solo a few frames so a snapshot can be served.
    for i in 0..5_u32 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        advance_and_record(
            &mut host,
            &mut host_stub,
            PlayerHandle::new(0),
            10 + i,
            &mut host_states,
        )?;
    }

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_desync_detection_mode(DesyncDetection::On { interval: INTERVAL })
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    let mut joiner_stub = GameStub::new();
    let mut snapshot_frame: Option<Frame> = None;

    // Drive until the joiner loads the snapshot.
    for _ in 0..200 {
        host.poll_remote_clients();
        let _ = drain_events(&mut host);
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if host.current_state() == SessionState::Running {
            let v = 100 + (host.current_frame().as_i32() as u32 % 7);
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                v,
                &mut host_states,
            )?;
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if joiner.current_state() == SessionState::Running {
            let requests = joiner.advance_frame()?;
            for request in &*requests {
                if let FortressRequest::LoadGameState { frame, .. } = request {
                    snapshot_frame = Some(*frame);
                }
            }
            joiner_stub.handle_requests(requests);
            joiner_states.insert(joiner_stub.gs.frame, joiner_stub.gs);
            break;
        }
    }

    let snapshot_frame = snapshot_frame.expect("joiner must load a snapshot");

    // NON-VACUITY for FIX 1: the activation frame must be MISALIGNED to the
    // interval grid. If it happened to align, this test would not exercise the
    // bug. (Deterministic under TestClock, so this is a stable invariant.)
    assert_ne!(
        snapshot_frame.as_i32() % INTERVAL as i32,
        0,
        "test setup must produce a MISALIGNED activation frame (F={snapshot_frame:?}, interval={INTERVAL}); \
         adjust the solo-advance count or interval if this fires"
    );

    // Advance BOTH well past several interval boundaries so checksums are sent,
    // exchanged, and compared on both sides.
    for i in 0..30_u32 {
        for _ in 0..3 {
            host.poll_remote_clients();
            let _ = drain_events(&mut host);
            joiner.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }
        if host.current_state() == SessionState::Running {
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                1000 + i,
                &mut host_states,
            )?;
        }
        if joiner.current_state() == SessionState::Running {
            advance_and_record(
                &mut joiner,
                &mut joiner_stub,
                PlayerHandle::new(1),
                2000 + i,
                &mut joiner_states,
            )?;
        }
    }
    // Pure-poll drain so the last in-flight checksums land and are compared.
    for _ in 0..60 {
        host.poll_remote_clients();
        let _ = drain_events(&mut host);
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // No desync may have been reported on either side.
    let host_events = drain_events(&mut host);
    let joiner_events = drain_events(&mut joiner);
    assert!(
        !host_events
            .iter()
            .any(|e| matches!(e, FortressEvent::DesyncDetected { .. })),
        "host must not detect a desync with a misaligned interval; got {host_events:?}"
    );
    assert!(
        !joiner_events
            .iter()
            .any(|e| matches!(e, FortressEvent::DesyncDetected { .. })),
        "joiner must not detect a desync with a misaligned interval; got {joiner_events:?}"
    );

    // THE FIX-1 ASSERTION: the checksum desync gate must have actually RUN and
    // matched on BOTH sides past the (misaligned) activation frame. On the old
    // `= F` code the two grids never share a frame, so `last_verified_frame()`
    // stays `None` here and this fails. With the grid-aligned fix both advance.
    let host_verified = host.last_verified_frame().expect(
        "host must verify a checksum frame post-join with a MISALIGNED interval (FIX 1); \
         this is None on the old `last_sent_checksum_frame = F` code",
    );
    let joiner_verified = joiner.last_verified_frame().expect(
        "joiner must verify a checksum frame post-join with a MISALIGNED interval (FIX 1); \
         this is None on the old `last_sent_checksum_frame = F` code",
    );
    assert!(
        host_verified.as_i32() > snapshot_frame.as_i32(),
        "host must verify past the activation frame; verified={host_verified:?}, F={snapshot_frame:?}"
    );
    assert!(
        joiner_verified.as_i32() > snapshot_frame.as_i32(),
        "joiner must verify past the activation frame; verified={joiner_verified:?}, F={snapshot_frame:?}"
    );
    // The verified frames must lie on the host's global interval grid.
    assert_eq!(
        host_verified.as_i32() % INTERVAL as i32,
        0,
        "verified frame must be on the interval grid; got {host_verified:?}"
    );
    assert_eq!(
        joiner_verified.as_i32() % INTERVAL as i32,
        0,
        "verified frame must be on the interval grid; got {joiner_verified:?}"
    );

    // Byte-level no-desync gate at confirmed frames >= F (same as the headline).
    let min_confirmed = std::cmp::min(
        host.confirmed_frame().as_i32(),
        joiner.confirmed_frame().as_i32(),
    );
    let mut compared = 0;
    for (frame, host_state) in &host_states {
        if *frame < snapshot_frame.as_i32() || *frame > min_confirmed {
            continue;
        }
        if let Some(joiner_state) = joiner_states.get(frame) {
            assert_eq!(
                host_state, joiner_state,
                "host and joiner state must byte-equal at confirmed frame {frame}"
            );
            compared += 1;
        }
    }
    assert!(
        compared >= 3,
        "expected at least 3 overlapping confirmed frames to compare; got {compared}"
    );

    Ok(())
}

// ============================================================================
// FIX 2: the Phase-4 serve timeout (HOT_JOIN_SERVE_TIMEOUT_POLLS) is exercised
// when the joiner keeps its endpoint alive but never acks the snapshot
// ============================================================================

/// A joiner that KEEPS its endpoint alive (keeps polling, so keepalives/quality
/// flow and the endpoint never disconnect-times-out) but NEVER receives a
/// snapshot (the socket drops every `StateSnapshot` forever) drives the host into
/// its Phase-4 serve timeout. The host must: hit the timeout (drop the slot from
/// `joining` but KEEP it reserved), never fall back to `Synchronizing`, never
/// emit a user-facing `Disconnected`, and resume advancing solo. This pins the
/// Phase-4 backstop, which the existing abandoned-join test cannot reach (there
/// the endpoint disconnect-timeout preempts it).
#[test]
fn hot_join_phase4_serve_timeout_keeps_slot_reserved() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    // Drop EVERY snapshot delivered to the joiner, forever.
    let dropping = Arc::new(AtomicBool::new(true));
    let dropped = Arc::new(AtomicUsize::new(0));
    let joiner_socket = GatedDropSnapshotSocket {
        inner: joiner_socket,
        dropping: Arc::clone(&dropping),
        dropped: Arc::clone(&dropped),
    };

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;
    host.poll_remote_clients();
    assert_eq!(host.current_state(), SessionState::Running);
    let _ = drain_events(&mut host);

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    let mut host_stub = GameStub::new();
    let mut serve_started = false;
    let mut bad_state = false;
    let mut host_disconnect = false;
    let mut peer_joined = false;
    let mut join_requested = 0_usize;
    let mut paused_frame: Option<i32> = None;

    // Drive ~3 full timeout windows of polls (well past 600). The joiner keeps
    // polling — so its endpoint stays alive — but never gets a snapshot, so it
    // never acks. Expect the host to re-serve/timeout in a loop while staying
    // healthy and slowly advancing solo.
    for _ in 0..(HOT_JOIN_SERVE_TIMEOUT_POLLS_TEST * 3) {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            match e {
                FortressEvent::JoinRequested { .. } => {
                    join_requested += 1;
                    serve_started = true;
                    if paused_frame.is_none() {
                        paused_frame = Some(host.current_frame().as_i32());
                    }
                },
                FortressEvent::PeerJoined { .. } => peer_joined = true,
                FortressEvent::Disconnected { .. } => host_disconnect = true,
                _ => {},
            }
        }
        if host.current_state() == SessionState::Synchronizing {
            bad_state = true;
        }
        if host.current_state() == SessionState::Running {
            let _ = advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 7);
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // The host served at least once and the snapshots were genuinely dropped.
    assert!(
        serve_started,
        "host should have started serving at least once"
    );
    assert!(
        dropped.load(Ordering::Relaxed) > 0,
        "snapshots must have been dropped (non-vacuous)"
    );
    // The Phase-4 timeout MUST have fired: the only way the host re-serves (a
    // second JoinRequested) is after a prior serve aborts at the timeout, and the
    // only way the host advances past where it first paused is unpausing via that
    // timeout (the join never completed — peer_joined is false).
    assert!(
        join_requested >= 2,
        "host must re-serve after a Phase-4 timeout (>=2 JoinRequested); got {join_requested}"
    );
    assert!(
        !peer_joined,
        "join must NOT have completed (snapshots dropped)"
    );

    // (a) Never fell back to Synchronizing and never emitted user-facing Disconnected.
    assert!(
        !bad_state,
        "host must NOT fall back to Synchronizing (FIX 2)"
    );
    assert!(
        !host_disconnect,
        "host must NOT emit a user-facing Disconnected on a Phase-4 timeout (FIX 2)"
    );
    assert_eq!(
        host.current_state(),
        SessionState::Running,
        "host must remain Running through repeated Phase-4 timeouts"
    );

    // (b) The host resumed advancing solo past where it first paused to serve.
    let paused_frame = paused_frame.expect("host must have paused to serve");
    assert!(
        host.current_frame().as_i32() > paused_frame,
        "host must resume advancing solo after the serve times out; paused={paused_frame}, now={}",
        host.current_frame()
    );

    // (c) The slot stays reserved/frozen: it still reports the frozen default
    // input (0) and Disconnected, exactly like a never-filled reserved slot.
    //
    // The joiner is now left SILENT (we stop polling it) so the host's current
    // open serve (if any) times out one final time and the host then advances
    // solo without re-serving. We drive enough polls to span a full timeout
    // window and collect the reserved slot's input whenever the host actually
    // advances (it returns an empty request set while paused mid-serve).
    let mut observed_reserved: Vec<(u32, InputStatus)> = Vec::new();
    for _ in 0..(HOT_JOIN_SERVE_TIMEOUT_POLLS_TEST + 50) {
        host.poll_remote_clients();
        let _ = drain_events(&mut host);
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if host.current_state() != SessionState::Running {
            continue;
        }
        host.add_local_input(PlayerHandle::new(0), StubInput { inp: 5 })?;
        let requests = host.advance_frame()?;
        for request in &*requests {
            if let FortressRequest::AdvanceFrame { inputs } = request {
                let inputs: &InputVec<StubInput> = inputs;
                if let Some(&(input, status)) = inputs.get(1) {
                    observed_reserved.push((input.inp, status));
                }
            }
        }
        host_stub.handle_requests(requests);
    }
    assert!(
        !observed_reserved.is_empty(),
        "expected to observe the still-reserved slot in AdvanceFrame inputs"
    );
    for (value, _status) in &observed_reserved {
        assert_eq!(
            *value, 0,
            "timed-out reserved slot must still report the frozen default input (0); got {observed_reserved:?}"
        );
    }
    assert!(
        observed_reserved
            .iter()
            .any(|(_, status)| *status == InputStatus::Disconnected),
        "timed-out reserved slot must still report Disconnected; got {observed_reserved:?}"
    );

    Ok(())
}

// ============================================================================
// #953 finding 1: a 2-peer serve whose joiner applied before the host heard
// ============================================================================

/// What one 2-peer lost-ack scenario observed.
struct SplitScenario {
    snapshot_frame: Frame,
    dropped_acks: usize,
    peer_joined: bool,
    host_paused_then_resumed_solo: bool,
    host_disconnects: usize,
    joiner_disconnects: usize,
    joiner_state: SessionState,
    /// The host reported disconnecting a joiner whose snapshot its serve
    /// never committed.
    host_failed_closed: bool,
    /// `JoinRequested` events the host raised, one per serve it opened.
    join_requests: usize,
    /// Common confirmed frames from `F` that both peers simulated.
    compared: usize,
    /// Common confirmed frames from `F` where the peers' states differ.
    diverged: Vec<i32>,
}

impl SplitScenario {
    fn torn_down(&self) -> bool {
        self.joiner_state != SessionState::Running
            || self.joiner_disconnects > 0
            || self.host_disconnects > 0
    }
}

/// Runs a 2-peer hot-join whose joiner plays a non-default input, so a host
/// that simulates the frozen default for the slot diverges from it.
///
/// - `serve_timeout_polls`: the host's serve timeout.
/// - `lossy_polls`: polls during which the joiner's acks (`silent == false`)
///   or all its traffic (`silent == true`) is lost. Silence starts when the
///   host opens the serve; ack loss starts at once.
/// - `after_polls`: polls with full delivery afterwards.
fn run_split_scenario(
    serve_timeout_polls: usize,
    silent: bool,
    lossy_polls: usize,
    after_polls: usize,
) -> Result<SplitScenario, FortressError> {
    const JOINER_INPUT: u32 = 3;
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    let dropping_acks = Arc::new(AtomicBool::new(!silent));
    let silence = Arc::new(AtomicBool::new(false));
    let dropped_acks = Arc::new(AtomicUsize::new(0));
    let joiner_socket = GatedJoinerSocket {
        inner: joiner_socket,
        dropping_acks: Arc::clone(&dropping_acks),
        silent: Arc::clone(&silence),
        dropped_acks: Arc::clone(&dropped_acks),
    };

    let observer = Arc::new(CollectingObserver::new());
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_hot_join_serve_timeout_polls(serve_timeout_polls)?
        .with_violation_observer(observer.clone())
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;
    host.poll_remote_clients();
    assert_eq!(host.current_state(), SessionState::Running);
    let _ = drain_events(&mut host);

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    let mut host_stub = GameStub::new();
    let mut joiner_stub = GameStub::new();
    let mut host_states: BTreeMap<i32, StateStub> = BTreeMap::new();
    let mut joiner_states: BTreeMap<i32, StateStub> = BTreeMap::new();
    let mut snapshot_frame: Option<Frame> = None;
    let mut joiner_loaded = false;
    let mut peer_joined = false;
    let mut host_disconnects = 0_usize;
    let mut joiner_disconnects = 0_usize;
    let mut join_requests = 0_usize;
    let mut paused_frame: Option<i32> = None;
    let mut resumed_solo = false;
    let mut lossy_left: Option<usize> = if silent { None } else { Some(lossy_polls) };

    for _ in 0..(lossy_polls + after_polls + 200) {
        match lossy_left {
            Some(0) => {
                dropping_acks.store(false, Ordering::Relaxed);
                silence.store(false, Ordering::Relaxed);
                lossy_left = None;
            },
            Some(left) => lossy_left = Some(left - 1),
            None => {},
        }
        host.poll_remote_clients();
        for event in drain_events(&mut host) {
            if matches!(event, FortressEvent::JoinRequested { .. }) {
                join_requests += 1;
            }
            match event {
                FortressEvent::JoinRequested { .. } if paused_frame.is_none() => {
                    paused_frame = Some(host.current_frame().as_i32());
                    if silent {
                        silence.store(true, Ordering::Relaxed);
                        lossy_left = Some(lossy_polls);
                    }
                },
                FortressEvent::PeerJoined { .. } => peer_joined = true,
                FortressEvent::Disconnected { .. } => host_disconnects += 1,
                _ => {},
            }
        }
        if host.current_state() == SessionState::Running {
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                7,
                &mut host_states,
            )?;
            if joiner_loaded
                && !peer_joined
                && paused_frame.is_some_and(|paused| host.current_frame().as_i32() > paused + 1)
            {
                resumed_solo = true;
            }
        }
        joiner.poll_remote_clients();
        for event in drain_events(&mut joiner) {
            if let FortressEvent::Disconnected { .. } = event {
                joiner_disconnects += 1;
            }
        }
        if joiner.current_state() == SessionState::Running {
            if joiner_loaded {
                advance_and_record(
                    &mut joiner,
                    &mut joiner_stub,
                    PlayerHandle::new(1),
                    JOINER_INPUT,
                    &mut joiner_states,
                )?;
            } else {
                let requests = joiner.advance_frame()?;
                for request in &*requests {
                    if let FortressRequest::LoadGameState { frame, .. } = request {
                        snapshot_frame = Some(*frame);
                    }
                }
                joiner_stub.handle_requests(requests);
                joiner_states.insert(joiner_stub.gs.frame, joiner_stub.gs);
                joiner_loaded = true;
            }
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    let snapshot_frame = snapshot_frame.expect("the joiner must load the snapshot");
    let min_confirmed = std::cmp::min(
        host.confirmed_frame().as_i32(),
        joiner.confirmed_frame().as_i32(),
    );
    let mut compared = 0_usize;
    let mut diverged: Vec<i32> = Vec::new();
    for (frame, host_state) in &host_states {
        if *frame < snapshot_frame.as_i32() || *frame > min_confirmed {
            continue;
        }
        if let Some(joiner_state) = joiner_states.get(frame) {
            compared += 1;
            if host_state != joiner_state {
                diverged.push(*frame);
            }
        }
    }
    Ok(SplitScenario {
        snapshot_frame,
        dropped_acks: dropped_acks.load(Ordering::Relaxed),
        peer_joined,
        host_paused_then_resumed_solo: resumed_solo,
        host_disconnects,
        joiner_disconnects,
        joiner_state: joiner.current_state(),
        host_failed_closed: observer.violations().iter().any(|violation| {
            violation
                .message
                .contains("that its serve never committed; disconnecting it")
        }),
        join_requests,
        compared,
        diverged,
    })
}

/// The 2-peer joiner applies the snapshot and runs before the host sees its
/// ack. With every ack lost through a full serve timeout, the host used to
/// abort and resume with the slot frozen while the joiner played on: the peers
/// stayed connected and diverged at every confirmed frame. The joiner's input
/// stream, which starts at `F` and crosses the same link, now commits the join.
#[test]
fn two_peer_lost_snapshot_acks_still_complete_the_join() -> Result<(), FortressError> {
    let run = run_split_scenario(
        HOT_JOIN_SERVE_TIMEOUT_POLLS_TEST,
        false,
        HOT_JOIN_SERVE_TIMEOUT_POLLS_TEST + 100,
        300,
    )?;
    assert!(
        run.dropped_acks > 0,
        "acks must have been dropped (non-vacuous)"
    );
    assert!(
        !run.host_failed_closed,
        "a committed join is never disconnected as abandoned"
    );
    assert!(
        run.peer_joined && !run.torn_down(),
        "the joiner's input must commit the join (peer_joined={}, host disconnects={}, \
         joiner disconnects={}, joiner={:?})",
        run.peer_joined,
        run.host_disconnects,
        run.joiner_disconnects,
        run.joiner_state,
    );
    assert!(
        run.compared >= 3 && run.diverged.is_empty(),
        "the peers must agree on the slot: diverged at {} of {} common confirmed frames \
         from F={:?} (first: {:?})",
        run.diverged.len(),
        run.compared,
        run.snapshot_frame,
        run.diverged.first(),
    );
    Ok(())
}

/// When ALL the joiner's traffic is lost through the serve timeout (but not
/// long enough to time the endpoint out), the host aborts after the joiner has
/// applied. Once delivery returns, the peers must not stay connected with the
/// slot live on one side and frozen on the other: the host disconnects the
/// joiner instead.
#[test]
fn two_peer_serve_abort_after_apply_fails_closed() -> Result<(), FortressError> {
    // A 20-poll serve timeout and 30 silent polls (1.5 s) stay inside the
    // 2-second disconnect timeout, so only the serve times out.
    let run = run_split_scenario(20, true, 30, 300)?;
    assert!(
        run.dropped_acks > 0,
        "acks must have been dropped (non-vacuous)"
    );
    assert!(
        !run.peer_joined && run.host_paused_then_resumed_solo,
        "the serve must time out and the host resume without the joiner \
         (peer_joined={}, resumed={})",
        run.peer_joined,
        run.host_paused_then_resumed_solo,
    );
    assert_eq!(
        run.join_requests, 1,
        "no second serve opened, so only the abandoned-joiner check can disconnect the joiner"
    );
    assert!(
        run.host_failed_closed,
        "the host itself disconnects the joiner once its input arrives, rather than \
         leaving the split to some later timeout (diverged at {} of {} frames)",
        run.diverged.len(),
        run.compared,
    );
    assert!(
        run.torn_down(),
        "the peers stayed connected with a split slot: diverged at {} of {} common \
         confirmed frames from F={:?} (first: {:?}); joiner={:?}, host disconnects={}, \
         joiner disconnects={}",
        run.diverged.len(),
        run.compared,
        run.snapshot_frame,
        run.diverged.first(),
        run.joiner_state,
        run.host_disconnects,
        run.joiner_disconnects,
    );
    Ok(())
}

/// Shares one joiner socket between successive joiner sessions, the way a
/// rebuilt session reuses its address.
struct SharedJoinerSocket(Arc<std::sync::Mutex<GatedJoinerSocket>>);

impl NonBlockingSocket<std::net::SocketAddr> for SharedJoinerSocket {
    fn send_to(&mut self, msg: &Message, addr: &std::net::SocketAddr) {
        self.0
            .lock()
            .expect("joiner socket lock")
            .send_to(msg, addr);
    }

    fn receive_all_messages(&mut self) -> Vec<(std::net::SocketAddr, Message)> {
        self.0
            .lock()
            .expect("joiner socket lock")
            .receive_all_messages()
    }
}

/// After the host fails closed on a split join, the reserved slot must stay
/// joinable: a joiner that reacts to its `Disconnected` by rebuilding a fresh
/// session at the same address joins the slot.
#[test]
fn two_peer_fail_closed_slot_rejoins_with_a_fresh_session() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();
    let silence = Arc::new(AtomicBool::new(false));
    let shared = Arc::new(std::sync::Mutex::new(GatedJoinerSocket {
        inner: joiner_socket,
        dropping_acks: Arc::new(AtomicBool::new(false)),
        silent: Arc::clone(&silence),
        dropped_acks: Arc::new(AtomicUsize::new(0)),
    }));
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_hot_join_serve_timeout_polls(20)?
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;
    host.poll_remote_clients();
    let _ = drain_events(&mut host);
    let new_joiner = || {
        SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .with_num_players(2)?
            .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
            .add_player(PlayerType::Local, PlayerHandle::new(1))?
            .start_hot_join_session(SharedJoinerSocket(Arc::clone(&shared)), host_addr)
    };
    let mut joiner = new_joiner()?;
    let mut host_stub = GameStub::new();
    let mut joiner_stub = GameStub::new();
    let mut silent_left: Option<usize> = None;
    let mut rebuilt = false;
    let mut rejoined = false;

    for _ in 0..3000 {
        match silent_left {
            Some(0) => {
                silence.store(false, Ordering::Relaxed);
                silent_left = None;
            },
            Some(left) => silent_left = Some(left - 1),
            None => {},
        }
        host.poll_remote_clients();
        for event in drain_events(&mut host) {
            match event {
                // The first joiner goes silent once its serve opens, so the
                // serve times out after it applies.
                FortressEvent::JoinRequested { .. } if !rebuilt && silent_left.is_none() => {
                    silence.store(true, Ordering::Relaxed);
                    silent_left = Some(30);
                },
                FortressEvent::PeerJoined { .. } if rebuilt => rejoined = true,
                _ => {},
            }
        }
        if host.current_state() == SessionState::Running {
            advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 7)?;
        }
        joiner.poll_remote_clients();
        let torn_down = drain_events(&mut joiner)
            .into_iter()
            .any(|event| matches!(event, FortressEvent::Disconnected { .. }));
        if joiner.current_state() == SessionState::Running {
            advance_session(&mut joiner, &mut joiner_stub, PlayerHandle::new(1), 3)?;
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if torn_down && !rebuilt {
            rebuilt = true;
            joiner = new_joiner()?;
            joiner_stub = GameStub::new();
        }
        if rejoined {
            break;
        }
    }
    assert!(
        rebuilt,
        "the first joiner must be torn down by the fail-close"
    );
    assert!(
        rejoined,
        "a fresh joiner session must join the fail-closed slot (joiner {:?})",
        joiner.current_state()
    );
    Ok(())
}

/// Returns `true` if `msg` is a hot-join `JoinRequest`.
fn is_join_request(msg: &Message) -> bool {
    body_tag(msg) == 10
}

/// A joiner socket that can hold everything it sends (`HOLD_ALL`), then
/// release only the held `JoinRequest`s (`RELEASE_REQUESTS`), then the rest
/// (`PASS`). It lets a late `JoinRequest` reach the host before the inputs
/// sent alongside it.
struct StagedJoinerSocket {
    inner: crate::common::ChannelSocket,
    mode: Arc<AtomicUsize>,
    held: Vec<(Message, std::net::SocketAddr)>,
    /// Set once the held traffic other than `JoinRequest`s goes out.
    released_rest: Arc<AtomicBool>,
}

const PASS: usize = 0;
const HOLD_ALL: usize = 1;
const RELEASE_REQUESTS: usize = 2;

impl NonBlockingSocket<std::net::SocketAddr> for StagedJoinerSocket {
    fn send_to(&mut self, msg: &Message, addr: &std::net::SocketAddr) {
        let mode = self.mode.load(Ordering::Relaxed);
        if mode == PASS && self.held.iter().any(|(held, _)| !is_join_request(held)) {
            self.released_rest.store(true, Ordering::Relaxed);
        }
        self.held.push((msg.clone(), *addr));
        let held = std::mem::take(&mut self.held);
        for (msg, addr) in held {
            if mode == PASS || (mode == RELEASE_REQUESTS && is_join_request(&msg)) {
                self.inner.send_to(&msg, &addr);
            } else {
                self.held.push((msg, addr));
            }
        }
    }

    fn receive_all_messages(&mut self) -> Vec<(std::net::SocketAddr, Message)> {
        self.inner.receive_all_messages()
    }
}

/// The joiner sends its last `JoinRequest` in the poll it applies. If that
/// request reaches the host only after the serve timed out, the host reopens
/// a serve for a joiner that already runs. The ack and input that follow
/// prove the split, so the host must fail closed as soon as they arrive
/// instead of pausing for another full serve timeout. A long disconnect
/// timeout keeps the endpoint's own silence timeout out of the picture.
#[test]
fn two_peer_late_join_request_after_apply_fails_closed_at_once() -> Result<(), FortressError> {
    const SERVE_TIMEOUT: usize = 20;
    let disconnect_timeout = std::time::Duration::from_secs(30);
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();
    let mode = Arc::new(AtomicUsize::new(PASS));
    let released_rest = Arc::new(AtomicBool::new(false));
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_disconnect_timeout(disconnect_timeout)
        .with_num_players(2)?
        .with_hot_join(true)
        .with_hot_join_serve_timeout_polls(SERVE_TIMEOUT)?
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;
    host.poll_remote_clients();
    let _ = drain_events(&mut host);
    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(
            StagedJoinerSocket {
                inner: joiner_socket,
                mode: Arc::clone(&mode),
                held: Vec::new(),
                released_rest: Arc::clone(&released_rest),
            },
            host_addr,
        )?;
    let mut host_stub = GameStub::new();
    let mut joiner_stub = GameStub::new();
    let mut join_requests = 0_usize;
    let mut since_hold: Option<usize> = None;
    let mut second_serve_at: Option<usize> = None;
    let mut torn_down_at: Option<usize> = None;
    let mut resumed_at: Option<usize> = None;
    let mut released_at: Option<usize> = None;
    let mut peer_joined = false;

    for poll in 0..400 {
        if let Some(polls) = since_hold.as_mut() {
            *polls += 1;
            // Past the serve timeout and its one-frame retry backoff, let the
            // held JoinRequest through alone, then everything else.
            if *polls == 30 {
                mode.store(RELEASE_REQUESTS, Ordering::Relaxed);
            } else if *polls == 32 {
                mode.store(PASS, Ordering::Relaxed);
            }
        }
        host.poll_remote_clients();
        for event in drain_events(&mut host) {
            match event {
                FortressEvent::JoinRequested { .. } => {
                    join_requests += 1;
                    if join_requests == 1 {
                        mode.store(HOLD_ALL, Ordering::Relaxed);
                        since_hold = Some(0);
                    } else if second_serve_at.is_none() {
                        second_serve_at = Some(poll);
                    }
                },
                FortressEvent::PeerJoined { .. } => peer_joined = true,
                _ => {},
            }
        }
        if host.current_state() == SessionState::Running {
            let before = host.current_frame();
            advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 7)?;
            if second_serve_at.is_some() && resumed_at.is_none() && host.current_frame() > before {
                resumed_at = Some(poll);
            }
        }
        joiner.poll_remote_clients();
        if drain_events(&mut joiner)
            .into_iter()
            .any(|event| matches!(event, FortressEvent::Disconnected { .. }))
            && torn_down_at.is_none()
        {
            torn_down_at = Some(poll);
        }
        if joiner.current_state() == SessionState::Running {
            advance_session(&mut joiner, &mut joiner_stub, PlayerHandle::new(1), 3)?;
        }
        if released_at.is_none() && released_rest.load(Ordering::Relaxed) {
            released_at = Some(poll);
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    assert!(
        !peer_joined,
        "the first serve must time out without a commit"
    );
    let second_serve_at =
        second_serve_at.expect("the late JoinRequest must reach the host and open a serve");
    assert!(torn_down_at.is_some(), "the joiner must be torn down");
    let released_at = released_at.expect("the held ack and input must be released");
    let resumed_at = resumed_at.expect("the host must resume after the reopened serve");
    assert!(
        released_at >= second_serve_at && resumed_at <= released_at + 2,
        "the host must fail closed as soon as the joiner's ack and input arrive, not stay \
         paused on a serve that cannot succeed (serve reopened at poll {second_serve_at}, \
         held traffic released at poll {released_at}, host resumed at poll {resumed_at}, \
         joiner torn down at poll {torn_down_at:?})"
    );
    Ok(())
}

// ============================================================================
// FIX 3a: a Phase-4 serve abort must NOT leave the host endpoint's pending_output
// growing without bound (no `Disconnected`-overflow spam)
// ============================================================================

/// Advances `session` one frame if it can, tolerating the prediction cap and
/// a session that is not yet synchronized.
fn try_advance(
    session: &mut P2PSession<StubConfig>,
    stub: &mut GameStub,
    handle: PlayerHandle,
    value: u32,
) -> Result<(), FortressError> {
    match session.add_local_input(handle, StubInput { inp: value }) {
        Ok(()) => {},
        Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => return Ok(()),
        Err(other) => return Err(other),
    }
    match session.advance_frame() {
        Ok(requests) => stub.handle_requests(requests),
        Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {},
        Err(other) => return Err(other),
    }
    Ok(())
}

/// #953, 2-peer host: a host with input delay `d` has already recorded its
/// inputs for `[F, F + d]` when the join commits, and it must hand the joiner
/// all of them. With a `pending_output_limit` below `d + 1` the backfill
/// cannot be queued. The host used to commit anyway: the joiner could never
/// confirm past `F - 1`, and both peers sat `Running` with no event while
/// their traffic kept the link alive. The host must end the join instead, as
/// it does a split join: no `PeerJoined`, the joiner reports `Disconnected`,
/// and the host runs on with the slot reserved.
#[test]
fn two_peer_host_window_beyond_the_output_limit_ends_the_join() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();
    let observer = Arc::new(CollectingObserver::new());
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(ProtocolConfig {
            pending_output_limit: 4,
            ..protocol_config(&clock)
        })
        .with_num_players(2)?
        .with_input_delay(4)?
        .with_hot_join(true)
        .with_violation_observer(observer.clone())
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;
    host.poll_remote_clients();
    // The joiner shares the host's limit: the handshake rejects peers on
    // different limits (#1044).
    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(ProtocolConfig {
            pending_output_limit: 4,
            ..protocol_config(&clock)
        })
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    let mut host_stub = GameStub::new();
    let mut joiner_stub = GameStub::new();
    let mut join_requested = false;
    let mut peer_joined = false;
    let mut joiner_disconnected = false;
    for _ in 0..600 {
        host.poll_remote_clients();
        for event in drain_events(&mut host) {
            match event {
                FortressEvent::JoinRequested { .. } => join_requested = true,
                FortressEvent::PeerJoined { .. } => peer_joined = true,
                _ => {},
            }
        }
        if host.current_state() == SessionState::Running {
            try_advance(&mut host, &mut host_stub, PlayerHandle::new(0), 7)?;
        }
        joiner.poll_remote_clients();
        joiner_disconnected |= drain_events(&mut joiner)
            .iter()
            .any(|event| matches!(event, FortressEvent::Disconnected { .. }));
        if joiner.current_state() == SessionState::Running {
            try_advance(&mut joiner, &mut joiner_stub, PlayerHandle::new(1), 3)?;
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }
    assert!(join_requested, "staging: the joiner asked to join");
    assert!(
        !peer_joined,
        "the host cannot queue its 5-frame window (limit 4), so the join must not commit"
    );
    assert!(joiner_disconnected, "the joiner learns the join ended");
    assert!(
        observer.violations().iter().any(|violation| violation
            .message
            .starts_with("Cannot backfill 5 activation-window input frame(s)")),
        "the capacity refusal is what ended the join"
    );
    assert!(
        host.confirmed_frame().as_i32() > 200,
        "the host runs on solo (confirmed {:?})",
        host.confirmed_frame()
    );
    Ok(())
}

/// With the joiner endpoint alive but the snapshot dropped forever, the host
/// enters a re-serve/timeout loop. On each Phase-4 abort the host clears the
/// joiner endpoint's `pending_output` (the abandoned joiner never needs those
/// pre-snapshot host inputs — a retry loads a snapshot). Without that cleanup the
/// queue accumulates ~1 entry per timeout cycle until it hits
/// `pending_output_limit`, after which `send_encoded_input` emits a suppressed
/// `Event::Disconnected` on EVERY frame forever (the wedge/spam). Exponential
/// serve-retry backoff intentionally reduces how many cycles fit in a fixed poll
/// budget; the unit test
/// `hot_join_timed_out_serves_are_bounded_by_exponential_backoff` drives the full
/// backoff schedule and asserts the queue stays bounded by the current backoff.
#[test]
fn hot_join_phase4_abort_does_not_spam_send_queue() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    let dropping = Arc::new(AtomicBool::new(true));
    let dropped = Arc::new(AtomicUsize::new(0));
    let joiner_socket = GatedDropSnapshotSocket {
        inner: joiner_socket,
        dropping: Arc::clone(&dropping),
        dropped: Arc::clone(&dropped),
    };

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;
    host.poll_remote_clients();
    let _ = drain_events(&mut host);

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    let mut host_stub = GameStub::new();
    let mut join_requested = 0_usize;
    let mut max_send_queue = 0_usize;

    // Drive enough polls for several timeout cycles. The host's retry backoff
    // requires growing between-window progress, so a bounded number of cycles is
    // sufficient: the deliberately tiny `pending_output_limit` above means the
    // no-cleanup defect would overflow after only a few aborts.
    for _ in 0..(HOT_JOIN_SERVE_TIMEOUT_POLLS_TEST * 200) {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            if matches!(e, FortressEvent::JoinRequested { .. }) {
                join_requested += 1;
            }
        }
        if host.current_state() == SessionState::Running {
            let _ = advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 7);
        }
        if let Ok(stats) = host.network_stats(PlayerHandle::new(1)) {
            max_send_queue = max_send_queue.max(stats.send_queue_len);
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // Non-vacuity: several timeout cycles genuinely happened. Exponential
    // serve-retry backoff intentionally reduces the cycle count; the unit-level
    // `hot_join_timed_out_serves_are_bounded_by_exponential_backoff` test drives
    // the full backoff schedule directly.
    assert!(
        join_requested >= 4,
        "test must drive several timeout cycles (>=4 serves); got {join_requested}"
    );
    assert!(
        dropped.load(Ordering::Relaxed) > 0,
        "snapshots must have been dropped"
    );

    // THE FIX-3a ASSERTION: the host->joiner pending_output must stay tiny. The
    // cleanup resets it to ~0 on every abort, so it never climbs toward the
    // overflow limit. The cushion covers the handful of frames the final
    // (backoff-delayed) serve can accumulate before its timeout.
    assert!(
        max_send_queue <= 16,
        "host->joiner pending_output must NOT accumulate across Phase-4 aborts \
         (FIX 3a no-spam); got max_send_queue={max_send_queue} over {join_requested} cycles"
    );

    Ok(())
}

// ============================================================================
// FIX 3b: in-session retry — a join abandoned long enough to trip Phase-4 can be
// re-driven to completion by the SAME joiner once snapshots flow again
// ============================================================================

/// A join is abandoned (every snapshot dropped) long enough for the host's
/// Phase-4 timeout to fire and abort the serve. Because the slot stays reserved,
/// the still-alive joiner (which keeps re-sending `JoinRequest` while
/// `HotJoining`) re-opens a serve once snapshots flow again, and the join
/// completes IN-SESSION with matching post-join state. This proves the report's
/// "a returning joiner may retry from scratch with a fresh JoinRequest" claim is
/// real for the 2-peer reserved-slot path (and that `clear_pending_output()` on
/// abort leaves the endpoint able to re-serve cleanly).
#[test]
fn hot_join_in_session_retry_after_phase4_timeout_completes() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    let dropping = Arc::new(AtomicBool::new(true));
    let dropped = Arc::new(AtomicUsize::new(0));
    let joiner_socket = GatedDropSnapshotSocket {
        inner: joiner_socket,
        dropping: Arc::clone(&dropping),
        dropped: Arc::clone(&dropped),
    };

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;
    host.poll_remote_clients();
    assert_eq!(host.current_state(), SessionState::Running);
    let _ = drain_events(&mut host);

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    let mut host_stub = GameStub::new();
    let mut joiner_stub = GameStub::new();
    let mut host_states: BTreeMap<i32, StateStub> = BTreeMap::new();
    let mut joiner_states: BTreeMap<i32, StateStub> = BTreeMap::new();

    let mut join_requested = 0_usize;
    let mut host_disconnect = false;
    let mut snapshot_frame: Option<Frame> = None;

    // Phase A: drop snapshots until the host has re-served at least once (>= 2
    // JoinRequested ⇒ a Phase-4 timeout fired), THEN allow snapshots so the next
    // re-serve completes. The joiner re-requests on its own while HotJoining.
    for _ in 0..(HOT_JOIN_SERVE_TIMEOUT_POLLS_TEST * 4) {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            match e {
                FortressEvent::JoinRequested { .. } => join_requested += 1,
                FortressEvent::Disconnected { .. } => host_disconnect = true,
                _ => {},
            }
        }
        if host.current_state() == SessionState::Running {
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                7,
                &mut host_states,
            )?;
        }
        joiner.poll_remote_clients();
        if joiner.current_state() == SessionState::Running {
            let requests = joiner.advance_frame()?;
            for request in &*requests {
                if let FortressRequest::LoadGameState { frame, .. } = request {
                    snapshot_frame = Some(*frame);
                }
            }
            joiner_stub.handle_requests(requests);
            joiner_states.insert(joiner_stub.gs.frame, joiner_stub.gs);
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);

        // Once a timeout has happened, stop dropping so the retry can complete.
        if join_requested >= 2 {
            dropping.store(false, Ordering::Relaxed);
        }
        if snapshot_frame.is_some() {
            break;
        }
    }

    // The Phase-4 timeout fired (>=2 serves) and snapshots were genuinely dropped.
    assert!(
        join_requested >= 2,
        "a Phase-4 timeout must have fired before the retry (>=2 serves); got {join_requested}"
    );
    assert!(
        dropped.load(Ordering::Relaxed) > 0,
        "snapshots must have been dropped during the abandon window"
    );
    let snapshot_frame =
        snapshot_frame.expect("the in-session retry must complete (joiner loads a snapshot)");
    assert!(
        !host_disconnect,
        "host must not emit a user-facing Disconnected across the abort+retry"
    );

    // Advance BOTH past the snapshot frame and converge.
    for i in 0..25_u32 {
        for _ in 0..3 {
            host.poll_remote_clients();
            for e in drain_events(&mut host) {
                if matches!(e, FortressEvent::Disconnected { .. }) {
                    host_disconnect = true;
                }
            }
            joiner.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }
        if host.current_state() == SessionState::Running {
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                1000 + i,
                &mut host_states,
            )?;
        }
        if joiner.current_state() == SessionState::Running {
            advance_and_record(
                &mut joiner,
                &mut joiner_stub,
                PlayerHandle::new(1),
                2000 + i,
                &mut joiner_states,
            )?;
        }
    }
    for _ in 0..40 {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            if matches!(e, FortressEvent::Disconnected { .. }) {
                host_disconnect = true;
            }
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    assert!(
        !host_disconnect,
        "host must not emit a user-facing Disconnected after the in-session retry completes"
    );

    let host_events = drain_events(&mut host);
    let joiner_events = drain_events(&mut joiner);
    assert!(
        !host_events
            .iter()
            .any(|e| matches!(e, FortressEvent::DesyncDetected { .. })),
        "host must not detect a desync after an in-session retry; got {host_events:?}"
    );
    assert!(
        !joiner_events
            .iter()
            .any(|e| matches!(e, FortressEvent::DesyncDetected { .. })),
        "joiner must not detect a desync after an in-session retry; got {joiner_events:?}"
    );

    // Post-retry state must match at confirmed frames >= the (retry) snapshot frame.
    let min_confirmed = std::cmp::min(
        host.confirmed_frame().as_i32(),
        joiner.confirmed_frame().as_i32(),
    );
    assert!(
        min_confirmed > snapshot_frame.as_i32(),
        "both peers must confirm past the retry snapshot frame; min_confirmed={min_confirmed}, F={snapshot_frame:?}"
    );
    let mut compared = 0;
    for (frame, host_state) in &host_states {
        if *frame < snapshot_frame.as_i32() || *frame > min_confirmed {
            continue;
        }
        if let Some(joiner_state) = joiner_states.get(frame) {
            assert_eq!(
                host_state, joiner_state,
                "host and joiner state must byte-equal at confirmed frame {frame} after retry"
            );
            compared += 1;
        }
    }
    assert!(
        compared >= 3,
        "expected at least 3 overlapping confirmed frames after retry; got {compared}"
    );

    Ok(())
}

// ============================================================================
// Regression: single snapshot send per host poll (host-side send dedup)
// ============================================================================

/// While a serve is open the host must send **at most one** `StateSnapshot` per
/// `poll_remote_clients` call. A prior version sent the snapshot once when
/// opening the serve (Phase 1) and then re-sent it again in Phase 2 of the same
/// poll, doubling the first poll's snapshot traffic and desyncing the
/// `polls_since_serve` timeout accounting. Phase 2 is now the sole send site, so
/// each open serve emits exactly one snapshot per poll.
#[test]
fn hot_join_host_sends_at_most_one_snapshot_per_poll() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    let snapshots_sent = Arc::new(AtomicUsize::new(0));
    // Drop the host's outgoing snapshots so the joiner never acks: the serve
    // stays open for the whole run and we observe many consecutive serving polls,
    // each of which must send exactly one snapshot.
    let host_socket = CountingSocket {
        inner: host_socket,
        snapshots_sent: Arc::clone(&snapshots_sent),
        acks_sent: Arc::new(AtomicUsize::new(0)),
        drop_outgoing_snapshots: true,
        drop_outgoing_acks: false,
    };

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    // Advance solo a few frames so the host has a saved state to serve.
    let mut host_stub = GameStub::new();
    for _ in 0..5 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 1)?;
    }
    let _ = drain_events(&mut host);

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    let mut serving_polls = 0_usize;
    for _ in 0..40 {
        let before = snapshots_sent.load(Ordering::Relaxed);
        host.poll_remote_clients();
        let delta = snapshots_sent.load(Ordering::Relaxed) - before;
        assert!(
            delta <= 1,
            "host must send at most one snapshot per poll; sent {delta} this poll"
        );
        if delta == 1 {
            serving_polls += 1;
        }
        // Host is paused while the serve is open; advancing is a no-op but kept
        // for realism. (Solo advance only progresses once the serve closes.)
        if host.current_state() == SessionState::Running {
            let _ = advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 1);
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // Non-vacuity: the serve really did stay open and send across many polls.
    assert!(
        serving_polls >= 10,
        "expected many serving polls (each sending one snapshot); got {serving_polls}"
    );

    Ok(())
}

// ============================================================================
// Regression: single ack send per joiner poll (joiner-side send dedup)
// ============================================================================

/// After applying the snapshot the joiner must send **at most one**
/// `StateSnapshotAck` per `poll_remote_clients` call, even while duplicate
/// snapshots keep arriving. A prior version could send two acks on such a poll
/// (the bounded resend AND the duplicate-snapshot handler both fired); the ack
/// path is now a single send site. Also exercises
/// [`SessionBuilder::with_hot_join_ack_resends`].
#[test]
fn hot_join_joiner_sends_at_most_one_ack_per_poll() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    let acks_sent = Arc::new(AtomicUsize::new(0));
    // Drop the joiner's outgoing acks so the host never completes the join and
    // keeps re-sending the snapshot every poll. The joiner therefore receives a
    // duplicate snapshot on every poll while Running — the exact condition that
    // used to trigger a double ack.
    let joiner_socket = CountingSocket {
        inner: joiner_socket,
        snapshots_sent: Arc::new(AtomicUsize::new(0)),
        acks_sent: Arc::clone(&acks_sent),
        drop_outgoing_snapshots: false,
        drop_outgoing_acks: true,
    };

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    let mut host_stub = GameStub::new();
    for _ in 0..5 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 1)?;
    }
    let _ = drain_events(&mut host);

    // Long ack-resend budget so the joiner keeps acking for the whole run.
    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join_ack_resends(50)
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    let mut max_acks_per_poll = 0_usize;
    let mut polls_with_ack = 0_usize;
    for _ in 0..50 {
        host.poll_remote_clients();
        if host.current_state() == SessionState::Running {
            let _ = advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 1);
        }
        let before = acks_sent.load(Ordering::Relaxed);
        joiner.poll_remote_clients();
        let delta = acks_sent.load(Ordering::Relaxed) - before;
        assert!(
            delta <= 1,
            "joiner must send at most one ack per poll; sent {delta} this poll"
        );
        max_acks_per_poll = max_acks_per_poll.max(delta);
        if delta == 1 {
            polls_with_ack += 1;
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // Non-vacuity: the joiner really did re-ack across many polls (so a
    // double-ack would have been observed had it regressed).
    assert!(
        polls_with_ack >= 5,
        "expected the joiner to re-ack across several polls; got {polls_with_ack}"
    );
    assert_eq!(
        max_acks_per_poll, 1,
        "the joiner must have acked (max per poll == 1), never zero-throughout nor doubled"
    );

    Ok(())
}

// ============================================================================
// Regression: serve-timeout is configurable and aborts at EXACTLY N polls
// ============================================================================

/// Serve timeouts below `2` are nonsensical with the host's send-then-timeout
/// accounting: `1` would open and abort the serve in the same host poll, before
/// any joiner can return an ack. Reject them at the builder boundary.
#[test]
fn with_hot_join_serve_timeout_polls_below_two_is_rejected() -> Result<(), FortressError> {
    for polls in [0, 1] {
        let result = SessionBuilder::<StubConfig>::new()
            .with_num_players(2)?
            .with_hot_join_serve_timeout_polls(polls);
        assert!(
            matches!(
                result,
                Err(FortressError::InvalidRequestStructured {
                    kind: fortress_rollback::InvalidRequestKind::NotSupported { .. }
                })
            ),
            "serve timeout {polls} must be rejected"
        );
    }
    Ok(())
}

/// With a custom (small) serve timeout of `N`, each in-flight serve must stay
/// open for **exactly** `N` polls — sending exactly `N` snapshots — before the
/// host aborts it and (because the slot stays reserved) re-opens a fresh serve
/// on the next `JoinRequest`. This pins both the configurability of the timeout
/// and the inclusive `>= N` boundary (a prior `> N` kept the serve open one poll
/// — one extra snapshot — too long).
#[test]
fn hot_join_custom_serve_timeout_aborts_at_exactly_configured_polls() -> Result<(), FortressError> {
    const N: usize = 4;

    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    let snapshots_sent = Arc::new(AtomicUsize::new(0));
    // Drop the host's outgoing snapshots so the joiner never acks: every serve
    // runs to its timeout, then the still-HotJoining joiner's next JoinRequest
    // re-opens a fresh serve. We count snapshots between consecutive
    // JoinRequested events.
    let host_socket = CountingSocket {
        inner: host_socket,
        snapshots_sent: Arc::clone(&snapshots_sent),
        acks_sent: Arc::new(AtomicUsize::new(0)),
        drop_outgoing_snapshots: true,
        drop_outgoing_acks: false,
    };

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_hot_join_serve_timeout_polls(N)?
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    let mut host_stub = GameStub::new();
    for _ in 0..5 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 1)?;
    }
    let _ = drain_events(&mut host);

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    // Snapshot count recorded at each JoinRequested event; the gap between
    // consecutive records is the number of snapshots one serve sent.
    let mut last_at_join_req: Option<usize> = None;
    let mut per_serve_snapshots: Vec<usize> = Vec::new();
    for _ in 0..(N * 10) {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            if matches!(e, FortressEvent::JoinRequested { .. }) {
                let now = snapshots_sent.load(Ordering::Relaxed);
                if let Some(prev) = last_at_join_req {
                    per_serve_snapshots.push(now - prev);
                }
                last_at_join_req = Some(now);
            }
        }
        if host.current_state() == SessionState::Running {
            let _ = advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 1);
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    assert!(
        per_serve_snapshots.len() >= 3,
        "expected several serve cycles to measure; got {per_serve_snapshots:?}"
    );
    for count in &per_serve_snapshots {
        assert_eq!(
            *count, N,
            "each serve must send exactly N={N} snapshots before the timeout aborts it; got {per_serve_snapshots:?}"
        );
    }

    Ok(())
}

// ============================================================================
// Regression: reserved-slot disconnect during an in-flight serve (Class A)
// ============================================================================

/// If the reserved-slot endpoint disconnects (its protocol disconnect-timeout
/// fires) **while a serve is in flight**, the host must abort that serve through
/// the single teardown path — which keeps the slot reserved/frozen and clears
/// the endpoint's stale `pending_output` exactly like the Phase-4 timeout path —
/// without emitting a user-facing `Disconnected` or halting. (The pending_output
/// clear itself is not separately observable here because a disconnected
/// endpoint's `network_stats` is unavailable; it is guaranteed structurally by
/// the shared `abort_hot_join_serve` helper and pinned for the timeout path by
/// `hot_join_phase4_abort_does_not_spam_send_queue`.)
#[test]
fn hot_join_reserved_disconnect_during_serve_keeps_host_running() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        // Short timeouts so the joiner-endpoint disconnect fires quickly once it
        // goes silent (notify < timeout).
        .with_disconnect_notify_delay(std::time::Duration::from_millis(200))
        .with_disconnect_timeout(std::time::Duration::from_millis(600))
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    let mut host_stub = GameStub::new();
    for _ in 0..5 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 1)?;
    }
    let _ = drain_events(&mut host);

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    // Drive both until the host opens a serve (JoinRequested), then immediately
    // stop polling the joiner so its endpoint goes silent mid-serve.
    let mut serve_opened = false;
    let mut host_disconnect_event = false;
    for _ in 0..200 {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            match e {
                FortressEvent::JoinRequested { .. } => serve_opened = true,
                FortressEvent::Disconnected { .. } => host_disconnect_event = true,
                _ => {},
            }
        }
        if serve_opened {
            break;
        }
        if host.current_state() == SessionState::Running {
            let _ = advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 1);
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }
    assert!(serve_opened, "host must open a serve before the disconnect");

    // Joiner now silent. Advance the host clock past the disconnect timeout so
    // the joiner endpoint's protocol disconnect fires while the serve is open.
    let mut endpoint_disconnected = false;
    for _ in 0..60 {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            if matches!(e, FortressEvent::Disconnected { .. }) {
                host_disconnect_event = true;
            }
        }
        if host.current_state() == SessionState::Running {
            let _ = advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 1);
        }
        // Once the reserved endpoint's protocol has disconnected, its network
        // stats become unavailable — our proof the disconnect path actually ran.
        if host.network_stats(PlayerHandle::new(1)).is_err() {
            endpoint_disconnected = true;
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // Non-vacuity: the disconnect path really fired.
    assert!(
        endpoint_disconnected,
        "the reserved joiner endpoint must have disconnected (its stats became unavailable)"
    );
    // The reserved-slot exemption must hold: no user-facing Disconnected, and the
    // host keeps running solo rather than halting.
    assert!(
        !host_disconnect_event,
        "host must NOT emit a user-facing Disconnected for a reserved-slot disconnect"
    );
    assert_eq!(
        host.current_state(),
        SessionState::Running,
        "host must keep running solo after a reserved-slot disconnect during a serve"
    );
    // The slot stays reserved/frozen (reports Disconnected input) after the
    // abort, so a peer can still retry. Read its status from the AdvanceFrame
    // request, exactly like the solo-reserved-slot checks above.
    host.add_local_input(PlayerHandle::new(0), StubInput { inp: 1 })?;
    let requests = host.advance_frame()?;
    let mut reserved_status = None;
    for request in &*requests {
        if let FortressRequest::AdvanceFrame { inputs } = request {
            let inputs: &InputVec<StubInput> = inputs;
            if let Some(&(_, status)) = inputs.get(1) {
                reserved_status = Some(status);
            }
        }
    }
    host_stub.handle_requests(requests);
    assert_eq!(
        reserved_status,
        Some(InputStatus::Disconnected),
        "reserved slot must still report Disconnected after the abort"
    );

    Ok(())
}

// ============================================================================
// Graceful-drop hot-join REJOIN: a previously-joined-then-dropped slot is
// re-joinable end-to-end (the headline proof of the rejoin feature)
// ============================================================================

/// Pumps both sessions' poll+advance loop (host advancing solo while waiting),
/// routing packets over the shared bus, until the joiner transitions to
/// `Running` and loads its snapshot. Returns the activation/snapshot frame.
///
/// Mirrors the bounded poll+advance loop in
/// `host_with_reserved_slot_runs_solo_then_accepts_join_without_desync`: the
/// host keeps advancing solo (so a snapshot can be served and pending output
/// keeps flowing), the clock advances every iteration, and the joiner's first
/// `advance_frame` after reaching `Running` must return EXACTLY one
/// `LoadGameState` and nothing else. Tracks whether the host ever emits a
/// spurious `Disconnected` (it must not) via `host_disconnected`.
#[allow(clippy::too_many_arguments)]
fn drive_until_joiner_loads_snapshot(
    host: &mut P2PSession<StubConfig>,
    joiner: &mut P2PSession<StubConfig>,
    host_stub: &mut GameStub,
    joiner_stub: &mut GameStub,
    host_states: &mut BTreeMap<i32, StateStub>,
    joiner_states: &mut BTreeMap<i32, StateStub>,
    clock: &TestClock,
    host_local: PlayerHandle,
    host_peer_joined: &mut bool,
    host_disconnected: &mut bool,
) -> Result<Frame, FortressError> {
    let mut snapshot_frame: Option<Frame> = None;
    for _ in 0..400 {
        host.poll_remote_clients();
        for e in drain_events(host) {
            if matches!(e, FortressEvent::PeerJoined { .. }) {
                *host_peer_joined = true;
            }
            if matches!(e, FortressEvent::Disconnected { .. }) {
                *host_disconnected = true;
            }
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if host.current_state() == SessionState::Running {
            let v = 100 + (host.current_frame().as_i32() as u32 % 7);
            advance_and_record(host, host_stub, host_local, v, host_states)?;
        }

        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);

        if joiner.current_state() == SessionState::Running {
            let requests = joiner.advance_frame()?;
            let mut load_count = 0;
            let mut other_count = 0;
            let mut loaded_frame = None;
            for request in &*requests {
                match request {
                    FortressRequest::LoadGameState { frame, .. } => {
                        load_count += 1;
                        loaded_frame = Some(*frame);
                    },
                    _ => other_count += 1,
                }
            }
            assert_eq!(
                load_count, 1,
                "joiner's first advance_frame must return exactly one LoadGameState"
            );
            assert_eq!(
                other_count, 0,
                "joiner's first advance_frame must return ONLY the LoadGameState"
            );
            joiner_stub.handle_requests(requests);
            joiner_states.insert(joiner_stub.gs.frame, joiner_stub.gs);
            snapshot_frame = loaded_frame;
            break;
        }
    }
    Ok(snapshot_frame.expect("joiner must load a snapshot within the poll budget"))
}

/// The HEADLINE rejoin proof: a host serves a reserved slot, a peer hot-joins
/// it, the host then `remove_player`s that peer (a clean graceful drop), and a
/// FRESH peer attached at the SAME address re-joins the now-re-armed slot and
/// runs in lockstep with the host with no desync.
///
/// This is only possible because the graceful drop returned the slot to the
/// reserved/frozen state (`rearm_dropped_slot_for_rejoin`): the host's endpoint
/// for that address was re-synchronized and the handle put back in
/// `reserved_slots`, so the existing reserved-slot serve path fills it again.
///
/// The harness uses a shared [`RoutingBus`] so a second `BusSocket` can attach
/// at the dropped joiner's address (the `ChannelSocket` moves its receiver into
/// the first session and cannot be re-attached).
#[test]
fn graceful_dropped_slot_is_rejoinable_end_to_end() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let bus = RoutingBus::new();
    let host_addr: std::net::SocketAddr = ([127, 0, 0, 1], 20001).into();
    let joiner_addr: std::net::SocketAddr = ([127, 0, 0, 1], 20002).into();

    // Host: player 0 local, player 1 reserved; serve hot-joins; ContinueWithout
    // so remove_player takes the rearm-eligible graceful path. Low desync
    // interval makes the built-in checksum gate run (non-vacuous).
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_disconnect_behavior(DisconnectBehavior::ContinueWithout)
        .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(bus.socket(host_addr))?;

    host.poll_remote_clients();
    assert_eq!(host.current_state(), SessionState::Running);
    let _ = drain_events(&mut host);

    let mut host_stub = GameStub::new();
    let mut host_states: BTreeMap<i32, StateStub> = BTreeMap::new();
    let mut host_peer_joined = false;
    let mut host_disconnected = false;

    // Advance the host ~5 frames solo so a snapshot is available to serve.
    for i in 0..5_u32 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        advance_and_record(
            &mut host,
            &mut host_stub,
            PlayerHandle::new(0),
            10 + i,
            &mut host_states,
        )?;
    }
    assert!(host.current_frame().as_i32() >= 5);

    // ---- Joiner #1 joins the reserved slot --------------------------------
    let mut joiner1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(bus.socket(joiner_addr), host_addr)?;
    assert_eq!(joiner1.current_state(), SessionState::HotJoining);

    let mut joiner1_stub = GameStub::new();
    let mut joiner1_states: BTreeMap<i32, StateStub> = BTreeMap::new();

    let snapshot1 = drive_until_joiner_loads_snapshot(
        &mut host,
        &mut joiner1,
        &mut host_stub,
        &mut joiner1_stub,
        &mut host_states,
        &mut joiner1_states,
        &clock,
        PlayerHandle::new(0),
        &mut host_peer_joined,
        &mut host_disconnected,
    )?;

    let host_state_at_snap1 = host_states
        .get(&snapshot1.as_i32())
        .copied()
        .expect("host recorded a state at joiner #1's snapshot frame");
    assert_eq!(
        joiner1_stub.gs, host_state_at_snap1,
        "joiner #1's loaded state must byte-equal the host's state at the snapshot frame"
    );

    // Advance both in lockstep a few frames to confirm the join is live. The
    // host emits PeerJoined only after it receives the joiner's snapshot ack,
    // which lands during these polls (not at the instant the joiner loads), so
    // we keep tracking PeerJoined here and assert it below.
    for i in 0..10_u32 {
        for _ in 0..3 {
            host.poll_remote_clients();
            for e in drain_events(&mut host) {
                if matches!(e, FortressEvent::PeerJoined { .. }) {
                    host_peer_joined = true;
                }
                if matches!(e, FortressEvent::Disconnected { .. }) {
                    host_disconnected = true;
                }
            }
            joiner1.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }
        if host.current_state() == SessionState::Running {
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                1000 + i,
                &mut host_states,
            )?;
        }
        if joiner1.current_state() == SessionState::Running {
            // NOTE: joiner #1 is the PREVIOUS occupant. When it is dropped, its
            // last-confirmed input becomes the slot's frozen value, which the
            // activation-frame bug would fold for joiner #2 at the rejoin
            // activation frame. We keep joiner #1's inputs ALWAYS-EVEN
            // (`2000 + 2*i`) so the frozen value is EVEN, and joiner #2's inputs
            // ALWAYS-ODD (see its NOTE) so a dropped activation-frame input flips
            // StateStub's parity — keeping the rejoin non-vacuous.
            advance_and_record(
                &mut joiner1,
                &mut joiner1_stub,
                PlayerHandle::new(1),
                2000 + 2 * i,
                &mut joiner1_states,
            )?;
        }
    }

    assert!(
        host_peer_joined,
        "host must emit PeerJoined for the first joiner"
    );

    // ---- Host cleanly drops joiner #1 -------------------------------------
    let _ = drain_events(&mut host);
    host.remove_player(PlayerHandle::new(1))?;
    let drop_events = drain_events(&mut host);
    assert!(
        drop_events
            .iter()
            .any(|e| matches!(e, FortressEvent::PeerDropped { handle, .. } if *handle == PlayerHandle::new(1))),
        "host must emit PeerDropped for the removed slot; got {drop_events:?}"
    );

    // Joiner #1 is gone: stop polling it and drop its socket-owning session so
    // the address is free for a returning peer.
    drop(joiner1);

    // Host advances solo a few frames with the slot frozen/Disconnected again.
    for _ in 0..6 {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            if matches!(e, FortressEvent::Disconnected { .. }) {
                host_disconnected = true;
            }
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if host.current_state() == SessionState::Running {
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                3000,
                &mut host_states,
            )?;
        }
    }
    let frame_before_rejoin = host.current_frame().as_i32();

    // ---- Joiner #2 re-joins the SAME (now re-armed) slot ------------------
    // Fresh session, NEW BusSocket attached at the SAME joiner address. This is
    // only servable because the graceful drop re-reserved the slot and
    // re-synchronized the host's endpoint for this address.
    let mut joiner2 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(bus.socket(joiner_addr), host_addr)?;
    assert_eq!(joiner2.current_state(), SessionState::HotJoining);

    let mut joiner2_stub = GameStub::new();
    let mut joiner2_states: BTreeMap<i32, StateStub> = BTreeMap::new();
    let mut host_peer_joined_again = false;

    let snapshot2 = drive_until_joiner_loads_snapshot(
        &mut host,
        &mut joiner2,
        &mut host_stub,
        &mut joiner2_stub,
        &mut host_states,
        &mut joiner2_states,
        &clock,
        PlayerHandle::new(0),
        &mut host_peer_joined_again,
        &mut host_disconnected,
    )?;

    // Non-vacuity: the rejoin snapshot is at/after the host's solo-advanced
    // frame, i.e. it is genuinely a re-join, not a replay of the first join.
    assert!(
        snapshot2.as_i32() >= frame_before_rejoin,
        "rejoin snapshot frame {snapshot2:?} should be at/after the host's solo-advanced frame {frame_before_rejoin}"
    );

    // Joiner #2's loaded state must byte-equal the host's state at that frame.
    let host_state_at_snap2 = host_states
        .get(&snapshot2.as_i32())
        .copied()
        .expect("host recorded a state at joiner #2's rejoin snapshot frame");
    assert_eq!(
        joiner2_stub.gs, host_state_at_snap2,
        "joiner #2's loaded state must byte-equal the host's state at the rejoin snapshot frame"
    );

    // ---- Both advance in lockstep after the rejoin, no desync -------------
    // The host's SECOND PeerJoined (for the re-armed slot) lands during these
    // polls once it receives joiner #2's snapshot ack; tracked and asserted below.
    for i in 0..20_u32 {
        for _ in 0..3 {
            host.poll_remote_clients();
            for e in drain_events(&mut host) {
                if matches!(e, FortressEvent::PeerJoined { .. }) {
                    host_peer_joined_again = true;
                }
                if matches!(e, FortressEvent::Disconnected { .. }) {
                    host_disconnected = true;
                }
            }
            joiner2.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }
        if host.current_state() == SessionState::Running {
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                4000 + i,
                &mut host_states,
            )?;
        }
        if joiner2.current_state() == SessionState::Running {
            // NOTE: StateStub folds inputs by parity. joiner #2 is the RE-JOINING
            // peer; the slot's frozen value at the rejoin activation frame is
            // joiner #1's last-confirmed input, which we kept EVEN (see joiner #1's
            // NOTE). We feed joiner #2 ALWAYS-ODD inputs (`5001 + 2*i`) so that if
            // the reactivation activation-frame fix regresses and the host folds
            // the stale even frozen value instead of joiner #2's real odd input,
            // StateStub's parity flips and the state diverges — keeping this rejoin
            // proof non-vacuous w.r.t. the activation-frame fix.
            advance_and_record(
                &mut joiner2,
                &mut joiner2_stub,
                PlayerHandle::new(1),
                5001 + 2 * i,
                &mut joiner2_states,
            )?;
        }
    }
    // Pure-poll drain so the last in-flight inputs/checksums land and are compared.
    for _ in 0..60 {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            if matches!(e, FortressEvent::PeerJoined { .. }) {
                host_peer_joined_again = true;
            }
            if matches!(e, FortressEvent::Disconnected { .. }) {
                host_disconnected = true;
            }
        }
        joiner2.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // SECOND PeerJoined: the re-armed slot was filled again — the headline proof
    // that a previously-joined-then-dropped slot is re-joinable.
    assert!(
        host_peer_joined_again,
        "host must emit a SECOND PeerJoined when the re-armed slot is re-joined"
    );

    // The host must NEVER have emitted a spurious Disconnected across the whole
    // join/drop/rejoin lifecycle (PeerDropped is the only drop signal; a
    // user-facing Disconnected would mean the host halted).
    let tail_host_events = drain_events(&mut host);
    if tail_host_events
        .iter()
        .any(|e| matches!(e, FortressEvent::Disconnected { .. }))
    {
        host_disconnected = true;
    }
    assert!(
        !host_disconnected,
        "host must NOT emit a spurious Disconnected across join/drop/rejoin; got {tail_host_events:?}"
    );

    // No DesyncDetected on either side.
    let joiner2_events = drain_events(&mut joiner2);
    assert!(
        !tail_host_events
            .iter()
            .any(|e| matches!(e, FortressEvent::DesyncDetected { .. })),
        "host must not detect a desync after the rejoin; got {tail_host_events:?}"
    );
    assert!(
        !joiner2_events
            .iter()
            .any(|e| matches!(e, FortressEvent::DesyncDetected { .. })),
        "joiner #2 must not detect a desync after the rejoin; got {joiner2_events:?}"
    );

    // Non-vacuous desync gate: both sides must have verified checksums past the
    // rejoin snapshot frame (proves the checksum path actually ran and agreed).
    let host_verified = host
        .last_verified_frame()
        .expect("host must verify a checksum frame after the rejoin");
    let joiner2_verified = joiner2
        .last_verified_frame()
        .expect("joiner #2 must verify a checksum frame after the rejoin");
    assert!(
        host_verified.as_i32() > snapshot2.as_i32(),
        "host must verify checksums past the rejoin snapshot frame; verified={host_verified:?}, snapshot={snapshot2:?}"
    );
    assert!(
        joiner2_verified.as_i32() > snapshot2.as_i32(),
        "joiner #2 must verify checksums past the rejoin snapshot frame; verified={joiner2_verified:?}, snapshot={snapshot2:?}"
    );

    // CORRECTNESS GATE: every confirmed frame at/after the rejoin snapshot that
    // both sides recorded must be byte-equal (proves the rollback machinery
    // reconciled the re-joined peer into one shared simulation).
    let min_confirmed = std::cmp::min(
        host.confirmed_frame().as_i32(),
        joiner2.confirmed_frame().as_i32(),
    );
    assert!(
        min_confirmed > snapshot2.as_i32(),
        "both peers should confirm past the rejoin snapshot frame; min_confirmed={min_confirmed}, snapshot={snapshot2:?}"
    );
    let mut compared = 0;
    for (frame, host_state) in &host_states {
        if *frame < snapshot2.as_i32() || *frame > min_confirmed {
            continue;
        }
        if let Some(joiner_state) = joiner2_states.get(frame) {
            assert_eq!(
                host_state, joiner_state,
                "host and joiner #2 game state must byte-equal at confirmed frame {frame} after rejoin"
            );
            compared += 1;
        }
    }
    assert!(
        compared >= 5,
        "expected at least 5 overlapping confirmed frames after the rejoin; got {compared}"
    );

    Ok(())
}

// ============================================================================
// Witnessless automatic timeout fails closed for a live hot-join slot
// ============================================================================

/// A two-party automatic timeout under [`DisconnectBehavior::ContinueWithout`]
/// has no independent witness, so it fails closed without a certified drop or
/// terminal drop events. Later polls cannot reopen that session or re-arm its
/// old slot. Explicit-removal reactivation remains covered by
/// [`graceful_dropped_slot_is_rejoinable_end_to_end`].
#[test]
fn witnessless_hot_join_timeout_fails_closed_without_rejoin() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let bus = RoutingBus::new();
    let host_addr: std::net::SocketAddr = ([127, 0, 0, 1], 20011).into();
    let joiner_addr: std::net::SocketAddr = ([127, 0, 0, 1], 20012).into();

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_disconnect_behavior(DisconnectBehavior::ContinueWithout)
        .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(bus.socket(host_addr))?;

    host.poll_remote_clients();
    assert_eq!(host.current_state(), SessionState::Running);
    let _ = drain_events(&mut host);

    let mut host_stub = GameStub::new();
    let mut host_states: BTreeMap<i32, StateStub> = BTreeMap::new();
    let mut host_peer_joined = false;
    let mut host_disconnected = false;

    // Advance the host ~5 frames solo so a snapshot is available to serve.
    for i in 0..5_u32 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        advance_and_record(
            &mut host,
            &mut host_stub,
            PlayerHandle::new(0),
            10 + i,
            &mut host_states,
        )?;
    }
    assert!(host.current_frame().as_i32() >= 5);

    // ---- Joiner #1 joins the reserved slot --------------------------------
    let mut joiner1 = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(bus.socket(joiner_addr), host_addr)?;
    assert_eq!(joiner1.current_state(), SessionState::HotJoining);

    let mut joiner1_stub = GameStub::new();
    let mut joiner1_states: BTreeMap<i32, StateStub> = BTreeMap::new();

    let snapshot1 = drive_until_joiner_loads_snapshot(
        &mut host,
        &mut joiner1,
        &mut host_stub,
        &mut joiner1_stub,
        &mut host_states,
        &mut joiner1_states,
        &clock,
        PlayerHandle::new(0),
        &mut host_peer_joined,
        &mut host_disconnected,
    )?;
    let host_state_at_snap1 = host_states
        .get(&snapshot1.as_i32())
        .copied()
        .expect("host recorded a state at joiner #1's snapshot frame");
    assert_eq!(
        joiner1_stub.gs, host_state_at_snap1,
        "joiner #1's loaded state must byte-equal the host's state at the snapshot frame"
    );

    // Advance both in lockstep a few frames to confirm the join is live (and the
    // host's `status[1].last_frame` tracks joiner #1's contributed inputs).
    for i in 0..10_u32 {
        for _ in 0..3 {
            host.poll_remote_clients();
            for e in drain_events(&mut host) {
                if matches!(e, FortressEvent::PeerJoined { .. }) {
                    host_peer_joined = true;
                }
            }
            joiner1.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }
        if host.current_state() == SessionState::Running {
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                1000 + i,
                &mut host_states,
            )?;
        }
        if joiner1.current_state() == SessionState::Running {
            // NOTE: joiner #1 is the PREVIOUS occupant. The auto-timeout drop
            // BACKDATES to joiner #1's last-received frame, so its last-confirmed
            // input becomes the slot's frozen value that the activation-frame bug
            // would fold for joiner #2. We keep joiner #1's entire input stream
            // ALWAYS-EVEN (`2000 + 2*i`) so the frozen value is EVEN regardless of
            // which frame the backdate lands on, and joiner #2's stream ALWAYS-ODD
            // (see its NOTE) so a dropped activation-frame input flips StateStub's
            // parity — keeping this rejoin non-vacuous.
            advance_and_record(
                &mut joiner1,
                &mut joiner1_stub,
                PlayerHandle::new(1),
                2000 + 2 * i,
                &mut joiner1_states,
            )?;
        }
    }
    assert!(
        host_peer_joined,
        "host must emit PeerJoined for the first joiner"
    );
    let frame_at_silence = host.current_frame().as_i32();

    // ---- Joiner #1 goes SILENT; the witnessless timeout fails closed -------
    drop(joiner1);
    let mut witnessless_timeout = false;
    let mut timeout_events = Vec::new();
    // 2000ms timeout / 50ms poll = 40 polls; advance generously past it.
    for i in 0..120_u32 {
        host.poll_remote_clients();
        timeout_events.extend(drain_events(&mut host));
        host.add_local_input(PlayerHandle::new(0), StubInput { inp: 3000 + i })?;
        match host.advance_frame() {
            Ok(requests) => host_stub.handle_requests_recording(requests, &mut host_states),
            Err(FortressError::NotSynchronized) => {
                witnessless_timeout = true;
            },
            Err(err) => return Err(err),
        }
        timeout_events.extend(drain_events(&mut host));
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if witnessless_timeout {
            break;
        }
    }

    assert!(
        witnessless_timeout,
        "host must observe the witnessless disconnect timeout"
    );
    assert!(
        host.current_frame().as_i32() > frame_at_silence,
        "host must have advanced solo past silence frame {frame_at_silence}"
    );
    assert!(
        timeout_events
            .iter()
            .any(|event| matches!(event, FortressEvent::NetworkInterrupted { .. })),
        "the real protocol timeout must first emit NetworkInterrupted: {timeout_events:?}"
    );
    assert_eq!(host.current_state(), SessionState::Synchronizing);
    assert!(
        timeout_events.iter().all(|event| !matches!(
            event,
            FortressEvent::PeerDropped { .. } | FortressEvent::Disconnected { .. }
        )),
        "an uncertified timeout must not emit PeerDropped or Disconnected: {timeout_events:?}"
    );

    // Later polls cannot reopen the terminal session or re-arm its old slot.
    for _ in 0..8 {
        host.poll_remote_clients();
        let _ = drain_events(&mut host);
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        assert_eq!(host.current_state(), SessionState::Synchronizing);
    }

    Ok(())
}

// ============================================================================
// Negative (F13): an auto-timeout drop under `Halt` does NOT re-arm the slot
// ============================================================================

/// The fail-closed counterpart of [`witnessless_hot_join_timeout_fails_closed_without_rejoin`]:
/// a hot-join-serving host built with [`DisconnectBehavior::Halt`] (instead of
/// `ContinueWithout`) must NOT re-arm a slot whose peer auto-times-out, and must
/// halt into [`SessionState::Synchronizing`] instead.
///
/// This pins the **behavior clause** of the rearm gate in
/// `disconnect_player_with_policy`
/// (`behavior == DisconnectBehavior::ContinueWithout && ...`). The real
/// auto-timeout path funnels a silent peer's drop through that policy entry point
/// with `(behavior = self.disconnect_behavior, event_policy = Emit)` — see the
/// `Event::Disconnected` arm of `handle_event`, which the protocol's
/// disconnect-timeout (`UdpProtocol::poll`) drives. For a `Halt` session the
/// arguments are therefore `(Halt, Emit)`: the gate's `event_policy == Emit`
/// clause is *satisfied*, so ONLY the `behavior == ContinueWithout` clause keeps
/// the slot from being wrongly re-reserved. Deleting that clause (the
/// mutation-confirmed gap) re-arms the dropped endpoint and re-reserves its
/// handle even under `Halt`.
///
/// The re-arm is observable through the public API without touching the private
/// `reserved_slots`: a re-armed reserved slot is *skipped* by
/// `check_initial_sync`, so on the very next `poll_remote_clients` it would let a
/// halted host bounce back to `Running`. The correct (non-rearmed) behavior
/// leaves the dropped endpoint terminal (`Disconnected`) and the session pinned
/// in `Synchronizing` across every subsequent poll. This test asserts the
/// session reaches `Synchronizing` on the auto-drop and STAYS there — the
/// mutation flips the post-drop poll back to `Running` and fails this assertion.
///
/// The 2-machine (1 local + 1 remote/reserved) construction is permitted under
/// `Halt`: the `start_p2p_session` hot-join build guard gates on machine count
/// (`mesh_machines >= 3`), not on `disconnect_behavior`.
#[test]
fn auto_timeout_under_halt_with_hot_join_does_not_rearm_dropped_slot() -> Result<(), FortressError>
{
    // Arrange: a hot-join-serving host built with `Halt` (the F13 heterogeneous
    // policy: a Halt host that also serves hot-joins). Wired over a shared
    // `RoutingBus` so a real joiner can occupy the reserved slot and then go
    // silent — exactly the model auto-timeout test, but with `Halt`.
    let clock = TestClock::new();
    let bus = RoutingBus::new();
    let host_addr: std::net::SocketAddr = ([127, 0, 0, 1], 20031).into();
    let joiner_addr: std::net::SocketAddr = ([127, 0, 0, 1], 20032).into();

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_disconnect_behavior(DisconnectBehavior::Halt)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(bus.socket(host_addr))?;

    // A reserved slot does not gate sync, so the host runs solo immediately.
    host.poll_remote_clients();
    assert_eq!(host.current_state(), SessionState::Running);
    let _ = drain_events(&mut host);

    let mut host_stub = GameStub::new();
    let mut host_states: BTreeMap<i32, StateStub> = BTreeMap::new();
    let mut host_peer_joined = false;
    let mut host_disconnected = false;

    // Advance the host a few frames solo so a snapshot is available to serve.
    for i in 0..5_u32 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        advance_and_record(
            &mut host,
            &mut host_stub,
            PlayerHandle::new(0),
            10 + i,
            &mut host_states,
        )?;
    }

    // The joiner occupies the reserved slot via the real host-mediated flow.
    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(bus.socket(joiner_addr), host_addr)?;
    assert_eq!(joiner.current_state(), SessionState::HotJoining);

    let mut joiner_stub = GameStub::new();
    let mut joiner_states: BTreeMap<i32, StateStub> = BTreeMap::new();

    drive_until_joiner_loads_snapshot(
        &mut host,
        &mut joiner,
        &mut host_stub,
        &mut joiner_stub,
        &mut host_states,
        &mut joiner_states,
        &clock,
        PlayerHandle::new(0),
        &mut host_peer_joined,
        &mut host_disconnected,
    )?;

    // Advance both in lockstep a few frames so the join is genuinely live (the
    // host's `status[1]` tracks the joiner's contributed inputs). This makes the
    // subsequent auto-timeout a real backdated drop, not a no-op on a never-live
    // slot.
    for i in 0..10_u32 {
        for _ in 0..3 {
            host.poll_remote_clients();
            for e in drain_events(&mut host) {
                if matches!(e, FortressEvent::PeerJoined { .. }) {
                    host_peer_joined = true;
                }
            }
            joiner.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }
        if host.current_state() == SessionState::Running {
            advance_and_record(
                &mut host,
                &mut host_stub,
                PlayerHandle::new(0),
                1000 + i,
                &mut host_states,
            )?;
        }
        if joiner.current_state() == SessionState::Running {
            advance_and_record(
                &mut joiner,
                &mut joiner_stub,
                PlayerHandle::new(1),
                2000 + i,
                &mut joiner_states,
            )?;
        }
    }
    assert!(
        host_peer_joined,
        "host must emit PeerJoined for the joiner before it goes silent"
    );
    assert_eq!(
        host.current_state(),
        SessionState::Running,
        "host must be Running with the joiner live before the timeout"
    );
    let frame_at_silence = host.current_frame().as_i32();

    // Act: the joiner goes SILENT. Keep the host advancing solo while the clock
    // crosses the 2000ms disconnect timeout, driving the REAL auto-timeout
    // (`UdpProtocol::poll` emits `Event::Disconnected`, which `handle_event`
    // funnels into `disconnect_player_with_policy(Halt, Emit)`). NO real sleeps —
    // only deterministic `TestClock` advances.
    drop(joiner);

    // The Halt auto-drop is detected on the `advance_frame` call whose internal
    // poll crosses the timeout: that call applies the drop, fails closed into
    // `Synchronizing`, and returns `NotSynchronized` WITHOUT advancing. We match
    // that exact error (the established `peer_drop.rs` pattern) rather than
    // swallowing all errors; any other error is a genuine failure. While still
    // `Running` the host advances solo, opening the backdating gap that makes the
    // drop non-vacuous.
    let mut auto_dropped = false;
    // 2000ms timeout / 50ms poll = 40 polls; advance generously past it.
    for i in 0..120_u32 {
        for e in drain_events(&mut host) {
            if matches!(e, FortressEvent::Disconnected { .. }) {
                auto_dropped = true;
            }
        }
        host.add_local_input(PlayerHandle::new(0), StubInput { inp: 3000 + i })?;
        match host.advance_frame() {
            Ok(requests) => host_stub.handle_requests_recording(requests, &mut host_states),
            Err(FortressError::NotSynchronized) => {
                // The Halt drop fired during this call's internal poll.
                auto_dropped = true;
                break;
            },
            Err(err) => return Err(err),
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    }

    // Drain any trailing `Disconnected` emitted by the drop call.
    for e in drain_events(&mut host) {
        if matches!(e, FortressEvent::Disconnected { .. }) {
            auto_dropped = true;
        }
    }

    // Assert: the auto-timeout fired and the Halt session halted.
    assert!(
        auto_dropped,
        "host must auto-drop the silent joiner on the disconnect timeout (Disconnected / \
         NotSynchronized)"
    );
    // Non-vacuity: the host advanced solo past the silence frame, so the drop is a
    // genuine backdated auto-timeout (not a same-frame no-op).
    assert!(
        host.current_frame().as_i32() > frame_at_silence,
        "host must have advanced solo past the silence frame {frame_at_silence} (got {}), \
         so the auto-drop is a real backdated timeout",
        host.current_frame()
    );
    assert_eq!(
        host.current_state(),
        SessionState::Synchronizing,
        "a Halt auto-timeout drop must transition the session to Synchronizing"
    );

    // Assert (the discriminating, inverse-of-rearm check): the dropped slot was
    // NOT re-armed. A re-armed reserved slot is skipped by `check_initial_sync`,
    // so a halted host would bounce back to `Running` on the next poll. The
    // correct behavior leaves the endpoint terminal and the session pinned in
    // `Synchronizing` across every subsequent poll. (Deleting the
    // `behavior == ContinueWithout` clause of the rearm gate flips this to
    // `Running` and fails here.)
    for _ in 0..40 {
        host.poll_remote_clients();
        // The Halt host produces no further confirmed frames; only drain events.
        let _ = drain_events(&mut host);
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        assert_eq!(
            host.current_state(),
            SessionState::Synchronizing,
            "a Halt host whose peer auto-timed-out must STAY Synchronizing (the dropped \
             slot must not be re-armed); bouncing back to Running means the slot was \
             wrongly re-reserved"
        );
    }

    // Cross-check via the public state gate: a halted session rejects frame
    // advance. (Never swallow the result with `if let Ok(..)`; match the exact
    // expected error.)
    assert!(
        matches!(host.advance_frame(), Err(FortressError::NotSynchronized)),
        "a Halt-halted host must reject advance_frame with NotSynchronized"
    );

    Ok(())
}

// ============================================================================
// Negative (M1): a NON-serving host does not re-arm a dropped slot
// ============================================================================

/// A host built WITHOUT hot-join serving (`with_hot_join(true)` absent, no
/// `add_reserved_player`) must NOT re-reserve a slot it `remove_player`s, even
/// under [`DisconnectBehavior::ContinueWithout`]. A fresh `start_hot_join_session`
/// joiner attached at the dropped peer's address therefore can NEVER reach
/// `Running` / load a snapshot, and the host emits NO `PeerJoined`.
///
/// This pins the gate in `disconnect_player_with_policy`: the rearm path
/// (`rearm_dropped_slot_for_rejoin`) is strictly conditioned on
/// `self.hot_join.accept_hot_join`, and the host's serve loop
/// (`poll_hot_join_host`) only runs when that flag is set. A non-serving host's
/// dropped endpoint is left `Disconnected` (terminal, no reconnect edge) and its
/// handle is NOT in `reserved_slots`, so a returning peer is never served.
///
/// The setup is a real, fully-synchronized 2-player normal P2P session (over a
/// shared [`RoutingBus`] so the rejoiner can re-attach at the dropped address),
/// matching the `peer_drop.rs` `ContinueWithout` + `remove_player` pattern.
#[test]
fn accept_hot_join_false_dropped_slot_is_not_rejoinable() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let bus = RoutingBus::new();
    let host_addr: std::net::SocketAddr = ([127, 0, 0, 1], 20021).into();
    let peer_addr: std::net::SocketAddr = ([127, 0, 0, 1], 20022).into();

    // Host: NORMAL P2P (NO with_hot_join, NO reserved slot). ContinueWithout so
    // remove_player takes the graceful path — which must still NOT re-arm,
    // because the host does not serve hot-joins.
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_disconnect_behavior(DisconnectBehavior::ContinueWithout)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(peer_addr), PlayerHandle::new(1))?
        .start_p2p_session(bus.socket(host_addr))?;

    // A normal remote peer for handle 1, so the two genuinely synchronize.
    let mut peer = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_disconnect_behavior(DisconnectBehavior::ContinueWithout)
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_p2p_session(bus.socket(peer_addr))?;

    synchronize_sessions_deterministic(&mut host, &mut peer, &clock, &SyncConfig::default())
        .expect("the two normal P2P sessions must synchronize");
    drain_sync_events(&mut host, &mut peer);
    assert_eq!(host.current_state(), SessionState::Running);
    assert_eq!(peer.current_state(), SessionState::Running);

    // Run a few lockstep frames so handle 1 has confirmed inputs from the peer.
    let mut host_stub = GameStub::new();
    let mut peer_stub = GameStub::new();
    for i in 0..5_u32 {
        poll_with_advance(&mut host, &mut peer, &clock, 3);
        advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 10 + i)?;
        advance_session(&mut peer, &mut peer_stub, PlayerHandle::new(1), 20 + i)?;
    }

    // ---- Host gracefully drops the peer (NOT re-armed: host doesn't serve) --
    let _ = drain_events(&mut host);
    host.remove_player(PlayerHandle::new(1))?;
    let drop_events = drain_events(&mut host);
    assert!(
        drop_events
            .iter()
            .any(|e| matches!(e, FortressEvent::PeerDropped { handle, .. } if *handle == PlayerHandle::new(1))),
        "host must emit PeerDropped for the removed slot; got {drop_events:?}"
    );
    // The drop must NOT have produced a PeerJoined (sanity: nothing re-joined yet).
    assert!(
        !drop_events
            .iter()
            .any(|e| matches!(e, FortressEvent::PeerJoined { .. })),
        "dropping a slot must not emit PeerJoined; got {drop_events:?}"
    );

    // Free the address: drop the peer's socket-owning session.
    drop(peer);

    // Host advances solo a few frames with the slot now frozen/Disconnected.
    for _ in 0..6 {
        host.poll_remote_clients();
        let _ = drain_events(&mut host);
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if host.current_state() == SessionState::Running {
            advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 30)?;
        }
    }

    // ---- A fresh joiner tries to hot-join the SAME address ----------------
    // Because the host never re-reserved handle 1 (it does not serve hot-joins),
    // the host ignores the JoinRequest and never serves a snapshot. The joiner
    // must stay in HotJoining and never load a snapshot.
    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(bus.socket(peer_addr), host_addr)?;
    assert_eq!(joiner.current_state(), SessionState::HotJoining);

    let mut joiner_stub = GameStub::new();
    let mut host_peer_joined = false;
    let mut joiner_reached_running = false;
    let mut joiner_loaded_snapshot = false;

    // Bounded poll loop, generously sized (well past any sync/serve budget).
    for _ in 0..400 {
        host.poll_remote_clients();
        for e in drain_events(&mut host) {
            if matches!(e, FortressEvent::PeerJoined { .. }) {
                host_peer_joined = true;
            }
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if host.current_state() == SessionState::Running {
            advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 40)?;
        }

        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if joiner.current_state() == SessionState::Running {
            joiner_reached_running = true;
            // If it ever DID reach Running, a LoadGameState would prove a snapshot
            // was served — record it so the assertion message is precise.
            let requests = joiner.advance_frame()?;
            for request in &*requests {
                if matches!(request, FortressRequest::LoadGameState { .. }) {
                    joiner_loaded_snapshot = true;
                }
            }
            joiner_stub.handle_requests(requests);
            break;
        }
    }

    assert!(
        !joiner_reached_running,
        "a joiner must NOT reach Running against a non-serving host that did not re-reserve the slot"
    );
    assert!(
        !joiner_loaded_snapshot,
        "a non-serving host must never serve a snapshot to a returning joiner"
    );
    assert_eq!(
        joiner.current_state(),
        SessionState::HotJoining,
        "joiner must remain HotJoining forever against a non-serving host"
    );
    assert!(
        !host_peer_joined,
        "a non-serving host must NEVER emit PeerJoined for a returning joiner"
    );

    Ok(())
}

// ============================================================================
// Rejoin-twice (D): a re-armed slot can be re-joined more than once
// ============================================================================

/// A reserved hot-join slot survives MULTIPLE drop/rejoin cycles: join -> drop ->
/// rejoin -> drop-again -> rejoin-again, proving the re-arm path
/// (`rearm_dropped_slot_for_rejoin`) works repeatedly and is not a one-shot.
///
/// The headline assertions are a THIRD `PeerJoined` (the slot was filled a third
/// time: initial join + two rejoins) and byte-equal confirmed state after the
/// SECOND rejoin with no desync.
///
/// Parity discipline (StateStub folds inputs by parity): each occupant of the
/// slot must differ in parity from the frozen value left by the PREVIOUS
/// occupant at its activation frame, or a dropped activation-frame input would
/// be invisible. We alternate strictly: occupant #1 EVEN, occupant #2 ODD,
/// occupant #3 EVEN. The frozen value seen by occupant #2 is #1's last input
/// (EVEN) and by occupant #3 is #2's last input (ODD), so every rejoin's
/// activation-frame input has the opposite parity to its frozen value — keeping
/// each rejoin non-vacuous w.r.t. the reactivation activation-frame fix.
#[test]
fn dropped_slot_can_be_rejoined_repeatedly() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let bus = RoutingBus::new();
    let host_addr: std::net::SocketAddr = ([127, 0, 0, 1], 20031).into();
    let joiner_addr: std::net::SocketAddr = ([127, 0, 0, 1], 20032).into();

    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_disconnect_behavior(DisconnectBehavior::ContinueWithout)
        .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(bus.socket(host_addr))?;

    host.poll_remote_clients();
    assert_eq!(host.current_state(), SessionState::Running);
    let _ = drain_events(&mut host);

    let mut host_stub = GameStub::new();
    let mut host_states: BTreeMap<i32, StateStub> = BTreeMap::new();
    let mut peer_joined_count = 0_usize;
    let mut host_disconnected = false;

    // Advance the host ~5 frames solo so a snapshot is available to serve.
    for i in 0..5_u32 {
        host.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        advance_and_record(
            &mut host,
            &mut host_stub,
            PlayerHandle::new(0),
            10 + i,
            &mut host_states,
        )?;
    }
    assert!(host.current_frame().as_i32() >= 5);

    // Three successive occupants of the SAME reserved slot. The base input value
    // controls parity per the doc above: EVEN, ODD, EVEN. Each occupant feeds
    // `base + 2*i` (parity-preserving), so the whole stream keeps that parity.
    // The last occupant (#3) keeps a recording so we can byte-compare its
    // confirmed frames against the host after the SECOND rejoin.
    let occupant_bases: [u32; 3] = [2000, 5001, 8000]; // EVEN, ODD, EVEN

    let mut last_snapshot: Option<Frame> = None;

    for (cycle, &base) in occupant_bases.iter().enumerate() {
        let is_last = cycle == occupant_bases.len() - 1;
        let frame_before_join = host.current_frame().as_i32();

        // ---- Occupant `cycle` joins the (re-armed or build-time) slot --------
        let mut joiner = SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .with_num_players(2)?
            .with_desync_detection_mode(DesyncDetection::On { interval: 2 })
            .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
            .add_player(PlayerType::Local, PlayerHandle::new(1))?
            .start_hot_join_session(bus.socket(joiner_addr), host_addr)?;
        assert_eq!(joiner.current_state(), SessionState::HotJoining);

        let mut joiner_stub = GameStub::new();
        let mut joiner_states: BTreeMap<i32, StateStub> = BTreeMap::new();
        let mut this_join = false;

        let snapshot = drive_until_joiner_loads_snapshot(
            &mut host,
            &mut joiner,
            &mut host_stub,
            &mut joiner_stub,
            &mut host_states,
            &mut joiner_states,
            &clock,
            PlayerHandle::new(0),
            &mut this_join,
            &mut host_disconnected,
        )?;

        // Each rejoin (cycle > 0) must snapshot at/after the host's solo frame —
        // a genuine re-join, not a replay of an earlier one.
        if cycle > 0 {
            assert!(
                snapshot.as_i32() >= frame_before_join,
                "rejoin #{cycle} snapshot {snapshot:?} must be at/after the host's solo frame {frame_before_join}"
            );
        }

        let host_state_at_snap = host_states
            .get(&snapshot.as_i32())
            .copied()
            .expect("host recorded a state at the snapshot frame");
        assert_eq!(
            joiner_stub.gs, host_state_at_snap,
            "occupant #{cycle}'s loaded state must byte-equal the host's state at the snapshot frame"
        );

        // ---- Advance both in lockstep; track this occupant's PeerJoined ------
        for i in 0..15_u32 {
            for _ in 0..3 {
                host.poll_remote_clients();
                for e in drain_events(&mut host) {
                    if matches!(e, FortressEvent::PeerJoined { .. }) {
                        this_join = true;
                    }
                    if matches!(e, FortressEvent::Disconnected { .. }) {
                        host_disconnected = true;
                    }
                }
                joiner.poll_remote_clients();
                clock.advance(POLL_INTERVAL_DETERMINISTIC);
            }
            if host.current_state() == SessionState::Running {
                advance_and_record(
                    &mut host,
                    &mut host_stub,
                    PlayerHandle::new(0),
                    1000 + i,
                    &mut host_states,
                )?;
            }
            if joiner.current_state() == SessionState::Running {
                // Parity-controlled per the doc above: `base + 2*i` keeps `base`'s
                // parity so this occupant's whole input stream matches it.
                advance_and_record(
                    &mut joiner,
                    &mut joiner_stub,
                    PlayerHandle::new(1),
                    base + 2 * i,
                    &mut joiner_states,
                )?;
            }
        }

        // Pure-poll drain so the last in-flight inputs/checksums land.
        for _ in 0..40 {
            host.poll_remote_clients();
            for e in drain_events(&mut host) {
                if matches!(e, FortressEvent::PeerJoined { .. }) {
                    this_join = true;
                }
                if matches!(e, FortressEvent::Disconnected { .. }) {
                    host_disconnected = true;
                }
            }
            joiner.poll_remote_clients();
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
        }

        assert!(this_join, "host must emit PeerJoined for occupant #{cycle}");
        peer_joined_count += 1;

        if is_last {
            // Final occupant: assert the post-second-rejoin byte-equality and
            // desync gates while its session is still alive.
            last_snapshot = Some(snapshot);

            // No DesyncDetected on either side after the SECOND rejoin.
            let host_tail = drain_events(&mut host);
            let joiner_tail = drain_events(&mut joiner);
            assert!(
                !host_tail
                    .iter()
                    .any(|e| matches!(e, FortressEvent::DesyncDetected { .. })),
                "host must not detect a desync after the second rejoin; got {host_tail:?}"
            );
            assert!(
                !joiner_tail
                    .iter()
                    .any(|e| matches!(e, FortressEvent::DesyncDetected { .. })),
                "final joiner must not detect a desync after the second rejoin; got {joiner_tail:?}"
            );

            // Non-vacuous desync gate: both verified checksums past the snapshot.
            let host_verified = host
                .last_verified_frame()
                .expect("host must verify a checksum frame after the second rejoin");
            let joiner_verified = joiner
                .last_verified_frame()
                .expect("final joiner must verify a checksum frame after the second rejoin");
            assert!(
                host_verified.as_i32() > snapshot.as_i32(),
                "host must verify checksums past the second-rejoin snapshot; verified={host_verified:?}, snapshot={snapshot:?}"
            );
            assert!(
                joiner_verified.as_i32() > snapshot.as_i32(),
                "final joiner must verify checksums past the second-rejoin snapshot; verified={joiner_verified:?}, snapshot={snapshot:?}"
            );

            // CORRECTNESS GATE: confirmed frames at/after the snapshot must be
            // byte-equal across host and the final joiner.
            let min_confirmed = std::cmp::min(
                host.confirmed_frame().as_i32(),
                joiner.confirmed_frame().as_i32(),
            );
            assert!(
                min_confirmed > snapshot.as_i32(),
                "both peers should confirm past the second-rejoin snapshot; min_confirmed={min_confirmed}, snapshot={snapshot:?}"
            );
            let mut compared = 0;
            for (frame, host_state) in &host_states {
                if *frame < snapshot.as_i32() || *frame > min_confirmed {
                    continue;
                }
                if let Some(joiner_state) = joiner_states.get(frame) {
                    assert_eq!(
                        host_state, joiner_state,
                        "host and final joiner must byte-equal at confirmed frame {frame} after the second rejoin"
                    );
                    compared += 1;
                }
            }
            assert!(
                compared >= 5,
                "expected at least 5 overlapping confirmed frames after the second rejoin; got {compared}"
            );
        } else {
            // ---- Drop this occupant so the next cycle re-arms the slot -------
            let _ = drain_events(&mut host);
            host.remove_player(PlayerHandle::new(1))?;
            let drop_events = drain_events(&mut host);
            assert!(
                drop_events
                    .iter()
                    .any(|e| matches!(e, FortressEvent::PeerDropped { handle, .. } if *handle == PlayerHandle::new(1))),
                "host must emit PeerDropped when dropping occupant #{cycle}; got {drop_events:?}"
            );
            drop(joiner);

            // Host advances solo a few frames with the slot frozen again.
            for _ in 0..6 {
                host.poll_remote_clients();
                for e in drain_events(&mut host) {
                    if matches!(e, FortressEvent::Disconnected { .. }) {
                        host_disconnected = true;
                    }
                }
                clock.advance(POLL_INTERVAL_DETERMINISTIC);
                if host.current_state() == SessionState::Running {
                    advance_and_record(
                        &mut host,
                        &mut host_stub,
                        PlayerHandle::new(0),
                        3000,
                        &mut host_states,
                    )?;
                }
            }
        }
    }

    // THIRD PeerJoined overall: the slot was filled three times (initial + two
    // rejoins), proving the re-arm path is repeatable, not one-shot.
    assert_eq!(
        peer_joined_count, 3,
        "the slot must be joined three times (initial join + two rejoins)"
    );
    assert!(
        last_snapshot.is_some(),
        "the final occupant must have loaded a snapshot"
    );
    assert!(
        !host_disconnected,
        "host must NOT emit a spurious Disconnected across the repeated join/drop/rejoin lifecycle"
    );

    Ok(())
}

// ============================================================================
// Build-time guards: N>=3 hot-join meshes build when the N-peer requirements
// hold (S20 guard lift, chunk N5)
// ============================================================================
//
// N-peer (3+ machine) hot-join is supported end-to-end: the coordinator serves
// a paused snapshot, the survivor mesh agrees on the reactivation frame, and
// the joiner buffers-then-applies with bridge inputs. The builder no longer
// rejects N>=3 hot-join shapes outright; instead it enforces BUILD-TIME MIRRORS
// of the runtime serve gates (`try_open_npeer_serve` R2a/R2b) so an
// unservable configuration fails at build instead of stalling every join at
// runtime: a hot-join-serving host in an N>=3 mesh requires
// `SaveMode::EveryFrame`, zero input delay, and at least one local player; an
// N>=3 joiner requires `SaveMode::EveryFrame` (its rollback baseline is the
// bridged snapshot frame). These tests pin that the satisfying N>=3 shapes
// build, each violated mirror returns its own clear
// `InvalidRequestKind::NotSupported`, and 2-machine shapes are completely
// unaffected (the mirrors are scoped to `mesh_machines >= 3`).

/// A 2-machine hot-join host (one local + one reserved slot) must still
/// construct successfully (regression: the guard must not reject the shipped
/// 2-peer case).
#[test]
fn two_machine_hot_join_host_constructs_ok() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, _joiner_socket, _host_addr, joiner_addr) =
        crate::common::create_channel_pair();

    // A failure here propagates the real construction error rather than a
    // bare `is_ok()` assertion.
    let _session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    Ok(())
}

/// A 2-machine hot-join host built from one local + one *connected* remote with
/// `with_hot_join(true)` (the 2-peer reconnection shape, no reserved slot at
/// build time) must still construct.
#[test]
fn two_machine_hot_join_host_with_live_remote_constructs_ok() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, _remote_socket, _host_addr, remote_addr) =
        crate::common::create_channel_pair();

    // Propagate the real construction error on failure (no `is_ok()`).
    let _session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .start_p2p_session(host_socket)?;

    Ok(())
}

/// Couch co-op regression: a hot-join host where two *remote* player handles
/// share a single machine address counts as two machines (local + one remote
/// machine), not three -- so it must still construct even though three player
/// handles exist. This pins that the guard measures machines (addresses), not
/// handles.
#[test]
fn hot_join_host_with_two_handles_on_one_remote_machine_constructs_ok() -> Result<(), FortressError>
{
    let clock = TestClock::new();
    let (host_socket, _remote_socket, _host_addr, remote_addr) =
        crate::common::create_channel_pair();

    // num_players = 3: one local handle (0) plus two remote handles (1, 2) that
    // resolve to the SAME remote address -> exactly two distinct machines.
    // Propagate the real construction error on failure (no `is_ok()`).
    let _session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(3)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(2))?
        .start_p2p_session(host_socket)?;

    Ok(())
}

/// A 2-machine hot-join joiner (one local + one remote: the host) must still
/// construct successfully (regression for the shipped 2-peer joiner).
#[test]
fn two_machine_hot_join_joiner_constructs_ok() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (_host_socket, joiner_socket, host_addr, _joiner_addr) =
        crate::common::create_channel_pair();

    // Propagate the real construction error on failure (no `is_ok()`).
    let _session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    Ok(())
}

/// Binds the `operation` string out of a `NotSupported` build rejection,
/// panicking (with the actual result) on any other outcome.
#[track_caller]
fn expect_not_supported<S>(result: Result<S, FortressError>, what: &str) -> &'static str {
    match result {
        Err(FortressError::InvalidRequestStructured {
            kind: fortress_rollback::InvalidRequestKind::NotSupported { operation },
        }) => operation,
        Err(other) => panic!("{what} must be rejected with NotSupported; got {other:?}"),
        Ok(_) => panic!("{what} must be rejected with NotSupported; got Ok(session)"),
    }
}

/// A hot-join host in an N>=3 mesh (one local + one live remote + one reserved
/// future-joiner machine) now constructs through the public
/// `start_p2p_session` when the N-peer build requirements hold (the defaults:
/// `SaveMode::EveryFrame`, zero input delay, one local player). Pre-lift this
/// shape was rejected with the S20 `NotSupported` guard.
#[test]
fn three_machine_hot_join_host_constructs_ok() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, _s2, _s3, _host_addr, remote_addr, reserved_addr) =
        crate::common::create_channel_triple();

    // 1 local host + 1 live remote machine + 1 reserved (future-joiner) machine
    // = 3 machines. Propagate the real construction error on failure.
    let _session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(3)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .add_reserved_player(PlayerHandle::new(2), reserved_addr)?
        .start_p2p_session(host_socket)?;

    Ok(())
}

/// A hot-join host with two distinct *live* remote machines (and zero reserved
/// slots) is an N>=3 mesh counted from live remotes alone; with the build
/// requirements satisfied it now constructs (pre-lift: rejected).
#[test]
fn hot_join_host_with_two_live_remote_machines_constructs_ok() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, _s2, _s3, _host_addr, remote_addr_a, remote_addr_b) =
        crate::common::create_channel_triple();

    let _session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(3)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr_a), PlayerHandle::new(1))?
        .add_player(PlayerType::Remote(remote_addr_b), PlayerHandle::new(2))?
        .start_p2p_session(host_socket)?;

    Ok(())
}

/// A hot-join joiner that registers two distinct remote machines (an N>=3 mesh
/// joiner) now constructs through the public `start_hot_join_session` in the
/// N-peer joiner role (pre-lift: rejected with the S20 `NotSupported` guard).
#[test]
fn three_machine_hot_join_joiner_constructs_ok() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (_s1, joiner_socket, _s3, host_addr, _joiner_addr, other_survivor_addr) =
        crate::common::create_channel_triple();

    // The joiner registers BOTH surviving peers as remotes (host + one other)
    // plus its own local slot -> two distinct remote machines.
    let _session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(3)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(
            PlayerType::Remote(other_survivor_addr),
            PlayerHandle::new(1),
        )?
        .add_player(PlayerType::Local, PlayerHandle::new(2))?
        .start_hot_join_session(joiner_socket, host_addr)?;

    Ok(())
}

/// Build-time mirror of runtime serve gate R2a: a hot-join-serving host in an
/// N>=3 mesh without `SaveMode::EveryFrame` is rejected with a clear
/// `NotSupported` (at runtime, `try_open_npeer_serve` would refuse every join
/// request under any other save mode, so the join could never complete).
#[test]
fn npeer_host_without_every_frame_save_mode_is_rejected() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, _s2, _s3, _host_addr, remote_addr, reserved_addr) =
        crate::common::create_channel_triple();

    let result = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(3)?
        .with_save_mode(fortress_rollback::SaveMode::Sparse)
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .add_reserved_player(PlayerHandle::new(2), reserved_addr)?
        .start_p2p_session(host_socket);

    let operation = expect_not_supported(result, "an N>=3 hot-join host under SaveMode::Sparse");
    assert!(
        operation.contains("hot-join")
            && operation.contains("N>=3")
            && operation.contains("SaveMode::EveryFrame"),
        "rejection must come from the N>=3 save-mode mirror; got operation {operation:?}"
    );
    Ok(())
}

/// Build-time mirror of runtime serve gate R2b (the `S = L` identity): a
/// hot-join-serving host in an N>=3 mesh with non-zero input delay is rejected
/// (with delay `d > 0` the host's gossiped last-input frames run `d` ahead of
/// its simulation, so no snapshot frame could ever satisfy the runtime gate).
#[test]
fn npeer_host_with_nonzero_input_delay_is_rejected() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, _s2, _s3, _host_addr, remote_addr, reserved_addr) =
        crate::common::create_channel_triple();

    let result = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(3)?
        .with_input_delay(1)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .add_reserved_player(PlayerHandle::new(2), reserved_addr)?
        .start_p2p_session(host_socket);

    let operation = expect_not_supported(result, "an N>=3 hot-join host with input delay 1");
    assert!(
        operation.contains("hot-join")
            && operation.contains("N>=3")
            && operation.contains("input delay"),
        "rejection must come from the N>=3 input-delay mirror; got operation {operation:?}"
    );
    Ok(())
}

/// Build-time mirror of runtime serve gate R2b (the survivor cap): a
/// hot-join-serving host in an N>=3 mesh with no local player is rejected (a
/// coordinator with no local players gossips no last-input cap at all, so
/// nothing pins the survivors during the serve pause and the runtime gate
/// would refuse every join request).
#[test]
fn npeer_host_with_no_local_player_is_rejected() -> Result<(), FortressError> {
    // 1 local machine (this host, with zero local PLAYERS) + 2 distinct live
    // remote machines = an N>=3 mesh.
    let clock = TestClock::new();
    let (host_socket, _s2, _s3, _host_addr, remote_addr_a, remote_addr_b) =
        crate::common::create_channel_triple();

    let result = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Remote(remote_addr_a), PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr_b), PlayerHandle::new(1))?
        .start_p2p_session(host_socket);

    let operation = expect_not_supported(result, "an N>=3 hot-join host with no local player");
    assert!(
        operation.contains("hot-join")
            && operation.contains("N>=3")
            && operation.contains("local player"),
        "rejection must come from the N>=3 local-player mirror; got operation {operation:?}"
    );
    Ok(())
}

/// The N-peer JOINER role's save-mode requirement holds through the public
/// `start_hot_join_session`: an N>=3 joiner without `SaveMode::EveryFrame` is
/// rejected (its rollback baseline is the bridged snapshot frame; Sparse
/// reloads would replay the bridge frame from an unvalidated configuration).
#[test]
fn npeer_joiner_without_every_frame_save_mode_is_rejected() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (_s1, joiner_socket, _s3, host_addr, _joiner_addr, other_survivor_addr) =
        crate::common::create_channel_triple();

    let result = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(3)?
        .with_save_mode(fortress_rollback::SaveMode::Sparse)
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(
            PlayerType::Remote(other_survivor_addr),
            PlayerHandle::new(1),
        )?
        .add_player(PlayerType::Local, PlayerHandle::new(2))?
        .start_hot_join_session(joiner_socket, host_addr);

    let operation = expect_not_supported(result, "an N>=3 hot-join joiner under SaveMode::Sparse");
    assert!(
        operation.contains("hot-join") || operation.contains("hot_join"),
        "rejection must come from the joiner save-mode gate; got operation {operation:?}"
    );
    assert!(
        operation.contains("SaveMode::EveryFrame"),
        "rejection must name the SaveMode::EveryFrame requirement; got operation {operation:?}"
    );
    Ok(())
}

/// Mirror scoping (2-machine shapes unaffected): a 2-machine hot-join host
/// under `SaveMode::Sparse` still constructs — the save-mode mirror applies
/// only to N>=3 meshes (the shipped 2-peer serve reads `last_saved_frame`
/// directly and has no `S = L` identity to protect).
#[test]
fn two_machine_hot_join_host_sparse_save_mode_still_constructs() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, _joiner_socket, _host_addr, joiner_addr) =
        crate::common::create_channel_pair();

    let _session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_save_mode(fortress_rollback::SaveMode::Sparse)
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    Ok(())
}

/// Mirror scoping (2-machine shapes unaffected): a 2-machine hot-join host
/// with non-zero input delay still constructs — only the N>=3 serve requires
/// the zero-delay `S = L` identity.
#[test]
fn two_machine_hot_join_host_with_input_delay_still_constructs() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, _joiner_socket, _host_addr, joiner_addr) =
        crate::common::create_channel_pair();

    let _session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_input_delay(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;

    Ok(())
}

/// #1186: a joiner sends input for exactly one player, so a reserved slot cannot share its
/// address with another player. A spectator at that address has its own endpoint and is fine.
#[test]
fn a_reserved_slot_that_shares_its_address_is_rejected() -> Result<(), FortressError> {
    type Setup = fn(
        SessionBuilder<StubConfig>,
        std::net::SocketAddr,
    ) -> Result<SessionBuilder<StubConfig>, FortressError>;
    let cases: [(&str, bool, Setup); 3] = [
        ("a live player", false, |builder, addr| {
            builder.add_player(PlayerType::Remote(addr), PlayerHandle::new(2))
        }),
        ("another reserved slot", false, |builder, addr| {
            builder.add_reserved_player(PlayerHandle::new(2), addr)
        }),
        ("a spectator", true, |builder, addr| {
            builder
                .add_player(PlayerType::Local, PlayerHandle::new(2))?
                .add_player(PlayerType::Spectator(addr), PlayerHandle::new(3))
        }),
    ];
    for (name, accepted, setup) in cases {
        let clock = TestClock::new();
        let (host_socket, _remote_socket, _host_addr, remote_addr) =
            crate::common::create_channel_pair();
        let builder = SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .with_num_players(3)?
            .add_player(PlayerType::Local, PlayerHandle::new(0))?
            .add_reserved_player(PlayerHandle::new(1), remote_addr)?;
        let result = setup(builder, remote_addr)?.start_p2p_session(host_socket);
        match result {
            Ok(_) => assert!(accepted, "{name}: must be rejected"),
            Err(FortressError::InvalidRequestStructured {
                kind: fortress_rollback::InvalidRequestKind::NotSupported { operation },
            }) => {
                assert!(!accepted, "{name}: {operation}");
                assert!(operation.contains("own address"), "{name}: {operation}");
            },
            Err(error) => panic!("{name}: unexpected error {error}"),
        }
    }
    Ok(())
}

/// Mirror scoping measures MACHINES, not handles: two remote handles sharing
/// one machine address plus a local player is a 2-machine mesh, so even under
/// `SaveMode::Sparse` (which an N>=3 mesh would reject) it still constructs.
#[test]
fn hot_join_host_couch_coop_sparse_still_constructs() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, _remote_socket, _host_addr, remote_addr) =
        crate::common::create_channel_pair();

    let _session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(3)?
        .with_save_mode(fortress_rollback::SaveMode::Sparse)
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(2))?
        .start_p2p_session(host_socket)?;

    Ok(())
}

/// Mirror scoping (2-machine shapes unaffected): a hot-join-serving build with
/// ZERO local players and ONE remote machine (this machine + both remote
/// handles couch-co-op on one address = 2 machines) still constructs — the
/// local-player mirror applies only to N>=3 meshes (`npeer_host_with_no_local_player_is_rejected`
/// pins the same shape at 2 remote machines, where the mirror fires).
#[test]
fn two_machine_hot_join_host_with_no_local_player_still_constructs() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, _remote_socket, _host_addr, remote_addr) =
        crate::common::create_channel_pair();

    let _session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
        .start_p2p_session(host_socket)?;

    Ok(())
}

/// A 2-machine hot-join host that ALSO registers a spectator must still
/// construct: spectators are observers, not mesh peers, so they are not counted
/// toward the N>=3 mesh guard. Without this exclusion, `1 local + 1 reserved +
/// 1 spectator` would be miscounted as 3 machines and wrongly rejected.
#[test]
fn hot_join_host_with_spectator_constructs_ok() -> Result<(), FortressError> {
    // Arrange: num_players = 2 (local handle 0 + reserved handle 1) -> exactly
    // 2 machines, plus a spectator at a third distinct address. A spectator
    // handle must be `>= num_players`, so handle 2 is valid here.
    let clock = TestClock::new();
    let (host_socket, _s2, _s3, _host_addr, reserved_addr, spectator_addr) =
        crate::common::create_channel_triple();

    // Act + Assert: construction succeeds (propagate the real error on failure).
    let _session = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), reserved_addr)?
        .add_player(PlayerType::Spectator(spectator_addr), PlayerHandle::new(2))?
        .start_p2p_session(host_socket)?;

    Ok(())
}

/// #981: a joiner holds no inputs below its activation frame, and a `Replay`
/// plays from frame 0, so recording on a joiner used to fill every earlier
/// frame with placeholder inputs (`skipped_frames` equal to the activation
/// frame, one violation each). Both joiner roles now refuse recording at build
/// time.
#[test]
fn recording_hot_join_joiner_is_rejected_at_build_time() -> Result<(), FortressError> {
    let clock = TestClock::new();

    // 2-peer joiner.
    let (_host_socket, joiner_socket, host_addr, _joiner_addr) =
        crate::common::create_channel_pair();
    let two_peer = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_recording(true)
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr);
    let operation = expect_not_supported(two_peer, "a recording 2-peer joiner");
    assert!(
        operation.contains("replay recording"),
        "rejection must come from the recording guard; got {operation:?}"
    );

    // N-peer joiner (two distinct remote machines).
    let (_s1, joiner_socket, _s3, host_addr, _joiner_addr, other_survivor_addr) =
        crate::common::create_channel_triple();
    let npeer = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(3)?
        .with_recording(true)
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(
            PlayerType::Remote(other_survivor_addr),
            PlayerHandle::new(1),
        )?
        .add_player(PlayerType::Local, PlayerHandle::new(2))?
        .start_hot_join_session(joiner_socket, host_addr);
    let operation = expect_not_supported(npeer, "a recording N-peer joiner");
    assert!(
        operation.contains("replay recording"),
        "rejection must come from the recording guard; got {operation:?}"
    );

    Ok(())
}

/// #981 companion: the peer that records a hot-joined session is one that ran
/// from frame 0. A recording 2-peer host that serves a join keeps a gap-free
/// replay across the pause and the joiner's activation.
#[test]
fn recording_host_keeps_every_frame_across_a_hot_join() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, host_addr, joiner_addr) = crate::common::create_channel_pair();
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_recording(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .start_p2p_session(host_socket)?;
    let mut host_stub = GameStub::new();
    for _ in 0..40 {
        host.poll_remote_clients();
        advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 7)?;
    }

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
        .add_player(PlayerType::Local, PlayerHandle::new(1))?
        .start_hot_join_session(joiner_socket, host_addr)?;
    let mut joiner_stub = GameStub::new();
    let mut joiner_frames = 0;
    for _ in 0..400 {
        host.poll_remote_clients();
        // The host pauses (`NotSynchronized`) while it serves the snapshot.
        match advance_session(&mut host, &mut host_stub, PlayerHandle::new(0), 7) {
            Ok(()) | Err(FortressError::NotSynchronized | FortressError::PredictionThreshold) => {},
            Err(e) => return Err(e),
        }
        joiner.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if joiner.current_state() == SessionState::Running {
            match advance_session(&mut joiner, &mut joiner_stub, PlayerHandle::new(1), 3) {
                Ok(()) => joiner_frames += 1,
                Err(FortressError::PredictionThreshold) => {},
                Err(e) => return Err(e),
            }
            if joiner_frames >= 10 {
                break;
            }
        }
    }
    assert_eq!(
        joiner_frames, 10,
        "the joiner must run 10 frames after joining"
    );

    let replay = host.take_replay()?;
    assert!(
        replay.metadata.total_frames > 40,
        "the host's replay must reach past the join: {:?}",
        replay.metadata
    );
    assert_eq!(
        replay.metadata.skipped_frames, 0,
        "a host that ran from frame 0 records every frame across the join: {:?}",
        replay.metadata
    );
    Ok(())
}

/// Handles `requests` against `stub`, recording slot 1's `(value, status)` per
/// simulated frame. A rollback re-simulation re-keys the same frame, so the
/// last write per frame is that frame's post-rollback input.
fn record_slot_one(
    stub: &mut GameStub,
    requests: fortress_rollback::RequestVec<StubConfig>,
    slot: &mut BTreeMap<i32, (u32, InputStatus)>,
) {
    for request in requests {
        match request {
            FortressRequest::LoadGameState { cell, .. } => {
                stub.gs = cell.load().expect("load cell");
            },
            FortressRequest::SaveGameState { cell, frame } => {
                let checksum = crate::common::calculate_hash(&stub.gs);
                cell.save(frame, Some(stub.gs), Some(checksum as u128));
            },
            FortressRequest::AdvanceFrame { inputs } => {
                let simulated = stub.gs.frame;
                if let Some(&(input, status)) = inputs.get(1) {
                    slot.insert(simulated, (input.inp, status));
                }
                stub.gs.advance_frame_pub(inputs);
            },
        }
    }
}

struct SpectatedJoin {
    /// The host's frame when it reported `PeerJoined`.
    joined_at: Frame,
    host_confirmed: Frame,
    host_slot: BTreeMap<i32, (u32, InputStatus)>,
    spectator_slot: BTreeMap<i32, (u32, InputStatus)>,
    /// Slot 1 per frame as the host's public `confirmed_inputs_for_frame`
    /// returned it the first time `confirmed_frame()` reported the frame.
    public_confirmed_slot: BTreeMap<i32, u32>,
    /// Slot 1 per frame in the host's replay.
    replay_slot: Vec<u32>,
    replay_skipped_frames: usize,
    host_violations: Vec<String>,
}

/// A 2-peer host with input delay `host_delay`, a reserved slot 1 and a
/// spectator runs solo, then a joiner with input delay `joiner_delay` takes the
/// slot and plays odd values (the reserved slot's frozen value is the default,
/// even `0`). Returns slot 1 as the host finally simulated it and as the
/// spectator played it.
fn run_spectated_two_peer_join(
    host_delay: usize,
    joiner_delay: usize,
    save_mode: fortress_rollback::SaveMode,
    take_replay_at: Option<i32>,
) -> Result<SpectatedJoin, FortressError> {
    run_spectated_two_peer_join_at(12, host_delay, joiner_delay, save_mode, take_replay_at)
}

/// [`run_spectated_two_peer_join`], with the joiner built once the host
/// reaches `join_at`.
fn run_spectated_two_peer_join_at(
    join_at: i32,
    host_delay: usize,
    joiner_delay: usize,
    save_mode: fortress_rollback::SaveMode,
    take_replay_at: Option<i32>,
) -> Result<SpectatedJoin, FortressError> {
    let clock = TestClock::new();
    let (host_socket, joiner_socket, spectator_socket, host_addr, joiner_addr, spectator_addr) =
        crate::common::create_channel_triple();
    let observer = Arc::new(CollectingObserver::new());
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_violation_observer(observer.clone())
        .with_num_players(2)?
        .with_input_delay(host_delay)?
        .with_save_mode(save_mode)
        .with_recording(true)
        .with_hot_join(true)
        .add_player(PlayerType::Local, PlayerHandle::new(0))?
        .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
        .add_player(PlayerType::Spectator(spectator_addr), PlayerHandle::new(2))?
        .start_p2p_session(host_socket)?;
    let mut spectator = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .start_spectator_session(host_addr, spectator_socket)
        .expect("spectator session starts");

    let mut host_stub = GameStub::new();
    let mut spectator_stub = GameStub::new();
    let mut host_slot = BTreeMap::new();
    let mut spectator_slot = BTreeMap::new();
    let mut joiner: Option<P2PSession<StubConfig>> = None;
    let mut joiner_stub = GameStub::new();
    let mut joiner_socket = Some(joiner_socket);
    let mut joined_at = None;
    let mut early_replay = None;
    let mut public_confirmed_slot = BTreeMap::new();
    let mut public_confirmed_through = Frame::NULL;
    let mut step = 0_u32;
    for _ in 0..900 {
        step += 1;
        host.poll_remote_clients();
        for event in drain_events(&mut host) {
            if let FortressEvent::PeerJoined { .. } = event {
                joined_at.get_or_insert(host.current_frame());
            }
        }
        spectator.poll_remote_clients();
        if let Some(joiner) = joiner.as_mut() {
            joiner.poll_remote_clients();
            let _ = drain_events(joiner);
        }
        clock.advance(POLL_INTERVAL_DETERMINISTIC);

        if host.current_state() == SessionState::Running {
            let value = 10 + 2 * (step % 5);
            match host.add_local_input(PlayerHandle::new(0), StubInput { inp: value }) {
                Ok(()) => match host.advance_frame() {
                    Ok(requests) => record_slot_one(&mut host_stub, requests, &mut host_slot),
                    Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {},
                    Err(other) => return Err(other),
                },
                Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {},
                Err(other) => return Err(other),
            }
        }
        // What an application reading the public accessors treats as final.
        let reported = host.confirmed_frame();
        while public_confirmed_through < reported {
            public_confirmed_through = public_confirmed_through.saturating_next();
            let inputs = host.confirmed_inputs_for_frame(public_confirmed_through)?;
            public_confirmed_slot.insert(public_confirmed_through.as_i32(), inputs[1].inp);
        }
        if spectator.current_state() == SessionState::Running {
            match spectator.advance_frame() {
                Ok(requests) => {
                    record_slot_one(&mut spectator_stub, requests, &mut spectator_slot);
                },
                Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {},
                Err(other) => return Err(other),
            }
        }
        if let Some(take_at) = take_replay_at {
            if early_replay.is_none() && host.current_frame().as_i32() >= take_at {
                early_replay = Some(host.take_replay()?);
            }
        }
        if joiner.is_none() && host.current_frame().as_i32() >= join_at {
            joiner = Some(
                SessionBuilder::<StubConfig>::new()
                    .with_protocol_config(protocol_config(&clock))
                    .with_num_players(2)?
                    .with_input_delay(joiner_delay)?
                    .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
                    .add_player(PlayerType::Local, PlayerHandle::new(1))?
                    .start_hot_join_session(
                        joiner_socket.take().expect("one joiner socket"),
                        host_addr,
                    )?,
            );
        }
        if let Some(joiner) = joiner.as_mut() {
            if joiner.current_state() == SessionState::Running {
                let value = 2001 + 2 * step;
                match joiner.add_local_input(PlayerHandle::new(1), StubInput { inp: value }) {
                    Ok(()) => match joiner.advance_frame() {
                        Ok(requests) => joiner_stub.handle_requests(requests),
                        Err(
                            FortressError::PredictionThreshold | FortressError::NotSynchronized,
                        ) => {},
                        Err(other) => return Err(other),
                    },
                    Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {},
                    Err(other) => return Err(other),
                }
            }
        }
    }
    let host_confirmed = host.confirmed_frame();
    let replay = match early_replay {
        Some(replay) => replay,
        None => host.take_replay()?,
    };
    Ok(SpectatedJoin {
        joined_at: joined_at.expect("the join commits"),
        host_confirmed,
        host_slot,
        spectator_slot,
        public_confirmed_slot,
        replay_slot: replay.frames.iter().map(|inputs| inputs[1].inp).collect(),
        replay_skipped_frames: replay.metadata.skipped_frames,
        host_violations: observer
            .violations()
            .iter()
            .map(|violation| violation.message.clone())
            .collect(),
    })
}

/// #1037: a spectator and the replay must carry slot 1 exactly as the players
/// finally simulated it across a 2-peer hot-join. The serve activates at
/// `F = last_saved_frame`, and the confirmation fold (which excludes the
/// reserved slot) ran past it by the input delay, and further under sparse
/// saving, where `last_saved_frame` trails the current frame. Those frames went
/// out with the frozen value, labelled disconnected, while the players
/// re-simulated them with the joiner's inputs.
#[test]
fn spectator_stream_matches_the_players_across_a_two_peer_join_with_input_delay(
) -> Result<(), FortressError> {
    use fortress_rollback::SaveMode;
    // The last column takes the replay mid-session, just before the join
    // activates: `take_replay` leaves the session running, so frames it
    // exports must already be final.
    for (host_delay, save_mode, take_replay_at) in [
        (0, SaveMode::EveryFrame, None),
        (1, SaveMode::EveryFrame, None),
        (2, SaveMode::EveryFrame, None),
        (3, SaveMode::EveryFrame, None),
        (0, SaveMode::Sparse, None),
        (2, SaveMode::Sparse, None),
        (2, SaveMode::EveryFrame, Some(17)),
        (0, SaveMode::Sparse, Some(17)),
        (2, SaveMode::Sparse, Some(17)),
    ] {
        let case =
            format!("host delay {host_delay}, {save_mode:?}, replay taken at {take_replay_at:?}");
        // A joiner must run with input delay 0.
        let run = run_spectated_two_peer_join(host_delay, 0, save_mode, take_replay_at)?;
        let confirmed = run.host_confirmed.as_i32();
        let played: Vec<i32> = run.spectator_slot.keys().copied().collect();
        assert_eq!(
            played,
            (0..i32::try_from(played.len()).expect("fits")).collect::<Vec<_>>(),
            "{case}: the spectator plays every frame once, in order"
        );
        assert!(
            played
                .iter()
                .any(|frame| *frame > run.joined_at.as_i32() + 8),
            "{case}: the comparison reaches past the activation window"
        );
        let spectator_mismatches: Vec<_> = played
            .iter()
            .filter(|frame| **frame < confirmed)
            .filter_map(|frame| {
                let host = run.host_slot.get(frame).copied();
                let spectator = run.spectator_slot.get(frame).copied();
                (host.map(|(value, _)| value) != spectator.map(|(value, _)| value))
                    .then_some((*frame, host, spectator))
            })
            .collect();
        assert!(
            spectator_mismatches.is_empty(),
            "{case}: the spectator played slot 1 differently from the players \
             (frame, players, spectator): {spectator_mismatches:?}"
        );
        // The replay is a contiguous prefix by construction; it must not be
        // empty or stop short. An export after the join reaches past the
        // activation window. One taken at frame 17 holds the frames that were
        // final then: every frame below the host's frame 12, when the joiner
        // was built, and nothing from the activation frame on.
        let replay_len = i32::try_from(run.replay_slot.len()).expect("fits");
        if take_replay_at.is_none() {
            assert!(
                replay_len > run.joined_at.as_i32() + 8,
                "{case}: the replay reaches past the activation window ({replay_len} frames)"
            );
        } else {
            assert!(
                (12..run.joined_at.as_i32()).contains(&replay_len),
                "{case}: the early replay holds the frames final at extraction ({replay_len} frames)"
            );
        }
        let replay_mismatches: Vec<_> = run
            .replay_slot
            .iter()
            .enumerate()
            .filter_map(|(frame, value)| {
                let frame = i32::try_from(frame).expect("fits");
                let host = run.host_slot.get(&frame)?.0;
                (frame < confirmed && host != *value).then_some((frame, host, *value))
            })
            .collect();
        assert!(
            replay_mismatches.is_empty(),
            "{case}: the replay recorded slot 1 differently from the players \
             (frame, players, replay): {replay_mismatches:?}"
        );
        assert_eq!(
            run.replay_skipped_frames, 0,
            "{case}: the replay records every frame"
        );
        assert!(
            run.host_violations.is_empty(),
            "{case}: {:?}",
            run.host_violations
        );
    }
    Ok(())
}

/// #1046: the host's public `confirmed_frame()` and `confirmed_inputs_for_frame`
/// must not report a frame as confirmed that a 2-peer join later re-simulates.
/// The confirmation fold excludes the reserved slot, so it ran past the frame a
/// serve activates at (`F = last_saved_frame`) by the input delay, and further
/// under sparse saving. An application treating those frames as final saw
/// slot 1 change from the frozen value to the joiner's inputs.
#[test]
fn public_confirmed_inputs_stay_final_across_a_two_peer_join() -> Result<(), FortressError> {
    use fortress_rollback::SaveMode;
    for (host_delay, save_mode) in [
        (0, SaveMode::EveryFrame),
        (2, SaveMode::EveryFrame),
        (0, SaveMode::Sparse),
        (2, SaveMode::Sparse),
    ] {
        let case = format!("host delay {host_delay}, {save_mode:?}");
        let run = run_spectated_two_peer_join(host_delay, 0, save_mode, None)?;
        assert!(
            run.public_confirmed_slot
                .keys()
                .any(|frame| *frame > run.joined_at.as_i32() + 8),
            "{case}: the public confirmed prefix reaches past the activation window"
        );
        let changed: Vec<_> = run
            .public_confirmed_slot
            .iter()
            .filter_map(|(frame, reported)| {
                let simulated = run.host_slot.get(frame)?.0;
                (simulated != *reported).then_some((*frame, *reported, simulated))
            })
            .collect();
        assert!(
            changed.is_empty(),
            "{case}: frames reported confirmed changed after the join \
             (frame, reported, finally simulated): {changed:?}"
        );
    }
    Ok(())
}

/// Advances `session` once with `value` for `handle` when it runs, recording
/// slot 1 per simulated frame.
fn advance_recording_slot_one(
    session: &mut P2PSession<StubConfig>,
    handle: usize,
    value: u32,
    stub: &mut GameStub,
    slot: &mut BTreeMap<i32, (u32, InputStatus)>,
) -> Result<(), FortressError> {
    if session.current_state() != SessionState::Running {
        return Ok(());
    }
    match session.add_local_input(PlayerHandle::new(handle), StubInput { inp: value }) {
        Ok(()) => match session.advance_frame() {
            Ok(requests) => record_slot_one(stub, requests, slot),
            Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {},
            Err(other) => return Err(other),
        },
        Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {},
        Err(other) => return Err(other),
    }
    Ok(())
}

/// #1037: after a graceful drop, the slot is reserved again and a new joiner
/// can take it. Under sparse saving the last saved frame can sit at or below
/// the departed player's last frame, and a serve activating there used to
/// replace that player's confirmed inputs with the new joiner's, so frames the
/// host had already streamed and recorded changed under the players.
#[test]
fn a_rejoin_after_a_graceful_drop_keeps_the_departed_players_frames() -> Result<(), FortressError> {
    use fortress_rollback::SaveMode;
    for (host_delay, save_mode) in [
        (1, SaveMode::Sparse),
        (2, SaveMode::Sparse),
        (2, SaveMode::EveryFrame),
    ] {
        let case = format!("host delay {host_delay}, {save_mode:?}");
        let clock = TestClock::new();
        let bus = RoutingBus::new();
        let host_addr: std::net::SocketAddr = ([127, 0, 0, 1], 21001).into();
        let joiner_addr: std::net::SocketAddr = ([127, 0, 0, 1], 21002).into();
        let spectator_addr: std::net::SocketAddr = ([127, 0, 0, 1], 21003).into();
        let joiner_builder = || -> Result<SessionBuilder<StubConfig>, FortressError> {
            SessionBuilder::<StubConfig>::new()
                .with_protocol_config(protocol_config(&clock))
                .with_num_players(2)?
                .add_player(PlayerType::Remote(host_addr), PlayerHandle::new(0))?
                .add_player(PlayerType::Local, PlayerHandle::new(1))
        };
        let mut host = SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .with_num_players(2)?
            .with_input_delay(host_delay)?
            .with_save_mode(save_mode)
            .with_recording(true)
            .with_hot_join(true)
            .with_disconnect_behavior(DisconnectBehavior::ContinueWithout)
            .add_player(PlayerType::Local, PlayerHandle::new(0))?
            .add_reserved_player(PlayerHandle::new(1), joiner_addr)?
            .add_player(PlayerType::Spectator(spectator_addr), PlayerHandle::new(2))?
            .start_p2p_session(bus.socket(host_addr))?;
        let mut spectator = SessionBuilder::<StubConfig>::new()
            .with_protocol_config(protocol_config(&clock))
            .with_num_players(2)?
            .start_spectator_session(host_addr, bus.socket(spectator_addr))
            .expect("spectator session starts");
        let mut host_stub = GameStub::new();
        let mut spectator_stub = GameStub::new();
        let mut joiner_stub = GameStub::new();
        let mut host_slot = BTreeMap::new();
        let mut spectator_slot = BTreeMap::new();
        let mut joiner_slot = BTreeMap::new();
        let mut joiner: Option<P2PSession<StubConfig>> = None;
        // 0 solo, 1 first joiner running, 2 rejoining, 3 second joiner running.
        let mut phase = 0;
        let mut deferred_before_rejoin = None;
        let mut rejoined_at = None;
        for step in 1..=1500_u32 {
            host.poll_remote_clients();
            for event in drain_events(&mut host) {
                if let FortressEvent::PeerJoined { .. } = event {
                    if phase == 2 {
                        rejoined_at = Some(host.current_frame().as_i32());
                    }
                    phase = if phase == 2 { 3 } else { 1 };
                }
            }
            spectator.poll_remote_clients();
            if let Some(joiner) = joiner.as_mut() {
                joiner.poll_remote_clients();
                let _ = drain_events(joiner);
            }
            clock.advance(POLL_INTERVAL_DETERMINISTIC);
            advance_recording_slot_one(
                &mut host,
                0,
                10 + 2 * (step % 5),
                &mut host_stub,
                &mut host_slot,
            )?;
            if spectator.current_state() == SessionState::Running {
                match spectator.advance_frame() {
                    Ok(requests) => {
                        record_slot_one(&mut spectator_stub, requests, &mut spectator_slot);
                    },
                    Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {},
                    Err(other) => return Err(other),
                }
            }
            if phase == 0 && joiner.is_none() && host.current_frame().as_i32() >= 12 {
                joiner = Some(
                    joiner_builder()?.start_hot_join_session(bus.socket(joiner_addr), host_addr)?,
                );
            }
            // The two joiners play values of opposite parity.
            let value = if phase <= 1 {
                1000 + 2 * step
            } else {
                3001 + 2 * step
            };
            if let Some(joiner) = joiner.as_mut() {
                advance_recording_slot_one(joiner, 1, value, &mut joiner_stub, &mut joiner_slot)?;
            }
            if phase == 1 && host.current_frame().as_i32() >= 60 {
                host.remove_player(PlayerHandle::new(1))?;
                let _ = drain_events(&mut host);
                drop(joiner.take());
                joiner = Some(
                    joiner_builder()?.start_hot_join_session(bus.socket(joiner_addr), host_addr)?,
                );
                joiner_stub = GameStub::new();
                deferred_before_rejoin = Some(host.metrics().hot_join_serves_deferred);
                phase = 2;
            }
        }
        assert_eq!(phase, 3, "{case}: the second joiner takes the slot");
        let deferred_before_rejoin =
            deferred_before_rejoin.expect("the rejoin started, so the count was read");
        assert_eq!(
            deferred_before_rejoin, 0,
            "{case}: a never-occupied slot's first join is served at once"
        );
        // Sparse saving leaves the last saved frame at or below the departed
        // player's last frame for a while, and the host reports each serve it
        // holds back; saving every frame never has to.
        let deferred = host.metrics().hot_join_serves_deferred - deferred_before_rejoin;
        if save_mode == SaveMode::Sparse {
            assert!(
                deferred > 0,
                "{case}: the held-back rejoin serve is reported"
            );
        } else {
            assert_eq!(deferred, 0, "{case}: nothing to hold back");
        }
        let confirmed = host.confirmed_frame().as_i32();
        // Both outputs must be contiguous and reach past the rejoin, or an
        // empty or stalled one would pass the comparisons below.
        let rejoined_at = rejoined_at.expect("phase 3 records the rejoin frame");
        let played: Vec<i32> = spectator_slot.keys().copied().collect();
        assert_eq!(
            played,
            (0..i32::try_from(played.len()).expect("fits")).collect::<Vec<_>>(),
            "{case}: the spectator plays every frame once, in order"
        );
        assert!(
            played.last().is_some_and(|last| *last > rejoined_at + 8),
            "{case}: the spectator plays past the rejoin at {rejoined_at}"
        );
        let spectator_mismatches: Vec<_> = spectator_slot
            .keys()
            .filter(|frame| **frame < confirmed)
            .filter_map(|frame| {
                let players = host_slot.get(frame).map(|(value, _)| *value);
                let spectator = spectator_slot.get(frame).map(|(value, _)| *value);
                (players != spectator).then_some((*frame, players, spectator))
            })
            .collect();
        assert!(
            spectator_mismatches.is_empty(),
            "{case}: (frame, players, spectator): {spectator_mismatches:?}"
        );
        let replay = host.take_replay()?;
        assert!(
            i32::try_from(replay.frames.len()).expect("fits") > rejoined_at + 8,
            "{case}: the replay reaches past the rejoin at {rejoined_at}"
        );
        assert_eq!(
            replay.metadata.skipped_frames, 0,
            "{case}: the replay records every frame"
        );
        let replay_mismatches: Vec<_> = replay
            .frames
            .iter()
            .enumerate()
            .filter_map(|(frame, inputs)| {
                let frame = i32::try_from(frame).expect("fits");
                let players = host_slot.get(&frame)?.0;
                (frame < confirmed && players != inputs[1].inp).then_some((
                    frame,
                    players,
                    inputs[1].inp,
                ))
            })
            .collect();
        assert!(
            replay_mismatches.is_empty(),
            "{case}: (frame, players, replay): {replay_mismatches:?}"
        );
    }
    Ok(())
}

/// #1045: a host with sparse saving, or with an input delay of at least 4, can
/// serve a join at a saved frame `F` below the frame its endpoint toward the
/// joiner started running at, so the Input it sent before the commit starts
/// past `F`. One of those can reach the joiner after it applies the snapshot
/// and before the commit's backfill from `F`. The joiner accepted it, which
/// made the backfill look stale, so it never received the host's input at `F`
/// and both peers stopped at the prediction window, with no violation reported
/// on the host.
#[test]
fn a_two_peer_join_survives_host_input_sent_past_the_activation_frame() {
    use fortress_rollback::SaveMode;
    for (join_at, host_delay, save_mode) in [
        (8, 0, SaveMode::Sparse),
        (8, 2, SaveMode::Sparse),
        (10, 0, SaveMode::Sparse),
        (10, 2, SaveMode::Sparse),
        (11, 2, SaveMode::Sparse),
        (2, 0, SaveMode::Sparse),
        (8, 4, SaveMode::EveryFrame),
        (8, 2, SaveMode::EveryFrame),
    ] {
        let case = format!("join at host frame {join_at}, host delay {host_delay}, {save_mode:?}");
        let run = run_spectated_two_peer_join_at(join_at, host_delay, 0, save_mode, None)
            .unwrap_or_else(|error| panic!("{case}: {error}"));
        let joined_at = run.joined_at.as_i32();
        let confirmed = run.host_confirmed.as_i32();
        assert!(
            confirmed > joined_at + 400,
            "{case}: the host confirms past the join (joined at {joined_at}, confirmed {confirmed})"
        );
        let spectator_mismatches: Vec<_> = run
            .spectator_slot
            .iter()
            .filter(|(frame, value)| run.host_slot.get(frame) != Some(value))
            .map(|(frame, _)| *frame)
            .take(4)
            .collect();
        assert!(
            spectator_mismatches.is_empty(),
            "{case}: spectator frames {spectator_mismatches:?}"
        );
        assert!(
            run.host_violations.is_empty(),
            "{case}: {:?}",
            run.host_violations
        );
    }
}

/// Advances the host by one frame, and notes its states and the inputs of slot 1.
fn advance_host_and_note(
    host: &mut P2PSession<StubConfig>,
    game: &mut GameStub,
    states: &mut BTreeMap<i32, StateStub>,
    played: &mut BTreeMap<i32, u32>,
) -> Result<(), FortressError> {
    host.add_local_input(PlayerHandle::new(0), StubInput { inp: 100 })?;
    for request in host.advance_frame()? {
        if let FortressRequest::AdvanceFrame { inputs } = &request {
            played.insert(game.current_frame(), inputs[1].0.inp);
        }
        game.handle_requests_recording(std::iter::once(request).collect(), states);
    }
    Ok(())
}

/// The peer sends its two last inputs when the host is already `ahead` frames past them. The host
/// removes it and then only polls, like a paused game, until somebody has joined. If nobody has after
/// 200 polls, the host advances again. Returns whether somebody joined during the pause.
fn join_a_host_that_pauses_after_a_removal(
    last_inputs: [u32; 2],
    ahead: u32,
) -> Result<bool, FortressError> {
    let case = format!("last inputs {last_inputs:?}, {ahead} frames ahead");
    let clock = TestClock::new();
    let bus = RoutingBus::new();
    let host_addr: std::net::SocketAddr = ([127, 0, 0, 1], 22001).into();
    let joiner_addr: std::net::SocketAddr = ([127, 0, 0, 1], 22002).into();
    let (host_slot, peer_slot) = (PlayerHandle::new(0), PlayerHandle::new(1));
    let mut host = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .with_hot_join(true)
        .with_recording(true)
        .with_disconnect_behavior(DisconnectBehavior::ContinueWithout)
        .add_player(PlayerType::Local, host_slot)?
        .add_player(PlayerType::Remote(joiner_addr), peer_slot)?
        .start_p2p_session(bus.socket(host_addr))?;
    let mut peer = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), host_slot)?
        .add_player(PlayerType::Local, peer_slot)?
        .start_p2p_session(bus.socket(joiner_addr))?;
    let (mut host_game, mut peer_game) = (GameStub::new(), GameStub::new());
    let (mut host_states, mut played) = (BTreeMap::new(), BTreeMap::new());
    let poll_both = |host: &mut P2PSession<StubConfig>, peer: &mut P2PSession<StubConfig>| {
        host.poll_remote_clients();
        peer.poll_remote_clients();
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
    };
    for _ in 0..200 {
        poll_both(&mut host, &mut peer);
    }
    for _ in 0..10 {
        for _ in 0..3 {
            poll_both(&mut host, &mut peer);
        }
        advance_host_and_note(&mut host, &mut host_game, &mut host_states, &mut played)?;
        advance_session(&mut peer, &mut peer_game, peer_slot, 2000)?;
    }
    for _ in 0..3 {
        poll_both(&mut host, &mut peer);
    }
    for _ in 0..2 + ahead {
        advance_host_and_note(&mut host, &mut host_game, &mut host_states, &mut played)?;
    }
    for input in last_inputs {
        advance_session(&mut peer, &mut peer_game, peer_slot, input)?;
    }
    for _ in 0..3 {
        poll_both(&mut host, &mut peer);
    }
    host.remove_player(peer_slot)?;
    drop(peer);
    let _ = drain_events(&mut host);

    let mut joiner = SessionBuilder::<StubConfig>::new()
        .with_protocol_config(protocol_config(&clock))
        .with_num_players(2)?
        .add_player(PlayerType::Remote(host_addr), host_slot)?
        .add_player(PlayerType::Local, peer_slot)?
        .start_hot_join_session(bus.socket(joiner_addr), host_addr)?;
    let mut joiner_game = GameStub::new();
    let mut joiner_states = BTreeMap::new();
    let mut joined_at = None;
    // The input of slot 1 per frame, read as soon as the host calls the frame final.
    let mut read = Vec::new();
    for step in 0..600_u32 {
        host.poll_remote_clients();
        while Frame::new(read.len() as i32) <= host.confirmed_frame() {
            let inputs = host.confirmed_inputs_for_frame(Frame::new(read.len() as i32))?;
            read.push(inputs[1].inp);
        }
        let joined = drain_events(&mut host)
            .iter()
            .any(|event| matches!(event, FortressEvent::PeerJoined { .. }));
        if joined {
            joined_at = Some(step);
        }
        joiner.poll_remote_clients();
        let _ = drain_events(&mut joiner);
        clock.advance(POLL_INTERVAL_DETERMINISTIC);
        if step % 3 != 0 {
            continue;
        }
        if joined_at.is_some() || step > 200 {
            advance_host_and_note(&mut host, &mut host_game, &mut host_states, &mut played)?;
        }
        if joiner.current_state() == SessionState::Running {
            let input = 5001 + 2 * step;
            advance_and_record(
                &mut joiner,
                &mut joiner_game,
                peer_slot,
                input,
                &mut joiner_states,
            )?;
        }
    }

    // The last polls can have brought inputs that the host had predicted wrongly.
    advance_host_and_note(&mut host, &mut host_game, &mut host_states, &mut played)?;

    let joined_at = joined_at.unwrap_or_else(|| panic!("{case}: nobody joined"));
    let confirmed = host
        .confirmed_frame()
        .min(joiner.confirmed_frame())
        .as_i32();
    let compared: Vec<_> = joiner_states
        .iter()
        .filter(|(frame, _)| **frame <= confirmed)
        .collect();
    assert!(compared.len() > 50, "{case}: compared {}", compared.len());
    for (frame, state) in compared {
        assert_eq!(host_states.get(frame), Some(state), "{case}: frame {frame}");
    }
    assert_eq!(read[10..12], last_inputs, "{case}");
    let replay = host.take_replay()?;
    let recorded: Vec<_> = replay.frames.iter().map(|inputs| inputs[1].inp).collect();
    for (name, inputs) in [("read", &read), ("recorded", &recorded)] {
        assert!(inputs.len() > 50, "{case}: {name} {}", inputs.len());
        for (frame, input) in (0..).zip(inputs) {
            assert_eq!(played.get(&frame), Some(input), "{case}: {name}, {frame}");
        }
    }
    Ok(joined_at <= 200)
}

/// A host of two machines captured its state although it still had to simulate some frames again. It
/// then corrected itself, but not the joiner (found in the review of #1338). If only the removal
/// itself is left to simulate again, the joiner still gets in during the pause.
#[test]
fn a_paused_two_peer_host_hands_over_no_state_that_it_corrects_later() {
    // The host predicts 2000. The game only sees whether the sum of the inputs is even.
    for last_inputs in [
        [2000, 2000],
        [2000, 2001],
        [2001, 2002],
        [2001, 2003],
        [2002, 2003],
    ] {
        for ahead in 0..4 {
            let in_the_pause = join_a_host_that_pauses_after_a_removal(last_inputs, ahead).unwrap();
            // Without a frame after the cut there is no state to hand over yet.
            let expected = last_inputs == [2000, 2000] && ahead > 0;
            assert_eq!(in_the_pause, expected, "{last_inputs:?}, {ahead} ahead");
        }
    }
}
