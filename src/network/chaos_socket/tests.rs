//! Tests for `ChaosSocket`.
//!
//! Moved out of `chaos_socket.rs` as a behavior-preserving module split (#593).
//! The module keeps the same `network::chaos_socket::tests` path.

use super::*;
use std::net::SocketAddr;
use std::sync::Mutex;

/// A simple in-memory socket for testing.
#[derive(Default)]
struct TestSocket {
    sent: Vec<(SocketAddr, Message)>,
    to_receive: Vec<(SocketAddr, Message)>,
}

impl NonBlockingSocket<SocketAddr> for TestSocket {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        self.sent.push((*addr, msg.clone()));
    }

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        std::mem::take(&mut self.to_receive)
    }
}

/// A manually-advanceable clock for deterministic testing.
///
/// Replaces `thread::sleep()` in tests by providing a virtual time source
/// that only advances when explicitly told to. This makes test execution
/// fully deterministic regardless of system load, platform, or CI environment.
struct TestClock {
    current: Arc<Mutex<Instant>>,
}

impl TestClock {
    /// Creates a new `TestClock` starting at the current monotonic instant.
    fn new() -> Self {
        Self {
            current: Arc::new(Mutex::new(Instant::now())),
        }
    }

    /// Advances the clock by the given duration.
    fn advance(&self, duration: Duration) {
        let mut t = self.current.lock().unwrap();
        *t += duration;
    }

    /// Creates a clock function for [`ChaosSocket::with_clock()`].
    fn as_clock_fn(&self) -> Arc<dyn Fn() -> Instant + Send + Sync> {
        let current = Arc::clone(&self.current);
        Arc::new(move || *current.lock().unwrap())
    }
}

fn test_addr() -> SocketAddr {
    "127.0.0.1:8080".parse().unwrap()
}

fn test_message() -> Message {
    use crate::network::messages::{MessageBody, MessageHeader};

    Message {
        header: MessageHeader::new(0),
        body: MessageBody::KeepAlive,
    }
}

#[test]
fn test_passthrough_mode() {
    let inner = TestSocket::default();
    let mut socket = ChaosSocket::new(inner, ChaosConfig::passthrough());

    let addr = test_addr();
    let msg = test_message();

    socket.send_to(&msg, &addr);

    assert_eq!(socket.stats().packets_sent, 1);
    assert_eq!(socket.stats().packets_dropped_send, 0);
    assert_eq!(socket.inner().sent.len(), 1);
}

#[test]
fn test_packet_loss_100_percent() {
    let inner = TestSocket::default();
    let config = ChaosConfig::builder()
        .packet_loss_rate(1.0)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config);

    let addr = test_addr();
    let msg = test_message();

    // Send 10 packets
    for _ in 0..10 {
        socket.send_to(&msg, &addr);
    }

    // All should be dropped
    assert_eq!(socket.stats().packets_sent, 10);
    assert_eq!(socket.stats().packets_dropped_send, 10);
    assert_eq!(socket.inner().sent.len(), 0);
}

#[test]
fn test_packet_loss_partial() {
    let inner = TestSocket::default();
    let config = ChaosConfig::builder()
        .packet_loss_rate(0.5)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config);

    let addr = test_addr();
    let msg = test_message();

    // Send 100 packets
    for _ in 0..100 {
        socket.send_to(&msg, &addr);
    }

    // Approximately half should be dropped (with seed 42)
    let dropped = socket.stats().packets_dropped_send;
    let sent_through = socket.inner().sent.len();

    assert_eq!(dropped + sent_through as u64, 100);
    // With 50% loss, expect roughly 40-60 dropped
    assert!(dropped > 30, "Expected more drops, got {}", dropped);
    assert!(dropped < 70, "Expected fewer drops, got {}", dropped);
}

#[test]
fn test_receive_loss() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    // Queue 10 messages to receive
    for _ in 0..10 {
        inner.to_receive.push((addr, msg.clone()));
    }

    let config = ChaosConfig::builder()
        .receive_loss_rate(1.0)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config);

    let received = socket.receive_all_messages();

    assert_eq!(received.len(), 0);
    assert_eq!(socket.stats().packets_dropped_receive, 10);
}

#[test]
fn test_duplication() {
    let inner = TestSocket::default();
    let config = ChaosConfig::builder()
        .duplication_rate(1.0)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config);

    let addr = test_addr();
    let msg = test_message();

    socket.send_to(&msg, &addr);

    // Should have sent twice (original + duplicate)
    assert_eq!(socket.inner().sent.len(), 2);
    assert_eq!(socket.stats().packets_duplicated, 1);
}

#[test]
fn test_config_builder() {
    let config = ChaosConfig::builder()
        .latency_ms(100)
        .jitter_ms(20)
        .packet_loss_rate(0.1)
        .duplication_rate(0.05)
        .reorder_buffer_size(5)
        .reorder_rate(0.2)
        .seed(12345)
        .build();

    assert_eq!(config.latency, Duration::from_millis(100));
    assert_eq!(config.jitter, Duration::from_millis(20));
    assert_eq!(config.send_loss_rate, 0.1);
    assert_eq!(config.receive_loss_rate, 0.1);
    assert_eq!(config.duplication_rate, 0.05);
    assert_eq!(config.reorder_buffer_size, 5);
    assert_eq!(config.reorder_rate, 0.2);
    assert_eq!(config.seed, Some(12345));
}

#[test]
fn test_preset_configs() {
    let poor = ChaosConfig::poor_network();
    assert_eq!(poor.latency, Duration::from_millis(100));
    assert_eq!(poor.send_loss_rate, 0.05);

    let terrible = ChaosConfig::terrible_network();
    assert_eq!(terrible.latency, Duration::from_millis(250));
    assert_eq!(terrible.send_loss_rate, 0.15);
    assert!(terrible.reorder_buffer_size > 0);
}

#[test]
fn test_chaos_config_display() {
    // Test passthrough (all zeros)
    let config = ChaosConfig::passthrough();
    let display_str = config.to_string();
    assert!(display_str.contains("ChaosConfig"));
    assert!(display_str.contains("send_loss: 0.0%"));
    assert!(display_str.contains("recv_loss: 0.0%"));
    assert!(display_str.contains("seed: None"));

    // Test with values
    let config = ChaosConfig::builder()
        .latency_ms(100)
        .jitter_ms(20)
        .packet_loss_rate(0.15)
        .duplication_rate(0.05)
        .seed(42)
        .build();
    let display_str = config.to_string();
    assert!(display_str.contains("ChaosConfig"));
    assert!(display_str.contains("100ms")); // latency
    assert!(display_str.contains("20ms")); // jitter
    assert!(display_str.contains("send_loss: 15.0%"));
    assert!(display_str.contains("recv_loss: 15.0%"));
    assert!(display_str.contains("dup: 5.0%"));
    assert!(display_str.contains("seed: 42"));
}

