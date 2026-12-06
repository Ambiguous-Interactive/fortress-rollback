//! A configurable socket wrapper for network fault injection testing.
//!
//! [`ChaosSocket`] wraps any [`NonBlockingSocket`] implementation to simulate
//! adverse network conditions including latency, jitter, packet loss,
//! reordering, and duplication. This is essential for testing rollback
//! networking behavior under realistic network conditions.
//!
//! # Example
//!
//! ```rust,no_run
//! use fortress_rollback::{ChaosSocket, ChaosConfig, NonBlockingSocket};
//! use std::net::SocketAddr;
//! use std::time::Duration;
//!
//! // Configure network chaos
//! let config = ChaosConfig::builder()
//!     .latency(Duration::from_millis(50))
//!     .jitter(Duration::from_millis(20))
//!     .packet_loss_rate(0.05)  // 5% packet loss
//!     .seed(42)  // Pins the RNG stream; pair with with_clock for a reproducible run
//!     .build();
//!
//! // Wrap an existing socket
//! // let chaos_socket = ChaosSocket::new(inner_socket, config);
//! ```
//!
//! # Features
//!
//! - **Latency**: Constant delay added to all packets
//! - **Jitter**: Random variation in latency (uniform distribution)
//! - **Packet Loss**: Configurable drop rate for outgoing/incoming packets
//! - **Duplication**: Randomly duplicate packets
//! - **Reordering**: Shuffle packet delivery order
//! - **Asymmetric Conditions**: Different settings for send vs receive
//! - **Deterministic**: The seed pins the RNG stream; pair it with
//!   [`ChaosSocket::with_clock`] for a reproducible run

use std::collections::VecDeque;
use std::fmt;
use std::hash::Hash;
use std::sync::Arc;
use std::time::Duration;

use web_time::Instant;

use crate::network::messages::Message;
use crate::network::MAX_RECEIVE_MESSAGES_PER_POLL;
use crate::report_violation;
use crate::rng::{Pcg32, Rng, SeedableRng};
use crate::telemetry::{ViolationKind, ViolationSeverity};
use crate::NonBlockingSocket;

/// Configuration for network chaos simulation.
///
/// Use [`ChaosConfig::builder()`] for a fluent configuration API.
/// All durations default to zero and all rates default to 0.0 (no effect).
#[derive(Debug, Clone, PartialEq)]
#[must_use = "ChaosConfig has no effect unless passed to ChaosSocket::new()"]
pub struct ChaosConfig {
    /// Base latency added to all packets (default: 0ms)
    pub latency: Duration,

    /// Maximum random jitter added/subtracted from latency (default: 0ms)
    /// Actual jitter is uniformly distributed in [-jitter, +jitter]
    pub jitter: Duration,

    /// Probability of dropping a packet on send (0.0 - 1.0, default: 0.0)
    pub send_loss_rate: f64,

    /// Probability of dropping a packet on receive (0.0 - 1.0, default: 0.0)
    pub receive_loss_rate: f64,

    /// Probability of duplicating a packet (0.0 - 1.0, default: 0.0)
    pub duplication_rate: f64,

    /// Number of packets to buffer before potentially reordering (default: 0)
    /// When > 0, packets are buffered and may be delivered out of order
    pub reorder_buffer_size: usize,

    /// Probability of reordering packets within the buffer (0.0 - 1.0, default: 0.0)
    pub reorder_rate: f64,

    /// Probability of starting a burst loss event (0.0 - 1.0, default: 0.0)
    /// When triggered, drops `burst_loss_length` consecutive packets
    pub burst_loss_probability: f64,

    /// Number of consecutive packets to drop during a burst loss event (default: 0)
    pub burst_loss_length: usize,

    /// Seed for the fault RNG (default: random).
    ///
    /// The seed pins the RNG stream. Which draw applies to which packet still
    /// depends on call and clock-driven batching: with reordering enabled, the
    /// reorder draws happen only when the buffer releases, and the release
    /// batch depends on delivery timing. A reproducible run therefore needs
    /// the same seed **and** the same clock advances via
    /// [`ChaosSocket::with_clock`]. The seed is read when the socket is
    /// constructed.
    pub seed: Option<u64>,
}

