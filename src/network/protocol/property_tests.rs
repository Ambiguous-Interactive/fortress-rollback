//! Property tests for the network protocol.
//!
//! Moved out of `network/protocol/mod.rs` as a behavior-preserving module
//! split (#593). The module path is unchanged.
//!
//! # Invariants Tested
//!
//! ## State Machine Invariants (INV-PROTO)
//! - INV-PROTO-1: State transitions are valid (follow state diagram)
//! - INV-PROTO-2: sync_remaining_roundtrips never exceeds num_sync_packets
//! - INV-PROTO-3: sync_remaining_roundtrips is non-negative (decrements correctly)
//! - INV-PROTO-4: Connection ID number is never zero
//! - INV-PROTO-5: State predicates are consistent (is_running, is_synchronized)
//! - INV-PROTO-6: Input frame sequence is monotonic
//! - INV-PROTO-7: Checksum history is bounded
//!
//! ## Message Handling Invariants
//! - INV-PROTO-8: Sync replies only decrement counter for valid random values
//! - INV-PROTO-9: Messages in shutdown state are dropped

use super::*;
use crate::test_config::miri_case_count;
use proptest::prelude::*;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

// ========================================================================
// Test Configuration
// ========================================================================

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

fn test_addr() -> SocketAddr {
    "127.0.0.1:7000".parse().unwrap()
}

// ========================================================================
// Test Helpers
// ========================================================================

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

fn matching_sync_reply(protocol: &UdpProtocol<TestConfig>, random_reply: u32) -> SyncReply {
    protocol.local_handshake.reply(random_reply, 0)
}

/// Completes the sync process by simulating all required sync roundtrips.
fn complete_sync(protocol: &mut UdpProtocol<TestConfig>, num_packets: u32) {
    for _ in 0..num_packets {
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        let reply = matching_sync_reply(protocol, random);
        protocol.on_sync_reply(header, reply);
    }
}

// ========================================================================
// Property Test Strategies
// ========================================================================

/// Strategy for number of sync packets (1-10)
fn num_sync_packets_strategy() -> impl Strategy<Value = u32> {
    1u32..=10
}

/// Strategy for protocol seeds
fn seed_strategy() -> impl Strategy<Value = u64> {
    any::<u64>()
}

/// Strategy for frame numbers
fn frame_strategy() -> impl Strategy<Value = i32> {
    0i32..10000
}

/// Strategy for checksum values
fn checksum_strategy() -> impl Strategy<Value = u128> {
    any::<u128>()
}

/// Strategy for input values
fn input_value_strategy() -> impl Strategy<Value = u32> {
    any::<u32>()
}

/// Strategy for player count (1-4)
fn player_count_strategy() -> impl Strategy<Value = usize> {
    1usize..=4
}

/// Strategy for max prediction window
fn max_prediction_strategy() -> impl Strategy<Value = usize> {
    4usize..=16
}

// ========================================================================
// INV-PROTO-1: State transitions are valid
// ========================================================================

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]

    /// INV-PROTO-1: Protocol starts in Initializing state
    #[test]
    fn prop_protocol_starts_in_initializing(
        seed in seed_strategy(),
        num_players in player_count_strategy(),
        max_pred in max_prediction_strategy(),
    ) {
        let protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            num_players,
            1,
            max_pred,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        prop_assert!(matches!(protocol.state, ProtocolState::Initializing));
        prop_assert!(!protocol.is_synchronized());
        prop_assert!(!protocol.is_running());
    }

    /// INV-PROTO-1: synchronize() transitions from Initializing to Synchronizing
    #[test]
    fn prop_synchronize_transitions_to_synchronizing(
        seed in seed_strategy(),
    ) {
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        prop_assert!(matches!(protocol.state, ProtocolState::Initializing));

        protocol.synchronize().unwrap();
        prop_assert!(matches!(protocol.state, ProtocolState::Synchronizing));
    }

    /// INV-PROTO-1: synchronize() fails when not in Initializing state
    #[test]
    fn prop_synchronize_fails_when_not_initializing(
        seed in seed_strategy(),
    ) {
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        // First synchronize succeeds
        protocol.synchronize().unwrap();

        // Second synchronize should fail
        let result = protocol.synchronize();
        prop_assert!(result.is_err());
        // Use matches! in a separate assertion to avoid format string issues
        let is_invalid_request = matches!(
            result,
            Err(FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::WrongProtocolState { .. }
            })
        );
        prop_assert!(is_invalid_request);
    }

    /// INV-PROTO-1: Completing sync transitions to Running state
    #[test]
    fn prop_complete_sync_transitions_to_running(
        seed in seed_strategy(),
        num_packets in num_sync_packets_strategy(),
    ) {
        let sync_config = SyncConfig {
            num_sync_packets: num_packets,
            ..SyncConfig::default()
        };
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            sync_config,
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();
        prop_assert!(matches!(protocol.state, ProtocolState::Synchronizing));

        complete_sync(&mut protocol, num_packets);

        prop_assert!(matches!(protocol.state, ProtocolState::Running));
        prop_assert!(protocol.is_synchronized());
        prop_assert!(protocol.is_running());
    }

    /// INV-PROTO-1: disconnect() transitions to Disconnected state
    #[test]
    fn prop_disconnect_transitions_to_disconnected(
        seed in seed_strategy(),
    ) {
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();
        complete_sync(&mut protocol, 5);
        prop_assert!(protocol.is_running());

        protocol.disconnect();

        prop_assert!(matches!(protocol.state, ProtocolState::Disconnected));
        prop_assert!(protocol.is_synchronized()); // Still "synchronized" per API
        prop_assert!(!protocol.is_running());
    }
}