#[test]
fn test_chaos_config_display_poor_network() {
    let config = ChaosConfig::poor_network();
    let display_str = config.to_string();
    assert!(display_str.contains("send_loss: 5.0%"));
    assert!(display_str.contains("recv_loss: 5.0%"));
}

#[test]
fn test_stats_tracking() {
    let inner = TestSocket::default();
    let config = ChaosConfig::builder()
        .packet_loss_rate(0.5)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config);

    let addr = test_addr();
    let msg = test_message();

    for _ in 0..10 {
        socket.send_to(&msg, &addr);
    }

    let stats = socket.stats();
    assert_eq!(stats.packets_sent, 10);
    assert!(stats.packets_dropped_send > 0);

    socket.reset_stats();
    assert_eq!(socket.stats().packets_sent, 0);
}

#[test]
fn test_deterministic_with_seed() {
    let run_test = |seed: u64| -> u64 {
        let inner = TestSocket::default();
        let config = ChaosConfig::builder()
            .packet_loss_rate(0.5)
            .seed(seed)
            .build();
        let mut socket = ChaosSocket::new(inner, config);

        let addr = test_addr();
        let msg = test_message();

        for _ in 0..100 {
            socket.send_to(&msg, &addr);
        }

        socket.stats().packets_dropped_send
    };

    // Same seed should produce same results
    let result1 = run_test(42);
    let result2 = run_test(42);
    assert_eq!(result1, result2);

    // Different seed should (very likely) produce different results
    let result3 = run_test(123);
    assert_ne!(result1, result3);
}

/// The seed pins the RNG stream and `TestClock` pins delivery timing, so
/// the same seed plus the same clock advances deliver the same sequence.
/// Without the clock the deadlines read the wall clock, which is why the
/// rustdoc contract requires both for a reproducible run.
#[test]
fn test_seed_and_test_clock_reproduce_the_delivered_sequence() {
    use crate::network::messages::{MessageBody, MessageHeader};

    fn delivered(seed: u64) -> (Vec<u32>, u64) {
        let addr = test_addr();
        let clock = TestClock::new();
        let config = ChaosConfig::builder()
            .latency_ms(50)
            .jitter_ms(25)
            .reorder_buffer_size(4)
            .reorder_rate(0.5)
            .seed(seed)
            .build();
        let mut socket =
            ChaosSocket::new(TestSocket::default(), config).with_clock(clock.as_clock_fn());

        let mut queued = 0u32;
        let mut delivered = Vec::new();
        for poll in 0..40 {
            // Stagger arrivals so reorder releases and fault draws
            // interleave across polls instead of arriving in one batch.
            let batch = if poll == 0 {
                4
            } else if poll % 3 == 0 {
                2
            } else {
                0
            };
            for _ in 0..batch {
                if queued >= 20 {
                    break;
                }
                socket.inner_mut().to_receive.push((
                    addr,
                    Message {
                        header: MessageHeader::new(queued),
                        body: MessageBody::KeepAlive,
                    },
                ));
                queued += 1;
            }
            for (_addr, msg) in socket.receive_all_messages() {
                delivered.push(msg.header.conn_id);
            }
            clock.advance(Duration::from_millis(10));
        }
        (delivered, socket.stats().packets_reordered)
    }

    let (first, first_reordered) = delivered(7);
    let (second, second_reordered) = delivered(7);

    let mut unique = first.clone();
    unique.sort_unstable();
    assert_eq!(
            unique,
            (0..20u32).collect::<Vec<_>>(),
            "40 polls (390ms of virtual time before the last poll) must drain every distinct 75ms-maximum packet exactly once"
        );
    assert_eq!(
        first, second,
        "the same seed and clock advances must deliver the same sequence"
    );
    assert_eq!(first_reordered, second_reordered);
    assert!(
        first_reordered > 0,
        "the fixture must exercise reordering, got {first_reordered} reordered packets"
    );
}

#[test]
fn test_asymmetric_loss() {
    let config = ChaosConfig::builder()
        .send_loss_rate(0.8)
        .receive_loss_rate(0.2)
        .build();

    assert_eq!(config.send_loss_rate, 0.8);
    assert_eq!(config.receive_loss_rate, 0.2);
}

#[test]
fn test_loss_rate_clamping() {
    let config = ChaosConfig::builder()
            .packet_loss_rate(1.5) // Should clamp to 1.0
            .build();

    assert_eq!(config.send_loss_rate, 1.0);
    assert_eq!(config.receive_loss_rate, 1.0);

    let config2 = ChaosConfig::builder()
            .packet_loss_rate(-0.5) // Should clamp to 0.0
            .build();

    assert_eq!(config2.send_loss_rate, 0.0);
    assert_eq!(config2.receive_loss_rate, 0.0);
}

#[test]
fn test_latency_delays_delivery() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    // Queue a message to receive
    inner.to_receive.push((addr, msg));

    const LATENCY_MS: u64 = 500;
    const EARLY_CHECK_MS: u64 = 100; // Check well before delivery time
    const LATE_CHECK_MS: u64 = 600; // Check well after delivery time

    let clock = TestClock::new();
    let config = ChaosConfig::builder()
        .latency_ms(LATENCY_MS)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config).with_clock(clock.as_clock_fn());

    // First receive - packet goes into in-flight queue
    let received = socket.receive_all_messages();
    assert_eq!(
        received.len(),
        0,
        "Packet should be delayed immediately after receive"
    );
    assert_eq!(socket.packets_in_flight(), 1, "Packet should be in flight");

    // Advance clock less than latency - should still be delayed
    clock.advance(Duration::from_millis(EARLY_CHECK_MS));
    let received = socket.receive_all_messages();
    assert_eq!(
        received.len(),
        0,
        "Packet should still be delayed after {}ms (latency: {}ms, in_flight: {})",
        EARLY_CHECK_MS,
        LATENCY_MS,
        socket.packets_in_flight()
    );

    // Advance clock well past the latency - now delivered
    clock.advance(Duration::from_millis(LATE_CHECK_MS - EARLY_CHECK_MS));
    let received = socket.receive_all_messages();
    assert_eq!(
        received.len(),
        1,
        "Packet should be delivered after {}ms total (latency: {}ms, in_flight: {})",
        LATE_CHECK_MS,
        LATENCY_MS,
        socket.packets_in_flight()
    );
    assert_eq!(socket.packets_in_flight(), 0, "No more packets in flight");
}