impl Default for ChaosConfig {
    fn default() -> Self {
        Self {
            latency: Duration::ZERO,
            jitter: Duration::ZERO,
            send_loss_rate: 0.0,
            receive_loss_rate: 0.0,
            duplication_rate: 0.0,
            reorder_buffer_size: 0,
            reorder_rate: 0.0,
            burst_loss_probability: 0.0,
            burst_loss_length: 0,
            seed: None,
        }
    }
}

impl std::fmt::Display for ChaosConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Destructure to ensure all fields are included when new fields are added.
        let Self {
            latency,
            jitter,
            send_loss_rate,
            receive_loss_rate,
            duplication_rate,
            reorder_buffer_size,
            reorder_rate,
            burst_loss_probability,
            burst_loss_length,
            seed,
        } = self;

        write!(
            f,
            "ChaosConfig {{ latency: {:?}, jitter: {:?}, send_loss: {:.1}%, recv_loss: {:.1}%, dup: {:.1}%, reorder_buf: {}, reorder: {:.1}%, burst_prob: {:.1}%, burst_len: {}, seed: {} }}",
            latency,
            jitter,
            send_loss_rate * 100.0,
            receive_loss_rate * 100.0,
            duplication_rate * 100.0,
            reorder_buffer_size,
            reorder_rate * 100.0,
            burst_loss_probability * 100.0,
            burst_loss_length,
            seed.map_or_else(|| "None".to_string(), |s| s.to_string()),
        )
    }
}

impl ChaosConfig {
    /// Creates a new builder for fluent configuration.
    pub fn builder() -> ChaosConfigBuilder {
        ChaosConfigBuilder::new()
    }

    /// Creates a config with no chaos (passthrough mode).
    pub fn passthrough() -> Self {
        Self::default()
    }

    /// Creates a config simulating high latency conditions.
    pub fn high_latency(latency_ms: u64) -> Self {
        // All fields explicitly listed to force consideration when new fields are added
        Self {
            latency: Duration::from_millis(latency_ms),
            jitter: Duration::ZERO,
            send_loss_rate: 0.0,
            receive_loss_rate: 0.0,
            duplication_rate: 0.0,
            reorder_buffer_size: 0,
            reorder_rate: 0.0,
            burst_loss_probability: 0.0,
            burst_loss_length: 0,
            seed: None,
        }
    }

    /// Creates a config simulating packet loss.
    pub fn lossy(loss_rate: f64) -> Self {
        // All fields explicitly listed to force consideration when new fields are added
        Self {
            latency: Duration::ZERO,
            jitter: Duration::ZERO,
            send_loss_rate: loss_rate,
            receive_loss_rate: loss_rate,
            duplication_rate: 0.0,
            reorder_buffer_size: 0,
            reorder_rate: 0.0,
            burst_loss_probability: 0.0,
            burst_loss_length: 0,
            seed: None,
        }
    }

    /// Creates a config simulating typical poor network conditions.
    pub fn poor_network() -> Self {
        // All fields explicitly listed to force consideration when new fields are added
        Self {
            latency: Duration::from_millis(100),
            jitter: Duration::from_millis(50),
            send_loss_rate: 0.05,
            receive_loss_rate: 0.05,
            duplication_rate: 0.0,
            reorder_buffer_size: 0,
            reorder_rate: 0.0,
            burst_loss_probability: 0.0,
            burst_loss_length: 0,
            seed: None,
        }
    }

    /// Creates a config simulating very bad network conditions.
    pub fn terrible_network() -> Self {
        // All fields explicitly listed to force consideration when new fields are added
        Self {
            latency: Duration::from_millis(250),
            jitter: Duration::from_millis(100),
            send_loss_rate: 0.15,
            receive_loss_rate: 0.15,
            duplication_rate: 0.02,
            reorder_buffer_size: 5,
            reorder_rate: 0.1,
            burst_loss_probability: 0.0,
            burst_loss_length: 0,
            seed: None,
        }
    }