// ========================================================================
// INV-PROTO-2 & INV-PROTO-3: Sync counter invariants
// ========================================================================

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]

    /// INV-PROTO-2: sync_remaining_roundtrips starts at num_sync_packets
    #[test]
    fn prop_sync_remaining_starts_at_num_packets(
        num_packets in num_sync_packets_strategy(),
        seed in seed_strategy(),
    ) {
        let sync_config = SyncConfig {
            num_sync_packets: num_packets,
            ..SyncConfig::default()
        };
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            sync_config,
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();

        prop_assert_eq!(protocol.sync_remaining_roundtrips, num_packets);
    }

    /// INV-PROTO-3: sync_remaining_roundtrips decrements correctly
    #[test]
    fn prop_sync_remaining_decrements_correctly(
        num_packets in 2u32..=10,
        seed in seed_strategy(),
    ) {
        let sync_config = SyncConfig {
            num_sync_packets: num_packets,
            ..SyncConfig::default()
        };
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            sync_config,
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();
        let initial = protocol.sync_remaining_roundtrips;

        // Complete one roundtrip
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        let reply = matching_sync_reply(&protocol, random);
        protocol.on_sync_reply(header, reply);

        prop_assert_eq!(
            protocol.sync_remaining_roundtrips,
            initial - 1,
            "sync_remaining should decrement by 1"
        );
    }

    /// INV-PROTO-3: Invalid sync replies do not decrement counter
    #[test]
    fn prop_invalid_sync_reply_no_decrement(
        num_packets in num_sync_packets_strategy(),
        seed in seed_strategy(),
        invalid_random in any::<u32>(),
    ) {
        let sync_config = SyncConfig {
            num_sync_packets: num_packets,
            ..SyncConfig::default()
        };
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            sync_config,
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();
        let initial = protocol.sync_remaining_roundtrips;

        // Send reply with random value that doesn't match any request
        // (unless by coincidence, which is astronomically unlikely)
        if !protocol.sync_random_requests.contains(&invalid_random) {
            let header = MessageHeader::new(999);
            let reply = matching_sync_reply(&protocol, invalid_random);
            protocol.on_sync_reply(header, reply);

            prop_assert_eq!(
                protocol.sync_remaining_roundtrips,
                initial,
                "Invalid reply should not decrement sync_remaining"
            );
        }
    }
}

// ========================================================================
// INV-PROTO-4: Connection ID number invariants
// ========================================================================

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]

    /// INV-PROTO-4: connection IDs satisfy every v1 header constraint.
    #[test]
    fn prop_conn_id_is_valid(seed in seed_strategy()) {
        let protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        prop_assert!(
            super::super::is_valid_conn_id(protocol.conn_id),
            "connection ID must be nonzero with nonzero low 16 bits"
        );
    }

    /// INV-PROTO-4: Same seed produces same conn_id (determinism)
    #[test]
    fn prop_conn_id_deterministic(seed in seed_strategy()) {
        let protocol1: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        let protocol2: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        prop_assert_eq!(
            protocol1.conn_id,
            protocol2.conn_id,
            "Same seed must produce same conn_id"
        );
    }
}