#[test]
fn socket_metrics_reports_oldest_queue_age() {
    let mut inner = TestSocket::default();
    inner.to_receive.push((test_addr(), test_message()));
    let clock = TestClock::new();
    let config = ChaosConfig::builder().latency_ms(200).seed(42).build();
    let mut socket = ChaosSocket::new(inner, config).with_clock(clock.as_clock_fn());

    assert_eq!(
        socket.receive_all_messages(),
        Vec::<(SocketAddr, Message)>::new()
    );
    let queued = socket.socket_metrics();
    assert_eq!(queued.queue_depth, 1);
    assert_eq!(queued.oldest_queued_ms, 0);

    clock.advance(Duration::from_millis(75));
    let aged = socket.socket_metrics();
    assert_eq!(aged.queue_depth, 1);
    assert_eq!(aged.oldest_queued_ms, 75);

    clock.advance(Duration::from_millis(150));
    let delivered = socket.receive_all_messages();
    assert_eq!(delivered.len(), 1);
    let drained = socket.socket_metrics();
    assert_eq!(drained.queue_depth, 0);
    assert_eq!(drained.oldest_queued_ms, 0);
}

#[test]
#[cfg(not(miri))] // Miri cannot execute foreign functions like socket()
fn real_udp_send_loss_samples_accepted_against_delivered() {
    use crate::UdpNonBlockingSocket;
    use std::net::{IpAddr, Ipv4Addr};

    let inner = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let mut receiver = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let receiver_local = receiver.local_addr().unwrap();
    let receiver_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), receiver_local.port());
    let config = ChaosConfig::builder().send_loss_rate(0.25).seed(42).build();
    let mut sender = ChaosSocket::new(inner, config);

    const TOTAL: u64 = 100;
    let msg = Message {
        header: crate::network::messages::MessageHeader::new(0x7777),
        body: crate::network::messages::MessageBody::KeepAlive,
    };
    let mut received = 0usize;
    for index in 0..TOTAL {
        sender.send_to(&msg, &receiver_addr);
        if index % 10 == 9 {
            received = received.saturating_add(receiver.receive_all_messages().len());
        }
    }
    for _ in 0..20 {
        let remaining = usize::try_from(TOTAL)
            .unwrap_or(usize::MAX)
            .saturating_sub(received);
        if remaining == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        received = received.saturating_add(receiver.receive_all_messages().len());
    }

    let accepted = sender.socket_metrics();
    let delivered = receiver.socket_metrics();
    let dropped = sender.stats().packets_dropped_send;
    assert!(
        dropped > 0,
        "seeded send loss must drop at least one packet"
    );
    assert_eq!(
        accepted.datagrams_sent.saturating_add(dropped),
        TOTAL,
        "accepted sends plus adapter drops must equal offered datagrams: {accepted:?}"
    );
    assert!(
        accepted.datagrams_sent < TOTAL,
        "the sampler must observe adapter-level loss: {accepted:?}"
    );
    assert!(
        delivered.datagrams_received > 0 && delivered.datagrams_received <= accepted.datagrams_sent,
        "delivered datagrams must be a positive subset of accepted sends: \
             accepted={accepted:?} delivered={delivered:?}"
    );
    assert_eq!(
        u64::try_from(received).unwrap_or(u64::MAX),
        delivered.datagrams_received,
        "the loop's decoded count must match the receiver's adapter counter: \
             received={received} delivered={delivered:?} accepted={accepted:?}"
    );
    assert_eq!(accepted.queue_depth, 0, "zero-latency sends are not queued");
}

#[test]
fn test_zero_latency_immediate_delivery() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    // Queue messages to receive
    for _ in 0..5 {
        inner.to_receive.push((addr, msg.clone()));
    }

    // Passthrough mode (zero latency)
    let mut socket = ChaosSocket::new(inner, ChaosConfig::passthrough());

    // Messages should be delivered immediately (within tiny jitter of Instant::now())
    let received = socket.receive_all_messages();
    assert_eq!(
        received.len(),
        5,
        "All packets should be delivered immediately"
    );
}

#[test]
fn receive_all_messages_caps_passthrough_batch() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();
    let overflow = 10usize;
    let cap = crate::network::MAX_RECEIVE_MESSAGES_PER_POLL;

    for _ in 0..cap + overflow {
        inner.to_receive.push((addr, msg.clone()));
    }

    let mut socket = ChaosSocket::new(inner, ChaosConfig::passthrough());
    let received = socket.receive_all_messages();

    assert_eq!(received.len(), cap);
    assert_eq!(socket.packets_in_flight(), 0);
    assert_eq!(
        socket.stats().packets_dropped_receive,
        u64::try_from(overflow).unwrap()
    );
}

#[test]
fn receive_all_messages_caps_in_flight_queue() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();
    let overflow = 10usize;
    let cap = crate::network::MAX_RECEIVE_MESSAGES_PER_POLL;

    for _ in 0..cap + overflow {
        inner.to_receive.push((addr, msg.clone()));
    }

    let clock = TestClock::new();
    let config = ChaosConfig::builder().latency_ms(1_000).build();
    let mut socket = ChaosSocket::new(inner, config).with_clock(clock.as_clock_fn());

    let received = socket.receive_all_messages();

    assert_eq!(received.len(), 0);
    assert_eq!(socket.packets_in_flight(), cap);
    assert_eq!(
        socket.stats().packets_dropped_receive,
        u64::try_from(overflow).unwrap()
    );

    clock.advance(Duration::from_secs(1));
    let received = socket.receive_all_messages();
    assert_eq!(received.len(), cap);
    assert_eq!(socket.packets_in_flight(), 0);
}

#[test]
fn receive_all_messages_reports_in_flight_cap_across_polls() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();
    let cap = crate::network::MAX_RECEIVE_MESSAGES_PER_POLL;
    // alloc-bound: test fills the bounded per-poll receive cap.
    inner.to_receive = vec![(addr, msg.clone()); cap];

    let clock = TestClock::new();
    let config = ChaosConfig::builder().latency_ms(1_000).build();
    let mut socket = ChaosSocket::new(inner, config).with_clock(clock.as_clock_fn());
    assert_eq!(socket.receive_all_messages(), Vec::new());
    assert_eq!(socket.packets_in_flight(), cap);

    // A later poll starts with a full in-flight queue and a fresh
    // per-poll acceptance counter, so the in-flight guard is the first
    // limit hit.
    socket.inner_mut().to_receive.push((addr, msg));
    assert_eq!(socket.receive_all_messages(), Vec::new());
    assert_eq!(socket.packets_in_flight(), cap);
}