    /// Creates a config simulating mobile/cellular network conditions.
    ///
    /// Mobile networks have high jitter, intermittent packet loss,
    /// and occasional burst losses during handoffs between towers
    /// or WiFi/cellular switches.
    ///
    /// Characteristics modeled:
    /// - 60ms base latency (typical 4G/LTE)
    /// - 40ms jitter (high variability)
    /// - 12% packet loss (higher than wired)
    /// - Occasional burst loss simulating handoffs
    pub fn mobile_network() -> Self {
        // All fields explicitly listed to force consideration when new fields are added
        Self {
            latency: Duration::from_millis(60),
            jitter: Duration::from_millis(40),
            send_loss_rate: 0.12,
            receive_loss_rate: 0.12,
            duplication_rate: 0.01,
            reorder_buffer_size: 3,
            reorder_rate: 0.05,
            // Simulate handoff events - occasional burst loss
            burst_loss_probability: 0.02,
            burst_loss_length: 4,
            seed: None,
        }
    }

    /// Creates a config simulating WiFi with interference.
    ///
    /// Congested WiFi networks (2.4GHz especially) experience
    /// bursty packet loss patterns from interference with
    /// microwaves, Bluetooth, neighboring networks, etc.
    ///
    /// Characteristics modeled:
    /// - Low base latency (WiFi is fast when working)
    /// - Moderate jitter from contention
    /// - Burst loss pattern from interference
    pub fn wifi_interference() -> Self {
        // All fields explicitly listed to force consideration when new fields are added
        Self {
            latency: Duration::from_millis(15),
            jitter: Duration::from_millis(25),
            send_loss_rate: 0.03,
            receive_loss_rate: 0.03,
            duplication_rate: 0.0,
            reorder_buffer_size: 2,
            reorder_rate: 0.02,
            // Bursty loss from interference
            burst_loss_probability: 0.05,
            burst_loss_length: 3,
            seed: None,
        }
    }

    /// Creates a config simulating intercontinental connections.
    ///
    /// Cross-ocean connections have high but stable latency,
    /// with occasional routing changes causing jitter spikes.
    ///
    /// Characteristics modeled:
    /// - 120ms base latency (transatlantic/transpacific)
    /// - Low jitter (stable undersea cables)
    /// - Minimal packet loss (well-provisioned backbone)
    pub fn intercontinental() -> Self {
        // All fields explicitly listed to force consideration when new fields are added
        Self {
            latency: Duration::from_millis(120),
            jitter: Duration::from_millis(15),
            send_loss_rate: 0.02,
            receive_loss_rate: 0.02,
            duplication_rate: 0.0,
            reorder_buffer_size: 0,
            reorder_rate: 0.0,
            burst_loss_probability: 0.0,
            burst_loss_length: 0,
            seed: None,
        }
    }
}

/// Builder for [`ChaosConfig`].
#[derive(Debug, Clone, Default)]
#[must_use = "ChaosConfigBuilder must be consumed by calling .build()"]
pub struct ChaosConfigBuilder {
    config: ChaosConfig,
}

impl ChaosConfigBuilder {
    /// Creates a new builder with default values.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the base latency for all packets.
    pub fn latency(mut self, latency: Duration) -> Self {
        self.config.latency = latency;
        self
    }

    /// Sets the latency in milliseconds (convenience method).
    pub fn latency_ms(mut self, ms: u64) -> Self {
        self.config.latency = Duration::from_millis(ms);
        self
    }

    /// Sets the maximum jitter (random variation in latency).
    pub fn jitter(mut self, jitter: Duration) -> Self {
        self.config.jitter = jitter;
        self
    }

    /// Sets the jitter in milliseconds (convenience method).
    pub fn jitter_ms(mut self, ms: u64) -> Self {
        self.config.jitter = Duration::from_millis(ms);
        self
    }

    /// Sets packet loss rate for both send and receive.
    pub fn packet_loss_rate(mut self, rate: f64) -> Self {
        self.config.send_loss_rate = rate.clamp(0.0, 1.0);
        self.config.receive_loss_rate = rate.clamp(0.0, 1.0);
        self
    }

    /// Sets packet loss rate for sending only.
    pub fn send_loss_rate(mut self, rate: f64) -> Self {
        self.config.send_loss_rate = rate.clamp(0.0, 1.0);
        self
    }

    /// Sets packet loss rate for receiving only.
    pub fn receive_loss_rate(mut self, rate: f64) -> Self {
        self.config.receive_loss_rate = rate.clamp(0.0, 1.0);
        self
    }

