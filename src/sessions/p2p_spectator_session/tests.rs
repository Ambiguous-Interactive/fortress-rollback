//! Tests for `SpectatorSession`.
//!
//! Moved out of `p2p_spectator_session.rs` as a behavior-preserving module
//! split (#593). The module keeps the same
//! `sessions::p2p_spectator_session::tests` path.

use super::*;
use crate::network::{
    compression,
    messages::{Goodbye, Input, MessageBody, MessageHeader},
};
use crate::{Config, Message, NonBlockingSocket, ProtocolConfig, SessionBuilder};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

/// A minimal test configuration for unit testing.
struct TestConfig;

impl Config for TestConfig {
    type Input = u8;
    type State = u8;
    type Address = SocketAddr;
}

/// Builds spectator unit-test sessions on a frozen protocol clock.
///
/// These tests stage protocol events directly and then poll them. A platform
/// monotonic clock can cross the two-second disconnect timeout while Miri is
/// interpreting the staging loop, turning test execution speed into a host
/// failover event. Tests that need a timer transition must inject and advance
/// their own clock instead.
fn deterministic_spectator_builder() -> SessionBuilder<TestConfig> {
    let now = web_time::Instant::now();
    SessionBuilder::<TestConfig>::new().with_protocol_config(ProtocolConfig {
        clock: Some(Arc::new(move || now)),
        ..ProtocolConfig::default()
    })
}

fn test_addr(port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
}

/// A dummy socket that doesn't actually send or receive messages.
/// Used for unit testing without network dependencies.
struct DummySocket;

impl NonBlockingSocket<SocketAddr> for DummySocket {
    fn send_to(&mut self, _msg: &Message, _addr: &SocketAddr) {}
    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        Vec::new()
    }
}

struct QueuedReceiveSocket {
    messages: Arc<std::sync::Mutex<Vec<(SocketAddr, Message)>>>,
}

impl NonBlockingSocket<SocketAddr> for QueuedReceiveSocket {
    fn send_to(&mut self, _msg: &Message, _addr: &SocketAddr) {}

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        std::mem::take(&mut *self.messages.lock().expect("message queue lock"))
    }
}

/// #899: an input event without a connect-status snapshot cannot happen for
/// a builder-made host endpoint. If it did, the spectator drops that host with
/// one Error and a `Disconnected` event, instead of stalling on acked inputs.
#[test]
fn spectator_drops_a_host_whose_input_carries_no_status_snapshot() {
    use crate::network::protocol::Event;
    use crate::telemetry::{push_violation_observer, CollectingObserver};

    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(
        Arc::clone(&observer) as Arc<dyn crate::telemetry::ViolationObserver>
    );
    let host = test_addr(7150);
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .expect("num_players")
        .start_spectator_session(host, DummySocket)
        .expect("spectator session");
    drop(session.events());

    session.host_event_batches.push_back(HostEventBatch {
        host_index: 0,
        addr: host,
        events: vec![Event::Input {
            input: PlayerInput::new(Frame::new(0), 0u8),
            player: PlayerHandle::new(0),
            peer_connect_status: None,
        }],
    });
    session.process_host_event_batches();

    assert!(session.hosts.is_empty());
    let messages: Vec<String> = observer
        .violations()
        .into_iter()
        .map(|violation| violation.message)
        .collect();
    assert_eq!(
        messages
            .iter()
            .filter(|message| message.contains("carried no connect-status snapshot"))
            .count(),
        1,
        "{messages:?}"
    );
    assert!(session
        .events()
        .any(|event| matches!(event, FortressEvent::Disconnected { addr } if addr == host)));
}

/// An input event the spectator cannot stage: without a connect-status
/// snapshot it drops the host, as when staging fails to allocate.
fn unstageable_input(player: usize) -> crate::network::protocol::Event<TestConfig> {
    crate::network::protocol::Event::Input {
        input: PlayerInput::new(Frame::new(0), 0u8),
        player: PlayerHandle::new(player),
        peer_connect_status: None,
    }
}

/// #1121: a host dropped for an input it cannot stage is reported
/// `Disconnected` once, however many of its inputs in the poll fail, and also
/// when its `Goodbye` came first.
#[test]
fn a_host_dropped_for_its_input_is_reported_disconnected_once() {
    use crate::network::protocol::Event;

    let hosts = [test_addr(7161), test_addr(7162)];
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&hosts, DummySocket)
        .unwrap();
    drop(session.events());
    session.host_event_batches.push_back(HostEventBatch {
        host_index: 0,
        addr: hosts[0],
        events: vec![unstageable_input(0), unstageable_input(1)],
    });
    session.host_event_batches.push_back(HostEventBatch {
        host_index: 1,
        addr: hosts[1],
        events: vec![Event::Goodbye, unstageable_input(0)],
    });
    session.process_host_event_batches();

    let disconnects: Vec<_> = session
        .events()
        .filter_map(|event| match event {
            FortressEvent::Disconnected { addr } => Some(addr),
            _ => None,
        })
        .collect();
    assert_eq!(disconnects, hosts);
    assert!(session.hosts.is_empty());
}

/// #1121: a host dropped for an input it cannot stage stops being canonical
/// at once, so a host leaving in the same poll still commits its final frame
/// rather than wait on the dropped host's snapshot, which can never complete.
#[test]
fn a_host_dropped_for_its_input_does_not_hold_back_a_leaving_hosts_final_frame() {
    use crate::network::protocol::Event;

    let hosts = [test_addr(7163), test_addr(7164)];
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&hosts, DummySocket)
        .unwrap();
    let staged = |player: usize, value: u8| Event::Input {
        input: PlayerInput::new(Frame::new(0), value),
        player: PlayerHandle::new(player),
        peer_connect_status: Some(Arc::from(vec![ConnectionStatus::default(); 2])),
    };
    session.host_event_batches.push_back(HostEventBatch {
        host_index: 0,
        addr: hosts[0],
        events: vec![unstageable_input(0)],
    });
    session.host_event_batches.push_back(HostEventBatch {
        host_index: 1,
        addr: hosts[1],
        events: vec![Event::Goodbye, staged(0, 11), staged(1, 22)],
    });
    session.process_host_event_batches();

    assert!(session.spectator_divergence.is_none());
    assert_eq!(session.last_recv_frame, Frame::new(0));
    let buffer_index = Frame::new(0).buffer_index(session.buffer_size).unwrap();
    assert_eq!(session.inputs[buffer_index][0].input, 11_u8);
    assert_eq!(session.inputs[buffer_index][1].input, 22_u8);
}

/// #1121: the same, with the hosts the other way round: the leaving host's
/// batch runs first, while the host dropped later in the poll is still
/// canonical, and its final frame commits once no host survives the poll.
#[test]
fn a_host_dropped_after_a_leaving_hosts_final_frame_does_not_hold_it_back() {
    use crate::network::protocol::Event;

    let hosts = [test_addr(7165), test_addr(7166)];
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&hosts, DummySocket)
        .unwrap();
    let staged = |player: usize, value: u8| Event::Input {
        input: PlayerInput::new(Frame::new(0), value),
        player: PlayerHandle::new(player),
        peer_connect_status: Some(Arc::from(vec![ConnectionStatus::default(); 2])),
    };
    session.host_event_batches.push_back(HostEventBatch {
        host_index: 0,
        addr: hosts[0],
        events: vec![Event::Goodbye, staged(0, 11), staged(1, 22)],
    });
    session.host_event_batches.push_back(HostEventBatch {
        host_index: 1,
        addr: hosts[1],
        events: vec![unstageable_input(0)],
    });
    session.process_host_event_batches();

    assert!(session.spectator_divergence.is_none());
    assert_eq!(session.last_recv_frame, Frame::new(0));
    assert!(session.hosts.is_empty());
}

thread_local! {
    /// Refuses [`StaleSlots`] growth on this thread while set; see
    /// `stale_growth_allowed` and [`RefuseStaleGrowth`].
    pub(super) static STALE_GROWTH_REFUSED: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Refuses [`StaleSlots`] growth on this thread until dropped, then restores
/// the previous setting. `!Send`, because it must drop on the thread whose
/// flag it set.
#[must_use = "growth is refused only while the guard lives"]
struct RefuseStaleGrowth {
    previous: bool,
    _not_send: std::marker::PhantomData<*const ()>,
}

impl RefuseStaleGrowth {
    fn new() -> Self {
        Self {
            previous: STALE_GROWTH_REFUSED.with(|refused| refused.replace(true)),
            _not_send: std::marker::PhantomData,
        }
    }
}

impl Drop for RefuseStaleGrowth {
    fn drop(&mut self) {
        STALE_GROWTH_REFUSED.with(|refused| refused.set(self.previous));
    }
}

/// #1123: a host whose stale report this spectator cannot record (the stale
/// mask cannot grow) is dropped through the unstageable-input path: one Error
/// and one `Disconnected`. It stops being canonical at once, so the other host,
/// leaving in the same poll, still commits the frame the dropped host can no
/// longer complete before both are removed.
#[test]
fn a_host_whose_stale_report_cannot_be_recorded_is_dropped() {
    use crate::network::protocol::Event;
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let hosts = [test_addr(7491), test_addr(7492)];
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer.clone())
        .start_spectator_session_multi(&hosts, DummySocket)
        .unwrap();
    for host in 0..2 {
        feed_host_frame(
            &mut session,
            host,
            0,
            [10, 40],
            slot_one_status(false, 0, 6),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(0));
    drop(session.events());

    let input = |player: usize, value: u8, epoch: u16| Event::Input {
        input: PlayerInput::new(Frame::new(1), value),
        player: PlayerHandle::new(player),
        peer_connect_status: Some(Arc::from(slot_one_status(false, 1, epoch))),
    };
    let refused = RefuseStaleGrowth::new();
    // Host 0's report carries slot 1 at an epoch older than it reported.
    session.host_event_batches.push_back(HostEventBatch {
        host_index: 0,
        addr: hosts[0],
        events: vec![input(0, 11, 4)],
    });
    session.host_event_batches.push_back(HostEventBatch {
        host_index: 1,
        addr: hosts[1],
        events: vec![Event::Goodbye, input(0, 11, 6), input(1, 41, 6)],
    });
    session.process_host_event_batches();
    drop(refused);

    let disconnects: Vec<_> = session
        .events()
        .filter_map(|event| match event {
            FortressEvent::Disconnected { addr } => Some(addr),
            _ => None,
        })
        .collect();
    assert_eq!(disconnects, hosts);
    assert!(session.hosts.is_empty());
    assert!(session.spectator_divergence.is_none());
    assert_eq!(session.last_recv_frame, Frame::new(1));
    let unrecorded: Vec<_> = observer
        .violations()
        .into_iter()
        .filter(|violation| {
            violation
                .message
                .contains("could not record host 0's stale status")
        })
        .collect();
    assert_eq!(unrecorded.len(), 1, "{unrecorded:?}");
    assert!(matches!(unrecorded[0].severity, ViolationSeverity::Error));
}

#[test]
fn spectator_input_guards_reject_malformed_frames_handles_and_staging() {
    use crate::telemetry::{push_violation_observer, CollectingObserver};

    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(
        Arc::clone(&observer) as Arc<dyn crate::telemetry::ViolationObserver>
    );
    let host = test_addr(7100);
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .expect("num_players")
        .start_spectator_session(host, DummySocket)
        .expect("spectator session");
    let status = || vec![ConnectionStatus::default(); 2];

    assert!(session.inputs_at_frame(Frame::NULL).is_err());
    session.handle_host_input(
        0,
        PlayerInput::new(Frame::new(-1), 0u8),
        PlayerHandle::new(0),
        status(),
        host,
    );
    session.handle_host_input(
        0,
        PlayerInput::new(Frame::new(0), 0u8),
        PlayerHandle::new(9),
        status(),
        host,
    );
    session.handle_host_input(
        9,
        PlayerInput::new(Frame::new(0), 0u8),
        PlayerHandle::new(0),
        status(),
        host,
    );
    session.host_snapshots[0].clear();
    session.handle_host_input(
        0,
        PlayerInput::new(Frame::new(0), 0u8),
        PlayerHandle::new(0),
        status(),
        host,
    );

    let messages: Vec<String> = observer
        .violations()
        .into_iter()
        .map(|violation| violation.message)
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("inputs_at_frame called with invalid frame")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message.contains("Received input with invalid frame Frame(-1)")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message.contains("Received input for player PlayerHandle(9)")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message.contains("Received input from unknown host index 9")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message.contains("Failed to stage input at frame 0")),
        "{messages:?}"
    );
}

#[test]
fn spectator_unknown_source_packets_are_counted_and_warn_once_per_session() {
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let host = test_addr(7000);
    let unknown = test_addr(7999);
    let message =
        spectator_input_message(Frame::new(0), [1, 2], vec![ConnectionStatus::default(); 2]);
    let messages = Arc::new(std::sync::Mutex::new(vec![
        (unknown, message.clone()),
        (unknown, message.clone()),
        (host, message),
    ]));
    let socket = QueuedReceiveSocket {
        messages: Arc::clone(&messages),
    };
    let mut session = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer.clone())
        .start_spectator_session(host, socket)
        .unwrap();

    session.poll_remote_clients();

    assert_eq!(session.metrics().unknown_source_packets, 2);
    let warnings = observer
        .violations()
        .into_iter()
        .filter(|violation| {
            violation.severity == ViolationSeverity::Warning
                && violation.kind == ViolationKind::NetworkProtocol
                && violation.message.contains("unknown source")
        })
        .count();
    assert_eq!(warnings, 1, "one burst must emit one diagnostic warning");
    assert!(
        observer
            .violations()
            .iter()
            .any(|violation| violation.message.contains(&unknown.to_string())),
        "the diagnostic must identify the first offending address"
    );

    drop(session.events());
    messages.lock().expect("message queue lock").push((
        unknown,
        spectator_input_message(Frame::new(1), [3, 4], vec![ConnectionStatus::default(); 2]),
    ));
    session.poll_remote_clients();

    assert_eq!(session.metrics().unknown_source_packets, 3);
    let warnings = observer
        .violations()
        .into_iter()
        .filter(|violation| {
            violation.severity == ViolationSeverity::Warning
                && violation.kind == ViolationKind::NetworkProtocol
                && violation.message.contains("unknown source")
        })
        .count();
    assert_eq!(warnings, 1, "event drains must not re-arm the diagnostic");
}

fn spectator_input_message(
    frame: Frame,
    player_inputs: [u8; 2],
    peer_connect_status: Vec<ConnectionStatus>,
) -> Message {
    let input_bytes = vec![player_inputs[0], player_inputs[1]];
    let encoded = compression::encode(&[0_u8; 2], std::iter::once(&input_bytes));

    Message {
        header: MessageHeader::new(1),
        body: MessageBody::Input(Input {
            fingerprint: None,
            peer_connect_status,
            start_frame: frame,
            ack_frame: Frame::NULL,
            blank_reference: false,
            bytes: encoded,
        }),
    }
}

fn queue_host_input(
    session: &mut SpectatorSession<TestConfig>,
    host_index: usize,
    frame: Frame,
    player_inputs: [u8; 2],
    peer_connect_status: Vec<ConnectionStatus>,
) {
    let msg = spectator_input_message(frame, player_inputs, peer_connect_status);
    session.hosts[host_index].force_running_for_tests();
    session.hosts[host_index].handle_message(&msg);
}

fn queue_host_disconnect_input(
    session: &mut SpectatorSession<TestConfig>,
    host_index: usize,
    frame: Frame,
    player_inputs: [u8; 2],
    peer_connect_status: Vec<ConnectionStatus>,
) {
    let msg = spectator_input_message(frame, player_inputs, peer_connect_status);
    session.hosts[host_index].force_running_for_tests();
    session.hosts[host_index].handle_message(&msg);
    session.hosts[host_index].handle_message(&Message {
        header: MessageHeader::new(1),
        body: MessageBody::Goodbye(Goodbye { reason: 0 }),
    });
}

// Helper function to create a spectator session for testing
fn create_test_spectator_session() -> FortressResult<SpectatorSession<TestConfig>> {
    deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session(test_addr(7000), DummySocket)
}

fn create_test_spectator_session_with_config(
    num_players: usize,
    buffer_size: usize,
    max_frames_behind: usize,
    catchup_speed: usize,
) -> FortressResult<SpectatorSession<TestConfig>> {
    use crate::SpectatorConfig;
    deterministic_spectator_builder()
        .with_num_players(num_players)
        .unwrap()
        .with_spectator_config(SpectatorConfig {
            buffer_size,
            catchup_speed,
            max_frames_behind,
            ..SpectatorConfig::default()
        })
        .start_spectator_session(test_addr(7001), DummySocket)
}

// ==========================================
// Constructor Tests
// ==========================================

#[test]
fn spectator_session_creates_successfully() {
    let session = create_test_spectator_session();
    assert!(session.is_ok());
}

// ==========================================
// peer_metrics Tests
// ==========================================

#[test]
fn spectator_peer_metrics_out_of_range_index_is_none() {
    let session = create_test_spectator_session().expect("session builds");
    assert_eq!(session.num_hosts(), 1);
    // A valid index yields a snapshot even before any traffic (counters
    // are valid from endpoint construction).
    assert!(session.peer_metrics(0).is_some());
    // Any index at or past `num_hosts()` is out of range.
    assert!(session.peer_metrics(1).is_none());
    assert!(session.peer_metrics(usize::MAX).is_none());
}

#[test]
fn spectator_peer_metrics_are_isolated_and_count_received_host_traffic() {
    use crate::metrics::MessageKind;

    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7420), test_addr(7421)], DummySocket)
        .expect("multi-host session builds");
    assert_eq!(session.num_hosts(), 2);

    // Both hosts start at zero received traffic.
    for host in 0..2 {
        let m = session.peer_metrics(host).expect("host exists");
        assert_eq!(m.packets_received, 0);
        assert_eq!(m.bytes_received, 0);
    }

    // Deliver two Input packets to host 1 only; `handle_message` tallies
    // each received message's wire bytes/packets on that host's endpoint.
    // (The pre-filter, state-independent nature of that tally is proven
    // separately by `peer_metrics_receive_accounting_counts_every_message_before_filters`
    // in the protocol module.)
    let status = vec![ConnectionStatus::default(); 2];
    queue_host_input(&mut session, 1, Frame::new(0), [7, 8], status.clone());
    queue_host_input(&mut session, 1, Frame::new(1), [9, 10], status);

    let h0 = session.peer_metrics(0).expect("host 0");
    let h1 = session.peer_metrics(1).expect("host 1");

    // Per-index addressing is per-host: host 0 saw nothing.
    assert_eq!(h0.packets_received, 0, "host 0 received no traffic: {h0:?}");
    assert_eq!(h0.bytes_received, 0);

    // Host 1's counters reflect exactly the delivered traffic.
    assert_eq!(h1.packets_received, 2, "host 1 traffic: {h1:?}");
    assert!(h1.bytes_received > 0);
    assert_eq!(h1.messages_received_by_kind.total(), h1.packets_received);
    assert_eq!(h1.messages_received_by_kind.get(MessageKind::Input), 2);
}

#[test]
fn remove_disconnected_hosts_reports_out_of_bounds_index() {
    let observer = Arc::new(crate::telemetry::CollectingObserver::new());
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer.clone())
        .start_spectator_session_multi(&[test_addr(7432)], DummySocket)
        .expect("spectator session builds");

    session.remove_disconnected_hosts(vec![7]);

    assert!(observer.has_violation(ViolationKind::InternalError));
    assert_eq!(session.num_hosts(), 1);
}

#[test]
fn latch_spectator_divergence_reports_only_the_first_conflict() {
    let observer = Arc::new(crate::telemetry::CollectingObserver::new());
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer.clone())
        .start_spectator_session_multi(&[test_addr(7433), test_addr(7434)], DummySocket)
        .expect("spectator session builds");
    let player = PlayerHandle::new(0);
    let frame = Frame::new(9);

    session.latch_spectator_divergence(frame, player, test_addr(7433), test_addr(7434));
    session.latch_spectator_divergence(frame, player, test_addr(7433), test_addr(7434));

    assert_eq!(
        observer.violations_of_kind(ViolationKind::FrameSync).len(),
        1
    );
    assert!(session.spectator_divergence.is_some());
}

/// Locks the documented failover caveat: hosts are never rebuilt, only
/// compacted, so the counters observed at a fixed index **jump** to the
/// promoted survivor's running totals rather than resetting.
#[test]
fn spectator_peer_metrics_index_follows_surviving_host_after_compaction() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7430), test_addr(7431)], DummySocket)
        .expect("multi-host session builds");

    // Give the two hosts distinct received-traffic counts (host 0: 1 packet,
    // host 1: 2 packets) so we can tell which endpoint an index resolves to.
    let status = vec![ConnectionStatus::default(); 2];
    queue_host_input(&mut session, 0, Frame::new(0), [1, 2], status.clone());
    queue_host_input(&mut session, 1, Frame::new(0), [3, 4], status.clone());
    queue_host_input(&mut session, 1, Frame::new(1), [5, 6], status);
    assert_eq!(session.peer_metrics(0).expect("host 0").packets_received, 1);
    assert_eq!(session.peer_metrics(1).expect("host 1").packets_received, 2);

    // Remove host 0 via the real compaction path; the former host 1 (2
    // packets) shifts down into index 0.
    session.remove_disconnected_hosts(vec![0]);

    assert_eq!(session.num_hosts(), 1);
    let promoted = session
        .peer_metrics(0)
        .expect("promoted survivor at index 0");
    assert_eq!(
        promoted.packets_received, 2,
        "index 0 now resolves to the former host 1 with its accumulated \
             counters (jumped, not reset): {promoted:?}"
    );
    assert!(session.peer_metrics(1).is_none());
}

/// Regression for hardening defect D9 on the **spectator** session: its
/// event-queue trim used to discard undrained events silently, just like
/// the P2P session. The overflow now increments [`SessionMetrics`] (total +
/// per-[`EventKind`](crate::metrics::EventKind)) and reports a single
/// rate-limited `Warning` to the configured violation observer.
#[test]
fn spectator_event_queue_overflow_records_discard_telemetry() {
    use crate::metrics::EventKind;
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let mut session = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_event_queue_size(10)
        .unwrap()
        .with_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>)
        .start_spectator_session(test_addr(7100), DummySocket)
        .expect("spectator session builds");

    assert_eq!(session.metrics().events_discarded_total, 0);

    let addr = test_addr(9000);
    // Canary at the front: a durable Disconnected.
    session
        .event_queue
        .push_back(FortressEvent::Disconnected { addr });
    // Push past the cap with routine events; they must be selected first.
    for _ in 0..session.max_event_queue_size {
        session
            .event_queue
            .push_back(FortressEvent::WaitRecommendation { skip_frames: 1 });
    }
    session.trim_event_queue();

    assert_eq!(
        session.event_queue.len(),
        session.max_event_queue_size,
        "queue must be trimmed to its cap"
    );
    assert_eq!(
        session.metrics().event_queue_high_water,
        u64::try_from(session.max_event_queue_size).unwrap_or(u64::MAX),
        "bounded enqueue high-water must never exceed the configured cap"
    );
    assert!(
        session
            .event_queue
            .iter()
            .any(|event| matches!(event, FortressEvent::Disconnected { .. })),
        "routine churn must not evict the durable Disconnected canary"
    );
    let metrics = session.metrics();
    assert!(
        metrics.events_discarded_total >= 1,
        "overflow must count discarded events; got {}",
        metrics.events_discarded_total
    );
    assert_eq!(
        metrics
            .events_discarded_by_kind
            .get(EventKind::WaitRecommendation),
        1,
        "the oldest routine recommendation must be attributed to its kind"
    );
    assert_eq!(
        metrics
            .events_discarded_by_kind
            .get(EventKind::Disconnected),
        0,
        "the retained Disconnected canary must not be counted as discarded"
    );
    let violations = observer.violations();
    assert!(
        violations
            .iter()
            .any(|v| v.severity == ViolationSeverity::Warning
                && v.kind == ViolationKind::NetworkProtocol
                && v.message.contains("spectator event queue overflow")),
        "expected a rate-limited spectator overflow Warning; observed: {violations:?}"
    );
}

/// The spectator's overflow `Warning` is rate-limited per overflow episode
/// (mirror of the P2P contract): several trim passes within one drain gap
/// yield a single `Warning`, and `events()` re-arms it. The per-kind
/// counters keep incrementing regardless.
#[test]
fn spectator_event_queue_overflow_warning_is_rate_limited_per_drain_gap() {
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let mut session = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_event_queue_size(10)
        .unwrap()
        .with_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>)
        .start_spectator_session(test_addr(7101), DummySocket)
        .expect("spectator session builds");

    let overflow_warnings = |observer: &CollectingObserver| {
        observer
            .violations()
            .iter()
            .filter(|v| {
                v.severity == ViolationSeverity::Warning
                    && v.kind == ViolationKind::NetworkProtocol
                    && v.message.contains("spectator event queue overflow")
            })
            .count()
    };

    // First episode: several overflowing trim passes, no drain between them.
    for _ in 0..5 {
        for _ in 0..(session.max_event_queue_size + 1) {
            session
                .event_queue
                .push_back(FortressEvent::WaitRecommendation { skip_frames: 1 });
        }
        session.trim_event_queue();
    }
    assert!(
        session.metrics().events_discarded_total >= 5,
        "the passes must discard repeatedly; got {}",
        session.metrics().events_discarded_total
    );
    assert_eq!(
        overflow_warnings(&observer),
        1,
        "many discards within one drain gap must yield a single Warning"
    );

    // Draining re-arms the rate limiter.
    let _ = session.events();
    for _ in 0..(session.max_event_queue_size + 1) {
        session
            .event_queue
            .push_back(FortressEvent::WaitRecommendation { skip_frames: 1 });
    }
    session.trim_event_queue();
    assert_eq!(
        overflow_warnings(&observer),
        2,
        "a fresh drain must re-arm the overflow Warning"
    );
}