#[test]
fn deliver_ready_packets_reports_per_poll_ready_cap() {
    let addr = test_addr();
    let msg = test_message();
    let cap = crate::network::MAX_RECEIVE_MESSAGES_PER_POLL;
    let clock = TestClock::new();
    let now = clock.current.lock().unwrap().to_owned();
    let mut socket = ChaosSocket::new(TestSocket::default(), ChaosConfig::passthrough())
        .with_clock(clock.as_clock_fn());
    for _ in 0..cap + 1 {
        socket.in_flight.push_back(InFlightPacket {
            addr,
            msg: msg.clone(),
            queued_at: now,
            delay: Duration::ZERO,
        });
    }

    let ready = socket.deliver_ready_packets();

    assert_eq!(ready.len(), cap);
    assert_eq!(socket.packets_in_flight(), 1);
}

#[test]
fn apply_reordering_reports_buffer_cap_and_clears_batch() {
    let addr = test_addr();
    let msg = test_message();
    let cap = crate::network::MAX_RECEIVE_MESSAGES_PER_POLL;
    let config = ChaosConfig::builder()
        .reorder_buffer_size(cap)
        .reorder_rate(1.0)
        .seed(7)
        .build();
    let mut socket = ChaosSocket::new(TestSocket::default(), config);
    // alloc-bound: test fills at most the configured reorder-buffer cap.
    socket.reorder_buffer = vec![(addr, msg.clone()); cap - 1];
    let mut messages = vec![(addr, msg); 2];

    socket.apply_reordering(&mut messages);

    // The overflowed incoming batch is dropped; the already-buffered
    // packets are released because no new messages arrived.
    assert_eq!(messages.len(), cap - 1);
    assert_eq!(socket.reorder_buffer, Vec::new());
}

#[test]
fn test_in_flight_count() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    // Queue 5 messages
    for _ in 0..5 {
        inner.to_receive.push((addr, msg.clone()));
    }

    const LATENCY_MS: u64 = 300;
    const WAIT_MS: u64 = 500; // Well past latency

    let clock = TestClock::new();
    let config = ChaosConfig::builder().latency_ms(LATENCY_MS).build();
    let mut socket = ChaosSocket::new(inner, config).with_clock(clock.as_clock_fn());

    // Queues packets in flight; return value discarded, testing in_flight count
    let _ = socket.receive_all_messages();
    assert_eq!(
        socket.packets_in_flight(),
        5,
        "All 5 packets should be in flight"
    );

    // Advance clock well past latency and check they're delivered
    clock.advance(Duration::from_millis(WAIT_MS));
    let received = socket.receive_all_messages();
    assert_eq!(
        received.len(),
        5,
        "All 5 packets should be delivered after {}ms (latency: {}ms, in_flight: {})",
        WAIT_MS,
        LATENCY_MS,
        socket.packets_in_flight()
    );
    assert_eq!(
        socket.packets_in_flight(),
        0,
        "No packets should remain in flight"
    );
}

#[test]
fn test_burst_loss_drops_consecutive_packets() {
    let inner = TestSocket::default();
    // 100% probability of burst, 5 packets per burst
    let config = ChaosConfig::builder().burst_loss(1.0, 5).seed(42).build();
    let mut socket = ChaosSocket::new(inner, config);

    let addr = test_addr();
    let msg = test_message();

    // Send 10 packets - first 5 should be dropped (burst), next 5 should trigger another burst
    for _ in 0..10 {
        socket.send_to(&msg, &addr);
    }

    // All 10 packets should be dropped due to burst loss
    assert_eq!(socket.stats().packets_sent, 10);
    assert_eq!(socket.stats().packets_dropped_burst, 10);
    assert_eq!(socket.stats().burst_loss_events, 2); // Two bursts of 5
    assert_eq!(socket.inner().sent.len(), 0);
}

#[test]
fn test_burst_loss_partial_probability() {
    let inner = TestSocket::default();
    // 50% probability of starting a burst, 3 packets per burst
    let config = ChaosConfig::builder().burst_loss(0.5, 3).seed(42).build();
    let mut socket = ChaosSocket::new(inner, config);

    let addr = test_addr();
    let msg = test_message();

    // Send 20 packets
    for _ in 0..20 {
        socket.send_to(&msg, &addr);
    }

    // Some packets should be dropped in bursts
    let dropped = socket.stats().packets_dropped_burst;
    let sent_through = socket.inner().sent.len();
    let burst_events = socket.stats().burst_loss_events;

    // Should have some burst events
    assert!(burst_events > 0, "Expected at least one burst event");
    // Each burst drops up to 3 packets (may be fewer if burst starts near end of packet stream)
    // dropped should be between (events * 1) and (events * burst_length)
    assert!(
        dropped >= burst_events,
        "At least one packet should be dropped per burst event"
    );
    assert!(
        dropped <= burst_events * 3,
        "Should not drop more than burst_length per event"
    );
    // Total should add up
    assert_eq!(
        dropped + sent_through as u64,
        20,
        "dropped + sent should equal 20"
    );
}

#[test]
fn test_burst_loss_builder() {
    let config = ChaosConfig::builder().burst_loss(0.2, 8).build();

    assert_eq!(config.burst_loss_probability, 0.2);
    assert_eq!(config.burst_loss_length, 8);
}

#[test]
fn test_burst_loss_stats_tracking() {
    let inner = TestSocket::default();
    let config = ChaosConfig::builder().burst_loss(1.0, 3).seed(42).build();
    let mut socket = ChaosSocket::new(inner, config);

    let addr = test_addr();
    let msg = test_message();

    // Send exactly 3 packets (one burst)
    for _ in 0..3 {
        socket.send_to(&msg, &addr);
    }

    assert_eq!(socket.stats().burst_loss_events, 1);
    assert_eq!(socket.stats().packets_dropped_burst, 3);

    // Reset and verify stats cleared
    socket.reset_stats();
    assert_eq!(socket.stats().burst_loss_events, 0);
    assert_eq!(socket.stats().packets_dropped_burst, 0);
}

// ============================================================================
// ChaosConfig Preset Tests
// ============================================================================

#[test]
fn test_passthrough_preset_has_no_effects() {
    let config = ChaosConfig::passthrough();

    assert_eq!(config.latency, Duration::ZERO);
    assert_eq!(config.jitter, Duration::ZERO);
    assert_eq!(config.send_loss_rate, 0.0);
    assert_eq!(config.receive_loss_rate, 0.0);
    assert_eq!(config.duplication_rate, 0.0);
    assert_eq!(config.reorder_buffer_size, 0);
    assert_eq!(config.reorder_rate, 0.0);
    assert_eq!(config.burst_loss_probability, 0.0);
    assert_eq!(config.burst_loss_length, 0);
}

#[test]
fn test_high_latency_preset() {
    let config = ChaosConfig::high_latency(150);

    assert_eq!(config.latency, Duration::from_millis(150));
    // Should have no other effects
    assert_eq!(config.jitter, Duration::ZERO);
    assert_eq!(config.send_loss_rate, 0.0);
    assert_eq!(config.receive_loss_rate, 0.0);
}