// ========================================================================
// INV-PROTO-5: State predicate consistency
// ========================================================================

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]

    /// INV-PROTO-5: is_running implies is_synchronized
    #[test]
    fn prop_is_running_implies_is_synchronized(
        seed in seed_strategy(),
        num_packets in num_sync_packets_strategy(),
    ) {
        let sync_config = SyncConfig {
            num_sync_packets: num_packets,
            ..SyncConfig::default()
        };
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            sync_config,
            ProtocolConfig::deterministic(seed),
        );

        // Test in all states
        prop_assert!(!protocol.is_running() || protocol.is_synchronized());

        protocol.synchronize().unwrap();
        prop_assert!(!protocol.is_running() || protocol.is_synchronized());

        complete_sync(&mut protocol, num_packets);
        // Now running - should be synchronized
        prop_assert!(protocol.is_running());
        prop_assert!(protocol.is_synchronized());

        protocol.disconnect();
        prop_assert!(!protocol.is_running());
        prop_assert!(protocol.is_synchronized()); // Disconnected is still "synchronized"
    }

    /// INV-PROTO-5: State predicates match state enum
    #[test]
    fn prop_state_predicates_match_enum(
        seed in seed_strategy(),
    ) {
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        // Initializing
        prop_assert!(matches!(protocol.state, ProtocolState::Initializing));
        prop_assert!(!protocol.is_running());
        prop_assert!(!protocol.is_synchronized());

        // Synchronizing
        protocol.synchronize().unwrap();
        prop_assert!(matches!(protocol.state, ProtocolState::Synchronizing));
        prop_assert!(!protocol.is_running());
        prop_assert!(!protocol.is_synchronized());

        // Running
        complete_sync(&mut protocol, 5);
        prop_assert!(matches!(protocol.state, ProtocolState::Running));
        prop_assert!(protocol.is_running());
        prop_assert!(protocol.is_synchronized());

        // Disconnected
        protocol.disconnect();
        prop_assert!(matches!(protocol.state, ProtocolState::Disconnected));
        prop_assert!(!protocol.is_running());
        prop_assert!(protocol.is_synchronized());
    }
}

// ========================================================================
// INV-PROTO-6: Input frame sequence monotonicity
// ========================================================================

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]

    /// INV-PROTO-6: Pending output frames are monotonically increasing
    #[test]
    fn prop_pending_output_frames_monotonic(
        seed in seed_strategy(),
        num_frames in 1usize..20,
    ) {
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();
        complete_sync(&mut protocol, 5);

        // Add sequential frames to pending_output
        for i in 0..num_frames {
            protocol.pending_output.push_back(InputBytes {
                frame: Frame::new(i as i32),
                bytes: vec![i as u8; 4],
            });
        }

        // Verify monotonicity
        let frames: Vec<Frame> = protocol.pending_output.iter()
            .map(|ib| ib.frame)
            .collect();

        for window in frames.windows(2) {
            prop_assert!(
                window[0] < window[1],
                "Frames should be strictly increasing: {:?} should be < {:?}",
                window[0],
                window[1]
            );
        }
    }

    /// INV-PROTO-6: InputAck pops frames in order
    #[test]
    fn prop_input_ack_pops_in_order(
        seed in seed_strategy(),
        ack_frame in 0i32..10,
    ) {
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();
        complete_sync(&mut protocol, 5);

        // Add frames 0-9
        for i in 0..10 {
            protocol.pending_output.push_back(InputBytes {
                frame: Frame::new(i),
                bytes: vec![i as u8; 4],
            });
        }

        // Ack up to ack_frame
        protocol.on_input_ack(InputAck {
            ack_frame: Frame::new(ack_frame),
        });

        // All remaining frames should be > ack_frame
        for pending in &protocol.pending_output {
            prop_assert!(
                pending.frame > Frame::new(ack_frame),
                "Remaining frame {:?} should be > ack_frame {:?}",
                pending.frame,
                Frame::new(ack_frame)
            );
        }
    }
}

// ========================================================================
// INV-PROTO-7: Checksum history is bounded
// ========================================================================

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]

    /// INV-PROTO-7: Checksum history never exceeds max_checksum_history,
    /// even when the peer reports frames in arbitrary (including strictly
    /// descending) order.
    #[test]
    fn prop_checksum_history_bounded(
        seed in seed_strategy(),
        frames in prop::collection::vec(0i32..=1_000_000, 1..100),
    ) {
        let protocol_config = ProtocolConfig {
            max_checksum_history: 32,
            ..ProtocolConfig::deterministic(seed)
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
            DesyncDetection::On { interval: 1 },
            SyncConfig::default(),
            protocol_config,
            TimeSyncConfig::default(),
        )
        .expect("Failed to create protocol");

        for (i, frame) in frames.into_iter().enumerate() {
            let report = ChecksumReport {
                frame: Frame::new(frame),
                checksum: i as u128,
                basis_token: 0,
            };
            protocol.on_checksum_report(&report);
            prop_assert!(
                protocol.pending_checksums.len() <= 32,
                "Checksum history ({}) exceeded max (32) after report {}",
                protocol.pending_checksums.len(),
                i
            );
        }
    }

    /// INV-PROTO-7: Old checksums are evicted when history is full
    #[test]
    fn prop_old_checksums_evicted(
        seed in seed_strategy(),
    ) {
        let max_history = 10usize;
        let protocol_config = ProtocolConfig {
            max_checksum_history: max_history,
            ..ProtocolConfig::deterministic(seed)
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
            DesyncDetection::On { interval: 1 },
            SyncConfig::default(),
            protocol_config,
            TimeSyncConfig::default(),
        )
        .expect("Failed to create protocol");

        // Add max_history + 5 checksums
        for i in 0..(max_history + 5) {
            let report = ChecksumReport {
                frame: Frame::new(i as i32),
                checksum: i as u128,
                basis_token: 0,
            };
            protocol.on_checksum_report(&report);
        }

        // Oldest frames should have been evicted
        prop_assert!(
            !protocol.pending_checksums.contains_key(&Frame::new(0)),
            "Frame 0 should have been evicted"
        );

        // Most recent frames should still be present
        let last_frame = (max_history + 4) as i32;
        prop_assert!(
            protocol.pending_checksums.contains_key(&Frame::new(last_frame)),
            "Most recent frame {} should still be present",
            last_frame
        );
    }
}