#[test]
fn advance_capacity_clamps_pathological_frames_to_advance() {
    // A pathological catchup_speed (usize::MAX) must not blow up the
    // preallocation: the result is clamped to buffer_size, then doubled
    // for rewind.
    let capacity = SpectatorSession::<TestConfig>::advance_capacity(usize::MAX, 60, true);
    assert_eq!(capacity, 120);

    let capacity_no_rewind =
        SpectatorSession::<TestConfig>::advance_capacity(usize::MAX, 60, false);
    assert_eq!(capacity_no_rewind, 60);
}

#[test]
fn advance_capacity_normal_cases_return_expected_small_values() {
    // Normal operation: frames_to_advance == 1.
    assert_eq!(
        SpectatorSession::<TestConfig>::advance_capacity(1, 60, false),
        1
    );
    assert_eq!(
        SpectatorSession::<TestConfig>::advance_capacity(1, 60, true),
        2
    );
    // Catchup below the buffer bound passes through (doubled with rewind).
    assert_eq!(
        SpectatorSession::<TestConfig>::advance_capacity(4, 60, false),
        4
    );
    assert_eq!(
        SpectatorSession::<TestConfig>::advance_capacity(4, 60, true),
        8
    );
}

#[test]
fn advance_capacity_does_not_overflow_with_huge_buffer_size() {
    // Even when buffer_size itself is huge, the *2 rewind doubling uses
    // saturating arithmetic and must not panic.
    let capacity = SpectatorSession::<TestConfig>::advance_capacity(usize::MAX, usize::MAX, true);
    assert_eq!(capacity, usize::MAX);
}

#[test]
fn spectator_session_with_custom_config() {
    let session = create_test_spectator_session_with_config(4, 120, 20, 3);
    assert!(session.is_ok());
    let session = session.unwrap();
    assert_eq!(session.num_players(), 4);
}

#[test]
fn spectator_session_single_player() {
    let session = create_test_spectator_session_with_config(1, 60, 10, 1);
    assert!(session.is_ok());
    let session = session.unwrap();
    assert_eq!(session.num_players(), 1);
}

#[test]
fn spectator_session_many_players() {
    let session = create_test_spectator_session_with_config(8, 60, 10, 1);
    assert!(session.is_ok());
    let session = session.unwrap();
    assert_eq!(session.num_players(), 8);
}

// ==========================================
// State and Getter Tests
// ==========================================

#[test]
fn spectator_session_initial_state_is_synchronizing() {
    let session = create_test_spectator_session().unwrap();
    assert_eq!(session.current_state(), SessionState::Synchronizing);
}

#[test]
fn spectator_session_initial_frame_is_null() {
    let session = create_test_spectator_session().unwrap();
    assert_eq!(session.current_frame(), Frame::NULL);
}

#[test]
fn spectator_session_num_players_returns_correct_count() {
    let session2 = create_test_spectator_session_with_config(2, 60, 10, 1).unwrap();
    assert_eq!(session2.num_players(), 2);

    let session4 = create_test_spectator_session_with_config(4, 60, 10, 1).unwrap();
    assert_eq!(session4.num_players(), 4);
}

#[test]
fn spectator_session_frames_behind_host_initially_zero() {
    let session = create_test_spectator_session().unwrap();
    // Both last_recv_frame and current_frame start at NULL (Frame(-1))
    // so frames_behind_host should be 0
    assert_eq!(session.frames_behind_host(), 0);
}

#[test]
fn spectator_session_frames_behind_host_uses_wide_distance_math() {
    let mut session = create_test_spectator_session().unwrap();
    session.current_frame = Frame::NULL;
    session.last_recv_frame = Frame::new(i32::MAX);

    assert_eq!(
        session.frames_behind_host(),
        2_147_483_648,
        "distance from NULL to i32::MAX should not overflow i32 math"
    );
}

#[test]
fn spectator_session_viewable_frame_clamps_to_null_until_delay_is_available() {
    let mut session = create_test_spectator_session().unwrap();
    session.stream_delay = 5;

    session.last_recv_frame = Frame::NULL;
    assert_eq!(session.viewable_frame(), Frame::NULL);

    session.last_recv_frame = Frame::new(3);
    assert_eq!(session.viewable_frame(), Frame::NULL);

    session.last_recv_frame = Frame::new(5);
    assert_eq!(session.viewable_frame(), Frame::new(0));
}

#[test]
fn spectator_session_single_host_count_can_drop_to_zero() {
    let mut session = create_test_spectator_session().unwrap();
    assert_eq!(session.num_hosts(), 1);

    session.remove_disconnected_hosts(vec![0]);

    assert_eq!(session.num_hosts(), 0);
}

// ==========================================
// advance_frame Tests
// ==========================================

#[test]
fn spectator_session_advance_frame_returns_not_synchronized_when_not_running() {
    let mut session = create_test_spectator_session().unwrap();

    // Session starts in Synchronizing state
    let result = session.advance_frame();
    assert!(result.is_err());
    assert!(matches!(result, Err(FortressError::NotSynchronized)));
}

// ==========================================
// network_stats Tests
// ==========================================

#[test]
fn spectator_session_network_stats_returns_not_synchronized_initially() {
    let session = create_test_spectator_session().unwrap();

    // Network stats should fail when not synchronized
    let result = session.network_stats();
    assert!(result.is_err());
}

// ==========================================
// events Tests
// ==========================================

#[test]
fn spectator_session_events_initially_empty() {
    let mut session = create_test_spectator_session().unwrap();
    let events: Vec<_> = session.events().collect();
    assert!(events.is_empty(), "events is expected to be empty");
}

#[test]
fn spectator_session_events_drains_queue() {
    let mut session = create_test_spectator_session().unwrap();

    // First call to events
    let events1: Vec<_> = session.events().collect();
    assert!(events1.is_empty(), "events1 is expected to be empty");

    // Second call should also be empty (queue was drained)
    let events2: Vec<_> = session.events().collect();
    assert!(events2.is_empty(), "events2 is expected to be empty");
}

// ==========================================
// violation_observer Tests
// ==========================================

#[test]
fn spectator_session_violation_observer_none_by_default() {
    let session = create_test_spectator_session().unwrap();
    assert!(session.violation_observer().is_none());
}

#[test]
fn spectator_session_with_violation_observer() {
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let session: FortressResult<SpectatorSession<TestConfig>> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer)
        .start_spectator_session(test_addr(7002), DummySocket);

    let session = session.unwrap();
    assert!(session.violation_observer().is_some());
}

// ==========================================
// poll_remote_clients Tests
// ==========================================

#[test]
fn spectator_session_poll_remote_clients_does_not_panic() {
    let mut session = create_test_spectator_session().unwrap();

    // Polling should not panic even with no messages
    session.poll_remote_clients();

    // State should still be synchronizing (no sync messages received)
    assert_eq!(session.current_state(), SessionState::Synchronizing);
}

#[test]
fn spectator_session_poll_remote_clients_multiple_times() {
    let mut session = create_test_spectator_session().unwrap();

    // Multiple polls should not cause issues
    for _ in 0..10 {
        session.poll_remote_clients();
    }

    assert_eq!(session.current_state(), SessionState::Synchronizing);
}

// ==========================================
// SpectatorConfig Tests
// ==========================================

#[test]
fn spectator_config_default_values() {
    use crate::SpectatorConfig;

    let config = SpectatorConfig::default();
    assert_eq!(config.buffer_size, 60);
    assert_eq!(config.catchup_speed, 1);
    assert_eq!(config.max_frames_behind, 10);
}

#[test]
fn spectator_config_new_equals_default() {
    use crate::SpectatorConfig;

    let new_config = SpectatorConfig::new();
    let default_config = SpectatorConfig::default();
    assert_eq!(new_config, default_config);
}

#[test]
fn spectator_config_fast_paced_preset() {
    use crate::SpectatorConfig;

    let config = SpectatorConfig::fast_paced();
    assert_eq!(config.buffer_size, 90);
    assert_eq!(config.catchup_speed, 2);
    assert_eq!(config.max_frames_behind, 15);
}

#[test]
fn spectator_config_slow_connection_preset() {
    use crate::SpectatorConfig;

    let config = SpectatorConfig::slow_connection();
    assert_eq!(config.buffer_size, 120);
    assert_eq!(config.catchup_speed, 1);
    assert_eq!(config.max_frames_behind, 20);
}

#[test]
fn spectator_config_local_preset() {
    use crate::SpectatorConfig;

    let config = SpectatorConfig::local();
    assert_eq!(config.buffer_size, 30);
    assert_eq!(config.catchup_speed, 2);
    assert_eq!(config.max_frames_behind, 5);
}

#[test]
fn spectator_config_equality() {
    use crate::SpectatorConfig;

    let a = SpectatorConfig {
        buffer_size: 100,
        catchup_speed: 2,
        max_frames_behind: 15,
        ..SpectatorConfig::default()
    };
    let b = SpectatorConfig {
        buffer_size: 100,
        catchup_speed: 2,
        max_frames_behind: 15,
        ..SpectatorConfig::default()
    };
    assert_eq!(a, b);
}

#[test]
fn spectator_config_inequality() {
    use crate::SpectatorConfig;

    let a = SpectatorConfig::default();
    let b = SpectatorConfig::fast_paced();
    assert_ne!(a, b);
}

#[test]
fn spectator_config_clone() {
    use crate::SpectatorConfig;

    let original = SpectatorConfig::fast_paced();
    let cloned = original;
    assert_eq!(original, cloned);
}

#[test]
fn spectator_config_debug_format() {
    use crate::SpectatorConfig;

    let config = SpectatorConfig::default();
    let debug_str = format!("{:?}", config);
    assert!(debug_str.contains("SpectatorConfig"));
    assert!(debug_str.contains("buffer_size"));
    assert!(debug_str.contains("60"));
}

#[test]
fn spectator_config_all_presets_are_distinct() {
    use crate::SpectatorConfig;

    let default = SpectatorConfig::default();
    let fast_paced = SpectatorConfig::fast_paced();
    let slow_connection = SpectatorConfig::slow_connection();
    let local = SpectatorConfig::local();

    // All presets should be different
    assert_ne!(default, fast_paced);
    assert_ne!(default, slow_connection);
    assert_ne!(default, local);
    assert_ne!(fast_paced, slow_connection);
    assert_ne!(fast_paced, local);
    assert_ne!(slow_connection, local);
}

// ==========================================
// Edge Case Tests
// ==========================================

#[test]
fn spectator_session_with_minimum_buffer_size() {
    // Buffer size of 1 should work (edge case)
    let session = create_test_spectator_session_with_config(2, 1, 10, 1);
    assert!(session.is_ok());
}

#[test]
fn spectator_session_with_zero_buffer_size_is_rejected() {
    let session = create_test_spectator_session_with_config(2, 0, 10, 1);
    assert!(session.is_err());
}

#[test]
fn spectator_session_with_large_buffer_size() {
    let session = create_test_spectator_session_with_config(2, 1000, 10, 1);
    assert!(session.is_ok());
}

#[test]
fn spectator_session_with_high_catchup_speed() {
    let session = create_test_spectator_session_with_config(2, 60, 10, 10);
    assert!(session.is_ok());
}

#[test]
fn spectator_session_with_zero_max_frames_behind() {
    // Zero max_frames_behind means always in catchup mode
    let session = create_test_spectator_session_with_config(2, 60, 0, 2);
    assert!(session.is_ok());
}

// ==========================================
// Internal State Tests
// ==========================================

#[test]
fn spectator_config_stream_delay_boundary_is_validated() {
    use crate::SpectatorConfig;

    let valid = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(SpectatorConfig {
            buffer_size: 8,
            stream_delay: 7,
            ..SpectatorConfig::default()
        })
        .start_spectator_session(test_addr(7400), DummySocket);
    assert!(valid.is_ok());

    let invalid_single = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(SpectatorConfig {
            buffer_size: 8,
            stream_delay: 8,
            ..SpectatorConfig::default()
        })
        .start_spectator_session(test_addr(7401), DummySocket);
    assert!(invalid_single.is_err());

    let invalid_multi = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(SpectatorConfig {
            buffer_size: 8,
            stream_delay: 8,
            ..SpectatorConfig::default()
        })
        .start_spectator_session_multi(&[test_addr(7402), test_addr(7403)], DummySocket);
    assert!(invalid_multi.is_err());
}

#[test]
fn spectator_config_builders_do_not_impose_arbitrary_buffer_caps() {
    use crate::SpectatorConfig;

    let large_buffer = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(SpectatorConfig {
            buffer_size: 4_097,
            ..SpectatorConfig::default()
        })
        .start_spectator_session(test_addr(7404), DummySocket);
    assert!(large_buffer.is_ok());

    let invalid_delay = SessionBuilder::<TestConfig>::new()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(SpectatorConfig {
            buffer_size: 4_096,
            stream_delay: 4_096,
            ..SpectatorConfig::default()
        })
        .start_spectator_session_multi(&[test_addr(7405), test_addr(7406)], DummySocket);
    assert!(invalid_delay.is_err());
}

#[test]
fn spectator_session_host_connect_status_initialized() {
    // Verify that host_connect_status is initialized for all players
    let session = create_test_spectator_session_with_config(4, 60, 10, 1).unwrap();
    // We can't directly check host_connect_status, but we can verify
    // the session was created with the correct number of players
    assert_eq!(session.num_players(), 4);
}

#[test]
fn spectator_session_last_recv_frame_initially_null() {
    let session = create_test_spectator_session().unwrap();
    // last_recv_frame starts at NULL (Frame(-1)), which means
    // frames_behind_host should be 0 (since current_frame is also NULL)
    assert_eq!(session.frames_behind_host(), 0);
}

// ==========================================
// NORMAL_SPEED Constant Test
// ==========================================

#[test]
fn normal_speed_is_one() {
    // NORMAL_SPEED constant should be 1 for smooth playback
    assert_eq!(NORMAL_SPEED, 1);
}

// ==========================================
// Current Frame Tests
// ==========================================

#[test]
fn spectator_session_current_frame_is_null_initially() {
    let session = create_test_spectator_session().unwrap();
    assert!(session.current_frame().is_null());
    assert_eq!(session.current_frame(), Frame::NULL);
}

// ==========================================
// Session State Tests
// ==========================================

#[test]
fn spectator_session_state_transitions() {
    // Session starts in Synchronizing state
    let session = create_test_spectator_session().unwrap();
    assert_eq!(session.current_state(), SessionState::Synchronizing);

    // We can't easily transition to Running without a real network connection,
    // but we verify the initial state is correct
}

// ==========================================
// SpectatorConfig Builder Tests
// ==========================================

#[test]
fn spectator_config_with_zero_catchup_speed() {
    use crate::SpectatorConfig;

    // Catchup speed of 0 is technically valid (no frames advanced in catchup)
    let config = SpectatorConfig {
        buffer_size: 60,
        catchup_speed: 0,
        max_frames_behind: 10,
        ..SpectatorConfig::default()
    };
    assert_eq!(config.catchup_speed, 0);
}

#[test]
fn spectator_config_extreme_values() {
    use crate::SpectatorConfig;

    // Test with extreme values
    let config = SpectatorConfig {
        buffer_size: usize::MAX,
        catchup_speed: usize::MAX,
        max_frames_behind: usize::MAX,
        ..SpectatorConfig::default()
    };
    assert_eq!(config.buffer_size, usize::MAX);
    assert_eq!(config.catchup_speed, usize::MAX);
    assert_eq!(config.max_frames_behind, usize::MAX);
}

// ==========================================
// Multiple Poll Tests
// ==========================================

#[test]
fn spectator_session_poll_preserves_state() {
    let mut session = create_test_spectator_session().unwrap();

    // Record initial state
    let initial_state = session.current_state();
    let initial_frame = session.current_frame();

    // Poll multiple times
    for _ in 0..5 {
        session.poll_remote_clients();
    }

    // State should not change without actual network events
    assert_eq!(session.current_state(), initial_state);
    assert_eq!(session.current_frame(), initial_frame);
}

#[test]
fn spectator_session_events_empty_after_drain() {
    let mut session = create_test_spectator_session().unwrap();

    // Drain events
    let events: Vec<_> = session.events().collect();
    assert!(events.is_empty(), "events is expected to be empty");

    // Poll and drain again
    session.poll_remote_clients();
    let events: Vec<_> = session.events().collect();
    assert!(events.is_empty(), "events is expected to be empty");
}

// ==========================================
// Network Stats Edge Cases
// ==========================================

#[test]
fn spectator_session_network_stats_before_sync() {
    let session = create_test_spectator_session().unwrap();

    // Should fail when not synchronized
    let result = session.network_stats();
    assert!(result.is_err());
    assert!(matches!(result, Err(FortressError::NotSynchronized)));
}

// ==========================================
// Violation Observer Tests
// ==========================================

#[test]
fn spectator_session_violation_observer_is_arc() {
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let observer_clone = Arc::clone(&observer);

    let session: FortressResult<SpectatorSession<TestConfig>> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer)
        .start_spectator_session(test_addr(7003), DummySocket);

    let session = session.unwrap();

    // Observer should be accessible
    assert!(session.violation_observer().is_some());

    // The clone should still be usable (Arc reference counting)
    assert_eq!(observer_clone.violations().len(), 0);
}

#[test]
fn spectator_session_without_violation_observer() {
    let session = create_test_spectator_session().unwrap();
    assert!(session.violation_observer().is_none());
}

// ==========================================
// Frames Behind Host Edge Cases
// ==========================================

#[test]
fn spectator_session_frames_behind_with_both_null() {
    let session = create_test_spectator_session().unwrap();
    // Both last_recv_frame and current_frame are NULL
    // NULL - NULL = 0, so frames_behind should be 0
    assert_eq!(session.frames_behind_host(), 0);
}

#[test]
fn spectator_inputs_at_frame_stale_player_slot_returns_prediction_threshold() {
    let mut session = create_test_spectator_session().unwrap();
    let frame = Frame::new(5);
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();

    session.inputs[buffer_index][0] = PlayerInput::new(frame, 10);
    session.inputs[buffer_index][1] = PlayerInput::new(Frame::new(4), 20);

    let result = session.inputs_at_frame(frame);

    assert!(matches!(result, Err(FortressError::PredictionThreshold)));
}

#[test]
fn spectator_inputs_at_frame_newer_wrapped_player_slot_returns_too_far_behind() {
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer.clone())
        .start_spectator_session(test_addr(7300), DummySocket)
        .unwrap();
    let frame = Frame::new(5);
    let newer_wrapped_frame = Frame::new(frame.as_i32() + session.buffer_size as i32);
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();

    session.inputs[buffer_index][0] = PlayerInput::new(frame, 10);
    session.inputs[buffer_index][1] = PlayerInput::new(newer_wrapped_frame, 20);

    let result = session.inputs_at_frame(frame);

    assert!(matches!(result, Err(FortressError::SpectatorTooFarBehind)));
    assert!(observer
        .violations()
        .iter()
        .any(|violation| violation.kind == ViolationKind::FrameSync));
}

#[test]
fn spectator_frames_behind_host_routes_report_violation_to_session_observer() {
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer.clone())
        .start_spectator_session(test_addr(7350), DummySocket)
        .unwrap();

    // Force the defensive guard `current_frame > last_recv_frame`. That site
    // uses the plain `report_violation!` macro (which routes through the
    // thread-local scoped observer), unlike the session's `report_violation_to!`
    // sites which carry the observer explicitly. Without a scope installed at
    // this entry point the violation reaches only the default `TracingObserver`
    // and never the per-session observer configured via
    // `with_violation_observer` — the gap this test pins.
    session.current_frame = Frame::new(10);
    session.last_recv_frame = Frame::new(5);

    let behind = session.frames_behind_host();
    assert_eq!(
        behind, 0,
        "frames_behind_host returns 0 when current_frame exceeds last_recv_frame"
    );

    // NON-VACUITY: deleting the `let _violation_scope = self.scoped_violation_observer();`
    // line from `frames_behind_host` makes this assertion fail.
    assert!(
        observer
            .violations()
            .iter()
            .any(|violation| violation.kind == ViolationKind::FrameSync),
        "frames_behind_host violation must route to the per-session observer"
    );
}

#[test]
fn spectator_inputs_at_frame_reports_missing_host_connect_status() {
    use crate::telemetry::{push_violation_observer, CollectingObserver};

    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(
        Arc::clone(&observer) as Arc<dyn crate::telemetry::ViolationObserver>
    );
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session(test_addr(7300), DummySocket)
        .unwrap();
    let frame = Frame::new(0);
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
    session.inputs[buffer_index][0] = PlayerInput::new(frame, 4);
    session.inputs[buffer_index][1] = PlayerInput::new(frame, 5);
    // The host's connect-status table is sized to every host player by
    // construction; a shorter snapshot must be surfaced instead of silently
    // reporting the forwarded input as confirmed.
    session.host_connect_status.clear();
    session.label_committed_frame(frame);

    let inputs = session
        .inputs_at_frame(frame)
        .expect("buffered inputs remain mappable without status");

    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs[0].0, 4);
    assert_eq!(inputs[0].1, InputStatus::Confirmed);
    let messages: Vec<String> = observer
        .violations()
        .into_iter()
        .map(|violation| violation.message)
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("host_connect_status missing for player_index 0")),
        "{messages:?}"
    );
}

/// #1039: a committed input whose label is missing (the two rings out of
/// step) is surfaced as an internal error and plays `Confirmed`, never a
/// guessed frozen status.
#[test]
fn spectator_inputs_at_frame_reports_an_unlabelled_frame() {
    use crate::telemetry::{push_violation_observer, CollectingObserver};

    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(
        Arc::clone(&observer) as Arc<dyn crate::telemetry::ViolationObserver>
    );
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session(test_addr(7302), DummySocket)
        .unwrap();
    let frame = Frame::new(3);
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
    session.inputs[buffer_index][0] = PlayerInput::new(frame, 4);
    session.inputs[buffer_index][1] = PlayerInput::new(frame, 5);
    session.label_committed_frame(frame);
    session.host_connect_status[1] = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::new(1),
        epoch: 1,
    };
    // Player 1's label belongs to an older frame the slot held.
    session.labels[buffer_index][1].frame = Frame::new(2);

    let inputs = session
        .inputs_at_frame(frame)
        .expect("frame 3 is committed");

    assert_eq!(inputs[0], (4, InputStatus::Confirmed));
    assert_eq!(inputs[1], (5, InputStatus::Confirmed));
    let messages: Vec<String> = observer
        .violations()
        .into_iter()
        .map(|violation| violation.message)
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("player 1 has no label for committed frame 3")),
        "{messages:?}"
    );
}

#[test]
fn spectator_canonical_commit_reports_missing_input_slot_and_status() {
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer.clone())
        .start_spectator_session(test_addr(7303), DummySocket)
        .unwrap();
    let frame = Frame::new(0);
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
    session.host_snapshots[0][buffer_index] = Some(HostFrameSnapshot {
        frame,
        inputs: vec![
            Some(PlayerInput::new(frame, 7)),
            Some(PlayerInput::new(frame, 8)),
        ],
        status: Arc::from(vec![ConnectionStatus::default(); 2]),
        stale: StaleSlots::default(),
    });

    // The canonical snapshot is complete, but the destination ring lost its
    // per-player slots: the commit must report the missing slot and stop.
    session.inputs[buffer_index].clear();
    session.commit_canonical_snapshot(0, frame);

    // Restore the slots but strip the snapshot's status table: the input
    // commit succeeds while the status commit must report its own gap.
    // alloc-bound: test-only reconstruction at the session's validated player count.
    session.inputs[buffer_index] = vec![PlayerInput::new(Frame::NULL, 0); session.num_players];
    if let Some(snapshot) = session.host_snapshots[0][buffer_index].as_mut() {
        snapshot.status = Arc::from(Vec::<ConnectionStatus>::new());
    }

    session.commit_canonical_snapshot(0, frame);

    let messages: Vec<String> = observer
        .violations()
        .into_iter()
        .map(|violation| violation.message)
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("canonical input slot missing for player 0")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message.contains("canonical status missing for player 0")),
        "{messages:?}"
    );
}

#[test]
fn spectator_inputs_at_frame_stale_then_newer_slot_returns_too_far_behind() {
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(3)
        .unwrap()
        .with_violation_observer(observer.clone())
        .start_spectator_session(test_addr(7304), DummySocket)
        .unwrap();
    let frame = Frame::new(5);
    let newer_wrapped_frame = Frame::new(frame.as_i32() + session.buffer_size as i32);
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();

    session.inputs[buffer_index][0] = PlayerInput::new(Frame::new(4), 10);
    session.inputs[buffer_index][1] = PlayerInput::new(newer_wrapped_frame, 20);
    session.inputs[buffer_index][2] = PlayerInput::new(frame, 30);

    let result = session.inputs_at_frame(frame);

    assert!(matches!(result, Err(FortressError::SpectatorTooFarBehind)));
    assert!(observer
        .violations()
        .iter()
        .any(|violation| violation.kind == ViolationKind::FrameSync));
}