#[test]
fn test_lossy_preset() {
    let config = ChaosConfig::lossy(0.1);

    assert_eq!(config.send_loss_rate, 0.1);
    assert_eq!(config.receive_loss_rate, 0.1);
    // Should have no latency
    assert_eq!(config.latency, Duration::ZERO);
}

#[test]
fn test_poor_network_preset() {
    let config = ChaosConfig::poor_network();

    // Should have moderate latency
    assert!(config.latency >= Duration::from_millis(50));
    assert!(config.latency <= Duration::from_millis(200));
    // Should have some jitter
    assert!(config.jitter > Duration::ZERO);
    // Should have moderate loss (2-10%)
    assert!(config.send_loss_rate >= 0.02);
    assert!(config.send_loss_rate <= 0.10);
    assert!(config.receive_loss_rate >= 0.02);
    assert!(config.receive_loss_rate <= 0.10);
}

#[test]
fn test_terrible_network_preset() {
    let config = ChaosConfig::terrible_network();
    let poor = ChaosConfig::poor_network();

    // Should be worse than poor network
    assert!(config.latency > poor.latency);
    assert!(config.jitter > poor.jitter);
    assert!(config.send_loss_rate > poor.send_loss_rate);
    // Should have reordering
    assert!(config.reorder_buffer_size > 0);
    assert!(config.reorder_rate > 0.0);
    // Should have some duplication
    assert!(config.duplication_rate > 0.0);
}

#[test]
fn test_mobile_network_preset() {
    let config = ChaosConfig::mobile_network();

    // Mobile characteristics:
    // - Moderate latency (40-100ms typical for 4G/LTE)
    assert!(config.latency >= Duration::from_millis(40));
    assert!(config.latency <= Duration::from_millis(100));
    // - High jitter (20-60ms)
    assert!(config.jitter >= Duration::from_millis(20));
    assert!(config.jitter <= Duration::from_millis(60));
    // - Higher packet loss than wired (8-15%)
    assert!(config.send_loss_rate >= 0.08);
    assert!(config.send_loss_rate <= 0.15);
    // - Should have burst loss for handoffs
    assert!(config.burst_loss_probability > 0.0);
    assert!(config.burst_loss_length > 0);
    // - Some reordering
    assert!(config.reorder_buffer_size > 0);
}

#[test]
fn test_wifi_interference_preset() {
    let config = ChaosConfig::wifi_interference();

    // WiFi characteristics:
    // - Low base latency (WiFi is fast when working)
    assert!(config.latency < Duration::from_millis(30));
    // - Moderate jitter from contention
    assert!(config.jitter > Duration::ZERO);
    assert!(config.jitter <= Duration::from_millis(40));
    // - Low baseline loss
    assert!(config.send_loss_rate <= 0.05);
    // - Should have burst loss pattern (key characteristic)
    assert!(config.burst_loss_probability > 0.0);
    assert!(config.burst_loss_length > 0);
    // Burst loss should be more likely than mobile (interference is frequent)
    let mobile = ChaosConfig::mobile_network();
    assert!(config.burst_loss_probability >= mobile.burst_loss_probability);
}

#[test]
fn test_intercontinental_preset() {
    let config = ChaosConfig::intercontinental();

    // Intercontinental characteristics:
    // - High but stable latency (100-150ms)
    assert!(config.latency >= Duration::from_millis(100));
    assert!(config.latency <= Duration::from_millis(150));
    // - Low jitter (stable undersea cables)
    assert!(config.jitter <= Duration::from_millis(20));
    // - Low packet loss (well-provisioned backbone)
    assert!(config.send_loss_rate <= 0.03);
    // - No burst loss (stable infrastructure)
    assert_eq!(config.burst_loss_probability, 0.0);
}

#[test]
fn test_preset_ordering_by_severity() {
    // Verify presets are ordered from least to most severe
    let passthrough = ChaosConfig::passthrough();
    let wifi = ChaosConfig::wifi_interference();
    let poor = ChaosConfig::poor_network();
    let mobile = ChaosConfig::mobile_network();
    let terrible = ChaosConfig::terrible_network();

    // Passthrough should have no effects
    assert_eq!(passthrough.send_loss_rate, 0.0);

    // WiFi should have low base loss but burst
    assert!(wifi.send_loss_rate < poor.send_loss_rate);

    // Poor should be less severe than mobile/terrible
    assert!(poor.send_loss_rate < mobile.send_loss_rate);
    assert!(poor.latency < terrible.latency);

    // Terrible should be the worst
    assert!(terrible.latency >= poor.latency);
    assert!(terrible.send_loss_rate >= poor.send_loss_rate);
}

#[test]
fn test_all_presets_have_sensible_values() {
    let presets = [
        ("passthrough", ChaosConfig::passthrough()),
        ("high_latency", ChaosConfig::high_latency(100)),
        ("lossy", ChaosConfig::lossy(0.1)),
        ("poor_network", ChaosConfig::poor_network()),
        ("terrible_network", ChaosConfig::terrible_network()),
        ("mobile_network", ChaosConfig::mobile_network()),
        ("wifi_interference", ChaosConfig::wifi_interference()),
        ("intercontinental", ChaosConfig::intercontinental()),
    ];

    for (name, config) in presets {
        // Loss rates should be in valid range
        assert!(
            (0.0..=1.0).contains(&config.send_loss_rate),
            "{name}: send_loss_rate out of range"
        );
        assert!(
            (0.0..=1.0).contains(&config.receive_loss_rate),
            "{name}: receive_loss_rate out of range"
        );
        assert!(
            (0.0..=1.0).contains(&config.duplication_rate),
            "{name}: duplication_rate out of range"
        );
        assert!(
            (0.0..=1.0).contains(&config.reorder_rate),
            "{name}: reorder_rate out of range"
        );
        assert!(
            (0.0..=1.0).contains(&config.burst_loss_probability),
            "{name}: burst_loss_probability out of range"
        );

        // Latency should not be absurdly high (< 1 second)
        assert!(
            config.latency < Duration::from_secs(1),
            "{name}: latency too high"
        );

        // Jitter should not exceed latency by too much
        assert!(
            config.jitter <= config.latency + Duration::from_millis(100),
            "{name}: jitter unreasonably high compared to latency"
        );
    }
}

// ============================================================================
// DATA-DRIVEN LATENCY TESTS
// ============================================================================
// These tests verify latency behavior with various configurations using a
// data-driven approach to catch edge cases.