    /// Sets the packet duplication rate.
    pub fn duplication_rate(mut self, rate: f64) -> Self {
        self.config.duplication_rate = rate.clamp(0.0, 1.0);
        self
    }

    /// Sets the reorder buffer size.
    pub fn reorder_buffer_size(mut self, size: usize) -> Self {
        self.config.reorder_buffer_size = size;
        self
    }

    /// Sets the reorder rate (probability of swapping within buffer).
    pub fn reorder_rate(mut self, rate: f64) -> Self {
        self.config.reorder_rate = rate.clamp(0.0, 1.0);
        self
    }

    /// Sets burst loss parameters.
    ///
    /// When a burst is triggered (with `probability`), `length` consecutive
    /// packets will be dropped.
    pub fn burst_loss(mut self, probability: f64, length: usize) -> Self {
        self.config.burst_loss_probability = probability.clamp(0.0, 1.0);
        self.config.burst_loss_length = length;
        self
    }

    /// Sets the seed for the fault RNG.
    ///
    /// The seed pins the RNG stream, not a complete run. A reproducible run
    /// needs the same seed **and** the same clock advances: install a custom
    /// clock on the built socket with [`ChaosSocket::with_clock`] so delivery
    /// timing and reorder batching are also reproducible; otherwise the same
    /// seed can produce a different order and different fault rolls under
    /// load. The seed is read by [`ChaosSocket::new`].
    pub fn seed(mut self, seed: u64) -> Self {
        self.config.seed = Some(seed);
        self
    }

    /// Builds the configuration.
    pub fn build(self) -> ChaosConfig {
        self.config
    }
}

/// A packet in flight with its scheduled delivery time.
#[derive(Debug, Clone)]
struct InFlightPacket<A> {
    addr: A,
    msg: Message,
    queued_at: Instant,
    delay: Duration,
}

/// A socket wrapper that injects configurable network chaos.
///
/// Wraps any [`NonBlockingSocket`] implementation to simulate adverse
/// network conditions for testing purposes.
///
/// # Determinism
///
/// [`ChaosConfig::seed`] pins the RNG stream. Reproducing a run needs the same
/// seed, the same call sequence, and the same clock advances: delivery
/// deadlines read the socket clock, and with reordering enabled the number of
/// draws consumed by the reorder buffer depends on which packets are ready in
/// each poll. Without [`with_clock`](ChaosSocket::with_clock) the wall clock
/// drives that batching, so the same seed can produce a different delivered
/// order and different fault rolls under load. The seed is read by
/// [`new`](ChaosSocket::new); [`set_config`](ChaosSocket::set_config) does not
/// reseed.
///
/// # Type Parameters
///
/// - `A`: The address type (must match the inner socket)
/// - `S`: The inner socket type implementing [`NonBlockingSocket<A>`]
///
/// # Thread Safety
///
/// When the `sync-send` feature is enabled, `ChaosSocket` implements
/// `Send + Sync` if the inner socket does.
pub struct ChaosSocket<A, S>
where
    A: Clone + PartialEq + Eq + Hash + Send + Sync,
    S: NonBlockingSocket<A>,
{
    inner: S,
    config: ChaosConfig,
    rng: Pcg32,

    /// Packets waiting to be delivered (simulating latency)
    in_flight: VecDeque<InFlightPacket<A>>,

    /// Buffer for potential reordering on receive
    reorder_buffer: Vec<(A, Message)>,

    /// Remaining packets to drop in current burst loss event
    burst_loss_remaining: usize,

    /// Statistics tracking
    stats: ChaosStats,

    /// Optional custom clock function for deterministic time control.
    ///
    /// When set, `now()` returns the result of calling this function instead
    /// of `Instant::now()`. This enables deterministic testing of latency
    /// and packet delivery timing.
    clock_fn: Option<Arc<dyn Fn() -> Instant + Send + Sync>>,
}

/// Statistics about chaos socket behavior.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChaosStats {
    /// Total packets sent through the socket
    pub packets_sent: u64,
    /// Packets dropped on send
    pub packets_dropped_send: u64,
    /// Packets duplicated on send
    pub packets_duplicated: u64,
    /// Total packets received
    pub packets_received: u64,
    /// Packets dropped on receive
    pub packets_dropped_receive: u64,
    /// Packets reordered
    pub packets_reordered: u64,
    /// Number of burst loss events triggered
    pub burst_loss_events: u64,
    /// Packets dropped due to burst loss
    pub packets_dropped_burst: u64,
}