#[test]
fn spectator_redundant_host_divergence_latches_error_and_event() {
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer.clone())
        .start_spectator_session_multi(&[test_addr(7301), test_addr(7302)], DummySocket)
        .unwrap();
    session.state = SessionState::Running;
    let frame = Frame::new(0);

    queue_host_input(
        &mut session,
        0,
        frame,
        [11, 22],
        vec![ConnectionStatus::default(); 2],
    );
    session.poll_remote_clients();
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
    assert_eq!(session.inputs[buffer_index][0].input, 11_u8);

    queue_host_input(
        &mut session,
        1,
        frame,
        [99, 22],
        vec![ConnectionStatus::default(); 2],
    );
    session.poll_remote_clients();

    assert!(observer
        .violations()
        .iter()
        .any(|violation| violation.kind == ViolationKind::FrameSync));
    assert!(session.events().any(|event| {
        matches!(
            event,
            FortressEvent::SpectatorDivergence {
                frame: event_frame,
                player,
                ..
            } if event_frame == frame && player == PlayerHandle::new(0)
        )
    }));
    assert!(matches!(
        session.advance_frame(),
        Err(FortressError::SpectatorDivergence {
            frame: event_frame,
            player,
        }) if event_frame == frame && player == PlayerHandle::new(0)
    ));
}

#[test]
fn spectator_partial_host_input_conflict_latches_after_canonical_commit() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7305), test_addr(7306)], DummySocket)
        .unwrap();
    let frame = Frame::new(0);

    session.handle_host_input(
        0,
        PlayerInput::new(frame, 11),
        PlayerHandle::new(0),
        vec![ConnectionStatus::default(); 2],
        test_addr(7305),
    );
    session.handle_host_input(
        0,
        PlayerInput::new(frame, 22),
        PlayerHandle::new(1),
        vec![ConnectionStatus::default(); 2],
        test_addr(7305),
    );
    assert_eq!(session.last_recv_frame, frame);

    session.handle_host_input(
        1,
        PlayerInput::new(frame, 99),
        PlayerHandle::new(0),
        vec![ConnectionStatus::default(); 2],
        test_addr(7306),
    );

    assert!(matches!(
        session.advance_frame(),
        Err(FortressError::SpectatorDivergence {
            frame: event_frame,
            player,
        }) if event_frame == frame && player == PlayerHandle::new(0)
    ));
}

// Completeness-Critic #2 arbitration (A): divergent dropped-slot streams that
// land on DIFFERENT frames per host (non-overlapping at commit time). Host 0
// commits frames 0..=2 ahead of any other host; then host 1 forwards a
// DIVERGENT player-0 value for one of those already-committed frames. The
// claim is that the staged-disagreement first loop returns None (no overlap)
// and divergence is silently missed. This test pins the ACTUAL behavior of the
// SECOND block (committed-frame comparison) in detect_staged_input_disagreement
// and is NON-VACUOUS: mutating the `committed_input.equal(&input, true)` guard
// to a no-op makes it fail (confirmed during arbitration).
#[test]
fn spectator_nonoverlapping_divergent_late_stream_latches_divergence() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(
            &[test_addr(7401), test_addr(7402), test_addr(7403)],
            DummySocket,
        )
        .unwrap();
    let status = vec![ConnectionStatus::default(); 2];

    // Host 0 races ahead and the spectator commits frames 0,1,2 from it alone.
    // Hosts 1 and 2 have NOT delivered these frames yet, so the staged
    // first-loop comparison finds None and the canonical-commit comparison
    // (detect_snapshot_disagreement) also finds None for the other hosts.
    for f in 0..=2 {
        let frame = Frame::new(f);
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(frame, 11),
            PlayerHandle::new(0),
            status.clone(),
            test_addr(7401),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(frame, 22),
            PlayerHandle::new(1),
            status.clone(),
            test_addr(7401),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(2));

    // Now host 1 forwards a DIVERGENT player-0 value (99) for frame 1, which is
    // already committed (1 <= last_recv_frame == 2). Non-overlapping at commit.
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 99),
        PlayerHandle::new(0),
        status,
        test_addr(7402),
    );

    assert!(
        session.spectator_divergence.is_some(),
        "non-overlapping late divergent stream must be caught by the committed-frame block"
    );
    assert!(matches!(
        session.advance_frame(),
        Err(FortressError::SpectatorDivergence {
            frame: event_frame,
            player,
        }) if event_frame == Frame::new(1) && player == PlayerHandle::new(0)
    ));
}

// Completeness-Critic #2 arbitration (B): the c25fc1f playback analog. Player 1
// is the dropped slot. Two hosts froze it at DIFFERENT freeze frames and the
// committed value at the AGREED freeze frame F is what the spectator's
// freeze-bypass (`frame_label`) plays back for every frame > F. This test
// proves the freeze-bypass introduces no NEW silent divergence: the value
// played back at frames > F is exactly `self.inputs[F]`, whose correctness is
// guarded by the same disagreement detection at frame F. Host 1 commits the
// agreed freeze frame F=1 (canonical, value 50). Host 0 then forwards a
// DIVERGENT value (60) for the SAME frame F=1; the late committed-frame block
// catches it before any frame > F can play back a divergent frozen value.
#[test]
fn spectator_frozen_slot_divergent_value_at_freeze_frame_latches_before_playback() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7411), test_addr(7412)], DummySocket)
        .unwrap();
    // Player 1 dropped at freeze frame F = 1 on both hosts.
    let dropped = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::new(1),
        epoch: 0,
    };
    let status = vec![ConnectionStatus::default(), dropped];

    // Frame 0: agreed by both (player 1 still confirmed for setup).
    // Host 0 is canonical and commits frames 0 and 1 first (value 50 at F=1).
    for (frame, p1) in [(Frame::new(0), 40_u8), (Frame::new(1), 50_u8)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(frame, 11),
            PlayerHandle::new(0),
            status.clone(),
            test_addr(7411),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(frame, p1),
            PlayerHandle::new(1),
            status.clone(),
            test_addr(7411),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(1));
    let f1_index = Frame::new(1).buffer_index(session.buffer_size).unwrap();
    // Committed value at freeze frame F=1 is host 0's value (50). The freeze
    // playback would surface THIS value for every frame > 1.
    assert_eq!(session.inputs[f1_index][1].input, 50_u8);

    // Host 0 advances to frame 2 so F=1 < live edge (freeze playback active).
    // test:
    session.handle_host_input(
        0,
        PlayerInput::new(Frame::new(2), 12),
        PlayerHandle::new(0),
        status.clone(),
        test_addr(7411),
    );
    // (player 1 is dropped; host stops forwarding new player-1 inputs)
    assert_eq!(session.last_recv_frame, Frame::new(1));

    // Host 1 NOW forwards its DIVERGENT frozen value (60) for the freeze frame
    // F=1. This is the value the mesh actually agreed; if it is silently
    // dropped, the spectator plays back host 0's stale 50 for every frame > 1.
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 60),
        PlayerHandle::new(1),
        status,
        test_addr(7412),
    );

    assert!(
        session.spectator_divergence.is_some(),
        "divergent value at the freeze frame must latch before freeze playback can serve it"
    );
    assert!(matches!(
        session.advance_frame(),
        Err(FortressError::SpectatorDivergence {
            frame: event_frame,
            player,
        }) if event_frame == Frame::new(1) && player == PlayerHandle::new(1)
    ));
}

// Completeness-Critic #2 arbitration (C): the TRUE non-overlapping gap. The
// dropped slot (player 1) is frozen at DIFFERENT freeze frames per host under
// asymmetric loss. Host 0 (ALWAYS canonical, index 0, connected) froze HIGH at
// F_A = 2 with value 50. Host 1 received the dropped peer only through F_B = 1
// and froze at the mesh-agreed value 60 (the global-min freeze frame). Because
// host 0 is canonical, the spectator's host_connect_status freezes at F_A = 2,
// and the freeze-bypass plays back self.inputs[2] (= 50) for every frame >= 2.
// Host 1 never forwarded player 1 at frame 2 (its last received was frame 1),
// so there is NO host-1 snapshot at frame 2 to compare against -- the
// non-overlapping region. The mesh value 60 (host 1's frozen value at its lower
// freeze frame) is never reconciled. If divergence is silently missed, this is
// the spectator analog of the c25fc1f asymmetric-loss desync.
#[test]
fn spectator_asymmetric_freeze_frame_nonoverlapping_region_converges_to_global_min() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7421), test_addr(7422)], DummySocket)
        .unwrap();

    // Frame 0: both hosts agree, player 1 still connected.
    let connected = vec![ConnectionStatus::default(); 2];
    // test:
    session.handle_host_input(
        0,
        PlayerInput::new(Frame::new(0), 11),
        PlayerHandle::new(0),
        connected.clone(),
        test_addr(7421),
    );
    // test:
    session.handle_host_input(
        0,
        PlayerInput::new(Frame::new(0), 40),
        PlayerHandle::new(1),
        connected.clone(),
        test_addr(7421),
    );
    assert_eq!(session.last_recv_frame, Frame::new(0));

    // Host 0 froze player 1 HIGH at F_A = 2 (drop detected late). It forwards
    // player 1 through frame 2 with value 50, reporting disconnected@last_frame=2.
    let dropped_at_2 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        },
    ];
    // CRITICAL: at the OVERLAPPING frame 1 host 0 forwards the SAME value the
    // mesh agreed (60) so the overlap region is clean. Only at frame 2 (the
    // NON-overlapping region, where host 1 never forwarded player 1) does host
    // 0's later-frozen value 50 appear. This isolates the divergence to the
    // non-overlapping frozen region exactly as the finding describes.
    for (frame, p1) in [(Frame::new(1), 60_u8), (Frame::new(2), 50_u8)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(frame, 12),
            PlayerHandle::new(0),
            dropped_at_2.clone(),
            test_addr(7421),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(frame, p1),
            PlayerHandle::new(1),
            dropped_at_2.clone(),
            test_addr(7421),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(2));

    // Host 1 received player 1 only through F_B = 1 and froze at the mesh-agreed
    // value 60 (global-min freeze). It forwards player 0 through frame 2 (to
    // overlap host 0 on player 0) and player 1 ONLY through frame 1 with 60.
    let dropped_at_1 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(1),
            epoch: 0,
        },
    ];
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(0), 11),
        PlayerHandle::new(0),
        connected.clone(),
        test_addr(7422),
    );
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(0), 40),
        PlayerHandle::new(1),
        connected,
        test_addr(7422),
    );
    // Host 1's DIVERGENT frozen player-1 value 60 at its freeze frame F_B = 1.
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 12),
        PlayerHandle::new(0),
        dropped_at_1.clone(),
        test_addr(7422),
    );
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 60),
        PlayerHandle::new(1),
        dropped_at_1.clone(),
        test_addr(7422),
    );
    // Host 1 forwards player 0 at frame 2 (overlap on the live slot) but NOT
    // player 1 (frozen below frame 2).
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(2), 12),
        PlayerHandle::new(0),
        dropped_at_1,
        test_addr(7422),
    );

    // Without the global-min freeze-frame convergence, the spectator silently
    // freezes player 1 at host 0's HIGH frame F_A = 2 and replays
    // self.inputs[2][1] = 50 for every frame >= 2 while the mesh agreed on 60
    // -- a silent cross-host desync in the non-overlapping region. With the fix,
    // the freeze frame converges DOWN to the global-min F_B = 1 across all
    // connected hosts and the spectator replays the mesh-agreed value 60.
    assert!(
        session.spectator_divergence.is_none(),
        "asymmetric freeze frames must converge, not fail closed (matches the \
             existing convergence design)"
    );
    assert_eq!(
        session.host_connect_status[1].last_frame,
        Frame::new(1),
        "freeze frame must converge DOWN to the global-min F_B = 1"
    );
    let played_frame2 = session.inputs_at_frame(Frame::new(2)).unwrap();
    assert_eq!(
        played_frame2[1].0, 60_u8,
        "dropped slot must replay the mesh-agreed frozen value (60), not host 0's stale 50"
    );
    assert_eq!(played_frame2[1].1, InputStatus::Disconnected);
}

// Completeness-Critic #2 coverage (commit-time path). Same asymmetric-loss
// mesh as `spectator_asymmetric_freeze_frame_nonoverlapping_region_converges_to_global_min`,
// but the distinguishing ORDERING exercises `converged_drop_status` (the
// commit-time fold), NOT `converge_latched_drop_status` (the late-arrival fold).
// Here the non-canonical lower-`F` host (host 1, F_B = 1) has its snapshots for
// EVERY frame STAGED BEFORE the canonical higher-`F` host (host 0, F_A = 2)
// commits them. When host 0 finally arrives and the spectator commits frame 2,
// host 1's frame-2 snapshot (player 1 disconnected@last_frame=1) is already
// staged, so the commit-time fold lowers host 0's freeze frame DOWN to the
// global-min F_B = 1 at COMMIT time -- before any late-arrival fold could run.
// (`host_connect_status[1]` is never disconnected while only host 1 is staged,
// so the late-arrival path is inert throughout.) This pins the commit-time path
// that the late-arrival test leaves unverified.
#[test]
fn spectator_asymmetric_freeze_frame_converges_at_commit_time_when_lower_host_staged_first() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7431), test_addr(7432)], DummySocket)
        .unwrap();

    let connected = vec![ConnectionStatus::default(); 2];
    // Host 1 received player 1 only through F_B = 1 and froze at the mesh-agreed
    // value 60 (the global-min freeze frame).
    let dropped_at_1 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(1),
            epoch: 0,
        },
    ];

    // ORDERING: deliver ALL of host 1's snapshots FIRST so they are STAGED
    // before host 0 (the canonical committer) arrives. Nothing commits yet --
    // host 0 (index 0, always connected) is canonical and not yet staged.
    // Frame 0: player 1 still connected (value 40).
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(0), 11),
        PlayerHandle::new(0),
        connected.clone(),
        test_addr(7432),
    );
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(0), 40),
        PlayerHandle::new(1),
        connected.clone(),
        test_addr(7432),
    );
    // Frame 1: host 1 freezes player 1 at F_B = 1 with the mesh-agreed value 60.
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 12),
        PlayerHandle::new(0),
        dropped_at_1.clone(),
        test_addr(7432),
    );
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 60),
        PlayerHandle::new(1),
        dropped_at_1.clone(),
        test_addr(7432),
    );
    // Frame 2: host 1 forwards player 0 (overlap on the live slot) but NOT
    // player 1 (frozen below frame 2). Its frame-2 snapshot still reports player
    // 1 disconnected@last_frame=1 -- the lower freeze frame the commit-time fold
    // must read when host 0 commits frame 2.
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(2), 12),
        PlayerHandle::new(0),
        dropped_at_1,
        test_addr(7432),
    );
    // Nothing has committed yet: the canonical host (0) is not staged.
    assert_eq!(session.last_recv_frame, Frame::NULL);
    // The late-arrival path is inert: player 1 is not yet disconnected in
    // host_connect_status because no frame has committed.
    assert!(!session.host_connect_status[1].disconnected);

    // NOW host 0 (canonical, froze player 1 HIGH at F_A = 2) arrives. Frame 0:
    // player 1 connected, value 40.
    // test:
    session.handle_host_input(
        0,
        PlayerInput::new(Frame::new(0), 11),
        PlayerHandle::new(0),
        connected.clone(),
        test_addr(7431),
    );
    // test:
    session.handle_host_input(
        0,
        PlayerInput::new(Frame::new(0), 40),
        PlayerHandle::new(1),
        connected,
        test_addr(7431),
    );
    // Host 0 froze player 1 HIGH at F_A = 2. At the OVERLAPPING frame 1 it
    // forwards the SAME mesh-agreed value (60) so the overlap region is clean;
    // only at frame 2 (the non-overlapping region) does its later-frozen value
    // 50 appear.
    let dropped_at_2 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(Frame::new(1), 60_u8), (Frame::new(2), 50_u8)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(frame, 12),
            PlayerHandle::new(0),
            dropped_at_2.clone(),
            test_addr(7431),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(frame, p1),
            PlayerHandle::new(1),
            dropped_at_2.clone(),
            test_addr(7431),
        );
    }
    // Host 0's frame-2 arrival cascades the commit of frames 0,1,2. At the
    // commit of frame 2, host 1's frame-2 snapshot (disconnected@1) is already
    // staged, so `converged_drop_status` folds host 0's freeze frame (2) DOWN to
    // the global-min F_B = 1 at COMMIT time.
    assert_eq!(session.last_recv_frame, Frame::new(2));

    assert!(
        session.spectator_divergence.is_none(),
        "asymmetric freeze frames must converge at commit time, not fail closed"
    );
    assert_eq!(
        session.host_connect_status[1].last_frame,
        Frame::new(1),
        "commit-time fold must converge the freeze frame DOWN to the global-min F_B = 1"
    );
    let played_frame2 = session.inputs_at_frame(Frame::new(2)).unwrap();
    assert_eq!(
        played_frame2[1].0, 60_u8,
        "dropped slot must replay the mesh-agreed frozen value (60), not host 0's stale 50"
    );
    assert_eq!(played_frame2[1].1, InputStatus::Disconnected);
}

#[test]
fn spectator_partial_host_input_conflict_latches_before_canonical_commit() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7307), test_addr(7308)], DummySocket)
        .unwrap();
    let frame = Frame::new(0);

    session.handle_host_input(
        1,
        PlayerInput::new(frame, 99),
        PlayerHandle::new(0),
        vec![ConnectionStatus::default(); 2],
        test_addr(7308),
    );
    assert_eq!(session.last_recv_frame, Frame::NULL);

    session.handle_host_input(
        0,
        PlayerInput::new(frame, 11),
        PlayerHandle::new(0),
        vec![ConnectionStatus::default(); 2],
        test_addr(7307),
    );

    assert!(session.events().any(|event| {
        matches!(
            event,
            FortressEvent::SpectatorDivergence {
                frame: event_frame,
                player,
                primary_addr,
                conflicting_addr,
            } if event_frame == frame
                && player == PlayerHandle::new(0)
                && primary_addr == test_addr(7307)
                && conflicting_addr == test_addr(7308)
        )
    }));
    assert!(matches!(
        session.advance_frame(),
        Err(FortressError::SpectatorDivergence {
            frame: event_frame,
            player,
        }) if event_frame == frame && player == PlayerHandle::new(0)
    ));
}

#[test]
fn spectator_pending_primary_disconnect_allows_unresolved_failover_without_divergence() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7311), test_addr(7312)], DummySocket)
        .unwrap();
    let frame = Frame::new(0);
    let status = vec![ConnectionStatus::default(); 2];

    session.handle_host_input(
        0,
        PlayerInput::new(frame, 99),
        PlayerHandle::new(0),
        status.clone(),
        test_addr(7311),
    );
    assert_eq!(session.last_recv_frame, Frame::NULL);

    session.disconnecting_hosts.push(0);
    session.handle_host_input(
        1,
        PlayerInput::new(frame, 11),
        PlayerHandle::new(0),
        status.clone(),
        test_addr(7312),
    );
    session.handle_host_input(
        1,
        PlayerInput::new(frame, 22),
        PlayerHandle::new(1),
        status,
        test_addr(7312),
    );

    assert!(session.spectator_divergence.is_none());
    assert!(!session
        .events()
        .any(|event| { matches!(event, FortressEvent::SpectatorDivergence { .. }) }));
    assert_eq!(session.last_recv_frame, frame);
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
    assert_eq!(session.inputs[buffer_index][0].input, 11_u8);
    assert_eq!(session.inputs[buffer_index][1].input, 22_u8);
}

#[test]
fn spectator_same_poll_later_disconnect_is_excluded_before_earlier_input() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7313), test_addr(7314)], DummySocket)
        .unwrap();
    let frame = Frame::new(0);
    let status = vec![ConnectionStatus::default(); 2];

    session.handle_host_input(
        1,
        PlayerInput::new(frame, 99),
        PlayerHandle::new(0),
        status.clone(),
        test_addr(7314),
    );
    assert_eq!(session.last_recv_frame, Frame::NULL);

    queue_host_disconnect_input(&mut session, 1, frame, [99, 22], status.clone());
    queue_host_input(&mut session, 0, frame, [11, 22], status);
    session.poll_remote_clients();

    assert_eq!(session.num_hosts(), 1);
    assert!(session.spectator_divergence.is_none());
    assert!(!session
        .events()
        .any(|event| { matches!(event, FortressEvent::SpectatorDivergence { .. }) }));
    assert_eq!(session.last_recv_frame, frame);
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
    assert_eq!(session.inputs[buffer_index][0].input, 11_u8);
    assert_eq!(session.inputs[buffer_index][1].input, 22_u8);
}

#[test]
fn spectator_same_host_input_before_disconnect_is_preserved() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session(test_addr(7315), DummySocket)
        .unwrap();
    let frame = Frame::new(0);
    let status = vec![ConnectionStatus::default(); 2];

    queue_host_input(&mut session, 0, frame, [11, 22], status.clone());
    queue_host_disconnect_input(&mut session, 0, frame, [11, 22], status);
    session.poll_remote_clients();

    assert_eq!(session.num_hosts(), 0);
    assert!(session.spectator_divergence.is_none());
    assert_eq!(session.last_recv_frame, frame);
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
    assert_eq!(session.inputs[buffer_index][0].input, 11_u8);
    assert_eq!(session.inputs[buffer_index][1].input, 22_u8);
}

#[test]
fn spectator_disconnect_packet_preserves_final_inputs() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session(test_addr(7316), DummySocket)
        .unwrap();
    let frame = Frame::new(0);
    let status = vec![ConnectionStatus::default(); 2];

    queue_host_disconnect_input(&mut session, 0, frame, [11, 22], status);
    session.poll_remote_clients();

    assert_eq!(session.num_hosts(), 0);
    assert!(session.spectator_divergence.is_none());
    assert_eq!(session.last_recv_frame, frame);
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
    assert_eq!(session.inputs[buffer_index][0].input, 11_u8);
    assert_eq!(session.inputs[buffer_index][1].input, 22_u8);
}

#[test]
fn spectator_goodbye_before_final_input_preserves_the_input() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session(test_addr(7319), DummySocket)
        .unwrap();
    let frame = Frame::new(0);
    let status = vec![ConnectionStatus::default(); 2];

    session.hosts[0].force_running_for_tests();
    session.hosts[0].handle_message(&Message {
        header: MessageHeader::new(1),
        body: MessageBody::Goodbye(Goodbye { reason: 0 }),
    });
    session.hosts[0].handle_message(&spectator_input_message(frame, [11, 22], status));
    session.poll_remote_clients();

    assert_eq!(session.num_hosts(), 0);
    assert!(session.spectator_divergence.is_none());
    assert_eq!(session.last_recv_frame, frame);
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
    assert_eq!(session.inputs[buffer_index][0].input, 11_u8);
    assert_eq!(session.inputs[buffer_index][1].input, 22_u8);
}

#[test]
fn spectator_late_final_input_after_host_removal_reports_terminal_truncation() {
    let host = test_addr(7320);
    let messages = Arc::new(std::sync::Mutex::new(vec![(
        host,
        Message {
            header: MessageHeader::new(1),
            body: MessageBody::Goodbye(Goodbye { reason: 0 }),
        },
    )]));
    let socket = QueuedReceiveSocket {
        messages: Arc::clone(&messages),
    };
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .expect("num_players")
        .start_spectator_session(host, socket)
        .expect("spectator session");
    session.hosts[0].force_running_for_tests();

    session.poll_remote_clients();
    assert_eq!(session.num_hosts(), 0);
    assert_eq!(
        session.current_state(),
        SessionState::Synchronizing,
        "the host left before this spectator ever synchronized"
    );

    // The host's final input arrives in a later poll, after its slot was
    // removed. It cannot be attributed to a host anymore.
    messages.lock().expect("message queue lock").push((
        host,
        spectator_input_message(
            Frame::new(0),
            [11, 22],
            vec![ConnectionStatus::default(); 2],
        ),
    ));
    session.poll_remote_clients();
    assert_eq!(session.metrics().unknown_source_packets, 1);
    assert_eq!(session.last_recv_frame, Frame::NULL);

    // The buffered prefix is exhausted and no host remains: report the
    // truncation explicitly instead of the transient PredictionThreshold.
    assert!(matches!(
        session.advance_frame(),
        Err(FortressError::SpectatorStreamEnded { frame }) if frame == Frame::new(0)
    ));
    assert!(
        matches!(
            session.advance_frame(),
            Err(FortressError::SpectatorStreamEnded { frame }) if frame == Frame::new(0)
        ),
        "the terminal state must be stable across retries"
    );
}

#[test]
fn spectator_all_hosts_disconnect_with_conflict_latches_divergence() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7317), test_addr(7318)], DummySocket)
        .unwrap();
    let frame = Frame::new(0);
    let status = vec![ConnectionStatus::default(); 2];

    queue_host_disconnect_input(&mut session, 0, frame, [11, 22], status.clone());
    queue_host_disconnect_input(&mut session, 1, frame, [99, 22], status);
    session.poll_remote_clients();

    assert_eq!(session.num_hosts(), 0);
    assert!(matches!(
        session.spectator_divergence,
        Some(SpectatorDivergenceState {
            frame: event_frame,
            player,
            ..
        }) if event_frame == frame && player == PlayerHandle::new(0)
    ));
    assert!(session.events().any(|event| {
        matches!(
            event,
            FortressEvent::SpectatorDivergence {
                frame: event_frame,
                player,
                ..
            } if event_frame == frame && player == PlayerHandle::new(0)
        )
    }));
    assert!(matches!(
        session.advance_frame(),
        Err(FortressError::SpectatorDivergence {
            frame: event_frame,
            player,
        }) if event_frame == frame && player == PlayerHandle::new(0)
    ));
}