// ========================================================================
// INV-PROTO-8 & INV-PROTO-9: Message handling invariants
// ========================================================================

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]

    /// INV-PROTO-8: Sync reply processing is idempotent for same random value
    #[test]
    fn prop_sync_reply_idempotent_same_random(
        seed in seed_strategy(),
    ) {
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();
        let initial_remaining = protocol.sync_remaining_roundtrips;

        // Get a valid random value
        let random = *protocol.sync_random_requests.iter().next().unwrap();
        let header = MessageHeader::new(999);
        let reply = matching_sync_reply(&protocol, random);

        // First reply decrements
        protocol.on_sync_reply(header, reply);
        prop_assert_eq!(
            protocol.sync_remaining_roundtrips,
            initial_remaining - 1
        );

        let after_first = protocol.sync_remaining_roundtrips;

        // Same reply again should have no effect (random already removed)
        protocol.on_sync_reply(header, reply);
        prop_assert_eq!(
            protocol.sync_remaining_roundtrips,
            after_first,
            "Duplicate sync reply should have no effect"
        );
    }

    /// INV-PROTO-9: Messages are dropped in Shutdown state
    #[test]
    fn prop_messages_dropped_in_shutdown(
        seed in seed_strategy(),
        checksum in checksum_strategy(),
        frame in frame_strategy(),
    ) {
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        protocol.state = ProtocolState::Shutdown;
        let initial_checksum_count = protocol.pending_checksums.len();

        // Try to handle a checksum report
        let msg = Message {
            header: MessageHeader::new(123),
            body: MessageBody::ChecksumReport(ChecksumReport {
                frame: Frame::new(frame),
                checksum,
                basis_token: 0,
            }),
        };
        protocol.handle_message(&msg);

        prop_assert_eq!(
            protocol.pending_checksums.len(),
            initial_checksum_count,
            "Checksums should not be added in Shutdown state"
        );

        prop_assert!(
            protocol.event_queue.is_empty(),
            "Events should not be generated in Shutdown state"
        );
    }
}

// ========================================================================
// InputBytes Property Tests
// ========================================================================

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]

    /// InputBytes roundtrip preserves data for any input values
    #[test]
    fn prop_input_bytes_roundtrip(
        input1 in input_value_strategy(),
        input2 in input_value_strategy(),
        frame in frame_strategy(),
    ) {
        let mut inputs = BTreeMap::new();
        inputs.insert(
            PlayerHandle::new(0),
            PlayerInput::new(Frame::new(frame), TestInput { inp: input1 }),
        );
        inputs.insert(
            PlayerHandle::new(1),
            PlayerInput::new(Frame::new(frame), TestInput { inp: input2 }),
        );

        let input_bytes = InputBytes::from_inputs::<TestConfig>(2, &inputs);
        let player_inputs = input_bytes.to_player_inputs::<TestConfig>(2);

        prop_assert_eq!(player_inputs.len(), 2);
        prop_assert_eq!(player_inputs[0].frame, Frame::new(frame));
        prop_assert_eq!(player_inputs[0].input.inp, input1);
        prop_assert_eq!(player_inputs[1].frame, Frame::new(frame));
        prop_assert_eq!(player_inputs[1].input.inp, input2);
    }

    /// InputBytes zeroed creates correct size for any player count
    #[test]
    fn prop_input_bytes_zeroed_size(
        num_players in 1usize..10,
    ) {
        let input_bytes = InputBytes::zeroed::<TestConfig>(num_players)
            .expect("Failed to create zeroed InputBytes");

        // TestInput is u32 = 4 bytes per player
        prop_assert_eq!(
            input_bytes.bytes.len(),
            num_players * 4,
            "Zeroed InputBytes should have 4 bytes per player"
        );
        prop_assert_eq!(input_bytes.frame, Frame::NULL);
        prop_assert!(
            input_bytes.bytes.iter().all(|&b| b == 0),
            "All bytes should be zero"
        );
    }
}