impl std::fmt::Display for ChaosStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Destructure to ensure all fields are included when new fields are added.
        let Self {
            packets_sent,
            packets_dropped_send,
            packets_duplicated,
            packets_received,
            packets_dropped_receive,
            packets_reordered,
            burst_loss_events,
            packets_dropped_burst,
        } = self;
        write!(
            f,
            "ChaosStats {{ sent: {}, dropped_send: {}, dup: {}, recv: {}, dropped_recv: {}, reordered: {}, bursts: {}, dropped_burst: {} }}",
            packets_sent,
            packets_dropped_send,
            packets_duplicated,
            packets_received,
            packets_dropped_receive,
            packets_reordered,
            burst_loss_events,
            packets_dropped_burst
        )
    }
}

impl<A, S> ChaosSocket<A, S>
where
    A: Clone + PartialEq + Eq + Hash + Send + Sync,
    S: NonBlockingSocket<A>,
{
    /// Creates a new chaos socket wrapping the given inner socket.
    pub fn new(inner: S, config: ChaosConfig) -> Self {
        let rng = match config.seed {
            Some(seed) => Pcg32::seed_from_u64(seed),
            None => Pcg32::from_entropy(),
        };

        Self {
            inner,
            config,
            rng,
            in_flight: VecDeque::new(),
            reorder_buffer: Vec::new(),
            burst_loss_remaining: 0,
            stats: ChaosStats::default(),
            clock_fn: None,
        }
    }

    /// Returns a reference to the inner socket.
    pub fn inner(&self) -> &S {
        &self.inner
    }

    /// Returns a mutable reference to the inner socket.
    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    /// Consumes the chaos socket and returns the inner socket.
    pub fn into_inner(self) -> S {
        self.inner
    }

    /// Returns the current chaos configuration.
    pub fn config(&self) -> &ChaosConfig {
        &self.config
    }

    /// Updates the chaos configuration.
    ///
    /// The RNG seed is read by [`ChaosSocket::new`]; this method replaces the
    /// configuration but does not reseed the existing stream. Construct a new
    /// socket to apply a different seed.
    pub fn set_config(&mut self, config: ChaosConfig) {
        self.config = config;
    }

    /// Returns statistics about chaos behavior.
    pub fn stats(&self) -> &ChaosStats {
        &self.stats
    }

    /// Resets statistics counters.
    pub fn reset_stats(&mut self) {
        self.stats = ChaosStats::default();
    }

    /// Returns the number of packets currently in flight (delayed).
    pub fn packets_in_flight(&self) -> usize {
        self.in_flight.len()
    }

    /// Returns the inner adapter's metrics plus this wrapper's queue gauges.
    fn socket_metrics_impl(&self) -> crate::SocketMetrics {
        let mut metrics = self.inner.socket_metrics();
        metrics.queue_depth = u64::try_from(self.in_flight.len()).unwrap_or(u64::MAX);
        metrics.oldest_queued_ms = self.in_flight.front().map_or(0, |packet| {
            let age = self.now().saturating_duration_since(packet.queued_at);
            u64::try_from(age.as_millis()).unwrap_or(u64::MAX)
        });
        metrics
    }

    /// Sets a custom clock function for deterministic time control.
    ///
    /// When set, the chaos socket uses this function instead of
    /// [`Instant::now()`] for all timing decisions (latency calculation,
    /// packet delivery). This enables deterministic testing of network
    /// chaos behavior.
    ///
    /// # Example
    ///
    /// ```rust
    /// use std::sync::Arc;
    /// use std::sync::atomic::{AtomicU64, Ordering};
    /// use std::time::Duration;
    /// use fortress_rollback::{ChaosSocket, ChaosConfig, NonBlockingSocket};
    /// use fortress_rollback::Message;
    /// use std::net::SocketAddr;
    /// use web_time::Instant;
    ///
    /// # struct TestSocket;
    /// # impl NonBlockingSocket<SocketAddr> for TestSocket {
    /// #     fn send_to(&mut self, _msg: &Message, _addr: &SocketAddr) {}
    /// #     fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> { vec![] }
    /// # }
    /// let base = Instant::now();
    /// let offset = Arc::new(AtomicU64::new(0));
    /// let offset_clone = Arc::clone(&offset);
    /// let socket = ChaosSocket::new(TestSocket, ChaosConfig::passthrough())
    ///     .with_clock(Arc::new(move || {
    ///         base + Duration::from_millis(offset_clone.load(Ordering::Relaxed))
    ///     }));
    /// ```
    #[must_use]
    pub fn with_clock(mut self, clock_fn: Arc<dyn Fn() -> Instant + Send + Sync>) -> Self {
        self.clock_fn = Some(clock_fn);
        self
    }

    /// Returns the current time, using the custom clock if configured, or
    /// [`Instant::now()`] otherwise.
    fn now(&self) -> Instant {
        match &self.clock_fn {
            Some(clock_fn) => clock_fn(),
            None => Instant::now(),
        }
    }

    /// Calculates a packet's latency without constructing an absolute deadline.
    fn calculate_delivery_delay(&mut self) -> Duration {
        let base_latency = self.config.latency;
        if self.config.jitter == Duration::ZERO {
            return base_latency;
        }

        let jitter_range = i64::try_from(self.config.jitter.as_nanos()).unwrap_or(i64::MAX);
        let jitter_offset = self
            .rng
            .gen_range_i64_inclusive(-jitter_range..=jitter_range);
        let jitter = if jitter_offset >= 0 {
            Duration::from_nanos(jitter_offset as u64)
        } else {
            // Negative jitter reduces latency but not below zero
            let reduction = Duration::from_nanos((-jitter_offset) as u64);
            // saturating_sub ensures we never get a negative duration
            return base_latency.saturating_sub(reduction);
        };

        base_latency.saturating_add(jitter)
    }

    /// Determines if a packet should be dropped based on the given rate.
    fn should_drop(&mut self, rate: f64) -> bool {
        if rate <= 0.0 {
            false
        } else if rate >= 1.0 {
            true
        } else {
            self.rng.gen::<f64>() < rate
        }
    }

    /// Determines if a packet should be duplicated.
    fn should_duplicate(&mut self) -> bool {
        self.should_drop(self.config.duplication_rate)
    }

    /// Determines if a packet should be dropped due to burst loss.
    /// Returns true if the packet should be dropped.
    fn should_drop_burst(&mut self) -> bool {
        // If we're in a burst, continue dropping
        if self.burst_loss_remaining > 0 {
            self.burst_loss_remaining -= 1;
            self.stats.packets_dropped_burst = self.stats.packets_dropped_burst.saturating_add(1);
            return true;
        }

        // Check if we should start a new burst
        if self.config.burst_loss_length > 0 && self.should_drop(self.config.burst_loss_probability)
        {
            self.stats.burst_loss_events = self.stats.burst_loss_events.saturating_add(1);
            // Drop this packet and set up remaining burst
            self.burst_loss_remaining = self.config.burst_loss_length.saturating_sub(1);
            self.stats.packets_dropped_burst = self.stats.packets_dropped_burst.saturating_add(1);
            return true;
        }

        false
    }

    /// Delivers packets that have reached their delivery time.
    fn deliver_ready_packets(&mut self) -> Vec<(A, Message)> {
        let now = self.now();
        let mut ready = Vec::new();
        if ready.try_reserve_exact(4).is_err() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Failed to reserve ChaosSocket ready packet batch"
            );
            return ready;
        }

        while let Some(packet) = self.in_flight.front() {
            if now.saturating_duration_since(packet.queued_at) >= packet.delay {
                if ready.len() >= MAX_RECEIVE_MESSAGES_PER_POLL {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::NetworkProtocol,
                        "ChaosSocket ready batch reached per-poll cap of {} packet(s)",
                        MAX_RECEIVE_MESSAGES_PER_POLL
                    );
                    break;
                }
                // reserve-in-loop: guarded by MAX_RECEIVE_MESSAGES_PER_POLL ready-packet cap.
                if ready.try_reserve(1).is_err() {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::NetworkProtocol,
                        "Failed to reserve ChaosSocket ready packet slot"
                    );
                    break;
                }
                // Safe: front() returned Some, so pop_front() will return Some
                if let Some(packet) = self.in_flight.pop_front() {
                    ready.push((packet.addr, packet.msg));
                }
            } else {
                break;
            }
        }

        ready
    }

    /// Applies reordering to a batch of messages.
    ///
    /// The reordering simulation works by buffering packets and probabilistically
    /// swapping their positions before delivery. This creates realistic out-of-order
    /// delivery patterns.
    ///
    /// When no new messages arrive (empty batch), buffered packets are released to
    /// prevent indefinite holding - this simulates the real-world behavior where
    /// delayed packets eventually arrive.
    fn apply_reordering(&mut self, messages: &mut Vec<(A, Message)>) {
        if self.config.reorder_buffer_size == 0 || self.config.reorder_rate <= 0.0 {
            return;
        }

        if self.reorder_buffer.len().saturating_add(messages.len()) > MAX_RECEIVE_MESSAGES_PER_POLL
        {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "ChaosSocket reorder buffer reached cap of {} packet(s)",
                MAX_RECEIVE_MESSAGES_PER_POLL
            );
            self.add_receive_drops(messages.len());
            messages.clear();
        }

        // Track if we received new messages in this batch.
        let received_new_messages = !messages.is_empty();

        // Add messages to reorder buffer
        if self.reorder_buffer.try_reserve(messages.len()).is_err() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Failed to reserve ChaosSocket reorder buffer"
            );
            return;
        }
        self.reorder_buffer.append(messages);

        // Determine if we should release packets:
        // 1. Buffer is full enough for meaningful reordering, OR
        // 2. No new messages arrived and buffer has packets (prevent indefinite holding)
        let reorder_threshold = self
            .config
            .reorder_buffer_size
            .min(MAX_RECEIVE_MESSAGES_PER_POLL);
        let should_release = self.reorder_buffer.len() >= reorder_threshold
            || (!received_new_messages && !self.reorder_buffer.is_empty());

        if should_release && !self.reorder_buffer.is_empty() {
            // Apply random swaps based on reorder_rate (need at least 2 packets)
            if self.reorder_buffer.len() >= 2 {
                for i in 0..self.reorder_buffer.len() {
                    if self.should_reorder() {
                        let swap_index = self.rng.gen_range_usize(0..self.reorder_buffer.len());
                        if i != swap_index {
                            self.reorder_buffer.swap(i, swap_index);
                            self.stats.packets_reordered =
                                self.stats.packets_reordered.saturating_add(1);
                        }
                    }
                }
            }

            // Release all buffered packets
            messages.append(&mut self.reorder_buffer);
        }
    }

    /// Determines if a packet swap should occur based on reorder_rate.
    fn should_reorder(&mut self) -> bool {
        if self.config.reorder_rate <= 0.0 {
            false
        } else if self.config.reorder_rate >= 1.0 {
            true
        } else {
            self.rng.gen::<f64>() < self.config.reorder_rate
        }
    }

    fn add_receive_drops(&mut self, count: usize) {
        self.stats.packets_dropped_receive = self
            .stats
            .packets_dropped_receive
            .saturating_add(u64::try_from(count).unwrap_or(u64::MAX));
    }

    fn queue_new_messages(&mut self, new_messages: Vec<(A, Message)>) {
        let mut accepted_this_poll = 0usize;
        for (addr, msg) in new_messages {
            if accepted_this_poll >= MAX_RECEIVE_MESSAGES_PER_POLL {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "ChaosSocket receive batch reached per-poll cap of {} message(s)",
                    MAX_RECEIVE_MESSAGES_PER_POLL
                );
                self.add_receive_drops(1);
                continue;
            }

            // Apply receive-side packet loss before queueing.
            if self.should_drop(self.config.receive_loss_rate) {
                self.stats.packets_dropped_receive =
                    self.stats.packets_dropped_receive.saturating_add(1);
                continue;
            }

            if self.in_flight.len() >= MAX_RECEIVE_MESSAGES_PER_POLL {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "ChaosSocket in-flight queue reached cap of {} packet(s)",
                    MAX_RECEIVE_MESSAGES_PER_POLL
                );
                self.stats.packets_dropped_receive =
                    self.stats.packets_dropped_receive.saturating_add(1);
                continue;
            }

            // reserve-in-loop: guarded by MAX_RECEIVE_MESSAGES_PER_POLL accepted-message and in-flight caps.
            if self.in_flight.try_reserve(1).is_err() {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "Failed to reserve ChaosSocket in-flight packet slot"
                );
                self.stats.packets_dropped_receive =
                    self.stats.packets_dropped_receive.saturating_add(1);
                return;
            }

            let queued_at = self.now();
            let delay = self.calculate_delivery_delay();
            self.in_flight.push_back(InFlightPacket {
                addr,
                msg,
                queued_at,
                delay,
            });
            accepted_this_poll += 1;
        }
    }

    fn receive_all_messages_impl(&mut self) -> Vec<(A, Message)> {
        let new_messages = self.inner.receive_all_messages();
        self.queue_new_messages(new_messages);

        // Sort by delivery time to maintain order (unless reordering is enabled).
        if self.config.reorder_rate <= 0.0 {
            let now = self.now();
            self.in_flight.make_contiguous().sort_by_key(|packet| {
                packet
                    .delay
                    .saturating_sub(now.saturating_duration_since(packet.queued_at))
            });
        }

        // Deliver packets that have completed their latency delay.
        let mut ready = self.deliver_ready_packets();
        self.stats.packets_received = self
            .stats
            .packets_received
            .saturating_add(u64::try_from(ready.len()).unwrap_or(u64::MAX));

        // Apply reordering to ready packets.
        self.apply_reordering(&mut ready);

        ready
    }

    fn send_to_impl(&mut self, msg: &Message, addr: &A) {
        self.stats.packets_sent = self.stats.packets_sent.saturating_add(1);

        // Check for burst loss first (takes priority)
        if self.should_drop_burst() {
            return;
        }

        // Check for packet loss on send
        if self.should_drop(self.config.send_loss_rate) {
            self.stats.packets_dropped_send = self.stats.packets_dropped_send.saturating_add(1);
            return;
        }

        // Send immediately to inner socket
        self.inner.send_to(msg, addr);

        // Check for duplication - send additional copy
        if self.should_duplicate() {
            self.stats.packets_duplicated = self.stats.packets_duplicated.saturating_add(1);
            self.inner.send_to(msg, addr);
        }
    }
}