#[test]
fn spectator_host_frame_snapshot_keeps_packet_status_per_frame() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7309)], DummySocket)
        .unwrap();
    let frame0 = Frame::new(0);
    let frame1 = Frame::new(1);
    let status0 = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: frame0,
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: false,
            last_frame: frame0,
            epoch: 0,
        },
    ];
    let status1 = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: frame1,
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: true,
            last_frame: frame1,
            epoch: 0,
        },
    ];

    queue_host_input(&mut session, 0, frame0, [0, 0], status0.clone());
    queue_host_input(&mut session, 0, frame1, [1, 2], status1.clone());
    session.poll_remote_clients();

    let frame0_index = frame0.buffer_index(session.buffer_size).unwrap();
    let frame1_index = frame1.buffer_index(session.buffer_size).unwrap();
    assert_eq!(
        session.host_snapshots[0][frame0_index]
            .as_ref()
            .unwrap()
            .status
            .as_ref(),
        status0.as_slice()
    );
    assert_eq!(
        session.host_snapshots[0][frame1_index]
            .as_ref()
            .unwrap()
            .status
            .as_ref(),
        status1.as_slice()
    );
}

#[test]
fn spectator_connection_status_merge_converges_freeze_and_follows_reactivation() {
    // (disconnected, disconnected) -> converge freeze frame DOWN to the min;
    // never raise an already-frozen slot's freeze frame.
    let mut both_disc = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::new(5),
        epoch: 0,
    };
    let outcome = merge_connection_status(
        &mut both_disc,
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(8),
            epoch: 0,
        },
        ReactivationProvenance::Witnessed,
    );
    assert_eq!(outcome, MergeOutcome::NoTransition);
    assert_eq!(
        both_disc,
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(5),
            epoch: 0,
        },
        "both-disconnected must take the min freeze frame, never raise it"
    );
    let outcome = merge_connection_status(
        &mut both_disc,
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(3),
            epoch: 0,
        },
        ReactivationProvenance::Unwitnessed,
    );
    assert_eq!(outcome, MergeOutcome::NoTransition);
    assert_eq!(
        both_disc,
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(3),
            epoch: 0,
        },
        "both-disconnected converges further down to a lower incoming freeze"
    );

    // (disconnected, connected) + Witnessed -> FOLLOW the reactivation:
    // become connected at the incoming last_frame (preserves hot-join
    // re-open; no regression vs the old raw overwrite).
    let mut reactivating = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::new(2),
        epoch: 0,
    };
    let outcome = merge_connection_status(
        &mut reactivating,
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(10),
            epoch: 0,
        },
        ReactivationProvenance::Witnessed,
    );
    assert_eq!(
        outcome,
        MergeOutcome::FollowedReactivation,
        "a witnessed follow must signal the caller to consume the witnesses"
    );
    assert_eq!(
        reactivating,
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(10),
            epoch: 0,
        },
        "disconnected+incoming-connected must follow a witnessed reactivation"
    );

    // (disconnected, connected) + Unwitnessed -> keep the frozen label: a
    // stale-connected gossip from a host that never witnessed the latched
    // drop must not resurrect it (critic #1 reactivation residual).
    let mut stale_resurrect = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::new(2),
        epoch: 0,
    };
    let outcome = merge_connection_status(
        &mut stale_resurrect,
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(10),
            epoch: 0,
        },
        ReactivationProvenance::Unwitnessed,
    );
    assert_eq!(outcome, MergeOutcome::NoTransition);
    assert_eq!(
        stale_resurrect,
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        },
        "disconnected+incoming-connected must NOT be followed without witness provenance"
    );

    // (connected, disconnected) -> adopt the drop at the incoming freeze frame.
    let mut newly_dropped = ConnectionStatus {
        disconnected: false,
        last_frame: Frame::new(7),
        epoch: 0,
    };
    let outcome = merge_connection_status(
        &mut newly_dropped,
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(4),
            epoch: 0,
        },
        ReactivationProvenance::Unwitnessed,
    );
    assert_eq!(
        outcome,
        MergeOutcome::AdoptedDrop,
        "an adopt must signal the caller to re-arm the committing host's witness"
    );
    assert_eq!(
        newly_dropped,
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(4),
            epoch: 0,
        },
        "connected+incoming-disconnected must adopt the new drop"
    );

    // (connected, connected) -> advance via max.
    let mut both_conn = ConnectionStatus {
        disconnected: false,
        last_frame: Frame::new(4),
        epoch: 0,
    };
    let outcome = merge_connection_status(
        &mut both_conn,
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(9),
            epoch: 0,
        },
        ReactivationProvenance::Unwitnessed,
    );
    assert_eq!(outcome, MergeOutcome::NoTransition);
    assert_eq!(
        both_conn,
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(9),
            epoch: 0,
        },
        "both-connected must advance the last_frame via max"
    );
}

#[test]
fn spectator_same_frame_redundant_host_cannot_refresh_or_disconnect_shared_status() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7310), test_addr(7311)], DummySocket)
        .unwrap();
    let frame = Frame::new(0);
    let fresh_status = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: frame,
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: false,
            last_frame: frame,
            epoch: 0,
        },
    ];

    queue_host_input(&mut session, 0, frame, [11, 22], fresh_status);
    session.poll_remote_clients();
    assert_eq!(session.last_recv_frame, frame);
    assert_eq!(
        session.host_connect_status,
        vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: frame,
                epoch: 0,
            },
            ConnectionStatus {
                disconnected: false,
                last_frame: frame,
                epoch: 0,
            },
        ]
    );

    let stale_same_frame_status = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(99),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(3),
            epoch: 0,
        },
    ];
    queue_host_input(&mut session, 1, frame, [11, 22], stale_same_frame_status);
    session.poll_remote_clients();

    assert_eq!(
        session.host_connect_status,
        vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: frame,
                epoch: 0,
            },
            ConnectionStatus {
                disconnected: false,
                last_frame: frame,
                epoch: 0,
            },
        ]
    );
}

#[test]
fn spectator_lower_priority_snapshot_is_provisional_until_primary_arrives() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7320), test_addr(7321)], DummySocket)
        .unwrap();
    // The primary is synchronized, but sends nothing yet.
    session.hosts[0].force_running_for_tests();
    let frame = Frame::new(0);
    let lower_status = vec![
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(4),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(4),
            epoch: 0,
        },
    ];
    queue_host_input(&mut session, 1, frame, [11, 22], lower_status);
    session.poll_remote_clients();
    assert_eq!(session.last_recv_frame, Frame::NULL);

    let primary_status = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: frame,
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: false,
            last_frame: frame,
            epoch: 0,
        },
    ];
    queue_host_input(&mut session, 0, frame, [11, 22], primary_status);
    session.poll_remote_clients();

    assert_eq!(session.last_recv_frame, frame);
    assert_eq!(
        session.host_connect_status,
        vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: frame,
                epoch: 0,
            },
            ConnectionStatus {
                disconnected: false,
                last_frame: frame,
                epoch: 0,
            },
        ]
    );
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
    assert_eq!(session.inputs[buffer_index][0].input, 11_u8);
    assert_eq!(session.inputs[buffer_index][1].input, 22_u8);
}

/// #1201: host 0 never synchronizes. The synchronized host plays, also what it sends together with
/// its goodbye.
#[test]
fn a_host_that_never_synchronizes_does_not_hold_back_the_others() {
    let mut session = three_hosts_and_the_first_never_answers();
    let status = vec![ConnectionStatus::default(); 2];
    queue_host_input(&mut session, 1, Frame::new(0), [11, 22], status.clone());
    queue_host_input(&mut session, 2, Frame::new(0), [11, 22], status.clone());
    session.poll_remote_clients();
    assert_eq!(session.last_recv_frame, Frame::new(0));

    // Each input is sent as the XOR with the one before.
    queue_host_disconnect_input(&mut session, 1, Frame::new(1), [1, 1], status.clone());
    queue_host_disconnect_input(&mut session, 2, Frame::new(1), [1, 1], status);
    session.poll_remote_clients();
    assert_eq!(session.last_recv_frame, Frame::new(1));
    assert_eq!(session.inputs[1][0].input, 10_u8);
    assert_eq!(session.inputs[1][1].input, 23_u8);
    assert_eq!(session.num_hosts(), 1);
    assert!(session.spectator_divergence.is_none());
}

/// #1201: two hosts that leave in one poll are compared when no other host is synchronized.
#[test]
fn leaving_hosts_are_compared_when_the_remaining_one_never_synchronized() {
    let mut session = three_hosts_and_the_first_never_answers();
    let status = vec![ConnectionStatus::default(); 2];
    queue_host_disconnect_input(&mut session, 1, Frame::new(0), [11, 22], status.clone());
    queue_host_disconnect_input(&mut session, 2, Frame::new(0), [11, 99], status);
    session.poll_remote_clients();
    assert!(session.spectator_divergence.is_some());
}

fn three_hosts_and_the_first_never_answers() -> SpectatorSession<TestConfig> {
    let hosts = [test_addr(7325), test_addr(7326), test_addr(7327)];
    deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&hosts, DummySocket)
        .unwrap()
}

#[test]
fn spectator_disconnected_primary_promotes_next_host_for_unresolved_frame() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7330), test_addr(7331)], DummySocket)
        .unwrap();
    // The primary is synchronized, but sends nothing yet.
    session.hosts[0].force_running_for_tests();
    let frame = Frame::new(0);
    let promoted_status = vec![
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(4),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: false,
            last_frame: frame,
            epoch: 0,
        },
    ];
    queue_host_input(&mut session, 1, frame, [31, 32], promoted_status);
    session.poll_remote_clients();
    assert_eq!(session.last_recv_frame, Frame::NULL);

    session.remove_disconnected_hosts(vec![0]);
    session.try_commit_ready_frames();

    assert_eq!(session.last_recv_frame, frame);
    let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
    assert_eq!(session.inputs[buffer_index][0].input, 31_u8);
    assert_eq!(session.inputs[buffer_index][1].input, 32_u8);
    assert_eq!(
        session.host_connect_status,
        vec![
            ConnectionStatus {
                disconnected: true,
                last_frame: Frame::new(4),
                epoch: 0,
            },
            ConnectionStatus {
                disconnected: false,
                last_frame: frame,
                epoch: 0,
            },
        ]
    );
}

/// Two hosts on a 4-slot ring, the primary (host 0) silent and canonical, and
/// host 1 forwarding `frames` from frame 0. Returns the session after one poll,
/// and the observer collecting its violations.
fn secondary_forwarding_past_a_silent_primary(
    frames: i32,
) -> (
    SpectatorSession<TestConfig>,
    Arc<crate::telemetry::CollectingObserver>,
) {
    use crate::SpectatorConfig;

    let observer = Arc::new(crate::telemetry::CollectingObserver::new());
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer.clone())
        .with_spectator_config(SpectatorConfig {
            buffer_size: 4,
            ..SpectatorConfig::default()
        })
        .start_spectator_session_multi(&[test_addr(7335), test_addr(7336)], DummySocket)
        .unwrap();
    // The primary is synchronized, but sends nothing yet.
    session.hosts[0].force_running_for_tests();
    for frame in 0..frames {
        let input = u8::try_from(frame).unwrap();
        let status = vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(frame),
                epoch: 0,
            };
            2
        ];
        queue_host_input(&mut session, 1, Frame::new(frame), [input, input], status);
    }
    session.poll_remote_clients();
    assert_eq!(
        session.last_recv_frame,
        Frame::NULL,
        "the silent primary is canonical"
    );
    (session, observer)
}

/// #1147: while a silent primary stays canonical, a lower-priority host keeps
/// staging. One ring of frames fits and commits once that host is promoted.
/// Its next frame would overwrite unresolved frame 0, which it already acked
/// and will not resend, so the spectator drops that host and reports it.
#[test]
fn spectator_drops_a_secondary_host_that_runs_a_ring_past_an_unresolved_frame() {
    let (mut fits, _) = secondary_forwarding_past_a_silent_primary(4);
    assert_eq!(fits.num_hosts(), 2, "one full ring is still stageable");
    fits.remove_disconnected_hosts(vec![0]);
    fits.try_commit_ready_frames();
    assert_eq!(fits.last_recv_frame, Frame::new(3));

    // A slot whose frame is resolved, even the last resolved one, is free.
    let (mut reuses, _) = secondary_forwarding_past_a_silent_primary(4);
    let status_at_0 = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(0),
            epoch: 0,
        };
        2
    ];
    queue_host_input(&mut reuses, 0, Frame::new(0), [0, 0], status_at_0);
    reuses.poll_remote_clients();
    assert_eq!(reuses.last_recv_frame, Frame::new(0));
    let status_at_4 = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(4),
            epoch: 0,
        };
        2
    ];
    queue_host_input(&mut reuses, 1, Frame::new(4), [4, 4], status_at_4);
    reuses.poll_remote_clients();
    assert_eq!(
        reuses.num_hosts(),
        2,
        "frame 4 reuses resolved frame 0's slot"
    );

    // Frames 4 and 5 both overrun: four input events from one host.
    let (mut overruns, observer) = secondary_forwarding_past_a_silent_primary(6);
    let overrun_reports = observer
        .violations()
        .into_iter()
        .filter(|violation| {
            violation
                .message
                .contains("a whole buffer past its unresolved frame")
        })
        .count();
    assert_eq!(overrun_reports, 1, "one report per dropped host");
    assert_eq!(overruns.num_hosts(), 1, "the host past the ring is dropped");
    assert_eq!(overruns.hosts[0].peer_addr(), test_addr(7335));
    assert!(overruns.events().any(
        |event| matches!(event, FortressEvent::Disconnected { addr } if addr == test_addr(7336))
    ));
}

/// #1147: after a divergence latch nothing commits again, so `last_recv_frame`
/// stays put. A host running a ring past it is not dropped then: the session
/// is already terminal, and a `Disconnected` for a live host would mislead.
#[test]
fn spectator_keeps_hosts_that_overrun_after_a_divergence_latch() {
    let (mut session, _) = secondary_forwarding_past_a_silent_primary(4);
    session.latch_spectator_divergence(
        Frame::new(0),
        PlayerHandle::new(0),
        test_addr(7335),
        test_addr(7336),
    );
    drop(session.events());
    let status_at_4 = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(4),
            epoch: 0,
        };
        2
    ];
    queue_host_input(&mut session, 1, Frame::new(4), [4, 4], status_at_4);
    session.poll_remote_clients();
    assert_eq!(session.num_hosts(), 2);
    assert!(!session
        .events()
        .any(|event| matches!(event, FortressEvent::Disconnected { .. })));
}

#[test]
fn multi_host_later_canonical_snapshot_does_not_raise_disconnect_freeze_frame() {
    // Regression for the spectator freeze-frame-RAISE bug (N-PLAYER-DESYNC-AUDIT.md,
    // completeness critic #1): with >=2 redundant hosts under asymmetric loss the
    // per-frame canonical host oscillates. A later canonical host that reports a
    // dropped slot disconnected at a HIGHER freeze last_frame used to RAW-OVERWRITE
    // the spectator's already-frozen label, raising its freeze frame so the public
    // input-status path then returned Confirmed for frames the mesh had already
    // frozen -> silent spectator divergence. The reactivation-safe merge converges
    // a dropped slot's freeze frame DOWN to the global minimum and never raises it.
    //
    // RED check: temporarily restore `*slot = status;` (raw overwrite) in
    // `commit_canonical_snapshot` (and add `#[allow(dead_code)]` to
    // `merge_connection_status`, which `#![deny(warnings)]` would otherwise
    // flag as unused) and this test fails — `host_connect_status[1]` becomes
    // the raised freeze 8 and `inputs_at_frame(6)` reads Confirmed.
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7340), test_addr(7341)], DummySocket)
        .unwrap();

    // Host 0 (canonical) reports player 1 dropped, frozen LOW at frame 4. Host 1
    // forwards byte-identical inputs (no input divergence — the silent-status
    // case) but reports the same drop frozen HIGHER at frame 8. The mesh-correct
    // freeze frame is the global minimum (4).
    let dropped_low = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(0),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(4),
            epoch: 0,
        },
    ];
    let dropped_high = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(0),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(8),
            epoch: 0,
        },
    ];

    // Frame 0 commits from the canonical host 0, establishing the low freeze (4).
    queue_host_input(&mut session, 0, Frame::new(0), [10, 20], dropped_low);
    queue_host_input(&mut session, 1, Frame::new(0), [10, 20], dropped_high);
    session.poll_remote_clients();
    assert_eq!(session.last_recv_frame, Frame::new(0));
    assert_eq!(
        session.host_connect_status,
        vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(0),
                epoch: 0,
            },
            ConnectionStatus {
                disconnected: true,
                last_frame: Frame::new(4),
                epoch: 0,
            },
        ]
    );

    // Stage frames 1..=6 on host 1: player 1 still dropped at the HIGHER freeze
    // (8), player 0 connected and advancing its last_frame with each frame (so
    // the connected `max` branch is exercised end-to-end). Host 0 stays canonical
    // and has no snapshot for these frames, so nothing commits yet.
    for frame in 1..=6_i32 {
        let status = vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(frame),
                epoch: 0,
            },
            ConnectionStatus {
                disconnected: true,
                last_frame: Frame::new(8),
                epoch: 0,
            },
        ];
        queue_host_input(
            &mut session,
            1,
            Frame::new(frame),
            [10 + frame as u8, 20 + frame as u8],
            status,
        );
    }
    session.poll_remote_clients();
    assert_eq!(session.last_recv_frame, Frame::new(0));

    // Host 0 drops; host 1 (re-indexed to 0) becomes canonical and commits the
    // later frames. The shared host_connect_status is preserved across removal.
    session.remove_disconnected_hosts(vec![0]);
    session.try_commit_ready_frames();
    assert_eq!(session.last_recv_frame, Frame::new(6));

    // Observable behavior FIRST (review nit #3): through the public input-status
    // path the dropped slot must read Disconnected for a frame between the two
    // freeze frames (4 < 6 < 8). Under the raw-overwrite bug the freeze was raised
    // to 8, so 8 < 6 is false and this returned Confirmed -> silent divergence.
    let synced = session.inputs_at_frame(Frame::new(6)).unwrap();
    assert_eq!(synced[0].1, InputStatus::Confirmed);
    assert_eq!(synced[1].1, InputStatus::Disconnected);

    // The later canonical host must NOT raise the latched freeze frame: player 1
    // stays disconnected at the converged minimum (4), NOT host 1's higher 8.
    assert_eq!(
        session.host_connect_status,
        vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(6),
                epoch: 0,
            },
            ConnectionStatus {
                disconnected: true,
                last_frame: Frame::new(4),
                epoch: 0,
            },
        ]
    );
}

/// #1033: following a reactivation must not relabel the frozen era the
/// spectator committed before the follow. A spectator that reads a frame
/// after it already merged a later frame's status (any `stream_delay`, or
/// catch-up) used to see the slot's latest, connected status for every
/// frozen-era frame it had not yet consumed, and reported them `Confirmed`
/// with the forwarded value where every player reports `Disconnected` with
/// the frozen one.
#[test]
fn followed_reactivation_keeps_the_frozen_era_committed_before_it() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7351)], DummySocket)
        .unwrap();
    let live = ConnectionStatus {
        disconnected: false,
        last_frame: Frame::new(0),
        epoch: 0,
    };
    let status = |slot_one: ConnectionStatus| vec![live, slot_one];
    // Frames 0..=2 live, 3..=5 frozen at 2 (epoch 1), 6..=8 reactivated
    // (epoch 2, last_frame F - 1 = 5), as a reopen or commit gossips it.
    for frame in 0..=8_i32 {
        let slot_one = match frame {
            0..=2 => live,
            3..=5 => ConnectionStatus {
                disconnected: true,
                last_frame: Frame::new(2),
                epoch: 1,
            },
            _ => ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(5),
                epoch: 2,
            },
        };
        queue_host_input(
            &mut session,
            0,
            Frame::new(frame),
            [10 + frame as u8, 20 + frame as u8],
            status(slot_one),
        );
    }
    session.poll_remote_clients();
    assert_eq!(session.last_recv_frame, Frame::new(8));
    assert!(
        !session.host_connect_status[1].disconnected,
        "the spectator followed the reactivation"
    );

    // The value every player repeats for the frozen era: the slot's input at
    // the freeze frame, still live (Confirmed) there.
    let (frozen, freeze_status) = session.inputs_at_frame(Frame::new(2)).unwrap()[1];
    assert_eq!(freeze_status, InputStatus::Confirmed);
    for frame in 3..=5_i32 {
        let inputs = session.inputs_at_frame(Frame::new(frame)).unwrap();
        assert_eq!(
            inputs[1],
            (frozen, InputStatus::Disconnected),
            "frame {frame} is in the frozen era: the value at 2, Disconnected"
        );
    }
    for frame in 6..=8_i32 {
        let inputs = session.inputs_at_frame(Frame::new(frame)).unwrap();
        assert_eq!(
            inputs[1].1,
            InputStatus::Confirmed,
            "frame {frame} is live again after the reactivation"
        );
    }
}

/// Drives one spectator through a drop (frames 3..=5 frozen at 2), a
/// reactivation (6..=8) and a second drop (9..=11 frozen at 8), delivered in
/// two bursts, and returns every frame it plays in order.
fn play_frozen_era_schedule(stream_delay: usize, port: u16) -> Vec<InputVec<u8>> {
    play_slot_one_schedule(stream_delay, port, &[0..=5, 6..=11], |frame| match frame {
        0..=2 => ConnectionStatus::default(),
        3..=5 => ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 1,
        },
        6..=8 => ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(5),
            epoch: 2,
        },
        _ => ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(8),
            epoch: 3,
        },
    })
}

/// Feeds one spectator the given bursts of frames, slot 1 reported with
/// `slot_one(frame)`, and returns every frame it plays in order.
fn play_slot_one_schedule(
    stream_delay: usize,
    port: u16,
    bursts: &[std::ops::RangeInclusive<i32>],
    slot_one: impl Fn(i32) -> ConnectionStatus,
) -> Vec<InputVec<u8>> {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(crate::SpectatorConfig {
            stream_delay,
            ..crate::SpectatorConfig::default()
        })
        .start_spectator_session(test_addr(port), DummySocket)
        .unwrap();
    session.state = SessionState::Running;
    let live = ConnectionStatus::default();
    let mut played = Vec::new();
    for burst in bursts.iter().cloned() {
        for frame in burst {
            queue_host_input(
                &mut session,
                0,
                Frame::new(frame),
                [10 + frame as u8, 20 + frame as u8],
                vec![live, slot_one(frame)],
            );
        }
        session.poll_remote_clients();
        loop {
            match session.advance_frame() {
                Ok(requests) => {
                    for request in requests {
                        if let FortressRequest::AdvanceFrame { inputs } = request {
                            played.push(inputs);
                        }
                    }
                },
                Err(FortressError::PredictionThreshold) => break,
                Err(error) => panic!("unexpected advance error: {error:?}"),
            }
        }
    }
    played
}

/// #1033: what a spectator plays must not depend on its `stream_delay`. The
/// undelayed spectator plays the frozen era before the reactivation reaches
/// it; the delayed one plays it after the follow (and after the next drop).
#[test]
fn frozen_era_plays_the_same_at_every_stream_delay() {
    let undelayed = play_frozen_era_schedule(0, 7352);
    let delayed = play_frozen_era_schedule(3, 7353);
    assert_eq!(undelayed.len(), 12);
    assert_eq!(delayed.len(), 9);
    for (frame, (expected, actual)) in undelayed.iter().zip(&delayed).enumerate() {
        assert_eq!(
            expected, actual,
            "frame {frame} differs between stream delays"
        );
    }
    let slot_one_status: Vec<InputStatus> = undelayed.iter().map(|inputs| inputs[1].1).collect();
    assert_eq!(
        slot_one_status,
        [
            [InputStatus::Confirmed; 3],
            [InputStatus::Disconnected; 3],
            [InputStatus::Confirmed; 3],
            [InputStatus::Disconnected; 3],
        ]
        .concat()
    );
}

/// #1033 (review): every closed era a frame still needs is kept. Two
/// drop-and-rejoin cycles are followed before a spectator at stream_delay 7
/// plays the first era; it must still play it frozen, as an undelayed one does.
#[test]
fn frozen_eras_survive_a_second_follow_before_playback() {
    let slot_one = |frame: i32| match frame {
        3..=5 => ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 1,
        },
        6..=8 => ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(5),
            epoch: 2,
        },
        9..=11 => ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(8),
            epoch: 3,
        },
        12.. => ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(11),
            epoch: 4,
        },
        _ => ConnectionStatus::default(),
    };
    let bursts = [0..=5, 6..=11, 12..=17];
    let undelayed = play_slot_one_schedule(0, 7354, &bursts, slot_one);
    let delayed = play_slot_one_schedule(7, 7355, &bursts, slot_one);
    assert_eq!(undelayed.len(), 18);
    assert_eq!(delayed.len(), 11);
    for (frame, (expected, actual)) in undelayed.iter().zip(&delayed).enumerate() {
        assert_eq!(
            expected, actual,
            "frame {frame} differs between stream delays"
        );
    }
    let slot_one_status: Vec<InputStatus> = undelayed.iter().map(|inputs| inputs[1].1).collect();
    assert_eq!(
        slot_one_status,
        [
            [InputStatus::Confirmed; 3],
            [InputStatus::Disconnected; 3],
            [InputStatus::Confirmed; 3],
            [InputStatus::Disconnected; 3],
            [InputStatus::Confirmed; 3],
            [InputStatus::Confirmed; 3],
        ]
        .concat()
    );
}