// ========================================================================
// INV-PROTO-10: Input Compression Roundtrip
// ========================================================================

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]

    /// INV-PROTO-10: Input bytes compression/decompression roundtrip preserves data.
    ///
    /// This test verifies that the full compression pipeline used in `on_input`
    /// (XOR delta encoding + RLE) correctly preserves input data through encoding
    /// and decoding, as would happen in actual network transmission.
    #[test]
    fn prop_input_compression_roundtrip(
        seed in seed_strategy(),
        num_players in player_count_strategy(),
        num_frames in 1usize..10,
    ) {
        use crate::network::compression::{decode, encode};

        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            num_players,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();
        complete_sync(&mut protocol, 5);

        // Create reference input (simulating last_acked_input)
        let reference = InputBytes::zeroed::<TestConfig>(num_players)
            .expect("Failed to create zeroed InputBytes");

        // Generate a sequence of inputs to send (simulating pending_output)
        let mut pending_inputs: Vec<InputBytes> = Vec::new();
        for i in 0..num_frames {
            let mut inputs = BTreeMap::new();
            for p in 0..num_players {
                inputs.insert(
                    PlayerHandle::new(p),
                    PlayerInput::new(
                        Frame::new(i as i32),
                        TestInput { inp: ((i * num_players + p) as u32).wrapping_mul(seed as u32) },
                    ),
                );
            }
            pending_inputs.push(InputBytes::from_inputs::<TestConfig>(num_players, &inputs));
        }

        // Encode using the same method as send_pending_output
        let encoded = encode(
            &reference.bytes,
            pending_inputs.iter().map(|gi| &gi.bytes),
        );

        // Decode using the same method as on_input
        let decoded = decode(&reference.bytes, &encoded);
        prop_assert!(decoded.is_ok(), "Decode should succeed");

        let decoded_inputs = decoded.unwrap();
        prop_assert_eq!(
            decoded_inputs.len(),
            pending_inputs.len(),
            "Decoded input count should match"
        );

        // Verify each input matches
        for (i, (original, decoded_bytes)) in pending_inputs.iter().zip(decoded_inputs.iter()).enumerate() {
            prop_assert_eq!(
                &original.bytes,
                decoded_bytes,
                "Input {} bytes should match after roundtrip",
                i
            );
        }
    }
}

// ========================================================================
// INV-PROTO-11: Frame::NULL Edge Case Handling
// ========================================================================

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]

    /// INV-PROTO-11a: Frame::NULL is correctly handled in update_local_frame_advantage.
    ///
    /// When either local_frame or last_recv_frame is NULL, the function should
    /// return early without modifying local_frame_advantage.
    #[test]
    fn prop_null_frame_in_frame_advantage(
        seed in seed_strategy(),
        round_trip_time in 0u128..1000,
    ) {
        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        protocol.round_trip_time = round_trip_time;
        let initial_advantage = protocol.local_frame_advantage;

        // Case 1: local_frame is NULL
        protocol.update_local_frame_advantage(Frame::NULL);
        prop_assert_eq!(
            protocol.local_frame_advantage,
            initial_advantage,
            "local_frame_advantage should not change when local_frame is NULL"
        );

        // Case 2: last_recv_frame is NULL (recv_inputs only has NULL entry)
        protocol.update_local_frame_advantage(Frame::new(100));
        prop_assert_eq!(
            protocol.local_frame_advantage,
            initial_advantage,
            "local_frame_advantage should not change when last_recv_frame is NULL"
        );
    }

    /// INV-PROTO-11b: Frame::NULL is used as initial decode reference.
    ///
    /// When receiving the first input (last_recv_frame is NULL), the protocol
    /// should decode using the NULL frame's zeroed input as reference.
    #[test]
    fn prop_null_frame_as_decode_reference(
        seed in seed_strategy(),
        input_value in input_value_strategy(),
    ) {
        use crate::network::compression::encode;
        use crate::network::messages::{ConnectionStatus, Input};

        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();
        complete_sync(&mut protocol, 5);

        // Verify that NULL frame entry exists (created in constructor)
        prop_assert!(
            protocol.recv_inputs.contains_key(&Frame::NULL),
            "Protocol should have Frame::NULL entry for decoding"
        );

        // Verify last_recv_frame returns NULL when only NULL entry exists
        prop_assert_eq!(
            protocol.last_recv_frame(),
            Frame::NULL,
            "last_recv_frame should return NULL initially"
        );

        // Create and encode an input for frame 0 relative to the NULL frame reference
        let zeroed_bytes = protocol
            .recv_inputs
            .get(&Frame::NULL)
            .unwrap()
            .bytes
            .clone();

        let test_input = TestInput { inp: input_value };
        let test_bytes = crate::network::codec::encode(&test_input).unwrap();
        let encoded = encode(&zeroed_bytes, std::iter::once(&test_bytes));

        let input = Input {
fingerprint: None,
            start_frame: Frame::new(0),
            ack_frame: Frame::NULL,
            blank_reference: false,
            bytes: encoded,
            peer_connect_status: vec![ConnectionStatus::default(); 2],
        };

        // Process the input
        protocol.on_input(&input);

        // Verify frame 0 was added
        prop_assert!(
            protocol.recv_inputs.contains_key(&Frame::new(0)),
            "Frame 0 should be added when decoding from NULL reference"
        );

        // Verify the input event was generated
        let has_input_event = protocol.event_queue.iter()
            .any(|e| matches!(e, Event::Input { .. }));
        prop_assert!(has_input_event, "Input event should be generated");
    }

    /// INV-PROTO-11c: Frame::NULL in pending_output triggers sequence violation check.
    ///
    /// When last_acked_input is not NULL and pending_output has non-sequential frames,
    /// a violation should be reported and send should be skipped.
    #[test]
    fn prop_null_frame_sequence_violation(
        seed in seed_strategy(),
    ) {
        use crate::network::messages::ConnectionStatus;

        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();
        complete_sync(&mut protocol, 5);

        // Set last_acked_input to frame 5
        protocol.last_acked_input = InputBytes {
            frame: Frame::new(5),
            bytes: vec![0; 4],
        };

        // Add a non-sequential frame (frame 10 instead of expected frame 6)
        protocol.pending_output.push_back(InputBytes {
            frame: Frame::new(10),
            bytes: vec![1, 2, 3, 4],
        });

        let connect_status = vec![ConnectionStatus::default(); 2];
        let initial_send_queue_len = protocol.send_queue.len();

        // Call send_pending_output - should detect violation and not queue message
        protocol.send_pending_output(&connect_status);

        // The violation path should return early without queueing a message
        // (The actual violation is reported, but we can verify no message was sent
        // because the frame sequence check fails)
        prop_assert_eq!(
            protocol.send_queue.len(),
            initial_send_queue_len,
            "No message should be queued when frame sequence is violated"
        );
    }
}