// Implementation for sync-send feature
#[cfg(feature = "sync-send")]
impl<A, S> NonBlockingSocket<A> for ChaosSocket<A, S>
where
    A: Clone + PartialEq + Eq + Hash + Send + Sync,
    S: NonBlockingSocket<A> + Send + Sync,
{
    fn send_to(&mut self, msg: &Message, addr: &A) {
        self.send_to_impl(msg, addr);
    }

    fn receive_all_messages(&mut self) -> Vec<(A, Message)> {
        self.receive_all_messages_impl()
    }

    fn socket_metrics(&self) -> crate::SocketMetrics {
        self.socket_metrics_impl()
    }
}

// Implementation for non sync-send feature
#[cfg(not(feature = "sync-send"))]
impl<A, S> NonBlockingSocket<A> for ChaosSocket<A, S>
where
    A: Clone + PartialEq + Eq + Hash + Send + Sync,
    S: NonBlockingSocket<A>,
{
    fn send_to(&mut self, msg: &Message, addr: &A) {
        self.send_to_impl(msg, addr);
    }

    fn receive_all_messages(&mut self) -> Vec<(A, Message)> {
        self.receive_all_messages_impl()
    }

    fn socket_metrics(&self) -> crate::SocketMetrics {
        self.socket_metrics_impl()
    }
}

impl<A, S> fmt::Debug for ChaosSocket<A, S>
where
    A: Clone + PartialEq + Eq + Hash + Send + Sync,
    S: NonBlockingSocket<A>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChaosSocket")
            .field("config", &self.config)
            .field("stats", &self.stats)
            .field("packets_in_flight", &self.in_flight.len())
            .field("burst_loss_remaining", &self.burst_loss_remaining)
            .field("has_custom_clock", &self.clock_fn.is_some())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::float_cmp
)]
mod tests;