/// #1033 (review): a late lower freeze also lowers an EMPTY closed era (the
/// follow landed right after the freeze frame), so the freeze frame itself
/// plays frozen at the converged value.
#[test]
fn late_lower_freeze_converges_an_empty_closed_era() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7425), test_addr(7426)], DummySocket)
        .unwrap();
    let dropped_at = |freeze: i32| {
        vec![
            ConnectionStatus::default(),
            ConnectionStatus {
                disconnected: true,
                last_frame: Frame::new(freeze),
                epoch: 1,
            },
        ]
    };
    let reactivated = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(2),
            epoch: 2,
        },
    ];
    // Host 0 froze player 1 at 2 and its next frame already follows the
    // reactivation: the era (2, 3) holds no frame.
    for (frame, p1, status) in [
        (0, 40_u8, vec![ConnectionStatus::default(); 2]),
        (1, 60, vec![ConnectionStatus::default(); 2]),
        (2, 50, dropped_at(2)),
        (3, 70, reactivated.clone()),
        (4, 71, reactivated),
    ] {
        for (player, value) in [(0, 10 + frame as u8), (1, p1)] {
            // test:
            session.handle_host_input(
                0,
                PlayerInput::new(Frame::new(frame), value),
                PlayerHandle::new(player),
                status.clone(),
                test_addr(7425),
            );
        }
    }
    assert_eq!(session.last_recv_frame, Frame::new(4));
    assert_eq!(
        session.inputs_at_frame(Frame::new(2)).unwrap()[1],
        (50, InputStatus::Confirmed)
    );

    // Host 1, late, froze player 1 at 1 (value 60) and reports frame 2 frozen.
    for frame in 0..=2_i32 {
        let status = if frame <= 1 {
            vec![ConnectionStatus::default(); 2]
        } else {
            dropped_at(1)
        };
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            status.clone(),
            test_addr(7426),
        );
        if frame <= 1 {
            let p1 = if frame == 0 { 40 } else { 60 };
            // test:
            session.handle_host_input(
                1,
                PlayerInput::new(Frame::new(frame), p1),
                PlayerHandle::new(1),
                status,
                test_addr(7426),
            );
        }
    }
    assert!(session.spectator_divergence.is_none());
    assert_eq!(
        session.inputs_at_frame(Frame::new(2)).unwrap()[1],
        (60, InputStatus::Disconnected),
        "the freeze frame replays the converged freeze value"
    );
    assert_eq!(
        session.inputs_at_frame(Frame::new(3)).unwrap()[1],
        (70, InputStatus::Confirmed)
    );
}

/// Feeds `host` frames `frames`: player 0 always (value `10 + frame`),
/// player 1 only up to `p1_until` (value `p1(frame)`), each with `status(frame)`
/// for slot 1.
fn feed_slot_one_host(
    session: &mut SpectatorSession<TestConfig>,
    host: usize,
    addr: SocketAddr,
    frames: std::ops::RangeInclusive<i32>,
    p1_until: i32,
    p1: impl Fn(i32) -> u8,
    status: impl Fn(i32) -> ConnectionStatus,
) {
    for frame in frames {
        let statuses = vec![ConnectionStatus::default(), status(frame)];
        // test:
        session.handle_host_input(
            host,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            statuses.clone(),
            addr,
        );
        if frame <= p1_until {
            // test:
            session.handle_host_input(
                host,
                PlayerInput::new(Frame::new(frame), p1(frame)),
                PlayerHandle::new(1),
                statuses,
                addr,
            );
        }
    }
}

fn slot_one(disconnected: bool, last_frame: i32, epoch: u16) -> ConnectionStatus {
    ConnectionStatus {
        disconnected,
        last_frame: Frame::new(last_frame),
        epoch,
    }
}

/// #1033 (review): once the slot dropped again, a late report for a frame of
/// the closed era lowers that era, never the current latch, which belongs to a
/// later cycle; lowering it would freeze the live frames between the two.
#[test]
fn late_report_for_a_closed_era_does_not_lower_a_later_latch() {
    let (a, b) = (test_addr(7427), test_addr(7428));
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[a, b], DummySocket)
        .unwrap();
    // Host 0: live 0..=2, frozen at 2 (3..=5), live again 6..=8, frozen at 8.
    let p1 = |frame: i32| match frame {
        3..=5 => 22,
        _ => 20 + frame as u8,
    };
    feed_slot_one_host(&mut session, 0, a, 0..=10, 10, p1, |frame| match frame {
        0..=2 => ConnectionStatus::default(),
        3..=5 => slot_one(true, 2, 1),
        6..=8 => slot_one(false, 5, 2),
        _ => slot_one(true, 8, 3),
    });
    assert_eq!(session.host_connect_status[1], slot_one(true, 8, 3));
    // Host 1, late, froze player 1 at 1 in the first cycle.
    feed_slot_one_host(&mut session, 1, b, 0..=4, 1, p1, |frame| match frame {
        0..=1 => ConnectionStatus::default(),
        _ => slot_one(true, 1, 1),
    });
    assert!(session.spectator_divergence.is_none());
    assert_eq!(session.host_connect_status[1].last_frame, Frame::new(8));
    for frame in 2..=5_i32 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (21, InputStatus::Disconnected),
            "frame {frame} replays the first cycle's converged freeze"
        );
    }
    for frame in 6..=8_i32 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (20 + frame as u8, InputStatus::Confirmed),
            "frame {frame} was live in the second cycle"
        );
    }
}

/// #1033 (review): a late report never lowers a closed era to or below the
/// follow before it: the frames from there to the era's freeze were live.
#[test]
fn late_lower_freeze_stops_at_the_previous_follow() {
    let (a, b) = (test_addr(7429), test_addr(7430));
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[a, b], DummySocket)
        .unwrap();
    let p1 = |frame: i32| match frame {
        3..=5 => 22,
        9..=11 => 28,
        _ => 20 + frame as u8,
    };
    // Two closed eras, (2, 6) and (8, 12); the slot is live from 12.
    feed_slot_one_host(&mut session, 0, a, 0..=13, 13, p1, |frame| match frame {
        0..=2 => ConnectionStatus::default(),
        3..=5 => slot_one(true, 2, 1),
        6..=8 => slot_one(false, 5, 2),
        9..=11 => slot_one(true, 8, 3),
        _ => slot_one(false, 11, 4),
    });
    assert!(!session.host_connect_status[1].disconnected);
    // Host 1, late and stale, reports the slot frozen at 4 through frame 10.
    feed_slot_one_host(&mut session, 1, b, 0..=10, 4, p1, |frame| match frame {
        0..=4 => ConnectionStatus::default(),
        _ => slot_one(true, 4, 1),
    });
    assert!(session.spectator_divergence.is_none());
    for frame in 6..=8_i32 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (20 + frame as u8, InputStatus::Confirmed),
            "frame {frame} was live between the two eras"
        );
    }
    for frame in 9..=11_i32 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (28, InputStatus::Disconnected),
            "frame {frame} keeps the second era's freeze"
        );
    }
}

/// #1033: a late host's lower freeze for a frame of an era the spectator has
/// already closed lowers that era's freeze, as it lowers a latched one.
#[test]
fn late_lower_freeze_converges_a_closed_frozen_era() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7423), test_addr(7424)], DummySocket)
        .unwrap();
    let dropped_at = |freeze: i32| {
        vec![
            ConnectionStatus::default(),
            ConnectionStatus {
                disconnected: true,
                last_frame: Frame::new(freeze),
                epoch: 1,
            },
        ]
    };
    let reactivated = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(3),
            epoch: 2,
        },
    ];
    // Host 0 froze player 1 high at 2 and reactivates it at F = 4.
    for (frame, p1, status) in [
        (0, 40_u8, vec![ConnectionStatus::default(); 2]),
        (1, 60, dropped_at(2)),
        (2, 50, dropped_at(2)),
        (3, 50, dropped_at(2)),
        (4, 70, reactivated.clone()),
        (5, 71, reactivated),
    ] {
        for (player, value) in [(0, 10 + frame as u8), (1, p1)] {
            // test:
            session.handle_host_input(
                0,
                PlayerInput::new(Frame::new(frame), value),
                PlayerHandle::new(player),
                status.clone(),
                test_addr(7423),
            );
        }
    }
    assert_eq!(session.last_recv_frame, Frame::new(5));
    assert!(!session.host_connect_status[1].disconnected);
    assert_eq!(
        session.inputs_at_frame(Frame::new(3)).unwrap()[1],
        (50, InputStatus::Disconnected)
    );

    // Host 1, late, froze player 1 at the mesh-agreed 1 (value 60).
    for frame in 0..=3_i32 {
        let status = if frame == 0 {
            vec![ConnectionStatus::default(); 2]
        } else {
            dropped_at(1)
        };
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            status.clone(),
            test_addr(7424),
        );
        if frame <= 1 {
            let p1 = if frame == 0 { 40 } else { 60 };
            // test:
            session.handle_host_input(
                1,
                PlayerInput::new(Frame::new(frame), p1),
                PlayerHandle::new(1),
                status,
                test_addr(7424),
            );
        }
    }
    assert!(session.spectator_divergence.is_none());
    for frame in 2..=3_i32 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (60, InputStatus::Disconnected),
            "frame {frame} replays the converged freeze value"
        );
    }
    assert_eq!(
        session.inputs_at_frame(Frame::new(4)).unwrap()[1],
        (70, InputStatus::Confirmed)
    );
}

#[test]
fn spectator_follows_host_reactivation_after_disconnect() {
    // No-regression guard for the reviewer's Major finding: a hot-join host that
    // re-opens a dropped slot sets it back to connected in its local_connect_status
    // (p2p_session.rs reopen) and gossips that disconnected->connected transition
    // to its spectators (send_confirmed_inputs_to_spectators). The spectator MUST
    // follow that reactivation; the old raw overwrite did. A pure monotonic latch
    // would freeze the reactivated slot as Disconnected forever, diverging from the
    // live game even for a single host + hot-join (a supported config).
    //
    // RED check: reintroduce the latch in `merge_connection_status` by making the
    // (true, false) arm `return;` (leave disconnected, ignore the reactivation) —
    // this test fails: player 1 reads Disconnected and host_connect_status[1]
    // stays disconnected.
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7350)], DummySocket)
        .unwrap();

    // Frames 0..=2: the single host reports player 1 dropped, frozen low at 2.
    let dropped = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(0),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        },
    ];
    for frame in 0..=2_i32 {
        queue_host_input(
            &mut session,
            0,
            Frame::new(frame),
            [10 + frame as u8, 20 + frame as u8],
            dropped.clone(),
        );
    }
    session.poll_remote_clients();
    assert_eq!(session.last_recv_frame, Frame::new(2));
    assert_eq!(
        session.host_connect_status,
        vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(0),
                epoch: 0,
            },
            ConnectionStatus {
                disconnected: true,
                last_frame: Frame::new(2),
                epoch: 0,
            },
        ]
    );

    // Frames 3..=6: the SAME host reactivates player 1 (disconnected -> connected),
    // mirroring a hot-join re-open which gossips connected at a HIGH last_frame,
    // and forwards real inputs for the rejoined slot.
    let reactivated = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(10),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(10),
            epoch: 0,
        },
    ];
    for frame in 3..=6_i32 {
        queue_host_input(
            &mut session,
            0,
            Frame::new(frame),
            [10 + frame as u8, 20 + frame as u8],
            reactivated.clone(),
        );
    }
    session.poll_remote_clients();
    assert_eq!(session.last_recv_frame, Frame::new(6));

    // The spectator must have FOLLOWED the reactivation: player 1 is connected
    // again. host_connect_status[1] is connected at the reactivation last_frame.
    assert!(!session.host_connect_status[1].disconnected);
    assert_eq!(
        session.host_connect_status,
        vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(10),
                epoch: 0,
            },
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(10),
                epoch: 0,
            },
        ]
    );

    // Observable: through the public input-status path, a frame past the old
    // freeze frame (5 > 2) now reads Confirmed for player 1 — the spectator
    // tracks the live game. Under a reintroduced latch it would read Disconnected.
    let synced = session.inputs_at_frame(Frame::new(5)).unwrap();
    assert_eq!(synced[0].1, InputStatus::Confirmed);
    assert_eq!(synced[1].1, InputStatus::Confirmed);
}

// Critic #1 reactivation residual (N-PLAYER-DESYNC-AUDIT.md, "Additional
// Problems"): a stale lagging host that becomes canonical for a PERMANENTLY
// dropped slot must not resurrect the slot's label. Host 0 (canonical)
// commits the drop of player 1 frozen at F = 2. Host 1 lags: it never
// reported the drop (under asymmetric loss it received MORE of player 1's
// pre-drop inputs, so its gossip still shows the slot connected at a HIGHER
// last_frame) and stages later frames with player-1 values from the region
// the mesh froze. When host 0 disconnects and host 1 becomes canonical, the
// unconditional reactivation FOLLOW resurrected the label: the spectator
// read Confirmed for frames the mesh froze and played host 1's unfrozen
// values -- a silent spectator desync. With per-host disconnect-witness
// provenance, host 1 never reported the slot disconnected, so its
// stale-connected gossip must NOT be followed.
#[test]
fn stale_lagging_canonical_host_cannot_resurrect_permanently_dropped_slot() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7501), test_addr(7502)], DummySocket)
        .unwrap();

    // Host 0 (canonical): player 1 dropped, frozen at F = 2. Frames 0..=2
    // still carry player 1's real inputs (its last confirmed input is the
    // freeze frame itself).
    let dropped_at_2 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(0_i32, 20_u8), (1, 21), (2, 22)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_2.clone(),
            test_addr(7501),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            dropped_at_2.clone(),
            test_addr(7501),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(2));
    assert_eq!(
        session.host_connect_status[1],
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        }
    );

    // Host 1 lags: it NEVER reported the drop. Its gossip still shows
    // player 1 connected through its higher pre-drop view (frame 6), and it
    // stages frames 3..=6 with player-1 values from the region the mesh
    // froze. Nothing commits yet: host 0 (canonical) has no snapshots past
    // frame 2.
    for frame in 3..=6_i32 {
        let stale_connected = vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(frame),
                epoch: 0,
            },
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(6),
                epoch: 0,
            },
        ];
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            stale_connected.clone(),
            test_addr(7502),
        );
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 90 + frame as u8),
            PlayerHandle::new(1),
            stale_connected,
            test_addr(7502),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(2));

    // Host 0 disconnects; host 1 (re-indexed to 0) becomes canonical and
    // commits frames 3..=6 from its stale-connected snapshots.
    session.remove_disconnected_hosts(vec![0]);
    session.try_commit_ready_frames();
    assert_eq!(session.last_recv_frame, Frame::new(6));
    assert!(session.spectator_divergence.is_none());

    // Observable behavior FIRST: through the public input-status path the
    // dropped slot must still read Disconnected past the freeze frame and
    // replay the mesh-agreed frozen value committed at F = 2 (22), not host
    // 1's unfrozen value from the frozen region (94).
    let synced = session.inputs_at_frame(Frame::new(4)).unwrap();
    assert_eq!(synced[0].1, InputStatus::Confirmed);
    assert_eq!(
        synced[1].1,
        InputStatus::Disconnected,
        "stale-connected gossip from a host that never witnessed the drop \
             must not resurrect the dropped slot"
    );
    assert_eq!(
        synced[1].0, 22_u8,
        "dropped slot must keep replaying the frozen value at F = 2"
    );

    // The label itself stays latched at the converged freeze frame.
    assert_eq!(
        session.host_connect_status[1],
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        }
    );
}

// Second drop->rejoin cycle: provenance from an EARLIER drop cycle must not
// resurrect a LATER drop. Host 1 witnessed cycle-1's drop (frozen at F1 = 1)
// but lagged through the reactivation and never observed cycle-2's drop
// (frozen at F2 = 5 > F1: the rejoined slot confirmed real inputs between
// the cycles). When host 0 dies and stale host 1 becomes canonical, its
// connected gossip must not resurrect the cycle-2 drop -- its witnessed
// freeze (1) belongs to the consumed first cycle.
#[test]
fn second_drop_after_reactivation_not_resurrected_by_cycle_one_witness() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7503), test_addr(7504)], DummySocket)
        .unwrap();

    // Cycle 1: host 0 (canonical) commits frames 0..=1 with player 1
    // dropped, frozen at F1 = 1.
    let dropped_at_1 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(1),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(0_i32, 20_u8), (1, 21)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_1.clone(),
            test_addr(7503),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            dropped_at_1.clone(),
            test_addr(7503),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(1));

    // Host 1 ALSO witnessed cycle-1's drop: it delivers the already
    // committed frame 1 with byte-identical inputs and the same disc@1
    // report (this is the only drop host 1 ever observes).
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 11),
        PlayerHandle::new(0),
        dropped_at_1.clone(),
        test_addr(7504),
    );
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 21),
        PlayerHandle::new(1),
        dropped_at_1,
        test_addr(7504),
    );
    assert!(session.spectator_divergence.is_none());

    // Reactivation (hot-join re-open): host 0 gossips connected again and
    // forwards real player-1 inputs for frames 2..=3. Host 0 witnessed
    // cycle-1's drop, so the spectator follows the genuine reactivation.
    let reactivated = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(10),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(2_i32, 32_u8), (3, 33)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            reactivated.clone(),
            test_addr(7503),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            reactivated.clone(),
            test_addr(7503),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(3));
    assert!(
        !session.host_connect_status[1].disconnected,
        "genuine reactivation from a drop-witness host must be followed"
    );

    // Cycle 2: host 0 commits frames 4..=5 with player 1 dropped AGAIN,
    // frozen at F2 = 5 (its last confirmed cycle-2 input).
    let dropped_at_5 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(5),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(4_i32, 34_u8), (5, 35)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_5.clone(),
            test_addr(7503),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            dropped_at_5.clone(),
            test_addr(7503),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(5));
    assert_eq!(
        session.host_connect_status[1],
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(5),
            epoch: 0,
        }
    );

    // Host 1 is stale across cycle 2: it saw the reactivation but never the
    // second drop, so its gossip still reports player 1 CONNECTED. It
    // stages frames 6..=9 with player-1 values from the frozen region.
    for frame in 6..=9_i32 {
        let stale_connected = vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(frame),
                epoch: 0,
            },
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(12),
                epoch: 0,
            },
        ];
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            stale_connected.clone(),
            test_addr(7504),
        );
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 90 + frame as u8),
            PlayerHandle::new(1),
            stale_connected,
            test_addr(7504),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(5));

    // Host 0 dies; stale host 1 becomes canonical and commits 6..=9. Its
    // cycle-1 witness (freeze 1 < latched freeze 5) must not authorize a
    // resurrect of the cycle-2 drop.
    session.remove_disconnected_hosts(vec![0]);
    session.try_commit_ready_frames();
    assert_eq!(session.last_recv_frame, Frame::new(9));
    assert!(session.spectator_divergence.is_none());

    let synced = session.inputs_at_frame(Frame::new(7)).unwrap();
    assert_eq!(synced[0].1, InputStatus::Confirmed);
    assert_eq!(
        synced[1].1,
        InputStatus::Disconnected,
        "a witness of an earlier, consumed drop cycle must not resurrect a \
             later drop"
    );
    assert_eq!(
        synced[1].0, 35_u8,
        "dropped slot must keep replaying the cycle-2 frozen value at F2 = 5"
    );
    assert_eq!(
        session.host_connect_status[1],
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(5),
            epoch: 0,
        }
    );
}

// Cross-cycle discrimination via freeze-frame comparison alone is UNSOUND:
// the witness stores a host's OWN (possibly pre-convergence HIGH) view of
// an earlier drop, while the latch stores the converged global-min freeze
// of the later drop, and the two ranges overlap numerically. Host 1
// witnessed cycle-1's drop at its high view disc@6 (the mesh converged the
// latch down to F1 = 1); a genuine reactivation is followed; cycle 2 drops
// again, converging at F2 = 5 <= 6 (realizable: the rejoin sets
// `last_frame = activation_frame - 1` from the serving host's own saved
// frame, `p2p_session.rs`, so the second freeze need not exceed an earlier
// cycle's high view). When host 0 dies and host 1 — stale across cycle 2 —
// becomes canonical, its retained cycle-1 witness (6 >= 5) must NOT
// authorize resurrecting the cycle-2 drop: the witness is CONSUMED when the
// cycle-1 reactivation is followed, so only post-follow drop reports count.
#[test]
fn second_drop_after_reactivation_not_resurrected_by_high_view_cycle_one_witness() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7509), test_addr(7510)], DummySocket)
        .unwrap();

    // Cycle 1: host 0 (canonical) commits frames 0..=1 with player 1
    // dropped, frozen at the converged F1 = 1.
    let dropped_at_1 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(1),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(0_i32, 20_u8), (1, 21)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_1.clone(),
            test_addr(7509),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            dropped_at_1.clone(),
            test_addr(7509),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(1));

    // Host 1 witnessed cycle-1's drop at its own pre-convergence HIGH view
    // (disc@6): under asymmetric loss it received more of player 1's
    // pre-drop inputs than the mesh min. It delivers the already-committed
    // frame 1 with byte-identical inputs; the latched freeze (1) is NOT
    // raised (the merge only converges DOWN).
    let dropped_at_6 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(6),
            epoch: 0,
        },
    ];
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 11),
        PlayerHandle::new(0),
        dropped_at_6.clone(),
        test_addr(7510),
    );
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 21),
        PlayerHandle::new(1),
        dropped_at_6,
        test_addr(7510),
    );
    assert!(session.spectator_divergence.is_none());
    assert_eq!(
        session.host_connect_status[1],
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(1),
            epoch: 0,
        }
    );

    // Genuine reactivation: host 0 gossips connected again and forwards
    // real player-1 inputs for frames 2..=3. Followed (host 0 witnessed
    // the latched drop); following CONSUMES every host's witness for
    // player 1.
    let reactivated = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(10),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(2_i32, 32_u8), (3, 33)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            reactivated.clone(),
            test_addr(7509),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            reactivated.clone(),
            test_addr(7509),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(3));
    assert!(
        !session.host_connect_status[1].disconnected,
        "genuine reactivation from a drop-witness host must be followed"
    );

    // Cycle 2: host 0 commits frames 4..=5 with player 1 dropped AGAIN,
    // converged at F2 = 5 — NUMERICALLY BELOW host 1's retained cycle-1
    // high view of 6.
    let dropped_at_5 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(5),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(4_i32, 34_u8), (5, 35)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_5.clone(),
            test_addr(7509),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            dropped_at_5.clone(),
            test_addr(7509),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(5));
    assert_eq!(
        session.host_connect_status[1],
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(5),
            epoch: 0,
        }
    );

    // Host 1 is stale across cycle 2: it saw the reactivation but never the
    // second drop, so its gossip still reports player 1 CONNECTED. It
    // stages frames 6..=9 with player-1 values from the frozen region.
    for frame in 6..=9_i32 {
        let stale_connected = vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(frame),
                epoch: 0,
            },
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(12),
                epoch: 0,
            },
        ];
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            stale_connected.clone(),
            test_addr(7510),
        );
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 90 + frame as u8),
            PlayerHandle::new(1),
            stale_connected,
            test_addr(7510),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(5));

    // Host 0 dies; stale host 1 becomes canonical and commits 6..=9. Its
    // cycle-1 high-view witness (6 >= latched 5) was consumed by the
    // followed cycle-1 reactivation, so it must not authorize a resurrect
    // of the cycle-2 drop.
    session.remove_disconnected_hosts(vec![0]);
    session.try_commit_ready_frames();
    assert_eq!(session.last_recv_frame, Frame::new(9));
    assert!(session.spectator_divergence.is_none());

    let synced = session.inputs_at_frame(Frame::new(7)).unwrap();
    assert_eq!(synced[0].1, InputStatus::Confirmed);
    assert_eq!(
        synced[1].1,
        InputStatus::Disconnected,
        "an earlier cycle's pre-convergence-high witness must not resurrect \
             a later drop whose converged freeze it numerically covers"
    );
    assert_eq!(
        synced[1].0, 35_u8,
        "dropped slot must keep replaying the cycle-2 frozen value at F2 = 5"
    );
    assert_eq!(
        session.host_connect_status[1],
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(5),
            epoch: 0,
        }
    );
}