// ========================================================================
// INV-PROTO-12: Multi-Player Variation Invariants
// ========================================================================

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]

    /// INV-PROTO-12: Protocol invariants hold across varied player counts (1-4).
    ///
    /// This test systematically verifies key invariants with different player counts,
    /// ensuring the protocol behaves correctly regardless of the number of players.
    #[test]
    fn prop_multi_player_protocol_invariants(
        seed in seed_strategy(),
        num_players in player_count_strategy(),
        max_pred in max_prediction_strategy(),
        num_sync_packets in num_sync_packets_strategy(),
        num_inputs in 1usize..10,
    ) {
        let sync_config = SyncConfig {
            num_sync_packets,
            ..SyncConfig::default()
        };

        // Create handles for the remote players we're receiving from
        let handles: Vec<_> = (0..num_players).map(PlayerHandle::new).collect();

        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            handles.clone(),
            num_players,
            1,
            max_pred,
            sync_config,
            ProtocolConfig::deterministic(seed),
        );

        // INV-1: Protocol starts in Initializing
        prop_assert!(matches!(protocol.state, ProtocolState::Initializing));

        protocol.synchronize().unwrap();

        // INV-2: sync_remaining_roundtrips starts at num_sync_packets
        prop_assert_eq!(protocol.sync_remaining_roundtrips, num_sync_packets);

        complete_sync(&mut protocol, num_sync_packets);

        // INV-3: After sync, state is Running
        prop_assert!(protocol.is_running());
        prop_assert!(protocol.is_synchronized());

        // INV-4: recv_inputs has the NULL frame entry for decoding
        prop_assert!(
            protocol.recv_inputs.contains_key(&Frame::NULL),
            "recv_inputs should contain NULL frame for {} players",
            num_players
        );

        // INV-5: The NULL frame input bytes has correct size for player count
        let null_input = protocol.recv_inputs.get(&Frame::NULL).unwrap();
        // TestInput is u32 = 4 bytes per player
        let expected_size = handles.len() * 4;
        prop_assert_eq!(
            null_input.bytes.len(),
            expected_size,
            "NULL frame bytes should have {} bytes for {} players",
            expected_size,
            handles.len()
        );

        // INV-6: Adding inputs maintains correct byte sizes
        for i in 0..num_inputs {
            let mut inputs = BTreeMap::new();
            for p in 0..num_players {
                inputs.insert(
                    PlayerHandle::new(p),
                    PlayerInput::new(
                        Frame::new(i as i32),
                        TestInput { inp: (i * num_players + p) as u32 },
                    ),
                );
            }
            let input_bytes = InputBytes::from_inputs::<TestConfig>(num_players, &inputs);
            prop_assert_eq!(
                input_bytes.bytes.len(),
                num_players * 4,
                "Input bytes for frame {} should have correct size for {} players",
                i,
                num_players
            );
        }

        // INV-7: Player handles are sorted
        let handles_arc = protocol.handles();
        for window in handles_arc.windows(2) {
            prop_assert!(
                window[0] < window[1],
                "Handles should be sorted"
            );
        }
    }

    /// INV-PROTO-12b: Input event generation respects player count.
    ///
    /// When inputs are received, the correct number of Input events should be
    /// generated based on the number of remote player handles.
    #[test]
    fn prop_multi_player_input_events(
        seed in seed_strategy(),
        num_players in player_count_strategy(),
        input_values in proptest::collection::vec(input_value_strategy(), 1..=4),
    ) {
        use crate::network::compression::encode;
        use crate::network::messages::{ConnectionStatus, Input};

        let handles: Vec<_> = (0..num_players).map(PlayerHandle::new).collect();

        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            handles.clone(),
            num_players,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );
        // Snapshots are opt-in (#899); this property checks their sharing.
        protocol.enable_input_connect_status_snapshots();

        protocol.synchronize().unwrap();
        complete_sync(&mut protocol, 5);

        // Get the NULL frame reference for encoding
        let zeroed_bytes = protocol
            .recv_inputs
            .get(&Frame::NULL)
            .unwrap()
            .bytes
            .clone();

        // Create input bytes for all players
        let mut input_bytes_vec = Vec::new();
        for i in 0..handles.len() {
            let input_value = input_values.get(i).copied().unwrap_or(0);
            let test_input = TestInput { inp: input_value };
            input_bytes_vec.extend(crate::network::codec::encode(&test_input).unwrap());
        }

        let encoded = encode(&zeroed_bytes, std::iter::once(&input_bytes_vec));

        let input = Input {
fingerprint: None,
            start_frame: Frame::new(0),
            ack_frame: Frame::NULL,
            blank_reference: false,
            bytes: encoded,
            // alloc-bound: property-test peer status table at the generated bounded player count.
            peer_connect_status: vec![ConnectionStatus::default(); num_players],
        };

        protocol.event_queue.clear();
        protocol.on_input(&input);

        // Count Input events
        let input_events: Vec<_> = protocol.event_queue.iter()
            .filter_map(|e| {
                if let Event::Input {
                    player,
                    peer_connect_status: Some(peer_connect_status),
                    ..
                } = e {
                    Some((*player, peer_connect_status))
                } else {
                    None
                }
            })
            .collect();

        // Should have one Input event per player handle
        prop_assert_eq!(
            input_events.len(),
            handles.len(),
            "Should generate {} Input events for {} players",
            handles.len(),
            num_players
        );

        for pair in input_events.windows(2) {
            prop_assert!(
                Arc::ptr_eq(pair[0].1, pair[1].1),
                "all player events decoded from one packet must share its immutable status snapshot"
            );
        }

        // Verify each handle received exactly one event
        for handle in &handles {
            let count = input_events
                .iter()
                .filter(|(event_handle, _)| event_handle == handle)
                .count();
            prop_assert_eq!(
                count,
                1,
                "Player {:?} should receive exactly one Input event",
                handle
            );
        }
    }
}