#[test]
fn nonzero_jitter_changes_seeded_delivery_delays_within_bounds() {
    let base = Duration::from_millis(100);
    let jitter = Duration::from_millis(50);
    let config = ChaosConfig::builder()
        .latency(base)
        .jitter(jitter)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(TestSocket::default(), config);

    let delays: Vec<_> = (0..16).map(|_| socket.calculate_delivery_delay()).collect();
    assert!(
        delays.iter().any(|&delay| delay != base),
        "enabled jitter must vary at least one delay in the fixed seeded sample"
    );
    assert!(
        delays.iter().any(|&delay| delay < base),
        "symmetric jitter must reduce at least one delay in the fixed seeded sample"
    );
    assert!(
        delays.iter().any(|&delay| delay > base),
        "symmetric jitter must increase at least one delay in the fixed seeded sample"
    );
    assert!(delays
        .iter()
        .all(|&delay| (base - jitter..=base + jitter).contains(&delay)));
}

/// Test case for data-driven latency testing
struct LatencyTestCase {
    name: &'static str,
    latency_ms: u64,
    jitter_ms: u64,
    packet_count: usize,
}

impl LatencyTestCase {
    const fn new(name: &'static str, latency_ms: u64, jitter_ms: u64, packet_count: usize) -> Self {
        Self {
            name,
            latency_ms,
            jitter_ms,
            packet_count,
        }
    }
}

/// Data-driven test: packets should never be delivered before minimum delivery time
#[test]
fn test_latency_minimum_delivery_time_data_driven() {
    const TEST_CASES: &[LatencyTestCase] = &[
        LatencyTestCase::new("zero_latency", 0, 0, 1),
        LatencyTestCase::new("small_latency", 50, 0, 1),
        LatencyTestCase::new("medium_latency", 200, 0, 3),
        LatencyTestCase::new("with_jitter", 200, 50, 3),
        LatencyTestCase::new("high_jitter", 200, 100, 5),
    ];

    for case in TEST_CASES {
        let mut inner = TestSocket::default();
        let addr = test_addr();
        let msg = test_message();

        for _ in 0..case.packet_count {
            inner.to_receive.push((addr, msg.clone()));
        }

        let config = ChaosConfig::builder()
            .latency_ms(case.latency_ms)
            .jitter_ms(case.jitter_ms)
            .seed(42)
            .build();
        // A wall clock makes "not delivered yet" depend on how long the
        // test itself takes; Miri's slow interpreter can cross the entire
        // minimum delay between the two receives. Drive the socket's clock
        // explicitly instead so the assertion is deterministic on every
        // target and instrumentation level.
        let clock = TestClock::new();
        let mut socket = ChaosSocket::new(inner, config).with_clock(clock.as_clock_fn());

        // First receive - packets go into in-flight queue; return value discarded, testing timing
        let _ = socket.receive_all_messages();

        // Calculate minimum time before any packet could be delivered:
        // min_delivery_time = latency - jitter (but not less than 0)
        let min_delivery_ms = case.latency_ms.saturating_sub(case.jitter_ms);

        if min_delivery_ms > 0 {
            clock.advance(Duration::from_millis(min_delivery_ms.saturating_sub(1)));
            let received = socket.receive_all_messages();
            assert_eq!(
                received.len(),
                0,
                "[{}] Packets delivered before the minimum delivery time! \
                     min_delivery={}ms, jitter={}ms",
                case.name,
                min_delivery_ms,
                case.jitter_ms
            );
        }
    }
}

/// Data-driven test: packets should always be delivered after maximum delivery time
#[test]
fn test_latency_maximum_delivery_time_data_driven() {
    const TEST_CASES: &[LatencyTestCase] = &[
        LatencyTestCase::new("small_latency", 100, 0, 1),
        LatencyTestCase::new("medium_latency", 200, 0, 3),
        LatencyTestCase::new("with_jitter", 200, 50, 3),
    ];

    for case in TEST_CASES {
        let mut inner = TestSocket::default();
        let addr = test_addr();
        let msg = test_message();

        for _ in 0..case.packet_count {
            inner.to_receive.push((addr, msg.clone()));
        }

        let clock = TestClock::new();
        let config = ChaosConfig::builder()
            .latency_ms(case.latency_ms)
            .jitter_ms(case.jitter_ms)
            .seed(42)
            .build();
        let mut socket = ChaosSocket::new(inner, config).with_clock(clock.as_clock_fn());

        // First receive - packets go into in-flight queue; return value discarded, testing timing
        let _ = socket.receive_all_messages();
        let in_flight_initial = socket.packets_in_flight();

        // Advance clock past maximum delivery time:
        // max_delivery_time = latency + jitter
        let max_delivery_ms = case.latency_ms + case.jitter_ms + 1;

        clock.advance(Duration::from_millis(max_delivery_ms));

        let received = socket.receive_all_messages();
        assert_eq!(
            received.len(),
            case.packet_count,
            "[{}] Not all packets delivered! \
                 expected={}, received={}, in_flight_before={}, in_flight_after={}, \
                 latency={}ms, jitter={}ms, advance={}ms",
            case.name,
            case.packet_count,
            received.len(),
            in_flight_initial,
            socket.packets_in_flight(),
            case.latency_ms,
            case.jitter_ms,
            max_delivery_ms
        );
    }
}

/// Test that multiple packets with same latency maintain FIFO order (no jitter)
#[test]
fn test_latency_fifo_ordering_without_jitter() {
    let mut inner = TestSocket::default();
    let addr = test_addr();

    // Create distinct messages to track order
    let messages: Vec<Message> = (0..5)
        .map(|i| {
            use crate::network::messages::{MessageBody, MessageHeader};
            Message {
                header: MessageHeader::new(i),
                body: MessageBody::KeepAlive,
            }
        })
        .collect();

    for msg in &messages {
        inner.to_receive.push((addr, msg.clone()));
    }

    // No jitter - packets should maintain FIFO order
    let clock = TestClock::new();
    let config = ChaosConfig::builder()
        .latency_ms(100)
        .jitter_ms(0)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config).with_clock(clock.as_clock_fn());

    // First receive; return value discarded, verifying FIFO order after advance
    let _ = socket.receive_all_messages();

    // Advance clock past delivery time
    clock.advance(Duration::from_millis(300));
    let received = socket.receive_all_messages();

    assert_eq!(received.len(), 5, "All packets should be delivered");

    // Verify FIFO order
    for (i, (_addr, msg)) in received.iter().enumerate() {
        let expected_magic = u32::try_from(i).unwrap();
        assert_eq!(
            msg.header.conn_id, expected_magic,
            "Packet {} has wrong conn_id: expected {}, got {}",
            i, expected_magic, msg.header.conn_id
        );
    }
}