// S46 — CROSS-CYCLE fail-open corner, CLOSED by the per-slot connect-status
// `epoch`. The pre-epoch gate discriminated drop cycles only by consumption:
// a followed reactivation consumes the witness table, but a host's reordered
// EARLIER-cycle drop report that ARRIVES after the consume RE-ARMS that
// host's witness with stale provenance — and a `disc@v` report carried no
// cycle identity, so the gate could not tell it from a current-cycle drop.
// If `v` numerically covers the NEXT drop's converged freeze and that host
// then becomes canonical with a stale-connected view (it forwarded the
// reactivation but missed the next drop), the slot wrongly RESURRECTS.
//
// The epoch closes it: host 1's reordered cycle-1 drop carries `epoch = 1`,
// strictly below host 1's latest-seen generation `2` (advanced by the
// reactivation host 1 forwarded), so the witness re-arm is rejected and the
// resurrect cannot fire. RED on an epoch-blind gate (player 1 → Confirmed);
// GREEN with the epoch gate (player 1 stays Disconnected at the cycle-2
// frozen value). Sibling of
// `second_drop_after_reactivation_not_resurrected_by_high_view_cycle_one_witness`
// (which is the fail-CLOSED variant: no post-consume re-arm).
#[test]
fn cross_cycle_stale_drop_epoch_blocks_resurrect_after_consume() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7515), test_addr(7516)], DummySocket)
        .unwrap();
    let cs = |disconnected: bool, last_frame: Frame, epoch: u16| ConnectionStatus {
        disconnected,
        last_frame,
        epoch,
    };

    // Cycle 1: host 0 (canonical) commits frames 0..=1 with player 1 dropped
    // at the converged F1 = 1 (host 0 drop generation = epoch 1).
    let h0_drop1 = vec![cs(false, Frame::NULL, 0), cs(true, Frame::new(1), 1)];
    for (frame, p1) in [(0_i32, 20_u8), (1, 21)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            h0_drop1.clone(),
            test_addr(7515),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            h0_drop1.clone(),
            test_addr(7515),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(1));

    // Host 1 witnessed cycle-1's drop at its own pre-convergence HIGH view
    // (disc@6, host 1 drop generation = epoch 1); byte-identical at frame 1.
    let h1_drop6 = vec![cs(false, Frame::NULL, 0), cs(true, Frame::new(6), 1)];
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 11),
        PlayerHandle::new(0),
        h1_drop6.clone(),
        test_addr(7516),
    );
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 21),
        PlayerHandle::new(1),
        h1_drop6.clone(),
        test_addr(7516),
    );

    // Genuine reactivation: host 0 re-opens player 1 (epoch 2), frames 2..=3.
    // Followed (host 0 witnessed the latch); the follow CONSUMES witnesses.
    // Host 1 ALSO forwards the reactivation (epoch 2), advancing its
    // latest-seen generation for player 1 to 2.
    let react = vec![cs(false, Frame::NULL, 0), cs(false, Frame::new(10), 2)];
    for (frame, p1) in [(2_i32, 32_u8), (3, 33)] {
        for host in [0_usize, 1] {
            let addr = if host == 0 {
                test_addr(7515)
            } else {
                test_addr(7516)
            };
            // test:
            session.handle_host_input(
                host,
                PlayerInput::new(Frame::new(frame), 10 + frame as u8),
                PlayerHandle::new(0),
                react.clone(),
                addr,
            );
            // test:
            session.handle_host_input(
                host,
                PlayerInput::new(Frame::new(frame), p1),
                PlayerHandle::new(1),
                react.clone(),
                addr,
            );
        }
    }
    assert_eq!(session.last_recv_frame, Frame::new(3));
    assert!(
        !session.host_connect_status[1].disconnected,
        "genuine reactivation from a drop-witness host must be followed"
    );

    // Cycle 2: host 0 drops player 1 AGAIN at F2 = 5 (epoch 3) — numerically
    // BELOW host 1's retained cycle-1 high view of 6.
    let h0_drop5 = vec![cs(false, Frame::NULL, 0), cs(true, Frame::new(5), 3)];
    for (frame, p1) in [(4_i32, 34_u8), (5, 35)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            h0_drop5.clone(),
            test_addr(7515),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            h0_drop5.clone(),
            test_addr(7515),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(5));

    // THE FAIL-OPEN TRIGGER: host 1's REORDERED cycle-1 drop report
    // (disc@6, epoch 1) arrives LATE, after the consume — re-delivered on an
    // already-staged old frame so only the witness table is touched. On an
    // epoch-blind gate it re-arms host 1's witness (6 >= latched 5); the
    // epoch gate rejects it (epoch 1 < host 1's latest-seen generation 2).
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 21),
        PlayerHandle::new(1),
        h1_drop6,
        test_addr(7516),
    );

    // Host 1 is stale across cycle 2: it forwarded the reactivation but never
    // the second drop, so its gossip still reports player 1 CONNECTED
    // (epoch 2). It stages frames 6..=9 with player-1 values from the frozen
    // region.
    for frame in 6..=9_i32 {
        let stale_conn = vec![
            cs(false, Frame::new(frame), 0),
            cs(false, Frame::new(12), 2),
        ];
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            stale_conn.clone(),
            test_addr(7516),
        );
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 90 + frame as u8),
            PlayerHandle::new(1),
            stale_conn,
            test_addr(7516),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(5));

    // Host 0 dies; stale host 1 becomes canonical and commits 6..=9. Its
    // re-armed cycle-1 witness must NOT authorize a resurrect of cycle 2.
    session.remove_disconnected_hosts(vec![0]);
    session.try_commit_ready_frames();
    assert_eq!(session.last_recv_frame, Frame::new(9));
    assert!(session.spectator_divergence.is_none());

    let synced = session.inputs_at_frame(Frame::new(7)).unwrap();
    assert_eq!(synced[0].1, InputStatus::Confirmed);
    assert_eq!(
        synced[1].1,
        InputStatus::Disconnected,
        "a reordered EARLIER-cycle drop report (epoch 1 < latest-seen 2) must \
             not re-arm provenance and resurrect the cycle-2 drop"
    );
    assert_eq!(
        synced[1].0, 35_u8,
        "dropped slot must keep replaying the cycle-2 frozen value at F2 = 5"
    );
    assert!(session.host_connect_status[1].disconnected);
    assert_eq!(session.host_connect_status[1].last_frame, Frame::new(5));
}

// Positive provenance guard: a failover host that DID witness the drop
// (its own gossip reported the slot disconnected before the canonical host
// died) must still have its disconnected->connected report followed as a
// genuine reactivation. Ensures the disconnect-witness gate closes only the
// stale-resurrect residual and does not regress hot-join spectation across
// host failover.
#[test]
fn witnessed_failover_host_reactivation_is_followed() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7505), test_addr(7506)], DummySocket)
        .unwrap();

    // Host 0 (canonical) commits frames 0..=2 with player 1 dropped,
    // frozen at F = 2.
    let dropped_at_2 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(0_i32, 20_u8), (1, 21), (2, 22)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_2.clone(),
            test_addr(7505),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            dropped_at_2.clone(),
            test_addr(7505),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(2));

    // Host 1 ALSO witnessed the drop: it delivers the already-committed
    // frame 2 with byte-identical inputs and the same disc@2 report.
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(2), 12),
        PlayerHandle::new(0),
        dropped_at_2.clone(),
        test_addr(7506),
    );
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(2), 22),
        PlayerHandle::new(1),
        dropped_at_2,
        test_addr(7506),
    );
    assert!(session.spectator_divergence.is_none());

    // The mesh reactivates player 1 (hot-join re-open). Host 1 gossips the
    // disconnected->connected transition and forwards real player-1 inputs
    // for frames 3..=6; host 0 dies before committing the reactivation.
    let reactivated = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(10),
            epoch: 0,
        },
    ];
    for frame in 3..=6_i32 {
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            reactivated.clone(),
            test_addr(7506),
        );
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 50 + frame as u8),
            PlayerHandle::new(1),
            reactivated.clone(),
            test_addr(7506),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(2));

    session.remove_disconnected_hosts(vec![0]);
    session.try_commit_ready_frames();
    assert_eq!(session.last_recv_frame, Frame::new(6));

    // The witnessed failover host's reactivation is followed: player 1 is
    // connected again and reads Confirmed with its real forwarded input.
    assert!(
        !session.host_connect_status[1].disconnected,
        "a drop-witness failover host's reactivation must be followed"
    );
    let synced = session.inputs_at_frame(Frame::new(5)).unwrap();
    assert_eq!(synced[0].1, InputStatus::Confirmed);
    assert_eq!(synced[1].1, InputStatus::Confirmed);
    assert_eq!(synced[1].0, 55_u8);
}

// NULL-freeze witness semantics: a host can report a drop frozen at
// `Frame::NULL` (the slot never confirmed any input). Such a witness
// authorizes re-opening a drop latched at `Frame::NULL` (the gate's
// `witness >= latch` holds at `NULL >= NULL`) but never a drop latched at
// a real frame (`NULL < 0 <= latch`).
#[test]
fn null_freeze_witness_follows_null_latch_but_not_real_latch() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7511)], DummySocket)
        .unwrap();

    // The host reports player 1 dropped before it ever confirmed an input.
    session.witness_host_status_reports(
        0,
        &[
            ConnectionStatus::default(),
            ConnectionStatus {
                disconnected: true,
                last_frame: Frame::NULL,
                epoch: 0,
            },
        ],
    );
    assert_eq!(
        session.host_drop_witness[0][1],
        Some(DropWitness {
            freeze: Frame::NULL,
            epoch: 0
        })
    );

    // Latch also frozen at NULL: the witness covers it -> follow.
    session.host_connect_status[1] = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::NULL,
        epoch: 0,
    };
    assert_eq!(
        session.reactivation_provenance(0, 1, 0),
        ReactivationProvenance::Witnessed,
        "witness Some(NULL) must cover a latch frozen at NULL"
    );

    // Latch frozen at a real frame: a NULL witness does not cover it ->
    // block.
    session.host_connect_status[1] = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::new(0),
        epoch: 0,
    };
    assert_eq!(
        session.reactivation_provenance(0, 1, 0),
        ReactivationProvenance::Unwitnessed,
        "witness Some(NULL) must not cover a latch frozen at a real frame"
    );
}

// S46 — WITHIN-CYCLE fail-open corner, CLOSED by the connect-status `epoch`.
// A host that genuinely witnessed the current drop holds follow authority for
// the whole cycle, so on a freeze-only gate its OWN reordered PRE-drop
// connected snapshot (first-writer staged at a later frame) passed the gate
// while it was canonical and transiently RESURRECTED the slot. The epoch
// discriminates: the pre-drop connected report carries the older pre-drop
// generation (`< witnessed.epoch`, which the drop bumped past), so it is
// rejected; a genuine reactivation carries `> witnessed.epoch` and is
// followed. `>=` keeps the legacy uniform-epoch follow intact. Direct
// provenance probe (the discriminator the corner turns on).
#[test]
fn within_cycle_pre_drop_epoch_blocks_follow_post_drop_epoch_follows() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7517)], DummySocket)
        .unwrap();

    // Host 0 witnessed its own drop of player 1 at freeze 2, generation 1
    // (connected at gen 0, then the drop bumped it to gen 1).
    session.witness_host_status_reports(
        0,
        &[
            ConnectionStatus::default(),
            ConnectionStatus {
                disconnected: true,
                last_frame: Frame::new(2),
                epoch: 1,
            },
        ],
    );
    assert_eq!(
        session.host_drop_witness[0][1],
        Some(DropWitness {
            freeze: Frame::new(2),
            epoch: 1
        })
    );
    // Spectator latched the drop at freeze 2.
    session.host_connect_status[1] = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::new(2),
        epoch: 1,
    };

    // A reordered PRE-drop connected snapshot carries generation 0 (< the
    // witnessed drop's generation 1): must NOT be followed (within-cycle).
    assert_eq!(
        session.reactivation_provenance(0, 1, 0),
        ReactivationProvenance::Unwitnessed,
        "a reordered pre-drop connected report (epoch 0 < drop epoch 1) must \
             not resurrect the dropped slot"
    );
    // The `>=` boundary (generation equal to the witnessed drop) follows —
    // this is exactly the legacy uniform-epoch world (all reports gen 0), so
    // there is no regression for peers that never arm the epoch.
    assert_eq!(
        session.reactivation_provenance(0, 1, 1),
        ReactivationProvenance::Witnessed,
        "epoch == witnessed drop generation follows (legacy uniform-epoch parity)"
    );
    // A genuine reactivation carries a strictly newer generation: followed.
    assert_eq!(
        session.reactivation_provenance(0, 1, 2),
        ReactivationProvenance::Witnessed,
        "a genuine reactivation (epoch 2 > drop epoch 1) is followed"
    );
}

// Consumption must not cost liveness for later genuine cycles: after a
// followed reactivation consumes the witness table, a host that witnesses
// the NEXT drop re-establishes its witness on its next drop-bearing packet
// (gossip rides every packet), so the next genuine reactivation is
// followed too. Single host, two full drop -> rejoin cycles.
#[test]
fn second_reactivation_followed_after_witness_consumption() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7512)], DummySocket)
        .unwrap();

    // Cycle 1: frames 0..=1 with player 1 dropped, frozen at F1 = 1.
    let dropped_at_1 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(1),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(0_i32, 20_u8), (1, 21)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_1.clone(),
            test_addr(7512),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            dropped_at_1.clone(),
            test_addr(7512),
        );
    }
    assert_eq!(
        session.host_drop_witness[0][1],
        Some(DropWitness {
            freeze: Frame::new(1),
            epoch: 0
        })
    );

    // Reactivation #1 (frames 2..=3): followed, and the follow CONSUMES
    // the witness.
    let reactivated_1 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(10),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(2_i32, 32_u8), (3, 33)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            reactivated_1.clone(),
            test_addr(7512),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            reactivated_1.clone(),
            test_addr(7512),
        );
    }
    assert!(!session.host_connect_status[1].disconnected);
    assert_eq!(
        session.host_drop_witness[0][1], None,
        "a followed reactivation must consume the witness"
    );

    // Cycle 2: frames 4..=5 with player 1 dropped again, frozen at F2 = 5.
    // The drop-bearing gossip re-establishes the witness post-consume.
    let dropped_at_5 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(5),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(4_i32, 34_u8), (5, 35)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_5.clone(),
            test_addr(7512),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            dropped_at_5.clone(),
            test_addr(7512),
        );
    }
    assert_eq!(
        session.host_connect_status[1],
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(5),
            epoch: 0,
        }
    );
    assert_eq!(
        session.host_drop_witness[0][1],
        Some(DropWitness {
            freeze: Frame::new(5),
            epoch: 0
        })
    );

    // Reactivation #2 (frames 6..=7): the re-established witness covers
    // the cycle-2 latch (5 >= 5), so the second genuine reactivation is
    // followed too — consumption costs no liveness across cycles.
    let reactivated_2 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(12),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(6_i32, 36_u8), (7, 37)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            reactivated_2.clone(),
            test_addr(7512),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            reactivated_2.clone(),
            test_addr(7512),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(7));
    assert!(
        !session.host_connect_status[1].disconnected,
        "the second genuine reactivation must be followed after the first \
             follow consumed the witness"
    );
    let synced = session.inputs_at_frame(Frame::new(7)).unwrap();
    assert_eq!(synced[1].1, InputStatus::Confirmed);
    assert_eq!(synced[1].0, 37_u8);
}

// Late-arrival guard: the late-arrival convergence path
// (`converge_latched_drop_status`) must not be a resurrect vector either. A
// never-witness host delivering a stale-connected snapshot for an
// already-committed frame leaves the latched drop untouched (the path only
// LOWERS an already-disconnected slot's freeze frame).
#[test]
fn late_arriving_connected_snapshot_does_not_resurrect_dropped_slot() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7507), test_addr(7508)], DummySocket)
        .unwrap();

    // Host 0 (canonical) commits frames 0..=2 with player 1 dropped,
    // frozen at F = 2.
    let dropped_at_2 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(0_i32, 20_u8), (1, 21), (2, 22)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_2.clone(),
            test_addr(7507),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            dropped_at_2.clone(),
            test_addr(7507),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(2));

    // Host 1 (lagging, never reported the drop) late-delivers the already
    // committed frame 1 with byte-identical inputs but a stale-connected
    // view of player 1.
    let stale_connected = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(1),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(6),
            epoch: 0,
        },
    ];
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 11),
        PlayerHandle::new(0),
        stale_connected.clone(),
        test_addr(7508),
    );
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 21),
        PlayerHandle::new(1),
        stale_connected,
        test_addr(7508),
    );

    assert!(session.spectator_divergence.is_none());
    assert_eq!(
        session.host_connect_status[1],
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        },
        "a late-arriving stale-connected snapshot must not resurrect the latched drop"
    );
}

// Adopt-arm x consume interaction: a stale STAGED drop snapshot that
// commits AFTER a followed reactivation consumed the witness table
// re-freezes the just-reactivated slot via the unconditional
// `(connected, disconnected)` ADOPT arm — a spectator-authored freeze
// fabricated post-follow from a stale staged snapshot. The committing
// host's own witness was wiped by the consume (all its drop-era arrivals
// predate the follow), so without the commit-time re-arm
// (`witness_adopted_drop`) NOTHING could ever re-open the slot: the host's
// later genuine connected gossip would be `Unwitnessed` forever, a
// permanent freeze the pre-provenance code recovered from. The spectator
// must instead RECOVER once the host catches up and gossips connected.
//
// Timeline: host 0 latches the drop (disc@1) and host 1's witness is
// armed; host 1, lagging on rearm processing, forwards frames 3..=4 early
// still carrying its stale disc@1 view (staged only — nothing commits);
// host 0's frame 2 (genuine rearm) commits the follow, consuming every
// witness; host 0 dies; host 1 becomes canonical and its stale staged
// frames commit, re-freezing the slot at disc@1; host 1 then catches up
// and gossips connected with real player-1 inputs.
#[test]
fn stale_staged_adopt_after_witness_consumption_recovers_when_host_catches_up() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7513), test_addr(7514)], DummySocket)
        .unwrap();

    // Host 0 (canonical) commits frames 0..=1 with player 1 dropped,
    // frozen at F = 1.
    let dropped_at_1 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(1),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(0_i32, 20_u8), (1, 21)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_1.clone(),
            test_addr(7513),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            dropped_at_1.clone(),
            test_addr(7513),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(1));
    assert_eq!(
        session.host_connect_status[1],
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(1),
            epoch: 0,
        }
    );

    // Host 1 lags on rearm processing: it forwards frames 3..=4 EARLY,
    // still carrying its stale disc@1 view (for the frozen slot it
    // forwards the frozen value, 21). These STAGE only — host 0 (the
    // canonical source) has no frame 2 yet, so nothing commits. The
    // arrivals arm host 1's witness at the stale freeze.
    for frame in 3..=4_i32 {
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_1.clone(),
            test_addr(7514),
        );
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 21),
            PlayerHandle::new(1),
            dropped_at_1.clone(),
            test_addr(7514),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(1));
    assert_eq!(
        session.host_drop_witness[1][1],
        Some(DropWitness {
            freeze: Frame::new(1),
            epoch: 0
        })
    );

    // Host 0's frame 2 (genuine rearm: player 1 connected again with a
    // real input) arrives and COMMITS: the reactivation is followed and
    // the follow consumes EVERY host's witness for player 1 — including
    // host 1's, whose drop-era arrivals all predate the consume.
    let reactivated = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(10),
            epoch: 0,
        },
    ];
    // test:
    session.handle_host_input(
        0,
        PlayerInput::new(Frame::new(2), 12),
        PlayerHandle::new(0),
        reactivated.clone(),
        test_addr(7513),
    );
    // test:
    session.handle_host_input(
        0,
        PlayerInput::new(Frame::new(2), 32),
        PlayerHandle::new(1),
        reactivated,
        test_addr(7513),
    );
    assert_eq!(session.last_recv_frame, Frame::new(2));
    assert!(
        !session.host_connect_status[1].disconnected,
        "the genuine rearm from the drop-witness host must be followed"
    );
    assert_eq!(
        session.host_drop_witness[0][1], None,
        "the follow must consume host 0's witness"
    );
    assert_eq!(
        session.host_drop_witness[1][1], None,
        "the follow must consume host 1's witness too"
    );

    // Host 0 dies; host 1 (re-indexed to 0) becomes canonical and its
    // STALE staged frames 3..=4 commit: the unconditional adopt arm
    // re-freezes the just-reactivated slot at disc@1.
    session.remove_disconnected_hosts(vec![0]);
    session.try_commit_ready_frames();
    assert_eq!(session.last_recv_frame, Frame::new(4));
    assert!(session.spectator_divergence.is_none());
    assert_eq!(
        session.host_connect_status[1],
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(1),
            epoch: 0,
        },
        "the stale staged snapshots re-freeze the slot via the adopt arm"
    );
    let refrozen = session.inputs_at_frame(Frame::new(4)).unwrap();
    assert_eq!(
        refrozen[1].1,
        InputStatus::Disconnected,
        "the adopt re-freeze is visible at the frames the stale snapshots cover"
    );
    assert_eq!(
        refrozen[1].0, 21_u8,
        "the re-frozen slot replays the value committed at the adopted freeze"
    );
    assert_eq!(
        session.host_drop_witness[0][1],
        Some(DropWitness {
            freeze: Frame::new(1),
            epoch: 0
        }),
        "the commit-time adopt must re-arm the COMMITTING host's witness at \
             the adopted freeze (the consume wiped its arrival-time witness)"
    );

    // Host 1 catches up: it processes the rearm and gossips player 1
    // connected with real inputs for frames 5..=6. The spectator just made
    // host 1's own report the latch, so host 1's later connected report —
    // which postdates the drop in its own in-order stream — must be
    // followed: anything else freezes the slot PERMANENTLY on a label the
    // spectator itself fabricated from a stale staged snapshot.
    let caught_up = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(12),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(5_i32, 55_u8), (6, 56)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            caught_up.clone(),
            test_addr(7514),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            caught_up.clone(),
            test_addr(7514),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(6));
    assert!(
        !session.host_connect_status[1].disconnected,
        "the spectator must RECOVER from its own stale-staged adopt re-freeze \
             once the committing host gossips connected, not freeze forever"
    );
    let recovered = session.inputs_at_frame(Frame::new(6)).unwrap();
    assert_eq!(recovered[0].1, InputStatus::Confirmed);
    assert_eq!(recovered[1].1, InputStatus::Confirmed);
    assert_eq!(recovered[1].0, 56_u8);
    // The recovery follow consumes the witnesses again, as every follow
    // does.
    assert_eq!(session.host_drop_witness[0][1], None);
}

// PINS A DOCUMENTED RESIDUAL, NOT DESIRED BEHAVIOR: the fail-closed window
// of arrival-time witness provenance (see the residual notes on
// `merge_connection_status`). A GENUINE reactivation gossiped only by a
// host whose drop-era reports for the CURRENT drop never reached this
// spectator — its only witness arrivals predate the previous follow's
// consume, with no drop-bearing packet after it — is not followed: the
// spectator keeps the frozen label rather than risking a resurrect it
// cannot distinguish from stale-connected gossip. If a future change adds
// a dedicated host -> spectator reactivation signal, this test SHOULD
// start failing and be replaced by a recovery assertion.
#[test]
fn genuine_reactivation_with_only_preconsume_witnesses_fails_closed_at_frozen_label() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7515), test_addr(7516)], DummySocket)
        .unwrap();

    // Cycle 1: host 0 (canonical) commits frames 0..=1 with player 1
    // dropped, frozen at F1 = 1; host 1 also witnessed it (delivers the
    // already-committed frame 1 with byte-identical inputs).
    let dropped_at_1 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(1),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(0_i32, 20_u8), (1, 21)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_1.clone(),
            test_addr(7515),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            dropped_at_1.clone(),
            test_addr(7515),
        );
    }
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 11),
        PlayerHandle::new(0),
        dropped_at_1.clone(),
        test_addr(7516),
    );
    // test:
    session.handle_host_input(
        1,
        PlayerInput::new(Frame::new(1), 21),
        PlayerHandle::new(1),
        dropped_at_1,
        test_addr(7516),
    );
    assert_eq!(
        session.host_drop_witness[1][1],
        Some(DropWitness {
            freeze: Frame::new(1),
            epoch: 0
        })
    );

    // Rearm #1: host 0 forwards frames 2..=3 with player 1 connected and
    // real inputs; the follow CONSUMES every witness for player 1. Host
    // 1's only witness arrivals are now strictly pre-consume.
    let reactivated = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(10),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(2_i32, 32_u8), (3, 33)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            reactivated.clone(),
            test_addr(7515),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            reactivated.clone(),
            test_addr(7515),
        );
    }
    assert!(!session.host_connect_status[1].disconnected);
    assert_eq!(session.host_drop_witness[1][1], None);

    // Cycle 2: host 0 commits frames 4..=5 with player 1 dropped AGAIN,
    // frozen at F2 = 5. Host 1's drop-2-era packets are ALL lost: no
    // drop-bearing packet from host 1 arrives after the consume, so its
    // witness stays None.
    let dropped_at_5 = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(5),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(4_i32, 34_u8), (5, 35)] {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            dropped_at_5.clone(),
            test_addr(7515),
        );
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            dropped_at_5.clone(),
            test_addr(7515),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(5));
    assert_eq!(session.host_drop_witness[1][1], None);

    // The mesh GENUINELY rearms player 1, but host 0 dies before
    // forwarding the rearm. Host 1 — whose drop-2-era packets never
    // arrived — forwards frames 6..=7 with player 1 connected and real
    // inputs. This is a genuine reactivation the spectator cannot
    // distinguish from stale-connected gossip.
    let rearmed = vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(12),
            epoch: 0,
        },
    ];
    for (frame, p1) in [(6_i32, 66_u8), (7, 67)] {
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), 10 + frame as u8),
            PlayerHandle::new(0),
            rearmed.clone(),
            test_addr(7516),
        );
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(frame), p1),
            PlayerHandle::new(1),
            rearmed.clone(),
            test_addr(7516),
        );
    }
    session.remove_disconnected_hosts(vec![0]);
    session.try_commit_ready_frames();
    assert_eq!(session.last_recv_frame, Frame::new(7));
    assert!(session.spectator_divergence.is_none());

    // Documented fail-closed degradation: the genuine reactivation is NOT
    // followed (host 1 has no post-consume witness), so the frozen label
    // persists and the slot keeps replaying the cycle-2 frozen value.
    assert_eq!(
        session.host_connect_status[1],
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(5),
            epoch: 0,
        },
        "a witness-less genuine reactivation fails closed at the frozen \
             label (documented residual; safe direction)"
    );
    let synced = session.inputs_at_frame(Frame::new(7)).unwrap();
    assert_eq!(synced[0].1, InputStatus::Confirmed);
    assert_eq!(synced[1].1, InputStatus::Disconnected);
    assert_eq!(
        synced[1].0, 35_u8,
        "the frozen slot keeps replaying the cycle-2 freeze value"
    );
}

#[test]
fn spectator_all_hosts_dropped_drains_buffered_frames_then_terminal_truncation() {
    let mut session = create_test_spectator_session().unwrap();
    session.state = SessionState::Running;
    session.hosts.clear();
    session.current_frame = Frame::NULL;
    session.last_recv_frame = Frame::new(1);

    for frame in [Frame::new(0), Frame::new(1)] {
        let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
        session.inputs[buffer_index][0] = PlayerInput::new(frame, frame.as_i32() as u8);
        session.inputs[buffer_index][1] =
            PlayerInput::new(frame, frame.as_i32().saturating_add(10) as u8);
        session.label_committed_frame(frame);
    }

    let first = session.advance_frame().unwrap();
    assert_eq!(session.current_frame(), Frame::new(0));
    assert_eq!(
        first
            .iter()
            .filter(|request| matches!(request, FortressRequest::AdvanceFrame { .. }))
            .count(),
        1
    );

    let second = session.advance_frame().unwrap();
    assert_eq!(session.current_frame(), Frame::new(1));
    assert_eq!(
        second
            .iter()
            .filter(|request| matches!(request, FortressRequest::AdvanceFrame { .. }))
            .count(),
        1
    );

    assert!(matches!(
        session.advance_frame(),
        Err(FortressError::SpectatorStreamEnded { frame }) if frame == Frame::new(2)
    ));
}