// ========================================================================
// INV-PROTO-13: Input Gap Rejection
// ========================================================================

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]

    /// INV-PROTO-13: Inputs with gaps larger than 1 are rejected.
    ///
    /// When receiving an input whose start_frame is more than 1 greater than
    /// last_recv_frame (when last_recv_frame is not NULL), the input should
    /// be rejected and no new frames should be added to recv_inputs.
    #[test]
    fn prop_input_gap_rejection(
        seed in seed_strategy(),
        last_frame in 0i32..100,
        gap_size in 2i32..20,
    ) {
        use crate::network::messages::{ConnectionStatus, Input};

        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();
        complete_sync(&mut protocol, 5);

        // Set up: we have received up to last_frame
        protocol.recv_inputs.insert(
            Frame::new(last_frame),
            InputBytes {
                frame: Frame::new(last_frame),
                bytes: vec![0, 0, 0, 0],
            },
        );

        // Calculate the frame that's too far ahead
        let gap_frame = last_frame + gap_size;

        let input = Input {
fingerprint: None,
            start_frame: Frame::new(gap_frame),
            ack_frame: Frame::NULL,
            blank_reference: false,
            bytes: vec![1, 2, 3, 4], // Won't be decoded
            peer_connect_status: vec![ConnectionStatus::default(); 2],
        };

        let inputs_before = protocol.recv_inputs.len();
        protocol.event_queue.clear();

        protocol.on_input(&input);

        // Verify: no new inputs were added
        prop_assert_eq!(
            protocol.recv_inputs.len(),
            inputs_before,
            "No inputs should be added when gap is {} (> 1)",
            gap_size
        );

        // Verify the gap frame was not added
        prop_assert!(
            !protocol.recv_inputs.contains_key(&Frame::new(gap_frame)),
            "Frame {} should not be added with gap of {}",
            gap_frame,
            gap_size
        );

        // Verify no Input events were generated
        let input_event_count = protocol.event_queue.iter()
            .filter(|e| matches!(e, Event::Input { .. }))
            .count();
        prop_assert_eq!(
            input_event_count,
            0,
            "No Input events should be generated when gap is rejected"
        );
    }

    /// INV-PROTO-13b: Gap of exactly 1 is accepted (boundary condition).
    ///
    /// When receiving an input whose start_frame is exactly last_recv_frame + 1,
    /// the input should be accepted and processed.
    #[test]
    fn prop_input_gap_one_accepted(
        last_frame in 0i32..100,
    ) {
        use crate::network::compression::encode;
        use crate::network::messages::{ConnectionStatus, Input};

        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::default(),
        );

        protocol.synchronize().unwrap();
        complete_sync(&mut protocol, 5);

        // Get the input size from the NULL frame entry (this is the correct size for decode)
        let input_size = protocol
            .recv_inputs
            .get(&Frame::NULL)
            .unwrap()
            .bytes
            .len();

        // Set up: we have received up to last_frame using correctly sized bytes
        // alloc-bound: test fixture uses the received input width, bounded by the protocol input-size config.
        let last_bytes = vec![last_frame as u8; input_size];
        protocol.recv_inputs.insert(
            Frame::new(last_frame),
            InputBytes {
                frame: Frame::new(last_frame),
                bytes: last_bytes.clone(),
            },
        );

        // Create input for exactly the next frame (gap of 1)
        let next_frame = last_frame + 1;
        // alloc-bound: test fixture uses the received input width, bounded by the protocol input-size config.
        let next_bytes = vec![next_frame as u8; input_size];
        let encoded = encode(&last_bytes, std::iter::once(&next_bytes));

        let input = Input {
fingerprint: None,
            start_frame: Frame::new(next_frame),
            ack_frame: Frame::NULL,
            blank_reference: false,
            bytes: encoded,
            peer_connect_status: vec![ConnectionStatus::default(); 2],
        };

        protocol.event_queue.clear();

        protocol.on_input(&input);

        // Verify: the new frame was added.
        // Note: We check the specific frame rather than count because on_input's
        // retain logic may remove old frames (including NULL) based on history settings.
        prop_assert!(
            protocol.recv_inputs.contains_key(&Frame::new(next_frame)),
            "Frame {} should be added with gap of exactly 1",
            next_frame
        );

        // Verify the last_frame is still present (it's the decode reference)
        prop_assert!(
            protocol.recv_inputs.contains_key(&Frame::new(last_frame)),
            "Frame {} should still be present after decode",
            last_frame
        );
    }

    /// INV-PROTO-13c: First input (from NULL) is always accepted.
    ///
    /// When last_recv_frame is NULL, any start_frame should be accepted
    /// because there's no gap check when there's no previous frame.
    #[test]
    fn prop_first_input_always_accepted(
        seed in seed_strategy(),
        start_frame in 0i32..100,
    ) {
        use crate::network::compression::encode;
        use crate::network::messages::{ConnectionStatus, Input};

        let mut protocol: UdpProtocol<TestConfig> = create_protocol_with_config(
            vec![PlayerHandle::new(0)],
            2,
            1,
            8,
            SyncConfig::default(),
            ProtocolConfig::deterministic(seed),
        );

        protocol.synchronize().unwrap();
        complete_sync(&mut protocol, 5);

        // Verify we're starting from NULL
        prop_assert_eq!(
            protocol.last_recv_frame(),
            Frame::NULL,
            "Should start with NULL last_recv_frame"
        );

        // Get the NULL frame reference for encoding
        let zeroed_bytes = protocol
            .recv_inputs
            .get(&Frame::NULL)
            .unwrap()
            .bytes
            .clone();

        // Create input for an arbitrary start_frame
        let input_bytes = vec![start_frame as u8; zeroed_bytes.len()];
        let encoded = encode(&zeroed_bytes, std::iter::once(&input_bytes));

        let input = Input {
fingerprint: None,
            start_frame: Frame::new(start_frame),
            ack_frame: Frame::NULL,
            blank_reference: false,
            bytes: encoded,
            peer_connect_status: vec![ConnectionStatus::default(); 2],
        };

        protocol.event_queue.clear();
        protocol.on_input(&input);

        // Verify: the frame was added regardless of start_frame value
        prop_assert!(
            protocol.recv_inputs.contains_key(&Frame::new(start_frame)),
            "Frame {} should be accepted when last_recv_frame is NULL",
            start_frame
        );
    }
}