#[test]
fn zero_reorder_rate_delivers_ready_packet_before_blocked_packet() {
    use crate::network::messages::{MessageBody, MessageHeader};

    let mut socket = ChaosSocket::new(TestSocket::default(), ChaosConfig::passthrough());
    let queued_at = socket.now();
    socket.in_flight.push_back(InFlightPacket {
        addr: test_addr(),
        msg: Message {
            header: MessageHeader::new(1),
            body: MessageBody::KeepAlive,
        },
        queued_at,
        delay: Duration::from_secs(1),
    });
    socket.in_flight.push_back(InFlightPacket {
        addr: test_addr(),
        msg: Message {
            header: MessageHeader::new(2),
            body: MessageBody::KeepAlive,
        },
        queued_at,
        delay: Duration::ZERO,
    });

    let received = socket.receive_all_messages();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].1.header.conn_id, 2);
    assert_eq!(socket.packets_in_flight(), 1);
}

/// Test edge case: zero latency should deliver immediately
#[test]
fn test_latency_zero_immediate_delivery() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    for _ in 0..10 {
        inner.to_receive.push((addr, msg.clone()));
    }

    let config = ChaosConfig::builder()
        .latency_ms(0)
        .jitter_ms(0)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config);

    // All packets should be delivered on first receive (or very shortly after)
    let received = socket.receive_all_messages();
    assert_eq!(
        received.len(),
        10,
        "Zero latency should deliver all packets immediately"
    );
    assert_eq!(
        socket.packets_in_flight(),
        0,
        "No packets should remain in flight with zero latency"
    );
}

/// Test edge case: very high latency values work correctly
#[test]
fn test_latency_high_values_accepted() {
    // Just verify these don't panic or overflow
    let config = ChaosConfig::builder()
            .latency_ms(10_000) // 10 seconds
            .jitter_ms(5_000) // 5 seconds
            .build();

    assert_eq!(config.latency, Duration::from_secs(10));
    assert_eq!(config.jitter, Duration::from_secs(5));

    let mut inner = TestSocket::default();
    inner.to_receive.push((test_addr(), test_message()));

    let mut socket = ChaosSocket::new(inner, config);
    // Queues packet in flight; return value discarded, testing in_flight tracking
    let _ = socket.receive_all_messages();

    // Packet should be in flight, not delivered
    assert_eq!(socket.packets_in_flight(), 1);
}

#[test]
fn maximum_latency_and_jitter_remain_in_flight_without_deadline_overflow() {
    let mut inner = TestSocket::default();
    inner.to_receive.push((test_addr(), test_message()));
    let config = ChaosConfig::builder()
        .latency(Duration::MAX)
        .jitter(Duration::MAX)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config);

    assert!(
        socket.receive_all_messages().is_empty(),
        "socket.receive_all_messages() is expected to be empty"
    );
    assert_eq!(socket.packets_in_flight(), 1);
}

/// Test that in_flight tracking is accurate across multiple receive cycles
#[test]
fn test_in_flight_accuracy_multiple_cycles() {
    let inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    const LATENCY_MS: u64 = 150;
    const WAIT_MS: u64 = 250;

    let clock = TestClock::new();
    let config = ChaosConfig::builder()
        .latency_ms(LATENCY_MS)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config).with_clock(clock.as_clock_fn());

    // Cycle 1: Add 3 packets
    socket.inner_mut().to_receive.push((addr, msg.clone()));
    socket.inner_mut().to_receive.push((addr, msg.clone()));
    socket.inner_mut().to_receive.push((addr, msg.clone()));

    // Queues packets in flight; return value discarded, testing in_flight count
    let _ = socket.receive_all_messages();
    assert_eq!(
        socket.packets_in_flight(),
        3,
        "Cycle 1: 3 packets in flight"
    );

    // Advance clock and verify delivery
    clock.advance(Duration::from_millis(WAIT_MS));
    let received1 = socket.receive_all_messages();
    assert_eq!(received1.len(), 3, "Cycle 1: 3 packets delivered");
    assert_eq!(
        socket.packets_in_flight(),
        0,
        "Cycle 1: 0 in flight after delivery"
    );

    // Cycle 2: Add 2 more packets
    socket.inner_mut().to_receive.push((addr, msg.clone()));
    socket.inner_mut().to_receive.push((addr, msg));

    // Queues packets in flight; return value discarded, testing in_flight count
    let _ = socket.receive_all_messages();
    assert_eq!(
        socket.packets_in_flight(),
        2,
        "Cycle 2: 2 packets in flight"
    );

    // Advance clock and verify delivery
    clock.advance(Duration::from_millis(WAIT_MS));
    let received2 = socket.receive_all_messages();
    assert_eq!(received2.len(), 2, "Cycle 2: 2 packets delivered");
    assert_eq!(
        socket.packets_in_flight(),
        0,
        "Cycle 2: 0 in flight after delivery"
    );
}

// ========================================================================
// Reorder Buffer Edge Case Tests
// ========================================================================

/// Test that packets in reorder buffer are released when no new packets arrive.
/// This tests the fix for the flaky test_out_of_order_delivery failure.
#[test]
fn test_reorder_buffer_releases_on_empty_batch() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    // Queue fewer messages than buffer size
    for _ in 0..3 {
        inner.to_receive.push((addr, msg.clone()));
    }

    // Buffer size 5, so 3 packets won't trigger threshold
    let config = ChaosConfig::builder()
        .reorder_buffer_size(5)
        .reorder_rate(0.5)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config);

    // First receive: packets go into reorder buffer (but not released yet
    // because buffer < threshold)
    let received1 = socket.receive_all_messages();

    // Second receive with empty batch: buffered packets should be released
    let received2 = socket.receive_all_messages();

    // Total received should be 3 (all packets eventually released)
    let total = received1.len() + received2.len();
    assert_eq!(
        total,
        3,
        "All 3 packets should be released. First batch: {}, Second batch: {}",
        received1.len(),
        received2.len()
    );
}

/// Test that reorder buffer releases packets when threshold is reached.
#[test]
fn test_reorder_buffer_releases_at_threshold() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    // Queue exactly buffer size messages
    for _ in 0..5 {
        inner.to_receive.push((addr, msg.clone()));
    }

    let config = ChaosConfig::builder()
        .reorder_buffer_size(5)
        .reorder_rate(0.5)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config);

    // All packets should be released in first receive (buffer reaches threshold)
    let received = socket.receive_all_messages();
    assert_eq!(
        received.len(),
        5,
        "All 5 packets should be released when buffer reaches threshold"
    );

    // Verify some reordering occurred (with seed 42 and 50% rate)
    assert!(
        socket.stats().packets_reordered > 0,
        "Expected some packets to be reordered with 50% rate"
    );
}