#[test]
fn spectator_at_the_catchup_threshold_advances_at_normal_speed() {
    // The contract is "more than max_frames_behind" triggers catch-up. At
    // the exact boundary a larger catchup_speed must not apply, so one call
    // advances exactly one (normal-speed) frame.
    let mut session =
        create_test_spectator_session_with_config(2, 60, 2, 3).expect("spectator session");
    session.state = SessionState::Running;
    session.current_frame = Frame::NULL;
    session.last_recv_frame = Frame::new(1);
    for frame in [Frame::new(0), Frame::new(1)] {
        let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
        session.inputs[buffer_index][0] = PlayerInput::new(frame, frame.as_i32() as u8);
        session.inputs[buffer_index][1] =
            PlayerInput::new(frame, frame.as_i32().saturating_add(10) as u8);
        session.label_committed_frame(frame);
    }

    let requests = session.advance_frame().expect("boundary advance succeeds");

    assert_eq!(session.current_frame(), Frame::new(0));
    assert_eq!(
        requests
            .iter()
            .filter(|request| matches!(request, FortressRequest::AdvanceFrame { .. }))
            .count(),
        1
    );
}

#[test]
fn spectator_zero_catchup_with_a_live_host_returns_ok_empty_while_behind() {
    // Compatibility contract: while at least one host remains, zero
    // catch-up means "attempt no advance while behind", even though the
    // same session drains buffered frames once every host has left.
    let mut session =
        create_test_spectator_session_with_config(2, 60, 0, 0).expect("spectator session");
    session.state = SessionState::Running;
    session.current_frame = Frame::NULL;
    session.last_recv_frame = Frame::new(40);

    let requests = session
        .advance_frame()
        .expect("a host-present zero catch-up call must be a compatibility no-op");
    assert!(requests.is_empty());
    assert_eq!(session.current_frame(), Frame::NULL);
}

#[test]
fn spectator_all_hosts_dropped_with_catchup_disabled_drains_then_reports_terminal_truncation() {
    // `catchup_speed == 0` deliberately skips catch-up advances while a
    // host remains, but the terminal drain must still deliver the buffered
    // prefix before reporting the end: no future host can supply more, and
    // returning Ok(empty) forever would wedge the caller.
    let mut session =
        create_test_spectator_session_with_config(2, 60, 0, 0).expect("spectator session");
    session.state = SessionState::Running;
    session.hosts.clear();
    session.current_frame = Frame::NULL;
    session.last_recv_frame = Frame::new(2);
    for frame in [Frame::new(0), Frame::new(1), Frame::new(2)] {
        let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
        session.inputs[buffer_index][0] = PlayerInput::new(frame, frame.as_i32() as u8);
        session.inputs[buffer_index][1] =
            PlayerInput::new(frame, frame.as_i32().saturating_add(10) as u8);
        session.label_committed_frame(frame);
    }

    for expected in [Frame::new(0), Frame::new(1), Frame::new(2)] {
        let requests = session
            .advance_frame()
            .expect("the terminal drain must deliver buffered frames");
        assert_eq!(session.current_frame(), expected);
        assert_eq!(
            requests
                .iter()
                .filter(|request| matches!(request, FortressRequest::AdvanceFrame { .. }))
                .count(),
            1
        );
    }

    assert!(matches!(
        session.advance_frame(),
        Err(FortressError::SpectatorStreamEnded { frame }) if frame == Frame::new(3)
    ));
}

#[test]
fn spectator_stream_delay_releases_after_clean_all_hosts_disconnect() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(crate::SpectatorConfig {
            stream_delay: 2,
            ..crate::SpectatorConfig::default()
        })
        .start_spectator_session(test_addr(7061), DummySocket)
        .unwrap();
    session.state = SessionState::Running;
    session.hosts.clear();
    session.current_frame = Frame::NULL;
    session.last_recv_frame = Frame::new(3);

    for frame in [Frame::new(0), Frame::new(1), Frame::new(2), Frame::new(3)] {
        let buffer_index = frame.buffer_index(session.buffer_size).unwrap();
        session.inputs[buffer_index][0] = PlayerInput::new(frame, frame.as_i32() as u8);
        session.inputs[buffer_index][1] =
            PlayerInput::new(frame, frame.as_i32().saturating_add(10) as u8);
        session.label_committed_frame(frame);
    }

    for expected in 0..=3 {
        let requests = session.advance_frame().unwrap();
        assert_eq!(session.current_frame(), Frame::new(expected));
        assert_eq!(
            requests
                .iter()
                .filter(|request| matches!(request, FortressRequest::AdvanceFrame { .. }))
                .count(),
            1
        );
    }
    assert!(matches!(
        session.advance_frame(),
        Err(FortressError::SpectatorStreamEnded { frame }) if frame == Frame::new(4)
    ));
}

#[test]
fn spectator_stream_delay_boundary_returns_prediction_threshold() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(crate::SpectatorConfig {
            stream_delay: 2,
            ..crate::SpectatorConfig::default()
        })
        .start_spectator_session(test_addr(7060), DummySocket)
        .unwrap();
    session.state = SessionState::Running;
    session.current_frame = Frame::new(3);
    session.last_recv_frame = Frame::new(5);
    let blocked_frame = Frame::new(4);
    let buffer_index = blocked_frame.buffer_index(session.buffer_size).unwrap();
    session.inputs[buffer_index][0] = PlayerInput::new(blocked_frame, 40);
    session.inputs[buffer_index][1] = PlayerInput::new(blocked_frame, 41);

    let result = session.advance_frame();

    assert!(matches!(result, Err(FortressError::PredictionThreshold)));
    assert_eq!(session.current_frame(), Frame::new(3));
}

// ==========================================
// Failover / Multi-host Tests
// ==========================================

#[test]
fn spectator_session_single_host_reports_one_host() {
    let session = create_test_spectator_session().unwrap();
    assert_eq!(session.num_hosts(), 1);
}

#[test]
fn spectator_session_multi_host_reports_host_count() {
    let session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(
            &[test_addr(7100), test_addr(7101), test_addr(7102)],
            DummySocket,
        )
        .unwrap();
    assert_eq!(session.num_hosts(), 3);
}

#[test]
fn spectator_remove_disconnected_hosts_uses_original_indices() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(
            &[
                test_addr(7110),
                test_addr(7111),
                test_addr(7112),
                test_addr(7113),
            ],
            DummySocket,
        )
        .unwrap();

    session.remove_disconnected_hosts(vec![2, 0, 2]);

    let remaining_ports: Vec<_> = session
        .hosts
        .iter()
        .map(|host| host.peer_addr().port())
        .collect();
    assert_eq!(remaining_ports, vec![7111, 7113]);
}

#[test]
fn spectator_remove_disconnected_hosts_ignores_invalid_indices() {
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_violation_observer(observer.clone())
        .start_spectator_session_multi(
            &[test_addr(7120), test_addr(7121), test_addr(7122)],
            DummySocket,
        )
        .unwrap();

    session.remove_disconnected_hosts(vec![usize::MAX, 1]);

    let remaining_ports: Vec<_> = session
        .hosts
        .iter()
        .map(|host| host.peer_addr().port())
        .collect();
    assert_eq!(remaining_ports, vec![7120, 7122]);
    assert!(observer
        .violations()
        .iter()
        .any(|violation| violation.kind == ViolationKind::InternalError));
}

#[test]
fn spectator_session_multi_host_empty_is_rejected() {
    let session: FortressResult<SpectatorSession<TestConfig>> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[], DummySocket);
    assert!(session.is_err());
}

// ==========================================
// Rewind / Stream-delay Accessor Tests
// ==========================================

fn create_spectator_with_stream_and_rewind(
    stream_delay: usize,
    enable_rewind: bool,
) -> SpectatorSession<TestConfig> {
    use crate::SpectatorConfig;
    deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(SpectatorConfig {
            stream_delay,
            enable_rewind,
            ..SpectatorConfig::default()
        })
        .start_spectator_session(test_addr(7200), DummySocket)
        .unwrap()
}

#[test]
fn spectator_session_rewind_disabled_by_default() {
    let session = create_test_spectator_session().unwrap();
    assert!(!session.is_rewind_enabled());
    assert_eq!(session.stream_delay(), 0);
}

#[test]
fn spectator_session_rewind_and_stream_delay_accessors() {
    let session = create_spectator_with_stream_and_rewind(5, true);
    assert!(session.is_rewind_enabled());
    assert_eq!(session.stream_delay(), 5);
}

#[test]
fn spectator_session_seek_when_rewind_disabled_returns_not_supported() {
    let mut session = create_spectator_with_stream_and_rewind(0, false);
    let result = session.seek_to_frame(Frame::new(0));
    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::NotSupported {
                operation: "seek_to_frame"
            }
        })
    ));
}

#[test]
fn spectator_session_seek_negative_frame_returns_must_be_non_negative() {
    let mut session = create_spectator_with_stream_and_rewind(0, true);
    let result = session.seek_to_frame(Frame::new(-3));
    assert!(matches!(
        result,
        Err(FortressError::InvalidFrameStructured {
            reason: InvalidFrameReason::MustBeNonNegative,
            ..
        })
    ));
}

#[test]
fn spectator_session_seek_unsaved_frame_returns_missing_state() {
    let mut session = create_spectator_with_stream_and_rewind(0, true);
    // No frames have been saved yet, so seeking to any frame is MissingState.
    let result = session.seek_to_frame(Frame::new(0));
    assert!(matches!(
        result,
        Err(FortressError::InvalidFrameStructured {
            reason: InvalidFrameReason::MissingState,
            ..
        })
    ));
}

/// #1202: after a divergence no frame plays, so a seek to a saved one must not succeed either.
#[test]
fn spectator_session_seek_after_divergence_returns_the_divergence() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(crate::SpectatorConfig {
            enable_rewind: true,
            ..crate::SpectatorConfig::default()
        })
        .start_spectator_session_multi(&[test_addr(7311), test_addr(7312)], DummySocket)
        .unwrap();
    session.state = SessionState::Running;
    let status = vec![ConnectionStatus::default(); 2];
    for frame in 0..3 {
        queue_host_input(&mut session, 0, Frame::new(frame), [1, 2], status.clone());
        for request in session.advance_frame().unwrap() {
            if let FortressRequest::SaveGameState { cell, frame } = request {
                cell.save(frame, Some(0), None);
            }
        }
    }
    assert!(session.seek_to_frame(Frame::new(1)).is_ok());

    queue_host_input(&mut session, 1, Frame::new(2), [9, 2], status);
    session.poll_remote_clients();
    let divergence = session.advance_frame().err();
    assert!(matches!(
        divergence,
        Some(FortressError::SpectatorDivergence { .. })
    ));
    assert_eq!(session.seek_to_frame(Frame::new(0)).err(), divergence);
    assert_eq!(session.current_frame(), Frame::new(1));
}

#[test]
fn spectator_session_seek_max_frame_returns_arithmetic_overflow() {
    let mut session = create_spectator_with_stream_and_rewind(0, true);
    let result = session.seek_to_frame(Frame::new(i32::MAX));
    assert!(matches!(
        result,
        Err(FortressError::FrameArithmeticOverflow {
            frame,
            operand: 1,
            operation: "add"
        }) if frame == Frame::new(i32::MAX)
    ));
}

/// #1039: in the F9 case (hosts froze a slot at different frames), a slot
/// that stays dropped longer than the input ring keeps playing the converged
/// freeze value after that frame has left the ring, not the canonical host's
/// own frozen value.
#[test]
fn converged_freeze_value_outlives_the_input_ring() {
    const RING: usize = 8;
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(crate::SpectatorConfig {
            buffer_size: RING,
            ..crate::SpectatorConfig::default()
        })
        .start_spectator_session_multi(&[test_addr(7431), test_addr(7432)], DummySocket)
        .unwrap();
    let dropped_at = |freeze: i32| {
        vec![
            ConnectionStatus::default(),
            ConnectionStatus {
                disconnected: true,
                last_frame: Frame::new(freeze),
                epoch: 1,
            },
        ]
    };
    let live = || vec![ConnectionStatus::default(); 2];
    let last = (3 * RING) as i32;
    let feed = |session: &mut SpectatorSession<TestConfig>,
                host: usize,
                frames: std::ops::RangeInclusive<i32>| {
        for frame in frames {
            // Host 0 froze player 1 at 4 (forwarding 44 past it); host 1 at 2.
            let (freeze, p1) = if host == 0 {
                (4, 40 + frame.min(4) as u8)
            } else {
                (2, 40 + frame as u8)
            };
            let status = if frame <= freeze {
                live()
            } else {
                dropped_at(freeze)
            };
            // test:
            session.handle_host_input(
                host,
                PlayerInput::new(Frame::new(frame), 10 + frame as u8),
                PlayerHandle::new(0),
                status.clone(),
                test_addr(7431 + host as u16),
            );
            if frame <= freeze || host == 0 {
                // test:
                session.handle_host_input(
                    host,
                    PlayerInput::new(Frame::new(frame), p1),
                    PlayerHandle::new(1),
                    status,
                    test_addr(7431 + host as u16),
                );
            }
        }
    };
    feed(&mut session, 0, 0..=5);
    feed(&mut session, 1, 0..=5);
    assert_eq!(
        session.host_connect_status[1].last_frame,
        Frame::new(2),
        "the latch converged to the lower freeze"
    );
    assert_eq!(
        session.inputs_at_frame(Frame::new(5)).unwrap()[1],
        (42, InputStatus::Disconnected),
        "while frame 2 is in the ring, the converged value plays"
    );
    feed(&mut session, 0, 6..=last);
    feed(&mut session, 1, 6..=last);
    assert!(session.spectator_divergence.is_none());
    assert_eq!(session.last_recv_frame, Frame::new(last));
    for frame in (last - RING as i32 + 1)..=last {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (42, InputStatus::Disconnected),
            "frame {frame} plays the converged value after frame 2 left the ring"
        );
    }
}

/// #1039: a seek back across two followed reactivations replays every frame
/// with the (value, status) it played the first time, though both follows
/// landed after those frames played.
#[test]
fn seek_back_across_two_follows_replays_the_same_frames() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(crate::SpectatorConfig {
            enable_rewind: true,
            ..crate::SpectatorConfig::default()
        })
        .start_spectator_session(test_addr(7433), DummySocket)
        .unwrap();
    session.state = SessionState::Running;
    let slot_one = |frame: i32| match frame {
        3..=5 => ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 1,
        },
        6..=8 => ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(5),
            epoch: 2,
        },
        9..=11 => ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(8),
            epoch: 3,
        },
        12.. => ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(11),
            epoch: 4,
        },
        _ => ConnectionStatus::default(),
    };
    let play = |session: &mut SpectatorSession<TestConfig>| {
        let mut played = Vec::new();
        loop {
            match session.advance_frame() {
                Ok(requests) => {
                    for request in requests {
                        match request {
                            FortressRequest::SaveGameState { cell, frame } => {
                                cell.save(frame, Some(0), None);
                            },
                            FortressRequest::AdvanceFrame { inputs } => played.push(inputs),
                            FortressRequest::LoadGameState { .. } => {},
                        }
                    }
                },
                Err(FortressError::PredictionThreshold) => break,
                Err(error) => panic!("unexpected advance error: {error:?}"),
            }
        }
        played
    };
    // Each drop's frames play before the follow that closes it arrives.
    let mut first = Vec::new();
    for frames in [0..=5_i32, 6..=11, 12..=17] {
        for frame in frames {
            feed_host_zero_frame(
                &mut session,
                frame,
                [10 + frame as u8, 20 + frame as u8],
                vec![ConnectionStatus::default(), slot_one(frame)],
            );
        }
        first.extend(play(&mut session));
    }
    assert_eq!(first.len(), 18);
    for (frame, inputs) in first.iter().enumerate() {
        let expected = match frame {
            3..=5 => (22, InputStatus::Disconnected),
            9..=11 => (28, InputStatus::Disconnected),
            _ => (20 + frame as u8, InputStatus::Confirmed),
        };
        assert_eq!(inputs[1], expected, "frame {frame} on the first pass");
    }
    session
        .seek_to_frame(Frame::new(2))
        .expect("frame 2 is in the rewind window");
    let replay = play(&mut session);
    assert_eq!(replay.len(), 15);
    for (offset, (expected, actual)) in first[3..].iter().zip(&replay).enumerate() {
        assert_eq!(
            expected,
            actual,
            "frame {} differs on the replay",
            offset + 3
        );
    }
}

/// Feeds host 0's frame `frame` for both players under one status.
fn feed_host_zero_frame(
    session: &mut SpectatorSession<TestConfig>,
    frame: i32,
    inputs: [u8; 2],
    status: Vec<ConnectionStatus>,
) {
    for (player, value) in inputs.into_iter().enumerate() {
        // test:
        session.handle_host_input(
            0,
            PlayerInput::new(Frame::new(frame), value),
            PlayerHandle::new(player),
            status.clone(),
            test_addr(7441),
        );
    }
}

fn slot_one_status(disconnected: bool, last_frame: i32, epoch: u16) -> Vec<ConnectionStatus> {
    vec![
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected,
            last_frame: Frame::new(last_frame),
            epoch,
        },
    ]
}

/// #1039: a lower freeze that reaches the latch only when its frame commits
/// (the host's later frame was staged before the frame that adopted the
/// drop) relabels every frame it froze, as the lazy read did.
#[test]
fn a_freeze_lowered_at_commit_relabels_the_frames_it_froze() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session(test_addr(7441), DummySocket)
        .unwrap();
    for frame in 0..=4 {
        feed_host_zero_frame(
            &mut session,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            slot_one_status(false, frame, 0),
        );
    }
    // Frame 6 (freeze lowered to 2) arrives before frame 5 (freeze 4).
    feed_host_zero_frame(&mut session, 6, [16, 42], slot_one_status(true, 2, 1));
    assert_eq!(session.last_recv_frame, Frame::new(4));
    feed_host_zero_frame(&mut session, 5, [15, 44], slot_one_status(true, 4, 1));
    assert_eq!(session.last_recv_frame, Frame::new(6));
    assert_eq!(session.host_connect_status[1].last_frame, Frame::new(2));
    for frame in 3..=6 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (42, InputStatus::Disconnected),
            "frame {frame} plays the lowered freeze value"
        );
    }
}

/// #1039: a freeze frame latched before it commits (a host's status is
/// current when it forwards an older frame), then lowered by a second
/// host's report, keeps the frozen value once that frame leaves the ring.
#[test]
fn a_freeze_latched_ahead_of_commits_keeps_its_value_past_the_ring() {
    const RING: usize = 8;
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(crate::SpectatorConfig {
            buffer_size: RING,
            ..crate::SpectatorConfig::default()
        })
        .start_spectator_session_multi(&[test_addr(7451), test_addr(7452)], DummySocket)
        .unwrap();
    let feed = |session: &mut SpectatorSession<TestConfig>,
                host: usize,
                frames: std::ops::RangeInclusive<i32>| {
        // Host 0 froze player 1 at 4, host 1 at 3; both report the drop
        // from frame 1 on.
        let freeze = if host == 0 { 4 } else { 3 };
        for frame in frames {
            let status = slot_one_status(frame >= 1, if frame >= 1 { freeze } else { 0 }, 1);
            // test:
            session.handle_host_input(
                host,
                PlayerInput::new(Frame::new(frame), 10 + frame as u8),
                PlayerHandle::new(0),
                status.clone(),
                test_addr(7451 + host as u16),
            );
            if host == 0 || frame <= freeze {
                // test:
                session.handle_host_input(
                    host,
                    PlayerInput::new(Frame::new(frame), 40 + frame.min(freeze) as u8),
                    PlayerHandle::new(1),
                    status,
                    test_addr(7451 + host as u16),
                );
            }
        }
    };
    feed(&mut session, 0, 0..=1);
    feed(&mut session, 1, 0..=1);
    assert_eq!(session.last_recv_frame, Frame::new(1));
    assert_eq!(session.host_connect_status[1].last_frame, Frame::new(3));
    let last = (3 * RING) as i32;
    feed(&mut session, 0, 2..=last);
    feed(&mut session, 1, 2..=last);
    assert!(session.spectator_divergence.is_none());
    for frame in (last - RING as i32 + 1)..=last {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (43, InputStatus::Disconnected),
            "frame {frame} plays the value at the freeze frame latched before it committed"
        );
    }
}

/// #1039, #1097: after a late follow closed the era (2, 5), the slot drops
/// again at 3, inside that era: the mesh freezes frames past 3 at the input
/// at 3, so frame 4 plays it, while frame 3 keeps its era label. A later
/// report lowering the era to 1 relabels the era's frames up to 3 only.
#[test]
fn a_drop_inside_a_closed_era_owns_the_frames_above_its_freeze() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7441), test_addr(7442)], DummySocket)
        .unwrap();
    let p1_at = |frame: i32| match frame {
        3..=4 => 30 + frame as u8,
        5..=7 => 50 + frame as u8,
        8 => 33,
        _ => 40 + frame as u8,
    };
    for frame in 0..=8 {
        let status = match frame {
            0..=2 => slot_one_status(false, frame, 0),
            3..=4 => slot_one_status(true, 2, 1),
            5..=7 => slot_one_status(false, 4, 2),
            _ => slot_one_status(true, 3, 3),
        };
        feed_host_zero_frame(
            &mut session,
            frame,
            [10 + frame as u8, p1_at(frame)],
            status,
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(8));
    assert_eq!(session.host_connect_status[1].last_frame, Frame::new(3));
    let played = |session: &SpectatorSession<TestConfig>, frame: i32| {
        session.inputs_at_frame(Frame::new(frame)).unwrap()[1]
    };
    assert_eq!(played(&session, 3), (42, InputStatus::Disconnected));
    for frame in 4..=8 {
        assert_eq!(
            played(&session, frame),
            (33, InputStatus::Disconnected),
            "frame {frame} plays the new drop's frozen value"
        );
    }

    // Host 1's late frame-3 report froze the slot at 1.
    for (player, value) in [(0, 13), (1, p1_at(3))] {
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(3), value),
            PlayerHandle::new(player),
            slot_one_status(true, 1, 1),
            test_addr(7442),
        );
    }
    assert!(session.spectator_divergence.is_none());
    for frame in 2..=3 {
        assert_eq!(
            played(&session, frame),
            (41, InputStatus::Disconnected),
            "era frame {frame} plays the lowered era value"
        );
    }
    assert_eq!(
        played(&session, 4),
        (33, InputStatus::Disconnected),
        "frame 4 stays with the live drop"
    );
}

/// #1039: a drop latched below the latest closed era's freeze (a freeze no
/// honest host reports: the slot was live there) never relabels the frames
/// that were live in that closed cycle.
#[test]
fn a_drop_below_a_closed_eras_freeze_leaves_that_cycles_live_frames() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session(test_addr(7441), DummySocket)
        .unwrap();
    for frame in 0..=8 {
        let (p1, status) = match frame {
            0..=3 => (40 + frame as u8, slot_one_status(false, frame, 0)),
            4..=5 => (43, slot_one_status(true, 3, 1)),
            6..=7 => (50 + frame as u8, slot_one_status(false, 5, 2)),
            _ => (41, slot_one_status(true, 1, 3)),
        };
        feed_host_zero_frame(&mut session, frame, [10 + frame as u8, p1], status);
    }
    assert_eq!(session.host_connect_status[1].last_frame, Frame::new(1));
    for frame in 2..=3 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (40 + frame as u8, InputStatus::Confirmed),
            "frame {frame} was live before the closed era"
        );
    }
}

/// #1039: a relabel outside a commit (a second host's late report lowers
/// the latched freeze) reaches the oldest frame still in the input ring.
#[test]
fn a_late_lowering_relabels_the_oldest_frame_in_the_ring() {
    const RING: usize = 8;
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .with_spectator_config(crate::SpectatorConfig {
            buffer_size: RING,
            ..crate::SpectatorConfig::default()
        })
        .start_spectator_session_multi(&[test_addr(7461), test_addr(7462)], DummySocket)
        .unwrap();
    for frame in 0..=12 {
        feed_host_zero_frame(
            &mut session,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            slot_one_status(false, frame, 0),
        );
    }
    feed_host_zero_frame(&mut session, 13, [23, 52], slot_one_status(true, 12, 1));
    assert_eq!(session.last_recv_frame, Frame::new(13));
    assert_eq!(
        session.inputs_at_frame(Frame::new(6)).unwrap()[1],
        (46, InputStatus::Confirmed)
    );
    // Host 1 froze the slot at 3, below the ring's oldest frame, 6.
    for (player, value) in [(0, 23), (1, 52)] {
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(13), value),
            PlayerHandle::new(player),
            slot_one_status(true, 3, 1),
            test_addr(7462),
        );
    }
    assert_eq!(session.host_connect_status[1].last_frame, Frame::new(3));
    for frame in 6..=13 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1].1,
            InputStatus::Disconnected,
            "frame {frame} is past the lowered freeze"
        );
    }
    assert!(
        session.relabel_stats.max_frames_visited <= RING,
        "a relabel visits at most the ring ({} frames)",
        session.relabel_stats.max_frames_visited
    );
}

