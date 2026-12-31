//! Unit tests for the network protocol.
//!
//! Moved out of `network/protocol/mod.rs` as a behavior-preserving module
//! split (#593). The module path is unchanged.

use super::*;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Mutex;

// Test configuration
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Debug)]
struct TestInput {
    inp: u32,
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "hot-join", derive(Serialize, Deserialize))]
struct TestState;

struct TestConfig;

impl Config for TestConfig {
    type Input = TestInput;
    type State = TestState;
    type Address = SocketAddr;
}

struct BoolConfig;

impl Config for BoolConfig {
    type Input = bool;
    type State = TestState;
    type Address = SocketAddr;
}

#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Debug)]
struct UnitInput;

struct UnitInputConfig;

impl Config for UnitInputConfig {
    type Input = UnitInput;
    type State = TestState;
    type Address = SocketAddr;
}

#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Debug)]
enum VariableInput {
    #[default]
    Idle,
    Active(u32),
}

struct VariableInputConfig;

impl Config for VariableInputConfig {
    type Input = VariableInput;
    type State = TestState;
    type Address = SocketAddr;
}

#[derive(Copy, Clone, PartialEq, Eq, Serialize, Deserialize, Debug)]
enum BalancedVariableInput {
    Short,
    Medium(u32),
    Long(u64),
}

impl Default for BalancedVariableInput {
    fn default() -> Self {
        Self::Medium(0)
    }
}

struct BalancedVariableInputConfig;

impl Config for BalancedVariableInputConfig {
    type Input = BalancedVariableInput;
    type State = TestState;
    type Address = SocketAddr;
}

/// Input whose serializer fails only when explicitly armed, so endpoint
/// construction and default-input size validation still succeed.
#[derive(Copy, Clone, PartialEq, Eq, Default, Debug)]
struct FailingInput {
    fail: bool,
}

impl Serialize for FailingInput {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        if self.fail {
            return Err(serde::ser::Error::custom(
                "intentional input serialization failure",
            ));
        }
        serializer.serialize_bool(self.fail)
    }
}

impl<'de> Deserialize<'de> for FailingInput {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        bool::deserialize(deserializer).map(|fail| Self { fail })
    }
}

struct FailingInputConfig;

impl Config for FailingInputConfig {
    type Input = FailingInput;
    type State = TestState;
    type Address = SocketAddr;
}

fn test_addr() -> SocketAddr {
    "127.0.0.1:7000".parse().unwrap()
}

/// Default number of sync packets for test purposes
const TEST_NUM_SYNC_PACKETS: u32 = 5;

fn create_protocol(
    handles: Vec<PlayerHandle>,
    num_players: usize,
    local_players: usize,
    max_prediction: usize,
) -> UdpProtocol<TestConfig> {
    create_protocol_with_config(
        handles,
        num_players,
        local_players,
        max_prediction,
        SyncConfig::default(),
        ProtocolConfig::default(),
    )
}

fn create_protocol_with_config(
    handles: Vec<PlayerHandle>,
    num_players: usize,
    local_players: usize,
    max_prediction: usize,
    sync_config: SyncConfig,
    protocol_config: ProtocolConfig,
) -> UdpProtocol<TestConfig> {
    UdpProtocol::new(
        handles,
        test_addr(),
        num_players,
        local_players,
        PredictionWindow::new(max_prediction),
        crate::input_queue::INPUT_QUEUE_LENGTH,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::Off,
        sync_config,
        protocol_config,
        TimeSyncConfig::default(),
    )
    .expect("Failed to create test protocol")
}

fn mutable_clock_config() -> (ProtocolConfig, Arc<Mutex<Instant>>) {
    let current = Arc::new(Mutex::new(Instant::now()));
    let clock_handle = Arc::clone(&current);
    let config = ProtocolConfig {
        clock: Some(Arc::new(move || *clock_handle.lock().unwrap())),
        ..ProtocolConfig::default()
    };
    (config, current)
}

fn advance_test_clock(clock: &Arc<Mutex<Instant>>, duration: Duration) -> Instant {
    let mut current = clock.lock().unwrap();
    *current += duration;
    *current
}

#[test]
fn regressing_injected_clock_saturates_elapsed_time_without_panicking() {
    let (config, clock) = mutable_clock_config();
    let mut protocol = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.state = ProtocolState::Running;
    let earlier = protocol
        .stats_start_time
        .checked_sub(Duration::from_secs(1))
        .expect("test clock has one second of backwards range");
    *clock.lock().unwrap() = earlier;

    assert_eq!(
        protocol.network_stats(),
        Err(FortressError::NotSynchronized)
    );
    let events = protocol
        .poll(&[ConnectionStatus::default(); 2])
        .collect::<Vec<_>>();
    assert!(events.is_empty(), "events is expected to be empty");
}

#[test]
fn maximum_timing_intervals_do_not_overflow_deadline_arithmetic() {
    let (mut config, _clock) = mutable_clock_config();
    config.quality_report_interval = Duration::MAX;
    config.shutdown_delay = Duration::MAX;
    let sync_config = SyncConfig {
        sync_retry_interval: Duration::MAX,
        sync_timeout: Some(Duration::MAX),
        running_retry_interval: Duration::MAX,
        keepalive_interval: Duration::MAX,
        ..SyncConfig::default()
    };
    let mut protocol =
        create_protocol_with_config(vec![PlayerHandle::new(0)], 2, 1, 8, sync_config, config);
    protocol.state = ProtocolState::Running;

    let events = protocol
        .poll(&[ConnectionStatus::default(); 2])
        .collect::<Vec<_>>();
    assert!(events.is_empty(), "events is expected to be empty");
    protocol.disconnect();
    assert_eq!(protocol.state, ProtocolState::Disconnected);
}

fn complete_test_sync(protocol: &mut UdpProtocol<TestConfig>) {
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let reply = matching_sync_reply(protocol, random);
        protocol.on_sync_reply(MessageHeader::new(999), reply);
    }
}

fn matching_sync_request<T: Config>(protocol: &UdpProtocol<T>, random_request: u32) -> SyncRequest {
    protocol.local_handshake.request(random_request)
}

fn matching_sync_reply<T: Config>(protocol: &UdpProtocol<T>, random_reply: u32) -> SyncReply {
    protocol.local_handshake.reply(random_reply, 0)
}

fn queued_input_body(protocol: &UdpProtocol<TestConfig>) -> &Input {
    match &protocol
        .send_queue
        .front()
        .expect("input message should be queued")
        .body
    {
        MessageBody::Input(body) => body,
        other => panic!("expected input message, got {other:?}"),
    }
}

// ==========================================
// State Machine Tests
// ==========================================

#[test]
fn new_protocol_starts_in_initializing_state() {
    let protocol: UdpProtocol<TestConfig> = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    assert!(!protocol.is_synchronized());
    assert!(!protocol.is_running());
}

#[test]
fn synchronize_transitions_to_synchronizing_state() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    protocol.synchronize().unwrap();

    // Still not synchronized until sync completes
    assert!(!protocol.is_synchronized());
    assert!(!protocol.is_running());
    // But it should have queued a sync request
    assert!(
        !protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be non-empty"
    );
}

#[test]
#[allow(clippy::wildcard_enum_match_arm)]
fn sync_request_queues_sync_reply() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Clear the initial sync request
    protocol.send_queue.clear();

    // Simulate receiving a sync request
    let sync_req = matching_sync_request(&protocol, 12345);
    protocol.on_sync_request(sync_req);

    // Should have queued a reply
    assert_eq!(protocol.send_queue.len(), 1);
    let msg = protocol.send_queue.front().unwrap();
    match &msg.body {
        MessageBody::SyncReply(reply) => {
            assert_eq!(reply.random_reply, 12345);
        },
        _ => panic!("Expected SyncReply message"),
    }
}

#[test]
fn complete_sync_transitions_to_running() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete all sync roundtrips
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        // Get the random request from our sync request
        let random = *protocol.sync_random_requests.iter().next().unwrap();

        let header = MessageHeader::new(999);
        let reply = matching_sync_reply(&protocol, random);
        protocol.on_sync_reply(header, reply);
    }

    assert!(protocol.is_synchronized());
    assert!(protocol.is_running());
}

#[test]
fn sync_reply_with_wrong_random_is_ignored() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    let initial_remaining = protocol.sync_remaining_roundtrips;

    // Send a reply with the wrong random value
    let header = MessageHeader::new(999);
    let reply = matching_sync_reply(&protocol, 99_999_999);
    protocol.on_sync_reply(header, reply);

    // Should still have same number of remaining roundtrips
    assert_eq!(protocol.sync_remaining_roundtrips, initial_remaining);
}

#[test]
fn sync_reply_when_not_synchronizing_is_ignored() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    // Protocol is in Initializing state, not Synchronizing
    let header = MessageHeader::new(999);
    let reply = matching_sync_reply(&protocol, 123);
    protocol.on_sync_reply(header, reply);

    // Should still be in initializing
    assert!(!protocol.is_synchronized());
}

#[cfg(feature = "trace-validation")]
#[test]
fn handshake_trace_records_exact_handler_and_duplicate_order() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.activate_handshake_trace(16).unwrap();
    protocol.synchronize().unwrap();
    let first_request = *protocol.sync_random_requests.first().unwrap();

    protocol.on_sync_request(matching_sync_request(&protocol, 77));
    protocol.on_sync_reply(
        MessageHeader::new(999),
        matching_sync_reply(&protocol, first_request),
    );
    protocol.on_sync_reply(
        MessageHeader::new(999),
        matching_sync_reply(&protocol, first_request),
    );

    let trace = protocol.handshake_trace().unwrap().unwrap();
    assert_eq!(trace.len(), 7);
    assert_eq!(trace[0].action, HandshakeTraceAction::Activated);
    assert_eq!(trace[1].action, HandshakeTraceAction::BeginSynchronization);
    assert_eq!(
        trace[2].action,
        HandshakeTraceAction::SendRequest {
            request_id: first_request,
            disposition: HandshakeRequestIdDisposition::Fresh,
        }
    );
    assert_eq!(
        trace[3].action,
        HandshakeTraceAction::HandleRequest {
            request_id: 77,
            disposition: HandshakeRequestDisposition::Observed,
        }
    );
    assert_eq!(trace[3].remote_config, Some(trace[3].local_config));
    assert_eq!(
        trace[4].action,
        HandshakeTraceAction::HandleReply {
            request_id: first_request,
            disposition: HandshakeReplyDisposition::Accepted,
        }
    );
    assert!(matches!(
        trace[5].action,
        HandshakeTraceAction::SendRequest { .. }
    ));
    assert_eq!(
        trace[6].action,
        HandshakeTraceAction::HandleReply {
            request_id: first_request,
            disposition: HandshakeReplyDisposition::Duplicate,
        }
    );
    assert_eq!(trace[4].sync_remaining_roundtrips, 4);
    assert_eq!(trace[6].sync_remaining_roundtrips, 4);
}

#[cfg(feature = "trace-validation")]
#[test]
fn handshake_trace_records_incompatible_request_with_full_config() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.activate_handshake_trace(8).unwrap();
    protocol.synchronize().unwrap();
    let mut request = matching_sync_request(&protocol, 41);
    request.config.num_players = 3;
    let expected_local: HandshakeTraceConfig = protocol.local_handshake.into();
    let expected_remote: HandshakeTraceConfig = HandshakeConfig::from_request(request).into();

    protocol.on_sync_request(request);

    let trace = protocol.handshake_trace().unwrap().unwrap();
    let event = trace.last().unwrap();
    assert_eq!(
        event.action,
        HandshakeTraceAction::HandleRequest {
            request_id: 41,
            disposition: HandshakeRequestDisposition::Incompatible,
        }
    );
    assert_eq!(event.local_config, expected_local);
    assert_eq!(event.remote_config, Some(expected_remote));
    assert_eq!(
        event.incompatibility,
        Some(IncompatibleSessionReason::NumPlayers { ours: 2, theirs: 3 })
    );

    request.random_request = 42;
    for later in [request, matching_sync_request(&protocol, 42)] {
        protocol.on_sync_request(later);
        let trace = protocol.handshake_trace().unwrap().unwrap();
        assert_eq!(
            trace.last().unwrap().action,
            HandshakeTraceAction::HandleRequest {
                request_id: 42,
                disposition: HandshakeRequestDisposition::AlreadyIncompatible,
            }
        );
    }
}

#[cfg(feature = "trace-validation")]
#[test]
fn handshake_trace_marks_request_id_collision_as_ambiguous() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.activate_handshake_trace(16).unwrap();
    protocol.synchronize().unwrap();
    protocol.sync_random_requests.clear();

    protocol.protocol_rng = Some(Pcg32::seed_from_u64(404));
    protocol.send_sync_request();
    let request_id = *protocol.sync_random_requests.first().unwrap();
    protocol.protocol_rng = Some(Pcg32::seed_from_u64(404));
    protocol.send_sync_request();

    let trace = protocol.handshake_trace().unwrap().unwrap();
    assert_eq!(
        trace.last().unwrap().action,
        HandshakeTraceAction::SendRequest {
            request_id,
            disposition: HandshakeRequestIdDisposition::Collision,
        }
    );

    let reply = matching_sync_reply(&protocol, request_id);
    protocol.on_sync_reply(MessageHeader::new(999), reply);
    protocol.on_sync_reply(MessageHeader::new(999), reply);
    let trace = protocol.handshake_trace().unwrap().unwrap();
    assert_eq!(
        trace.last().unwrap().action,
        HandshakeTraceAction::HandleReply {
            request_id,
            disposition: HandshakeReplyDisposition::AmbiguousRequestIdCollision,
        }
    );
}

#[cfg(feature = "trace-validation")]
#[test]
fn handshake_trace_ignores_packets_rejected_before_handler_dispatch() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.activate_handshake_trace(8).unwrap();
    protocol.synchronize().unwrap();
    let request_id = *protocol.sync_random_requests.first().unwrap();
    protocol.remote_conn_id = 77;
    let recorded_before = protocol.handshake_trace().unwrap().unwrap().len();

    protocol.handle_message(&Message {
        header: MessageHeader::new(88),
        body: MessageBody::SyncReply(matching_sync_reply(&protocol, request_id)),
    });

    assert_eq!(
        protocol.handshake_trace().unwrap().unwrap().len(),
        recorded_before
    );
    assert!(protocol.sync_random_requests.contains(&request_id));
}

#[cfg(all(feature = "trace-validation", feature = "hot-join"))]
#[test]
fn handshake_trace_survives_hot_join_rearm_and_captures_first_send() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.activate_handshake_trace(8).unwrap();
    protocol.synchronize().unwrap();

    protocol.rearm_for_rejoin().unwrap();

    let trace = protocol.handshake_trace().unwrap().unwrap();
    assert_eq!(trace.len(), 5);
    assert_eq!(trace[3].action, HandshakeTraceAction::BeginSynchronization);
    assert!(matches!(
        trace[4].action,
        HandshakeTraceAction::SendRequest {
            disposition: HandshakeRequestIdDisposition::Fresh,
            ..
        }
    ));
}

#[cfg(feature = "trace-validation")]
#[test]
fn handshake_trace_records_timeout_before_same_poll_retry() {
    let (protocol_config, clock) = mutable_clock_config();
    let sync_config = SyncConfig {
        sync_timeout: Some(Duration::from_secs(1)),
        sync_retry_interval: Duration::from_millis(100),
        ..SyncConfig::default()
    };
    let mut protocol = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        sync_config,
        protocol_config,
    );
    protocol.activate_handshake_trace(8).unwrap();
    protocol.synchronize().unwrap();
    advance_test_clock(&clock, Duration::from_secs(2));

    let events = protocol.poll(&[]);
    drop(events);

    let trace = protocol.handshake_trace().unwrap().unwrap();
    assert_eq!(trace.len(), 5);
    assert_eq!(
        trace[3].action,
        HandshakeTraceAction::ReportTimeout { elapsed_ms: 2_000 }
    );
    assert!(trace[3].timeout_event_sent);
    assert!(matches!(
        trace[4].action,
        HandshakeTraceAction::SendRequest { .. }
    ));
}

#[cfg(feature = "trace-validation")]
#[test]
fn handshake_trace_overflow_is_terminal_and_explicit() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.activate_handshake_trace(2).unwrap();

    protocol.synchronize().unwrap();
    let request = *protocol.sync_random_requests.first().unwrap();
    protocol.on_sync_reply(
        MessageHeader::new(999),
        matching_sync_reply(&protocol, request),
    );

    let overflow = protocol.handshake_trace().unwrap().unwrap_err();
    assert_eq!(
        overflow,
        HandshakeTraceOverflow {
            capacity: 2,
            recorded: 2,
        }
    );
}

#[cfg(feature = "trace-validation")]
#[test]
fn handshake_trace_activation_rejects_invalid_capacity_and_late_start() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    assert!(matches!(
        protocol.activate_handshake_trace(0),
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "handshake_trace_capacity",
                min: 1,
                actual: 0,
                ..
            }
        })
    ));
    assert!(matches!(
        protocol.activate_handshake_trace(usize::MAX),
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::AllocationFailed {
                context: "protocol.handshake_trace",
                ..
            }
        })
    ));

    protocol.synchronize().unwrap();
    assert!(matches!(
        protocol.activate_handshake_trace(8),
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::WrongProtocolState {
                current_state: "Synchronizing",
                expected_state: "Initializing",
            }
        })
    ));
}

#[test]
fn config_digest_uses_exact_canonical_bytes() {
    let config = SessionConfigBlock {
        num_players: 2,
        input_bytes_per_player: 4,
        fps: 60,
        max_prediction: 8,
        desync_interval: 60,
        queue_length: 128,
        pending_output_limit: 128,
    };

    assert_eq!(config_digest(config, 1), 0x9A26_57CD_E9F2_AEE8);
    assert_ne!(config_digest(config, 0), config_digest(config, 1));
    // #912: the queue length is part of the canonical configuration.
    let shorter = SessionConfigBlock {
        queue_length: 32,
        ..config
    };
    assert_ne!(config_digest(config, 1), config_digest(shorter, 1));
    // #1044: so is the pending-output limit.
    let smaller_limit = SessionConfigBlock {
        pending_output_limit: 16,
        ..config
    };
    assert_ne!(config_digest(config, 1), config_digest(smaller_limit, 1));
}

fn player_handles(slots: &[usize]) -> Vec<PlayerHandle> {
    slots.iter().copied().map(PlayerHandle::new).collect()
}

/// #1195: the claim is part of protocol v6, so its bytes must never change.
#[test]
fn slot_claim_uses_exact_canonical_bytes() {
    let claim = slot_claim(&player_handles(&[1, 2]), &player_handles(&[0]));
    // FNV-1a of "FRv6-slt" and the `u64` values 2, 1, 2, 1, 0 in little-endian order.
    let mut expected = 0xCBF2_9CE4_8422_2325_u64;
    let mut hash = |bytes: &[u8]| {
        for byte in bytes {
            expected = (expected ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01B3);
        }
    };
    hash(b"FRv6-slt");
    for value in [2_u64, 1, 2, 1, 0] {
        hash(&value.to_le_bytes());
    }
    assert_eq!(
        claim,
        SlotClaim {
            count: 2,
            digest: expected
        }
    );
}

/// #1195: no two ways to split up to 8 slots over a link give the same claim. That covers each
/// mismatch: a slot too many, too few, another slot, and the two lists swapped.
#[test]
fn slot_claims_differ_for_every_split_of_eight_slots() {
    let slot_count = if cfg!(miri) { 4 } else { 8 }; // 8 slots take 2 to 6 minutes on Windows Miri
    let slots = |mask: u32| {
        player_handles(
            &(0..slot_count)
                .filter(|slot| mask & (1 << slot) != 0)
                .collect::<Vec<usize>>(),
        )
    };
    let mut claims = BTreeSet::new();
    let mut splits = 0;
    for sender in 0..1_u32 << slot_count {
        for receiver in (0..1_u32 << slot_count).filter(|receiver| receiver & sender == 0) {
            let claim = slot_claim(&slots(sender), &slots(receiver));
            assert_eq!(u32::from(claim.count), sender.count_ones());
            assert_ne!(claim, SlotClaim::default(), "zero is for spectator links");
            claims.insert(claim.digest);
            splits += 1;
        }
    }
    assert_eq!(claims.len(), splits);
}

/// Lets two endpoints exchange one `SyncRequest` each way, and returns what each reports.
fn exchange_slot_claims(
    a: (&[usize], &[usize]),
    b: (&[usize], &[usize]),
) -> [Option<IncompatibleSessionReason>; 2] {
    // `(the slots this side plays, the slots it registered for the other)`.
    let endpoint = |(local, remote): (&[usize], &[usize])| {
        let mut protocol = create_protocol(player_handles(remote), 4, local.len(), 8);
        protocol.compare_slots(&player_handles(local));
        protocol.synchronize().unwrap();
        protocol
    };
    let (mut a, mut b) = (endpoint(a), endpoint(b));
    let (to_a, to_b) = (matching_sync_request(&b, 1), matching_sync_request(&a, 1));
    a.on_sync_request(to_a);
    b.on_sync_request(to_b);
    [a.handshake_failed, b.handshake_failed]
}

/// #1195: both ends of a link refuse it, even when only one of them holds the wrong view.
#[test]
fn both_ends_refuse_a_link_when_either_holds_the_wrong_slots() {
    let reason = |ours, theirs| Some(IncompatibleSessionReason::PlayerSlots { ours, theirs });
    for (name, a, b, expected) in [
        (
            "peers that agree",
            (&[0_usize][..], &[1_usize, 2][..]),
            (&[1_usize, 2][..], &[0_usize][..]),
            [None, None],
        ),
        (
            "A expects a slot that B does not play",
            (&[0], &[1, 2]),
            (&[1], &[0]),
            [reason(2, 1), reason(1, 1)],
        ),
        (
            "A misses a slot that B plays",
            (&[0], &[1]),
            (&[1, 2], &[0]),
            [reason(1, 2), reason(1, 1)],
        ),
        (
            "A expects B at another slot, as when it swaps B and C",
            (&[0], &[2]),
            (&[1], &[0]),
            [reason(1, 1), reason(1, 1)],
        ),
        (
            "both play slot 0 and expect the other at slot 1",
            (&[0], &[1]),
            (&[0], &[1]),
            [reason(1, 1), reason(1, 1)],
        ),
    ] {
        assert_eq!(exchange_slot_claims(a, b), expected, "{name}");
    }
}

/// #1195: a player endpoint that never stated its slots is refused, so a missing
/// `compare_slots` call cannot hide a mismatch.
#[test]
fn a_peer_that_states_no_slots_is_refused() {
    let mut protocol = create_protocol(player_handles(&[1]), 2, 1, 8);
    protocol.compare_slots(&player_handles(&[0]));
    protocol.synchronize().unwrap();
    let silent = create_protocol(player_handles(&[0]), 2, 1, 8);
    protocol.on_sync_request(matching_sync_request(&silent, 1));
    assert_eq!(
        protocol.handshake_failed,
        Some(IncompatibleSessionReason::PlayerSlots { ours: 1, theirs: 0 })
    );
}

/// Pins each field of the trace projection to a distinct source value. The
/// recorder tests compare against `.into()` of the same config, so they cannot
/// see a projection that drops or swaps a field.
#[cfg(feature = "trace-validation")]
#[test]
fn handshake_trace_config_copies_every_field() {
    let handshake = HandshakeConfig {
        min_compat_version: 3,
        features: 0x0000_0105,
        config: SessionConfigBlock {
            num_players: 7,
            input_bytes_per_player: 11,
            fps: 13,
            max_prediction: 17,
            desync_interval: 19,
            queue_length: 23,
            pending_output_limit: 29,
        },
        config_digest: 0x0102_0304_0506_0708,
        slots: SlotClaim {
            count: 31,
            digest: 0x1112_1314_1516_1718,
        },
    };

    assert_eq!(
        HandshakeTraceConfig::from(handshake),
        HandshakeTraceConfig {
            min_compat_version: 3,
            features: 0x0000_0105,
            num_players: 7,
            input_bytes_per_player: 11,
            fps: 13,
            max_prediction: 17,
            desync_interval: 19,
            queue_length: 23,
            pending_output_limit: 29,
            config_digest: 0x0102_0304_0506_0708,
            slot_count: 31,
            slot_digest: 0x1112_1314_1516_1718,
        }
    );
}

fn handshake_test_config() -> SessionConfigBlock {
    SessionConfigBlock {
        num_players: 2,
        input_bytes_per_player: 4,
        fps: 60,
        max_prediction: 8,
        desync_interval: 60,
        queue_length: 128,
        pending_output_limit: 128,
    }
}

#[test]
fn handshake_floor_is_the_current_protocol_version() {
    let handshake = HandshakeConfig::new(handshake_test_config());

    assert_eq!(
        handshake.min_compat_version,
        crate::PROTOCOL_VERSION,
        "the handshake compatibility floor must match the exact wire version"
    );
}

fn round_trip_handshake_body(body: MessageBody) -> MessageBody {
    let message = Message {
        header: MessageHeader::new(0xABCD),
        body,
    };
    let encoded = codec::encode(&message).expect("encode handshake message");
    let (decoded, consumed) = codec::decode_message(&encoded).expect("decode handshake message");
    assert_eq!(consumed, encoded.len(), "decode must consume every byte");
    decoded.body
}

#[test]
fn every_local_handshake_surface_pins_the_compatibility_floor() {
    let handshake = HandshakeConfig::new(handshake_test_config());
    let request = handshake.request(0xA1B2_C3D4);
    let reply = handshake.reply(0x0F1E_2D3C, 0);

    assert_eq!(
        request.min_compat_version,
        crate::PROTOCOL_VERSION,
        "SyncRequest must carry the exact wire version"
    );
    assert_eq!(
        reply.min_compat_version,
        crate::PROTOCOL_VERSION,
        "SyncReply must carry the exact wire version"
    );

    // Decode preservation must hold for any advertised floor, not only the
    // active one: a clamp here would silently accept an incompatible peer.
    let foreign_floor = crate::PROTOCOL_VERSION.saturating_add(1);
    let foreign_request = SyncRequest {
        min_compat_version: foreign_floor,
        ..request
    };
    assert_eq!(
        HandshakeConfig::from_request(foreign_request).min_compat_version,
        foreign_floor,
        "decoding a SyncRequest must preserve the advertised floor"
    );
    let foreign_reply = SyncReply {
        min_compat_version: foreign_floor,
        ..reply
    };
    assert_eq!(
        HandshakeConfig::from_reply(foreign_reply).min_compat_version,
        foreign_floor,
        "decoding a SyncReply must preserve the advertised floor"
    );

    for body in [
        MessageBody::SyncRequest(request),
        MessageBody::SyncReply(reply),
    ] {
        let decoded_floor = match round_trip_handshake_body(body) {
            MessageBody::SyncRequest(request) => request.min_compat_version,
            MessageBody::SyncReply(reply) => reply.min_compat_version,
            other => panic!("expected a handshake message, got {other:?}"),
        };
        assert_eq!(
            decoded_floor,
            crate::PROTOCOL_VERSION,
            "the wire round trip must preserve the exact floor"
        );
    }
}

#[test]
fn live_protocol_queues_handshake_messages_with_the_exact_floor() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    let queued_request = match &protocol
        .send_queue
        .front()
        .expect("synchronize must queue a sync request")
        .body
    {
        MessageBody::SyncRequest(request) => request,
        other => panic!("expected a sync request, got {other:?}"),
    };
    assert_eq!(
        queued_request.min_compat_version,
        crate::PROTOCOL_VERSION,
        "the queued SyncRequest must carry the exact floor"
    );

    protocol.send_queue.clear();
    protocol.on_sync_request(matching_sync_request(&protocol, 77));
    let queued_reply = match &protocol
        .send_queue
        .front()
        .expect("a sync request must queue a sync reply")
        .body
    {
        MessageBody::SyncReply(reply) => reply,
        other => panic!("expected a sync reply, got {other:?}"),
    };
    assert_eq!(
        queued_reply.min_compat_version,
        crate::PROTOCOL_VERSION,
        "the queued SyncReply must carry the exact floor"
    );
}

#[test]
fn sync_request_with_a_different_floor_fails_as_protocol_version() {
    for theirs_floor in [
        crate::PROTOCOL_VERSION.saturating_sub(1),
        crate::PROTOCOL_VERSION.saturating_add(1),
    ] {
        let mut protocol: UdpProtocol<TestConfig> =
            create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
        protocol.synchronize().unwrap();
        protocol.send_queue.clear();

        let mut request = matching_sync_request(&protocol, 7);
        request.min_compat_version = theirs_floor;
        let decoded = match round_trip_handshake_body(MessageBody::SyncRequest(request)) {
            MessageBody::SyncRequest(request) => request,
            other => panic!("expected a sync request, got {other:?}"),
        };
        protocol.on_sync_request(decoded);

        assert_eq!(
            protocol.handshake_failed,
            Some(IncompatibleSessionReason::ProtocolVersion {
                ours: crate::PROTOCOL_VERSION,
                theirs: theirs_floor,
            }),
            "a received floor must be compared exactly, never coerced"
        );
    }
}

#[test]
fn sync_reply_with_a_different_floor_fails_as_protocol_version() {
    for theirs_floor in [
        crate::PROTOCOL_VERSION.saturating_sub(1),
        crate::PROTOCOL_VERSION.saturating_add(1),
    ] {
        let mut protocol: UdpProtocol<TestConfig> =
            create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
        protocol.synchronize().unwrap();
        let request_id = *protocol.sync_random_requests.iter().next().unwrap();
        let mut reply = matching_sync_reply(&protocol, request_id);
        reply.min_compat_version = theirs_floor;
        let decoded = match round_trip_handshake_body(MessageBody::SyncReply(reply)) {
            MessageBody::SyncReply(reply) => reply,
            other => panic!("expected a sync reply, got {other:?}"),
        };
        protocol.on_sync_reply(MessageHeader::new(999), decoded);

        assert_eq!(
            protocol.handshake_failed,
            Some(IncompatibleSessionReason::ProtocolVersion {
                ours: crate::PROTOCOL_VERSION,
                theirs: theirs_floor,
            }),
            "a received floor must be compared exactly, never coerced"
        );
        assert!(!protocol.is_synchronized());
    }
}

#[test]
fn handshake_mismatch_reports_each_field_in_locked_precedence_order() {
    let ours = HandshakeConfig::new(SessionConfigBlock {
        num_players: 2,
        input_bytes_per_player: 4,
        fps: 60,
        max_prediction: 8,
        desync_interval: 60,
        queue_length: 128,
        pending_output_limit: 128,
    });

    let mut theirs = ours;
    theirs.min_compat_version = ours.min_compat_version.saturating_add(1);
    theirs.config.num_players = 3;
    assert_eq!(
        ours.first_mismatch(theirs),
        Some(IncompatibleSessionReason::ProtocolVersion {
            ours: ours.min_compat_version,
            theirs: theirs.min_compat_version,
        })
    );

    let mut theirs = ours;
    theirs.config.num_players = 3;
    assert_eq!(
        ours.first_mismatch(theirs),
        Some(IncompatibleSessionReason::NumPlayers { ours: 2, theirs: 3 })
    );

    let mut theirs = ours;
    theirs.config.input_bytes_per_player = 8;
    assert_eq!(
        ours.first_mismatch(theirs),
        Some(IncompatibleSessionReason::InputWidth { ours: 4, theirs: 8 })
    );

    let mut theirs = ours;
    theirs.config.fps = 120;
    assert_eq!(
        ours.first_mismatch(theirs),
        Some(IncompatibleSessionReason::Fps {
            ours: 60,
            theirs: 120,
        })
    );

    let mut theirs = ours;
    theirs.config.max_prediction = 12;
    assert_eq!(
        ours.first_mismatch(theirs),
        Some(IncompatibleSessionReason::MaxPrediction {
            ours: 8,
            theirs: 12,
        })
    );

    let mut theirs = ours;
    theirs.config.desync_interval = 30;
    assert_eq!(
        ours.first_mismatch(theirs),
        Some(IncompatibleSessionReason::DesyncInterval {
            ours: 60,
            theirs: 30,
        })
    );

    let mut theirs = ours;
    theirs.config.queue_length = 32;
    theirs.config.pending_output_limit = 16;
    theirs.features ^= HOT_JOIN_FEATURE;
    assert_eq!(
        ours.first_mismatch(theirs),
        Some(IncompatibleSessionReason::QueueLength {
            ours: 128,
            theirs: 32,
        })
    );

    let mut theirs = ours;
    theirs.config.pending_output_limit = 16;
    theirs.features ^= HOT_JOIN_FEATURE;
    assert_eq!(
        ours.first_mismatch(theirs),
        Some(IncompatibleSessionReason::PendingOutputLimit {
            ours: 128,
            theirs: 16,
        })
    );

    let mut theirs = ours;
    theirs.features ^= HOT_JOIN_FEATURE;
    assert_eq!(
        ours.first_mismatch(theirs),
        Some(IncompatibleSessionReason::Features {
            ours: ours.features,
            theirs: theirs.features,
        })
    );

    let mut theirs = ours;
    theirs.config_digest ^= 1;
    assert_eq!(
        ours.first_mismatch(theirs),
        Some(IncompatibleSessionReason::ConfigDigest {
            ours: ours.config_digest,
            theirs: theirs.config_digest,
        })
    );
    assert_eq!(ours.first_mismatch(ours), None);

    // The slots differ by side, so the endpoint compares them, after every field above (#1195).
    let mut peer = create_protocol(player_handles(&[0]), 2, 1, 8);
    peer.compare_slots(&player_handles(&[2]));
    let mut request = matching_sync_request(&peer, 1);
    for (digest_change, expected) in [
        (
            1,
            IncompatibleSessionReason::ConfigDigest {
                ours: request.config_digest,
                theirs: request.config_digest ^ 1,
            },
        ),
        (
            0,
            IncompatibleSessionReason::PlayerSlots { ours: 1, theirs: 1 },
        ),
    ] {
        let mut protocol = create_protocol(player_handles(&[1]), 2, 1, 8);
        protocol.compare_slots(&player_handles(&[0]));
        protocol.synchronize().unwrap();
        let digest = request.config_digest;
        request.config_digest ^= digest_change;
        protocol.on_sync_request(request);
        request.config_digest = digest;
        assert_eq!(protocol.handshake_failed, Some(expected));
    }
}

/// An endpoint that waits for a joiner, locked to connection ID 6 after one roundtrip.
#[cfg(feature = "hot-join")]
fn endpoint_locked_to_a_joiner(
    disconnect_timeout: Duration,
) -> (UdpProtocol<TestConfig>, Arc<Mutex<Instant>>) {
    let (protocol_config, clock) = mutable_clock_config();
    let mut protocol: UdpProtocol<TestConfig> = UdpProtocol::new(
        vec![PlayerHandle::new(0)],
        test_addr(),
        2,
        1,
        PredictionWindow::new(8),
        crate::input_queue::INPUT_QUEUE_LENGTH,
        disconnect_timeout,
        disconnect_timeout / 2,
        60,
        DesyncDetection::Off,
        SyncConfig::default(),
        protocol_config,
        TimeSyncConfig::default(),
    )
    .unwrap();
    protocol.await_joiner();
    protocol.synchronize().unwrap();
    answer_sync_request(&mut protocol, 6);
    assert_eq!(protocol.remote_conn_id, 6);
    (protocol, clock)
}

/// Delivers the reply of the joiner `conn_id` to one outstanding request.
#[cfg(feature = "hot-join")]
fn answer_sync_request(protocol: &mut UdpProtocol<TestConfig>, conn_id: u32) {
    let request = *protocol.sync_random_requests.first().unwrap();
    let reply = matching_sync_reply(protocol, request);
    protocol.handle_message(&Message {
        header: MessageHeader::new(conn_id),
        body: MessageBody::SyncReply(reply),
    });
}

/// #1219: a silent joiner is let go strictly after the disconnect timeout, and nothing of its
/// handshake counts for the next one.
#[cfg(feature = "hot-join")]
#[test]
fn a_silent_joiner_is_let_go_after_the_disconnect_timeout() {
    let (mut protocol, clock) = endpoint_locked_to_a_joiner(Duration::from_secs(2));
    let total = protocol.sync_config.num_sync_packets;
    let conn_id = protocol.conn_id;
    // The joiner's last act: it says goodbye.
    protocol.handle_message(&Message {
        header: MessageHeader::new(6),
        body: MessageBody::Goodbye(Goodbye { reason: 0 }),
    });
    assert!(protocol.disconnect_event_sent);

    advance_test_clock(&clock, Duration::from_secs(2));
    drop(protocol.poll(&[]));
    assert_eq!(protocol.remote_conn_id, 6);
    assert_eq!(protocol.sync_remaining_roundtrips, total - 1);
    let old_request = *protocol.sync_random_requests.first().unwrap();

    advance_test_clock(&clock, Duration::from_millis(1));
    drop(protocol.poll(&[]));
    assert_eq!(protocol.remote_conn_id, 0);
    assert_eq!(protocol.sync_remaining_roundtrips, total);
    assert_eq!(protocol.sync_random_requests.len(), 1, "it asks at once");
    assert_eq!(protocol.conn_id, conn_id);

    // A late reply of the old joiner does not lock its ID again.
    let late = matching_sync_reply(&protocol, old_request);
    protocol.handle_message(&Message {
        header: MessageHeader::new(6),
        body: MessageBody::SyncReply(late),
    });
    assert_eq!(protocol.remote_conn_id, 0);

    for _ in 0..total {
        answer_sync_request(&mut protocol, 7);
    }
    assert!(protocol.is_running());
    assert_eq!(protocol.remote_conn_id, 7);

    // The next joiner's silence is reported, although the first one said goodbye.
    drop(protocol.poll(&[ConnectionStatus::default(); 2]));
    advance_test_clock(&clock, Duration::from_millis(2_001));
    assert!(protocol
        .poll(&[ConnectionStatus::default(); 2])
        .any(|event| matches!(event, Event::Disconnected)));
}

/// #1219: a joiner says goodbye, but its last replies still complete the handshake. The endpoint
/// must then report its silence, or the slot stays locked to it.
#[cfg(feature = "hot-join")]
#[test]
fn a_joiner_that_finishes_after_its_goodbye_is_still_reported_as_silent() {
    let (mut protocol, clock) = endpoint_locked_to_a_joiner(Duration::from_secs(2));
    protocol.handle_message(&Message {
        header: MessageHeader::new(6),
        body: MessageBody::Goodbye(Goodbye { reason: 0 }),
    });
    while !protocol.is_running() {
        answer_sync_request(&mut protocol, 6);
    }
    drop(protocol.poll(&[ConnectionStatus::default(); 2]));
    advance_test_clock(&clock, Duration::from_millis(2_001));
    assert!(protocol
        .poll(&[ConnectionStatus::default(); 2])
        .any(|event| matches!(event, Event::Disconnected)));
}

/// #1219: a joiner that finished its side of the handshake sends other messages. The endpoint drops
/// them, but they prove that the joiner is alive. Those of another connection do not.
#[cfg(feature = "hot-join")]
#[test]
fn a_joiner_that_sends_anything_is_not_let_go() {
    for (sender, expected) in [(6, 6), (7, 0)] {
        let (mut protocol, clock) = endpoint_locked_to_a_joiner(Duration::from_secs(2));
        for _ in 0..3 {
            advance_test_clock(&clock, Duration::from_millis(1_500));
            protocol.handle_message(&Message {
                header: MessageHeader::new(sender),
                body: MessageBody::KeepAlive,
            });
            drop(protocol.poll(&[]));
        }
        assert_eq!(protocol.remote_conn_id, expected, "packets of {sender}");
    }
}

/// #1219: a live joiner may send only once per retry interval (200 ms), so a disconnect timeout
/// below that does not let it go.
#[cfg(feature = "hot-join")]
#[test]
fn a_short_disconnect_timeout_does_not_let_a_live_joiner_go() {
    let (mut protocol, clock) = endpoint_locked_to_a_joiner(Duration::from_millis(50));
    advance_test_clock(&clock, Duration::from_millis(800));
    drop(protocol.poll(&[]));
    assert_eq!(protocol.remote_conn_id, 6);

    advance_test_clock(&clock, Duration::from_millis(1));
    drop(protocol.poll(&[]));
    assert_eq!(protocol.remote_conn_id, 0);
}

/// #1219: an empty slot has no joiner to let go, so it keeps asking once per retry interval.
#[cfg(feature = "hot-join")]
#[test]
fn an_empty_slot_asks_only_once_per_retry_interval() {
    let (mut protocol, clock) = endpoint_locked_to_a_joiner(Duration::from_secs(2));
    advance_test_clock(&clock, Duration::from_secs(3));
    drop(protocol.poll(&[]));
    assert_eq!(protocol.remote_conn_id, 0);
    let asked = protocol.sync_requests_sent;

    drop(protocol.poll(&[]));
    assert_eq!(protocol.sync_requests_sent, asked);
    advance_test_clock(&clock, Duration::from_millis(201));
    drop(protocol.poll(&[]));
    drop(protocol.poll(&[]));
    assert_eq!(protocol.sync_requests_sent, asked + 1);
}

/// #1219: a peer that is not a joiner keeps its handshake. The application gets a `SyncTimeout`
/// for it.
#[cfg(feature = "hot-join")]
#[test]
fn a_silent_peer_that_is_no_joiner_keeps_its_handshake() {
    let (mut protocol, clock) = endpoint_locked_to_a_joiner(Duration::from_secs(2));
    protocol.awaits_joiner = false;
    advance_test_clock(&clock, Duration::from_secs(10));
    drop(protocol.poll(&[]));
    assert_eq!(protocol.remote_conn_id, 6);
}

/// #1195: an endpoint that waits for a joiner refuses each wrong message by itself, reports the
/// first, and keeps asking. So a late packet of a wrong joiner cannot shut out the right one.
#[cfg(feature = "hot-join")]
#[test]
fn a_wrong_joiner_does_not_stop_the_handshake_with_the_next() {
    let mut protocol = create_protocol(player_handles(&[0]), 2, 1, 8);
    #[cfg(feature = "trace-validation")]
    protocol.activate_handshake_trace(32).unwrap();
    protocol.await_joiner();
    protocol.synchronize().unwrap();
    let roundtrips = protocol.sync_remaining_roundtrips;
    let right = protocol.local_handshake;
    let mut wrong = right;
    wrong.config.num_players = 3;

    for turn in 1..=2 {
        protocol.on_sync_request(wrong.request(1));
        #[cfg(feature = "trace-validation")]
        assert_eq!(
            protocol
                .handshake_trace()
                .unwrap()
                .unwrap()
                .last()
                .unwrap()
                .action,
            HandshakeTraceAction::HandleRequest {
                request_id: 1,
                disposition: HandshakeRequestDisposition::Incompatible,
            }
        );
        let echo = *protocol.sync_random_requests.first().unwrap();
        protocol.on_sync_reply(MessageHeader::new(6), wrong.reply(echo, 0));
        assert_eq!(protocol.sync_remaining_roundtrips, roundtrips - (turn - 1));
        assert_ne!(protocol.remote_conn_id, 6);

        protocol.send_sync_request();
        let echo = *protocol.sync_random_requests.first().unwrap();
        protocol.on_sync_reply(MessageHeader::new(7), right.reply(echo, 0));
        assert_eq!(protocol.sync_remaining_roundtrips, roundtrips - turn);
        assert_eq!(protocol.remote_conn_id, 7);
    }

    assert_eq!(protocol.handshake_failed, None);
    let refusals = protocol
        .event_queue
        .iter()
        .filter(|event| matches!(event, Event::Incompatible { .. }))
        .count();
    assert_eq!(refusals, 1);
}

#[test]
fn mismatched_request_replies_with_ours_and_fails_exactly_once() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    protocol.send_queue.clear();

    let mut theirs = protocol.local_handshake;
    theirs.config.num_players = 3;
    protocol.on_sync_request(theirs.request(7));

    let expected = IncompatibleSessionReason::NumPlayers { ours: 2, theirs: 3 };
    assert_eq!(protocol.handshake_failed, Some(expected));
    assert_eq!(
        protocol
            .event_queue
            .iter()
            .filter(|event| matches!(event, Event::Incompatible { .. }))
            .count(),
        1
    );
    assert_eq!(
        protocol.send_queue.back().map(|message| &message.body),
        Some(&MessageBody::SyncReply(
            protocol.local_handshake.reply(7, 0)
        ))
    );

    theirs.config.num_players = 4;
    protocol.on_sync_request(theirs.request(8));
    assert_eq!(protocol.handshake_failed, Some(expected));
    assert_eq!(
        protocol
            .event_queue
            .iter()
            .filter(|event| matches!(event, Event::Incompatible { .. }))
            .count(),
        1
    );
    assert_eq!(protocol.send_queue.len(), 2, "failed endpoints still reply");
}

#[test]
fn reply_validates_echo_before_config_and_mismatch_is_terminal() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    let valid_random = *protocol.sync_random_requests.iter().next().unwrap();
    protocol.send_sync_request();
    let initial_remaining = protocol.sync_remaining_roundtrips;
    let mut theirs = protocol.local_handshake;
    theirs.config.fps = 120;

    protocol.on_sync_reply(
        MessageHeader::new(999),
        theirs.reply(valid_random ^ u32::MAX, 0),
    );
    assert_eq!(protocol.handshake_failed, None);
    assert_eq!(protocol.sync_remaining_roundtrips, initial_remaining);

    protocol.on_sync_reply(MessageHeader::new(999), theirs.reply(valid_random, 0));
    assert_eq!(
        protocol.handshake_failed,
        Some(IncompatibleSessionReason::Fps {
            ours: 60,
            theirs: 120,
        })
    );
    // A matching reply to a request that is still outstanding does not revive the handshake.
    let outstanding = *protocol.sync_random_requests.iter().next().unwrap();
    protocol.on_sync_reply(
        MessageHeader::new(999),
        protocol.local_handshake.reply(outstanding, 0),
    );
    assert_eq!(protocol.remote_conn_id, 0);
    assert_eq!(protocol.sync_remaining_roundtrips, initial_remaining);
    assert!(!protocol.is_synchronized());
}

/// #1194: only another `SyncRequest` may postpone the retry of a lost one. Every other message
/// leaves through the same queue and used to restart the wait.
#[test]
fn sync_retry_is_paced_by_sync_requests_alone() {
    type Send = fn(&mut UdpProtocol<TestConfig>);
    let others: [(&str, Send); 3] = [
        ("nothing", |_| {}),
        ("checksum report", |protocol| {
            protocol.send_checksum_report(Frame::new(1), 2, 0);
        }),
        ("sync reply", |protocol| {
            protocol.on_sync_request(matching_sync_request(protocol, 7));
        }),
    ];
    for (name, send_other) in others {
        let (protocol_config, clock) = mutable_clock_config();
        let sync_config = SyncConfig {
            sync_retry_interval: Duration::from_millis(100),
            ..SyncConfig::default()
        };
        let mut protocol = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            sync_config,
            protocol_config,
        );
        protocol.synchronize().unwrap();
        assert_eq!(protocol.sync_requests_sent, 1);

        let mut sent_at = Vec::new();
        for elapsed_ms in (10..=330).step_by(10) {
            advance_test_clock(&clock, Duration::from_millis(10));
            send_other(&mut protocol);
            let before = protocol.sync_requests_sent;
            drop(protocol.poll(&[]));
            if protocol.sync_requests_sent != before {
                sent_at.push(elapsed_ms);
            }
        }
        // The interval must be exceeded, so each retry leaves on the poll after it.
        assert_eq!(sent_at, [110, 220, 330], "with {name} sent every 10 ms");
    }
}

/// A reply starts the next roundtrip with a fresh request, which restarts the wait.
#[test]
fn a_new_sync_roundtrip_restarts_the_retry_wait() {
    let (protocol_config, clock) = mutable_clock_config();
    let sync_config = SyncConfig {
        sync_retry_interval: Duration::from_millis(100),
        ..SyncConfig::default()
    };
    let mut protocol = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        sync_config,
        protocol_config,
    );
    protocol.synchronize().unwrap();
    advance_test_clock(&clock, Duration::from_millis(90));
    let request = *protocol.sync_random_requests.first().unwrap();
    let reply = matching_sync_reply(&protocol, request);
    protocol.on_sync_reply(MessageHeader::new(999), reply);
    assert_eq!(protocol.sync_requests_sent, 2);

    advance_test_clock(&clock, Duration::from_millis(100));
    drop(protocol.poll(&[]));
    assert_eq!(protocol.sync_requests_sent, 2, "not past the interval yet");
    advance_test_clock(&clock, Duration::from_millis(1));
    drop(protocol.poll(&[]));
    assert_eq!(protocol.sync_requests_sent, 3);
}

#[test]
fn failed_handshake_stops_retries_and_timeout_but_keeps_answering() {
    let (protocol_config, clock) = mutable_clock_config();
    let sync_config = SyncConfig {
        sync_retry_interval: Duration::from_millis(1),
        sync_timeout: Some(Duration::from_millis(1)),
        ..SyncConfig::default()
    };
    let mut protocol = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        sync_config,
        protocol_config,
    );
    protocol.synchronize().unwrap();
    let mut theirs = protocol.local_handshake;
    theirs.config.num_players = 3;
    protocol.on_sync_request(theirs.request(1));
    protocol.send_queue.clear();
    protocol.event_queue.clear();

    advance_test_clock(&clock, Duration::from_secs(1));
    let events: Vec<_> = protocol.poll(&[]).collect();
    assert!(events.is_empty(), "events is expected to be empty");
    assert!(
        protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be empty"
    );

    protocol.on_sync_request(theirs.request(2));
    assert_eq!(
        protocol.send_queue.back().map(|message| &message.body),
        Some(&MessageBody::SyncReply(
            protocol.local_handshake.reply(2, 0)
        ))
    );
}

/// A late request must not end a connection that already runs.
#[test]
fn running_endpoint_answers_a_mismatched_request_and_plays_on() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    protocol.state = ProtocolState::Running;
    protocol.event_queue.clear();
    let mut theirs = protocol.local_handshake;
    theirs.config.num_players = 3;

    protocol.on_sync_request(theirs.request(9));

    assert_eq!(
        protocol.send_queue.back().map(|message| &message.body),
        Some(&MessageBody::SyncReply(
            protocol.local_handshake.reply(9, 0)
        ))
    );
    assert_eq!(protocol.handshake_failed, None);
    assert!(protocol.event_queue.is_empty());
}

#[test]
fn endpoint_rejects_nonrepresentable_handshake_config() {
    let make_with_queue = |num_players, queue_length, fps, desync_detection| {
        UdpProtocol::<TestConfig>::new(
            vec![PlayerHandle::new(0)],
            test_addr(),
            num_players,
            1,
            PredictionWindow::new(8),
            queue_length,
            Duration::from_secs(5),
            Duration::from_secs(3),
            fps,
            desync_detection,
            SyncConfig::default(),
            ProtocolConfig::default(),
            TimeSyncConfig::default(),
        )
    };
    let make = |num_players, fps, desync_detection| {
        make_with_queue(
            num_players,
            crate::input_queue::INPUT_QUEUE_LENGTH,
            fps,
            desync_detection,
        )
    };

    assert!(matches!(
        make(usize::from(u16::MAX) + 1, 60, DesyncDetection::Off),
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "num_players",
                ..
            }
        })
    ));
    assert!(matches!(
        make(2, 60, DesyncDetection::On { interval: 0 }),
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "desync_detection.interval",
                ..
            }
        })
    ));
    #[cfg(target_pointer_width = "64")]
    assert!(matches!(
        make(
            2,
            usize::try_from(u64::from(u32::MAX) + 1).unwrap(),
            DesyncDetection::Off
        ),
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange { field: "fps", .. }
        })
    ));
    // #912: the handshake carries the queue length as a u32.
    #[cfg(target_pointer_width = "64")]
    assert!(matches!(
        make_with_queue(
            2,
            usize::try_from(u64::from(u32::MAX) + 1).unwrap(),
            60,
            DesyncDetection::Off
        ),
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "queue_length",
                ..
            }
        })
    ));
    assert_eq!(
        make_with_queue(2, 32, 60, DesyncDetection::Off)
            .map(|endpoint| endpoint.local_handshake.config.queue_length)
            .ok(),
        Some(32)
    );
}

#[test]
fn disconnect_transitions_to_disconnected() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete sync
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }

    assert!(protocol.is_running());

    protocol.disconnect();

    // Still counts as synchronized but not running
    assert!(protocol.is_synchronized());
    assert!(!protocol.is_running());
}

#[test]
fn disconnect_when_already_shutdown_does_nothing() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.state = ProtocolState::Shutdown;

    protocol.disconnect();

    // Should still be shutdown, not disconnected
    assert_eq!(protocol.state, ProtocolState::Shutdown);
}

// ==========================================
// Message Handling Tests
// ==========================================

#[test]
fn synchronizing_and_disconnected_admit_only_target_acks_and_sync_requests() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    let operation = crate::network::messages::DropOperationId::default();
    let ack = DropReport {
        operation,
        participant: 1,
        stage: DropReportStage::TargetAck,
        exposed_confirmed: Frame::NULL,
        cut: Frame::new(10),
        cut_digest: 7,
        receipts: Vec::new(),
        history: crate::network::messages::DropHistory::NONE,
    };
    let inventory = DropReport {
        stage: DropReportStage::Inventory,
        ..ack.clone()
    };
    let request = matching_sync_request(&protocol, 7);

    protocol.state = ProtocolState::Synchronizing;
    assert!(protocol.message_allowed_in_current_state(&MessageBody::SyncRequest(request)));
    assert!(
        protocol.message_allowed_in_current_state(&MessageBody::DropReport(ack.clone())),
        "a rearmed endpoint must admit the removed target's acknowledgement"
    );
    assert!(
        !protocol.message_allowed_in_current_state(&MessageBody::DropReport(inventory.clone())),
        "non-acknowledgement reports stay filtered during synchronization"
    );

    protocol.state = ProtocolState::Disconnected;
    assert!(
        protocol.message_allowed_in_current_state(&MessageBody::SyncRequest(request)),
        "the shutdown window still answers a peer's sync request"
    );
    assert!(
        protocol.message_allowed_in_current_state(&MessageBody::DropReport(ack)),
        "the shutdown window admits the target acknowledgement"
    );
    assert!(
        !protocol.message_allowed_in_current_state(&MessageBody::DropReport(inventory)),
        "inventory reports cannot influence another operation from a disconnected address"
    );
}

#[test]
fn synchronizing_endpoint_answers_sync_requests() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.state = ProtocolState::Synchronizing;
    let request = matching_sync_request(&protocol, 7);
    protocol.handle_message(&Message {
        header: MessageHeader::new(123),
        body: MessageBody::SyncRequest(request),
    });
    assert!(
        !protocol.send_queue.is_empty(),
        "a SyncRequest must be answered during synchronization"
    );
}

#[test]
fn disconnected_endpoint_admits_only_committed_drop_reports() {
    use crate::network::messages::{DropHistory, DropOperationId, DropReport, DropReportStage};

    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.state = ProtocolState::Disconnected;
    let report = |stage| Message {
        header: MessageHeader::new(123),
        body: MessageBody::DropReport(DropReport {
            operation: DropOperationId {
                coordinator: 0,
                coordinator_generation: 0,
                sequence: 1,
                target_set_digest: 0,
                participant_set_digest: 0,
                terminal_epoch: 0,
            },
            participant: 1,
            stage,
            exposed_confirmed: Frame::NULL,
            cut: Frame::new(1),
            cut_digest: 0,
            receipts: Vec::new(),
            history: DropHistory::NONE,
        }),
    };

    protocol.handle_message(&report(DropReportStage::Inventory));
    protocol.handle_message(&report(DropReportStage::Ready));
    protocol.handle_message(&report(DropReportStage::Committed));
    protocol.handle_message(&report(DropReportStage::Donor));
    assert_eq!(
        protocol.take_received_drop_messages().count(),
        0,
        "non-ack reports from a disconnected address stay filtered"
    );

    protocol.handle_message(&report(DropReportStage::TargetAck));
    let admitted: Vec<_> = protocol.take_received_drop_messages().collect();
    assert_eq!(admitted.len(), 1, "the target acknowledgement is admitted");
    assert_eq!(
        admitted[0],
        DropControlMessage::Report(DropReport {
            operation: DropOperationId {
                coordinator: 0,
                coordinator_generation: 0,
                sequence: 1,
                target_set_digest: 0,
                participant_set_digest: 0,
                terminal_epoch: 0,
            },
            participant: 1,
            stage: DropReportStage::TargetAck,
            exposed_confirmed: Frame::NULL,
            cut: Frame::new(1),
            cut_digest: 0,
            receipts: Vec::new(),
            history: DropHistory::NONE,
        })
    );
}

#[test]
fn handle_message_ignores_shutdown_state() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.state = ProtocolState::Shutdown;

    let msg = Message {
        header: MessageHeader::new(123),
        body: MessageBody::KeepAlive,
    };
    protocol.handle_message(&msg);

    // Event queue should be empty
    assert!(
        protocol.event_queue.is_empty(),
        "protocol.event_queue is expected to be empty"
    );
}

#[test]
fn handle_message_filters_wrong_conn_id_after_sync() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete sync with conn_id 999
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }

    assert_eq!(protocol.remote_conn_id, 999);
    protocol.send_queue.clear();

    // Send message with different conn_id
    let msg = Message {
        header: MessageHeader::new(123), // Wrong conn_id
        body: MessageBody::KeepAlive,
    };
    protocol.handle_message(&msg);

    // Should be ignored - no state changes
    assert!(
        protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be empty"
    );
}

/// #1047: each message `handle_message` drops is counted by reason in the
/// endpoint's `PeerMetrics`, where an application can read it, instead of a
/// trace line it cannot.
#[test]
fn handle_message_counts_each_dropped_message_by_reason() {
    let keep_alive = |conn_id| Message {
        header: MessageHeader::new(conn_id),
        body: MessageBody::KeepAlive,
    };

    // Out of state: a KeepAlive while synchronizing, and a Goodbye before the
    // endpoint bound the sender's connection id.
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    protocol.handle_message(&keep_alive(77));
    protocol.handle_message(&Message {
        header: MessageHeader::new(77),
        body: MessageBody::Goodbye(Goodbye { reason: 0 }),
    });
    let metrics = protocol.peer_metrics();
    assert_eq!(metrics.messages_dropped_out_of_state, 2);
    assert_eq!(metrics.messages_dropped_stale_connection, 0);
    assert_eq!(metrics.messages_dropped_after_shutdown, 0);

    // Stale connection: once bound to 999, a message carrying 123.
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        protocol.on_sync_reply(
            MessageHeader::new(999),
            matching_sync_reply(&protocol, random),
        );
    }
    assert_eq!(protocol.remote_conn_id, 999);
    protocol.handle_message(&keep_alive(123));
    protocol.handle_message(&keep_alive(999));
    let metrics = protocol.peer_metrics();
    assert_eq!(metrics.messages_dropped_stale_connection, 1);
    assert_eq!(metrics.messages_dropped_out_of_state, 2);

    // After shutdown, whatever the connection id.
    protocol.state = ProtocolState::Shutdown;
    protocol.handle_message(&keep_alive(999));
    protocol.handle_message(&keep_alive(123));
    let metrics = protocol.peer_metrics();
    assert_eq!(metrics.messages_dropped_after_shutdown, 2);
    assert_eq!(metrics.messages_dropped_stale_connection, 1);
    assert_eq!(metrics.messages_dropped_out_of_state, 2);
    assert_eq!(
        metrics.packets_received, 6,
        "every message handed to handle_message is still counted as received"
    );
}

#[test]
fn handle_message_accepts_correct_conn_id() {
    let (config, clock) = mutable_clock_config();
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.synchronize().unwrap();

    // Complete sync with conn_id 999
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }

    let initial_recv_time = protocol.last_recv_time;

    let accepted_recv_time = advance_test_clock(&clock, Duration::from_millis(1));

    // Send message with correct conn_id
    let msg = Message {
        header: MessageHeader::new(999),
        body: MessageBody::KeepAlive,
    };
    protocol.handle_message(&msg);

    // Should update recv time
    assert_eq!(protocol.last_recv_time, accepted_recv_time);
    assert!(protocol.last_recv_time > initial_recv_time);
}

#[test]
fn handle_message_drops_gameplay_messages_while_synchronizing_without_side_effects() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![1, 2, 3, 4],
    });

    let initial_recv_time = protocol.last_recv_time;
    let initial_pending_len = protocol.pending_output.len();
    let initial_last_acked = protocol.last_acked_input.frame;
    let initial_status = protocol.peer_connect_status.clone();
    let initial_remote_advantage = protocol.remote_frame_advantage;
    let initial_checksum_len = protocol.pending_checksums.len();
    let initial_event_len = protocol.event_queue.len();

    let messages = [
        Message {
            header: MessageHeader::new(123),
            body: MessageBody::Input(Input {
                fingerprint: None,
                peer_connect_status: vec![
                    ConnectionStatus {
                        disconnected: true,
                        last_frame: Frame::new(99),
                        epoch: 0,
                    };
                    2
                ],
                start_frame: Frame::new(0),
                ack_frame: Frame::new(0),
                blank_reference: false,
                bytes: vec![1, 2, 3],
            }),
        },
        Message {
            header: MessageHeader::new(123),
            body: MessageBody::InputAck(InputAck {
                ack_frame: Frame::new(0),
            }),
        },
        Message {
            header: MessageHeader::new(123),
            body: MessageBody::QualityReport(QualityReport {
                frame_advantage: 7,
                ping: 123,
            }),
        },
        Message {
            header: MessageHeader::new(123),
            body: MessageBody::QualityReply(QualityReply { pong: 456 }),
        },
        Message {
            header: MessageHeader::new(123),
            body: MessageBody::ChecksumReport(ChecksumReport {
                checksum: 0xABCD,
                frame: Frame::new(1),
                basis_token: 0,
            }),
        },
        Message {
            header: MessageHeader::new(123),
            body: MessageBody::KeepAlive,
        },
    ];

    for message in &messages {
        protocol.handle_message(message);
    }

    assert_eq!(protocol.last_recv_time, initial_recv_time);
    assert_eq!(protocol.pending_output.len(), initial_pending_len);
    assert_eq!(protocol.last_acked_input.frame, initial_last_acked);
    assert_eq!(protocol.peer_connect_status, initial_status);
    assert_eq!(protocol.remote_frame_advantage, initial_remote_advantage);
    assert_eq!(protocol.pending_checksums.len(), initial_checksum_len);
    assert_eq!(protocol.event_queue.len(), initial_event_len);
}

#[test]
fn running_peer_still_answers_sync_request() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.send_queue.clear();

    protocol.handle_message(&Message {
        header: MessageHeader::new(999),
        body: MessageBody::SyncRequest(matching_sync_request(&protocol, 42)),
    });

    assert!(matches!(
        protocol.send_queue.front().map(|message| &message.body),
        Some(MessageBody::SyncReply(SyncReply {
            random_reply: 42,
            ..
        }))
    ));
}

#[test]
fn network_resumed_event_after_interrupt() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete sync
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }

    // Simulate network interrupt notification was sent
    protocol.disconnect_notify_sent = true;

    // Handle a valid message
    let msg = Message {
        header: MessageHeader::new(999),
        body: MessageBody::KeepAlive,
    };
    protocol.handle_message(&msg);

    // Should have NetworkResumed event
    let events: Vec<_> = protocol.event_queue.drain(..).collect();
    assert!(events.iter().any(|e| matches!(e, Event::NetworkResumed)));
    assert!(!protocol.disconnect_notify_sent);
}

// ==========================================
// Input Handling Tests
// ==========================================

#[test]
fn input_ack_pops_pending_output() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete sync
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }

    // Add some pending outputs
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![0, 0, 0, 0],
    });
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(1),
        bytes: vec![1, 0, 0, 0],
    });
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(2),
        bytes: vec![2, 0, 0, 0],
    });

    assert_eq!(protocol.pending_output.len(), 3);

    // Ack frame 1
    protocol.on_input_ack(InputAck {
        ack_frame: Frame::new(1),
    });

    // Should have removed frames 0 and 1
    assert_eq!(protocol.pending_output.len(), 1);
    assert_eq!(
        protocol.pending_output.front().unwrap().frame,
        Frame::new(2)
    );
    assert_eq!(protocol.last_acked_input.frame, Frame::new(1));
}

#[test]
fn pending_input_matches_reference_len_rejects_width_mismatch() {
    let protocol: UdpProtocol<TestConfig> = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    let reference_width = protocol.last_acked_input.bytes.len();

    assert!(!protocol.pending_input_matches_reference_len(
        &InputBytes {
            frame: Frame::new(0),
            // alloc-bound: test fixture intentionally adds four bytes to the bounded reference width.
            bytes: vec![0; reference_width + 4],
        },
        "test",
    ));
    assert!(protocol.pending_input_matches_reference_len(
        &InputBytes {
            frame: Frame::new(0),
            // alloc-bound: test fixture uses a width derived from the bounded protocol input configuration.
            bytes: vec![0; reference_width],
        },
        "test",
    ));
}

#[test]
fn classify_ack_frame_reports_invalid_and_unmatched_acks() {
    let protocol: UdpProtocol<TestConfig> = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    assert_eq!(
        protocol.classify_ack_frame(Frame::new(-2)),
        AckDisposition::Ignore
    );
    assert_eq!(
        protocol.classify_ack_frame(Frame::new(5)),
        AckDisposition::Ignore
    );
}

#[test]
fn on_sync_reply_reports_exhausted_roundtrips() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    let random = *protocol.sync_random_requests.iter().next().unwrap();
    let reply = matching_sync_reply(&protocol, random);
    protocol.sync_remaining_roundtrips = 0;

    protocol.on_sync_reply(MessageHeader::new(999), reply);

    assert_eq!(protocol.sync_remaining_roundtrips, 0);
}

#[test]
fn update_local_frame_advantage_reports_invalid_local_frame() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.recv_inputs.insert(
        Frame::new(10),
        InputBytes {
            frame: Frame::new(10),
            bytes: vec![0; 4],
        },
    );

    // A negative (but non-NULL) local frame passes the early return and
    // must be rejected by the validity guard.
    protocol.update_local_frame_advantage(Frame::new(-2));
}

#[cfg(any(debug_assertions, feature = "paranoid"))]
#[test]
fn floor_round_invariant_checker_reports_prune_and_length_drift() {
    use crate::telemetry::{
        push_violation_observer, CollectingObserver, ViolationKind, ViolationObserver,
    };

    let mut protocol = running_protocol_three_slots();
    protocol.floor_request_seq = 1;
    protocol.floor_prune_seq = 2;
    protocol.round_floor.pop();
    let observer = Arc::new(CollectingObserver::new());
    let _guard = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);

    protocol.check_floor_round_invariants();

    let violations = observer.violations_of_kind(ViolationKind::Invariant);
    assert_eq!(violations.len(), 2);
    assert!(violations
        .iter()
        .any(|violation| violation.message.contains("floor prune seq")));
    assert!(violations
        .iter()
        .any(|violation| violation.message.contains("round_floor length")));
}

#[test]
fn send_pending_output_reports_encode_limit_overflow_and_empty_batch() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.send_queue.clear();
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![0, 0, 0, 0],
    });
    protocol.last_acked_input.bytes = vec![0, 0, 0, 0];
    let connect_status = vec![ConnectionStatus::default(); 2];

    // usize::MAX * reference length overflows the configured batch cap.
    protocol.protocol_config.pending_output_limit = usize::MAX;
    protocol.send_pending_output(&connect_status);

    // A zero pending-output limit yields an empty batch (not an overflow).
    protocol.protocol_config.pending_output_limit = 0;
    protocol.send_pending_output(&connect_status);
}

#[test]
fn input_ack_rejects_future_ack_without_popping_pending_output() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.event_queue.clear();
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![0, 0, 0, 0],
    });
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(1),
        bytes: vec![1, 0, 0, 0],
    });

    protocol.on_input_ack(InputAck {
        ack_frame: Frame::new(99),
    });

    assert_eq!(protocol.pending_output.len(), 2);
    assert_eq!(protocol.last_acked_input.frame, Frame::NULL);
}

#[test]
fn on_input_rejects_invalid_start_frame() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.event_queue.clear();

    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::NULL,
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: Vec::new(),
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    });

    assert!(!protocol.recv_inputs.contains_key(&Frame::new(0)));
}

#[test]
fn on_input_reports_decoded_frame_overflow() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.event_queue.clear();
    let reference = protocol
        .recv_inputs
        .get(&Frame::NULL)
        .expect("blank reference input")
        .bytes
        .clone();
    // Each delta frame must match the reference width; two frames from an
    // i32::MAX start frame overflow on the second offset.
    let frame_bytes = vec![0_u8; reference.len()];
    let encoded =
        crate::network::compression::encode(&reference, [&frame_bytes, &frame_bytes].into_iter());

    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::new(i32::MAX),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: encoded,
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    });

    // The first decoded frame is at i32::MAX; the second overflows the
    // frame offset and the whole batch is rejected.
    assert!(!protocol.recv_inputs.contains_key(&Frame::new(i32::MAX)));
}

#[test]
fn on_input_ignores_future_ack_but_accepts_valid_input() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.event_queue.clear();
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![0, 0, 0, 0],
    });

    let zeroed_bytes = protocol
        .recv_inputs
        .get(&Frame::NULL)
        .unwrap()
        .bytes
        .clone();
    let test_bytes = crate::network::codec::encode(&TestInput { inp: 42 }).unwrap();
    let encoded = crate::network::compression::encode(&zeroed_bytes, std::iter::once(&test_bytes));

    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::new(0),
        ack_frame: Frame::new(99),
        blank_reference: false,
        bytes: encoded,
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    });

    assert!(protocol.recv_inputs.contains_key(&Frame::new(0)));
    assert_eq!(protocol.pending_output.len(), 1);
    assert_eq!(
        protocol.pending_output.front().unwrap().frame,
        Frame::new(0)
    );
    assert_eq!(protocol.last_acked_input.frame, Frame::NULL);
    assert!(protocol
        .event_queue
        .iter()
        .any(|event| matches!(event, Event::Input { .. })));
}

/// #898: a resent batch whose prefix the receiver already holds stages only
/// the new frames, each with its own bytes. The stale prefix carries
/// different bytes here, so re-applying it would be visible.
#[test]
fn on_input_mixed_stale_and_new_batch_stages_only_new_frames() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.event_queue.clear();
    let bytes_of = |value: u32| crate::network::codec::encode(&TestInput { inp: value }).unwrap();
    let packet = |protocol: &UdpProtocol<TestConfig>, start: i32, values: &[u32]| {
        let reference = protocol
            .recv_inputs
            .get(&Frame::new(start - 1))
            .unwrap()
            .bytes
            .clone();
        let frames: Vec<Vec<u8>> = values.iter().map(|&value| bytes_of(value)).collect();
        Input {
            fingerprint: None,
            start_frame: Frame::new(start),
            ack_frame: Frame::NULL,
            blank_reference: false,
            bytes: crate::network::compression::encode(&reference, frames.iter()),
            peer_connect_status: vec![ConnectionStatus::default(); 2],
        }
    };

    // Frames 0..=5 arrive first, each with the value 10 + frame.
    let first = packet(&protocol, 0, &[10, 11, 12, 13, 14, 15]);
    protocol.on_input(&first);
    assert_eq!(protocol.event_queue.len(), 6);
    protocol.event_queue.clear();

    // The resend starts at 3: frames 3..=5 are stale (and carry other
    // bytes), 6..=8 are new.
    let resend = packet(&protocol, 3, &[93, 94, 95, 16, 17, 18]);
    protocol.on_input(&resend);

    for frame in 0..=8_u32 {
        let held = protocol
            .recv_inputs
            .get(&Frame::new(i32::try_from(frame).unwrap()))
            .unwrap();
        assert_eq!(held.bytes, bytes_of(10 + frame), "frame {frame}");
    }
    let staged: Vec<(Frame, u32)> = protocol
        .event_queue
        .iter()
        .filter_map(|event| match event {
            Event::Input { input, .. } => Some((input.frame, input.input.inp)),
            _ => None,
        })
        .collect();
    assert_eq!(
        staged,
        vec![
            (Frame::new(6), 16),
            (Frame::new(7), 17),
            (Frame::new(8), 18)
        ]
    );
}

#[test]
fn on_goodbye_emits_exactly_one_goodbye_event() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.event_queue.clear();

    protocol.on_goodbye(Goodbye { reason: 7 });
    protocol.on_goodbye(Goodbye { reason: 7 });

    let events: Vec<_> = protocol.event_queue.drain(..).collect();
    assert_eq!(events.len(), 1);
    assert!(matches!(events.first(), Some(Event::Goodbye)));
}

#[test]
fn goodbye_during_sync_requires_validated_connection_id_binding() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    protocol.event_queue.clear();
    let goodbye = Message {
        header: MessageHeader::new(77),
        body: MessageBody::Goodbye(Goodbye { reason: 0 }),
    };

    protocol.handle_message(&goodbye);
    assert!(
        protocol.event_queue.is_empty(),
        "protocol.event_queue is expected to be empty"
    );

    let first_random = protocol
        .send_queue
        .iter()
        .find_map(|message| match message.body {
            MessageBody::SyncRequest(request) => Some(request.random_request),
            _ => None,
        })
        .expect("synchronize queues a random request");
    protocol.handle_message(&Message {
        header: MessageHeader::new(77),
        body: MessageBody::SyncReply(matching_sync_reply(&protocol, first_random)),
    });
    assert_eq!(protocol.state, ProtocolState::Synchronizing);
    assert_eq!(protocol.remote_conn_id, 77);

    let remaining = protocol.sync_remaining_roundtrips;
    let second_random = protocol
        .sync_random_requests
        .iter()
        .copied()
        .next()
        .expect("the next synchronization round has an outstanding nonce");
    protocol.handle_message(&Message {
        header: MessageHeader::new(78),
        body: MessageBody::SyncReply(matching_sync_reply(&protocol, second_random)),
    });
    assert_eq!(protocol.sync_remaining_roundtrips, remaining);
    assert!(protocol.sync_random_requests.contains(&second_random));

    protocol.handle_message(&goodbye);
    assert!(protocol
        .event_queue
        .iter()
        .any(|event| matches!(event, Event::Goodbye)));
}

#[test]
fn disconnect_queues_three_goodbyes_once() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.force_running_for_tests();

    protocol.disconnect();
    protocol.disconnect();

    assert_eq!(protocol.state, ProtocolState::Disconnected);
    assert_eq!(protocol.send_queue.len(), 3);
    assert!(protocol
        .send_queue
        .iter()
        .all(|message| { matches!(message.body, MessageBody::Goodbye(Goodbye { reason: 0 })) }));
}

#[test]
fn remote_disconnect_verdict_never_sends_goodbye() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.force_running_for_tests();

    protocol.disconnect_remote();

    assert_eq!(protocol.state, ProtocolState::Disconnected);
    assert!(
        protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be empty"
    );
}

/// #912: a rejoin rebuilds the endpoint, and the rebuilt handshake must keep
/// advertising the endpoint's own queue length, not the default: a rejoin
/// between two `InputQueueConfig::minimal()` peers would otherwise fail. The
/// same holds for the slots (#1195).
#[test]
#[cfg(feature = "hot-join")]
fn rearm_keeps_the_advertised_queue_length() {
    // A non-default limit, so a rearm that fell back to the default would show.
    let protocol_config = ProtocolConfig {
        pending_output_limit: 48,
        ..ProtocolConfig::default()
    };
    for queue_length in [0, 32, crate::input_queue::INPUT_QUEUE_LENGTH + 1] {
        let mut protocol = UdpProtocol::<TestConfig>::new(
            vec![PlayerHandle::new(0)],
            test_addr(),
            2,
            1,
            PredictionWindow::new(8),
            queue_length,
            Duration::from_secs(5),
            Duration::from_secs(3),
            60,
            DesyncDetection::Off,
            SyncConfig::default(),
            protocol_config.clone(),
            TimeSyncConfig::default(),
        )
        .expect("a representable configuration constructs");
        protocol.compare_slots(&player_handles(&[1]));
        let advertised = protocol.local_handshake;
        let expected_slots = protocol.expected_slots;
        // A spectator link (queue length 0) advertises no limit (#1044).
        let expected_limit = if queue_length == 0 { 0 } else { 48 };
        assert_eq!(advertised.config.pending_output_limit, expected_limit);
        protocol.force_running_for_tests();
        protocol.disconnect();

        protocol
            .rearm_for_rejoin()
            .expect("a disconnected endpoint can be rearmed");

        assert_eq!(
            usize::try_from(protocol.local_handshake.config.queue_length).ok(),
            Some(queue_length)
        );
        assert_eq!(protocol.local_handshake, advertised);
        assert_eq!(protocol.expected_slots, expected_slots);
    }
}

/// A leaver must not know the key of its successor's link. With a seed the secret may repeat.
#[test]
#[cfg(feature = "hot-join")]
fn rearm_draws_a_new_fingerprint_secret() {
    let (mut protocol, _clock) = running_nudge_protocol();
    protocol.compare_slots(&player_handles(&[1]));
    assert!(protocol.input_fingerprint.is_none(), "two machines");
    let secret = |protocol: &UdpProtocol<TestConfig>| {
        let fingerprint = protocol.input_fingerprint.as_ref();
        fingerprint.map(InputFingerprint::local_secret)
    };
    protocol.num_players = 3;
    protocol.compare_slots(&player_handles(&[1]));
    let before = secret(&protocol).expect("a third machine plays");
    protocol.disconnect();
    protocol.rearm_for_rejoin().expect("rearmed");
    let after = secret(&protocol).expect("still a third machine");
    assert!(before != 0 && after != 0 && before != after);
}

/// Claims about frames that never came, short status lists and unknown starts must not panic.
#[test]
fn the_fuzz_helper_survives_odd_claims() {
    for (last_frame, disconnected) in [(-1, false), (3, false), (i32::MAX, false), (3, true)] {
        let statuses = [(disconnected, last_frame); 5];
        for statuses in [&statuses[..], &statuses[..3], &[]] {
            for fingerprint in [None, Some((0, 0)), Some((7, 0)), Some((u32::MAX, 1))] {
                fuzz_protocol_input_packet(0, -1, false, fingerprint, statuses, &[], &[]);
            }
        }
    }
}

/// While no inputs flow, only the nudge tells the peer what this session received.
#[test]
fn the_nudge_carries_the_fingerprint_of_its_statuses() {
    let (mut protocol, clock) = running_nudge_protocol();
    protocol.num_players = 3;
    protocol.compare_slots(&player_handles(&[1]));
    if let Some(fingerprint) = &mut protocol.input_fingerprint {
        fingerprint.set_peer_secret(7);
    }
    assert_eq!(protocol.start_input_fingerprint(), []);
    protocol.record_input(PlayerHandle::new(2), Frame::new(0), b"input");
    protocol.last_acked_input.frame = Frame::new(3);
    protocol.set_connect_status_nudge(true);
    let statuses = [0; 3].map(|frame| ConnectionStatus {
        last_frame: Frame::new(frame),
        ..ConnectionStatus::default()
    });
    advance_test_clock(&clock, Duration::from_millis(201));
    let _ = protocol.poll(&statuses).count();
    let expected = protocol
        .input_fingerprint
        .as_ref()
        .unwrap()
        .claim(&statuses);
    assert!(expected.is_some());
    let inputs = queued_inputs(&protocol);
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].fingerprint, expected);
}

#[test]
#[cfg(feature = "hot-join")]
fn rearm_discards_old_era_queue_before_new_sync_request() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.force_running_for_tests();
    let old_conn_id = protocol.conn_id;
    protocol.queue_message(MessageBody::KeepAlive);
    protocol.disconnect();

    protocol
        .rearm_for_rejoin()
        .expect("a disconnected endpoint can be rearmed");

    let new_conn_id = protocol.conn_id;
    assert_ne!(new_conn_id, old_conn_id);
    assert_eq!(protocol.send_queue.len(), 1);
    let sync_request = protocol
        .send_queue
        .back()
        .expect("rearm queues a new-era sync request");
    assert_eq!(sync_request.header.conn_id, new_conn_id);
    assert!(matches!(sync_request.body, MessageBody::SyncRequest(_)));
    assert!(protocol.send_queue.iter().all(|message| !matches!(
        message.body,
        MessageBody::KeepAlive | MessageBody::Goodbye(_)
    )));
}

// --- F4 regression: connect-status merge convergence ---------------------
//
// The per-endpoint merge in `on_input` caches a remote peer's view of every
// slot's connect status. For a disconnected slot, `last_frame` is the agreed
// freeze frame, which must converge DOWN to the global min as a lower freeze
// gossip relays across the mesh (a higher cached value comes from a relaying
// survivor's pre-drop forward progress). These tests drive the merge directly
// by feeding decodable `Input` packets that re-use `start_frame == 0`: the
// packet decodes against the blank reference frame, the staged frame is
// skipped (frame 0 <= last received frame 0), but the connect-status merge
// still runs — isolating exactly the per-slot merge under test.

/// #953: while input processing is deferred, the endpoint ignores `Input`
/// but keeps the `start_frame` of the newest one that carries input, which a
/// 2-peer host reads as proof that its joiner applied the snapshot. Empty or
/// unframed packets are not evidence, and toggling deferral clears it.
#[cfg(feature = "hot-join")]
#[test]
fn deferred_input_records_only_framed_input_and_clears_on_toggle() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.event_queue.clear();
    protocol.set_defer_input_processing(true);
    let input = |start_frame: Frame, bytes: Vec<u8>| Input {
        fingerprint: None,
        start_frame,
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes,
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    };

    protocol.on_input(&input(Frame::new(5), Vec::new()));
    assert_eq!(
        protocol.take_deferred_input_start(),
        None,
        "an empty packet"
    );
    protocol.on_input(&input(Frame::NULL, vec![1]));
    assert_eq!(
        protocol.take_deferred_input_start(),
        None,
        "an unframed packet"
    );

    protocol.on_input(&input(Frame::new(5), vec![1]));
    protocol.on_input(&input(Frame::new(6), vec![1]));
    assert_eq!(
        protocol.take_deferred_input_start(),
        Some(Frame::new(6)),
        "the newest framed packet"
    );
    assert_eq!(
        protocol.take_deferred_input_start(),
        None,
        "taking drains it"
    );
    assert!(
        protocol.event_queue.is_empty(),
        "deferred input is not processed"
    );

    protocol.on_input(&input(Frame::new(7), vec![1]));
    protocol.set_defer_input_processing(true);
    assert_eq!(
        protocol.take_deferred_input_start(),
        None,
        "re-arming deferral clears stale evidence"
    );
    protocol.on_input(&input(Frame::new(7), vec![1]));
    protocol.set_defer_input_processing(false);
    assert_eq!(
        protocol.take_deferred_input_start(),
        None,
        "ending deferral clears it"
    );
}

/// #1045: a hot-joiner that resumed input processing at activation frame `F`
/// holds back a first `Input` that starts past `F`, which the sender queued
/// before its stream from `F`, and accepts the stream from `F`, or from an
/// earlier frame. Once an input is received, the ordinary next-frame gap rule
/// applies again.
#[cfg(feature = "hot-join")]
#[test]
fn a_resumed_joiner_holds_back_a_first_input_past_its_activation_frame() {
    let fresh = |activation: i32| {
        let mut protocol: UdpProtocol<TestConfig> =
            create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
        protocol.synchronize().unwrap();
        complete_test_sync(&mut protocol);
        protocol.set_defer_input_processing(true);
        protocol.resume_input_processing_from(Frame::new(activation));
        protocol.event_queue.clear();
        protocol
    };
    let input_from = |protocol: &UdpProtocol<TestConfig>, start: i32, values: &[u32]| {
        let zeroed_bytes = protocol
            .recv_inputs
            .get(&Frame::NULL)
            .unwrap()
            .bytes
            .clone();
        let encoded_values: Vec<Vec<u8>> = values
            .iter()
            .map(|&inp| crate::network::codec::encode(&TestInput { inp }).unwrap())
            .collect();
        Input {
            fingerprint: None,
            start_frame: Frame::new(start),
            ack_frame: Frame::NULL,
            blank_reference: false,
            bytes: crate::network::compression::encode(&zeroed_bytes, encoded_values.iter()),
            peer_connect_status: vec![ConnectionStatus::default(); 2],
        }
    };

    let mut protocol = fresh(7);
    let late = input_from(&protocol, 9, &[9, 10, 11, 12]);
    protocol.on_input(&late);
    assert_eq!(
        protocol.last_recv_frame(),
        Frame::NULL,
        "a first input starting past the activation frame is held back"
    );
    assert_eq!(
        protocol.peer_metrics().inputs_held_past_activation,
        1,
        "the held-back input is counted"
    );
    assert!(
        protocol.event_queue.is_empty(),
        "a held-back input yields no event"
    );
    let from_activation = input_from(&protocol, 7, &[7, 8, 9, 10, 11, 12]);
    protocol.on_input(&from_activation);
    assert_eq!(
        protocol.last_recv_frame(),
        Frame::new(12),
        "the stream from the activation frame is accepted"
    );
    protocol.on_input(&late);
    assert_eq!(
        protocol.last_recv_frame(),
        Frame::new(12),
        "the late one is now stale"
    );
    assert_eq!(
        protocol.peer_metrics().inputs_held_past_activation,
        1,
        "a stale resend is not held back"
    );
    // From here the ordinary next-frame rule applies: a gap is dropped as
    // undecodable, not counted against the activation frame.
    // A gap is rejected before decoding, so its bytes are never read.
    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::new(14),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: vec![1],
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    });
    assert_eq!(
        protocol.last_recv_frame(),
        Frame::new(12),
        "a gap is not decodable"
    );
    assert_eq!(protocol.peer_metrics().inputs_held_past_activation, 1);

    let mut protocol = fresh(7);
    let earlier = input_from(&protocol, 5, &[5, 6, 7]);
    protocol.on_input(&earlier);
    assert_eq!(
        protocol.last_recv_frame(),
        Frame::new(7),
        "a first input starting before the activation frame is accepted"
    );

    // A first input that ends before the activation frame is held back too:
    // accepting it would make the stream from the activation frame a gap.
    let mut protocol = fresh(7);
    let ends_early = input_from(&protocol, 5, &[5]);
    protocol.on_input(&ends_early);
    assert_eq!(
        protocol.last_recv_frame(),
        Frame::NULL,
        "a first input ending before the activation frame is held back"
    );
    assert_eq!(protocol.peer_metrics().inputs_held_past_activation, 1);
    let from_activation = input_from(&protocol, 7, &[7, 8]);
    protocol.on_input(&from_activation);
    assert_eq!(
        protocol.last_recv_frame(),
        Frame::new(8),
        "the stream from the activation frame is still accepted"
    );

    let mut protocol = fresh(7);
    let exact = input_from(&protocol, 7, &[7]);
    protocol.on_input(&exact);
    assert_eq!(
        protocol.last_recv_frame(),
        Frame::new(7),
        "a first input starting at it is accepted"
    );

    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    let ordinary = input_from(&protocol, 9, &[9]);
    protocol.on_input(&ordinary);
    assert_eq!(
        protocol.last_recv_frame(),
        Frame::new(9),
        "an endpoint that never resumed from a frame keeps accepting any first input"
    );
    assert_eq!(protocol.peer_metrics().inputs_held_past_activation, 0);
}

/// Build a synced, running protocol whose `recv_inputs` holds frame 0, so
/// later `start_frame == 0` gossip packets decode without staging new inputs.
fn running_protocol_with_frame_zero() -> UdpProtocol<TestConfig> {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);

    // Prime frame 0 so subsequent start_frame == 0 packets are decodable.
    let zeroed_bytes = protocol
        .recv_inputs
        .get(&Frame::NULL)
        .unwrap()
        .bytes
        .clone();
    let test_bytes = crate::network::codec::encode(&TestInput { inp: 1 }).unwrap();
    let encoded = crate::network::compression::encode(&zeroed_bytes, std::iter::once(&test_bytes));
    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::new(0),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: encoded,
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    });
    protocol.event_queue.clear();
    protocol
}

/// Feed a connect-status gossip packet for slot 1 ("the dropped peer") while
/// keeping slot 0 (the local-relative peer) connected. The packet re-uses
/// frame 0 so only the connect-status merge has an effect.
fn gossip_slot_one(protocol: &mut UdpProtocol<TestConfig>, disconnected: bool, last_frame: i32) {
    let zeroed_bytes = protocol
        .recv_inputs
        .get(&Frame::NULL)
        .unwrap()
        .bytes
        .clone();
    let test_bytes = crate::network::codec::encode(&TestInput { inp: 1 }).unwrap();
    let encoded = crate::network::compression::encode(&zeroed_bytes, std::iter::once(&test_bytes));
    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::new(0),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: encoded,
        peer_connect_status: vec![
            ConnectionStatus::default(),
            ConnectionStatus {
                disconnected,
                last_frame: Frame::new(last_frame),
                epoch: 0,
            },
        ],
    });
}

#[test]
fn on_input_lowers_disconnected_slot_last_frame_on_later_lower_gossip() {
    let mut protocol = running_protocol_with_frame_zero();

    // First gossip freezes the slot at 8, then a relayed lowering carries 4.
    gossip_slot_one(&mut protocol, true, 8);
    assert_eq!(
        protocol
            .peer_connect_status(PlayerHandle::new(1))
            .last_frame,
        Frame::new(8)
    );

    gossip_slot_one(&mut protocol, true, 4);
    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(status.disconnected);
    assert_eq!(status.last_frame, Frame::new(4));
}

#[test]
fn on_input_disconnected_slot_ignores_stale_higher_freeze_gossip() {
    let mut protocol = running_protocol_with_frame_zero();

    // Converge the freeze frame to 4, then a reordered (stale) packet repeats 8.
    gossip_slot_one(&mut protocol, true, 4);
    gossip_slot_one(&mut protocol, true, 8);

    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(status.disconnected);
    assert_eq!(status.last_frame, Frame::new(4));
}

#[test]
fn on_input_first_disconnect_adopts_remote_freeze_frame_when_higher() {
    let mut protocol = running_protocol_with_frame_zero();

    // Slot was connected with forward progress at 5; the peer that genuinely
    // received it through 8 before dropping must not be under-claimed.
    gossip_slot_one(&mut protocol, false, 5);
    assert_eq!(
        protocol
            .peer_connect_status(PlayerHandle::new(1))
            .last_frame,
        Frame::new(5)
    );

    gossip_slot_one(&mut protocol, true, 8);
    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(status.disconnected);
    assert_eq!(status.last_frame, Frame::new(8));
}

#[test]
fn on_input_first_disconnect_adopts_remote_freeze_frame_when_lower() {
    let mut protocol = running_protocol_with_frame_zero();

    // Slot was connected with forward progress at 10; first disconnect gossip
    // carries a lower authoritative freeze frame and must lower us to it.
    gossip_slot_one(&mut protocol, false, 10);
    assert_eq!(
        protocol
            .peer_connect_status(PlayerHandle::new(1))
            .last_frame,
        Frame::new(10)
    );

    gossip_slot_one(&mut protocol, true, 4);
    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(status.disconnected);
    assert_eq!(status.last_frame, Frame::new(4));
}

#[test]
fn on_input_disconnected_slot_not_resurrected_by_stale_connected_gossip() {
    let mut protocol = running_protocol_with_frame_zero();

    // Converge the freeze frame to 4, then a stale pre-drop "connected@9"
    // packet arrives. It must neither resurrect the slot nor raise the frame.
    gossip_slot_one(&mut protocol, true, 4);
    gossip_slot_one(&mut protocol, false, 9);

    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(status.disconnected);
    assert_eq!(status.last_frame, Frame::new(4));
}

#[test]
fn on_input_connected_slot_keeps_monotone_forward_progress() {
    let mut protocol = running_protocol_with_frame_zero();

    // Connected slot advances 5 then 9 (max preserved), and a stale 3 cannot
    // regress it.
    gossip_slot_one(&mut protocol, false, 5);
    gossip_slot_one(&mut protocol, false, 9);
    assert_eq!(
        protocol
            .peer_connect_status(PlayerHandle::new(1))
            .last_frame,
        Frame::new(9)
    );

    gossip_slot_one(&mut protocol, false, 3);
    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(!status.disconnected);
    assert_eq!(status.last_frame, Frame::new(9));
}

/// Reactivation floor (session-33 review Finding 3, narrowed in-process
/// fix): after a COMMITTED reactivation seeds `{connected, F - 1}` and
/// arms the floor (the session's commit-evidence sites do both — the
/// round-2 Finding-1 fix moved the arming out of the seed), a stale
/// pre-attempt `disconnected` packet reordered past the seed (freeze
/// frame `f0 < F - 1`) must be IGNORED — without the floor the sticky
/// merge re-adopts it and permanently re-drops the live slot. A GENUINE
/// post-reactivation re-drop carries a freeze frame `>= F - 1` (every
/// commit participant's reopen stamps its receipt for the slot at
/// exactly `F - 1`, and the converged freeze frame is a min over those
/// receipts) and must still be adopted — including at exactly `F - 1`
/// (instant joiner death). The `f0 == F - 1` equality corner (serve
/// opened at the very freeze frame) remains ambiguous without per-slot
/// reactivation epochs in the gossip — the session-31 wire-format
/// future-work item.
#[cfg(feature = "hot-join")]
#[test]
fn merge_ignores_stale_disconnected_gossip_below_reactivation_floor() {
    let mut protocol = running_protocol_with_frame_zero();

    // Pre-attempt drop converges at f0 = 4.
    gossip_slot_one(&mut protocol, true, 4);
    assert!(
        protocol
            .peer_connect_status(PlayerHandle::new(1))
            .disconnected
    );

    // The slot reactivates at F = 10 and COMMITS: the session seeds
    // {connected, 9} and arms the floor (the commit-evidence pairing).
    protocol.seed_peer_connect_status_for_reactivation(PlayerHandle::new(1), Frame::new(9));
    protocol.arm_reactivation_floor(PlayerHandle::new(1), Frame::new(9));
    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(!status.disconnected);
    assert_eq!(status.last_frame, Frame::new(9));

    // A stale pre-attempt carrier (in flight at the sender's status flip)
    // re-delivers {disconnected, 4}: it must NOT re-stick the live slot.
    gossip_slot_one(&mut protocol, true, 4);
    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(
        !status.disconnected,
        "stale disconnected gossip below the reactivation floor must be ignored"
    );
    assert_eq!(status.last_frame, Frame::new(9));

    // A genuine post-reactivation re-drop at exactly the floor (freeze
    // frame F - 1 = 9, the instant-death minimum) IS adopted.
    gossip_slot_one(&mut protocol, true, 9);
    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(
        status.disconnected,
        "a genuine re-drop at/above the floor must still be adopted"
    );
    assert_eq!(status.last_frame, Frame::new(9));
}

/// The reactivation floor also protects the BOTH-disconnected convergence
/// arm: after a genuine post-reactivation re-drop, stale pre-attempt
/// convergence traffic (freeze frames below the floor) must not drag the
/// converged freeze frame below `F - 1`, while genuine convergence within
/// `>= F - 1` still wins.
#[cfg(feature = "hot-join")]
#[test]
fn merge_floor_blocks_stale_convergence_after_genuine_redrop() {
    let mut protocol = running_protocol_with_frame_zero();

    gossip_slot_one(&mut protocol, true, 4);
    // Committed reactivation at F = 10: seed + arm (the commit-evidence
    // pairing; the seed alone no longer arms — round-2 Finding 1).
    protocol.seed_peer_connect_status_for_reactivation(PlayerHandle::new(1), Frame::new(9));
    protocol.arm_reactivation_floor(PlayerHandle::new(1), Frame::new(9));

    // Genuine re-drop at 11, then genuine convergence down to 9 (>= floor).
    gossip_slot_one(&mut protocol, true, 11);
    assert_eq!(
        protocol
            .peer_connect_status(PlayerHandle::new(1))
            .last_frame,
        Frame::new(11)
    );
    gossip_slot_one(&mut protocol, true, 4); // stale pre-attempt convergence
    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(status.disconnected);
    assert_eq!(
        status.last_frame,
        Frame::new(11),
        "stale below-floor convergence traffic must not drag the re-drop freeze frame down"
    );
    gossip_slot_one(&mut protocol, true, 9); // genuine convergence at the floor
    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(status.disconnected);
    assert_eq!(status.last_frame, Frame::new(9));
}

/// Floor lifecycle at the merge level (session-33 round-2 review
/// Finding 1): a reactivation SEED alone — the pre-commit reopen's cache
/// un-stick — must NOT arm the floor. In an aborted world the mesh's
/// live convergence target is the genuine pre-attempt freeze
/// `f0 < F - 1`, exactly what an armed floor filters; a survivor whose
/// reopen armed it would never re-adopt the mesh's drop gossip after the
/// abort and would pin its confirmed frame at `F - 1` forever. Only the
/// explicit commit-evidence arm ([`UdpProtocol::arm_reactivation_floor`])
/// activates the filter.
#[cfg(feature = "hot-join")]
#[test]
fn merge_seed_without_floor_arm_adopts_genuine_drop_gossip() {
    let mut protocol = running_protocol_with_frame_zero();

    // Pre-attempt drop converges at f0 = 4; the slot reopens at F = 10
    // (seed {connected, 9}) but the attempt has NOT committed: no floor.
    gossip_slot_one(&mut protocol, true, 4);
    protocol.seed_peer_connect_status_for_reactivation(PlayerHandle::new(1), Frame::new(9));
    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(!status.disconnected);
    assert_eq!(status.last_frame, Frame::new(9));

    // The attempt aborts; the mesh keeps gossiping the genuine
    // pre-attempt state. With no commit evidence ever seen, the merge
    // must re-adopt it (re-converging the slot's mesh-agreed exclusion).
    gossip_slot_one(&mut protocol, true, 4);
    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(
        status.disconnected,
        "with no commit evidence, the seed alone must not filter genuine pre-attempt drop gossip"
    );
    assert_eq!(
        status.last_frame,
        Frame::new(4),
        "the genuine pre-attempt freeze frame is re-adopted verbatim"
    );
}

// --- F14 arbitration: connect-status gossip vs. the two on_input skips -----
//
// The contested finding (F14) claims `on_input` drops fresh disconnect gossip
// (`body.peer_connect_status`) when the decode-reference frame is missing,
// widening the N>=3 disconnect-convergence window. There are TWO early skips
// in `on_input` that bypass the connect-status merge:
//   1. gap-too-large early return (start_frame too far AHEAD of last_recv+1)
//   2. decode-reference-missing guard (`recv_inputs.get(decode_frame)` is None)
//
// These helpers + tests settle, from the real code:
//   (a) which branch a FRESH (newer) ahead-of-window gossip packet hits,
//   (b) whether the decode-guard-false branch is reachable carrying FRESH
//       gossip or only STALE (pruned-reference) gossip,
//   (c) whether skipped gossip is permanently lost or re-delivered by a later
//       decodable packet.
//
// The endpoint owns slot 0 (handle 0); slots 1 ("B") and 2 ("C") are remote.
// We drive the gossip for slot 2 ("C dropped"), mirroring the F14 scenario
// where B relays C's disconnect to A.

/// Build a synced, running 3-slot protocol (this endpoint owns slot 0; slots
/// 1 and 2 are remote). `recv_inputs` holds only the NULL seed.
fn running_protocol_three_slots() -> UdpProtocol<TestConfig> {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 3, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.event_queue.clear();
    protocol
}

/// Encode a single-frame input batch decoding against `reference_bytes`.
fn encode_one_frame(reference_bytes: &[u8], value: u32) -> Vec<u8> {
    let test_bytes = crate::network::codec::encode(&TestInput { inp: value }).unwrap();
    crate::network::compression::encode(reference_bytes, std::iter::once(&test_bytes))
}

// ---- floor-round (double-failure-relay connected-relay reorder fix) ----

/// FLOOR-ROUND acceptance: a `FloorReply` whose `round_seq` is strictly newer
/// than the latest accepted lands in the reorder-immune `round_floor` cache.
/// After a prune, a reply must POSTDATE the prune threshold to count as fresh.
#[test]
fn on_floor_reply_newer_seq_is_accepted_and_postdates_prune_to_be_fresh() {
    let mut protocol = running_protocol_three_slots();
    let slot2 = PlayerHandle::new(2);
    assert!(
        !protocol.floor_round_is_fresh(),
        "no reply yet -> not fresh"
    );
    assert_eq!(protocol.round_floor(slot2), Frame::NULL);

    // The observer issues a request (seq 1), then a prune snapshots the
    // threshold at 1 — a reply to request 1 is now PRE-prune (not fresh).
    protocol.send_floor_request(); // floor_request_seq = 1
    protocol.reset_floor_freshness(); // floor_prune_seq = 1
    protocol.on_floor_reply(&FloorReply {
        round_seq: 1,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(9)],
    });
    assert_eq!(
        protocol.round_floor(slot2),
        Frame::new(9),
        "the reply's floors are cached (latest-wins)"
    );
    assert!(
        !protocol.floor_round_is_fresh(),
        "a reply to a PRE-prune request (seq == threshold) is not post-prune fresh"
    );

    // The observer re-issues post-prune (seq 2); its reply IS fresh.
    protocol.send_floor_request(); // floor_request_seq = 2
    protocol.on_floor_reply(&FloorReply {
        round_seq: 2,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(4)],
    });
    assert!(
        protocol.floor_round_is_fresh(),
        "a reply to a POST-prune request (seq > threshold) marks the round fresh"
    );
    assert_eq!(protocol.round_floor(slot2), Frame::new(4));
}

#[test]
fn floor_round_serial_half_range_is_not_ordered() {
    let baseline = 1_u32;
    let candidate = baseline.wrapping_add(FLOOR_ROUND_SERIAL_HALF_RANGE);

    assert!(
        !floor_round_seq_is_newer(candidate, baseline),
        "an exact half-range distance is ambiguous, not newer"
    );
    assert!(
        !floor_round_seq_is_newer(baseline, candidate),
        "the reverse exact half-range distance is equally ambiguous"
    );
}

/// FLOOR-ROUND reorder rejection: a `FloorReply` whose `round_seq` is older
/// than (or equal to) the latest accepted is DROPPED — it neither overwrites
/// `round_floor` nor regresses the reply seq. This is what makes the reply
/// channel reorder-immune (the stale-first race the gossip cache could not
/// survive).
#[test]
fn on_floor_reply_stale_or_duplicate_seq_is_dropped() {
    let mut protocol = running_protocol_three_slots();
    let slot2 = PlayerHandle::new(2);

    // Issue five requests so replies up to seq 5 are solicited.
    for _ in 0..5 {
        protocol.send_floor_request();
    }

    // A fresh-LOW reply at seq 5 lands first (floor 4).
    protocol.on_floor_reply(&FloorReply {
        round_seq: 5,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(4)],
    });
    assert_eq!(protocol.round_floor(slot2), Frame::new(4));

    // A REORDERED stale-HIGH reply at an OLDER seq (3) must be dropped.
    protocol.on_floor_reply(&FloorReply {
        round_seq: 3,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(99)],
    });
    assert_eq!(
        protocol.round_floor(slot2),
        Frame::new(4),
        "an older-seq reply must NOT overwrite the round cache (reorder-immune)"
    );
    // A DUPLICATE at the same seq (5) is also dropped (no re-clobber).
    protocol.on_floor_reply(&FloorReply {
        round_seq: 5,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(77)],
    });
    assert_eq!(
        protocol.round_floor(slot2),
        Frame::new(4),
        "a duplicate-seq reply must NOT overwrite the round cache"
    );
}

/// FLOOR-ROUND solicitation guard: a `FloorReply` echoing a `round_seq` the
/// observer never issued (beyond `floor_request_seq`) is DROPPED. Without the
/// guard a forged/corrupt high seq would advance `floor_reply_seq` past every
/// legitimate future reply (a permanent round stall) AND spuriously flip the
/// round fresh — handing peer-controlled state into the floor cache.
#[test]
fn on_floor_reply_unsolicited_seq_is_dropped() {
    let mut protocol = running_protocol_three_slots();
    let slot2 = PlayerHandle::new(2);

    // The observer has issued exactly one request (seq 1).
    protocol.send_floor_request(); // floor_request_seq = 1

    // A reply echoing a never-issued seq (2 > 1) is forged/corrupt: drop it.
    protocol.on_floor_reply(&FloorReply {
        round_seq: 2,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(9)],
    });
    assert_eq!(
        protocol.round_floor(slot2),
        Frame::NULL,
        "an unsolicited reply must NOT write the floor cache"
    );
    assert!(
        !protocol.floor_round_is_fresh(),
        "an unsolicited reply must NOT advance the reply seq / flip freshness"
    );

    // A high pre-wrap serial is also unissued. Serial comparison alone
    // would call it older than request 1, so the bootstrap gate must reject
    // it explicitly while floor_reply_seq is still the zero sentinel.
    protocol.on_floor_reply(&FloorReply {
        round_seq: u32::MAX,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(99)],
    });
    assert_eq!(protocol.round_floor(slot2), Frame::NULL);

    // A legitimate reply to the request we DID issue (seq 1) still lands,
    // proving the unsolicited reply did not poison `floor_reply_seq`.
    protocol.on_floor_reply(&FloorReply {
        round_seq: 1,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(4)],
    });
    assert_eq!(
        protocol.round_floor(slot2),
        Frame::new(4),
        "the solicited reply lands after the unsolicited one was dropped"
    );
}

/// FLOOR-ROUND completeness guard: a `FloorReply` whose `floors` omits a slot
/// is DROPPED whole. Accepting it would RELEASE the `slot_round_incomplete`
/// hold (flip the round fresh) while the omitted slot kept reading a stale
/// prior round — re-opening the connected-relay over-confirmation the round
/// exists to prevent. A short reply must leave the cache and seq untouched.
#[test]
fn on_floor_reply_incomplete_floors_is_dropped() {
    let mut protocol = running_protocol_three_slots();
    let slot1 = PlayerHandle::new(1);
    let slot2 = PlayerHandle::new(2);

    // A complete reply (seq 1) seeds the cache for every slot.
    protocol.send_floor_request(); // floor_request_seq = 1
    protocol.on_floor_reply(&FloorReply {
        round_seq: 1,
        floors: vec![Frame::new(0), Frame::new(7), Frame::new(9)],
    });
    assert_eq!(protocol.round_floor(slot1), Frame::new(7));
    assert_eq!(protocol.round_floor(slot2), Frame::new(9));
    let seq_before = protocol.floor_reply_seq;

    // A newer, solicited, but SHORT reply (only 2 of 3 slots) is malformed.
    protocol.send_floor_request(); // floor_request_seq = 2
    protocol.on_floor_reply(&FloorReply {
        round_seq: 2,
        floors: vec![Frame::new(1), Frame::new(2)],
    });
    assert_eq!(
        protocol.round_floor(slot1),
        Frame::new(7),
        "a short reply must NOT partially overwrite the cache"
    );
    assert_eq!(
        protocol.round_floor(slot2),
        Frame::new(9),
        "the omitted slot must NOT be left reading a stale prior round"
    );
    assert_eq!(
        protocol.floor_reply_seq, seq_before,
        "a short reply must NOT advance the reply seq (no spurious freshness)"
    );

    // A complete reply at the same newer seq is accepted in full.
    protocol.on_floor_reply(&FloorReply {
        round_seq: 2,
        floors: vec![Frame::new(1), Frame::new(2), Frame::new(3)],
    });
    assert_eq!(protocol.round_floor(slot1), Frame::new(2));
    assert_eq!(protocol.round_floor(slot2), Frame::new(3));
}

/// #1047: each floor-round message the endpoint drops is counted in its
/// `PeerMetrics`: a superseded reply as routine reorder noise, and a malformed
/// or unsolicited message as a sign of an incompatible or misbehaving peer.
#[test]
fn floor_round_drops_are_counted_as_superseded_or_rejected() {
    let mut protocol = running_protocol_three_slots();
    let reply = |round_seq, floors: &[i32]| FloorReply {
        round_seq,
        floors: floors.iter().copied().map(Frame::new).collect(),
    };

    protocol.on_floor_request(&FloorRequest { round_seq: 0 });
    for _ in 0..3 {
        protocol.send_floor_request();
    }
    protocol.on_floor_reply(&reply(0, &[0, 0, 9])); // reserved round 0
    protocol.on_floor_reply(&reply(4, &[0, 0, 9])); // unsolicited: only 3 issued
    protocol.on_floor_reply(&reply(3, &[0, 0])); // incomplete
    protocol.on_floor_reply(&reply(3, &[0, 0, 4])); // accepted
    protocol.on_floor_reply(&reply(3, &[0, 0, 5])); // duplicate
    protocol.on_floor_reply(&reply(2, &[0, 0, 6])); // reordered, older
    let metrics = protocol.peer_metrics();
    assert_eq!(
        metrics.floor_messages_rejected, 4,
        "round 0 request, round 0 reply, unsolicited reply, incomplete reply"
    );
    assert_eq!(
        metrics.floor_replies_superseded, 2,
        "a duplicate and an older reply"
    );
    assert_eq!(protocol.round_floor(PlayerHandle::new(2)), Frame::new(4));
}

/// FLOOR-ROUND excess-entries tolerance: a complete-but-LONGER `floors` vector
/// (more entries than slots) is ACCEPTED, with only the first `num_players`
/// consumed and trailing entries ignored — the documented contract that keeps
/// the guard lenient on benign trailing data while strict on missing coverage.
#[test]
fn on_floor_reply_excess_floors_are_accepted_and_trailing_ignored() {
    let mut protocol = running_protocol_three_slots();
    let slot0 = PlayerHandle::new(0);
    let slot1 = PlayerHandle::new(1);
    let slot2 = PlayerHandle::new(2);

    protocol.send_floor_request(); // floor_request_seq = 1
                                   // Four entries for a three-slot protocol: the fourth is trailing junk.
    protocol.on_floor_reply(&FloorReply {
        round_seq: 1,
        floors: vec![Frame::new(1), Frame::new(2), Frame::new(3), Frame::new(999)],
    });
    assert_eq!(protocol.round_floor(slot0), Frame::new(1));
    assert_eq!(protocol.round_floor(slot1), Frame::new(2));
    assert_eq!(
        protocol.round_floor(slot2),
        Frame::new(3),
        "the trailing fourth entry must be ignored, not consumed into a slot"
    );
    assert_eq!(
        protocol.floor_reply_seq, 1,
        "an excess-but-complete reply is accepted (advances the reply seq)"
    );
}

/// FLOOR-ROUND request/reply plumbing: a received `FloorRequest` is recorded
/// (peek + drain), and answering with `send_floor_reply` queues a `FloorReply`
/// echoing the request's `round_seq` with the supplied floors.
#[test]
fn floor_request_is_recorded_and_answered_with_echoed_seq() {
    let mut protocol = running_protocol_three_slots();
    assert!(!protocol.has_pending_floor_request());

    protocol.on_floor_request(&FloorRequest { round_seq: 0 });
    assert!(
        !protocol.has_pending_floor_request(),
        "reserved serial zero must not enter the relay request queue"
    );
    protocol.on_floor_request(&FloorRequest { round_seq: 7 });
    assert!(protocol.has_pending_floor_request());
    assert_eq!(protocol.take_pending_floor_request(), Some(7));
    assert!(
        !protocol.has_pending_floor_request(),
        "draining clears the pending request"
    );

    protocol.send_queue.clear();
    protocol.send_floor_reply(7, &[Frame::new(0), Frame::new(0), Frame::new(4)]);
    let queued = protocol
        .send_queue
        .iter()
        .find_map(|msg| match &msg.body {
            MessageBody::FloorReply(reply) => Some(reply.clone()),
            _ => None,
        })
        .expect("a FloorReply must be queued");
    assert_eq!(
        queued.round_seq, 7,
        "the reply echoes the request's round_seq"
    );
    assert_eq!(
        queued.floors,
        vec![Frame::new(0), Frame::new(0), Frame::new(4)]
    );
}

/// FLOOR-ROUND highest-seq-wins: a reordered OLDER `FloorRequest` must NOT
/// clobber a higher undrained pending one (answering the stale round and
/// skipping the newer one), a newer seq DOES supersede an older pending one,
/// and a request into an empty pending slot is stored. Highest-seq-wins is
/// independent of arrival order.
#[test]
fn on_floor_request_older_round_seq_does_not_clobber_newer_pending() {
    let mut protocol = running_protocol_three_slots();
    assert!(!protocol.has_pending_floor_request());

    // A request into an EMPTY pending slot is stored.
    protocol.on_floor_request(&FloorRequest { round_seq: 5 });
    assert_eq!(
        protocol.pending_floor_request,
        Some(5),
        "a request into an empty pending slot is stored"
    );

    // A REORDERED older seq (3 < 5) must NOT clobber the higher pending one.
    protocol.on_floor_request(&FloorRequest { round_seq: 3 });
    assert_eq!(
        protocol.pending_floor_request,
        Some(5),
        "an older-seq request must NOT clobber a higher undrained pending one"
    );

    // An EQUAL seq is also not newer, so it leaves the pending one untouched.
    protocol.on_floor_request(&FloorRequest { round_seq: 5 });
    assert_eq!(
        protocol.pending_floor_request,
        Some(5),
        "an equal-seq request must NOT re-clobber the pending one"
    );

    // A strictly NEWER seq (8 > 5) DOES supersede the older pending one.
    protocol.on_floor_request(&FloorRequest { round_seq: 8 });
    assert_eq!(
        protocol.pending_floor_request,
        Some(8),
        "a newer-seq request supersedes an undrained older pending one"
    );
}

#[test]
fn floor_round_serial_wrap_accepts_post_wrap_reply_and_rejects_stale_pre_wrap_reply() {
    let mut protocol = running_protocol_three_slots();
    let slot2 = PlayerHandle::new(2);
    protocol.floor_request_seq = u32::MAX - 1;
    protocol.floor_reply_seq = u32::MAX - 1;
    protocol.floor_prune_seq = u32::MAX - 1;

    protocol.send_floor_request();
    assert_eq!(protocol.floor_request_seq, u32::MAX);
    protocol.on_floor_reply(&FloorReply {
        round_seq: u32::MAX,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(8)],
    });
    protocol.reset_floor_freshness();

    protocol.send_floor_request();
    assert_eq!(protocol.floor_request_seq, 1, "zero is a reserved serial");
    protocol.on_floor_reply(&FloorReply {
        round_seq: 1,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(4)],
    });
    assert!(protocol.floor_round_is_fresh());
    assert_eq!(protocol.round_floor(slot2), Frame::new(4));

    protocol.on_floor_reply(&FloorReply {
        round_seq: u32::MAX,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(99)],
    });
    assert_eq!(
        protocol.round_floor(slot2),
        Frame::new(4),
        "a reordered pre-wrap reply must not overwrite post-wrap state"
    );
}

/// #989: once a post-prune reply is accepted, the round stays fresh until the
/// next prune however many rounds follow. Rounds go out about once per frame,
/// so a relay that keeps answering passes half the u32 serial space after the
/// prune (about 414 days at 60 fps). Comparing every later poll against the
/// fixed prune serial then read the prune as newer than the latest reply: the
/// round flipped stale, the slot held, and the debug invariant checker
/// reported a Critical "prune seq exceeds request seq" on a healthy endpoint.
#[test]
fn floor_round_stays_fresh_past_half_the_serial_space_after_a_prune() {
    use crate::telemetry::{push_violation_observer, CollectingObserver, ViolationObserver};

    let observer = Arc::new(CollectingObserver::new());
    let _guard = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);
    let mut protocol = running_protocol_three_slots();
    let slot2 = PlayerHandle::new(2);
    protocol.send_floor_request();
    protocol.reset_floor_freshness();
    protocol.send_floor_request();
    let fresh_seq = protocol.floor_request_seq;
    protocol.on_floor_reply(&FloorReply {
        round_seq: fresh_seq,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(5)],
    });
    assert!(
        protocol.floor_round_is_fresh(),
        "the first post-prune reply"
    );

    // Model a relay that keeps answering for three quarters of the serial
    // space: each step stands for 2^30 issued and answered rounds, well inside
    // the half range, so every reply is accepted in serial order.
    let mut floor = 5;
    for _ in 0..3 {
        let mut next = protocol.floor_request_seq.wrapping_add(1 << 30);
        if next == 0 {
            next = 1;
        }
        protocol.floor_request_seq = next;
        floor += 1;
        protocol.on_floor_reply(&FloorReply {
            round_seq: next,
            floors: vec![Frame::new(0), Frame::new(0), Frame::new(floor)],
        });
        assert_eq!(protocol.floor_reply_seq, next, "the reply is accepted");
        assert_eq!(protocol.round_floor(slot2), Frame::new(floor));
        assert!(
            protocol.floor_round_is_fresh(),
            "an answering relay must stay fresh {} rounds after the prune",
            next.wrapping_sub(protocol.floor_prune_seq)
        );
    }
    assert!(
        observer.violations().is_empty(),
        "a healthy long-running endpoint must not report invariant drift: {:?}",
        observer.violations()
    );

    // The next prune still resets freshness, and only a reply to a request
    // issued after it restores it.
    let before_prune = protocol.floor_request_seq;
    protocol.reset_floor_freshness();
    assert!(!protocol.floor_round_is_fresh());
    protocol.send_floor_request();
    protocol.on_floor_reply(&FloorReply {
        round_seq: protocol.floor_request_seq,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(floor)],
    });
    assert!(protocol.floor_round_is_fresh());
    assert_ne!(protocol.floor_reply_seq, before_prune);
}

/// #989 review: the recomputed freshness could also fail OPEN. A relay that
/// went silent for more than half the serial space and was then pruned read
/// as fresh, because its last (pre-prune) reply serial compared as newer than
/// the wrapped prune baseline, so the slot hold released on a pre-prune
/// floor. The latch is cleared by every prune, so only a reply accepted after
/// it can make the round fresh.
#[test]
fn prune_after_a_long_silent_relay_is_never_fresh() {
    let mut protocol = running_protocol_three_slots();
    protocol.send_floor_request();
    protocol.on_floor_reply(&FloorReply {
        round_seq: protocol.floor_request_seq,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(5)],
    });
    assert!(protocol.floor_round_is_fresh());

    // The relay stops answering while requests run on for more than half the
    // serial space; then a peer is pruned.
    protocol.floor_request_seq = protocol.floor_request_seq.wrapping_add((1 << 31) + 10);
    protocol.reset_floor_freshness();

    assert!(
        !protocol.floor_round_is_fresh(),
        "a prune must leave the round stale until a post-prune reply is accepted"
    );
}

#[cfg(any(debug_assertions, feature = "paranoid"))]
#[test]
fn floor_round_invariant_checker_reports_fresh_without_a_reply() {
    use crate::telemetry::{
        push_violation_observer, CollectingObserver, ViolationKind, ViolationObserver,
    };

    let mut protocol = running_protocol_three_slots();
    protocol.floor_round_fresh = true;
    let observer = Arc::new(CollectingObserver::new());
    let _guard = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);

    protocol.check_floor_round_invariants();

    let violations = observer.violations_of_kind(ViolationKind::Invariant);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert!(violations[0]
        .message
        .contains("fresh without an accepted reply"));
}

#[test]
fn pending_floor_request_uses_serial_order_across_wrap() {
    let mut protocol = running_protocol_three_slots();
    protocol.on_floor_request(&FloorRequest {
        round_seq: u32::MAX,
    });
    protocol.on_floor_request(&FloorRequest { round_seq: 1 });
    protocol.on_floor_request(&FloorRequest {
        round_seq: u32::MAX,
    });
    assert_eq!(protocol.take_pending_floor_request(), Some(1));
}

/// FLOOR-ROUND test-helper consistency: `set_round_floor_for_tests` must
/// leave the request seq consistent with the marked-fresh reply seq (it
/// bumps `floor_request_seq` to at least `floor_reply_seq`), so the endpoint
/// is NOT poisoned — a SUBSEQUENT real `on_floor_reply` to a freshly-issued
/// request can still be accepted. Before the fix the helper set
/// `floor_reply_seq = 1` while leaving `floor_request_seq = 0`, making the
/// solicitation guard (`> floor_reply_seq` AND `<= floor_request_seq`)
/// permanently unsatisfiable.
#[test]
fn set_round_floor_for_tests_leaves_request_seq_consistent_for_later_reply() {
    let mut protocol = running_protocol_three_slots();
    let slot2 = PlayerHandle::new(2);

    // Seed a known post-prune-fresh round via the helper.
    protocol.set_round_floor_for_tests(slot2, Frame::new(9));
    assert_eq!(protocol.round_floor(slot2), Frame::new(9));
    assert!(
        protocol.floor_round_is_fresh(),
        "the helper marks the round post-prune fresh"
    );
    // The headline post-condition: reply is not newer than request.
    assert!(
        !floor_round_seq_is_newer(protocol.floor_reply_seq, protocol.floor_request_seq),
        "helper must not leave reply seq {} newer than request seq {} (poisoned endpoint)",
        protocol.floor_reply_seq,
        protocol.floor_request_seq
    );

    // Now drive a REAL request/reply: a fresh request bumps the request seq
    // strictly above the reply seq, and a reply at that new seq is accepted.
    protocol.send_floor_request();
    let new_seq = protocol.floor_request_seq;
    assert!(
        floor_round_seq_is_newer(new_seq, protocol.floor_reply_seq),
        "a freshly-issued request seq must be newer than the prior reply seq"
    );
    protocol.on_floor_reply(&FloorReply {
        round_seq: new_seq,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(4)],
    });
    assert_eq!(
        protocol.round_floor(slot2),
        Frame::new(4),
        "a later real reply is still accepted: the endpoint was not poisoned"
    );
    assert_eq!(
        protocol.floor_reply_seq, new_seq,
        "the later real reply advanced the reply seq (it was not dropped)"
    );
}

/// FLOOR-ROUND seq invariant holds across a mixed send/reply/prune sequence:
/// reply and prune serials must not be newer than the request serial after
/// every step. Exercises the invariant
/// the `check_floor_round_invariants` guard protects against a real
/// operation mix rather than a single mutation. Unlike the two tests above
/// this is a forward-looking regression guard (it passes against the
/// pre-fix code too); its job is to catch any FUTURE change that lets the
/// monotonic seq relations drift on the send/reply/prune paths.
#[test]
fn floor_round_seq_invariant_holds_across_send_reply_prune_sequence() {
    let mut protocol = running_protocol_three_slots();

    #[track_caller]
    fn assert_seq_invariant(protocol: &UdpProtocol<TestConfig>, step: &str) {
        assert!(
            !floor_round_seq_is_newer(protocol.floor_reply_seq, protocol.floor_request_seq),
            "{step}: reply seq {} must not be newer than request seq {}",
            protocol.floor_reply_seq,
            protocol.floor_request_seq
        );
        assert!(
            !floor_round_seq_is_newer(protocol.floor_prune_seq, protocol.floor_request_seq),
            "{step}: prune seq {} must not be newer than request seq {}",
            protocol.floor_prune_seq,
            protocol.floor_request_seq
        );
    }

    assert_seq_invariant(&protocol, "initial");

    // Issue two requests, prune (snapshots request seq), then accept replies
    // for both an in-window and the latest seq, interleaving another prune.
    protocol.send_floor_request(); // request_seq = 1
    assert_seq_invariant(&protocol, "after first request");
    protocol.send_floor_request(); // request_seq = 2
    assert_seq_invariant(&protocol, "after second request");
    protocol.reset_floor_freshness(); // prune_seq = 2
    assert_seq_invariant(&protocol, "after prune");

    protocol.send_floor_request(); // request_seq = 3
    protocol.on_floor_reply(&FloorReply {
        round_seq: 3,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(7)],
    });
    assert_seq_invariant(&protocol, "after accepted reply");

    // A dropped (unsolicited) reply must not perturb the invariant either.
    protocol.on_floor_reply(&FloorReply {
        round_seq: 99,
        floors: vec![Frame::new(0), Frame::new(0), Frame::new(1)],
    });
    assert_seq_invariant(&protocol, "after dropped unsolicited reply");

    protocol.reset_floor_freshness(); // prune_seq = 3
    assert_seq_invariant(&protocol, "after second prune");
    assert_eq!(
        protocol.round_floor(PlayerHandle::new(2)),
        Frame::new(7),
        "the only accepted reply's floor is cached"
    );
}

#[cfg(any(debug_assertions, feature = "paranoid"))]
#[test]
fn floor_round_invariant_checker_reports_invalid_serial_state() {
    use crate::telemetry::{
        push_violation_observer, CollectingObserver, ViolationKind, ViolationObserver,
        ViolationSeverity,
    };

    let mut protocol = running_protocol_three_slots();
    protocol.floor_request_seq = 1;
    protocol.floor_reply_seq = 2;
    let observer = Arc::new(CollectingObserver::new());
    let _guard = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);

    protocol.check_floor_round_invariants();

    let violations = observer.violations();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].severity, ViolationSeverity::Critical);
    assert_eq!(violations[0].kind, ViolationKind::Invariant);
    assert!(violations[0]
        .message
        .contains("floor reply seq 2 exceeds request seq 1"));
}

/// `detect_fold_exit` returns `true` once for each time the endpoint leaves the
/// fold, here by stopping.
#[test]
fn detect_fold_exit_fires_once_on_running_to_pruned_edge() {
    let mut protocol = running_protocol_three_slots();
    assert!(protocol.is_running());

    // First call records "was running" (no prior state) -> no edge yet.
    assert!(!protocol.detect_fold_exit(false), "still running: no prune");
    assert!(!protocol.detect_fold_exit(false), "still running: no prune");

    protocol.disconnect();
    assert!(
        protocol.detect_fold_exit(false),
        "running -> pruned edge fires once"
    );
    assert!(
        !protocol.detect_fold_exit(false),
        "the edge does not re-fire while it stays pruned"
    );
}

/// #1167: reserving a running endpoint's slot takes it out of the fold too.
#[test]
fn detect_fold_exit_fires_once_when_a_running_endpoint_is_reserved() {
    let mut protocol = running_protocol_three_slots();
    assert!(!protocol.detect_fold_exit(false));
    assert!(protocol.detect_fold_exit(true));
    assert!(!protocol.detect_fold_exit(true));
    protocol.disconnect();
    assert!(!protocol.detect_fold_exit(true), "it had already left");
}

/// #1167: a rebuild between two checks must not hide that the endpoint left.
#[cfg(feature = "hot-join")]
#[test]
fn detect_fold_exit_fires_after_a_rearm_of_a_folded_endpoint() {
    let mut protocol = running_protocol_three_slots();
    assert!(!protocol.detect_fold_exit(false));
    protocol.rearm_for_rejoin().expect("re-arm");
    assert!(protocol.detect_fold_exit(false));
    assert!(!protocol.detect_fold_exit(false));
}

/// Connect-status vector for [slot0 connected, slot1 connected, slot2 X].
fn status_slot2(disconnected: bool, last_frame: i32) -> Vec<ConnectionStatus> {
    vec![
        ConnectionStatus::default(),
        ConnectionStatus::default(),
        ConnectionStatus {
            disconnected,
            last_frame: Frame::new(last_frame),
            epoch: 0,
        },
    ]
}

// (a) REACHABILITY: a FRESH gossip packet whose `start_frame` is too far AHEAD
//     of the window takes the GAP-TOO-LARGE early return (line ~1472), NOT the
//     decode-reference-missing guard. This pins WHICH branch the finding's
//     "fresh packet, missing intermediate frames" case actually hits, and is
//     the regression guard for the F14 hoist: the connect-status merge now
//     runs BEFORE that return, so C's fresh disconnect gossip is applied even
//     though the packet's inputs are dropped (no decode reference for them).
//     Inputs are still NOT staged (gap too large), proving only the gossip —
//     not the undecodable inputs — is processed.
#[test]
fn on_input_fresh_gossip_too_far_ahead_merges_before_gap_return() {
    let mut protocol = running_protocol_three_slots();

    // We have received slot inputs up through frame 2 (contiguous run).
    let bytes = vec![0u8; 4];
    for f in 0..=2 {
        protocol.recv_inputs.insert(
            Frame::new(f),
            InputBytes {
                frame: Frame::new(f),
                bytes: bytes.clone(),
            },
        );
    }
    assert_eq!(protocol.last_recv_frame(), Frame::new(2));

    // A packet for start_frame 10 (far ahead of last_recv+1 = 3) carries FRESH
    // "C disconnected @ 5" gossip. This is the finding's "fresh packet, missing
    // intermediate frames" shape.
    let keys_before: Vec<Frame> = protocol.recv_inputs.keys().copied().collect();
    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::new(10),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: encode_one_frame(&bytes, 99),
        peer_connect_status: status_slot2(true, 5),
    });

    // POST-HOIST: slot 2's drop gossip is applied even though the packet's
    // inputs were dropped by the gap-too-large branch. (Pre-hoist this stayed
    // `ConnectionStatus::default()`.)
    let status = protocol.peer_connect_status(PlayerHandle::new(2));
    assert!(
        status.disconnected,
        "fresh gossip is merged before the gap-too-large return (F14 hoist)"
    );
    assert_eq!(status.last_frame, Frame::new(5));
    // The undecodable inputs are NOT staged: the gap branch still drops them.
    let keys_after: Vec<Frame> = protocol.recv_inputs.keys().copied().collect();
    assert_eq!(
        keys_after, keys_before,
        "gap-too-large packet stages no inputs; only gossip is processed"
    );
}

// (b) REACHABILITY: the decode-reference-missing guard (line ~1492 false) is
//     reachable ONLY for STALE packets whose `start_frame - 1` was already
//     PRUNED (a fresh in-window packet's reference is present, so it decodes;
//     a fresh too-far-ahead packet takes the gap branch in (a) instead).
//     `recv_inputs` keys are a contiguous run up to last_recv, so the only way
//     `start_frame - 1 <= last_recv` is missing is via pruning below
//     `last_recv - history_frames`. POST-HOIST, even that stale packet's
//     (loss/reorder-safe) gossip is merged, while its redundant inputs remain
//     un-staged.
#[test]
fn on_input_decode_guard_false_only_for_stale_pruned_reference() {
    let mut protocol = running_protocol_three_slots();

    // Simulate a long-running session: only a HIGH contiguous tail survives
    // pruning. history_frames = input_history_multiplier(2) * max_prediction(8)
    // = 16, so frames below last_recv(100) - 16 = 84 are pruned. We keep just
    // frame 100 (and the NULL seed is irrelevant once last_recv != NULL).
    let bytes = vec![0u8; 4];
    protocol.recv_inputs.insert(
        Frame::new(100),
        InputBytes {
            frame: Frame::new(100),
            bytes: bytes.clone(),
        },
    );
    assert_eq!(protocol.last_recv_frame(), Frame::new(100));
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![0; 12],
    });

    // A STALE retransmission for start_frame 50 (decode ref = frame 49, long
    // pruned). It passes the gap-too-large check (50 <= 100 + 1) but the
    // decode reference is missing -> decode-guard-false branch. It carries the
    // sender's CURRENT gossip ("C disconnected @ 49").
    let stale = Input {
        fingerprint: None,
        start_frame: Frame::new(50),
        ack_frame: Frame::new(0),
        blank_reference: false,
        bytes: encode_one_frame(&bytes, 1),
        peer_connect_status: status_slot2(true, 49),
    };
    let keys_before: Vec<Frame> = protocol.recv_inputs.keys().copied().collect();
    protocol.send_queue.clear();
    protocol.on_input(&stale);

    // POST-HOIST: the gossip is merged even though inputs can't be decoded.
    // (Pre-hoist the entire body was skipped at the decode guard, leaving
    // `ConnectionStatus::default()`.)
    let status = protocol.peer_connect_status(PlayerHandle::new(2));
    assert!(
        status.disconnected,
        "stale-reference packet's gossip is merged post-hoist"
    );
    assert_eq!(status.last_frame, Frame::new(49));
    // No inputs were staged (decode still gated; stale frames are redundant).
    let keys_after: Vec<Frame> = protocol.recv_inputs.keys().copied().collect();
    assert_eq!(keys_after, keys_before, "stale packet stages nothing");
    // The re-ack goes out at once (#1035): this sender is retrying because
    // our earlier acks were lost, so waiting for an Input to carry it would
    // leave its new frames undecodable for longer.
    assert!(
        !protocol.input_ack_owed,
        "a stale retransmission with a pruned reference is re-acked at once"
    );
    assert!(matches!(
            protocol.send_queue.back().map(|message| &message.body),
            Some(MessageBody::InputAck(InputAck { ack_frame })) if *ack_frame == Frame::new(100)
        ), "a stale retransmission with a pruned reference must re-ack the contiguous receive high-water");
    assert!(
        protocol.pending_output.is_empty(),
        "the packet's independent piggyback ACK must drain local pending output"
    );

    // End-to-end half of the lost-ACK recovery: route the emitted
    // cumulative ACK back to a sender still retaining the stale 50..=100
    // batch. One retry must drain the whole already-received prefix.
    let mut sender = running_protocol_three_slots();
    for frame in 50..=100 {
        sender.pending_output.push_back(InputBytes {
            frame: Frame::new(frame),
            bytes: vec![0; 4],
        });
    }
    let ack = match &protocol.send_queue.back().expect("re-ack queued").body {
        MessageBody::InputAck(ack) => *ack,
        other => panic!("expected cumulative InputAck, got {other:?}"),
    };
    sender.on_input_ack(ack);
    assert!(
        sender.pending_output.is_empty(),
        "retry re-ack must release the sender's stale pending front"
    );
}

// (c) The COMMON case the finding's literal target conflates: a packet with a
//     LOW (oldest-unacked) start_frame still carries the sender's CURRENT
//     (fresh) gossip. As long as its decode reference is NOT pruned (the
//     normal steady state, where the reference is within the history window),
//     the packet decodes and the fresh gossip is applied. This shows a low
//     start_frame does NOT imply skipped gossip even before the hoist.
#[test]
fn on_input_low_start_frame_with_present_reference_applies_fresh_gossip() {
    let mut protocol = running_protocol_three_slots();

    // Contiguous received run 0..=5; reference for start_frame 3 is frame 2,
    // which is present (within the history window).
    let bytes = vec![0u8; 4];
    for f in 0..=5 {
        protocol.recv_inputs.insert(
            Frame::new(f),
            InputBytes {
                frame: Frame::new(f),
                bytes: bytes.clone(),
            },
        );
    }
    assert_eq!(protocol.last_recv_frame(), Frame::new(5));

    // Oldest-unacked retransmission: start_frame 3 (ref frame 2 present),
    // carrying FRESH "C disconnected @ 4" gossip. Decodes -> merge runs.
    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::new(3),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: encode_one_frame(&bytes, 42),
        peer_connect_status: status_slot2(true, 4),
    });

    let status = protocol.peer_connect_status(PlayerHandle::new(2));
    assert!(
        status.disconnected,
        "fresh gossip on a low start_frame with present reference is applied"
    );
    assert_eq!(status.last_frame, Frame::new(4));
}

// (d) SAFETY of the hoist: applying the merge from an undecodable/stale packet
//     must NOT regress an already-converged freeze frame. Converge C's freeze
//     to 4 via a decodable packet, then deliver a STALE (pruned-reference)
//     packet that re-asserts the higher pre-convergence freeze (8). The merge's
//     both-disconnected `min` rule must keep C frozen at 4 — the same
//     stale-safety the in-decode merge guaranteed, now proven on the
//     undecodable path too.
#[test]
fn on_input_hoisted_merge_does_not_un_converge_freeze_from_stale_packet() {
    let mut protocol = running_protocol_three_slots();

    let bytes = vec![0u8; 4];
    // Decodable packet converges C's freeze frame to 4.
    protocol.recv_inputs.insert(
        Frame::new(0),
        InputBytes {
            frame: Frame::new(0),
            bytes: bytes.clone(),
        },
    );
    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::new(1),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: encode_one_frame(&bytes, 1),
        peer_connect_status: status_slot2(true, 4),
    });
    assert_eq!(
        protocol
            .peer_connect_status(PlayerHandle::new(2))
            .last_frame,
        Frame::new(4)
    );

    // Advance last_recv far enough that frame 49 is pruned, then deliver a
    // STALE packet (start_frame 50, ref 49 missing) re-asserting freeze @ 8.
    protocol.recv_inputs.insert(
        Frame::new(100),
        InputBytes {
            frame: Frame::new(100),
            bytes: bytes.clone(),
        },
    );
    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::new(50),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: encode_one_frame(&bytes, 2),
        peer_connect_status: status_slot2(true, 8),
    });

    // The stale higher freeze must NOT un-converge us: min(4, 8) == 4.
    let status = protocol.peer_connect_status(PlayerHandle::new(2));
    assert!(status.disconnected);
    assert_eq!(
        status.last_frame,
        Frame::new(4),
        "hoisted merge from a stale packet must not re-raise a converged freeze"
    );
}

#[test]
fn send_input_when_not_running_does_nothing() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    // Protocol is in Initializing state

    let inputs = BTreeMap::new();
    let connect_status = vec![ConnectionStatus::default(); 2];

    protocol.send_input(&inputs, &connect_status);

    // Should not queue any messages
    assert!(
        protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be empty"
    );
    assert!(
        protocol.pending_output.is_empty(),
        "protocol.pending_output is expected to be empty"
    );
}

// ==========================================
// Quality Report Tests
// ==========================================

#[test]
#[allow(clippy::wildcard_enum_match_arm)]
fn quality_report_triggers_reply() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete sync
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }
    protocol.send_queue.clear();

    let report = QualityReport {
        frame_advantage: 5,
        ping: 12345,
    };
    protocol.on_quality_report(&report);

    assert_eq!(protocol.remote_frame_advantage, 5);

    // Should have queued a quality reply
    assert_eq!(protocol.send_queue.len(), 1);
    let msg = protocol.send_queue.front().unwrap();
    match &msg.body {
        MessageBody::QualityReply(reply) => {
            assert_eq!(reply.pong, 12345);
        },
        _ => panic!("Expected QualityReply message"),
    }
}

// ==========================================
// Checksum Report Tests
// ==========================================

#[test]
fn checksum_report_stored_with_desync_detection_off() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    let report = ChecksumReport {
        frame: Frame::new(100),
        checksum: 0xDEADBEEF,
        basis_token: 0x1122_3344_5566_7788,
    };
    protocol.on_checksum_report(&report);

    // Should still store it (with a warning, but we can't test that here)
    assert_eq!(
        protocol.pending_checksums.get(&Frame::new(100)),
        Some(&0xDEADBEEF)
    );
    assert_eq!(
        protocol.pending_checksum_basis_token(Frame::new(100)),
        0x1122_3344_5566_7788,
        "the peer's basis token must survive alongside its checksum"
    );
}

#[test]
fn checksum_report_limits_history_size() {
    let protocol_config = ProtocolConfig::default();
    let max_history = protocol_config.max_checksum_history;

    let mut protocol: UdpProtocol<TestConfig> = UdpProtocol::new(
        vec![PlayerHandle::new(0)],
        test_addr(),
        2,
        1,
        PredictionWindow::new(8),
        crate::input_queue::INPUT_QUEUE_LENGTH,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::On { interval: 1 },
        SyncConfig::default(),
        protocol_config,
        TimeSyncConfig::default(),
    )
    .expect("Failed to create test protocol");

    // Add more than max_checksum_history checksums
    for frame in 0..(max_history as i32 + 10) {
        let report = ChecksumReport {
            frame: Frame::new(frame),
            checksum: frame as u128,
            basis_token: frame as u64,
        };
        protocol.on_checksum_report(&report);
    }

    // Should have limited to max_checksum_history
    assert!(protocol.pending_checksums.len() <= max_history);

    // Oldest frames should be removed
    let max_frame = Frame::new(max_history as i32 + 9);
    assert!(protocol.pending_checksums.contains_key(&max_frame));
    // Old frames should be gone
    assert!(!protocol.pending_checksums.contains_key(&Frame::new(0)));
    assert_eq!(
        protocol
            .pending_checksum_basis_tokens
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        protocol
            .pending_checksums
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        "the basis-token map must prune to exactly the same frames"
    );
    assert_eq!(
        protocol.pending_checksum_basis_token(max_frame),
        max_frame.as_i32() as u64
    );
}

#[test]
fn checksum_history_retention_drops_everything_below_the_window() {
    let protocol_config = ProtocolConfig {
        max_checksum_history: 2,
        ..ProtocolConfig::default()
    };
    let mut protocol: UdpProtocol<TestConfig> = UdpProtocol::new(
        vec![PlayerHandle::new(0)],
        test_addr(),
        2,
        1,
        PredictionWindow::new(8),
        crate::input_queue::INPUT_QUEUE_LENGTH,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::On { interval: 100 },
        SyncConfig::default(),
        protocol_config,
        TimeSyncConfig::default(),
    )
    .expect("Failed to create test protocol");

    for frame in [0_i32, 50] {
        protocol.on_checksum_report(&ChecksumReport {
            frame: Frame::new(frame),
            checksum: frame as u128,
            basis_token: frame as u64,
        });
    }
    assert_eq!(protocol.pending_checksums.len(), 2);

    // A far-ahead report at the cap must retain only the configured window
    // around frame 500, not merely pop one lowest entry.
    protocol.on_checksum_report(&ChecksumReport {
        frame: Frame::new(500),
        checksum: 500,
        basis_token: 500,
    });

    assert_eq!(
        protocol
            .pending_checksums
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        vec![Frame::new(500)],
        "entries below frame 500 - 100 must be dropped before insertion"
    );
    assert_eq!(
        protocol
            .pending_checksum_basis_tokens
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        vec![Frame::new(500)],
        "the basis-token map must drop the same out-of-window entries"
    );
}

/// #939: while our slot is connected at a peer, it cannot checksum a frame
/// past our own input for it. With a known sent-input horizon, one far-future
/// report must not evict the pending reports we can compare, and it is the
/// entry evicted at the cap. Covers both horizon sources: the newest unacked
/// input, and the last acked input when nothing is pending.
#[test]
fn far_future_checksum_report_does_not_evict_comparable_reports() {
    for horizon_in_pending_output in [false, true] {
        let max_history = 4;
        let protocol_config = ProtocolConfig {
            max_checksum_history: max_history,
            ..ProtocolConfig::default()
        };
        let mut protocol: UdpProtocol<TestConfig> = UdpProtocol::new(
            vec![PlayerHandle::new(0)],
            test_addr(),
            2,
            1,
            PredictionWindow::new(8),
            crate::input_queue::INPUT_QUEUE_LENGTH,
            Duration::from_secs(5),
            Duration::from_secs(3),
            60,
            DesyncDetection::On { interval: 10 },
            SyncConfig::default(),
            protocol_config,
            TimeSyncConfig::default(),
        )
        .expect("Failed to create test protocol");
        // We have sent this peer our inputs through frame 90, so the retention
        // window (span (4 - 1) * 10) around the horizon keeps frames 60..=90.
        if horizon_in_pending_output {
            protocol.seed_last_acked_input_frame_for_tests(Frame::new(80));
            protocol.pending_output.push_back(InputBytes {
                frame: Frame::new(90),
                bytes: vec![0],
            });
        } else {
            protocol.seed_last_acked_input_frame_for_tests(Frame::new(90));
        }

        let legitimate = [
            Frame::new(60),
            Frame::new(70),
            Frame::new(80),
            Frame::new(90),
        ];
        for frame in legitimate {
            protocol.on_checksum_report(&ChecksumReport {
                frame,
                checksum: 1,
                basis_token: 0,
            });
        }
        assert_eq!(protocol.pending_checksums.len(), max_history);

        protocol.on_checksum_report(&ChecksumReport {
            frame: Frame::new(i32::MAX),
            checksum: 2,
            basis_token: 0,
        });

        assert_eq!(
            protocol
                .pending_checksums
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            legitimate.to_vec(),
            "pending horizon {horizon_in_pending_output}: the comparable reports must stay; \
             the far-future one is evicted"
        );
        assert_eq!(
            protocol
                .pending_checksum_basis_tokens
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            legitimate.to_vec(),
            "pending horizon {horizon_in_pending_output}: the basis-token map must evict the \
             same entry"
        );
    }
}

#[test]
fn checksum_history_stays_bounded_for_descending_frame_reports() {
    // `frame` is peer-chosen, so the retention bound must not depend on
    // reports arriving in ascending order. A descending stream must still
    // keep the map at the configured cap.
    for desync_detection in [DesyncDetection::On { interval: 1 }, DesyncDetection::Off] {
        for max_history in [1usize, 8] {
            let protocol_config = ProtocolConfig {
                max_checksum_history: max_history,
                ..ProtocolConfig::default()
            };
            let mut protocol: UdpProtocol<TestConfig> = UdpProtocol::new(
                vec![PlayerHandle::new(0)],
                test_addr(),
                2,
                1,
                PredictionWindow::new(8),
                crate::input_queue::INPUT_QUEUE_LENGTH,
                Duration::from_secs(5),
                Duration::from_secs(3),
                60,
                desync_detection,
                SyncConfig::default(),
                protocol_config,
                TimeSyncConfig::default(),
            )
            .expect("Failed to create test protocol");

            for offset in 0..64 {
                protocol.on_checksum_report(&ChecksumReport {
                    frame: Frame::new(1_000_000 - offset),
                    checksum: offset as u128,
                    basis_token: offset as u64,
                });
            }

            assert_eq!(
                protocol.pending_checksums.len(),
                max_history,
                "descending reports must saturate, not exceed, the checksum cap \
                     with {desync_detection:?} and max_history {max_history}"
            );
            assert!(
                protocol
                    .pending_checksums
                    .contains_key(&Frame::new(1_000_000)),
                "the highest reported frame should survive the count bound"
            );
            assert_eq!(
                protocol.pending_checksum_basis_tokens.len(),
                max_history,
                "the basis-token map must saturate with the checksum map"
            );
            assert_eq!(
                protocol.pending_checksum_basis_token(Frame::new(1_000_000)),
                0,
                "the highest frame's basis token must survive with its checksum"
            );
        }
    }
}

// ==========================================
// Network Stats Tests
// ==========================================

#[test]
fn network_stats_returns_error_when_not_synchronized() {
    let protocol: UdpProtocol<TestConfig> = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    let result = protocol.network_stats();
    assert!(matches!(result, Err(FortressError::NotSynchronized)));
}

#[test]
fn network_stats_returns_error_when_no_time_elapsed() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete sync
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }

    // Stats start time is set during synchronize(), so with 0 seconds elapsed
    // it should return an error
    let result = protocol.network_stats();
    // This will likely fail because no time has passed
    // The actual behavior depends on timing
    assert!(result.is_ok() || matches!(result, Err(FortressError::NotSynchronized)));
}

/// Every field comes from its own source.
#[test]
fn network_stats_reports_the_endpoint_values() {
    let (config, clock) = mutable_clock_config();
    let mut protocol = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.state = ProtocolState::Running;
    advance_test_clock(&clock, Duration::from_secs(2));
    protocol.round_trip_time = 42;
    protocol.local_frame_advantage = 3;
    protocol.remote_frame_advantage = -5;
    protocol.bytes_sent = 10_000;
    protocol.packets_sent = 0;
    for frame in 0..4 {
        protocol.pending_output.push_back(InputBytes {
            frame: Frame::new(frame),
            bytes: vec![0; 4],
        });
    }

    assert_eq!(
        protocol.network_stats(),
        Ok(NetworkStats {
            send_queue_len: 4,
            ping: 42,
            // 10,000 bytes over 2 seconds.
            kbps_sent: 40,
            local_frames_behind: 3,
            remote_frames_behind: -5,
        })
    );
}

// ==========================================
// Peer Metrics Tests (M2 §5.2)
// ==========================================

fn input_body_with_message_len<T: Config>(
    protocol: &UdpProtocol<T>,
    target_len: usize,
) -> MessageBody {
    let mut input = Input {
        fingerprint: None,
        peer_connect_status: Vec::new(),
        start_frame: Frame::new(0),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: Vec::new(),
    };
    let base_len = Message {
        header: MessageHeader::new(protocol.conn_id),
        body: MessageBody::Input(input.clone()),
    }
    .encoded_len();
    // The length of 128 or more bytes takes one byte more than the empty list's.
    // alloc-bound: test fixture uses a width derived from the bounded protocol input configuration.
    input.bytes = vec![0; target_len.checked_sub(base_len + 1).unwrap()];
    let body = MessageBody::Input(input);
    assert_eq!(
        Message {
            header: MessageHeader::new(protocol.conn_id),
            body: body.clone(),
        }
        .encoded_len(),
        target_len
    );
    body
}

#[test]
fn mtu_guard_counts_inclusive_boundaries_and_diagnoses_once() {
    use crate::telemetry::{
        push_violation_observer, CollectingObserver, ViolationKind, ViolationObserver,
        ViolationSeverity,
    };

    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    let observer = Arc::new(CollectingObserver::new());
    let _guard = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);

    for len in [1199, 1200, 1471, 1472] {
        protocol.queue_message(input_body_with_message_len(&protocol, len));
    }

    let metrics = protocol.peer_metrics();
    assert_eq!(metrics.portability_risk_messages_sent, 3);
    assert_eq!(metrics.fragmentation_risk_messages_sent, 1);
    let diagnostics = observer.violations();
    let portability: Vec<_> = diagnostics
        .iter()
        .filter(|violation| {
            violation
                .message
                .contains("portable datagram payload budget")
        })
        .collect();
    let fragmentation: Vec<_> = diagnostics
        .iter()
        .filter(|violation| violation.message.contains("fragmentation boundary"))
        .collect();
    assert_eq!(portability.len(), 1);
    assert_eq!(portability[0].severity, ViolationSeverity::Warning);
    assert_eq!(portability[0].kind, ViolationKind::NetworkProtocol);
    assert!(portability[0].message.contains("encoded_bytes=1200"));
    assert!(portability[0].message.contains("threshold=1200"));
    assert_eq!(fragmentation.len(), 1);
    assert_eq!(fragmentation[0].severity, ViolationSeverity::Error);
    assert_eq!(fragmentation[0].kind, ViolationKind::NetworkProtocol);
    assert!(fragmentation[0].message.contains("encoded_bytes=1472"));
    assert!(fragmentation[0].message.contains("threshold=1472"));
}

#[test]
fn mtu_fragmentation_counter_saturates() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.portability_risk_messages_sent = u64::MAX;
    protocol.portability_warning_sent = true;
    protocol.fragmentation_risk_messages_sent = u64::MAX;
    protocol.fragmentation_alarm_sent = true;

    let oversized =
        input_body_with_message_len(&protocol, IPV4_UDP_PAYLOAD_FRAGMENTATION_THRESHOLD);
    protocol.queue_message(oversized);

    assert_eq!(
        protocol.peer_metrics().portability_risk_messages_sent,
        u64::MAX
    );
    assert_eq!(
        protocol.peer_metrics().fragmentation_risk_messages_sent,
        u64::MAX
    );
}

#[cfg(feature = "hot-join")]
#[test]
fn oversized_hot_join_snapshot_uses_shared_fragmentation_guard() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    let snapshot = StateSnapshot {
        frame: Frame::new(4),
        num_players: 2,
        // alloc-bound: test fixture uses a width derived from the bounded protocol input configuration.
        state_bytes: vec![0; IPV4_UDP_PAYLOAD_FRAGMENTATION_THRESHOLD],
        bridge_inputs: Vec::new(),
        bridge_statuses: Vec::new(),
        certified_dropped: Vec::new(),
        checksum: None,
        checksum_basis: crate::network::messages::ChecksumBasis::none(),
    };

    protocol.queue_message(MessageBody::StateSnapshot(snapshot));

    let metrics = protocol.peer_metrics();
    assert_eq!(metrics.portability_risk_messages_sent, 1);
    assert_eq!(metrics.fragmentation_risk_messages_sent, 1);
}

#[test]
fn peer_metrics_send_accounting_matches_wire_bytes_and_kinds() {
    use crate::metrics::MessageKind;

    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    let bodies = [
        MessageBody::KeepAlive,
        MessageBody::QualityReply(QualityReply { pong: 7 }),
        MessageBody::InputAck(InputAck {
            ack_frame: Frame::new(3),
        }),
        MessageBody::KeepAlive,
    ];
    let mut expected_bytes = 0u64;
    for body in &bodies {
        // `queue_message` stamps the header conn_id itself; recompute the same
        // wire size independently (conn_id does not affect `encoded_len`).
        let msg = Message {
            header: MessageHeader::new(protocol.conn_id),
            body: body.clone(),
        };
        expected_bytes += msg.encoded_len() as u64;
        protocol.queue_message(body.clone());
    }

    let m = protocol.peer_metrics();
    assert_eq!(m.packets_sent, bodies.len() as u64);
    assert_eq!(m.bytes_sent, expected_bytes);
    // One kind bucket per packet: the total equals the packet counter.
    assert_eq!(m.messages_sent_by_kind.total(), m.packets_sent);
    assert_eq!(m.messages_sent_by_kind.get(MessageKind::KeepAlive), 2);
    assert_eq!(m.messages_sent_by_kind.get(MessageKind::QualityReply), 1);
    assert_eq!(m.messages_sent_by_kind.get(MessageKind::InputAck), 1);
    assert_eq!(m.messages_sent_by_kind.get(MessageKind::Input), 0);
    // Nothing received yet.
    assert_eq!(m.packets_received, 0);
    assert_eq!(m.bytes_received, 0);
}

#[test]
fn peer_metrics_receive_accounting_counts_every_message_before_filters() {
    use crate::metrics::MessageKind;

    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    // A conn_id mismatch (and, below, the Shutdown state) drops the message for
    // handling — but receive accounting is counted first, so the byte/packet
    // counters still advance. Pin the remote conn_id so the filter is active.
    protocol.remote_conn_id = 999;

    let bodies = [
        MessageBody::KeepAlive,
        MessageBody::QualityReport(QualityReport {
            frame_advantage: 0,
            ping: 5,
        }),
        MessageBody::KeepAlive,
    ];
    let mut expected_bytes = 0u64;
    for body in &bodies {
        let msg = Message {
            header: MessageHeader::new(123), // wrong conn_id: filtered after counting
            body: body.clone(),
        };
        expected_bytes += msg.encoded_len() as u64;
        protocol.handle_message(&msg);
    }

    let m = protocol.peer_metrics();
    assert_eq!(m.packets_received, bodies.len() as u64);
    assert_eq!(m.bytes_received, expected_bytes);
    assert_eq!(m.messages_received_by_kind.total(), m.packets_received);
    assert_eq!(m.messages_received_by_kind.get(MessageKind::KeepAlive), 2);
    assert_eq!(
        m.messages_received_by_kind.get(MessageKind::QualityReport),
        1
    );

    // Even a Shutdown endpoint (which returns before handling) counts the
    // arriving traffic — the accounting is unconditional and precedes every
    // protocol-state filter.
    protocol.state = ProtocolState::Shutdown;
    protocol.handle_message(&Message {
        header: MessageHeader::new(999),
        body: MessageBody::KeepAlive,
    });
    assert_eq!(
        protocol.peer_metrics().packets_received,
        bodies.len() as u64 + 1
    );
}

#[test]
fn peer_metrics_records_input_compression_bytes() {
    // The endpoint serializes one local player of `u32` input, so the
    // zeroed reference width is 4 bytes; pushed frames must match it.
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![1, 2, 3, 4],
    });
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(1),
        bytes: vec![5, 6, 7, 8],
    });

    // Flush the batch: it is delta/RLE-encoded into one `Input` packet.
    let connect_status = vec![ConnectionStatus::default(); 2];
    protocol.send_pending_output(&connect_status);

    let m = protocol.peer_metrics();
    // Two 4-byte frames of raw input were batched before compression.
    assert_eq!(
        m.input_bytes_pre_compression, 8,
        "pre-compression input bytes: {m:?}"
    );
    assert!(
        m.input_bytes_post_compression > 0,
        "no post-compression input bytes recorded: {m:?}"
    );
    // Exactly one Input packet went out, tallied by kind.
    assert!(m.packets_sent > 0);
    assert!(
        m.messages_sent_by_kind
            .get(crate::metrics::MessageKind::Input)
            > 0
    );
    assert_eq!(m.messages_sent_by_kind.total(), m.packets_sent);
}

#[test]
fn peer_metrics_snapshot_reports_connection_gauges() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.round_trip_time = 42;
    protocol.remote_frame_advantage = -3;
    protocol.pending_checksums.insert(Frame::new(1), 0xABCD);
    protocol.pending_checksums.insert(Frame::new(2), 0x1234);
    protocol.last_verified_frame = Some(Frame::new(7));

    let m = protocol.peer_metrics();
    assert_eq!(m.last_verified_frame, Some(Frame::new(7)));
    assert_eq!(m.ping_ms, 42);
    assert_eq!(m.remote_frame_advantage, -3);
    assert_eq!(m.pending_checksums_len, 2);
    assert_eq!(m.pending_output_len, protocol.pending_output.len() as u64);
}

// ==========================================
// Poll / Timeout Tests
// ==========================================

#[test]
fn poll_returns_events_and_clears_queue() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete sync to generate Synchronizing and Synchronized events
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }

    let connect_status = vec![ConnectionStatus::default(); 2];
    let events: Vec<_> = protocol.poll(&connect_status).collect();

    // Should have Synchronizing events and Synchronized event
    assert!(!events.is_empty(), "events is expected to be non-empty");
    assert!(events.iter().any(|e| matches!(e, Event::Synchronized)));

    // Queue should be empty after drain
    assert!(
        protocol.event_queue.is_empty(),
        "protocol.event_queue is expected to be empty"
    );
}

#[test]
fn poll_in_disconnected_state_transitions_to_shutdown() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.state = ProtocolState::Disconnected;

    // Set shutdown start far enough in the past to exceed the default delay.
    protocol.shutdown_started_at = Instant::now().checked_sub(Duration::from_secs(6)).unwrap();

    let connect_status = vec![ConnectionStatus::default(); 2];
    let _events: Vec<_> = protocol.poll(&connect_status).collect();

    // Should have transitioned to Shutdown
    assert_eq!(protocol.state, ProtocolState::Shutdown);
}

#[test]
fn disconnected_shutdown_waits_until_strictly_after_delay() {
    let (protocol_config, clock) = mutable_clock_config();
    let mut protocol = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        protocol_config,
    );
    protocol.state = ProtocolState::Disconnected;
    protocol.shutdown_started_at = *clock.lock().unwrap();
    let connect_status = vec![ConnectionStatus::default(); 2];

    advance_test_clock(&clock, Duration::from_secs(5));
    let _ = protocol.poll(&connect_status).count();
    assert_eq!(
        protocol.state,
        ProtocolState::Disconnected,
        "shutdown must not complete exactly at the configured delay"
    );

    advance_test_clock(&clock, Duration::from_millis(1));
    let _ = protocol.poll(&connect_status).count();
    assert_eq!(
        protocol.state,
        ProtocolState::Shutdown,
        "shutdown must complete once the configured delay has elapsed"
    );
}

/// Every bit of the seed counts, and no secret is zero, which would turn the comparison off.
#[test]
fn each_seed_gives_its_own_fingerprint_secret() {
    let secrets: std::collections::BTreeSet<u128> = [0, 1, 2, 3, 1 << 63, u64::MAX]
        .map(|seed| {
            let protocol = create_protocol_with_config(
                vec![PlayerHandle::new(0)],
                2,
                1,
                8,
                SyncConfig::default(),
                ProtocolConfig {
                    protocol_rng_seed: Some(seed),
                    ..ProtocolConfig::default()
                },
            );
            protocol.new_fingerprint_secret()
        })
        .into();
    assert_eq!(secrets.len(), 6);
    assert!(!secrets.contains(&0));
}

/// #1255: a held timeout waits, but not forever.
#[test]
fn a_held_silence_timeout_waits_for_a_bounded_time() {
    // Two and a half keepalive intervals of 200 ms, a quarter of the timeout, the whole timeout.
    for (timeout, limit) in [(1_000, 500), (4_000, 1_000), (300, 300)] {
        for hold in [false, true] {
            let (config, clock) = mutable_clock_config();
            let mut protocol = create_protocol_with_config(
                vec![PlayerHandle::new(0)],
                2,
                1,
                8,
                SyncConfig::default(),
                config,
            );
            protocol.state = ProtocolState::Running;
            protocol.disconnect_timeout = Duration::from_millis(timeout);
            protocol.set_hold_timeout(hold);
            let due = timeout + if hold { 2 * limit } else { 0 };
            for (wait, reported) in [(due, false), (1, true)] {
                advance_test_clock(&clock, Duration::from_millis(wait));
                let seen = protocol
                    .poll(&[ConnectionStatus::default(); 2])
                    .any(|event| matches!(event, Event::Disconnected));
                assert_eq!(
                    seen, reported,
                    "timeout {timeout}, hold {hold}, wait {wait}"
                );
            }
        }
    }
}

/// #1255: after a silence, a peer counts as heard only once it was heard for a while.
#[test]
fn a_peer_is_heard_steadily_only_some_time_after_a_silence() {
    let (config, clock) = mutable_clock_config();
    let mut protocol = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.disconnect_timeout = Duration::from_secs(2); // The limit is 500 ms.
    for (wait, heard, steady) in [
        (500, false, true),
        (1, false, false),
        (0, true, false),
        (500, true, false),
        (1, true, true),
        (500, false, true),
        (1, false, false),
    ] {
        let now = advance_test_clock(&clock, Duration::from_millis(wait));
        if heard {
            protocol.note_received(now);
        }
        protocol.note_silence(now);
        assert_eq!(
            protocol.is_heard_steadily(now),
            steady,
            "after {wait} ms, heard: {heard}"
        );
    }
}

/// #1255: a limit counts once it has passed, not when it is reached.
#[test]
fn the_silence_limits_count_only_once_they_have_passed() {
    let connect_status = [ConnectionStatus::default(); 2];
    let protocol_silent_for = |millis: u64| {
        let (config, clock) = mutable_clock_config();
        let mut protocol = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            config,
        );
        protocol.state = ProtocolState::Running;
        protocol.disconnect_timeout = Duration::from_secs(2);
        let now = advance_test_clock(&clock, Duration::from_millis(millis));
        (protocol, clock, now)
    };
    for (wait, passed) in [(500, false), (501, true)] {
        let (mut protocol, _clock, now) = protocol_silent_for(wait);
        protocol.note_silence(now);
        protocol.note_received(now);
        assert_eq!(protocol.heard_again_at.is_some(), passed, "{wait} ms");
    }
    // The keepalive interval is 200 ms.
    for (wait, passed) in [(200, false), (201, true)] {
        let (mut protocol, _clock, now) = protocol_silent_for(wait);
        protocol.set_hold_timeout(true);
        // An ordinary report is not due.
        protocol.running_last_quality_report = now - Duration::from_millis(100);
        drop(protocol.poll(&connect_status));
        let is_report = |message: &Message| matches!(message.body, MessageBody::QualityReport(_));
        let asked = protocol.send_queue.iter().any(is_report);
        assert_eq!(asked, passed, "{wait} ms");

        let (mut protocol, clock, now) = protocol_silent_for(0);
        protocol.set_halted(true);
        protocol.last_halt_goodbye = Some(now);
        let now = advance_test_clock(&clock, Duration::from_millis(wait));
        assert_eq!(protocol.halt_goodbye_due(now), passed, "{wait} ms");
    }
}

/// Only a running peer without a verdict has a silence that can still time out.
#[test]
fn a_silence_is_reported_only_before_the_verdict() {
    for (state, reported, expected) in [
        (ProtocolState::Running, false, true),
        (ProtocolState::Running, true, false),
        (ProtocolState::Synchronizing, false, false),
        (ProtocolState::Disconnected, true, false),
    ] {
        let (config, clock) = mutable_clock_config();
        let mut protocol = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            config,
        );
        protocol.state = state;
        protocol.disconnect_event_sent = reported;
        let now = advance_test_clock(&clock, Duration::from_millis(70));
        let silence = expected.then_some(Duration::from_millis(70));
        assert_eq!(protocol.silence(now), silence, "{state:?}, {reported}");
    }
}

/// An application that polls every second finds packets at each poll. The peer was never silent.
#[test]
fn a_peer_is_heard_steadily_by_an_application_that_rarely_polls() {
    let (config, clock) = mutable_clock_config();
    let mut protocol = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.disconnect_timeout = Duration::from_secs(2); // The limit is 500 ms.
    for _ in 0..3 {
        let now = advance_test_clock(&clock, Duration::from_secs(1));
        protocol.note_received(now);
        protocol.note_silence(now);
        assert!(protocol.is_heard_steadily(now));
    }
}

/// #1255: while a timeout is held, a silent peer is asked for a reply on every frame.
#[test]
fn a_held_timeout_asks_a_silent_peer_for_replies() {
    for (hold, heard, expected) in [(true, false, 5), (true, true, 0), (false, false, 0)] {
        let (config, clock) = mutable_clock_config();
        let mut protocol = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            config,
        );
        protocol.state = ProtocolState::Running;
        advance_test_clock(&clock, Duration::from_millis(201));
        drop(protocol.poll(&[ConnectionStatus::default(); 2]));
        protocol.set_hold_timeout(hold);
        protocol.send_queue.clear();
        for _ in 0..5 {
            let now = advance_test_clock(&clock, Duration::from_millis(17));
            if heard {
                protocol.note_received(now);
            }
            drop(protocol.poll(&[ConnectionStatus::default(); 2]));
        }
        let is_report = |message: &&Message| matches!(message.body, MessageBody::QualityReport(_));
        let reports = protocol.send_queue.iter().filter(is_report).count();
        assert_eq!(reports, expected, "hold {hold}, heard {heard}");
    }
}

/// #1255: a halted session repeats its goodbye, also to a peer that it does not hear.
#[test]
fn a_halted_session_repeats_its_goodbye() {
    let (config, clock) = mutable_clock_config();
    let mut protocol = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.state = ProtocolState::Running;
    let goodbyes = |protocol: &mut UdpProtocol<TestConfig>, heard: bool| {
        let now = advance_test_clock(&clock, Duration::from_millis(201));
        if heard {
            protocol.note_received(now);
        }
        protocol.send_queue.clear();
        drop(protocol.poll(&[ConnectionStatus::default(); 2]));
        let is_goodbye = |message: &&Message| matches!(message.body, MessageBody::Goodbye(_));
        protocol.send_queue.iter().filter(is_goodbye).count()
    };
    assert_eq!(goodbyes(&mut protocol, true), 0);
    protocol.set_halted(true);
    for heard in [false, false, true, true] {
        assert!(goodbyes(&mut protocol, heard) > 0);
    }
}

#[test]
fn running_disconnect_events_wait_until_strictly_after_thresholds() {
    let (protocol_config, clock) = mutable_clock_config();
    let mut protocol = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        protocol_config,
    );
    protocol.state = ProtocolState::Running;
    let connect_status = vec![ConnectionStatus::default(); 2];

    advance_test_clock(&clock, Duration::from_secs(3));
    let events = protocol.poll(&connect_status).collect::<Vec<_>>();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::NetworkInterrupted { .. })),
        "the interruption warning must not fire exactly at its threshold"
    );

    advance_test_clock(&clock, Duration::from_millis(1));
    let events = protocol.poll(&connect_status).collect::<Vec<_>>();
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, Event::NetworkInterrupted { .. }))
            .count(),
        1,
        "the interruption warning must fire once its threshold has elapsed"
    );

    advance_test_clock(&clock, Duration::from_millis(1_999));
    let events = protocol.poll(&connect_status).collect::<Vec<_>>();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Disconnected)),
        "disconnect must not fire exactly at its timeout threshold"
    );

    advance_test_clock(&clock, Duration::from_millis(1));
    let events = protocol.poll(&connect_status).collect::<Vec<_>>();
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, Event::Disconnected))
            .count(),
        1,
        "disconnect must fire once its timeout has elapsed"
    );
}

#[test]
fn sync_timeout_event_emitted_only_once() {
    let (protocol_config, clock) = mutable_clock_config();

    let sync_config = SyncConfig::default();

    let mut protocol: UdpProtocol<TestConfig> = UdpProtocol::new(
        vec![PlayerHandle::new(0)],
        test_addr(),
        2,
        1,
        PredictionWindow::new(8),
        crate::input_queue::INPUT_QUEUE_LENGTH,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::Off,
        sync_config,
        protocol_config,
        TimeSyncConfig::default(),
    )
    .expect("Failed to create test protocol");
    protocol.synchronize().unwrap();

    advance_test_clock(&clock, Duration::from_secs(20) + Duration::from_millis(1));

    let connect_status = vec![ConnectionStatus::default(); 2];

    // First poll - should emit SyncTimeout
    let events1: Vec<_> = protocol.poll(&connect_status).collect();
    let timeout_count1 = events1
        .iter()
        .filter(|e| matches!(e, Event::SyncTimeout { .. }))
        .count();
    assert_eq!(
        timeout_count1, 1,
        "First poll should emit exactly one SyncTimeout event"
    );

    // Second poll - should NOT emit SyncTimeout again
    let events2: Vec<_> = protocol.poll(&connect_status).collect();
    let timeout_count2 = events2
        .iter()
        .filter(|e| matches!(e, Event::SyncTimeout { .. }))
        .count();
    assert_eq!(
        timeout_count2, 0,
        "Subsequent polls should not emit additional SyncTimeout events"
    );

    // Third poll - still no SyncTimeout
    let events3: Vec<_> = protocol.poll(&connect_status).collect();
    let timeout_count3 = events3
        .iter()
        .filter(|e| matches!(e, Event::SyncTimeout { .. }))
        .count();
    assert_eq!(
        timeout_count3, 0,
        "SyncTimeout should only be emitted once per timeout"
    );
}

/// The received inputs that stay of frames 0, 4, 10 and 20, with a window of 1.
fn kept_after_prune(
    mut protocol: UdpProtocol<TestConfig>,
    multiplier: usize,
    reference: i32,
    limit: usize,
) -> Vec<i32> {
    protocol.max_prediction = PredictionWindow::new(1);
    protocol.protocol_config.input_history_multiplier = multiplier;
    protocol.protocol_config.pending_output_limit = limit;
    protocol.recv_reference = Frame::new(reference);
    protocol.recv_inputs.clear();
    for frame in [0, 4, 10, 20].map(Frame::new) {
        let bytes = Vec::new();
        protocol
            .recv_inputs
            .insert(frame, InputBytes { frame, bytes });
    }
    protocol.prune_recv_inputs();
    protocol.recv_inputs.keys().map(|it| it.as_i32()).collect()
}

#[test]
fn received_inputs_stay_while_the_peer_can_refer_to_them() {
    let player_link = || create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    let kept = |multiplier, reference, limit| {
        kept_after_prune(player_link(), multiplier, reference, limit)
    };
    assert_eq!(kept(2, 0, 128), [0, 4, 10, 20], "the reference stays");
    assert_eq!(kept(2, 4, 128), [4, 10, 20]);
    assert_eq!(kept(2, 5, 128), [10, 20]);
    assert_eq!(kept(2, 0, 10), [10, 20], "the peer holds no more than this");
    assert_eq!(
        kept(16, 20, 128),
        [4, 10, 20],
        "the configured history stays"
    );
    // The next resend starts below the newest reference, because one send holds several batches.
    let kept = kept_after_prune(running_spectator_link(), 2, 20, 16);
    assert_eq!(kept, [4, 10, 20]);
}

#[test]
fn outstanding_sync_requests_stay_bounded() {
    let (config, clock) = mutable_clock_config();
    let mut protocol = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.synchronize().unwrap();
    let connect_status = [ConnectionStatus::default(); 2];

    for _ in 0..1_000 {
        advance_test_clock(&clock, Duration::from_millis(250));
        for _event in protocol.poll(&connect_status) {}
    }

    assert_eq!(
        protocol.sync_random_requests.len(),
        MAX_OUTSTANDING_SYNC_REQUESTS,
        "a stalled handshake must retain at most the outstanding-request cap"
    );
    assert!(
        protocol.sync_requests_sent > MAX_OUTSTANDING_SYNC_REQUESTS as u32,
        "the bounded set must not stop retries"
    );
}

// ==========================================
// Connect-Status Nudge Tests
// ==========================================
//
// The nudge (`send_connect_status_nudge`) re-sends a status-bearing
// duplicate Input built from `last_acked_input` on the keepalive cadence
// while the session holds a not-yet-mesh-agreed local disconnect.
// Receiver-side handling of the nudge SHAPE (a stale/dup Input carrying
// fresh gossip) is the established S24 hoisted-merge behavior, already
// pinned by `on_input_low_start_frame_with_present_reference_applies_fresh_gossip`
// and `on_input_hoisted_merge_does_not_un_converge_freeze_from_stale_packet`;
// the exact sender-built shape is additionally pinned end-to-end below.

/// Shared harness: a Running protocol with an injected mutable clock, an
/// hour-long quality-report interval (quality reports refresh
/// `last_send_time` and would otherwise crowd the keepalive/nudge cadence
/// out of the observation window), and an empty (fully-acked) pipeline.
fn running_nudge_protocol() -> (UdpProtocol<TestConfig>, Arc<Mutex<Instant>>) {
    let current = Arc::new(Mutex::new(Instant::now()));
    let clock_handle = Arc::clone(&current);
    let config = ProtocolConfig {
        quality_report_interval: Duration::from_secs(3600),
        clock: Some(Arc::new(move || *clock_handle.lock().unwrap())),
        ..ProtocolConfig::default()
    };
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.send_queue.clear();
    (protocol, current)
}

fn queued_inputs(protocol: &UdpProtocol<TestConfig>) -> Vec<&Input> {
    protocol
        .send_queue
        .iter()
        .filter_map(|message| match &message.body {
            MessageBody::Input(body) => Some(body),
            _ => None,
        })
        .collect()
}

fn queue_has_keep_alive(protocol: &UdpProtocol<TestConfig>) -> bool {
    protocol
        .send_queue
        .iter()
        .any(|message| matches!(message.body, MessageBody::KeepAlive))
}

fn queue_has_floor_request(protocol: &UdpProtocol<TestConfig>) -> bool {
    protocol
        .send_queue
        .iter()
        .any(|message| matches!(message.body, MessageBody::FloorRequest(_)))
}

#[test]
fn poll_keepalive_waits_until_strictly_after_interval() {
    let (mut protocol, clock) = running_nudge_protocol();
    let connect_status = vec![ConnectionStatus::default(); 2];

    advance_test_clock(&clock, Duration::from_millis(200));
    let _ = protocol.poll(&connect_status).count();
    assert!(
        !queue_has_keep_alive(&protocol),
        "KeepAlive must not fire exactly at the interval boundary"
    );

    advance_test_clock(&clock, Duration::from_millis(1));
    let _ = protocol.poll(&connect_status).count();
    assert!(
        queue_has_keep_alive(&protocol),
        "KeepAlive must fire once the interval has elapsed"
    );
}

fn queued_floor_request_seqs(protocol: &UdpProtocol<TestConfig>) -> Vec<u32> {
    protocol
        .send_queue
        .iter()
        .filter_map(|message| match &message.body {
            MessageBody::FloorRequest(body) => Some(body.round_seq),
            _ => None,
        })
        .collect()
}

/// Issues the first FloorRequest (seq 1) and clears the queue.
fn issue_first_floor_request(
    protocol: &mut UdpProtocol<TestConfig>,
    clock: &Arc<Mutex<Instant>>,
    connect_status: &[ConnectionStatus],
) {
    protocol.set_floor_request_needed(true);
    advance_test_clock(clock, protocol.floor_request_interval());
    let _ = protocol.poll(connect_status).count();
    assert_eq!(queued_floor_request_seqs(protocol), vec![1]);
    protocol.send_queue.clear();
}

#[test]
fn floor_request_interval_is_three_quarters_of_a_frame_with_a_floor() {
    let (protocol, _clock) = running_nudge_protocol();
    // The test protocol runs at the default 60 fps: 16.666 ms frames.
    assert_eq!(protocol.fps, 60);
    assert_eq!(
        protocol.floor_request_interval(),
        Duration::from_nanos(12_499_999)
    );
    let mut fast = protocol;
    fast.fps = 1_000_000;
    assert_eq!(
        fast.floor_request_interval(),
        MIN_FLOOR_REQUEST_INTERVAL,
        "an extreme fps must not remove the rate cap"
    );
    fast.fps = 0;
    assert_eq!(fast.floor_request_interval(), MIN_FLOOR_REQUEST_INTERVAL);
}

#[test]
fn poll_floor_request_fires_at_the_spacing_boundary_not_before() {
    let (mut protocol, clock) = running_nudge_protocol();
    let connect_status = vec![ConnectionStatus::default(); 2];
    let interval = protocol.floor_request_interval();
    issue_first_floor_request(&mut protocol, &clock, &connect_status);

    advance_test_clock(&clock, interval - Duration::from_nanos(1));
    let _ = protocol.poll(&connect_status).count();
    assert!(
        !queue_has_floor_request(&protocol),
        "a FloorRequest must not fire before the spacing has elapsed"
    );

    advance_test_clock(&clock, Duration::from_nanos(1));
    let _ = protocol.poll(&connect_status).count();
    assert_eq!(
        queued_floor_request_seqs(&protocol),
        vec![2],
        "a FloorRequest fires once the spacing has elapsed"
    );
}

/// #979: requests go out about once per frame whether or not earlier ones
/// were answered, so the cached floor trails by about one round trip; busy
/// polling inside the spacing issues nothing.
#[test]
fn poll_floor_request_issues_one_round_per_frame_while_replies_are_in_flight() {
    let (mut protocol, clock) = running_nudge_protocol();
    let connect_status = vec![ConnectionStatus::default(); 2];
    let interval = protocol.floor_request_interval();
    issue_first_floor_request(&mut protocol, &clock, &connect_status);

    for _ in 0..4 {
        advance_test_clock(&clock, interval / 8);
        let _ = protocol.poll(&connect_status).count();
    }
    assert!(
        !queue_has_floor_request(&protocol),
        "busy polling inside the spacing must not issue another request"
    );

    advance_test_clock(&clock, interval);
    let _ = protocol.poll(&connect_status).count();
    advance_test_clock(&clock, interval);
    let _ = protocol.poll(&connect_status).count();
    assert_eq!(
        queued_floor_request_seqs(&protocol),
        vec![2, 3],
        "requests keep going out each spacing while seq 1 is unanswered"
    );

    // Replies land in serial order; a late reply to an older request is
    // rejected once a newer one has been accepted.
    protocol.on_floor_reply(&FloorReply {
        round_seq: 2,
        floors: vec![Frame::new(7), Frame::new(7)],
    });
    protocol.on_floor_reply(&FloorReply {
        round_seq: 1,
        floors: vec![Frame::new(3), Frame::new(3)],
    });
    assert_eq!(protocol.round_floor(PlayerHandle::new(1)), Frame::new(7));
}

#[test]
fn poll_floor_request_idle_outside_the_relay_topology() {
    let (mut protocol, clock) = running_nudge_protocol();
    let connect_status = vec![ConnectionStatus::default(); 2];
    advance_test_clock(&clock, Duration::from_secs(1));
    let _ = protocol.poll(&connect_status).count();
    assert!(
        !queue_has_floor_request(&protocol),
        "no FloorRequest without the request-needed flag"
    );
}

#[test]
fn poll_nudge_waits_until_strictly_after_nudge_interval() {
    let (mut protocol, clock) = running_nudge_protocol();
    protocol.last_acked_input.frame = Frame::new(3);
    protocol.set_connect_status_nudge(true);

    // Make input idle for 201ms while the independent nudge timer is at
    // exactly 200ms. This isolates the second elapsed-time gate.
    advance_test_clock(&clock, Duration::from_millis(1));
    protocol.last_nudge_time = *clock.lock().unwrap();
    advance_test_clock(&clock, Duration::from_millis(200));
    let connect_status = vec![ConnectionStatus::default(); 2];
    let _ = protocol.poll(&connect_status).count();
    assert!(
        queued_inputs(&protocol).is_empty(),
        "a nudge must not fire exactly at its cadence boundary"
    );
    assert!(
        !protocol.connect_status_nudge_sent_seen(),
        "the exact timing boundary is an adjacent negative"
    );

    advance_test_clock(&clock, Duration::from_millis(1));
    let _ = protocol.poll(&connect_status).count();
    assert_eq!(
        queued_inputs(&protocol).len(),
        1,
        "a nudge must fire once both independent intervals have elapsed"
    );
}

/// (i) Flag set + keepalive interval elapsed + idle (fully-acked) queue:
/// exactly ONE status-bearing duplicate Input per interval, re-sending the
/// `last_acked_input` frame and carrying the connect status CURRENT at
/// that poll; it replaces the bare KeepAlive on that tick (no double-send)
/// and a second poll within the same interval sends nothing new.
#[test]
fn poll_nudge_sends_one_status_bearing_duplicate_input_per_keepalive_interval() {
    let (mut protocol, clock) = running_nudge_protocol();
    protocol.last_acked_input.frame = Frame::new(3);
    protocol.set_connect_status_nudge(true);
    assert!(!protocol.connect_status_nudge_sent_seen());

    let status_first = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(9),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(4),
            epoch: 0,
        },
    ];
    advance_test_clock(&clock, Duration::from_millis(201));
    let _ = protocol.poll(&status_first).count();
    assert!(protocol.connect_status_nudge_sent_seen());

    {
        let inputs = queued_inputs(&protocol);
        assert_eq!(
            inputs.len(),
            1,
            "exactly one nudge Input per elapsed keepalive interval"
        );
        let nudge = inputs.first().expect("one nudge");
        assert_eq!(
            nudge.start_frame,
            Frame::new(3),
            "the nudge re-sends the last acked frame (a duplicate the receiver skips)"
        );
        assert_eq!(
            nudge.peer_connect_status, status_first,
            "the nudge carries the CURRENT connect status"
        );
    }
    assert!(
        !queue_has_keep_alive(&protocol),
        "the nudge replaces the bare KeepAlive on that tick"
    );

    // Same instant: nothing new (one nudge per interval).
    let queue_len = protocol.send_queue.len();
    let _ = protocol.poll(&status_first).count();
    assert_eq!(
        protocol.send_queue.len(),
        queue_len,
        "no second nudge within the same keepalive interval"
    );

    // Next interval: another nudge, carrying the status passed at THAT poll.
    let status_second = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(9),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        },
    ];
    advance_test_clock(&clock, Duration::from_millis(201));
    let _ = protocol.poll(&status_second).count();
    let inputs = queued_inputs(&protocol);
    assert_eq!(inputs.len(), 2, "one more nudge after the next interval");
    assert_eq!(
        inputs.last().expect("second nudge").peer_connect_status,
        status_second,
        "each nudge carries the connect status current at its own poll"
    );
    assert!(
        protocol.connect_status_nudge_sent_seen(),
        "the observation remains monotonic after later polls"
    );
}

/// (ii) Flag clear: the idle tick sends the plain KeepAlive exactly as
/// before — no Input message appears.
#[test]
fn poll_without_nudge_flag_sends_plain_keepalive_when_idle() {
    let (mut protocol, clock) = running_nudge_protocol();
    protocol.last_acked_input.frame = Frame::new(3);

    advance_test_clock(&clock, Duration::from_millis(201));
    let connect_status = vec![ConnectionStatus::default(); 2];
    let _ = protocol.poll(&connect_status).count();

    assert!(
        queue_has_keep_alive(&protocol),
        "without the flag the idle tick must send the plain KeepAlive"
    );
    assert!(
        queued_inputs(&protocol).is_empty(),
        "without the flag no duplicate Input may be sent"
    );
    assert!(
        !protocol.connect_status_nudge_sent_seen(),
        "ordinary keepalives must not count as nudges"
    );
}

/// (iii) Flag set but `last_acked_input.frame` still NULL (no input ever
/// acked): falls back to the plain KeepAlive. Pre-first-ack this state
/// cannot coincide with a gossip-mute hold — `pending_output` drains only
/// through acks, so a mute (empty-queue) endpoint that ever sent an input
/// has a valid `last_acked_input`, and one that never sent an input has
/// not burned its prediction window (its next advance sends a
/// status-bearing input) — so the conservative fallback loses nothing.
#[test]
fn poll_nudge_with_null_last_acked_falls_back_to_keepalive() {
    let (mut protocol, clock) = running_nudge_protocol();
    assert_eq!(protocol.last_acked_input.frame, Frame::NULL);
    protocol.set_connect_status_nudge(true);

    advance_test_clock(&clock, Duration::from_millis(201));
    let connect_status = vec![ConnectionStatus::default(); 2];
    let _ = protocol.poll(&connect_status).count();

    assert!(
        queue_has_keep_alive(&protocol),
        "with a NULL last-acked frame the idle tick must fall back to KeepAlive"
    );
    assert!(
        queued_inputs(&protocol).is_empty(),
        "no self-referencing nudge can be built before the first ack"
    );
    assert!(
        !protocol.connect_status_nudge_sent_seen(),
        "an enabled nudge with a NULL ack reference must not count"
    );
}

/// (iv) Running-state gating: with the flag set and the interval elapsed,
/// a Synchronizing protocol sends no Input (only sync-request retries) and
/// a Disconnected protocol sends nothing at all.
#[test]
fn poll_nudge_respects_running_state_gating() {
    let current = Arc::new(Mutex::new(Instant::now()));
    let clock_handle = Arc::clone(&current);
    let config = ProtocolConfig {
        quality_report_interval: Duration::from_secs(3600),
        clock: Some(Arc::new(move || *clock_handle.lock().unwrap())),
        ..ProtocolConfig::default()
    };
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.synchronize().unwrap();
    assert_eq!(protocol.state, ProtocolState::Synchronizing);
    protocol.last_acked_input.frame = Frame::new(3);
    protocol.set_connect_status_nudge(true);
    protocol.send_queue.clear();

    advance_test_clock(&current, Duration::from_millis(201));
    let connect_status = vec![ConnectionStatus::default(); 2];
    let _ = protocol.poll(&connect_status).count();
    assert!(
        queued_inputs(&protocol).is_empty(),
        "a Synchronizing protocol must not nudge"
    );

    protocol.state = ProtocolState::Disconnected;
    protocol.shutdown_started_at = *current.lock().unwrap();
    protocol.send_queue.clear();
    advance_test_clock(&current, Duration::from_millis(201));
    let _ = protocol.poll(&connect_status).count();
    assert!(
        protocol.send_queue.is_empty(),
        "a Disconnected protocol must not nudge"
    );
}

/// (Gate completeness) Flag set but a REAL Input message went out within
/// the keepalive interval: the nudge is an input-idle substitute and must
/// stay completely silent — an actively-advancing session's packet stream
/// is unchanged by the flag. Once the input-idle interval elapses, the
/// nudge fires.
#[test]
fn poll_nudge_waits_for_input_idle_interval() {
    let (mut protocol, clock) = running_nudge_protocol();
    protocol.last_acked_input.frame = Frame::new(3);
    protocol.set_connect_status_nudge(true);

    // A real Input was just sent (e.g. the session advanced a frame).
    advance_test_clock(&clock, Duration::from_millis(150));
    protocol.last_input_send_time = *clock.lock().unwrap();

    // 100ms later: the nudge cadence (since construction) has elapsed, but
    // the endpoint is NOT input-idle yet (only 100ms since the last real
    // Input) — no nudge, plain KeepAlive.
    advance_test_clock(&clock, Duration::from_millis(100));
    let connect_status = vec![ConnectionStatus::default(); 2];
    let _ = protocol.poll(&connect_status).count();
    assert!(
        queued_inputs(&protocol).is_empty(),
        "no nudge may fire while real input traffic is fresh"
    );
    assert!(!protocol.connect_status_nudge_sent_seen());
    assert!(
        queue_has_keep_alive(&protocol),
        "the idle tick still keeps the link alive"
    );

    // At exactly 200ms since the last real Input, the strict elapsed-time
    // gate has not passed yet. This equality boundary keeps all protocol
    // timers on the same "more than the interval" convention.
    advance_test_clock(&clock, Duration::from_millis(100));
    let _ = protocol.poll(&connect_status).count();
    assert!(
        queued_inputs(&protocol).is_empty(),
        "no nudge may fire exactly at the input-idle interval"
    );
    assert!(!protocol.connect_status_nudge_sent_seen());

    // One more millisecond (201ms since the last real Input): now
    // input-idle — the nudge fires.
    advance_test_clock(&clock, Duration::from_millis(1));
    let _ = protocol.poll(&connect_status).count();
    assert_eq!(
        queued_inputs(&protocol).len(),
        1,
        "the nudge must fire once the input-idle interval elapses"
    );
}

/// (Gate completeness) Flag set but `pending_output` non-empty: the
/// regular retransmission path already carries the current connect status,
/// so the nudge stays silent — exactly one Input (the retransmission,
/// starting at the pending frame, not a self-referencing duplicate).
#[test]
fn poll_nudge_skipped_while_pending_output_nonempty() {
    let (mut protocol, clock) = running_nudge_protocol();
    protocol.last_acked_input.frame = Frame::new(3);
    let width = protocol.last_acked_input.bytes.len();
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(4),
        // alloc-bound: test fixture uses a width derived from the bounded protocol input configuration.
        bytes: vec![0u8; width],
    });
    protocol.set_connect_status_nudge(true);

    let connect_status = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(9),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(4),
            epoch: 0,
        },
    ];
    advance_test_clock(&clock, Duration::from_millis(201));
    let _ = protocol.poll(&connect_status).count();

    let inputs = queued_inputs(&protocol);
    assert_eq!(
        inputs.len(),
        1,
        "only the pending-output retransmission may be sent"
    );
    let retransmission = inputs.first().expect("one retransmission");
    assert_eq!(
        retransmission.start_frame,
        Frame::new(4),
        "the Input is the retransmission (pending front), not a self-referencing nudge"
    );
    assert_eq!(
        retransmission.peer_connect_status, connect_status,
        "gossip rides the retransmission"
    );
    assert!(
        !protocol.connect_status_nudge_sent_seen(),
        "ordinary/retransmitted Input packets must not count as nudges"
    );
}

/// (v) End-to-end receiver proof for the EXACT nudge shape: a
/// self-referencing duplicate Input built by `send_connect_status_nudge`
/// is handled by `on_input` as an established stale-dup packet — the fresh
/// connect-status gossip is merged (the hoisted S24 merge), no Input event
/// is staged (every decoded frame is stale), and the normal InputAck reply
/// is sent.
#[test]
fn receiver_merges_gossip_from_nudge_shaped_packet_without_staging_inputs() {
    // Sender: Running, last acked frame 3 (zeroed reference bytes).
    let (mut sender, _clock) = running_nudge_protocol();
    sender.last_acked_input.frame = Frame::new(3);
    let nudge_status = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: Frame::new(9),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(4),
            epoch: 0,
        },
    ];
    assert!(sender.send_connect_status_nudge(&nudge_status));
    let body = match &sender.send_queue.back().expect("nudge queued").body {
        MessageBody::Input(body) => body.clone(),
        other => panic!("expected Input, got {other:?}"),
    };
    assert!(
        !body.blank_reference,
        "a nudge is encoded against the acknowledged frame (#1074)"
    );

    // Receiver: Running with contiguous receipts 0..=5, so the nudge's
    // start frame 3 is a duplicate and its decode reference (frame 2) is
    // present.
    let mut receiver: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    receiver.synchronize().unwrap();
    complete_test_sync(&mut receiver);
    let width = receiver
        .recv_inputs
        .get(&Frame::NULL)
        .expect("blank reference present")
        .bytes
        .len();
    for f in 0..=5 {
        receiver.recv_inputs.insert(
            Frame::new(f),
            InputBytes {
                frame: Frame::new(f),
                // alloc-bound: test fixture uses a width derived from the bounded protocol input configuration.
                bytes: vec![0u8; width],
            },
        );
    }
    receiver.event_queue.clear();
    receiver.send_queue.clear();

    receiver.on_input(&body);

    // The fresh gossip was merged...
    let merged = receiver.peer_connect_status(PlayerHandle::new(1));
    assert!(
        merged.disconnected,
        "the nudge's disconnect gossip must be merged"
    );
    assert_eq!(merged.last_frame, Frame::new(4));
    // ...no stale frame was staged as an Input event...
    assert!(
        !receiver
            .event_queue
            .iter()
            .any(|event| matches!(event, Event::Input { .. })),
        "a nudge must not stage any input"
    );
    // ...and the receiver owes the normal duplicate-packet ack (#1035).
    assert!(
        receiver.input_ack_owed,
        "the receiver acks a nudge exactly like any duplicate Input packet"
    );
}

/// #1035: an owed `InputAck` waits for an `Input` to carry it. `poll` sends it
/// alone only once it has been owed for `input_ack_delay` since a poll first
/// saw it, and any queued `Input` settles it.
#[test]
fn owed_input_ack_waits_a_sub_frame_interval_or_rides_the_next_input() {
    let (mut protocol, clock) = running_nudge_protocol();
    let connect_status = vec![ConnectionStatus::default(); 2];
    let acks = |protocol: &UdpProtocol<TestConfig>| {
        protocol
            .send_queue
            .iter()
            .filter(|message| matches!(message.body, MessageBody::InputAck(_)))
            .count()
    };
    let delay = protocol.input_ack_delay();
    assert!(delay > Duration::ZERO);

    // Owed and seen by a poll: nothing goes out before the delay.
    protocol.input_ack_owed = true;
    let _ = protocol.poll(&connect_status).count();
    *clock.lock().unwrap() += delay - Duration::from_nanos(1);
    let _ = protocol.poll(&connect_status).count();
    assert_eq!(acks(&protocol), 0, "not before the sub-frame delay");
    // At the delay it goes out alone, once.
    *clock.lock().unwrap() += Duration::from_nanos(1);
    let _ = protocol.poll(&connect_status).count();
    *clock.lock().unwrap() += delay;
    let _ = protocol.poll(&connect_status).count();
    assert_eq!(acks(&protocol), 1, "sent once at the delay");
    assert!(!protocol.input_ack_owed);

    // An Input queued in between settles it: no standalone ack follows.
    protocol.send_queue.clear();
    protocol.input_ack_owed = true;
    let _ = protocol.poll(&connect_status).count();
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![0; 4],
    });
    protocol.send_pending_output(&connect_status);
    assert!(
        !protocol.input_ack_owed,
        "the Input carries the acknowledgement"
    );
    *clock.lock().unwrap() += delay * 2;
    let _ = protocol.poll(&connect_status).count();
    assert_eq!(acks(&protocol), 0);
}

/// #1042: an owed ack waits for this endpoint's own next `Input`, due about a
/// frame after the last, not only a sub-frame interval from the poll that
/// first saw it. It goes out alone once that Input is overdue by
/// `input_ack_delay`.
#[test]
fn owed_input_ack_waits_for_the_endpoints_own_input_cadence() {
    let (mut protocol, clock) = running_nudge_protocol();
    let connect_status = vec![ConnectionStatus::default(); 2];
    let acks = |protocol: &UdpProtocol<TestConfig>| {
        protocol
            .send_queue
            .iter()
            .filter(|message| matches!(message.body, MessageBody::InputAck(_)))
            .count()
    };
    let frame = protocol.frame_interval();
    let delay = protocol.input_ack_delay();
    assert!(frame > delay && delay > Duration::ZERO);
    assert!(frame + delay < protocol.input_ack_max_wait());

    // This endpoint queues an Input, and an acknowledged Input arrives early
    // in the frame that follows.
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![0; 4],
    });
    protocol.send_pending_output(&connect_status);
    let queued = *clock.lock().unwrap();
    protocol.send_queue.clear();
    *clock.lock().unwrap() += frame / 8;
    protocol.input_ack_owed = true;
    let _ = protocol.poll(&connect_status).count();

    // Owed for the sub-frame delay and more, but the next Input is not due.
    *clock.lock().unwrap() = queued + frame;
    let _ = protocol.poll(&connect_status).count();
    *clock.lock().unwrap() = queued + frame + delay - Duration::from_nanos(1);
    let _ = protocol.poll(&connect_status).count();
    assert_eq!(acks(&protocol), 0, "the next Input is not yet overdue");
    assert!(protocol.input_ack_owed);

    // Overdue by the delay: the ack goes out alone.
    *clock.lock().unwrap() = queued + frame + delay;
    let _ = protocol.poll(&connect_status).count();
    assert_eq!(acks(&protocol), 1, "sent once the next Input is overdue");
    assert!(!protocol.input_ack_owed);
}

/// #1042: whatever the cadence, an owed ack waits at most half the retry
/// interval, so the sender's retry does not fire before it lands. At 1 fps
/// a frame is far longer than that.
#[test]
fn owed_input_ack_waits_at_most_half_the_retry_interval() {
    let (mut protocol, clock) = running_nudge_protocol();
    let connect_status = vec![ConnectionStatus::default(); 2];
    protocol.sync_config.running_retry_interval = Duration::from_millis(200);
    protocol.fps = 1;
    let max_wait = protocol.input_ack_max_wait();
    assert_eq!(max_wait, Duration::from_millis(100));

    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![0; 4],
    });
    protocol.send_pending_output(&connect_status);
    protocol.send_queue.clear();
    protocol.input_ack_owed = true;
    let _ = protocol.poll(&connect_status).count();
    *clock.lock().unwrap() += max_wait - Duration::from_nanos(1);
    let _ = protocol.poll(&connect_status).count();
    assert!(
        protocol.input_ack_owed,
        "still owed before half the retry interval"
    );
    *clock.lock().unwrap() += Duration::from_nanos(1);
    let _ = protocol.poll(&connect_status).count();
    assert!(!protocol.input_ack_owed, "sent at half the retry interval");
}

/// #1035: an injected clock that never advances cannot hold an owed ack
/// forever: after `INPUT_ACK_STOPPED_CLOCK_POLLS` polls it goes out.
#[test]
fn owed_input_ack_goes_out_after_bounded_polls_of_a_frozen_clock() {
    let (mut protocol, _clock) = running_nudge_protocol();
    let connect_status = vec![ConnectionStatus::default(); 2];
    protocol.input_ack_owed = true;
    for _ in 1..INPUT_ACK_STOPPED_CLOCK_POLLS {
        let _ = protocol.poll(&connect_status).count();
    }
    assert!(
        protocol.input_ack_owed,
        "still owed one poll before the bound"
    );
    let _ = protocol.poll(&connect_status).count();
    assert!(!protocol.input_ack_owed);
    assert_eq!(
        protocol
            .send_queue
            .iter()
            .filter(|message| matches!(message.body, MessageBody::InputAck(_)))
            .count(),
        1
    );
}

/// #1035: a clock that moves once and then stops cannot hold an owed ack
/// either. The bound counts polls that see no time pass since the previous
/// poll, not since the poll that first saw the ack.
#[test]
fn owed_input_ack_goes_out_when_the_clock_stops_after_moving() {
    let (mut protocol, clock) = running_nudge_protocol();
    let connect_status = vec![ConnectionStatus::default(); 2];
    protocol.input_ack_owed = true;
    let _ = protocol.poll(&connect_status).count();
    *clock.lock().unwrap() += Duration::from_millis(1);
    assert!(Duration::from_millis(1) < protocol.input_ack_delay());
    for _ in 0..INPUT_ACK_STOPPED_CLOCK_POLLS {
        let _ = protocol.poll(&connect_status).count();
    }
    assert!(
        !protocol.input_ack_owed,
        "polls of a stopped clock bound the wait wherever it stopped"
    );
}

/// #1035: at a low `fps` three quarters of a frame outlasts the retry
/// interval, and the sender would resend before the ack arrived. The wait is
/// capped at half the retry interval.
#[test]
fn input_ack_delay_stays_below_the_retry_interval() {
    let (mut protocol, _clock) = running_nudge_protocol();
    protocol.sync_config.running_retry_interval = Duration::from_millis(200);
    protocol.fps = 60;
    assert_eq!(
        protocol.input_ack_delay(),
        protocol.floor_request_interval()
    );
    protocol.fps = 1;
    assert_eq!(protocol.input_ack_delay(), Duration::from_millis(100));
}

/// (Retry-pacer gate, round-3 F-NEW-A) A decodable Input that stages ZERO
/// new frames (a connect-status nudge or a duplicate retransmission) must
/// NOT reset `running_last_input_recv` — the pacer for the
/// `running_retry_interval` pending-output resend in `poll`. A peer nudging
/// on the keepalive cadence (== the default retry interval) would
/// otherwise starve our pending Input forever, and that pending Input is
/// the only carrier of our post-mesh-agreement connect status (the
/// blackout pin regressed in `tests/sessions/peer_drop.rs`). An Input that
/// stages at least one fresh frame DOES reset it. Liveness is unaffected
/// either way: `last_recv_time` (the disconnect-timeout clock) is
/// refreshed by `handle_message` for every packet, not here.
#[test]
fn on_input_resets_retry_pacer_only_when_new_frames_staged() {
    let (mut receiver, clock) = running_nudge_protocol();

    // Contiguous receipts 0..=5, so frame 3 is a stale duplicate (its
    // decode reference, frame 2, is present) and frame 6 is fresh.
    let width = receiver
        .recv_inputs
        .get(&Frame::NULL)
        .expect("blank reference present")
        .bytes
        .len();
    for f in 0..=5 {
        receiver.recv_inputs.insert(
            Frame::new(f),
            InputBytes {
                frame: Frame::new(f),
                // alloc-bound: test fixture uses a width derived from the bounded protocol input configuration.
                bytes: vec![0u8; width],
            },
        );
    }
    let connect_status = vec![ConnectionStatus::default(); 2];

    // Zero-new-frames Input (the nudge shape: a self-referencing
    // duplicate of an already-received frame): pacer untouched.
    advance_test_clock(&clock, Duration::from_millis(75));
    let pacer_before = receiver.running_last_input_recv;
    // alloc-bound: test fixture uses a width derived from the bounded protocol input configuration.
    let dup_reference = vec![0u8; width];
    let dup_body = Input {
        fingerprint: None,
        peer_connect_status: connect_status.clone(),
        start_frame: Frame::new(3),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: try_encode(&dup_reference, std::iter::once(&dup_reference))
            .expect("duplicate encode succeeds"),
    };
    receiver.on_input(&dup_body);
    assert_eq!(
        receiver.last_recv_frame(),
        Frame::new(5),
        "the duplicate must not have staged anything"
    );
    assert_eq!(
        receiver.running_last_input_recv, pacer_before,
        "a decodable zero-new-frames Input must NOT reset the pending-output retry pacer"
    );

    // Fresh-frames Input (frame 6 encoded against the frame-5 reference):
    // pacer reset to the (advanced) current instant.
    advance_test_clock(&clock, Duration::from_millis(75));
    // alloc-bound: test fixture uses a width derived from the bounded protocol input configuration.
    let fresh_reference = vec![0u8; width];
    // alloc-bound: test fixture uses a width derived from the bounded protocol input configuration.
    let fresh_bytes = vec![7u8; width];
    let fresh_body = Input {
        fingerprint: None,
        peer_connect_status: connect_status,
        start_frame: Frame::new(6),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: try_encode(&fresh_reference, std::iter::once(&fresh_bytes))
            .expect("fresh encode succeeds"),
    };
    receiver.on_input(&fresh_body);
    assert_eq!(
        receiver.last_recv_frame(),
        Frame::new(6),
        "the fresh frame must have been staged"
    );
    assert_eq!(
        receiver.running_last_input_recv,
        *clock.lock().unwrap(),
        "an Input staging at least one new frame must reset the retry pacer to now"
    );
    assert!(
        receiver.running_last_input_recv > pacer_before,
        "the reset must observe the advanced clock"
    );
}

// ==========================================
// Accessor Tests
// ==========================================

#[test]
fn handles_returns_sorted_handles() {
    let protocol: UdpProtocol<TestConfig> = create_protocol(
        vec![
            PlayerHandle::new(2),
            PlayerHandle::new(0),
            PlayerHandle::new(1),
        ],
        3,
        3,
        8,
    );

    let handles = protocol.handles();
    assert_eq!(
        handles.as_ref(),
        &[
            PlayerHandle::new(0),
            PlayerHandle::new(1),
            PlayerHandle::new(2)
        ]
    );
}

#[test]
fn peer_addr_returns_correct_address() {
    let protocol: UdpProtocol<TestConfig> = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    assert_eq!(protocol.peer_addr(), test_addr());
}

#[test]
fn is_handling_message_checks_address() {
    let protocol: UdpProtocol<TestConfig> = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    assert!(protocol.is_handling_message(&test_addr()));

    let other_addr: SocketAddr = "127.0.0.1:8000".parse().unwrap();
    assert!(!protocol.is_handling_message(&other_addr));
}

#[test]
fn peer_connect_status_returns_correct_status() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    // Modify status for player 1
    protocol.set_peer_connect_status_for_tests(
        PlayerHandle::new(1),
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(100),
            epoch: 0,
        },
    );

    let status = protocol.peer_connect_status(PlayerHandle::new(1));
    assert!(status.disconnected);
    assert_eq!(status.last_frame, Frame::new(100));
}

// ==========================================
// Frame Advantage Tests
// ==========================================

#[test]
fn update_local_frame_advantage_with_null_frames() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    // Both frames are Frame::NULL, should return early
    protocol.update_local_frame_advantage(Frame::NULL);
    assert_eq!(protocol.local_frame_advantage, 0);

    // Local frame set but no recv frame
    protocol.update_local_frame_advantage(Frame::new(10));
    assert_eq!(protocol.local_frame_advantage, 0);
}

#[test]
fn update_local_frame_advantage_saturates_peer_influenced_rtt() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    let remote_frame = Frame::new(i32::MAX - 1);
    protocol.recv_inputs.insert(
        remote_frame,
        InputBytes {
            frame: remote_frame,
            // alloc-bound: test input is exactly one TestInput value.
            bytes: vec![0; std::mem::size_of::<TestInput>()],
        },
    );
    protocol.round_trip_time = u128::MAX;

    protocol.update_local_frame_advantage(Frame::new(0));

    assert_eq!(protocol.local_frame_advantage, i32::MAX);
}

#[test]
fn average_frame_advantage_delegates_to_time_sync() {
    let protocol: UdpProtocol<TestConfig> = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);

    // Just verify it doesn't panic - the actual value depends on TimeSync internals
    let _advantage = protocol.average_frame_advantage();
}

// ==========================================
// InputBytes Tests
// ==========================================

#[test]
fn input_bytes_zeroed_creates_correct_size() {
    let input_bytes = InputBytes::zeroed::<TestConfig>(2).expect("Failed to create input bytes");

    assert_eq!(input_bytes.frame, Frame::NULL);
    // Each TestInput is 4 bytes (u32), so 2 players = 8 bytes
    assert_eq!(input_bytes.bytes.len(), 8);
    assert!(input_bytes.bytes.iter().all(|&b| b == 0));
}

#[test]
fn input_bytes_from_inputs_serializes_correctly() {
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(Frame::new(10), TestInput { inp: 0xAABBCCDD }),
    );
    inputs.insert(
        PlayerHandle::new(1),
        PlayerInput::new(Frame::new(10), TestInput { inp: 0x11223344 }),
    );

    let input_bytes = InputBytes::from_inputs::<TestConfig>(2, &inputs);

    assert_eq!(input_bytes.frame, Frame::new(10));
    assert_eq!(input_bytes.bytes.len(), 8);
}

#[test]
fn input_bytes_roundtrip() {
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(Frame::new(5), TestInput { inp: 12345 }),
    );
    inputs.insert(
        PlayerHandle::new(1),
        PlayerInput::new(Frame::new(5), TestInput { inp: 67890 }),
    );

    let input_bytes = InputBytes::from_inputs::<TestConfig>(2, &inputs);
    let player_inputs = input_bytes.to_player_inputs::<TestConfig>(2);

    assert_eq!(player_inputs.len(), 2);
    assert_eq!(player_inputs[0].frame, Frame::new(5));
    assert_eq!(player_inputs[0].input.inp, 12345);
    assert_eq!(player_inputs[1].frame, Frame::new(5));
    assert_eq!(player_inputs[1].input.inp, 67890);
}

// ==========================================
// Send Queue Tests
// ==========================================

#[test]
#[allow(clippy::wildcard_enum_match_arm)]
fn send_checksum_report_queues_message() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.send_queue.clear();

    protocol.send_checksum_report(Frame::new(100), 0xDEADBEEF, 0x1122_3344_5566_7788);

    assert_eq!(protocol.send_queue.len(), 1);
    let msg = protocol.send_queue.front().unwrap();
    match &msg.body {
        MessageBody::ChecksumReport(report) => {
            assert_eq!(report.frame, Frame::new(100));
            assert_eq!(report.checksum, 0xDEADBEEF);
            assert_eq!(report.basis_token, 0x1122_3344_5566_7788);
        },
        _ => panic!("Expected ChecksumReport message"),
    }
}

#[test]
fn protocol_equality_is_by_peer_address() {
    let protocol1: UdpProtocol<TestConfig> = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    let protocol2: UdpProtocol<TestConfig> = create_protocol(vec![PlayerHandle::new(1)], 3, 2, 16);

    // Same peer address
    assert!(protocol1 == protocol2);

    // Different peer address
    let protocol3: UdpProtocol<TestConfig> = UdpProtocol::new(
        vec![PlayerHandle::new(0)],
        "127.0.0.1:8000".parse().unwrap(),
        2,
        1,
        PredictionWindow::new(8),
        crate::input_queue::INPUT_QUEUE_LENGTH,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::Off,
        SyncConfig::default(),
        ProtocolConfig::default(),
        TimeSyncConfig::default(),
    )
    .expect("Failed to create test protocol");
    assert!(protocol1 != protocol3);
}

// ==========================================
// Frame Gap Detection Tests
// ==========================================

/// Test that on_input correctly detects and handles frame gaps.
/// When the gap is too large to decode (we don't have the reference frame),
/// the input should be dropped and a violation should be reported.
#[test]
fn on_input_rejects_input_with_too_large_gap() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete sync to get to Running state
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }
    assert!(protocol.is_running());

    // Set up initial state: we have received frame 0
    protocol.recv_inputs.insert(
        Frame::new(0),
        InputBytes {
            frame: Frame::new(0),
            bytes: vec![0, 0, 0, 0],
        },
    );

    // Try to receive an input that's too far ahead (frame 5 when we're at 0)
    // This creates a gap that's too large to decode
    let input = Input {
        fingerprint: None,
        start_frame: Frame::new(5), // Gap of 5 when max is 1
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: vec![1, 2, 3, 4],
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    };

    // Clear event queue and record input count before
    protocol.event_queue.clear();
    let inputs_before = protocol.recv_inputs.len();

    // Call on_input with the gap
    protocol.on_input(&input);

    // Verify: no new inputs were added (because gap too large)
    assert_eq!(
        protocol.recv_inputs.len(),
        inputs_before,
        "No inputs should be added when gap is too large"
    );

    // Verify: no input events were generated
    let input_events: Vec<_> = protocol
        .event_queue
        .iter()
        .filter(|e| matches!(e, Event::Input { .. }))
        .collect();
    assert!(
        input_events.is_empty(),
        "No input events should be generated when gap is too large"
    );
}

/// Test that consecutive frames are processed correctly
#[test]
fn on_input_accepts_consecutive_frame() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete sync
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }

    // Set up initial state: we have frame 0
    let initial_bytes = vec![0u8; 4]; // TestConfig::Input is [u8; 4]
    protocol.recv_inputs.insert(
        Frame::new(0),
        InputBytes {
            frame: Frame::new(0),
            bytes: initial_bytes.clone(),
        },
    );

    // Encode frame 1 relative to frame 0
    let frame1_bytes = vec![1u8; 4];
    let encoded =
        crate::network::compression::encode(&initial_bytes, std::iter::once(&frame1_bytes));

    let input = Input {
        fingerprint: None,
        start_frame: Frame::new(1), // Consecutive - gap of 1 is ok
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: encoded,
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    };

    protocol.event_queue.clear();
    protocol.on_input(&input);

    // Verify: frame 1 was added
    assert!(
        protocol.recv_inputs.contains_key(&Frame::new(1)),
        "Frame 1 should be added when gap is acceptable"
    );
}

#[test]
fn an_input_packet_moves_the_oldest_kept_input_up_to_its_reference() {
    let mut protocol = running_protocol_with_frame_zero();
    protocol.max_prediction = PredictionWindow::new(1);
    protocol.protocol_config.input_history_multiplier = 1;
    let mut receive = |start: i32, end: i32| {
        // Every input is the same, so any of them is a valid reference.
        let reference = protocol.recv_inputs[&protocol.last_recv_frame()]
            .bytes
            .clone();
        let frames = (start..=end).map(|_| &reference);
        protocol.on_input(&Input {
            start_frame: Frame::new(start),
            ack_frame: Frame::NULL,
            bytes: crate::network::compression::encode(&reference, frames),
            peer_connect_status: vec![ConnectionStatus::default(); 2],
            ..Input::default()
        });
        let oldest = protocol.recv_inputs.keys().next();
        (
            oldest.map(|it| it.as_i32()),
            protocol.last_recv_frame().as_i32(),
        )
    };
    assert_eq!(receive(1, 30), (Some(0), 30), "the sender has no ack yet");
    assert_eq!(receive(11, 40), (Some(10), 40));
    assert_eq!(receive(12, 41), (Some(11), 41));
}

#[test]
fn a_late_input_packet_does_not_lower_the_oldest_kept_input() {
    let mut protocol = running_protocol_with_frame_zero();
    protocol.max_prediction = PredictionWindow::new(1);
    // Keeps everything, so that the late packet can still be read.
    protocol.protocol_config.input_history_multiplier = 100;
    for (start, end) in [(1, 30), (11, 40), (5, 42)] {
        let reference = protocol.recv_inputs[&protocol.last_recv_frame()]
            .bytes
            .clone();
        let frames = (start..=end).map(|_| &reference);
        protocol.on_input(&Input {
            start_frame: Frame::new(start),
            ack_frame: Frame::NULL,
            bytes: crate::network::compression::encode(&reference, frames),
            peer_connect_status: vec![ConnectionStatus::default(); 2],
            ..Input::default()
        });
        assert_eq!(protocol.last_recv_frame(), Frame::new(end));
    }
    protocol.protocol_config.input_history_multiplier = 1;
    protocol.prune_recv_inputs();
    let oldest = protocol.recv_inputs.keys().next();
    assert_eq!(oldest, Some(&Frame::new(10)));
}

/// Without a packet of the peer, only the limit bounds what is kept.
#[test]
fn copies_from_others_do_not_pile_up() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(1)], 3, 1, 8);
    let copy = vec![0; protocol.input_frame_width()];
    let limit = protocol.protocol_config.pending_output_limit;
    for frame in (0..).take(limit * 3) {
        assert!(protocol.accept_relayed_input(Frame::new(frame), &copy));
    }
    assert_eq!(protocol.recv_inputs.len(), limit + 1);
}

/// Test that first input (when no previous non-NULL input exists) is accepted
#[test]
fn on_input_accepts_first_input_with_null_frame() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete sync
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }

    // The protocol constructor inserts Frame::NULL entry for decoding first input.
    // So recv_inputs is NOT empty, but last_recv_frame() returns Frame::NULL
    // because the NULL frame is special.
    assert!(
        protocol.recv_inputs.contains_key(&Frame::NULL),
        "Protocol should have Frame::NULL entry for decoding"
    );
    assert_eq!(
        protocol.last_recv_frame(),
        Frame::NULL,
        "last_recv_frame should return NULL when only NULL entry exists"
    );

    // Get the zeroed bytes from the protocol's NULL entry - this is the reference for encoding
    let zeroed_bytes = protocol
        .recv_inputs
        .get(&Frame::NULL)
        .unwrap()
        .bytes
        .clone();

    // First input comes with frame 0, encoded relative to zeroed bytes
    let test_input = TestInput { inp: 42 };
    let test_bytes = crate::network::codec::encode(&test_input).unwrap();

    // The encoded bytes should have the same size as the reference
    assert_eq!(
        test_bytes.len(),
        zeroed_bytes.len(),
        "Input size should match zeroed size"
    );

    let encoded = crate::network::compression::encode(&zeroed_bytes, std::iter::once(&test_bytes));

    let input = Input {
        fingerprint: None,
        start_frame: Frame::new(0),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: encoded,
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    };

    protocol.event_queue.clear();
    protocol.on_input(&input);

    // Verify: frame 0 was added
    assert!(
        protocol.recv_inputs.contains_key(&Frame::new(0)),
        "First input (frame 0) should be accepted when last_recv_frame is NULL"
    );
}

#[test]
fn on_input_classifies_the_piggybacked_ack_exactly_once() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }
    let zeroed_bytes = protocol
        .recv_inputs
        .get(&Frame::NULL)
        .expect("NULL reference input")
        .bytes
        .clone();
    let test_bytes =
        crate::network::codec::encode(&TestInput { inp: 42 }).expect("test input encodes");
    let encoded = crate::network::compression::encode(&zeroed_bytes, std::iter::once(&test_bytes));
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![0; zeroed_bytes.len()],
    });
    let input = Input {
        fingerprint: None,
        start_frame: Frame::new(0),
        ack_frame: Frame::new(0),
        blank_reference: false,
        bytes: encoded,
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    };
    let before = protocol.ack_classifications();
    protocol.on_input(&input);
    assert_eq!(
        protocol.ack_classifications().saturating_sub(before),
        1,
        "one accepted packet must classify its piggybacked ack once"
    );
    assert_eq!(
        protocol.last_acked_input.frame,
        Frame::new(0),
        "the classified ack is still applied"
    );
}

/// Test frame gap boundary: gap of exactly 1 is acceptable
#[test]
fn on_input_boundary_gap_of_one_is_acceptable() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete sync
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }

    // Set up: we have frame 5
    let frame5_bytes = vec![5u8; 4];
    protocol.recv_inputs.insert(
        Frame::new(5),
        InputBytes {
            frame: Frame::new(5),
            bytes: frame5_bytes.clone(),
        },
    );

    // Receive frame 6 (gap of exactly 1)
    let frame6_bytes = vec![6u8; 4];
    let encoded =
        crate::network::compression::encode(&frame5_bytes, std::iter::once(&frame6_bytes));

    let input = Input {
        fingerprint: None,
        start_frame: Frame::new(6), // last_recv_frame() + 1 = 6, so 6 >= 6 is ok
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: encoded,
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    };

    let inputs_before = protocol.recv_inputs.len();
    protocol.event_queue.clear();
    protocol.on_input(&input);

    // Verify: frame 6 was added
    assert!(
        protocol.recv_inputs.contains_key(&Frame::new(6)),
        "Gap of 1 should be acceptable"
    );
    assert_eq!(protocol.recv_inputs.len(), inputs_before + 1);
}

#[test]
fn on_input_drops_packet_when_configured_decode_limit_overflows() {
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::default(),
    );
    // Public config validation rejects this value; keep the receive path
    // defensive against internal mutation or future construction changes.
    protocol.protocol_config.pending_output_limit = usize::MAX;
    protocol.synchronize().unwrap();

    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        protocol.on_sync_reply(
            MessageHeader::new(999),
            matching_sync_reply(&protocol, random),
        );
    }

    let reference = vec![0u8; 2];
    protocol.recv_inputs.insert(
        Frame::new(0),
        InputBytes {
            frame: Frame::new(0),
            bytes: reference,
        },
    );

    let input = Input {
        fingerprint: None,
        start_frame: Frame::new(1),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: vec![1, 2, 3],
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    };
    let inputs_before = protocol.recv_inputs.len();

    protocol.on_input(&input);

    assert_eq!(protocol.recv_inputs.len(), inputs_before);
    assert!(!protocol.recv_inputs.contains_key(&Frame::new(1)));
}

#[test]
fn on_input_clamps_configured_decode_limit_to_rle_default_cap() {
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::default(),
    );
    // Public config validation rejects this value; keep the receive path
    // defensive against internal mutation or future construction changes.
    protocol.protocol_config.pending_output_limit = usize::MAX;
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);

    protocol.recv_inputs.insert(
        Frame::new(0),
        InputBytes {
            frame: Frame::new(0),
            bytes: vec![0],
        },
    );

    let bomb_len = (rle::DEFAULT_MAX_DECODED_LEN as u64) + 1;
    let mut header = (bomb_len << 2) | 1; // repeat=1, bit=0 (zero fill)
    let mut bomb = Vec::new();
    while header >= 0x80 {
        bomb.push((header as u8) | 0x80);
        header >>= 7;
    }
    bomb.push(header as u8);

    let input = Input {
        fingerprint: None,
        start_frame: Frame::new(1),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: bomb,
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    };
    let inputs_before = protocol.recv_inputs.len();

    protocol.on_input(&input);

    assert_eq!(protocol.recv_inputs.len(), inputs_before);
    assert!(!protocol.recv_inputs.contains_key(&Frame::new(1)));
}

#[test]
fn on_input_rejects_wrong_status_length_atomically() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.event_queue.clear();
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![0, 0, 0, 0],
    });

    let input = Input {
        fingerprint: None,
        start_frame: Frame::new(0),
        ack_frame: Frame::new(0),
        blank_reference: false,
        bytes: vec![0],
        peer_connect_status: vec![ConnectionStatus::default()],
    };
    let inputs_before = protocol.recv_inputs.len();
    let pending_before = protocol.pending_output.len();
    let status_before = protocol.peer_connect_status.clone();

    protocol.on_input(&input);

    assert_eq!(protocol.recv_inputs.len(), inputs_before);
    assert_eq!(protocol.pending_output.len(), pending_before);
    assert_eq!(protocol.last_acked_input.frame, Frame::NULL);
    assert_eq!(protocol.peer_connect_status, status_before);
    assert!(
        protocol.event_queue.is_empty(),
        "protocol.event_queue is expected to be empty"
    );
}

#[test]
fn on_input_rejects_malformed_per_player_decode_atomically() {
    let mut protocol = UdpProtocol::<BoolConfig>::new(
        vec![PlayerHandle::new(0), PlayerHandle::new(1)],
        test_addr(),
        2,
        1,
        PredictionWindow::new(8),
        crate::input_queue::INPUT_QUEUE_LENGTH,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::Off,
        SyncConfig::default(),
        ProtocolConfig::default(),
        TimeSyncConfig::default(),
    )
    .expect("bool protocol should be created");
    protocol.synchronize().unwrap();
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        protocol.on_sync_reply(
            MessageHeader::new(999),
            matching_sync_reply(&protocol, random),
        );
    }
    protocol.event_queue.clear();
    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![false as u8],
    });

    let reference = protocol
        .recv_inputs
        .get(&Frame::NULL)
        .unwrap()
        .bytes
        .clone();
    let malformed_frame = vec![2_u8, 0_u8];
    let input = Input {
        fingerprint: None,
        start_frame: Frame::new(0),
        ack_frame: Frame::new(0),
        blank_reference: false,
        bytes: crate::network::compression::encode(&reference, std::iter::once(&malformed_frame)),
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    };
    let inputs_before = protocol.recv_inputs.len();
    let pending_before = protocol.pending_output.len();

    protocol.on_input(&input);

    assert_eq!(protocol.recv_inputs.len(), inputs_before);
    assert_eq!(protocol.pending_output.len(), pending_before);
    assert_eq!(protocol.last_acked_input.frame, Frame::NULL);
    assert!(
        protocol.event_queue.is_empty(),
        "protocol.event_queue is expected to be empty"
    );
}

/// Test frame gap boundary: gap of exactly 2 is rejected
#[test]
fn on_input_boundary_gap_of_two_is_rejected() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();

    // Complete sync
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        protocol.on_sync_reply(header, matching_sync_reply(&protocol, random));
    }

    // Set up: we have frame 5
    protocol.recv_inputs.insert(
        Frame::new(5),
        InputBytes {
            frame: Frame::new(5),
            bytes: vec![5u8; 4],
        },
    );

    // Try to receive frame 7 (gap of 2 - we're missing frame 6)
    let input = Input {
        fingerprint: None,
        start_frame: Frame::new(7), // last_recv_frame() + 1 = 6, but we have 7 < 6 is false
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: vec![1, 2, 3, 4], // Won't be decoded anyway
        peer_connect_status: vec![ConnectionStatus::default(); 2],
    };

    let inputs_before = protocol.recv_inputs.len();
    protocol.event_queue.clear();
    protocol.on_input(&input);

    // Verify: no new inputs were added
    assert_eq!(
        protocol.recv_inputs.len(),
        inputs_before,
        "Gap of 2 should be rejected"
    );
    assert!(!protocol.recv_inputs.contains_key(&Frame::new(7)));
}

// ==========================================
// Input Frame Consistency Tests
// ==========================================

/// Test that from_inputs handles frame consistency correctly.
///
/// When frames are inconsistent, the function logs a warning violation
/// but continues processing using the first non-NULL frame. This is
/// safe because the serialized input data is still correct - only the
/// frame metadata is inconsistent.
#[test]
fn from_inputs_handles_inconsistent_frames_gracefully() {
    use std::collections::BTreeMap;

    // Test 1: Consistent frames work correctly
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput {
            frame: Frame::new(5),
            input: TestInput { inp: 1 },
        },
    );
    inputs.insert(
        PlayerHandle::new(1),
        PlayerInput {
            frame: Frame::new(5), // Same frame - no violation
            input: TestInput { inp: 2 },
        },
    );

    let result = InputBytes::from_inputs::<TestConfig>(2, &inputs);
    assert!(
        !result.bytes.is_empty(),
        "Should produce bytes for consistent frames"
    );
    assert_eq!(result.frame, Frame::new(5));

    // Test 2: Inconsistent frames still produce valid output
    // (with a warning violation logged)
    let mut inconsistent_inputs = BTreeMap::new();
    inconsistent_inputs.insert(
        PlayerHandle::new(0),
        PlayerInput {
            frame: Frame::new(5),
            input: TestInput { inp: 1 },
        },
    );
    inconsistent_inputs.insert(
        PlayerHandle::new(1),
        PlayerInput {
            frame: Frame::new(7), // Different frame - logs warning but continues
            input: TestInput { inp: 2 },
        },
    );

    let result = InputBytes::from_inputs::<TestConfig>(2, &inconsistent_inputs);
    // Should still produce valid bytes - the serialized input data is correct
    assert!(
        !result.bytes.is_empty(),
        "Should still produce bytes for inconsistent frames"
    );
    // Uses the first non-NULL frame (from player 0)
    assert_eq!(result.frame, Frame::new(5));
}

/// Test that from_inputs handles consistent frames correctly
#[test]
fn from_inputs_accepts_consistent_frames() {
    use std::collections::BTreeMap;

    // Add inputs with consistent frames
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput {
            frame: Frame::new(5),
            input: TestInput { inp: 1 },
        },
    );
    inputs.insert(
        PlayerHandle::new(1),
        PlayerInput {
            frame: Frame::new(5), // Same frame
            input: TestInput { inp: 2 },
        },
    );

    let result = InputBytes::from_inputs::<TestConfig>(2, &inputs);

    assert!(
        !result.bytes.is_empty(),
        "result.bytes is expected to be non-empty"
    );
    assert_eq!(result.frame, Frame::new(5));
}

/// Test that from_inputs handles NULL frames as wildcard
#[test]
fn from_inputs_null_frame_is_wildcard() {
    use std::collections::BTreeMap;

    let mut inputs = BTreeMap::new();

    // Add input with real frame and one with NULL
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput {
            frame: Frame::new(5),
            input: TestInput { inp: 1 },
        },
    );
    inputs.insert(
        PlayerHandle::new(1),
        PlayerInput {
            frame: Frame::NULL, // NULL frame should be skipped in consistency check
            input: TestInput { inp: 2 },
        },
    );

    let result = InputBytes::from_inputs::<TestConfig>(2, &inputs);

    // Should work without violation
    assert!(
        !result.bytes.is_empty(),
        "result.bytes is expected to be non-empty"
    );
    assert_eq!(result.frame, Frame::new(5));
}

// ==========================================
// SyncConfig Tests
// ==========================================

#[test]
fn sync_config_default_values() {
    let config = SyncConfig::default();
    assert_eq!(config.num_sync_packets, 5);
    assert_eq!(config.sync_retry_interval, Duration::from_millis(200));
    assert_eq!(config.sync_timeout, Some(Duration::from_secs(20)));
    assert_eq!(config.running_retry_interval, Duration::from_millis(200));
    assert_eq!(config.keepalive_interval, Duration::from_millis(200));
}

#[test]
fn sync_config_high_latency_preset() {
    let config = SyncConfig::high_latency();
    assert_eq!(config.num_sync_packets, 5);
    assert_eq!(config.sync_retry_interval, Duration::from_millis(400));
    assert_eq!(config.sync_timeout, Some(Duration::from_secs(10)));
    assert_eq!(config.running_retry_interval, Duration::from_millis(400));
    assert_eq!(config.keepalive_interval, Duration::from_millis(400));
}

#[test]
fn sync_config_lossy_preset() {
    let config = SyncConfig::lossy();
    assert_eq!(config.num_sync_packets, 8);
    assert_eq!(config.sync_retry_interval, Duration::from_millis(200));
    assert_eq!(config.sync_timeout, Some(Duration::from_secs(10)));
}

#[test]
fn sync_config_lan_preset() {
    let config = SyncConfig::lan();
    assert_eq!(config.num_sync_packets, 3);
    assert_eq!(config.sync_retry_interval, Duration::from_millis(100));
    assert_eq!(config.sync_timeout, Some(Duration::from_secs(5)));
}

#[test]
#[allow(clippy::wildcard_enum_match_arm)]
fn protocol_uses_custom_num_sync_packets() {
    let custom_config = SyncConfig {
        num_sync_packets: 3,
        ..SyncConfig::default()
    };

    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        custom_config,
        ProtocolConfig::default(),
    );

    protocol.synchronize().unwrap();

    // Simulate 3 successful sync roundtrips
    for i in 0..3 {
        let request_msg = protocol.send_queue.pop_back().unwrap();
        let random = match request_msg.body {
            MessageBody::SyncRequest(req) => req.random_request,
            _ => panic!("Expected SyncRequest"),
        };

        let reply = Message {
            header: MessageHeader::new(42),
            body: MessageBody::SyncReply(matching_sync_reply(&protocol, random)),
        };
        protocol.handle_message(&reply);

        // Check events
        let events: Vec<_> = protocol.poll(&[]).collect();
        if i < 2 {
            // Should get Synchronizing events for first 2 roundtrips
            assert!(events.iter().any(
                |e| matches!(e, Event::Synchronizing { total: 3, count, .. } if *count == i + 1)
            ));
        } else {
            // Final roundtrip should produce Synchronized
            assert!(events.iter().any(|e| matches!(e, Event::Synchronized)));
        }
    }

    assert!(protocol.is_running());
}

#[test]
fn sync_config_equality() {
    let config1 = SyncConfig::default();
    let config2 = SyncConfig::default();
    let config3 = SyncConfig::lan();

    assert_eq!(config1, config2);
    assert_ne!(config1, config3);
}

#[test]
fn sync_config_clone() {
    let config = SyncConfig::high_latency();
    let cloned = config;
    assert_eq!(config, cloned);
}

// ==========================================
// ProtocolConfig Tests
// ==========================================

#[test]
fn protocol_config_default_values() {
    let config = ProtocolConfig::default();
    assert_eq!(config.quality_report_interval, Duration::from_millis(200));
    assert_eq!(config.shutdown_delay, Duration::from_secs(5));
    assert_eq!(config.max_checksum_history, 32);
    assert_eq!(config.pending_output_limit, 256);
    assert_eq!(config.sync_retry_warning_threshold, 10);
    assert_eq!(config.sync_duration_warning_ms, 3000);
}

#[test]
fn protocol_config_competitive_preset() {
    let config = ProtocolConfig::competitive();
    assert_eq!(config.quality_report_interval, Duration::from_millis(100));
    assert_eq!(config.shutdown_delay, Duration::from_secs(3));
    assert_eq!(config.max_checksum_history, 32);
    assert_eq!(config.pending_output_limit, 256);
    assert_eq!(config.sync_retry_warning_threshold, 10);
    assert_eq!(config.sync_duration_warning_ms, 2000);
}

#[test]
fn protocol_config_high_latency_preset() {
    let config = ProtocolConfig::high_latency();
    assert_eq!(config.quality_report_interval, Duration::from_millis(400));
    assert_eq!(config.shutdown_delay, Duration::from_secs(10));
    assert_eq!(config.max_checksum_history, 64);
    assert_eq!(config.pending_output_limit, 256);
    assert_eq!(config.sync_retry_warning_threshold, 20);
    assert_eq!(config.sync_duration_warning_ms, 10000);
}

#[test]
fn protocol_config_debug_preset() {
    let config = ProtocolConfig::debug();
    assert_eq!(config.quality_report_interval, Duration::from_millis(500));
    assert_eq!(config.shutdown_delay, Duration::from_secs(30));
    assert_eq!(config.max_checksum_history, 128);
    assert_eq!(config.pending_output_limit, 256);
    assert_eq!(config.sync_retry_warning_threshold, 5);
    assert_eq!(config.sync_duration_warning_ms, 1000);
}

#[test]
fn protocol_config_equality() {
    let config1 = ProtocolConfig::default();
    let config2 = ProtocolConfig::default();
    let config3 = ProtocolConfig::competitive();

    assert_eq!(config1, config2);
    assert_ne!(config1, config3);
}

#[test]
fn protocol_config_clone() {
    let config = ProtocolConfig::high_latency();
    let cloned = config.clone();
    assert_eq!(config, cloned);
}

#[test]
fn protocol_config_new_same_as_default() {
    let config1 = ProtocolConfig::new();
    let config2 = ProtocolConfig::default();
    assert_eq!(config1, config2);
}

// ==========================================
// Ping Clock Tests
// ==========================================

/// Builds a `ProtocolConfig` whose clock reads `base + offset_ms`,
/// returning the shared offset handle so tests can advance virtual time.
fn injected_clock_config() -> (ProtocolConfig, Arc<std::sync::atomic::AtomicU64>) {
    let base = Instant::now();
    let offset_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let offset = Arc::clone(&offset_ms);
    let config = ProtocolConfig {
        clock: Some(Arc::new(move || {
            base + Duration::from_millis(offset.load(std::sync::atomic::Ordering::Relaxed))
        })),
        ..ProtocolConfig::default()
    };
    (config, offset_ms)
}

#[test]
fn ping_millis_starts_at_zero_with_injected_clock() {
    let (config, _offset) = injected_clock_config();
    let protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    assert_eq!(protocol.ping_millis(), 0);
}

#[test]
fn ping_millis_tracks_injected_clock_exactly() {
    let (config, offset) = injected_clock_config();
    let protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );

    offset.store(1_234, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(protocol.ping_millis(), 1_234);

    offset.store(10_000, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(protocol.ping_millis(), 10_000);
}

#[test]
fn ping_millis_without_injected_clock_is_monotonic() {
    let protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::default(),
    );

    let first = protocol.ping_millis();
    let second = protocol.ping_millis();
    assert!(
        second >= first,
        "monotonic clock must not go backwards (first={first}, second={second})"
    );
}

#[test]
fn on_quality_reply_updates_rtt_from_injected_clock() {
    let (config, offset) = injected_clock_config();
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );

    // Ping issued at t=100ms, reply processed at t=175ms => RTT 75ms.
    offset.store(100, std::sync::atomic::Ordering::Relaxed);
    let ping = protocol.ping_millis();
    offset.store(175, std::sync::atomic::Ordering::Relaxed);
    protocol.on_quality_reply(&QualityReply { pong: ping });

    assert_eq!(protocol.round_trip_time, 75);
}

#[test]
fn on_quality_reply_with_future_pong_saturates_to_zero() {
    let (config, _offset) = injected_clock_config();
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );

    // A pong larger than any timestamp this endpoint issued (e.g. a stale
    // packet from a previous endpoint era) must clamp to 0, not underflow.
    protocol.on_quality_reply(&QualityReply { pong: u128::MAX });
    assert_eq!(protocol.round_trip_time, 0);
}

// ==========================================
// Deterministic Protocol RNG Tests
// ==========================================

#[test]
fn connection_id_generation_rejects_every_forbidden_shape() {
    let mut candidates = std::collections::VecDeque::from([0, 0x1234_0000, 0xABCD_1234]);

    let conn_id = draw_valid_conn_id(|| candidates.pop_front().unwrap());

    assert_eq!(conn_id, 0xABCD_1234);
    assert!(candidates.is_empty(), "all candidates should be consumed");
}

/// A draw that never produces a valid shape must terminate at the bound and
/// fall back to a v1-valid ID instead of spinning endpoint construction.
#[test]
fn connection_id_generation_is_bounded_for_always_invalid_draws() {
    let mut draws = 0usize;
    let conn_id = draw_valid_conn_id(|| {
        draws += 1;
        0
    });

    assert_eq!(draws, MAX_CONN_ID_DRAWS as usize);
    assert!(super::super::is_valid_conn_id(conn_id));
}

#[test]
fn protocol_with_same_seed_produces_same_conn_id() {
    let seed = 12345u64;
    let config = ProtocolConfig::deterministic(seed);

    let protocol1: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );

    let protocol2: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::deterministic(seed),
    );

    assert_eq!(
        protocol1.conn_id, protocol2.conn_id,
        "Same seed should produce same conn_id number"
    );
}

#[test]
fn protocol_with_different_seeds_produces_different_conn_ids() {
    let protocol1: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::deterministic(1),
    );

    let protocol2: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::deterministic(2),
    );

    assert_ne!(
        protocol1.conn_id, protocol2.conn_id,
        "Different seeds should produce different conn_id numbers (with very high probability)"
    );
}

#[test]
fn protocol_without_seed_still_works() {
    // When no seed is provided, protocol should still initialize successfully
    let protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::default(), // No seed
    );

    // Connection ID should be non-zero
    assert_ne!(
        protocol.conn_id, 0,
        "Connection ID number should never be zero"
    );
    assert_ne!(
        protocol.conn_id & 0xFFFF,
        0,
        "Connection ID low 16 bits must never be zero"
    );
}

/// Session-33 round-6 era-fence pin (adjacent-era case): a deterministic
/// (seeded) endpoint that re-arms for a hot-join rejoin must NOT reuse the
/// previous era's conn_id. A naive rebuild re-seeds identically and reuses it — a
/// still-live vacating peer (which holds the old conn_id as its learned
/// `remote_conn_id`) then answers the rearmed handshake, the endpoint locks onto
/// the doomed peer, and the real rejoiner is filtered out forever. The fence
/// must also stay deterministic: identical seed + identical history must yield
/// the identical rebuilt conn_id. (The monotonic counter that now backs the fence
/// also closes the *non-adjacent* multi-era case — see
/// `rearm_for_rejoin_era_fence_never_reuses_any_recent_era_conn_id`.)
#[test]
#[cfg(feature = "hot-join")]
fn rearm_for_rejoin_era_fence_never_reuses_previous_conn_id_and_stays_deterministic() {
    let seed = 12345u64;
    let mut protocol1: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::deterministic(seed),
    );
    let mut protocol2: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::deterministic(seed),
    );
    let old_conn_id = protocol1.conn_id;
    assert_eq!(
        protocol1.conn_id, protocol2.conn_id,
        "precondition: seeded twins start with the identical conn_id"
    );

    protocol1
        .rearm_for_rejoin()
        .expect("rearm rebuilds the endpoint");
    protocol2
        .rearm_for_rejoin()
        .expect("rearm rebuilds the endpoint");

    assert_ne!(
        protocol1.conn_id, old_conn_id,
        "era fence: the rebuilt endpoint must never reuse the previous era's conn_id"
    );
    assert_ne!(
        protocol1.conn_id, 0,
        "conn_id stays non-zero across the rearm"
    );
    assert_eq!(
            protocol1.conn_id, protocol2.conn_id,
            "the era fence preserves determinism: identical seed + history => identical rebuilt conn_id"
        );
    assert_eq!(
        protocol1.state,
        ProtocolState::Synchronizing,
        "rearm re-enters Synchronizing"
    );
}

/// Multi-era conn_id-recurrence hardening (`N-PLAYER-DESYNC-AUDIT.md`): the era
/// fence is a **monotonic** per-endpoint counter, so across many rejoins the
/// rebuilt conn_id never recurs while walking the valid 32-bit namespace — not merely
/// differing from the *immediately-previous* era. The pre-fix fence re-rolled
/// a fresh random conn_id and excluded **only the single previous era's value**,
/// so a non-adjacent era could reuse an earlier era's conn_id; a still-live ghost
/// peer from that earlier era (holding it as its learned `remote_conn_id`) would
/// then answer the rebuilt handshake and wedge the rejoin. This test drives far
/// enough rejoins to exercise the deterministic fence while keeping the test
/// bounded. The successor is collision-free across all `2^32 - 2^16` valid
/// connection IDs by construction.
#[test]
#[cfg(feature = "hot-join")]
fn rearm_for_rejoin_era_fence_never_reuses_any_recent_era_conn_id() {
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::deterministic(0x00C0_FFEE),
    );

    // A bounded but meaningful sample of the 32-bit successor sequence.
    const REJOINS: usize = 1024;

    // alloc-bound: fixed 1024-entry sample of the 32-bit successor sequence.
    let mut seen = std::collections::HashSet::with_capacity(REJOINS + 1);
    seen.insert(protocol.conn_id);
    let mut prev = protocol.conn_id;
    for i in 0..REJOINS {
        protocol
            .rearm_for_rejoin()
            .expect("rearm rebuilds the endpoint");
        let conn_id = protocol.conn_id;
        assert!(
            super::super::is_valid_conn_id(conn_id),
            "conn_id stays v1-valid at rejoin {i}"
        );
        assert_ne!(
            conn_id, prev,
            "conn_id differs from the immediately-previous era at rejoin {i}"
        );
        assert!(
            seen.insert(conn_id),
            "era fence breached: conn_id {conn_id} recurred within {REJOINS} rejoins \
                 (a still-live ghost from that earlier era could answer it) at rejoin {i}"
        );
        prev = conn_id;
    }
}

/// The monotonic era fence advances the conn_id by exactly one (wrapping past the
/// reserved `0`) on every rejoin — a deterministic, self-evidently
/// collision-free step that stays reproducible under a seed. RED on the pre-fix
/// random re-roll (which equals the valid successor only with probability
/// `1 / (2^32 - 2^16)`).
#[test]
#[cfg(feature = "hot-join")]
fn rearm_for_rejoin_era_conn_id_advances_by_monotonic_step() {
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::deterministic(7),
    );
    for i in 0..8 {
        let old = protocol.conn_id;
        protocol
            .rearm_for_rejoin()
            .expect("rearm rebuilds the endpoint");
        let expected = super::super::next_conn_id(old);
        assert_eq!(
            protocol.conn_id, expected,
            "rejoin {i}: conn_id advances by a monotonic step (old {old} -> {expected})"
        );
    }
}

/// Wrap-around pin for the monotonic era fence: when the previous era's conn_id
/// is `u32::MAX`, the next era must skip the reserved `0` and land on `1` — a
/// `0` would violate the never-zero conn_id invariant and, on the wire, collide
/// with the "conn_id not yet learned" sentinel (`remote_conn_id == 0` accepts
/// only synchronization traffic). The boundary is forced directly (walking the full namespace would
/// be far too slow). This pins the `0 => 1` arm: mutating it to `0 => 0` turns
/// this test RED.
#[test]
#[cfg(feature = "hot-join")]
fn rearm_for_rejoin_era_conn_id_wraps_past_zero_to_one() {
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::deterministic(1),
    );
    protocol.conn_id = u32::MAX;
    protocol
        .rearm_for_rejoin()
        .expect("rearm rebuilds the endpoint");
    assert_eq!(
        protocol.conn_id, 1,
        "u32::MAX + 1 must skip the reserved 0 and land on 1"
    );
    assert_ne!(protocol.conn_id, 0, "the wrapped era conn_id is never zero");

    // The counter keeps stepping monotonically from there.
    protocol
        .rearm_for_rejoin()
        .expect("rearm rebuilds the endpoint");
    assert_eq!(
        protocol.conn_id, 2,
        "the counter continues monotonically after the wrap"
    );
}

#[test]
#[cfg(feature = "hot-join")]
fn rearm_for_rejoin_era_conn_id_skips_forbidden_low_bits() {
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::deterministic(1),
    );
    protocol.conn_id = 0x0000_FFFF;

    protocol
        .rearm_for_rejoin()
        .expect("rearm rebuilds the endpoint");

    assert_eq!(protocol.conn_id, 0x0001_0001);
    assert!(super::super::is_valid_conn_id(protocol.conn_id));
}

/// The monotonic conn_id no longer consults the protocol RNG, so the RNG carry
/// across the rebuild (`rebuilt.protocol_rng = self.protocol_rng.take()`) now
/// exists solely to keep the unrelated sync-request IDs reproducible and
/// flowing: a rearmed seeded endpoint CONTINUES its stream rather than
/// resetting to the seed origin. This pins that carry as load-bearing — a
/// rearmed endpoint's post-rearm sync-request IDs differ from a freshly-built
/// endpoint with the same seed (proving the stream did not reset), while two
/// seeded twins with identical history produce identical post-rearm streams
/// (proving determinism). Deleting the carry (re-seeding on rebuild) makes the
/// rearmed stream reset to the origin and turns the inequality RED.
#[test]
#[cfg(feature = "hot-join")]
fn rearm_for_rejoin_continues_rng_stream_for_sync_requests() {
    let seed = 4242u64;
    let mk = || -> UdpProtocol<TestConfig> {
        create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        )
    };

    // A fresh endpoint's sync-request IDs come from the seed origin.
    let mut fresh = mk();
    fresh.synchronize().expect("synchronize");
    let fresh_requests = fresh.sync_random_requests.clone();
    assert!(
        !fresh_requests.is_empty(),
        "synchronize populates sync-request IDs"
    );

    // A rearmed endpoint first advances its stream (the pre-rearm synchronize),
    // then carries it across the rebuild, so its post-rearm IDs come from the
    // advanced position rather than the origin.
    let mut rearmed = mk();
    rearmed
        .synchronize()
        .expect("pre-rearm synchronize advances the stream");
    rearmed
        .rearm_for_rejoin()
        .expect("rearm carries the stream");
    let rearmed_requests = rearmed.sync_random_requests.clone();

    // Determinism: an identical-history twin yields the identical stream.
    let mut twin = mk();
    twin.synchronize().expect("synchronize");
    twin.rearm_for_rejoin().expect("rearm");
    assert_eq!(
        rearmed_requests, twin.sync_random_requests,
        "identical seed + history => identical post-rearm sync-request IDs"
    );

    // Load-bearing carry: the rearmed stream did NOT reset to the seed origin.
    assert_ne!(
            rearmed_requests, fresh_requests,
            "the carried RNG stream continues past the pre-rearm draws (it does not reset to the seed origin)"
        );
}

/// End-to-end consequence of the monotonic era fence (the audit's "the
/// stale-era packet is still filtered AND a live packet is not"): a still-live
/// ghost peer that synchronized against an EARLY era of our endpoint (and so
/// holds that era's conn_id as its learned `remote_conn_id`) filters out every
/// packet the rebuilt endpoint now sends under its current-era conn_id — so it
/// can never answer and wedge the rejoin — while a packet carrying the conn_id it
/// actually learned is still accepted (the filter discriminates, it does not
/// blanket-drop). The red-green proof that the current era is distinct from
/// every recent era lives in
/// `rearm_for_rejoin_era_fence_never_reuses_any_recent_era_conn_id`; this test
/// pins the wire-level behaviour that distinctness buys. (It passes on both
/// pre- and post-fix code — the filter logic is unchanged; only the upstream
/// era distinctness the fix guarantees is what this behaviour relies on.)
#[test]
#[cfg(feature = "hot-join")]
fn rearm_for_rejoin_ghost_from_early_era_filters_rebuilt_endpoints_current_conn_id() {
    // Our endpoint walks through several eras of rejoin.
    let mut ours: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ProtocolConfig::deterministic(99),
    );
    let early_era_conn_id = ours.conn_id;
    let mut prior = vec![early_era_conn_id];
    for _ in 0..5 {
        ours.rearm_for_rejoin()
            .expect("rearm rebuilds the endpoint");
        prior.push(ours.conn_id);
    }
    let current_conn_id = ours.conn_id;
    // The current era is distinct from EVERY prior era (the fence's guarantee).
    let priors_before_current = &prior[..prior.len() - 1];
    assert!(
            !priors_before_current.contains(&current_conn_id),
            "current era conn_id {current_conn_id} must differ from all prior eras {priors_before_current:?}"
        );

    // A ghost peer that synchronized against our EARLIEST era, so it holds that
    // era's conn_id as its learned `remote_conn_id`.
    let (ghost_config, ghost_clock) = mutable_clock_config();
    let mut ghost: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        ghost_config,
    );
    ghost.synchronize().unwrap();
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *ghost.sync_random_requests.iter().next().unwrap();
        ghost.on_sync_reply(
            MessageHeader::new(early_era_conn_id),
            matching_sync_reply(&ghost, random),
        );
    }
    assert_eq!(ghost.remote_conn_id, early_era_conn_id);

    // The rebuilt endpoint's current-era packet is FILTERED by the ghost: no
    // observable state change (the ghost cannot answer it -> cannot wedge us).
    ghost.send_queue.clear();
    let last_recv_before = ghost.last_recv_time;
    ghost.handle_message(&Message {
        header: MessageHeader::new(current_conn_id),
        body: MessageBody::KeepAlive,
    });
    assert!(
        ghost.send_queue.is_empty(),
        "ghost must filter the rebuilt endpoint's current-era conn_id"
    );
    assert_eq!(
        ghost.last_recv_time, last_recv_before,
        "a filtered packet does not refresh the ghost's recv clock"
    );

    // The filter discriminates rather than blanket-dropping: a packet carrying
    // the conn_id the ghost actually learned is still accepted.
    let accepted_recv_time = advance_test_clock(&ghost_clock, Duration::from_millis(1));
    ghost.handle_message(&Message {
        header: MessageHeader::new(early_era_conn_id),
        body: MessageBody::KeepAlive,
    });
    assert_eq!(
        ghost.last_recv_time, accepted_recv_time,
        "accepted packets refresh the ghost's recv clock to the injected time"
    );
    assert!(
        ghost.last_recv_time > last_recv_before,
        "ghost still accepts a packet carrying its learned conn_id"
    );
}

#[test]
fn protocol_new_rejects_zero_byte_input_type() {
    let result = UdpProtocol::<UnitInputConfig>::new(
        vec![PlayerHandle::new(0)],
        test_addr(),
        2,
        1,
        PredictionWindow::new(8),
        crate::input_queue::INPUT_QUEUE_LENGTH,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::Off,
        SyncConfig::default(),
        ProtocolConfig::default(),
        TimeSyncConfig::default(),
    );

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured {
            kind: SerializationErrorKind::InputSerializedSizeZero
        })
    ));
}

#[test]
fn protocol_input_frame_wire_size_rejects_frame_larger_than_decode_cap() {
    assert!(matches!(
        validate_input_frame_wire_size(rle::DEFAULT_MAX_DECODED_LEN + 1, 1),
        Err(FortressError::SerializationErrorStructured {
            kind: SerializationErrorKind::InputSerializedFrameTooLarge {
                frame_len,
                max
            }
        }) if frame_len == rle::DEFAULT_MAX_DECODED_LEN + 1
            && max == rle::DEFAULT_MAX_DECODED_LEN
    ));

    assert!(matches!(
        validate_input_frame_wire_size(2, usize::MAX),
        Err(FortressError::SerializationErrorStructured {
            kind: SerializationErrorKind::InputSerializedFrameTooLarge {
                frame_len: usize::MAX,
                max
            }
        }) if max == rle::DEFAULT_MAX_DECODED_LEN
    ));
}

#[test]
fn protocol_new_rejects_local_input_frame_larger_than_decode_cap() {
    let local_players = (rle::DEFAULT_MAX_DECODED_LEN / 4) + 1;
    let result = UdpProtocol::<TestConfig>::new(
        vec![PlayerHandle::new(0)],
        test_addr(),
        local_players,
        local_players,
        PredictionWindow::new(8),
        crate::input_queue::INPUT_QUEUE_LENGTH,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::Off,
        SyncConfig::default(),
        ProtocolConfig::default(),
        TimeSyncConfig::default(),
    );

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured {
            kind: SerializationErrorKind::InputSerializedFrameTooLarge {
                frame_len,
                max
            }
        }) if frame_len == local_players * 4 && max == rle::DEFAULT_MAX_DECODED_LEN
    ));
}

#[test]
fn protocol_conn_id_is_always_v1_valid() {
    for seed in 0..100 {
        let protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );
        assert!(
            super::super::is_valid_conn_id(protocol.conn_id),
            "connection ID should satisfy every v1 constraint (seed={seed})"
        );
    }
}

#[test]
fn protocol_uses_custom_clock() {
    use crate::sessions::config::ClockFn;
    use std::sync::Arc;

    let fixed_time = Instant::now();
    let clock: ClockFn = Arc::new(move || fixed_time);
    let config = ProtocolConfig {
        clock: Some(clock),
        ..ProtocolConfig::default()
    };
    let protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );

    // The protocol's now() should return our fixed time, not the real clock
    let returned_time = protocol.now();
    assert_eq!(
        returned_time, fixed_time,
        "Protocol should use the injected clock function"
    );
}

/// Regression: when `pending_output` is at the configured limit,
/// `enqueue_replicated_input` must refuse to push (to avoid overflow)
/// and reach the violation-reporting branch. The observable side-effect
/// is that `pending_output.len()` stays at the limit, which this test
/// asserts directly.
///
/// **On capturing the violation itself:** `report_violation!` routes
/// only through the global `TracingObserver` (see
/// `src/telemetry.rs:763-812`); it does not push into a thread-local
/// `CollectingObserver`, and there is no `report_violation_to!`
/// override accepting an observer at the call site here. Capturing the
/// emitted `SpecViolation` therefore requires installing a
/// `tracing-subscriber` layer that filters on the macro's structured
/// fields, which no other unit test in this file does. Adding that
/// infrastructure would be a strictly larger change than the
/// regression this test guards. The contract callers actually depend
/// on is "the entry is dropped instead of overflowing
/// `pending_output`", which is exactly what is asserted below; the
/// `report_violation!` call immediately precedes the `return;` in
/// straight-line control flow, so the side-effect-only assertion (no
/// push past the limit) is sufficient to prove the violation branch
/// was taken.
#[test]
fn enqueue_replicated_input_drops_entry_when_pending_output_full() {
    let small_limit: usize = 4;
    let config = ProtocolConfig {
        pending_output_limit: small_limit,
        ..ProtocolConfig::default()
    };
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    // Drive the protocol to the Running state so `enqueue_replicated_input`
    // executes the limit check (it is a no-op pre-Running).
    protocol.synchronize().unwrap();
    for _ in 0..TEST_NUM_SYNC_PACKETS {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        let reply = matching_sync_reply(&protocol, random);
        protocol.on_sync_reply(header, reply);
    }
    assert!(protocol.is_running());

    // Fill `pending_output` directly up to the configured limit.
    for i in 0..small_limit {
        protocol.pending_output.push_back(InputBytes {
            frame: Frame::new(i as i32),
            bytes: vec![i as u8; 4],
        });
    }
    assert_eq!(protocol.pending_output.len(), small_limit);

    // Try to enqueue one more — must hit the overflow guard, drop the
    // entry, and leave `pending_output` unchanged.
    let mut inputs: BTreeMap<PlayerHandle, PlayerInput<TestInput>> = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(Frame::new(small_limit as i32), TestInput { inp: 7 }),
    );
    protocol.enqueue_replicated_input(&inputs);

    assert_eq!(
        protocol.pending_output.len(),
        small_limit,
        "enqueue_replicated_input must not push past pending_output_limit"
    );
}

#[test]
fn enqueue_replicated_input_reports_input_serialization_failure() {
    let observer = Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope = crate::telemetry::push_violation_observer(
        Arc::clone(&observer) as Arc<dyn crate::telemetry::ViolationObserver>
    );
    let mut protocol: UdpProtocol<FailingInputConfig> = UdpProtocol::new(
        vec![PlayerHandle::new(0)],
        test_addr(),
        2,
        1,
        PredictionWindow::new(8),
        crate::input_queue::INPUT_QUEUE_LENGTH,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::Off,
        SyncConfig::default(),
        ProtocolConfig::default(),
        TimeSyncConfig::default(),
    )
    .expect("failing-input endpoint constructs with a valid default");
    protocol.force_running_for_tests();
    let mut inputs: BTreeMap<PlayerHandle, PlayerInput<FailingInput>> = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(Frame::new(0), FailingInput { fail: true }),
    );

    protocol.enqueue_replicated_input(&inputs);

    assert!(
        InputBytes::try_from_inputs::<FailingInputConfig>(2, &inputs).is_err(),
        "the failing serializer must refuse the input map"
    );
    assert_eq!(
        protocol.pending_output.len(),
        0,
        "a failed serialization must not stage wire bytes"
    );
    let messages: Vec<String> = observer
        .violations()
        .into_iter()
        .map(|violation| violation.message)
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message
                .contains("enqueue_replicated_input failed to serialize input bytes")),
        "{messages:?}"
    );
}

#[test]
fn send_input_disconnects_without_mutating_when_pending_output_full() {
    let small_limit: usize = 2;
    let config = ProtocolConfig {
        pending_output_limit: small_limit,
        ..ProtocolConfig::default()
    };
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.send_queue.clear();
    protocol.event_queue.clear();

    for i in 0..small_limit {
        protocol.pending_output.push_back(InputBytes {
            frame: Frame::new(i32::try_from(i).unwrap()),
            bytes: vec![u8::try_from(i).unwrap(); 4],
        });
    }

    let mut inputs: BTreeMap<PlayerHandle, PlayerInput<TestInput>> = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(
            Frame::new(i32::try_from(small_limit).unwrap()),
            TestInput { inp: 99 },
        ),
    );
    let connect_status = vec![ConnectionStatus::default(); 2];

    protocol.send_input(&inputs, &connect_status);

    assert_eq!(protocol.pending_output.len(), small_limit);
    assert!(
        protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be empty"
    );
    assert!(protocol
        .event_queue
        .iter()
        .any(|event| matches!(event, Event::Disconnected)));
}

/// #893: the shared-encoding send takes the same full-queue path as
/// `send_input`. The readiness check alone queues the disconnect, without an
/// encode, which is why sessions run it before encoding: a peer at its limit is
/// disconnected even when the inputs cannot be encoded.
#[test]
fn send_encoded_input_disconnects_without_mutating_when_pending_output_full() {
    let small_limit: usize = 2;
    let config = ProtocolConfig {
        pending_output_limit: small_limit,
        ..ProtocolConfig::default()
    };
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.send_queue.clear();
    protocol.event_queue.clear();
    for i in 0..small_limit {
        protocol.pending_output.push_back(InputBytes {
            frame: Frame::new(i32::try_from(i).unwrap()),
            bytes: vec![u8::try_from(i).unwrap(); 4],
        });
    }

    assert!(!protocol.ready_to_send_input());
    assert_eq!(
        protocol
            .event_queue
            .iter()
            .filter(|event| matches!(event, Event::Disconnected))
            .count(),
        1,
        "the readiness check alone must queue the disconnect"
    );
    protocol.event_queue.clear();

    let mut inputs: BTreeMap<PlayerHandle, PlayerInput<TestInput>> = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(
            Frame::new(i32::try_from(small_limit).unwrap()),
            TestInput { inp: 99 },
        ),
    );
    let mut shared_bytes = Vec::new();
    let frame = encode_shared_input::<TestConfig>(2, &inputs, &mut shared_bytes)
        .expect("fixed-width inputs encode");
    let connect_status = vec![ConnectionStatus::default(); 2];
    protocol.send_encoded_input(frame, &shared_bytes, &connect_status);

    assert_eq!(protocol.pending_output.len(), small_limit);
    assert!(
        protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be empty"
    );
    assert!(protocol
        .event_queue
        .iter()
        .any(|event| matches!(event, Event::Disconnected)));
}

#[test]
fn send_encoded_input_when_not_running_does_nothing() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.spare_input_buffers = vec![vec![7; 4]];

    protocol.send_encoded_input(Frame::new(0), &[0; 4], &[ConnectionStatus::default(); 2]);

    assert!(protocol.send_queue.is_empty());
    assert!(protocol.pending_output.is_empty());
    assert!(protocol.event_queue.is_empty());
    assert_eq!(
        protocol.spare_input_buffers,
        [vec![7_u8; 4]],
        "a refused send must not consume a spare buffer"
    );
}

/// #893: an endpoint fed the session's shared encoding queues and sends exactly
/// what one that encodes for itself does, across a single-frame ack and a
/// multi-frame ack, and its queued copy reuses a buffer an ack freed. The
/// multi-frame ack keeps every buffer it frees (#1094).
#[test]
fn send_encoded_input_matches_send_input_across_acks() {
    let running = || {
        let mut protocol: UdpProtocol<TestConfig> =
            create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
        protocol.synchronize().unwrap();
        complete_test_sync(&mut protocol);
        protocol.send_queue.clear();
        protocol
    };
    let mut own = running();
    let mut shared = running();
    let connect_status = vec![ConnectionStatus::default(); 2];
    let mut shared_bytes = Vec::new();
    let mut reused = 0_usize;
    for frame in 0..8_i32 {
        let mut inputs: BTreeMap<PlayerHandle, PlayerInput<TestInput>> = BTreeMap::new();
        inputs.insert(
            PlayerHandle::new(0),
            PlayerInput::new(
                Frame::new(frame),
                TestInput {
                    inp: u32::try_from(frame).unwrap() * 3 + 1,
                },
            ),
        );
        own.send_input(&inputs, &connect_status);
        let encoded = encode_shared_input::<TestConfig>(2, &inputs, &mut shared_bytes)
            .expect("fixed-width inputs encode");
        assert_eq!(encoded, Frame::new(frame));
        let spare = shared.spare_input_buffers.last().map(Vec::as_ptr);
        let spares_before = shared.spare_input_buffers.len();
        shared.send_encoded_input(encoded, &shared_bytes, &connect_status);

        let queued = shared
            .pending_output
            .back()
            .expect("the shared send queues the frame");
        if let Some(spare) = spare {
            assert_eq!(
                queued.bytes.as_ptr(),
                spare,
                "frame {frame} must reuse a buffer an ack freed"
            );
            assert_eq!(shared.spare_input_buffers.len(), spares_before - 1);
            reused += 1;
        }
        let pending = |protocol: &UdpProtocol<TestConfig>| -> Vec<(Frame, Vec<u8>)> {
            protocol
                .pending_output
                .iter()
                .map(|input| (input.frame, input.bytes.clone()))
                .collect()
        };
        assert_eq!(
            pending(&own),
            pending(&shared),
            "frame {frame} pending output"
        );
        let own_bodies: Vec<MessageBody> = own.send_queue.drain(..).map(|m| m.body).collect();
        let shared_bodies: Vec<MessageBody> = shared.send_queue.drain(..).map(|m| m.body).collect();
        assert!(!own_bodies.is_empty(), "frame {frame} must send its input");
        assert_eq!(own_bodies, shared_bodies, "frame {frame} wire bodies");

        // Acknowledge one frame after frame 2, then five at once after frame 6.
        let ack = match frame {
            2 => Some(0),
            6 => Some(5),
            _ => None,
        };
        if let Some(ack) = ack {
            let pending_before = shared.pending_output.len();
            let spares_before = shared.spare_input_buffers.len();
            own.apply_ack_frame(Frame::new(ack));
            shared.apply_ack_frame(Frame::new(ack));
            assert_eq!(
                shared.spare_input_buffers.len() - spares_before,
                pending_before - shared.pending_output.len(),
                "the ack of frame {ack} must keep every buffer it frees"
            );
            assert_eq!(own.last_acked_input.frame, shared.last_acked_input.frame);
            assert_eq!(own.last_acked_input.bytes, shared.last_acked_input.bytes);
        }
    }
    assert_eq!(reused, 2, "the sends after each ack reuse its buffer");
    assert_eq!(shared.pending_output.len(), 2);
    assert_eq!(
        shared.spare_input_buffers.len(),
        4,
        "frame 7 reuses one of the five buffers the five-frame ack freed"
    );
}

/// #1094: an ack keeps at most `pending_output_limit` spare input buffers, so
/// the pool cannot outgrow the queue its buffers came from.
#[test]
fn ack_keeps_at_most_pending_output_limit_spare_buffers() {
    let limit: usize = 3;
    let config = ProtocolConfig {
        pending_output_limit: limit,
        ..ProtocolConfig::default()
    };
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    let connect_status = vec![ConnectionStatus::default(); 2];
    let mut shared_bytes = Vec::new();
    for frame in 0..i32::try_from(limit).unwrap() {
        let mut inputs: BTreeMap<PlayerHandle, PlayerInput<TestInput>> = BTreeMap::new();
        inputs.insert(
            PlayerHandle::new(0),
            PlayerInput::new(Frame::new(frame), TestInput { inp: 1 }),
        );
        let encoded = encode_shared_input::<TestConfig>(2, &inputs, &mut shared_bytes)
            .expect("fixed-width inputs encode");
        protocol.send_encoded_input(encoded, &shared_bytes, &connect_status);
    }
    assert_eq!(protocol.pending_output.len(), limit);
    // One short of the limit, so the ack can keep exactly one more.
    protocol.spare_input_buffers = vec![vec![9; 4], vec![9; 4]];

    protocol.apply_ack_frame(Frame::new(i32::try_from(limit).unwrap() - 1));

    assert!(protocol.pending_output.is_empty());
    assert_eq!(
        protocol.spare_input_buffers.len(),
        limit,
        "the ack must keep buffers only up to the pending-output limit"
    );
}

#[test]
fn send_pending_output_encodes_only_configured_frame_prefix() {
    let small_limit: usize = 3;
    let pending_count: usize = 6;
    let config = ProtocolConfig {
        pending_output_limit: small_limit,
        ..ProtocolConfig::default()
    };
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.send_queue.clear();

    for i in 0..pending_count {
        protocol.pending_output.push_back(InputBytes {
            frame: Frame::new(i32::try_from(i).unwrap()),
            bytes: u32::try_from(i + 1).unwrap().to_le_bytes().to_vec(),
        });
    }
    let expected: Vec<_> = protocol
        .pending_output
        .iter()
        .take(small_limit)
        .map(|input| input.bytes.clone())
        .collect();
    let connect_status = vec![ConnectionStatus::default(); 2];

    protocol.send_pending_output(&connect_status);

    assert_eq!(protocol.send_queue.len(), 1);
    let body = queued_input_body(&protocol);
    assert_eq!(body.start_frame, Frame::new(0));
    let max_decoded_input_bytes = input_batch_decoded_byte_limit(
        protocol.last_acked_input.bytes.len(),
        protocol.protocol_config.pending_output_limit,
    )
    .unwrap();
    let decoded = crate::network::compression::decode_with_max_len(
        &protocol.last_acked_input.bytes,
        &body.bytes,
        max_decoded_input_bytes,
    )
    .unwrap();

    assert_eq!(decoded, expected);
    assert_eq!(decoded.len(), small_limit);
    assert_eq!(protocol.pending_output.len(), pending_count);
}

#[test]
fn send_pending_output_encodes_only_decoded_byte_cap_prefix() {
    let pending_limit: usize = 10;
    let decoded_byte_cap: usize = 18;
    let expected_batch_len: usize = decoded_byte_cap / std::mem::size_of::<TestInput>();
    let config = ProtocolConfig {
        pending_output_limit: pending_limit,
        ..ProtocolConfig::default()
    };
    let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
        vec![PlayerHandle::new(0)],
        2,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.send_queue.clear();

    for i in 0..pending_limit {
        protocol.pending_output.push_back(InputBytes {
            frame: Frame::new(i32::try_from(i).unwrap()),
            bytes: u32::try_from(i + 1).unwrap().to_le_bytes().to_vec(),
        });
    }
    let expected: Vec<_> = protocol
        .pending_output
        .iter()
        .take(expected_batch_len)
        .map(|input| input.bytes.clone())
        .collect();
    let connect_status = vec![ConnectionStatus::default(); 2];

    protocol.send_pending_output_with_decoded_byte_cap(&connect_status, decoded_byte_cap);

    assert_eq!(protocol.send_queue.len(), 1);
    let body = queued_input_body(&protocol);
    let decoded = crate::network::compression::decode_with_max_len(
        &protocol.last_acked_input.bytes,
        &body.bytes,
        decoded_byte_cap,
    )
    .unwrap();

    assert_eq!(decoded, expected);
    assert_eq!(decoded.len(), expected_batch_len);
    assert!(
        expected_batch_len < pending_limit,
        "test must exercise the byte-cap prefix, not the frame limit"
    );
}

#[test]
fn input_batch_len_for_limits_clamps_to_decoded_byte_cap() {
    assert_eq!(
        input_batch_len_for_limits(10, 4, 10, 18),
        Some(4),
        "18 decoded bytes can carry only four 4-byte input frames"
    );
    assert_eq!(
        input_batch_len_for_limits(10, 4, 3, 18),
        Some(3),
        "the configured pending frame limit still applies first"
    );
    assert_eq!(
        input_batch_len_for_limits(10, 4, 10, 3),
        Some(0),
        "a cap smaller than one input frame must not encode a packet"
    );
    assert_eq!(
        input_batch_len_for_limits(10, 2, usize::MAX, usize::MAX),
        None,
        "overflowing the configured byte budget must be rejected"
    );
}

#[test]
fn send_input_rejects_variable_width_serialized_input_without_queueing() {
    let mut protocol = UdpProtocol::<VariableInputConfig>::new(
        vec![PlayerHandle::new(0)],
        test_addr(),
        2,
        1,
        PredictionWindow::new(8),
        crate::input_queue::INPUT_QUEUE_LENGTH,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::Off,
        SyncConfig::default(),
        ProtocolConfig::default(),
        TimeSyncConfig::default(),
    )
    .expect("variable-width protocol should construct; active input fails on send");
    protocol.force_running_for_tests();

    let default_len = codec::encoded_len(&VariableInput::Idle).unwrap();
    let active_len = codec::encoded_len(&VariableInput::Active(7)).unwrap();
    assert_ne!(
        default_len, active_len,
        "test requires variants with different serialized lengths"
    );

    let mut inputs: BTreeMap<PlayerHandle, PlayerInput<VariableInput>> = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(Frame::new(0), VariableInput::Active(7)),
    );
    let connect_status = vec![ConnectionStatus::default(); 2];

    protocol.send_input(&inputs, &connect_status);

    assert!(
        protocol.pending_output.is_empty(),
        "protocol.pending_output is expected to be empty"
    );
    assert!(
        protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be empty"
    );
}

#[test]
fn send_input_rejects_per_player_width_mismatch_even_when_aggregate_matches() {
    let mut protocol = UdpProtocol::<BalancedVariableInputConfig>::new(
        Vec::new(),
        test_addr(),
        2,
        2,
        PredictionWindow::new(8),
        crate::input_queue::INPUT_QUEUE_LENGTH,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::Off,
        SyncConfig::default(),
        ProtocolConfig::default(),
        TimeSyncConfig::default(),
    )
    .expect("balanced variable-width protocol should construct");
    protocol.force_running_for_tests();

    let default_len = codec::encoded_len(&BalancedVariableInput::default()).unwrap();
    let short_len = codec::encoded_len(&BalancedVariableInput::Short).unwrap();
    let long_len = codec::encoded_len(&BalancedVariableInput::Long(7)).unwrap();
    assert_eq!(short_len + long_len, default_len * 2);
    assert_ne!(short_len, default_len);
    assert_ne!(long_len, default_len);

    let mut inputs: BTreeMap<PlayerHandle, PlayerInput<BalancedVariableInput>> = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(Frame::new(0), BalancedVariableInput::Short),
    );
    inputs.insert(
        PlayerHandle::new(1),
        PlayerInput::new(Frame::new(0), BalancedVariableInput::Long(7)),
    );
    let connect_status = vec![ConnectionStatus::default(); 2];

    protocol.send_input(&inputs, &connect_status);

    assert!(
        protocol.pending_output.is_empty(),
        "protocol.pending_output is expected to be empty"
    );
    assert!(
        protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be empty"
    );
}

fn drop_control_messages() -> [DropControlMessage; 5] {
    use crate::network::messages::{
        DropAbortReason, DropHistory, DropOperationId, DropReceipt, DropReportStage, DropTarget,
    };

    let operation = DropOperationId {
        coordinator: 0,
        coordinator_generation: 3,
        sequence: 4,
        target_set_digest: 5,
        participant_set_digest: 0,
        terminal_epoch: 0,
    };
    [
        DropControlMessage::Prepare(DropPrepare {
            operation,
            targets: vec![DropTarget {
                handle: 1,
                generation: 2,
            }],
            participants: vec![0, 2],
        }),
        DropControlMessage::Report(DropReport {
            operation,
            participant: 2,
            stage: DropReportStage::Inventory,
            exposed_confirmed: Frame::new(10),
            cut: Frame::NULL,
            cut_digest: 0,
            receipts: vec![DropReceipt {
                target: 1,
                available_from: Frame::new(3),
                contiguous_through: Frame::new(11),
            }],
            history: DropHistory::NONE,
        }),
        DropControlMessage::Backfill(DropBackfill {
            operation,
            donor: 1,
            range_start: Frame::new(11),
            chunk_index: 0,
            chunk_count: 1,
            start_frame: Frame::new(11),
            frame_count: 1,
            bytes: vec![7],
        }),
        DropControlMessage::Commit(DropCommit {
            operation,
            cut: Frame::new(11),
            cut_digest: 9,
        }),
        DropControlMessage::Abort(DropAbort {
            operation,
            reason: DropAbortReason::Superseded,
            terminal_epoch: 0,
            targets: Vec::new(),
        }),
    ]
}

#[test]
fn drop_control_carrier_is_running_only_and_fifo() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 3, 1, 8);
    for message in drop_control_messages() {
        protocol.send_drop_control_message(message);
    }
    assert!(
        protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be empty"
    );

    protocol.force_running_for_tests();
    let messages = drop_control_messages();
    for message in messages.iter().cloned() {
        protocol.send_drop_control_message(message);
    }
    assert_eq!(protocol.send_queue.len(), messages.len());
    for kind in [
        crate::MessageKind::DropPrepare,
        crate::MessageKind::DropReport,
        crate::MessageKind::DropBackfill,
        crate::MessageKind::DropCommit,
        crate::MessageKind::DropAbort,
    ] {
        assert_eq!(protocol.messages_sent_by_kind.get(kind), 1);
    }

    for message in messages.iter().cloned() {
        protocol.handle_message(&Message {
            header: MessageHeader::new(1),
            body: message.into_body(),
        });
    }
    let received: Vec<_> = protocol.take_received_drop_messages().collect();
    assert_eq!(received, messages);
    for kind in [
        crate::MessageKind::DropPrepare,
        crate::MessageKind::DropReport,
        crate::MessageKind::DropBackfill,
        crate::MessageKind::DropCommit,
        crate::MessageKind::DropAbort,
    ] {
        assert_eq!(protocol.messages_received_by_kind.get(kind), 1);
    }
    assert_eq!(protocol.take_received_drop_messages().count(), 0);
}

#[test]
fn drop_control_mailbox_stays_within_receive_poll_bound() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 3, 1, 8);
    protocol.force_running_for_tests();
    let message = drop_control_messages()
        .into_iter()
        .nth(3)
        .expect("drop control fixture has a commit");

    for _ in 0..=MAX_RECEIVED_DROP_MESSAGES {
        protocol.handle_message(&Message {
            header: MessageHeader::new(1),
            body: message.clone().into_body(),
        });
    }

    assert_eq!(
        protocol.take_received_drop_messages().count(),
        MAX_RECEIVED_DROP_MESSAGES
    );
    assert!(!protocol.drop_mailbox_warning_sent);
}

#[test]
fn drop_control_receive_is_ignored_while_synchronizing() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 3, 1, 8);
    protocol.synchronize().unwrap();

    protocol.handle_message(&Message {
        header: MessageHeader::new(1),
        body: drop_control_messages()
            .into_iter()
            .next()
            .expect("drop control fixture is non-empty")
            .into_body(),
    });

    assert_eq!(protocol.take_received_drop_messages().count(), 0);
}

// ==========================================
// Hot-Join Message Handling Tests
// ==========================================

/// Drives a protocol through synchronization into the `Running` state. After
/// `complete_test_sync` the `remote_conn_id` is the SyncReply header conn_id (999),
/// so messages delivered with that conn_id pass `handle_message`'s conn_id filter.
#[cfg(feature = "hot-join")]
const HOT_JOIN_REMOTE_CONN_ID: u32 = 999;

#[cfg(feature = "hot-join")]
fn running_protocol() -> UdpProtocol<TestConfig> {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    assert!(protocol.is_running());
    protocol.send_queue.clear();
    protocol
}

/// #1057: a session withholds inputs from a reserved endpoint only before
/// its stream starts. Each operand counts on its own: a queued input, or an
/// acknowledged one with nothing queued, means the stream has started.
#[cfg(feature = "hot-join")]
#[test]
fn input_stream_started_tracks_a_queued_or_acknowledged_input() {
    let mut protocol = running_protocol();
    assert!(
        !protocol.input_stream_started(),
        "a fresh stream has not started"
    );

    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(4),
        bytes: vec![1],
    });
    assert!(protocol.input_stream_started(), "a queued input starts it");

    protocol.pending_output.clear();
    protocol.last_acked_input.frame = Frame::new(4);
    assert!(
        protocol.input_stream_started(),
        "an acknowledged input keeps it started with nothing queued"
    );

    protocol.rearm_for_rejoin().expect("re-arm");
    assert!(
        !protocol.input_stream_started(),
        "a re-armed endpoint starts a new stream"
    );
}

#[cfg(feature = "hot-join")]
fn deliver(protocol: &mut UdpProtocol<TestConfig>, body: MessageBody) {
    protocol.handle_message(&Message {
        header: MessageHeader::new(HOT_JOIN_REMOTE_CONN_ID),
        body,
    });
}

#[test]
fn packet_connect_status_snapshot_is_reused_only_while_unchanged() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    let statuses = vec![ConnectionStatus::default(); 2];

    let first = protocol.packet_connect_status_snapshot(&statuses);
    let second = protocol.packet_connect_status_snapshot(&statuses);
    assert!(
        Arc::ptr_eq(&first, &second),
        "an unchanged status array must reuse the cached snapshot"
    );

    let mut changed = statuses.clone();
    changed[1].last_frame = Frame::new(3);
    let third = protocol.packet_connect_status_snapshot(&changed);
    assert!(
        !Arc::ptr_eq(&first, &third),
        "a changed status array must allocate a new snapshot"
    );
    assert_eq!(
        first[1].last_frame,
        Frame::NULL,
        "previously emitted events must retain their original snapshot"
    );

    let fourth = protocol.packet_connect_status_snapshot(&changed);
    assert!(
        Arc::ptr_eq(&third, &fourth),
        "the replacement snapshot is reused while it stays current"
    );
}

#[test]
#[cfg(feature = "hot-join")]
fn pending_output_len_for_tests_reports_each_queued_input() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    assert_eq!(protocol.pending_output_len_for_tests(), 0);

    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(0),
        bytes: vec![0_u8; 4],
    });
    assert_eq!(protocol.pending_output_len_for_tests(), 1);

    protocol.pending_output.push_back(InputBytes {
        frame: Frame::new(1),
        bytes: vec![0_u8; 4],
    });
    assert_eq!(protocol.pending_output_len_for_tests(), 2);
}

/// #899: an endpoint that did not opt in, which is every P2P endpoint, emits
/// input events without a connect-status snapshot and never builds one, even
/// when the gossip changes between packets.
#[test]
fn on_input_without_opt_in_builds_no_status_snapshot() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.event_queue.clear();
    let reference = protocol
        .recv_inputs
        .get(&Frame::NULL)
        .expect("blank reference input")
        .bytes
        .clone();
    let mut statuses = vec![ConnectionStatus::default(); 2];
    for frame in 0..3 {
        statuses[1].last_frame = Frame::new(frame);
        protocol.on_input(&Input {
            fingerprint: None,
            start_frame: Frame::new(frame),
            ack_frame: Frame::NULL,
            blank_reference: false,
            bytes: crate::network::compression::encode(
                &reference,
                std::iter::once(&vec![0_u8; reference.len()]),
            ),
            peer_connect_status: statuses.clone(),
        });
    }
    let snapshots: Vec<_> = protocol
        .event_queue
        .iter()
        .filter_map(|event| match event {
            Event::Input {
                peer_connect_status,
                ..
            } => Some(peer_connect_status.is_some()),
            _ => None,
        })
        .collect();
    assert_eq!(snapshots, vec![false; 3]);
    assert!(protocol.peer_connect_status_snapshot.is_none());
}

#[test]
fn on_input_reuses_status_snapshot_across_unchanged_packets() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.enable_input_connect_status_snapshots();
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.event_queue.clear();
    let reference = protocol
        .recv_inputs
        .get(&Frame::NULL)
        .expect("blank reference input")
        .bytes
        .clone();
    let first_frame = vec![0_u8; reference.len()];
    let second_frame = vec![1_u8; reference.len()];
    let statuses = vec![ConnectionStatus::default(); 2];

    let take_snapshots = |protocol: &mut UdpProtocol<TestConfig>| {
        protocol
            .event_queue
            .drain(..)
            .filter_map(|event| match event {
                Event::Input {
                    peer_connect_status,
                    ..
                } => peer_connect_status,
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::new(0),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: crate::network::compression::encode(&reference, std::iter::once(&first_frame)),
        peer_connect_status: statuses.clone(),
    });
    let first = take_snapshots(&mut protocol);
    assert_eq!(first.len(), 1, "one handle is decoded per frame");

    // A later packet carrying a new frame but the same gossip must not
    // replace the snapshot: every event keeps sharing the first allocation.
    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::new(1),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: crate::network::compression::encode(&first_frame, std::iter::once(&second_frame)),
        peer_connect_status: statuses.clone(),
    });
    let second = take_snapshots(&mut protocol);
    assert_eq!(second.len(), 1, "one handle is decoded per frame");
    assert!(
        Arc::ptr_eq(&first[0], &second[0]),
        "an unchanged status array must reuse the cached snapshot across packets"
    );

    let mut changed = statuses;
    changed[1].last_frame = Frame::new(5);
    protocol.on_input(&Input {
        fingerprint: None,
        start_frame: Frame::new(2),
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: crate::network::compression::encode(&second_frame, std::iter::once(&second_frame)),
        peer_connect_status: changed,
    });
    let third = take_snapshots(&mut protocol);
    assert_eq!(third.len(), 1, "one handle is decoded per frame");
    assert!(
        !Arc::ptr_eq(&second[0], &third[0]),
        "a changed status array must allocate a new snapshot"
    );
    assert_eq!(
        first[0][1].last_frame,
        Frame::NULL,
        "earlier events retain the snapshot contents they were emitted with"
    );
    assert_eq!(
        third[0][1].last_frame,
        Frame::new(5),
        "later events observe the changed status array"
    );
}

#[test]
#[cfg(feature = "hot-join")]
fn handle_message_stores_join_request() {
    let mut protocol = running_protocol();

    deliver(
        &mut protocol,
        MessageBody::JoinRequest(JoinRequest { player_handle: 1 }),
    );

    assert_eq!(protocol.take_pending_join_request(), Some(1));
    // Draining is one-shot.
    assert_eq!(protocol.take_pending_join_request(), None);
}

#[test]
#[cfg(feature = "hot-join")]
fn handle_message_stores_state_snapshot() {
    let mut protocol = running_protocol();
    let snapshot = StateSnapshot {
        frame: Frame::new(42),
        num_players: 2,
        state_bytes: vec![1, 2, 3, 4],
        bridge_inputs: Vec::new(),
        bridge_statuses: Vec::new(),
        certified_dropped: Vec::new(),
        checksum: Some(0xABCD),
        checksum_basis: crate::network::messages::ChecksumBasis::none(),
    };

    deliver(&mut protocol, MessageBody::StateSnapshot(snapshot.clone()));

    assert_eq!(protocol.take_received_snapshot(), Some(snapshot));
    assert_eq!(protocol.take_received_snapshot(), None);
}

#[test]
#[cfg(feature = "hot-join")]
fn handle_message_stores_state_snapshot_ack() {
    let mut protocol = running_protocol();

    deliver(
        &mut protocol,
        MessageBody::StateSnapshotAck(StateSnapshotAck {
            frame: Frame::new(77),
        }),
    );

    assert_eq!(protocol.take_received_snapshot_ack(), Some(Frame::new(77)));
    assert_eq!(protocol.take_received_snapshot_ack(), None);
}

#[test]
#[cfg(feature = "hot-join")]
fn handle_message_join_request_last_writer_wins() {
    let mut protocol = running_protocol();

    deliver(
        &mut protocol,
        MessageBody::JoinRequest(JoinRequest { player_handle: 1 }),
    );
    deliver(
        &mut protocol,
        MessageBody::JoinRequest(JoinRequest { player_handle: 5 }),
    );

    assert_eq!(protocol.take_pending_join_request(), Some(5));
}

#[test]
#[cfg(feature = "hot-join")]
fn send_join_request_queues_when_running() {
    let mut protocol = running_protocol();

    protocol.send_join_request(3);

    assert_eq!(protocol.send_queue.len(), 1);
    match &protocol.send_queue.front().unwrap().body {
        MessageBody::JoinRequest(body) => assert_eq!(body.player_handle, 3),
        other => panic!("expected JoinRequest, got {other:?}"),
    }
}

#[test]
#[cfg(feature = "hot-join")]
fn send_state_snapshot_queues_when_running() {
    let mut protocol = running_protocol();
    let snapshot = StateSnapshot {
        frame: Frame::new(10),
        num_players: 2,
        state_bytes: vec![9, 9, 9],
        bridge_inputs: Vec::new(),
        bridge_statuses: Vec::new(),
        certified_dropped: Vec::new(),
        checksum: None,
        checksum_basis: crate::network::messages::ChecksumBasis::none(),
    };

    protocol.send_state_snapshot(snapshot.clone());

    assert_eq!(protocol.send_queue.len(), 1);
    match &protocol.send_queue.front().unwrap().body {
        MessageBody::StateSnapshot(body) => assert_eq!(body, &snapshot),
        other => panic!("expected StateSnapshot, got {other:?}"),
    }
}

#[test]
#[cfg(feature = "hot-join")]
fn send_state_snapshot_ack_queues_when_running() {
    let mut protocol = running_protocol();

    protocol.send_state_snapshot_ack(Frame::new(55));

    assert_eq!(protocol.send_queue.len(), 1);
    match &protocol.send_queue.front().unwrap().body {
        MessageBody::StateSnapshotAck(body) => assert_eq!(body.frame, Frame::new(55)),
        other => panic!("expected StateSnapshotAck, got {other:?}"),
    }
}

#[test]
#[cfg(feature = "hot-join")]
fn send_hot_join_messages_are_noop_when_not_running() {
    // Protocol stays in Initializing (never synchronized).
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    assert!(!protocol.is_running());

    protocol.send_join_request(1);
    protocol.send_state_snapshot(StateSnapshot {
        frame: Frame::new(1),
        num_players: 2,
        state_bytes: vec![1],
        bridge_inputs: Vec::new(),
        bridge_statuses: Vec::new(),
        certified_dropped: Vec::new(),
        checksum: None,
        checksum_basis: crate::network::messages::ChecksumBasis::none(),
    });
    protocol.send_state_snapshot_ack(Frame::new(1));

    assert!(
        protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be empty"
    );
}

#[test]
#[cfg(feature = "hot-join")]
fn handle_message_drops_hot_join_messages_while_synchronizing_without_side_effects() {
    // While Synchronizing, `message_allowed_in_current_state` admits only
    // Sync messages, so hot-join control messages must be dropped before
    // reaching a handler. This pins that the Running-only gate also covers
    // all seven hot-join variants (guarding against a future state-machine
    // change that forgets them). Mirrors
    // `handle_message_drops_gameplay_messages_while_synchronizing_without_side_effects`.
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    protocol.synchronize().unwrap();
    assert!(!protocol.is_running());
    let initial_event_len = protocol.event_queue.len();

    deliver(
        &mut protocol,
        MessageBody::JoinRequest(JoinRequest { player_handle: 1 }),
    );
    deliver(
        &mut protocol,
        MessageBody::StateSnapshot(StateSnapshot {
            frame: Frame::new(7),
            num_players: 2,
            state_bytes: vec![1, 2, 3, 4],
            bridge_inputs: Vec::new(),
            bridge_statuses: Vec::new(),
            certified_dropped: Vec::new(),
            checksum: Some(0xABCD),
            checksum_basis: crate::network::messages::ChecksumBasis::none(),
        }),
    );
    deliver(
        &mut protocol,
        MessageBody::StateSnapshotAck(StateSnapshotAck {
            frame: Frame::new(7),
        }),
    );
    deliver(
        &mut protocol,
        MessageBody::ReactivateSlot(ReactivateSlot {
            handle: 1,
            frame: Frame::new(7),
        }),
    );
    deliver(
        &mut protocol,
        MessageBody::ReactivateSlotAck(ReactivateSlotAck {
            handle: 1,
            frame: Frame::new(7),
            concluded: false,
        }),
    );
    deliver(
        &mut protocol,
        MessageBody::JoinCommitted(JoinCommitted {
            handle: 1,
            frame: Frame::new(7),
        }),
    );
    deliver(
        &mut protocol,
        MessageBody::JoinAborted(JoinAborted {
            handle: 1,
            frame: Frame::new(7),
        }),
    );

    assert_eq!(protocol.take_pending_join_request(), None);
    assert!(protocol.take_received_snapshot().is_none());
    assert_eq!(protocol.take_received_snapshot_ack(), None);
    assert!(protocol.take_received_reactivate_slot().is_none());
    assert!(protocol.take_received_reactivate_slot_ack().is_none());
    assert!(protocol.take_received_join_committed().is_none());
    assert!(protocol.take_received_join_aborted().is_none());
    assert_eq!(protocol.event_queue.len(), initial_event_len);
}

#[test]
#[cfg(feature = "hot-join")]
fn send_reactivate_slot_queues_when_running() {
    let mut protocol = running_protocol();

    protocol.send_reactivate_slot(3, Frame::new(42));

    assert_eq!(protocol.send_queue.len(), 1);
    match &protocol.send_queue.front().unwrap().body {
        MessageBody::ReactivateSlot(body) => {
            assert_eq!(body.handle, 3);
            assert_eq!(body.frame, Frame::new(42));
        },
        other => panic!("expected ReactivateSlot, got {other:?}"),
    }
}

#[test]
#[cfg(feature = "hot-join")]
fn send_reactivate_slot_ack_queues_when_running() {
    let mut protocol = running_protocol();

    protocol.send_reactivate_slot_ack(3, Frame::new(42), true);

    assert_eq!(protocol.send_queue.len(), 1);
    match &protocol.send_queue.front().unwrap().body {
        MessageBody::ReactivateSlotAck(body) => {
            assert_eq!(body.handle, 3);
            assert_eq!(body.frame, Frame::new(42));
            assert!(body.concluded);
        },
        other => panic!("expected ReactivateSlotAck, got {other:?}"),
    }
}

#[test]
#[cfg(feature = "hot-join")]
fn send_reactivate_slot_messages_are_noop_when_not_running() {
    // Protocol stays in Initializing (never synchronized).
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    assert!(!protocol.is_running());

    protocol.send_reactivate_slot(1, Frame::new(1));
    protocol.send_reactivate_slot_ack(1, Frame::new(1), false);

    assert!(
        protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be empty"
    );
}

#[test]
#[cfg(feature = "hot-join")]
fn handle_message_stores_reactivate_slot() {
    let mut protocol = running_protocol();
    let body = ReactivateSlot {
        handle: 2,
        frame: Frame::new(77),
    };

    deliver(&mut protocol, MessageBody::ReactivateSlot(body.clone()));

    assert_eq!(protocol.take_received_reactivate_slot(), Some(body));
    // Draining is one-shot.
    assert_eq!(protocol.take_received_reactivate_slot(), None);
}

#[test]
#[cfg(feature = "hot-join")]
fn handle_message_stores_reactivate_slot_ack() {
    let mut protocol = running_protocol();
    let body = ReactivateSlotAck {
        handle: 2,
        frame: Frame::new(77),
        concluded: true,
    };

    deliver(&mut protocol, MessageBody::ReactivateSlotAck(body.clone()));

    assert_eq!(protocol.take_received_reactivate_slot_ack(), Some(body));
    // Draining is one-shot.
    assert_eq!(protocol.take_received_reactivate_slot_ack(), None);
}

#[test]
#[cfg(feature = "hot-join")]
fn send_join_committed_queues_when_running() {
    let mut protocol = running_protocol();

    protocol.send_join_committed(3, Frame::new(42));

    assert_eq!(protocol.send_queue.len(), 1);
    match &protocol.send_queue.front().unwrap().body {
        MessageBody::JoinCommitted(body) => {
            assert_eq!(body.handle, 3);
            assert_eq!(body.frame, Frame::new(42));
        },
        other => panic!("expected JoinCommitted, got {other:?}"),
    }
}

#[test]
#[cfg(feature = "hot-join")]
fn send_join_aborted_queues_when_running() {
    let mut protocol = running_protocol();

    protocol.send_join_aborted(3, Frame::new(42));

    assert_eq!(protocol.send_queue.len(), 1);
    match &protocol.send_queue.front().unwrap().body {
        MessageBody::JoinAborted(body) => {
            assert_eq!(body.handle, 3);
            assert_eq!(body.frame, Frame::new(42));
        },
        other => panic!("expected JoinAborted, got {other:?}"),
    }
}

#[test]
#[cfg(feature = "hot-join")]
fn send_join_lifecycle_messages_are_noop_when_not_running() {
    // Protocol stays in Initializing (never synchronized).
    let mut protocol = create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
    assert!(!protocol.is_running());

    protocol.send_join_committed(1, Frame::new(1));
    protocol.send_join_aborted(1, Frame::new(1));

    assert!(
        protocol.send_queue.is_empty(),
        "protocol.send_queue is expected to be empty"
    );
}

#[test]
#[cfg(feature = "hot-join")]
fn handle_message_stores_join_committed() {
    let mut protocol = running_protocol();
    let body = JoinCommitted {
        handle: 2,
        frame: Frame::new(77),
    };

    deliver(&mut protocol, MessageBody::JoinCommitted(body.clone()));

    assert_eq!(protocol.take_received_join_committed(), Some(body));
    // Draining is one-shot.
    assert_eq!(protocol.take_received_join_committed(), None);
}

#[test]
#[cfg(feature = "hot-join")]
fn handle_message_stores_join_aborted() {
    let mut protocol = running_protocol();
    let body = JoinAborted {
        handle: 2,
        frame: Frame::new(77),
    };

    deliver(&mut protocol, MessageBody::JoinAborted(body.clone()));

    assert_eq!(protocol.take_received_join_aborted(), Some(body));
    // Draining is one-shot.
    assert_eq!(protocol.take_received_join_aborted(), None);
}

/// #995: the session's relay gate compares this count with its settled drops,
/// so it must stay exact through the merge, the sticky stale-connected case,
/// and every overwrite path.
#[test]
fn peer_disconnected_count_tracks_every_write() {
    let mut protocol: UdpProtocol<TestConfig> =
        create_protocol(vec![PlayerHandle::new(0)], 3, 1, 8);
    let status = |disconnected: bool, frame: i32| ConnectionStatus {
        disconnected,
        last_frame: Frame::new(frame),
        epoch: 0,
    };
    let input = |peer_connect_status: Vec<ConnectionStatus>| Input {
        fingerprint: None,
        peer_connect_status,
        start_frame: Frame::new(0),
        ack_frame: Frame::new(0),
        blank_reference: false,
        bytes: vec![],
    };
    // Checked builds fall back to a recount when the stored count drifts, so
    // check the stored count itself too: release builds read it directly.
    macro_rules! assert_disconnected {
        ($protocol:expr, $count:expr) => {{
            assert_eq!($protocol.peer_disconnected_count, $count, "stored count");
            assert_eq!($protocol.peer_disconnected_count(), $count, "accessor");
        }};
    }
    assert_disconnected!(protocol, 0);

    protocol.merge_peer_connect_status(&input(vec![
        status(false, 3),
        status(true, 2),
        status(false, 4),
    ]));
    assert_disconnected!(protocol, 1);

    // A stale connected claim cannot clear slot 1; slot 2 newly disconnects.
    protocol.merge_peer_connect_status(&input(vec![
        status(false, 3),
        status(false, 9),
        status(true, 1),
    ]));
    assert_disconnected!(protocol, 2);

    // A repeated report counts once.
    protocol.merge_peer_connect_status(&input(vec![
        status(false, 3),
        status(true, 1),
        status(true, 1),
    ]));
    assert_disconnected!(protocol, 2);

    protocol.set_peer_connect_status_for_tests(PlayerHandle::new(1), status(false, 5));
    assert_disconnected!(protocol, 1);
    protocol.set_peer_connect_status_for_tests(PlayerHandle::new(9), status(true, 5));
    // Out of range is ignored.
    assert_disconnected!(protocol, 1);

    #[cfg(feature = "hot-join")]
    {
        protocol.seed_peer_connect_status_for_reactivation(PlayerHandle::new(2), Frame::new(7));
        assert_disconnected!(protocol, 0);
        protocol
            .seed_peer_connect_status_for_joiner_bootstrap(PlayerHandle::new(0), status(true, 4));
        assert_disconnected!(protocol, 1);
    }
}

/// Until its first ack lands, a sender re-encodes every batch from its first
/// frame against the blank reference. With an input delay that frame is past
/// zero, so the frame before it was never received: the receiver must still
/// decode each such batch rather than drop it as a pruned retransmission, or
/// every peer's inputs stall for a round trip at session start (#1040).
#[test]
fn pre_ack_batches_from_a_nonzero_first_frame_decode() {
    let running = || {
        let mut protocol: UdpProtocol<TestConfig> =
            create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
        protocol.synchronize().unwrap();
        complete_test_sync(&mut protocol);
        protocol.send_queue.clear();
        protocol.event_queue.clear();
        protocol
    };
    let connect_status = vec![ConnectionStatus::default(); 2];
    let value = |frame: i32| u32::try_from(frame).unwrap() * 3 + 1;
    let decoded = |receiver: &UdpProtocol<TestConfig>| -> Vec<(Frame, u32)> {
        receiver
            .event_queue
            .iter()
            .filter_map(|event| match event {
                Event::Input { input, .. } => Some((input.frame, input.input.inp)),
                _ => None,
            })
            .collect()
    };
    // Start 0 keeps the blank under `Frame::NULL`; 1 is an input delay of
    // one; 5 is a stream that opens later, such as a hot-join activation.
    for first in [0_i32, 1, 5] {
        let mut sender = running();
        let mut receiver = running();
        let mut batches = Vec::new();
        for frame in first..first + 3 {
            let mut inputs: BTreeMap<PlayerHandle, PlayerInput<TestInput>> = BTreeMap::new();
            inputs.insert(
                PlayerHandle::new(0),
                PlayerInput::new(Frame::new(frame), TestInput { inp: value(frame) }),
            );
            sender.send_input(&inputs, &connect_status);
            let input = sender
                .send_queue
                .drain(..)
                .find_map(|message| match message.body {
                    MessageBody::Input(input) => Some(input),
                    _ => None,
                })
                .expect("the sender queues an Input");
            assert_eq!(
                input.start_frame,
                Frame::new(first),
                "no ack has landed, so the batch restarts at the first frame"
            );
            receiver.on_input(&input);
            assert_eq!(
                receiver.last_recv_frame(),
                Frame::new(frame),
                "frame {frame} must decode from a batch that starts at {first}"
            );
            batches.push(input);
        }
        let expected: Vec<(Frame, u32)> = (first..first + 3)
            .map(|frame| (Frame::new(frame), value(frame)))
            .collect();
        assert_eq!(
            decoded(&receiver),
            expected,
            "each frame is staged once, with the value the sender encoded"
        );
        // A reordered older, shorter batch arriving last stages nothing.
        receiver.on_input(&batches[0]);
        assert_eq!(receiver.last_recv_frame(), Frame::new(first + 2));
        assert_eq!(decoded(&receiver), expected, "first frame {first}");
    }
}

/// #1074: a sender that holds no ack can discard its stream and restart it
/// at a later frame, as a hot-join survivor does when the coordinator aborts
/// a reopened attempt. Both streams are encoded against the blank input. A
/// batch from the discarded stream can still arrive first and be accepted, so
/// the receiver holds the restarted stream's first reference frame as a real
/// input. Each restarted batch must still decode against the blank its sender
/// used: decoded against that real input, every frame past the old batch
/// would decode wrong, be acknowledged, and never be resent. Once the
/// receiver's ack lands, the sender's batches decode against the acked frame.
#[cfg(feature = "hot-join")]
#[test]
fn a_restarted_unacked_stream_decodes_against_its_blank_after_an_old_batch() {
    let running = || {
        let mut protocol: UdpProtocol<TestConfig> =
            create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
        protocol.synchronize().unwrap();
        complete_test_sync(&mut protocol);
        protocol.send_queue.clear();
        protocol.event_queue.clear();
        protocol
    };
    let connect_status = vec![ConnectionStatus::default(); 2];
    let value = |frame: i32| u32::try_from(frame).unwrap() * 7 + 3;
    let send = |sender: &mut UdpProtocol<TestConfig>, frame: i32| -> Input {
        let mut inputs: BTreeMap<PlayerHandle, PlayerInput<TestInput>> = BTreeMap::new();
        inputs.insert(
            PlayerHandle::new(0),
            PlayerInput::new(Frame::new(frame), TestInput { inp: value(frame) }),
        );
        sender.send_input(&inputs, &connect_status);
        sender
            .send_queue
            .drain(..)
            .find_map(|message| match message.body {
                MessageBody::Input(input) => Some(input),
                _ => None,
            })
            .expect("the sender queues an Input")
    };
    let decoded = |receiver: &UdpProtocol<TestConfig>| -> Vec<(Frame, u32)> {
        receiver
            .event_queue
            .iter()
            .filter_map(|event| match event {
                Event::Input { input, .. } => Some((input.frame, input.input.inp)),
                _ => None,
            })
            .collect()
    };
    let expected = |frames: std::ops::RangeInclusive<i32>| -> Vec<(Frame, u32)> {
        frames
            .map(|frame| (Frame::new(frame), value(frame)))
            .collect()
    };

    let mut sender = running();
    let mut receiver = running();
    // The discarded stream: frames 2..=6 from the blank, never acked.
    let mut old_batch = None;
    for frame in 2..=6 {
        old_batch = Some(send(&mut sender, frame));
    }
    let old_batch = old_batch.expect("five frames were sent");
    assert_eq!(old_batch.start_frame, Frame::new(2));
    assert!(
        old_batch.blank_reference,
        "no ack: the blank is the reference"
    );
    // The restart: no ack has landed, so the stream starts again from the
    // blank, at frame 4.
    assert!(sender.last_acked_input_frame().is_null());
    sender.clear_pending_output();
    let mut restarted = None;
    for frame in 4..=8 {
        restarted = Some(send(&mut sender, frame));
    }
    let restarted = restarted.expect("five frames were sent");
    assert_eq!(restarted.start_frame, Frame::new(4));
    assert!(restarted.blank_reference);

    // The old batch arrives first; frame 3, the restart's first reference
    // frame, is now a real input on the receiver.
    receiver.on_input(&old_batch);
    assert_eq!(decoded(&receiver), expected(2..=6));
    receiver.on_input(&restarted);
    assert_eq!(
        decoded(&receiver),
        expected(2..=8),
        "the restarted batch decodes against its sender's blank"
    );

    // The receiver's ack of frame 8 reaches the sender, whose next batch is
    // encoded against frame 8 and decodes against the receiver's frame 8.
    receiver.send_queue.clear();
    receiver.send_input_ack();
    let ack = receiver
        .send_queue
        .drain(..)
        .find_map(|message| match message.body {
            MessageBody::InputAck(ack) => Some(ack),
            _ => None,
        })
        .expect("the receiver acks");
    assert_eq!(ack.ack_frame, Frame::new(8));
    sender.on_input_ack(ack);
    assert_eq!(sender.last_acked_input_frame(), Frame::new(8));
    let next = send(&mut sender, 9);
    assert_eq!(next.start_frame, Frame::new(9));
    assert!(!next.blank_reference, "acked: frame 8 is the reference");
    receiver.on_input(&next);
    assert_eq!(decoded(&receiver), expected(2..=9));

    // The ack can also be of old-stream frames the restarted stream has not
    // reached. The old stream ran to frame 8 and the restart is at 4..=6, so
    // the ack of 8 is ahead of the restarted queue and changes nothing; once
    // the restart reaches 8, a later ack pops it, and the next batch decodes
    // against the receiver's frame 8, which holds the same input.
    let mut sender = running();
    let mut receiver = running();
    let mut old_batch = None;
    for frame in 2..=8 {
        old_batch = Some(send(&mut sender, frame));
    }
    sender.clear_pending_output();
    for frame in 4..=6 {
        let _ = send(&mut sender, frame);
    }
    receiver.on_input(&old_batch.expect("seven frames were sent"));
    assert_eq!(decoded(&receiver), expected(2..=8));
    receiver.send_queue.clear();
    receiver.send_input_ack();
    let ack = receiver
        .send_queue
        .drain(..)
        .find_map(|message| match message.body {
            MessageBody::InputAck(ack) => Some(ack),
            _ => None,
        })
        .expect("the receiver acks");
    assert_eq!(ack.ack_frame, Frame::new(8));
    sender.on_input_ack(ack);
    assert!(
        sender.last_acked_input_frame().is_null(),
        "an ack past the restarted queue pops nothing"
    );
    let _ = send(&mut sender, 7);
    let caught_up = send(&mut sender, 8);
    assert!(caught_up.blank_reference);
    receiver.on_input(&caught_up);
    assert_eq!(
        decoded(&receiver),
        expected(2..=8),
        "frames 4..=8 are stale"
    );
    sender.on_input_ack(ack);
    assert_eq!(sender.last_acked_input_frame(), Frame::new(8));
    let next = send(&mut sender, 9);
    assert!(!next.blank_reference);
    receiver.on_input(&next);
    assert_eq!(decoded(&receiver), expected(2..=9));
}

/// #1035: steady traffic brings one new frame per Input, so its ack can ride
/// the next Input. A packet that brings several new frames is a sender
/// draining a backlog after loss: it must be acknowledged at once, as every
/// packet was before, or the sender can reach `pending_output_limit` and
/// disconnect while the ack waits for this endpoint's next Input.
#[test]
fn a_packet_that_recovers_lost_frames_is_acknowledged_at_once() {
    let running = || {
        let mut protocol: UdpProtocol<TestConfig> =
            create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
        protocol.synchronize().unwrap();
        complete_test_sync(&mut protocol);
        protocol.send_queue.clear();
        protocol.event_queue.clear();
        protocol
    };
    let acks = |protocol: &UdpProtocol<TestConfig>| -> Vec<Frame> {
        protocol
            .send_queue
            .iter()
            .filter_map(|message| match message.body {
                MessageBody::InputAck(InputAck { ack_frame }) => Some(ack_frame),
                _ => None,
            })
            .collect()
    };
    let mut sender = running();
    let mut receiver = running();
    let connect_status = vec![ConnectionStatus::default(); 2];
    let mut send = |frame: i32| {
        let mut inputs: BTreeMap<PlayerHandle, PlayerInput<TestInput>> = BTreeMap::new();
        inputs.insert(
            PlayerHandle::new(0),
            PlayerInput::new(Frame::new(frame), TestInput { inp: 7 }),
        );
        sender.send_input(&inputs, &connect_status);
        sender
            .send_queue
            .drain(..)
            .find_map(|message| match message.body {
                MessageBody::Input(input) => Some(input),
                _ => None,
            })
            .expect("the sender queues an Input")
    };

    // One new frame: the ack is owed, not sent.
    receiver.on_input(&send(0));
    assert!(receiver.input_ack_owed);
    assert_eq!(acks(&receiver), Vec::<Frame>::new());

    // Frames 1..=3 are lost; the batch carrying 1..=4 recovers four frames.
    for frame in 1..=3 {
        let _lost = send(frame);
    }
    receiver.on_input(&send(4));
    assert_eq!(receiver.last_recv_frame(), Frame::new(4));
    assert_eq!(
        acks(&receiver),
        vec![Frame::new(4)],
        "a recovering batch is acknowledged in the same poll"
    );
    assert!(
        !receiver.input_ack_owed,
        "the sent ack settles the owed one"
    );
}

/// #1082: an endpoint on a spectator link (it advertises queue length 0)
/// never queues an `Input` of its own, so an owed ack could only go out
/// alone, after `input_ack_delay`. That wait saves nothing and spends round-
/// trip budget that the host measures against its own
/// `pending_output_limit`, which the handshake does not compare on a
/// spectator link (#1044). Such an endpoint acknowledges every batch at once;
/// a player link still owes the ack of a one-frame batch.
#[test]
fn a_spectator_link_acknowledges_every_batch_at_once() {
    let running = |queue_length: usize, pending_output_limit: usize| {
        let mut protocol: UdpProtocol<TestConfig> = UdpProtocol::new(
            vec![PlayerHandle::new(0)],
            test_addr(),
            2,
            1,
            PredictionWindow::new(8),
            queue_length,
            Duration::from_secs(5),
            Duration::from_secs(3),
            60,
            DesyncDetection::Off,
            SyncConfig::default(),
            ProtocolConfig {
                pending_output_limit,
                ..ProtocolConfig::default()
            },
            TimeSyncConfig::default(),
        )
        .expect("a representable configuration constructs");
        protocol.synchronize().unwrap();
        complete_test_sync(&mut protocol);
        protocol.send_queue.clear();
        protocol.event_queue.clear();
        protocol
    };
    let acks = |protocol: &mut UdpProtocol<TestConfig>| -> Vec<InputAck> {
        protocol
            .send_queue
            .drain(..)
            .filter_map(|message| match message.body {
                MessageBody::InputAck(ack) => Some(ack),
                _ => None,
            })
            .collect()
    };
    let connect_status = vec![ConnectionStatus::default(); 2];
    let default_limit = ProtocolConfig::default().pending_output_limit;
    // The host's limit, 2, is under half the spectator's: the spectator's own
    // limit never asks for an ack at once.
    for (queue_length, spectator_link, host_limit) in [
        (0, true, 2),
        (crate::input_queue::INPUT_QUEUE_LENGTH, false, default_limit),
    ] {
        let mut sender = running(queue_length, host_limit);
        let mut receiver = running(queue_length, default_limit);
        for frame in 0..6 {
            let mut inputs: BTreeMap<PlayerHandle, PlayerInput<TestInput>> = BTreeMap::new();
            inputs.insert(
                PlayerHandle::new(0),
                PlayerInput::new(Frame::new(frame), TestInput { inp: 7 }),
            );
            sender.send_input(&inputs, &connect_status);
            assert!(
                !sender
                    .event_queue
                    .iter()
                    .any(|event| matches!(event, Event::Disconnected)),
                "queue length {queue_length}, frame {frame}: the host reached its limit"
            );
            let input = sender
                .send_queue
                .drain(..)
                .find_map(|message| match message.body {
                    MessageBody::Input(input) => Some(input),
                    _ => None,
                })
                .expect("the sender queues an Input");
            receiver.on_input(&input);
            assert_eq!(receiver.last_recv_frame(), Frame::new(frame));
            let sent = acks(&mut receiver);
            assert_eq!(
                receiver.input_ack_owed, !spectator_link,
                "queue length {queue_length}, frame {frame}"
            );
            if !spectator_link {
                assert!(sent.is_empty(), "frame {frame}: a player link owes the ack");
                // The player link's ack would ride its own next Input; this
                // test stops at the owed state.
                break;
            }
            assert_eq!(
                sent.iter().map(|ack| ack.ack_frame).collect::<Vec<_>>(),
                vec![Frame::new(frame)],
                "frame {frame}: a spectator link acks at once"
            );
            for ack in sent {
                sender.on_input_ack(ack);
            }
            assert!(sender.pending_output.is_empty(), "frame {frame}");
        }
    }
}

/// A running endpoint of a spectator link (input-queue length 0, #912).
fn running_spectator_link() -> UdpProtocol<TestConfig> {
    let mut protocol: UdpProtocol<TestConfig> = UdpProtocol::new(
        vec![PlayerHandle::new(0), PlayerHandle::new(1)],
        test_addr(),
        2,
        2,
        PredictionWindow::new(8),
        0,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::Off,
        SyncConfig::default(),
        ProtocolConfig::default(),
        TimeSyncConfig::default(),
    )
    .expect("a spectator link constructs");
    protocol.synchronize().unwrap();
    complete_test_sync(&mut protocol);
    protocol.send_queue.clear();
    protocol.event_queue.clear();
    protocol
}

/// Two frames of input for a two-player spectator link.
fn spectator_link_inputs(frame: i32) -> BTreeMap<PlayerHandle, PlayerInput<TestInput>> {
    (0..2)
        .map(|player| {
            (
                PlayerHandle::new(player),
                PlayerInput::new(
                    Frame::new(frame),
                    TestInput {
                        inp: 10 + frame as u32,
                    },
                ),
            )
        })
        .collect()
}

fn drain_queued_inputs(protocol: &mut UdpProtocol<TestConfig>) -> Vec<Input> {
    protocol
        .send_queue
        .drain(..)
        .filter_map(|message| match message.body {
            MessageBody::Input(input) => Some(input),
            _ => None,
        })
        .collect()
}

/// Each frame the spectator decodes, with player 1's input and its status
/// from the packet that delivered it.
fn delivered_statuses(
    receiver: &mut UdpProtocol<TestConfig>,
    inputs: &[Input],
) -> Vec<(i32, u32, ConnectionStatus)> {
    for input in inputs {
        receiver.on_input(input);
    }
    receiver
        .event_queue
        .drain(..)
        .filter_map(|event| match event {
            Event::Input {
                input,
                player,
                peer_connect_status,
            } if player == PlayerHandle::new(1) => Some((
                input.frame.as_i32(),
                input.input.inp,
                peer_connect_status.expect("the spectator keeps packet statuses")[1],
            )),
            _ => None,
        })
        .collect()
}

/// #1097: a host forwards each frame with the connect-status it had for
/// that frame. A retransmit after the status changed keeps each frame's own
/// status rather than stamping every queued frame with the newest one.
#[test]
fn a_spectator_link_resends_each_frame_with_its_own_status() {
    let frozen = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::new(0),
        epoch: 1,
    };
    let reopened = ConnectionStatus {
        disconnected: false,
        last_frame: Frame::new(3),
        epoch: 2,
    };
    let status = |slot_one| vec![ConnectionStatus::default(), slot_one];
    let mut host = running_spectator_link();
    let mut spectator = running_spectator_link();
    spectator.enable_input_connect_status_snapshots();

    // Frames 0..=3 go out under the drop, and every packet is lost.
    for frame in 0..=3 {
        host.send_input(&spectator_link_inputs(frame), &status(frozen));
    }
    host.send_queue.clear();
    // The slot reopens at 4; frames 4..=5 go out connected.
    for frame in 4..=5 {
        host.send_input(&spectator_link_inputs(frame), &status(reopened));
    }
    // A later batch would be encoded against frame 3, which a spectator that
    // has received nothing would read as the blank input: without an ack the
    // host sends only the first.
    let batches = drain_queued_inputs(&mut host);
    assert_eq!(
        batches
            .iter()
            .map(|batch| (batch.start_frame.as_i32(), batch.blank_reference))
            .collect::<Vec<_>>(),
        vec![(0, true), (0, true)],
        "one first batch for each of frames 4 and 5"
    );
    let mut delivered = delivered_statuses(&mut spectator, &batches);
    // Without an ack the host sends only the first run; the spectator acks it.
    for message in spectator.send_queue.drain(..) {
        if let MessageBody::InputAck(ack) = message.body {
            host.on_input_ack(ack);
        }
    }
    host.send_input(&spectator_link_inputs(6), &status(reopened));
    delivered.extend(delivered_statuses(
        &mut spectator,
        &drain_queued_inputs(&mut host),
    ));

    let expected: Vec<(i32, u32, ConnectionStatus)> = (0..=6)
        .map(|frame| {
            let status = if frame <= 3 { frozen } else { reopened };
            (frame, 10 + frame as u32, status)
        })
        .collect();
    assert_eq!(delivered, expected);
}

/// #1097: with an ack held, a re-send spanning a status change goes out as
/// one batch per status, the later encoded against the frame before it. A
/// spectator that missed the earlier batch drops the later one as a gap
/// rather than decoding it against the wrong reference.
/// #1097: a spectator link that cannot record a frame's status closes, and
/// sends nothing more, rather than send the frame under another frame's
/// status.
#[test]
fn a_spectator_link_that_cannot_record_a_status_closes() {
    use crate::telemetry::{
        push_violation_observer, CollectingObserver, ViolationKind, ViolationObserver,
    };
    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);
    let mut host = running_spectator_link();
    host.close_unrecordable_spectator_link(Frame::new(4));
    assert!(host.is_disconnected());
    assert!(!host.ready_to_send_input(), "no later frame goes out");
    assert!(host
        .event_queue
        .iter()
        .any(|event| matches!(event, Event::Disconnected)));
    assert!(observer
        .violations()
        .iter()
        .any(|violation| violation.kind == ViolationKind::NetworkProtocol
            && violation.message.contains("the link is closed")));
}

/// #1103: a started spectator stream takes only the next frame: the one
/// after its newest queued frame, or after its last acknowledged one when
/// nothing is queued. Any other frame closes the link instead of going out
/// under another frame's number.
#[test]
fn a_spectator_link_closes_at_a_frame_that_does_not_follow_its_stream() {
    use crate::telemetry::{push_violation_observer, CollectingObserver, ViolationObserver};
    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);
    let status = vec![ConnectionStatus::default(); 2];

    let mut host = running_spectator_link();
    host.send_input(&spectator_link_inputs(3), &status);
    host.send_input(&spectator_link_inputs(4), &status);
    assert!(!host.is_disconnected(), "a stream starts at any frame");
    host.send_input(&spectator_link_inputs(6), &status);
    assert!(host.is_disconnected(), "6 does not follow the queued 4");
    assert_eq!(
        host.pending_output.back().map(|input| input.frame),
        Some(Frame::new(4)),
        "6 is never queued"
    );
    assert!(host
        .event_queue
        .iter()
        .any(|event| matches!(event, Event::Disconnected)));

    let mut host = running_spectator_link();
    for frame in 3..=4 {
        host.send_input(&spectator_link_inputs(frame), &status);
    }
    host.on_input_ack(InputAck {
        ack_frame: Frame::new(4),
    });
    host.send_input(&spectator_link_inputs(5), &status);
    assert!(!host.is_disconnected(), "5 follows the acknowledged 4");
    host.on_input_ack(InputAck {
        ack_frame: Frame::new(5),
    });
    host.send_input(&spectator_link_inputs(7), &status);
    assert!(
        host.is_disconnected(),
        "7 does not follow the acknowledged 5"
    );
    assert!(host.pending_output.is_empty(), "7 is never queued");

    // A frame sent twice does not follow the stream either.
    let mut host = running_spectator_link();
    host.send_input(&spectator_link_inputs(3), &status);
    host.send_input(&spectator_link_inputs(3), &status);
    assert!(
        host.is_disconnected(),
        "3 again does not follow the queued 3"
    );

    let refusals = observer
        .violations()
        .iter()
        .filter(|violation| {
            violation
                .message
                .contains("does not follow the spectator stream")
        })
        .count();
    assert_eq!(refusals, 3, "each refusal is reported");
}

#[test]
fn a_spectator_link_splits_a_resend_at_a_status_change() {
    let frozen = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::new(0),
        epoch: 1,
    };
    let reopened = ConnectionStatus {
        disconnected: false,
        last_frame: Frame::new(3),
        epoch: 2,
    };
    let status = |slot_one| vec![ConnectionStatus::default(), slot_one];
    let mut host = running_spectator_link();
    let mut spectator = running_spectator_link();
    spectator.enable_input_connect_status_snapshots();
    for frame in 0..=1 {
        host.send_input(&spectator_link_inputs(frame), &status(frozen));
    }
    let delivered = delivered_statuses(&mut spectator, &drain_queued_inputs(&mut host));
    assert_eq!(delivered.len(), 2);
    for message in spectator.send_queue.drain(..) {
        if let MessageBody::InputAck(ack) = message.body {
            host.on_input_ack(ack);
        }
    }
    for frame in 2..=3 {
        host.send_input(&spectator_link_inputs(frame), &status(frozen));
    }
    for frame in 4..=5 {
        host.send_input(&spectator_link_inputs(frame), &status(reopened));
    }
    host.send_queue.clear();

    host.send_pending_output(&status(reopened));
    let batches = drain_queued_inputs(&mut host);
    assert_eq!(
        batches
            .iter()
            .map(|batch| (batch.start_frame.as_i32(), batch.blank_reference))
            .collect::<Vec<_>>(),
        vec![(2, false), (4, false)]
    );
    assert!(
        delivered_statuses(&mut spectator, &batches[1..]).is_empty(),
        "without frames 2..=3 the later batch is a gap"
    );
    assert_eq!(spectator.last_recv_frame(), Frame::new(1));
    let delivered = delivered_statuses(&mut spectator, &batches);
    // Each batch decodes to the inputs sent: the later one against frame 3.
    let expected: Vec<(i32, u32, ConnectionStatus)> = (2..=5)
        .map(|frame| {
            let status = if frame <= 3 { frozen } else { reopened };
            (frame, 10 + frame as u32, status)
        })
        .collect();
    assert_eq!(delivered, expected);
}

/// #1042: an `Input` that starts past the next expected frame cannot be
/// decoded, but its piggybacked ack acknowledges this endpoint's own inputs
/// and does not depend on them. It is applied, so the acknowledged inputs
/// leave `pending_output` without waiting for the next ack.
#[test]
fn an_undecodable_gap_still_applies_its_piggybacked_ack() {
    let running = || {
        let mut protocol: UdpProtocol<TestConfig> =
            create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
        protocol.synchronize().unwrap();
        complete_test_sync(&mut protocol);
        protocol.send_queue.clear();
        protocol.event_queue.clear();
        protocol
    };
    let mut sender = running();
    let mut receiver = running();
    let connect_status = vec![ConnectionStatus::default(); 2];
    let mut send = |frame: i32| {
        let mut inputs: BTreeMap<PlayerHandle, PlayerInput<TestInput>> = BTreeMap::new();
        inputs.insert(
            PlayerHandle::new(0),
            PlayerInput::new(Frame::new(frame), TestInput { inp: 7 }),
        );
        sender.send_input(&inputs, &connect_status);
        sender
            .send_queue
            .drain(..)
            .find_map(|message| match message.body {
                MessageBody::Input(input) => Some(input),
                _ => None,
            })
            .expect("the sender queues an Input")
    };
    receiver.on_input(&send(0));
    assert_eq!(receiver.last_recv_frame(), Frame::new(0));

    // The receiver's own inputs 0..=2 await acknowledgement.
    for frame in 0..=2 {
        receiver.pending_output.push_back(InputBytes {
            frame: Frame::new(frame),
            bytes: vec![0; 4],
        });
    }
    // A batch that starts at frame 5 cannot be decoded after frame 0, but it
    // acknowledges the receiver's frames through 1.
    let mut gapped = send(1);
    gapped.start_frame = Frame::new(5);
    gapped.ack_frame = Frame::new(1);
    receiver.on_input(&gapped);
    assert_eq!(
        receiver.last_recv_frame(),
        Frame::new(0),
        "the gapped inputs are not decoded"
    );
    assert_eq!(
        receiver.last_acked_input_frame(),
        Frame::new(1),
        "the piggybacked ack is applied"
    );
    assert_eq!(
        receiver.pending_output.front().map(|input| input.frame),
        Some(Frame::new(2))
    );
}

/// #1035: a sender disconnects once its unacknowledged backlog reaches
/// `pending_output_limit`, and an owed ack spends part of the round trip that
/// limit allows. A batch starts one past the last ack its sender saw, so it
/// shows that backlog: once it reaches half this session's limit the ack goes
/// out at once, as before #1035, and a small limit keeps its round-trip budget.
#[test]
fn a_batch_showing_half_the_pending_output_limit_is_acknowledged_at_once() {
    let running = |pending_output_limit: usize| {
        let mut protocol: UdpProtocol<TestConfig> =
            create_protocol(vec![PlayerHandle::new(0)], 2, 1, 8);
        protocol.protocol_config.pending_output_limit = pending_output_limit;
        protocol.synchronize().unwrap();
        complete_test_sync(&mut protocol);
        protocol.send_queue.clear();
        protocol.event_queue.clear();
        protocol
    };
    let acks = |protocol: &UdpProtocol<TestConfig>| -> Vec<Frame> {
        protocol
            .send_queue
            .iter()
            .filter_map(|message| match message.body {
                MessageBody::InputAck(InputAck { ack_frame }) => Some(ack_frame),
                _ => None,
            })
            .collect()
    };
    let connect_status = vec![ConnectionStatus::default(); 2];
    let send = |sender: &mut UdpProtocol<TestConfig>, frame: i32| {
        let mut inputs: BTreeMap<PlayerHandle, PlayerInput<TestInput>> = BTreeMap::new();
        inputs.insert(
            PlayerHandle::new(0),
            PlayerInput::new(Frame::new(frame), TestInput { inp: 7 }),
        );
        sender.send_input(&inputs, &connect_status);
        sender
            .send_queue
            .drain(..)
            .find_map(|message| match message.body {
                MessageBody::Input(input) => Some(input),
                _ => None,
            })
            .expect("the sender queues an Input")
    };

    // A limit of 4: a backlog of one frame is owed, two is half the limit.
    let mut sender = running(4);
    let mut receiver = running(4);
    receiver.on_input(&send(&mut sender, 0));
    assert!(receiver.input_ack_owed);
    assert_eq!(acks(&receiver), Vec::<Frame>::new());
    let unacked = send(&mut sender, 1);
    assert_eq!(
        unacked.start_frame,
        Frame::new(0),
        "frame 0 is still unacked"
    );
    receiver.on_input(&unacked);
    assert_eq!(
        acks(&receiver),
        vec![Frame::new(1)],
        "a backlog of half the limit is acknowledged in the same poll"
    );

    // A limit of 1: every batch, as before #1035.
    let mut sender = running(1);
    let mut receiver = running(1);
    receiver.on_input(&send(&mut sender, 0));
    assert_eq!(acks(&receiver), vec![Frame::new(0)]);
}

// Methods that only tests call. They live here because the package leaves this file out (#1269).

impl<T: Config> UdpProtocol<T> {
    /// The peer asks for a copy.
    pub(crate) fn request_input_for_tests(&mut self, request: InputRequest) {
        self.on_input_request(request);
    }

    /// When the peer last sent a new input, and a new report.
    pub(crate) fn seed_last_news_for_tests(&mut self, input: Instant, report: Instant) {
        self.last_new_input = Some(input);
        self.last_new_report = Some(report);
    }

    /// The messages that wait to be sent.
    pub(crate) fn queued_kinds_for_tests(&self) -> Vec<crate::MessageKind> {
        self.send_queue.iter().map(Message::kind).collect()
    }

    /// The peer sends a copy.
    pub(crate) fn relay_input_for_tests(&mut self, copy: &RelayedInput) {
        self.on_relayed_input(copy);
    }

    /// Makes the peer look silent without advancing an injected clock.
    pub(crate) fn set_last_recv_time_for_tests(&mut self, at: Instant) {
        self.last_recv_time = at;
    }

    pub(crate) fn force_running_for_tests(&mut self) {
        self.state = ProtocolState::Running;
        self.remote_conn_id = 1;
        self.peer_ready = Some(Ready { all: true });
    }

    /// The peer reports that `player` was removed after `last_frame`.
    pub(crate) fn report_removal_for_tests(&mut self, player: PlayerHandle, last_frame: Frame) {
        let mut body = Input {
            peer_connect_status: self.peer_connect_status.clone(),
            ..Input::default()
        };
        body.peer_connect_status[player.as_usize()] = ConnectionStatus {
            disconnected: true,
            last_frame,
            epoch: 0,
        };
        self.merge_peer_connect_status(&body);
    }

    /// The session has heard that the peer left or went silent.
    pub(crate) fn report_disconnect_for_tests(&mut self) {
        self.disconnect_event_sent = true;
    }

    /// A packet from the peer arrives now.
    pub(crate) fn hear_for_tests(&mut self) {
        self.last_recv_time = self.now();
    }

    pub(crate) fn set_round_trip_time_for_tests(&mut self, millis: u64) {
        self.round_trip_time = millis.into();
    }

    /// Seeds the acknowledged frame that a connect-status nudge needs.
    pub(crate) fn seed_last_acked_input_frame_for_tests(&mut self, frame: Frame) {
        self.last_acked_input.frame = frame;
    }

    /// Forces `Synchronizing` without resetting `peer_connect_status`, which a real re-arm
    /// does. Production cannot reach the resulting state; tests use it to prove that only
    /// the `is_running()` filter in `update_player_disconnects` excludes such an endpoint
    /// from the global minimum.
    pub(crate) fn force_synchronizing_for_tests(&mut self) {
        self.state = ProtocolState::Synchronizing;
    }

    /// Seeds the cached status without a packet exchange.
    pub(crate) fn set_peer_connect_status_for_tests(
        &mut self,
        handle: PlayerHandle,
        status: ConnectionStatus,
    ) {
        self.store_peer_connect_status(handle, status);
    }

    /// Seeds a slot's cached floor as if a fresh post-prune `FloorReply` had been accepted.
    /// Ignores out-of-range handles.
    pub(crate) fn set_round_floor_for_tests(&mut self, handle: PlayerHandle, floor: Frame) {
        if let Some(slot) = self.round_floor.get_mut(handle.as_usize()) {
            *slot = floor;
        }
        self.floor_reply_seq = next_floor_round_seq(self.floor_prune_seq);
        self.floor_round_fresh = true;
        // A reply is only accepted for an issued request.
        if floor_round_seq_is_newer(self.floor_reply_seq, self.floor_request_seq) {
            self.floor_request_seq = self.floor_reply_seq;
        }
        self.check_floor_round_invariants();
    }

    /// Makes [`Self::average_frame_advantage`] return exactly `target`.
    pub(crate) fn seed_frame_advantage_for_tests(&mut self, target: i32) {
        self.time_sync_layer.seed_average_for_tests(target);
    }

    /// Makes the average frame advantage half a frame.
    pub(crate) fn seed_half_a_frame_advantage_for_tests(&mut self) {
        for frame in 0..1000 {
            self.time_sync_layer.advance_frame(Frame::new(frame), 0, 1);
        }
    }

    /// Makes the average frame advantage 533 thousandths of a frame: 32 of 60 half frames.
    pub(crate) fn seed_just_over_half_a_frame_advantage_for_tests(&mut self) {
        self.seed_half_a_frame_advantage_for_tests();
        self.time_sync_layer.advance_frame(Frame::new(1000), 0, 3);
    }

    pub(crate) fn ack_classifications(&self) -> u64 {
        self.ack_classifications
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Encodes `inputs` for this endpoint alone and sends them. Sessions use
    /// [`Self::send_encoded_input`] so one encoding serves every endpoint
    /// (#893); unit tests drive a single endpoint with this.
    pub(crate) fn send_input(
        &mut self,
        inputs: &(impl InputSource<T> + ?Sized),
        connect_status: &[ConnectionStatus],
    ) {
        if !self.ready_to_send_input() {
            return;
        }

        let endpoint_data = match InputBytes::try_from_inputs::<T>(self.num_players, inputs) {
            Ok(endpoint_data) => endpoint_data,
            Err(err) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "send_input failed to serialize input bytes: {:?}",
                    err
                );
                return;
            },
        };
        self.queue_and_send_input(endpoint_data, connect_status);
    }

    /// Test-only: reads back the nudge flag so session-level tests can assert
    /// the per-poll wiring in `poll_remote_clients`.
    pub(crate) fn connect_status_nudge_for_tests(&self) -> bool {
        self.connect_status_nudge
    }
}

#[cfg(feature = "hot-join")]
impl<T: Config> UdpProtocol<T> {
    /// Handshake state for stall diagnostics: `(state, remaining roundtrips, outstanding
    /// request IDs, local conn_id, remote conn_id)`.
    pub(crate) fn sync_debug_snapshot(&self) -> (&'static str, u32, usize, u32, u32) {
        (
            self.state.as_str(),
            self.sync_remaining_roundtrips,
            self.sync_random_requests.len(),
            self.conn_id,
            self.remote_conn_id,
        )
    }

    /// States slots this session did not register, also in the sync requests queued already. For
    /// tests of what a session does behind the handshake.
    pub(crate) fn forge_slots_for_tests(
        &mut self,
        local_slots: &[PlayerHandle],
        remote_slots: &[PlayerHandle],
    ) {
        self.local_handshake.slots = slot_claim(local_slots, remote_slots);
        self.expected_slots = slot_claim(remote_slots, local_slots);
        for message in &mut self.send_queue {
            if let MessageBody::SyncRequest(request) = &mut message.body {
                request.slots = self.local_handshake.slots;
            }
        }
    }

    /// Stages a `JoinRequest` as if one had arrived, without the sync and message path.
    pub(crate) fn set_pending_join_request_for_test(&mut self, handle: usize) {
        self.pending_join_request = Some(handle);
    }

    /// Stages a `ReactivateSlot` as if one had arrived, without forging the wire path.
    pub(crate) fn set_received_reactivate_slot_for_test(&mut self, body: ReactivateSlot) {
        self.received_reactivate_slot = Some(body);
    }

    pub(crate) fn set_received_join_committed_for_test(&mut self, body: JoinCommitted) {
        self.received_join_committed = Some(body);
    }

    pub(crate) fn set_received_join_aborted_for_test(&mut self, body: JoinAborted) {
        self.received_join_aborted = Some(body);
    }

    pub(crate) fn set_received_snapshot_for_test(&mut self, body: StateSnapshot) {
        self.received_snapshot = Some(body);
    }

    pub(crate) fn defers_input_processing(&self) -> bool {
        self.defer_input_processing
    }

    /// The slot's floor, or [`Frame::NULL`] when unarmed or out of range.
    pub(crate) fn reactivation_floor_for_test(&self, handle: PlayerHandle) -> Frame {
        self.reactivation_floor
            .get(handle.as_usize())
            .copied()
            .unwrap_or(Frame::NULL)
    }

    /// Direct pending-output length for unit tests that must observe queue
    /// growth without waiting for the public metrics sampling window.
    pub(crate) fn pending_output_len_for_tests(&self) -> usize {
        self.pending_output.len()
    }
}

// ==========================================
// Copies of the peer's inputs (#1256)
// ==========================================

fn copy_of(player: u16, start_frame: i32) -> RelayedInput {
    RelayedInput {
        player,
        input: Input {
            start_frame: Frame::new(start_frame),
            ..Input::default()
        },
    }
}

#[test]
fn a_peer_can_leave_one_request_and_one_copy_for_each_player() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(1)], 3, 1, 8);
    for frame in 0..5 {
        for player in 0..100 {
            let frame = Frame::new(frame);
            protocol.on_input_request(InputRequest { player, frame });
            protocol.on_relayed_input(&copy_of(player, frame.as_i32()));
        }
    }
    let requests: Vec<_> = protocol.take_input_requests().collect();
    let newest = |player| InputRequest {
        player,
        frame: Frame::new(4),
    };
    assert_eq!(requests, [newest(0), newest(1), newest(2)]);
    let copies: Vec<_> = protocol.take_relayed_inputs().collect();
    assert_eq!(copies, [copy_of(0, 4), copy_of(1, 4), copy_of(2, 4)]);
    assert_eq!(protocol.take_input_requests().count(), 0);
    assert_eq!(protocol.take_relayed_inputs().count(), 0);
}

#[test]
fn a_copy_of_the_wrong_size_is_refused() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(1)], 3, 1, 8);
    let width = protocol.input_frame_width();
    assert!(!protocol.accept_relayed_input(Frame::new(0), &vec![0; width + 1]));
    assert_eq!(protocol.next_input_frame(), None);
    for frame in [Frame::NULL, Frame::new(-3)] {
        assert!(!protocol.accept_relayed_input(frame, &vec![0; width]));
    }
    assert!(protocol.event_queue.is_empty());

    assert!(protocol.accept_relayed_input(Frame::new(0), &vec![0; width]));
    assert_eq!(protocol.next_input_frame(), Some(Frame::new(1)));
    assert_eq!(protocol.first_input(), Some(Frame::new(0)));
    assert!(!protocol.accept_relayed_input(Frame::new(0), &vec![0; width]));
    assert_eq!(protocol.event_queue.len(), 1);
    // Accepting the last frame twice would never end.
    let mut at_the_end = create_protocol(vec![PlayerHandle::new(1)], 3, 1, 8);
    let last = Frame::new(i32::MAX);
    assert!(at_the_end.accept_relayed_input(last, &vec![0; width]));
    assert!(!at_the_end.accept_relayed_input(last, &vec![0; width]));

    // A gap would never be filled, and an invalid frame is no start.
    assert!(!protocol.accept_relayed_input(Frame::new(5), &vec![0; width]));
    assert_eq!(protocol.next_input_frame(), Some(Frame::new(1)));

    // It is not from the peer, so it does not show that the peer sends inputs.
    assert_eq!(protocol.last_new_input(), None);
}

#[test]
fn relayed_reports_only_rise_and_never_remove_a_player() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(1)], 3, 1, 8);
    let frame = |frame| Some(Frame::new(frame));
    assert!(protocol.accept_relayed_reports(&[frame(5), None, frame(7)]));
    assert!(!protocol.accept_relayed_reports(&[frame(5), None, frame(6)]));
    let report = |protocol: &UdpProtocol<TestConfig>, player| {
        let status = protocol.peer_connect_status(PlayerHandle::new(player));
        (status.disconnected, status.last_frame.as_i32())
    };
    assert_eq!(report(&protocol, 0), (false, 5));
    assert_eq!(report(&protocol, 1), (false, -1));
    assert_eq!(report(&protocol, 2), (false, 7));

    let agreed = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::new(6),
        epoch: 0,
    };
    let removed = PlayerHandle::new(2);
    assert!(protocol.accept_relayed_removal(removed, agreed));
    assert!(!protocol.accept_relayed_removal(removed, agreed));
    assert!(!protocol.accept_relayed_reports(&[None, None, frame(9)]));
    assert_eq!(report(&protocol, 2), (true, 6));
}

#[test]
fn a_relayed_ack_counts_only_for_an_input_that_was_sent() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(1)], 3, 1, 8);
    for frame in 3..6 {
        protocol.pending_output.push_back(InputBytes {
            frame: Frame::new(frame),
            bytes: vec![0; 4],
        });
    }
    for frame in [-1, 2, 6, i32::MAX] {
        protocol.accept_relayed_ack(Frame::new(frame), 0);
        assert_eq!(protocol.pending_output.len(), 3, "frame {frame}");
    }
    protocol.accept_relayed_ack(Frame::new(4), 0);
    assert_eq!(protocol.pending_output.len(), 1);
}

/// One other player may lie about what the peer holds. What it still misses must stay (#1256).
#[test]
fn an_unsure_relayed_ack_keeps_the_newest_inputs() {
    let mut protocol = create_protocol(vec![PlayerHandle::new(1)], 3, 1, 8);
    for frame in 0..8 {
        protocol.pending_output.push_back(InputBytes {
            frame: Frame::new(frame),
            bytes: vec![0; 4],
        });
    }
    protocol.accept_relayed_ack(Frame::new(7), 5);
    let kept = protocol.pending_output.iter().map(|it| it.frame.as_i32());
    assert_eq!(kept.collect::<Vec<_>>(), [3, 4, 5, 6, 7]);
    protocol.accept_relayed_ack(Frame::new(7), 5);
    assert_eq!(protocol.pending_output.len(), 5);
}

/// The session repeats the message on every poll, but one per frame is enough.
#[test]
fn the_ready_message_goes_out_at_most_once_a_frame() {
    let (config, clock) = mutable_clock_config();
    let mut protocol = create_protocol_with_config(
        vec![PlayerHandle::new(1)],
        3,
        1,
        8,
        SyncConfig::default(),
        config,
    );
    let interval = protocol.floor_request_interval();
    let mut sent = |after: Duration| {
        *clock.lock().unwrap() += after;
        let before = protocol.send_queue.len();
        protocol.send_ready(true);
        protocol.send_queue.len() - before
    };
    assert_eq!(sent(Duration::ZERO), 1);
    assert_eq!(sent(interval / 2), 0);
    assert_eq!(sent(interval / 2 + Duration::from_nanos(1)), 1);
    assert_eq!(sent(interval), 1);
}