/// Test that reorder buffer doesn't hold packets indefinitely across many receive calls.
#[test]
fn test_reorder_buffer_no_indefinite_holding() {
    let inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    // Buffer size larger than what we'll ever send at once
    let config = ChaosConfig::builder()
        .reorder_buffer_size(10)
        .reorder_rate(0.5)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config);

    let mut total_received = 0;

    // Simulate multiple rounds of sending small batches
    for round in 0..5 {
        // Add 1-2 packets per round (less than buffer size)
        let packet_count = (round % 2) + 1;
        for _ in 0..packet_count {
            socket.inner_mut().to_receive.push((addr, msg.clone()));
        }

        // Receive (first call gets packets into buffer, second releases them)
        let received1 = socket.receive_all_messages();
        let received2 = socket.receive_all_messages();
        total_received += received1.len() + received2.len();
    }

    // Expected: 1 + 2 + 1 + 2 + 1 = 7 packets total
    assert_eq!(
        total_received, 7,
        "All packets should be received across multiple rounds"
    );
}

/// Test reorder buffer with single packet (edge case).
#[test]
fn test_reorder_buffer_single_packet() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    // Queue single message
    inner.to_receive.push((addr, msg));

    let config = ChaosConfig::builder()
            .reorder_buffer_size(5)
            .reorder_rate(1.0) // 100% reorder rate, but can't reorder 1 packet
            .seed(42)
            .build();
    let mut socket = ChaosSocket::new(inner, config);

    // First receive puts packet in buffer
    let received1 = socket.receive_all_messages();
    // Second receive releases it (empty batch triggers flush)
    let received2 = socket.receive_all_messages();

    assert_eq!(
        received1.len() + received2.len(),
        1,
        "Single packet should be released"
    );
    // Can't reorder a single packet
    assert_eq!(
        socket.stats().packets_reordered,
        0,
        "Cannot reorder single packet"
    );
}

/// Test that reorder buffer is disabled when buffer size is 0.
#[test]
fn test_reorder_buffer_disabled_when_size_zero() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    for _ in 0..5 {
        inner.to_receive.push((addr, msg.clone()));
    }

    let config = ChaosConfig::builder()
            .reorder_buffer_size(0) // Disabled
            .reorder_rate(1.0)
            .seed(42)
            .build();
    let mut socket = ChaosSocket::new(inner, config);

    // All packets should be delivered immediately (no buffering)
    let received = socket.receive_all_messages();
    assert_eq!(received.len(), 5, "All packets delivered immediately");
    assert_eq!(
        socket.stats().packets_reordered,
        0,
        "No reordering when disabled"
    );
}

/// Test that reorder buffer is disabled when reorder rate is 0.
#[test]
fn test_reorder_buffer_disabled_when_rate_zero() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    for _ in 0..5 {
        inner.to_receive.push((addr, msg.clone()));
    }

    let config = ChaosConfig::builder()
            .reorder_buffer_size(5)
            .reorder_rate(0.0) // Disabled
            .seed(42)
            .build();
    let mut socket = ChaosSocket::new(inner, config);

    // All packets should be delivered immediately (no buffering)
    let received = socket.receive_all_messages();
    assert_eq!(received.len(), 5, "All packets delivered immediately");
    assert_eq!(
        socket.stats().packets_reordered,
        0,
        "No reordering when disabled"
    );
}

/// Test reorder buffer with burst of packets exceeding buffer size.
#[test]
fn test_reorder_buffer_burst_exceeds_size() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    // Queue 15 packets (3x buffer size)
    for _ in 0..15 {
        inner.to_receive.push((addr, msg.clone()));
    }

    let config = ChaosConfig::builder()
        .reorder_buffer_size(5)
        .reorder_rate(0.5)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config);

    // All packets should be delivered (buffer flushes when it hits threshold)
    let received = socket.receive_all_messages();
    assert_eq!(received.len(), 15, "All 15 packets should be delivered");
    assert!(
        socket.stats().packets_reordered > 0,
        "Expected some reordering with 50% rate on 15 packets"
    );
}

/// Test that reorder statistics are accurate.
#[test]
fn test_reorder_stats_accuracy() {
    let mut inner = TestSocket::default();
    let addr = test_addr();
    let msg = test_message();

    // Queue exactly buffer size
    for _ in 0..10 {
        inner.to_receive.push((addr, msg.clone()));
    }

    // 100% reorder rate should swap every packet
    let config = ChaosConfig::builder()
        .reorder_buffer_size(10)
        .reorder_rate(1.0)
        .seed(42)
        .build();
    let mut socket = ChaosSocket::new(inner, config);

    // Triggers reordering; return value discarded, testing stats accuracy
    let _ = socket.receive_all_messages();

    // With 100% reorder rate and 10 packets, expect most swaps to succeed
    // (Some swaps might be no-ops if i == j)
    assert!(
        socket.stats().packets_reordered >= 5,
        "Expected at least 5 reorders with 100% rate on 10 packets, got {}",
        socket.stats().packets_reordered
    );
}

/// Tests for Display implementations
mod display_tests {
    use super::*;

    /// Test ChaosStats Display with default (all zeros).
    #[test]
    fn test_chaos_stats_display_default() {
        let stats = ChaosStats::default();
        let display = stats.to_string();

        assert_eq!(
                display,
                "ChaosStats { sent: 0, dropped_send: 0, dup: 0, recv: 0, dropped_recv: 0, reordered: 0, bursts: 0, dropped_burst: 0 }"
            );
    }

    /// Test ChaosStats Display with populated values.
    #[test]
    fn test_chaos_stats_display_populated() {
        let stats = ChaosStats {
            packets_sent: 100,
            packets_dropped_send: 5,
            packets_duplicated: 3,
            packets_received: 95,
            packets_dropped_receive: 2,
            packets_reordered: 10,
            burst_loss_events: 1,
            packets_dropped_burst: 4,
        };
        let display = stats.to_string();

        assert_eq!(
                display,
                "ChaosStats { sent: 100, dropped_send: 5, dup: 3, recv: 95, dropped_recv: 2, reordered: 10, bursts: 1, dropped_burst: 4 }"
            );
    }

    /// Test ChaosStats Display format verification (all fields present).
    #[test]
    fn test_chaos_stats_display_format() {
        let stats = ChaosStats {
            packets_sent: 42,
            packets_dropped_send: 1,
            packets_duplicated: 2,
            packets_received: 38,
            packets_dropped_receive: 3,
            packets_reordered: 4,
            burst_loss_events: 5,
            packets_dropped_burst: 6,
        };
        let display = stats.to_string();

        // Verify all field abbreviations are present
        assert!(display.starts_with("ChaosStats {"));
        assert!(display.ends_with('}'));
        assert!(display.contains("sent: 42"));
        assert!(display.contains("dropped_send: 1"));
        assert!(display.contains("dup: 2"));
        assert!(display.contains("recv: 38"));
        assert!(display.contains("dropped_recv: 3"));
        assert!(display.contains("reordered: 4"));
        assert!(display.contains("bursts: 5"));
        assert!(display.contains("dropped_burst: 6"));
    }
}