/// #1039, #1097: a drop latched inside a closed era (after a late follow)
/// keeps the frames above its freeze once a later follow closes it too: a
/// late report lowering the earlier era relabels that era only up to the
/// later drop's freeze. Main played the earlier era's value there once the
/// second follow landed.
#[test]
fn a_closed_drop_inside_an_earlier_era_keeps_the_frames_above_its_freeze() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7471), test_addr(7472)], DummySocket)
        .unwrap();
    for frame in 0..=16 {
        let status = match frame {
            0..=2 => slot_one_status(false, frame, 0),
            3..=9 => slot_one_status(true, 2, 1),
            10..=11 => slot_one_status(false, 9, 2),
            12..=14 => slot_one_status(true, 6, 3),
            _ => slot_one_status(false, 14, 4),
        };
        feed_host_zero_frame(
            &mut session,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            status,
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(16));
    assert!(!session.host_connect_status[1].disconnected);
    let played = |session: &SpectatorSession<TestConfig>, frame: i32| {
        session.inputs_at_frame(Frame::new(frame)).unwrap()[1]
    };
    for frame in 7..=14 {
        assert_eq!(
            played(&session, frame),
            (46, InputStatus::Disconnected),
            "frame {frame} plays the drop at 6"
        );
    }

    // Host 1's late frame-8 report froze the first drop at 1.
    for (player, value) in [(0, 18), (1, 48)] {
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(8), value),
            PlayerHandle::new(player),
            slot_one_status(true, 1, 1),
            test_addr(7472),
        );
    }
    assert!(session.spectator_divergence.is_none());
    for frame in 2..=6 {
        assert_eq!(
            played(&session, frame),
            (41, InputStatus::Disconnected),
            "frame {frame} plays the lowered first drop"
        );
    }
    for frame in 7..=14 {
        assert_eq!(
            played(&session, frame),
            (46, InputStatus::Disconnected),
            "frame {frame} stays with the drop at 6"
        );
    }
}

/// #1098 mutation gaps: a dropped slot's latch relabels the ring only when
/// it adopts a drop or lowers its freeze, not on every commit.
#[test]
fn a_steady_drop_relabels_only_when_its_latch_changes() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session(test_addr(7481), DummySocket)
        .unwrap();
    for frame in 0..=4 {
        feed_host_zero_frame(
            &mut session,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            slot_one_status(false, frame, 0),
        );
    }
    assert_eq!(
        session.relabel_stats.current_cycle_passes, 0,
        "live commits"
    );
    for frame in 5..=12 {
        feed_host_zero_frame(
            &mut session,
            frame,
            [10 + frame as u8, 44],
            slot_one_status(true, 4, 1),
        );
    }
    assert_eq!(
        session.relabel_stats.current_cycle_passes, 1,
        "only the adopting commit relabels"
    );
    feed_host_zero_frame(&mut session, 13, [23, 42], slot_one_status(true, 2, 1));
    assert_eq!(session.last_recv_frame, Frame::new(13));
    assert_eq!(
        session.relabel_stats.current_cycle_passes, 2,
        "the lowering relabels once"
    );
    for frame in 3..=13 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (42, InputStatus::Disconnected),
            "frame {frame}"
        );
    }
}

/// #1098 mutation gaps: a late report at a closed era's own freeze changes
/// nothing, so it does not relabel the era; a lower one does.
#[test]
fn a_report_at_a_closed_eras_freeze_does_not_relabel_it() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7483), test_addr(7484)], DummySocket)
        .unwrap();
    for frame in 0..=6 {
        let status = match frame {
            0..=2 => slot_one_status(false, frame, 0),
            3..=4 => slot_one_status(true, 2, 1),
            _ => slot_one_status(false, 4, 2),
        };
        feed_host_zero_frame(
            &mut session,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            status,
        );
    }
    let late_host_one_report =
        |session: &mut SpectatorSession<TestConfig>, frame: i32, freeze: i32| {
            for (player, value) in [(0, 10 + frame as u8), (1, 40 + frame as u8)] {
                // test:
                session.handle_host_input(
                    1,
                    PlayerInput::new(Frame::new(frame), value),
                    PlayerHandle::new(player),
                    slot_one_status(true, freeze, 1),
                    test_addr(7484),
                );
            }
        };
    late_host_one_report(&mut session, 4, 2);
    assert_eq!(session.relabel_stats.era_passes, 0, "same freeze");
    assert_eq!(
        session.inputs_at_frame(Frame::new(4)).unwrap()[1],
        (42, InputStatus::Disconnected)
    );
    late_host_one_report(&mut session, 1, 1);
    assert_eq!(session.relabel_stats.era_passes, 1, "lower freeze");
    assert!(session.spectator_divergence.is_none());
    for frame in 2..=4 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (41, InputStatus::Disconnected),
            "frame {frame}"
        );
    }
}

/// #1098 mutation gaps, #1097: a host that reopened before forwarding its
/// frozen frames reports its lower freeze only on frames at or below it.
/// That report still lowers the closed era.
#[test]
fn a_report_at_or_below_its_own_freeze_lowers_the_closed_era() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7485), test_addr(7486)], DummySocket)
        .unwrap();
    for frame in 0..=11 {
        let status = match frame {
            0..=5 => slot_one_status(false, frame, 0),
            6..=9 => slot_one_status(true, 5, 1),
            _ => slot_one_status(false, 9, 2),
        };
        feed_host_zero_frame(
            &mut session,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            status,
        );
    }
    assert_eq!(
        session.inputs_at_frame(Frame::new(7)).unwrap()[1],
        (45, InputStatus::Disconnected)
    );
    // Host 1 froze the slot at 3 and reports it on frame 2, below its
    // freeze, with the input it played there.
    for (player, value) in [(0, 12), (1, 42)] {
        // test:
        session.handle_host_input(
            1,
            PlayerInput::new(Frame::new(2), value),
            PlayerHandle::new(player),
            slot_one_status(true, 3, 1),
            test_addr(7486),
        );
    }
    assert!(session.spectator_divergence.is_none());
    for frame in 4..=9 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (43, InputStatus::Disconnected),
            "frame {frame} plays the lowered freeze"
        );
    }
}

/// #1101: the stale-slot bitset marks exactly the slots given, across word
/// boundaries, and holds the first 64 slots inline.
#[test]
fn stale_slots_mark_exactly_the_given_slots() {
    let mut stale = StaleSlots::default();
    assert!(!stale.contains(0));
    assert!(stale.mark(1));
    assert!(stale.mark(63));
    assert!(!stale.0.spilled(), "64 slots fit inline");
    assert_eq!(stale.0.len(), 1);
    assert!(stale.mark(64));
    assert_eq!(stale.0.len(), 2, "one word per 64 slots");
    assert!(stale.mark(130));
    assert_eq!(stale.0.len(), 3);
    assert!(stale.mark(1), "marking twice is idempotent");
    assert_eq!(stale.0.len(), 3);
    for slot in 0..200 {
        assert_eq!(
            stale.contains(slot),
            [1, 63, 64, 130].contains(&slot),
            "slot {slot}"
        );
    }
}

/// Feeds one host's inputs for `frame` with `status`, as its stream would.
fn feed_host_frame(
    session: &mut SpectatorSession<TestConfig>,
    host: usize,
    frame: i32,
    inputs: [u8; 2],
    status: Vec<ConnectionStatus>,
) {
    for (player, value) in inputs.into_iter().enumerate() {
        // test:
        session.handle_host_input(
            host,
            PlayerInput::new(Frame::new(frame), value),
            PlayerHandle::new(player),
            status.clone(),
            test_addr(7491 + host as u16),
        );
    }
}

/// Slot 1 drops at frame 3 (freeze 2) and frame 10 (freeze 9), and is
/// followed at frames 5 and 13: closed eras (2, 5) and (9, 13).
fn two_drop_cycle_status(frame: i32) -> Vec<ConnectionStatus> {
    match frame {
        0..=2 => slot_one_status(false, frame, 0),
        3..=4 => slot_one_status(true, 2, 1),
        5..=9 => slot_one_status(false, frame, 2),
        10..=12 => slot_one_status(true, 9, 3),
        _ => slot_one_status(false, frame, 4),
    }
}

/// #1101: host 1 streams frames 0..=5, reporting the first drop (epoch 1) and
/// the follow (epoch 2), then reports frame 6 as still in a drop. At epoch 1
/// that is the first cycle's drop, which host 1's own stream already closed:
/// it must not lower the later era, whose live frames 7..=9 stay confirmed. At
/// epoch 3, the era's own cycle, it lowers the era.
#[test]
fn a_hosts_earlier_cycle_report_does_not_lower_a_later_era() {
    use crate::telemetry::CollectingObserver;

    let observer = Arc::new(CollectingObserver::new());
    let played = |late_epoch: u16| {
        let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
            .with_num_players(2)
            .unwrap()
            .with_violation_observer(observer.clone())
            .start_spectator_session_multi(&[test_addr(7491), test_addr(7492)], DummySocket)
            .unwrap();
        for frame in 0..=16 {
            feed_host_frame(
                &mut session,
                0,
                frame,
                [10 + frame as u8, 40 + frame as u8],
                two_drop_cycle_status(frame),
            );
        }
        for frame in 0..=5 {
            feed_host_frame(
                &mut session,
                1,
                frame,
                [10 + frame as u8, 40 + frame as u8],
                two_drop_cycle_status(frame),
            );
        }
        feed_host_frame(
            &mut session,
            1,
            6,
            [16, 46],
            slot_one_status(true, 6, late_epoch),
        );
        assert!(session.spectator_divergence.is_none());
        (7..=9)
            .map(|frame| session.inputs_at_frame(Frame::new(frame)).unwrap()[1])
            .collect::<Vec<_>>()
    };
    assert_eq!(
        played(1),
        [
            (47, InputStatus::Confirmed),
            (48, InputStatus::Confirmed),
            (49, InputStatus::Confirmed)
        ],
        "an earlier cycle's report leaves the later era's live frames"
    );
    assert_eq!(
        played(3),
        [(46, InputStatus::Disconnected); 3],
        "the era's own cycle lowers it"
    );
    assert!(
        observer
            .violations()
            .iter()
            .all(|violation| violation.kind != ViolationKind::InternalError),
        "recording a stale slot reports nothing: {:?}",
        observer.violations()
    );
}

/// #1101, canonical path: once host 0 is leaving, host 1 is canonical, and
/// its own earlier-cycle report at frame 11 must not lower the latch that
/// host 0's drop at frame 10 set.
#[test]
fn a_canonical_hosts_earlier_cycle_report_keeps_the_latch() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7491), test_addr(7492)], DummySocket)
        .unwrap();
    for frame in 0..=10 {
        feed_host_frame(
            &mut session,
            0,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            two_drop_cycle_status(frame),
        );
    }
    for frame in 0..=5 {
        feed_host_frame(
            &mut session,
            1,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            two_drop_cycle_status(frame),
        );
    }
    feed_host_frame(&mut session, 1, 11, [21, 51], slot_one_status(true, 6, 1));
    assert_eq!(session.last_recv_frame, Frame::new(10));
    session.disconnecting_hosts.push(0);
    session.try_commit_ready_frames();
    assert_eq!(
        session.last_recv_frame,
        Frame::new(11),
        "host 1 commits frame 11"
    );
    assert!(session.spectator_divergence.is_none());
    assert!(session.host_connect_status[1].disconnected);
    assert_eq!(session.host_connect_status[1].last_frame, Frame::new(9));
    for frame in 7..=9 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (40 + frame as u8, InputStatus::Confirmed),
            "frame {frame} stays live"
        );
    }
}

/// #1101, commit-time path: host 1's earlier-cycle report is staged at frame
/// 11 before host 0's drop at frame 10 commits. Folding it into the commit's
/// converged freeze would lower the second drop to 6.
#[test]
fn a_staged_earlier_cycle_report_is_not_folded_into_a_later_drop() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7491), test_addr(7492)], DummySocket)
        .unwrap();
    for frame in 0..=9 {
        feed_host_frame(
            &mut session,
            0,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            two_drop_cycle_status(frame),
        );
    }
    for frame in 0..=5 {
        feed_host_frame(
            &mut session,
            1,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            two_drop_cycle_status(frame),
        );
    }
    feed_host_frame(&mut session, 1, 11, [21, 51], slot_one_status(true, 6, 1));
    for frame in 10..=12 {
        feed_host_frame(
            &mut session,
            0,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            two_drop_cycle_status(frame),
        );
    }
    assert!(session.spectator_divergence.is_none());
    assert_eq!(session.host_connect_status[1].last_frame, Frame::new(9));
    for frame in 7..=9 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (40 + frame as u8, InputStatus::Confirmed),
            "frame {frame} stays live"
        );
    }
    for frame in 10..=12 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (49, InputStatus::Disconnected),
            "frame {frame} plays the drop at 9"
        );
    }
}

/// #1119: serial-number order on epochs, at its boundaries and across the
/// wrap.
#[test]
fn epoch_order_is_serial() {
    for (a, b, newer) in [
        (1, 0, true),
        (0, 1, false),
        (5, 5, false),
        (0, u16::MAX, true),
        (u16::MAX, 0, false),
        (0x7fff, 0, true),
        (0x8000, 0, false),
        (0, 0x8000, false),
        (0x8001, 0, false),
        (0, 0x8001, true),
    ] {
        assert_eq!(epoch_newer(a, b), newer, "{a} newer than {b}");
        assert_eq!(
            epoch_at_or_after(a, b),
            newer || a == b,
            "{a} at or after {b}"
        );
    }
}

/// #1119: an epoch exactly half the `u16` space from the witness or the
/// high-water is neither older nor newer, so the spectator fails closed: such
/// a report cannot reopen the slot, and it is stale.
#[test]
fn a_report_half_the_epoch_space_away_is_refused() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7491)], DummySocket)
        .unwrap();
    let report = |disconnected: bool, epoch: u16| {
        [
            ConnectionStatus::default(),
            ConnectionStatus {
                disconnected,
                last_frame: Frame::new(5),
                epoch,
            },
        ]
    };
    assert!(session
        .witness_host_status_reports(0, &report(true, 0))
        .is_some_and(|stale| !stale.contains(1)));
    session.host_connect_status[1] = report(true, 0)[1];
    for (incoming, provenance) in [
        (0, ReactivationProvenance::Witnessed),
        (1, ReactivationProvenance::Witnessed),
        (0x7fff, ReactivationProvenance::Witnessed),
        (0x8000, ReactivationProvenance::Unwitnessed),
        (0x8001, ReactivationProvenance::Unwitnessed),
    ] {
        assert_eq!(
            session.reactivation_provenance(0, 1, incoming),
            provenance,
            "incoming epoch {incoming}"
        );
    }
    assert!(
        session
            .witness_host_status_reports(0, &report(false, 0x8000))
            .is_some_and(|stale| stale.contains(1)),
        "a report half the space away is stale"
    );
    assert_eq!(session.host_status_epoch[0][1], Some(0));
}

/// #1119: a host's first report is never stale, whatever its epoch: with
/// nothing seen from that host, there is nothing to be older than.
#[test]
fn a_first_report_past_half_the_epoch_space_is_not_stale() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7491)], DummySocket)
        .unwrap();
    let status = ConnectionStatus {
        disconnected: false,
        last_frame: Frame::new(3),
        epoch: 40_000,
    };
    assert!(session
        .witness_host_status_reports(0, &[status, status])
        .is_some_and(|stale| !stale.contains(0) && !stale.contains(1)));
    assert_eq!(session.host_status_epoch[0], [Some(40_000); 2]);
}

/// #1119: adopting a drop at epoch 1 resets the committing host's witness at
/// epoch 65535: across the wrap, it is the newer cycle.
#[test]
fn adopting_a_drop_after_the_wrap_resets_the_witness() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7491)], DummySocket)
        .unwrap();
    session.host_drop_witness[0][1] = Some(DropWitness {
        freeze: Frame::new(9),
        epoch: u16::MAX,
    });
    session.witness_adopted_drop(0, 1, Frame::new(4), 1);
    assert_eq!(
        session.host_drop_witness[0][1],
        Some(DropWitness {
            freeze: Frame::new(4),
            epoch: 1
        })
    );
}

/// #1119: across the wrap, a host's drop at epoch 1 is a newer cycle than its
/// witnessed drop at epoch 65535, so it resets the witness; a later report
/// back at 65535 is stale, and so is a second one: a stale report never moves
/// the high-water back.
#[test]
fn the_drop_witness_and_high_water_order_epochs_across_the_wrap() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7491)], DummySocket)
        .unwrap();
    let drop_at = |freeze: i32, epoch: u16| {
        [
            ConnectionStatus::default(),
            ConnectionStatus {
                disconnected: true,
                last_frame: Frame::new(freeze),
                epoch,
            },
        ]
    };
    let stale_one = |stale: Option<StaleSlots>| stale.is_some_and(|stale| stale.contains(1));
    assert!(!stale_one(
        session.witness_host_status_reports(0, &drop_at(2, u16::MAX))
    ));
    assert!(!stale_one(
        session.witness_host_status_reports(0, &drop_at(9, 1))
    ));
    assert_eq!(
        session.host_drop_witness[0][1],
        Some(DropWitness {
            freeze: Frame::new(9),
            epoch: 1
        }),
        "the newer cycle resets the witness"
    );
    for _ in 0..2 {
        assert!(
            stale_one(session.witness_host_status_reports(0, &drop_at(4, u16::MAX))),
            "a report back at 65535 is stale"
        );
    }
    assert_eq!(session.host_status_epoch[0][1], Some(1));
}

/// Slot 1's status for a stream whose epochs cross the `u16` wrap: a drop at
/// frame 3 (freeze 2) in epoch 65535, a follow at frame 5 in epoch 0, and a
/// drop at frame 10 (freeze `second_freeze`) in epoch 1.
fn wrapping_epoch_status(frame: i32, second_freeze: i32) -> Vec<ConnectionStatus> {
    match frame {
        0..=2 => slot_one_status(false, frame, u16::MAX - 1),
        3..=4 => slot_one_status(true, 2, u16::MAX),
        5..=9 => slot_one_status(false, frame, 0),
        _ => slot_one_status(true, second_freeze, 1),
    }
}

/// #1119: a host's epochs wrap (`wrapping_add`), so the follow at epoch 0
/// after a drop at epoch 65535 is the newer report, and the spectator
/// follows it.
#[test]
fn a_follow_across_the_epoch_wrap_is_followed() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session(test_addr(7491), DummySocket)
        .unwrap();
    for frame in 0..=8 {
        feed_host_frame(
            &mut session,
            0,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            wrapping_epoch_status(frame, 9),
        );
    }
    assert_eq!(session.last_recv_frame, Frame::new(8));
    assert!(
        !session.host_connect_status[1].disconnected,
        "the follow is followed"
    );
    for frame in 5..=8 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1],
            (40 + frame as u8, InputStatus::Confirmed),
            "frame {frame}"
        );
    }
}

/// #1119: after the wrap, host 1's lower freeze of the drop at epoch 1 is
/// its newest report, not a stale one, and lowers the latch. End to end, this
/// needs the follow at epoch 0 first, so on main it fails there;
/// `the_drop_witness_and_high_water_order_epochs_across_the_wrap` pins the
/// staleness of the epoch-1 report on its own.
#[test]
fn a_lower_freeze_after_the_epoch_wrap_is_folded() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7491), test_addr(7492)], DummySocket)
        .unwrap();
    for frame in 0..=9 {
        for host in 0..2 {
            feed_host_frame(
                &mut session,
                host,
                frame,
                [10 + frame as u8, 40 + frame as u8],
                wrapping_epoch_status(frame, 9),
            );
        }
    }
    feed_host_frame(&mut session, 1, 10, [20, 49], wrapping_epoch_status(10, 7));
    for frame in 10..=12 {
        feed_host_frame(
            &mut session,
            0,
            frame,
            [10 + frame as u8, 49],
            wrapping_epoch_status(frame, 9),
        );
    }
    assert!(session.spectator_divergence.is_none());
    assert!(session.host_connect_status[1].disconnected);
    assert_eq!(
        session.host_connect_status[1].last_frame,
        Frame::new(7),
        "host 1's lower freeze is folded"
    );
}

/// #1119: a host's first report can carry any epoch, for example one a
/// hot-joined host carried from its snapshot. With nothing seen from that
/// host yet, it is never stale, even above half the `u16` range. The end-to-end
/// companion of `a_first_report_past_half_the_epoch_space_is_not_stale`.
#[test]
fn a_hosts_first_report_is_never_stale() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session_multi(&[test_addr(7491), test_addr(7492)], DummySocket)
        .unwrap();
    let status = |frame: i32, freeze: i32| match frame {
        0..=9 => slot_one_status(false, frame, 40_000),
        _ => slot_one_status(true, freeze, 40_001),
    };
    for frame in 0..=9 {
        feed_host_frame(
            &mut session,
            0,
            frame,
            [10 + frame as u8, 40 + frame as u8],
            status(frame, 9),
        );
    }
    // Host 1's stream starts at frame 10 with a lower freeze.
    feed_host_frame(&mut session, 1, 10, [20, 49], status(10, 7));
    for frame in 10..=12 {
        feed_host_frame(
            &mut session,
            0,
            frame,
            [10 + frame as u8, 49],
            status(frame, 9),
        );
    }
    assert!(session.spectator_divergence.is_none());
    assert_eq!(session.host_connect_status[1].last_frame, Frame::new(7));
}

/// #1098 mutation gaps: a drop latched before the slot's first input
/// (freeze `Frame::NULL`) relabels from frame 0.
#[test]
fn a_drop_frozen_before_any_input_relabels_frame_zero() {
    let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
        .with_num_players(2)
        .unwrap()
        .start_spectator_session(test_addr(7487), DummySocket)
        .unwrap();
    for frame in 0..=2 {
        feed_host_zero_frame(
            &mut session,
            frame,
            [10 + frame as u8, 0],
            slot_one_status(false, frame, 0),
        );
    }
    // A freeze of `Frame::NULL` (no input ever received) after a connected
    // report is not a sequence a host sends; it is the least freeze there is,
    // which makes the relabel start at the ring floor, frame 0.
    feed_host_zero_frame(&mut session, 3, [13, 0], slot_one_status(true, -1, 1));
    for frame in 0..=3 {
        assert_eq!(
            session.inputs_at_frame(Frame::new(frame)).unwrap()[1].1,
            InputStatus::Disconnected,
            "frame {frame}"
        );
    }
}

/// #1100 review: a late report that lowers a closed era's freeze below a
/// later drop's own freeze hands the frames it unfroze above that drop's
/// freeze to the drop, whichever of the two arrives first.
#[test]
fn a_lowered_era_hands_frames_above_a_later_drop_to_it_in_either_order() {
    let labels = |report_first: bool, later_freeze: i32| {
        let mut session: SpectatorSession<TestConfig> = deterministic_spectator_builder()
            .with_num_players(2)
            .unwrap()
            .start_spectator_session_multi(&[test_addr(7491), test_addr(7492)], DummySocket)
            .unwrap();
        for frame in 0..=11 {
            let status = match frame {
                0..=5 => slot_one_status(false, frame, 0),
                6..=9 => slot_one_status(true, 5, 1),
                _ => slot_one_status(false, 9, 2),
            };
            feed_host_zero_frame(
                &mut session,
                frame,
                [10 + frame as u8, 40 + frame as u8],
                status,
            );
        }
        let late_report = |session: &mut SpectatorSession<TestConfig>| {
            for (player, value) in [(0, 13), (1, 43)] {
                // test:
                session.handle_host_input(
                    1,
                    PlayerInput::new(Frame::new(3), value),
                    PlayerHandle::new(player),
                    slot_one_status(true, 3, 1),
                    test_addr(7492),
                );
            }
        };
        if report_first {
            late_report(&mut session);
        }
        feed_host_zero_frame(
            &mut session,
            12,
            [22, 52],
            slot_one_status(true, later_freeze, 3),
        );
        if !report_first {
            late_report(&mut session);
        }
        assert!(session.spectator_divergence.is_none());
        (0..=12)
            .map(|frame| session.inputs_at_frame(Frame::new(frame)).unwrap()[1])
            .collect::<Vec<_>>()
    };
    // The later drop froze below the era's new freeze 3: frames 4 and 5,
    // live before the report, play its frozen input.
    let drop_first = labels(false, 2);
    assert_eq!(
        labels(true, 2),
        drop_first,
        "arrival order changed the labels"
    );
    for frame in [4, 5] {
        assert_eq!(
            drop_first[frame],
            (42, InputStatus::Disconnected),
            "frame {frame} belongs to the later drop"
        );
    }
    // It froze at 4, above the era's new freeze: frame 4 stays the era's.
    let drop_first = labels(false, 4);
    assert_eq!(
        labels(true, 4),
        drop_first,
        "arrival order changed the labels"
    );
    assert_eq!(drop_first[4], (43, InputStatus::Disconnected), "frame 4");
    assert_eq!(drop_first[5].1, InputStatus::Disconnected, "frame 5");
}

// Methods that only tests call. They live here because the package leaves this file out (#1269).

impl<T: Config> SpectatorSession<T> {
    fn remove_disconnected_hosts(&mut self, mut disconnected_hosts: Vec<usize>) {
        self.remove_disconnected_hosts_from(&mut disconnected_hosts);
    }

    /// Trims a queue that a test overfilled, with the eviction order of [`Self::enqueue_event`].
    fn trim_event_queue(&mut self) {
        while self.event_queue.len() > self.max_event_queue_size {
            if let Some(dropped) = remove_event_for_overflow(&mut self.event_queue) {
                self.record_event_discard(dropped);
            } else {
                break;
            }
        }
        self.metrics.observe_event_queue_len(self.event_queue.len());
    }
}
