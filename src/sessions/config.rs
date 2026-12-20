//! Configuration types for Fortress Rollback sessions.
//!
//! This module contains configuration structs that control various aspects of
//! session behavior including synchronization, network protocol, spectator
//! settings, and input queue sizing.
//!
//! # Overview
//!
//! | Config Type | Purpose | Key Presets |
//! |-------------|---------|-------------|
//! | `SyncConfig` | Sync handshake behavior | `lan()`, `mobile()`, `competitive()` |
//! | `ProtocolConfig` | Network protocol settings | `debug()`, `mobile()` |
//! | `SpectatorConfig` | Spectator session behavior | `broadcast()`, `fast_paced()` |
//! | `InputQueueConfig` | Input queue sizing | `high_latency()`, `minimal()` |
//! | `SaveMode` | Game state save strategy | `EveryFrame`, `Sparse` |
//!
//! # Example
//!
//! ```
//! use fortress_rollback::{SyncConfig, ProtocolConfig, SessionBuilder, Config};
//!
//! # struct MyConfig;
//! # impl Config for MyConfig {
//! #     type Input = u32;
//! #     type State = ();
//! #     type Address = std::net::SocketAddr;
//! # }
//! // Use presets for common scenarios
//! let builder = SessionBuilder::<MyConfig>::new()
//!     .with_sync_config(SyncConfig::mobile())
//!     .with_protocol_config(ProtocolConfig::mobile());
//! ```

use std::sync::Arc;

use web_time::{Duration, Instant};

use crate::input_queue::INPUT_QUEUE_LENGTH;
use crate::{FortressError, InvalidRequestKind};

fn usize_to_u64_saturating(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn duration_millis_to_u64_saturating(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

pub(crate) fn validate_disconnect_timing(
    disconnect_timeout: Duration,
    disconnect_notify_delay: Duration,
) -> Result<(), FortressError> {
    if disconnect_notify_delay > disconnect_timeout {
        return Err(InvalidRequestKind::DurationConfigOutOfRange {
            field: "disconnect_notify_delay",
            min_ms: 0,
            max_ms: duration_millis_to_u64_saturating(disconnect_timeout),
            actual_ms: duration_millis_to_u64_saturating(disconnect_notify_delay),
        }
        .into());
    }
    Ok(())
}

/// A clock function that returns the current [`Instant`].
///
/// This type alias is used for clock injection in [`ProtocolConfig`], enabling
/// deterministic time control in tests and simulations. When set, the protocol
/// uses this function instead of [`Instant::now()`] for all timing decisions.
///
/// # Example
///
/// ```
/// use std::sync::Arc;
/// use std::sync::atomic::{AtomicU64, Ordering};
/// use fortress_rollback::ClockFn;
/// use web_time::{Duration, Instant};
///
/// // Create a controllable clock for testing
/// let base = Instant::now();
/// let offset_ms = Arc::new(AtomicU64::new(0));
/// let offset_clone = Arc::clone(&offset_ms);
/// let clock: ClockFn = Arc::new(move || {
///     base + Duration::from_millis(offset_clone.load(Ordering::Relaxed))
/// });
/// ```
pub type ClockFn = Arc<dyn Fn() -> Instant + Send + Sync>;

/// Configuration for the synchronization protocol.
///
/// This struct allows fine-tuning the sync handshake behavior for different
/// network conditions. The defaults work well for typical networks with <15%
/// packet loss and <100ms RTT.
///
/// # Forward Compatibility
///
/// New fields may be added to this struct in future versions. To ensure your
/// code continues to compile, always use the `..Default::default()` or
/// `..SyncConfig::default()` pattern when constructing instances.
///
/// # Example
///
/// ```
/// use fortress_rollback::SyncConfig;
/// use web_time::Duration;
///
/// // For high-latency networks, increase retry intervals
/// let high_latency_config = SyncConfig {
///     sync_retry_interval: Duration::from_millis(500),
///     running_retry_interval: Duration::from_millis(500),
///     keepalive_interval: Duration::from_millis(500),
///     ..SyncConfig::default()
/// };
///
/// // For lossy networks, increase required roundtrips
/// let lossy_config = SyncConfig {
///     num_sync_packets: 8,
///     ..SyncConfig::default()
/// };
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use = "SyncConfig has no effect unless passed to SessionBuilder::with_sync_config()"]
pub struct SyncConfig {
    /// Number of successful sync roundtrips required before considering
    /// the connection synchronized. Higher values provide more confidence
    /// but take longer to synchronize.
    ///
    /// Default: 5
    pub num_sync_packets: u32,

    /// Time between sync request retries during the synchronization phase.
    /// If a sync request doesn't receive a reply within this interval,
    /// another request is sent.
    ///
    /// Default: 200ms
    pub sync_retry_interval: Duration,

    /// Maximum time to wait for synchronization to complete. If sync takes
    /// longer than this, a `SyncTimeout` event is emitted.
    ///
    /// Default: `Some(Duration::from_secs(20))`
    pub sync_timeout: Option<Duration>,

    /// Time between input retries during the running phase. If we haven't
    /// received an ack for our inputs within this interval, resend them.
    ///
    /// Default: 200ms
    pub running_retry_interval: Duration,

    /// Time between keepalive packets when idle. Keepalives prevent
    /// disconnect timeouts during periods of no input.
    ///
    /// Default: 200ms
    pub keepalive_interval: Duration,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            num_sync_packets: 5,
            sync_retry_interval: Duration::from_millis(200),
            sync_timeout: Some(Duration::from_secs(20)),
            running_retry_interval: Duration::from_millis(200),
            keepalive_interval: Duration::from_millis(200),
        }
    }
}

impl std::fmt::Display for SyncConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Destructure to ensure all fields are included when new fields are added.
        let Self {
            num_sync_packets,
            sync_retry_interval,
            sync_timeout,
            running_retry_interval,
            keepalive_interval,
        } = self;

        write!(
            f,
            "SyncConfig {{ num_sync_packets: {}, sync_retry: {:?}, timeout: {}, running_retry: {:?}, keepalive: {:?} }}",
            num_sync_packets,
            sync_retry_interval,
            sync_timeout.map_or_else(|| "None".to_string(), |d| format!("{:?}", d)),
            running_retry_interval,
            keepalive_interval,
        )
    }
}

impl SyncConfig {
    /// Creates a new `SyncConfig` with default values.
    pub fn new() -> Self {
        Self::default()
    }

    /// Validates synchronization roundtrip and interval settings.
    ///
    /// Session constructors call this method automatically. Calling it directly
    /// is useful when validating configuration before allocating a transport.
    ///
    /// Durations larger than the platform's [`Instant`] range are valid. The
    /// protocol compares elapsed durations instead of constructing absolute
    /// deadlines, so such values behave as intervals that have not elapsed.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRequestKind::ConfigValueOutOfRange`] when
    /// [`num_sync_packets`](Self::num_sync_packets) is zero.
    ///
    /// Returns [`InvalidRequestKind::DurationConfigOutOfRange`] when a retry,
    /// keepalive, or configured synchronization-timeout duration is shorter
    /// than one millisecond.
    pub fn validate(&self) -> Result<(), FortressError> {
        if self.num_sync_packets == 0 {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "num_sync_packets",
                min: 1,
                max: u64::from(u32::MAX),
                actual: 0,
            }
            .into());
        }

        for (field, duration) in [
            ("sync_retry_interval", self.sync_retry_interval),
            ("running_retry_interval", self.running_retry_interval),
            ("keepalive_interval", self.keepalive_interval),
        ] {
            if duration < Duration::from_millis(1) {
                return Err(InvalidRequestKind::DurationConfigOutOfRange {
                    field,
                    min_ms: 1,
                    max_ms: u64::MAX,
                    actual_ms: duration_millis_to_u64_saturating(duration),
                }
                .into());
            }
        }

        if self
            .sync_timeout
            .is_some_and(|duration| duration < Duration::from_millis(1))
        {
            return Err(InvalidRequestKind::DurationConfigOutOfRange {
                field: "sync_timeout",
                min_ms: 1,
                max_ms: u64::MAX,
                actual_ms: self
                    .sync_timeout
                    .map_or(0, duration_millis_to_u64_saturating),
            }
            .into());
        }

        Ok(())
    }

    /// Configuration preset for high-latency networks (100-200ms RTT).
    ///
    /// Uses longer intervals to avoid flooding the network with retries.
    pub fn high_latency() -> Self {
        Self {
            num_sync_packets: 5,
            sync_retry_interval: Duration::from_millis(400),
            sync_timeout: Some(Duration::from_secs(10)),
            running_retry_interval: Duration::from_millis(400),
            keepalive_interval: Duration::from_millis(400),
        }
    }

    /// Configuration preset for lossy networks (5-15% unidirectional packet loss).
    ///
    /// Uses more sync packets for higher confidence and a sync timeout.
    ///
    /// # Note on Packet Loss Math
    ///
    /// When packet loss is applied bidirectionally (both send and receive),
    /// the effective loss rate compounds. For example:
    /// - 10% bidirectional loss = ~19% effective (1 - 0.9 × 0.9)
    /// - 15% bidirectional loss = ~28% effective (1 - 0.85 × 0.85)
    /// - 20% bidirectional loss = ~36% effective (1 - 0.8 × 0.8)
    /// - 30% bidirectional loss = ~51% effective (1 - 0.7 × 0.7)
    ///
    /// For bidirectional loss rates > 20%, consider using [`Self::mobile()`] instead.
    pub fn lossy() -> Self {
        Self {
            num_sync_packets: 8,
            sync_retry_interval: Duration::from_millis(200),
            sync_timeout: Some(Duration::from_secs(10)),
            running_retry_interval: Duration::from_millis(200),
            keepalive_interval: Duration::from_millis(200),
        }
    }

    /// Configuration preset for local network / LAN play.
    ///
    /// Uses shorter intervals and fewer sync packets for faster connection.
    pub fn lan() -> Self {
        Self {
            num_sync_packets: 3,
            sync_retry_interval: Duration::from_millis(100),
            sync_timeout: Some(Duration::from_secs(5)),
            running_retry_interval: Duration::from_millis(100),
            keepalive_interval: Duration::from_millis(100),
        }
    }

    /// Configuration preset for mobile/cellular networks.
    ///
    /// Mobile networks have high variability, intermittent connectivity,
    /// and often switch between WiFi and cellular. This preset combines
    /// aspects of high_latency and lossy with additional tolerance.
    ///
    /// Characteristics addressed:
    /// - High jitter (50-150ms variation)
    /// - Intermittent packet loss (5-20%)
    /// - Connection handoff during WiFi/cellular switches
    /// - Variable RTT (60-200ms)
    pub fn mobile() -> Self {
        Self {
            // More sync packets to handle intermittent loss
            num_sync_packets: 10,
            // Longer retry interval to avoid flooding during handoffs
            sync_retry_interval: Duration::from_millis(350),
            // Generous timeout for connection establishment
            sync_timeout: Some(Duration::from_secs(15)),
            // Longer retry interval during gameplay
            running_retry_interval: Duration::from_millis(350),
            // More frequent keepalives to detect connection issues
            keepalive_interval: Duration::from_millis(300),
        }
    }

    /// Configuration preset for competitive/esports scenarios.
    ///
    /// Prioritizes quick detection of network issues over tolerance.
    /// Assumes good network conditions and fails fast on problems.
    ///
    /// Characteristics:
    /// - Fast sync handshake
    /// - Quick failure detection
    /// - Strict timeout for connection
    pub fn competitive() -> Self {
        Self {
            // Fewer sync packets for faster connection
            num_sync_packets: 4,
            // Fast retry for quick connection
            sync_retry_interval: Duration::from_millis(100),
            // Strict timeout - fail fast if network is bad
            sync_timeout: Some(Duration::from_secs(3)),
            // Fast retries during gameplay
            running_retry_interval: Duration::from_millis(100),
            // Frequent keepalives for quick disconnect detection
            keepalive_interval: Duration::from_millis(100),
        }
    }

    /// Configuration preset for extreme/hostile network conditions (testing).
    ///
    /// Designed for testing scenarios with very high packet loss, aggressive
    /// burst loss, or other extreme network impairments. Uses significantly
    /// more sync packets and longer timeouts to maximize chance of success.
    ///
    /// This preset is **not recommended for production use** as it has very
    /// long timeouts that could delay error detection in real scenarios.
    ///
    /// Characteristics addressed:
    /// - High burst loss (10%+ probability, 8+ packet bursts)
    /// - Combined high packet loss (>15%)
    /// - Extreme jitter and latency variation
    /// - Scenarios where multiple consecutive sync attempts may fail
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::SyncConfig;
    ///
    /// // For testing with aggressive burst loss
    /// let config = SyncConfig::extreme();
    /// assert_eq!(config.num_sync_packets, 20);
    /// ```
    pub fn extreme() -> Self {
        Self {
            // Many more sync packets to survive multiple burst losses
            // With 10% burst probability and 8-packet bursts, we need enough
            // retries to statistically guarantee success
            num_sync_packets: 20,
            // Moderate retry interval - not too fast (flooding) nor too slow
            sync_retry_interval: Duration::from_millis(250),
            // Very generous timeout for sync (30 seconds)
            sync_timeout: Some(Duration::from_secs(30)),
            // Moderate retry interval during gameplay
            running_retry_interval: Duration::from_millis(250),
            // Frequent keepalives to detect issues
            keepalive_interval: Duration::from_millis(200),
        }
    }

    /// Configuration preset for stress testing under the most hostile conditions.
    ///
    /// This preset is specifically designed for automated testing scenarios where
    /// reliability is paramount, even at the cost of very long sync times. It uses
    /// aggressive parameters to survive the most hostile simulated network conditions.
    ///
    /// **ONLY USE FOR TESTING** - These settings would cause unacceptable delays
    /// in production. The 60-second sync timeout means users would wait up to a
    /// full minute before connection failure is reported.
    ///
    /// Characteristics addressed:
    /// - Extreme burst loss (10%+ probability with 8+ packet bursts)
    /// - Very high combined packet loss (>25%)
    /// - Multiple consecutive burst events during handshake
    /// - Slow CI environments with timing variability (macOS CI, coverage builds)
    ///
    /// # Probability Analysis
    ///
    /// With 10% burst probability and 8-packet bursts:
    /// - Each burst can drop 8 consecutive packets
    /// - With 150ms retry interval and 60s timeout: ~400 retry opportunities
    /// - With 40 required sync roundtrips spread across this window, the
    ///   probability of success is very high even under worst-case conditions
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::SyncConfig;
    ///
    /// // For stress testing with extremely hostile network simulation
    /// let config = SyncConfig::stress_test();
    /// assert_eq!(config.num_sync_packets, 40);
    /// ```
    pub fn stress_test() -> Self {
        Self {
            // Double the sync packets compared to extreme - we have the timeout
            // budget to spare and this dramatically increases success probability
            num_sync_packets: 40,
            // Faster retry interval to get more attempts within the timeout window
            // 150ms gives ~400 attempts in 60 seconds
            sync_retry_interval: Duration::from_millis(150),
            // Very generous timeout for sync (60 seconds)
            // This is acceptable for automated testing but NOT for production
            sync_timeout: Some(Duration::from_secs(60)),
            // Match the faster retry interval for gameplay
            running_retry_interval: Duration::from_millis(150),
            // Frequent keepalives to detect issues quickly once connected
            keepalive_interval: Duration::from_millis(150),
        }
    }
}

/// Configuration for network protocol behavior.
///
/// These settings control network timing, buffering, and telemetry thresholds.
/// The defaults work well for most scenarios; adjust for specific requirements.
///
/// # Forward Compatibility
///
/// New fields may be added to this struct in future versions. To ensure your
/// code continues to compile, always use the `..Default::default()` or
/// `..ProtocolConfig::default()` pattern when constructing instances.
///
/// # Example
///
/// ```
/// use fortress_rollback::ProtocolConfig;
/// use web_time::Duration;
///
/// // For competitive/LAN play, use faster quality reports
/// let competitive_config = ProtocolConfig {
///     quality_report_interval: Duration::from_millis(100),
///     shutdown_delay: Duration::from_secs(3),
///     ..ProtocolConfig::default()
/// };
///
/// // For debugging, use longer timeouts and lower thresholds
/// let debug_config = ProtocolConfig {
///     shutdown_delay: Duration::from_secs(10),
///     sync_retry_warning_threshold: 5,
///     sync_duration_warning_ms: 1000,
///     ..ProtocolConfig::default()
/// };
/// ```
#[derive(Clone)]
#[must_use = "ProtocolConfig has no effect unless passed to SessionBuilder::with_protocol_config()"]
pub struct ProtocolConfig {
    /// Interval between network quality reports.
    ///
    /// Lower values provide more responsive network stats but increase bandwidth
    /// usage slightly. The quality report is a small packet that measures RTT.
    ///
    /// Default: 200ms
    pub quality_report_interval: Duration,

    /// Time to wait in Disconnected state before transitioning to Shutdown.
    ///
    /// This delay allows for graceful cleanup and final message delivery.
    /// After this timeout, the protocol will no longer process messages.
    ///
    /// Default: 5000ms
    pub shutdown_delay: Duration,

    /// Number of checksums to retain for desync detection history.
    ///
    /// The history is bounded by scheduled checksum frames, independent of
    /// whether every peer has supplied or matched a checksum for those frames.
    /// Missing local checksums can therefore leave fewer than this many entries.
    /// The receive-side pending-report map for each peer is additionally
    /// hard-capped at this count regardless of the order in which report frames
    /// arrive. Higher values can detect older desyncs but use more memory. Only
    /// relevant when desync detection is enabled.
    ///
    /// Default: 32
    pub max_checksum_history: usize,

    /// Maximum pending output messages before warning and input batch decode cap.
    ///
    /// When pending outputs exceed this limit, it indicates the peer
    /// isn't acknowledging inputs quickly enough. This may suggest
    /// network congestion or peer disconnection. This also bounds how many
    /// input frames a peer packet may decode into, so values above
    /// [`ProtocolConfig::MAX_PENDING_OUTPUT_LIMIT`] are rejected.
    ///
    /// With hot-join, keep it above the prediction window plus the input
    /// delay. A peer that recorded inputs past a joiner's activation frame
    /// before its link to the joiner came up must queue that whole window in
    /// one go. If the limit cannot hold it, the join ends instead of
    /// committing: an N-peer survivor refuses it (the serve aborts and the
    /// joiner may retry), a 2-peer host disconnects the joiner, and a running
    /// N-peer joiner tears down.
    ///
    /// Every player peer must use the same value: the handshake compares it
    /// and rejects a mismatch with
    /// [`IncompatibleSessionReason::PendingOutputLimit`](crate::IncompatibleSessionReason::PendingOutputLimit)
    /// (#1044). A peer acknowledges an input batch at once when the batch
    /// brings several new frames or shows half of its own limit
    /// unacknowledged. Otherwise the acknowledgement rides its next input, or
    /// goes alone once that input is three quarters of a frame late: at most
    /// about a frame and three quarters after the batch arrives, and at most
    /// half the retry interval. Equal limits keep that deferral inside the
    /// sender's own budget.
    ///
    /// A spectator link does not compare it, as with the input-queue length.
    /// A spectator sends no inputs to carry an ack, so it acknowledges each
    /// host batch at once and never defers (#1082). Its own limit still caps
    /// how many frames a host batch may decode into, so give a spectator at
    /// least its host's value: a smaller one cannot decode a backlog the host
    /// may send, and the host drops it at its own limit.
    ///
    /// Default: 128
    pub pending_output_limit: usize,

    /// Threshold for emitting sync retry warnings.
    ///
    /// Emits a telemetry warning when sync requests exceed this number.
    /// With 5 required roundtrips and 200ms retry interval, this threshold
    /// represents roughly 50% sustained packet loss over multiple retries.
    ///
    /// Default: 10
    pub sync_retry_warning_threshold: u32,

    /// Threshold for emitting sync duration warnings in milliseconds.
    ///
    /// Emits a telemetry warning when synchronization takes longer than this.
    /// Typical sync should complete in ~1 second for good connections.
    ///
    /// Default: 3000ms
    pub sync_duration_warning_ms: u128,

    /// Multiplier for input history retention.
    ///
    /// Determines how many frames of received input history to retain.
    /// The protocol keeps inputs for `input_history_multiplier * max_prediction` frames
    /// behind the most recent received frame. This allows for packet reordering
    /// and delayed decoding without losing the ability to decode old packets.
    ///
    /// Higher values use more memory but are more tolerant of extreme packet reordering.
    ///
    /// Default: 2
    pub input_history_multiplier: usize,

    /// Optional seed for protocol RNG, enabling deterministic behavior.
    ///
    /// When set to `Some(seed)`, the protocol will use a deterministic RNG seeded
    /// with this value for generating:
    /// - Session connection IDs (protocol packet filters)
    /// - Sync request validation tokens
    ///
    /// This enables fully reproducible network sessions, which is useful for:
    /// - Replay systems
    /// - Deterministic testing
    /// - Debugging network issues
    ///
    /// When `None` (the default), the protocol uses non-deterministic random values
    /// for security (harder to predict session IDs) and uniqueness (different
    /// connection IDs for each session).
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::ProtocolConfig;
    ///
    /// // For deterministic testing
    /// let config = ProtocolConfig {
    ///     protocol_rng_seed: Some(12345),
    ///     ..ProtocolConfig::default()
    /// };
    ///
    /// // Or use the deterministic preset
    /// let config = ProtocolConfig::deterministic(42);
    /// ```
    ///
    /// Default: `None` (non-deterministic)
    pub protocol_rng_seed: Option<u64>,

    /// Optional custom clock function for time injection.
    ///
    /// When set to `Some(clock_fn)`, the protocol will call this function instead
    /// of [`Instant::now()`] for all timing decisions (quality reports, keepalives,
    /// disconnect detection, etc.). This enables:
    /// - Deterministic simulation testing (DST)
    /// - Controlled time progression in tests
    /// - Virtual time for replay systems
    ///
    /// When `None` (the default), the protocol uses [`Instant::now()`] directly.
    ///
    /// A session's entry points that drive its endpoints (among them
    /// `add_local_input`, `advance_frame` and `poll_remote_clients`) read this
    /// clock at most once per call, and every endpoint in that call shares the
    /// reading. A clock that advances on each read therefore advances once per
    /// such call, not once per endpoint, message or send. A session driven
    /// from a callback inside another session's call on the same clock shares
    /// that call's reading. A [`ChaosSocket`](crate::ChaosSocket) given the
    /// same clock reads it separately.
    ///
    /// # Example
    ///
    /// ```
    /// use std::sync::Arc;
    /// use std::sync::atomic::{AtomicU64, Ordering};
    /// use fortress_rollback::ProtocolConfig;
    /// use web_time::{Duration, Instant};
    ///
    /// let base = Instant::now();
    /// let offset_ms = Arc::new(AtomicU64::new(0));
    /// let offset_clone = Arc::clone(&offset_ms);
    /// let config = ProtocolConfig {
    ///     clock: Some(Arc::new(move || {
    ///         base + Duration::from_millis(offset_clone.load(Ordering::Relaxed))
    ///     })),
    ///     ..ProtocolConfig::default()
    /// };
    /// ```
    ///
    /// Default: `None` (uses the platform's monotonic clock)
    pub clock: Option<ClockFn>,
}

/// Compares all configuration fields, using clock presence (Some vs None) as a
/// discriminator since [`ClockFn`] (`Arc<dyn Fn>`) does not implement `PartialEq`.
///
/// Two configs are equal if all settings match and both have the same clock presence
/// (both `Some` or both `None`). Different clock function instances are considered
/// equal as long as both are `Some` or both are `None`.
impl PartialEq for ProtocolConfig {
    fn eq(&self, other: &Self) -> bool {
        // Destructure to ensure all fields are included when new fields are added.
        let Self {
            quality_report_interval,
            shutdown_delay,
            max_checksum_history,
            pending_output_limit,
            sync_retry_warning_threshold,
            sync_duration_warning_ms,
            input_history_multiplier,
            protocol_rng_seed,
            clock,
        } = self;
        *quality_report_interval == other.quality_report_interval
            && *shutdown_delay == other.shutdown_delay
            && *max_checksum_history == other.max_checksum_history
            && *pending_output_limit == other.pending_output_limit
            && *sync_retry_warning_threshold == other.sync_retry_warning_threshold
            && *sync_duration_warning_ms == other.sync_duration_warning_ms
            && *input_history_multiplier == other.input_history_multiplier
            && *protocol_rng_seed == other.protocol_rng_seed
            && clock.is_some() == other.clock.is_some()
    }
}

impl Eq for ProtocolConfig {}

impl std::hash::Hash for ProtocolConfig {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        // Destructure to ensure all fields are included when new fields are added.
        let Self {
            quality_report_interval,
            shutdown_delay,
            max_checksum_history,
            pending_output_limit,
            sync_retry_warning_threshold,
            sync_duration_warning_ms,
            input_history_multiplier,
            protocol_rng_seed,
            clock,
        } = self;
        quality_report_interval.hash(state);
        shutdown_delay.hash(state);
        max_checksum_history.hash(state);
        pending_output_limit.hash(state);
        sync_retry_warning_threshold.hash(state);
        sync_duration_warning_ms.hash(state);
        input_history_multiplier.hash(state);
        protocol_rng_seed.hash(state);
        clock.is_some().hash(state);
    }
}

impl std::fmt::Debug for ProtocolConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProtocolConfig")
            .field("quality_report_interval", &self.quality_report_interval)
            .field("shutdown_delay", &self.shutdown_delay)
            .field("max_checksum_history", &self.max_checksum_history)
            .field("pending_output_limit", &self.pending_output_limit)
            .field(
                "sync_retry_warning_threshold",
                &self.sync_retry_warning_threshold,
            )
            .field("sync_duration_warning_ms", &self.sync_duration_warning_ms)
            .field("input_history_multiplier", &self.input_history_multiplier)
            .field("protocol_rng_seed", &self.protocol_rng_seed)
            .field(
                "clock",
                if self.clock.is_some() {
                    &"Some(<clock_fn>)"
                } else {
                    &"None"
                },
            )
            .finish()
    }
}

impl Default for ProtocolConfig {
    fn default() -> Self {
        Self {
            quality_report_interval: Duration::from_millis(200),
            shutdown_delay: Duration::from_secs(5),
            max_checksum_history: 32,
            pending_output_limit: 128,
            sync_retry_warning_threshold: 10,
            sync_duration_warning_ms: 3000,
            input_history_multiplier: 2,
            protocol_rng_seed: None,
            clock: None,
        }
    }
}

impl std::fmt::Display for ProtocolConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Destructure to ensure all fields are included when new fields are added.
        let Self {
            quality_report_interval,
            shutdown_delay,
            max_checksum_history,
            pending_output_limit,
            sync_retry_warning_threshold,
            sync_duration_warning_ms,
            input_history_multiplier,
            protocol_rng_seed,
            clock,
        } = self;

        write!(
            f,
            "ProtocolConfig {{ quality_report: {:?}, shutdown: {:?}, checksum_history: {}, pending_limit: {}, retry_warn: {}, duration_warn_ms: {}, history_mult: {}, seed: {}, clock: {} }}",
            quality_report_interval,
            shutdown_delay,
            max_checksum_history,
            pending_output_limit,
            sync_retry_warning_threshold,
            sync_duration_warning_ms,
            input_history_multiplier,
            protocol_rng_seed.map_or_else(|| "None".to_string(), |s| s.to_string()),
            if clock.is_some() { "custom" } else { "system" },
        )
    }
}

impl ProtocolConfig {
    /// Maximum allowed [`ProtocolConfig::pending_output_limit`].
    ///
    /// The compression layer has an independent decoded-frame cap to prevent a
    /// bounded byte stream from fanning out into too many per-frame buffers.
    /// Keep protocol configuration aligned with that cap so a valid sender never
    /// emits a batch that a valid receiver must reject.
    pub const MAX_PENDING_OUTPUT_LIMIT: usize =
        crate::network::compression::MAX_DELTA_DECODED_FRAMES;

    /// Creates a new `ProtocolConfig` with default values.
    pub fn new() -> Self {
        Self::default()
    }

    /// Configuration preset for competitive/LAN play.
    ///
    /// Uses faster quality reports and shorter shutdown delay for
    /// more responsive network stats and quicker cleanup.
    pub fn competitive() -> Self {
        Self {
            quality_report_interval: Duration::from_millis(100),
            shutdown_delay: Duration::from_secs(3),
            max_checksum_history: 32,
            pending_output_limit: 128,
            sync_retry_warning_threshold: 10,
            sync_duration_warning_ms: 2000,
            input_history_multiplier: 2,
            protocol_rng_seed: None,
            clock: None,
        }
    }

    /// Configuration preset for high-latency WAN connections.
    ///
    /// Uses longer intervals and more tolerant thresholds to reduce
    /// unnecessary warnings on slower connections.    ///
    /// Its `pending_output_limit` is 256, while [`ProtocolConfig::default`] uses
    /// 128. Player peers must share one limit, so give every player peer this
    /// preset or set the same limit on each; the handshake rejects a mismatch
    /// with [`IncompatibleSessionReason::PendingOutputLimit`](crate::IncompatibleSessionReason::PendingOutputLimit) (#1044).
    pub fn high_latency() -> Self {
        Self {
            quality_report_interval: Duration::from_millis(400),
            shutdown_delay: Duration::from_secs(10),
            max_checksum_history: 64,
            pending_output_limit: 256,
            sync_retry_warning_threshold: 20,
            sync_duration_warning_ms: 10000,
            input_history_multiplier: 3,
            protocol_rng_seed: None,
            clock: None,
        }
    }

    /// Configuration preset for debugging.
    ///
    /// Uses longer timeouts and lower warning thresholds to make
    /// it easier to observe telemetry events during development.    ///
    /// Its `pending_output_limit` is 64, while [`ProtocolConfig::default`] uses
    /// 128. Player peers must share one limit, so give every player peer this
    /// preset or set the same limit on each; the handshake rejects a mismatch
    /// with [`IncompatibleSessionReason::PendingOutputLimit`](crate::IncompatibleSessionReason::PendingOutputLimit) (#1044).
    pub fn debug() -> Self {
        Self {
            quality_report_interval: Duration::from_millis(500),
            shutdown_delay: Duration::from_secs(30),
            max_checksum_history: 128,
            pending_output_limit: 64,
            sync_retry_warning_threshold: 5,
            sync_duration_warning_ms: 1000,
            input_history_multiplier: 4,
            protocol_rng_seed: None,
            clock: None,
        }
    }

    /// Configuration preset for mobile/cellular networks.
    ///
    /// Mobile networks have high variability and frequent temporary
    /// disconnections during handoffs. This preset is more tolerant
    /// of sync delays and allows for larger output buffers.
    ///
    /// Characteristics addressed:
    /// - High jitter requiring more buffering
    /// - Connection handoffs during WiFi/cellular switches
    /// - Higher than normal retry expectations
    ///
    /// Its `pending_output_limit` is 256, while [`ProtocolConfig::default`] uses
    /// 128. Player peers must share one limit, so give every player peer this
    /// preset or set the same limit on each; the handshake rejects a mismatch
    /// with [`IncompatibleSessionReason::PendingOutputLimit`](crate::IncompatibleSessionReason::PendingOutputLimit) (#1044).
    pub fn mobile() -> Self {
        Self {
            // Slower quality reports to reduce bandwidth on metered connections
            quality_report_interval: Duration::from_millis(350),
            // Very long shutdown delay to handle reconnection attempts
            shutdown_delay: Duration::from_secs(15),
            // Larger checksum history for delayed desync detection
            max_checksum_history: 64,
            // Higher pending output limit for buffering during jitter
            pending_output_limit: 256,
            // Much higher threshold before warning - mobile is expected to retry often
            sync_retry_warning_threshold: 25,
            // Longer sync expected on mobile
            sync_duration_warning_ms: 12000,
            // More history for packet reordering on mobile
            input_history_multiplier: 3,
            protocol_rng_seed: None,
            clock: None,
        }
    }

    /// Configuration preset for deterministic/reproducible sessions.
    ///
    /// Uses a fixed RNG seed to ensure protocol behavior is reproducible
    /// across runs. This is essential for:
    /// - Replay systems
    /// - Deterministic testing
    /// - Debugging network issues
    /// - Cross-platform consistency
    ///
    /// For full determinism including time, also set the [`clock`](Self::clock)
    /// field to inject a controlled clock function.
    ///
    /// # Arguments
    ///
    /// * `seed` - The RNG seed for protocol randomness
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::ProtocolConfig;
    ///
    /// // Create a deterministic config with seed 42
    /// let config = ProtocolConfig::deterministic(42);
    /// assert_eq!(config.protocol_rng_seed, Some(42));
    /// ```
    pub fn deterministic(seed: u64) -> Self {
        Self {
            protocol_rng_seed: Some(seed),
            ..Self::default()
        }
    }

    /// Validates the protocol configuration.
    ///
    /// # Errors
    ///
    /// Returns a [`FortressError`] if any configuration value is out of range.
    pub fn validate(&self) -> Result<(), FortressError> {
        // Validate quality_report_interval: must be non-zero.
        if self.quality_report_interval < Duration::from_millis(1) {
            return Err(InvalidRequestKind::DurationConfigOutOfRange {
                field: "quality_report_interval",
                min_ms: 1,
                max_ms: u64::MAX,
                actual_ms: self.quality_report_interval.as_millis() as u64,
            }
            .into());
        }

        // Validate shutdown_delay: must be non-zero.
        if self.shutdown_delay < Duration::from_millis(1) {
            return Err(InvalidRequestKind::DurationConfigOutOfRange {
                field: "shutdown_delay",
                min_ms: 1,
                max_ms: u64::MAX,
                actual_ms: self.shutdown_delay.as_millis() as u64,
            }
            .into());
        }

        // Validate max_checksum_history: must keep at least one checksum.
        if self.max_checksum_history < 1 {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "max_checksum_history",
                min: 1,
                max: u64::MAX,
                actual: self.max_checksum_history as u64,
            }
            .into());
        }

        // Validate pending_output_limit: must allow at least one pending frame
        // and must not exceed the compression output-frame cap.
        if !(1..=Self::MAX_PENDING_OUTPUT_LIMIT).contains(&self.pending_output_limit) {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "pending_output_limit",
                min: 1,
                max: Self::MAX_PENDING_OUTPUT_LIMIT as u64,
                actual: self.pending_output_limit as u64,
            }
            .into());
        }

        // Validate sync_retry_warning_threshold: must be non-zero.
        if self.sync_retry_warning_threshold < 1 {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "sync_retry_warning_threshold",
                min: 1,
                max: u64::MAX,
                actual: self.sync_retry_warning_threshold as u64,
            }
            .into());
        }

        // Validate sync_duration_warning_ms: must be non-zero.
        if self.sync_duration_warning_ms < 1 {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "sync_duration_warning_ms",
                min: 1,
                max: u64::MAX,
                actual: self.sync_duration_warning_ms as u64,
            }
            .into());
        }

        // Validate input_history_multiplier: must retain some input history.
        if self.input_history_multiplier < 1 {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "input_history_multiplier",
                min: 1,
                max: u64::MAX,
                actual: self.input_history_multiplier as u64,
            }
            .into());
        }

        Ok(())
    }
}

/// Configuration for spectator sessions.
///
/// These settings control spectator behavior including buffer sizes,
/// catch-up speed, and frame lag tolerance.
///
/// # Forward Compatibility
///
/// New fields may be added to this struct in future versions. To ensure your
/// code continues to compile, always use the `..Default::default()` or
/// `..SpectatorConfig::default()` pattern when constructing instances.
///
/// # Example
///
/// ```
/// use fortress_rollback::SpectatorConfig;
///
/// // For watching a fast-paced game, use larger buffer and faster catchup
/// let fast_game_config = SpectatorConfig {
///     buffer_size: 90,
///     catchup_speed: 2,
///     max_frames_behind: 15,
///     ..SpectatorConfig::default()
/// };
///
/// // For spectators on slower connections
/// let slow_connection_config = SpectatorConfig {
///     buffer_size: 120,
///     max_frames_behind: 20,
///     ..SpectatorConfig::default()
/// };
///
/// // Hold playback a few frames behind the live edge to deter stream-sniping,
/// // and enable rewind so the spectator can seek backwards.
/// let broadcast_config = SpectatorConfig {
///     stream_delay: 8,
///     enable_rewind: true,
///     ..SpectatorConfig::default()
/// };
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use = "SpectatorConfig has no effect unless passed to SessionBuilder::with_spectator_config()"]
pub struct SpectatorConfig {
    /// The number of frames of input that the spectator can buffer.
    /// This defines how many frames of inputs from the host the spectator
    /// can store before older inputs are overwritten.
    ///
    /// A larger buffer allows the spectator to tolerate more latency
    /// or jitter, but uses more memory. A failover spectator drops a host that
    /// runs more than this many frames past the last resolved frame, so to
    /// keep following a promoted host after a primary link failed for a whole
    /// disconnect timeout, make it comfortably larger than the frames played
    /// meanwhile plus `stream_delay`.
    /// Must be at least `1`. Startup uses fallible allocation, so very large
    /// values return an error if the required buffers cannot be reserved.
    ///
    /// Default: 60 (1 second at 60 FPS)
    pub buffer_size: usize,

    /// How many frames to advance per step when the spectator is behind.
    /// When the spectator falls more than `max_frames_behind` frames behind
    /// the currently viewable edge, it will advance this many frames per step
    /// to catch up.
    ///
    /// Higher values catch up faster but may cause visual stuttering.
    /// A value of `0` is allowed for compatibility: while at least one host
    /// remains and catch-up mode is triggered, the spectator advances no
    /// frames and `advance_frame` returns `Ok(<empty>)`. Once every host has
    /// left, the terminal drain still advances buffered frames before
    /// reporting [`FortressError::SpectatorStreamEnded`].
    ///
    /// Default: 1
    pub catchup_speed: usize,

    /// The maximum number of frames the spectator can fall behind before
    /// triggering catch-up mode. When the spectator is more than this many
    /// frames behind the host's current frame, it will use `catchup_speed`
    /// to advance faster.
    ///
    /// Default: 10
    pub max_frames_behind: usize,

    /// The number of frames to hold playback back from the live edge.
    ///
    /// When non-zero, the spectator will not advance past
    /// `last_received_frame - stream_delay`. This deliberately delays the
    /// spectator's view of the match, which is useful for broadcast scenarios
    /// to deter stream-sniping (a competitor watching the stream to react to
    /// hidden information). The held-back frames are still buffered and become
    /// viewable as the host sends newer inputs.
    ///
    /// Default: 0 (follow the live edge)
    ///
    /// Must be less than [`buffer_size`](Self::buffer_size). A delay greater
    /// than or equal to the buffer size would make every buffered frame
    /// unviewable.
    pub stream_delay: usize,

    /// Whether the spectator records game state every frame to support
    /// rewinding and seeking within the buffered window.
    ///
    /// When `true`, the spectator emits a [`SaveGameState`] request before each
    /// advance and supports [`seek_to_frame`], allowing the application to jump
    /// to any previously simulated frame still within the buffer. When `false`
    /// (the default), no state is saved and [`seek_to_frame`] returns a
    /// "not supported" error.
    ///
    /// Default: false
    ///
    /// [`SaveGameState`]: crate::FortressRequest::SaveGameState
    /// [`seek_to_frame`]: crate::SpectatorSession::seek_to_frame
    pub enable_rewind: bool,
}

impl Default for SpectatorConfig {
    fn default() -> Self {
        Self {
            buffer_size: 60,
            catchup_speed: 1,
            max_frames_behind: 10,
            stream_delay: 0,
            enable_rewind: false,
        }
    }
}

impl std::fmt::Display for SpectatorConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Destructure to ensure all fields are included when new fields are added.
        let Self {
            buffer_size,
            catchup_speed,
            max_frames_behind,
            stream_delay,
            enable_rewind,
        } = self;

        write!(
            f,
            "SpectatorConfig {{ buffer: {}, catchup_speed: {}, max_behind: {}, stream_delay: {}, enable_rewind: {} }}",
            buffer_size, catchup_speed, max_frames_behind, stream_delay, enable_rewind,
        )
    }
}

impl SpectatorConfig {
    /// Creates a new `SpectatorConfig` with default values.
    pub fn new() -> Self {
        Self::default()
    }

    /// Validates this spectator configuration.
    ///
    /// # Errors
    ///
    /// Returns a [`FortressError`] if:
    /// - [`buffer_size`](Self::buffer_size) is `0`.
    /// - [`stream_delay`](Self::stream_delay) is greater than or equal to
    ///   [`buffer_size`](Self::buffer_size).
    ///
    /// [`catchup_speed`](Self::catchup_speed) may be `0` to preserve the
    /// historical "no catch-up advance is attempted while a host remains"
    /// behavior; the terminal drain after the last host leaves still advances
    /// buffered frames.
    pub fn validate(&self) -> Result<(), FortressError> {
        if self.buffer_size == 0 {
            return Err(InvalidRequestKind::ZeroBufferSize.into());
        }

        if self.stream_delay >= self.buffer_size {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "stream_delay",
                min: 0,
                max: usize_to_u64_saturating(self.buffer_size.saturating_sub(1)),
                actual: usize_to_u64_saturating(self.stream_delay),
            }
            .into());
        }

        Ok(())
    }

    /// Configuration preset for fast-paced games.
    ///
    /// Uses a larger buffer and faster catch-up for games where
    /// falling behind is more noticeable.
    pub fn fast_paced() -> Self {
        Self {
            buffer_size: 90,
            catchup_speed: 2,
            max_frames_behind: 15,
            stream_delay: 0,
            enable_rewind: false,
        }
    }

    /// Configuration preset for spectators on slower connections.
    ///
    /// Uses a larger buffer and more tolerance for falling behind.
    pub fn slow_connection() -> Self {
        Self {
            buffer_size: 120,
            catchup_speed: 1,
            max_frames_behind: 20,
            stream_delay: 0,
            enable_rewind: false,
        }
    }

    /// Configuration preset for local viewing with minimal latency.
    ///
    /// Uses smaller buffer and stricter catch-up for responsive viewing.
    pub fn local() -> Self {
        Self {
            buffer_size: 30,
            catchup_speed: 2,
            max_frames_behind: 5,
            stream_delay: 0,
            enable_rewind: false,
        }
    }

    /// Configuration preset for streaming/broadcast scenarios.
    ///
    /// Optimized for live event streaming, tournament broadcasts, and
    /// replay viewers. Uses a very large buffer and conservative catch-up
    /// to avoid visual stuttering on stream.
    ///
    /// Characteristics:
    /// - Large buffer (3 seconds at 60 FPS)
    /// - Slow, smooth catch-up to avoid jarring speed changes
    /// - High tolerance for falling behind
    pub fn broadcast() -> Self {
        Self {
            // 3 seconds of buffer at 60 FPS for smooth streaming
            buffer_size: 180,
            // Very slow catch-up to avoid visual stuttering on stream
            catchup_speed: 1,
            // Can fall far behind before catching up - prioritize smooth playback
            max_frames_behind: 30,
            stream_delay: 0,
            enable_rewind: false,
        }
    }

    /// Configuration preset for mobile/cellular spectators.
    ///
    /// Uses larger buffers and tolerant catch-up for variable
    /// mobile network conditions.
    pub fn mobile() -> Self {
        Self {
            // 2 seconds of buffer at 60 FPS
            buffer_size: 120,
            // Moderate catch-up speed
            catchup_speed: 1,
            // High tolerance for network variability
            max_frames_behind: 25,
            stream_delay: 0,
            enable_rewind: false,
        }
    }
}

/// Configuration for input queue sizing.
///
/// These settings control the size of the input queue (circular buffer) that stores
/// player inputs. A larger queue allows for longer input history and higher frame delays,
/// but uses more memory.
///
/// # Forward Compatibility
///
/// New fields may be added to this struct in future versions. To ensure your
/// code continues to compile, always use the `..Default::default()` or
/// `..InputQueueConfig::default()` pattern when constructing instances.
///
/// # Memory Usage
///
/// Each input queue stores `queue_length` inputs per player. With 2 players and
/// 128-frame queue (default), this is 256 input slots total.
///
/// # Constraints
///
/// - `queue_length` must be at least 2 (minimum for circular buffer operation)
/// - Session startup uses fallible allocation, so very large queues return a
///   structured allocation error if they cannot be reserved
/// - `queue_length` should be a power of 2 for optimal modulo performance (not enforced)
/// - `frame_delay` must be less than `queue_length` (enforced at session creation)
///
/// # Example
///
/// ```
/// use fortress_rollback::InputQueueConfig;
///
/// // Default configuration (128 frames = ~2.1 seconds at 60 FPS)
/// let default = InputQueueConfig::default();
/// assert_eq!(default.queue_length, 128);
///
/// // For games needing longer input history
/// let high_latency = InputQueueConfig::high_latency();
/// assert_eq!(high_latency.queue_length, 256);
///
/// // For memory-constrained environments
/// let minimal = InputQueueConfig::minimal();
/// assert_eq!(minimal.queue_length, 32);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use = "InputQueueConfig has no effect unless passed to SessionBuilder::with_input_queue_config()"]
pub struct InputQueueConfig {
    /// The length of the input queue (circular buffer) per player.
    ///
    /// This determines:
    /// - How many frames of input history are stored
    /// - The maximum allowed frame delay (`queue_length - 1`)
    /// - Memory usage per player. P2P sessions store `2 * queue_length` inputs
    ///   per player, so a peer at any delay this length allows fits (#894).
    ///   That holds only when every player peer uses the same `queue_length`,
    ///   so the handshake rejects a mismatch with
    ///   [`IncompatibleSessionReason::QueueLength`](crate::IncompatibleSessionReason::QueueLength)
    ///   (#912). Spectators do not compare it.
    ///
    /// At 60 FPS:
    /// - 32 frames = ~0.5 seconds
    /// - 64 frames = ~1.1 seconds
    /// - 128 frames (default) = ~2.1 seconds
    /// - 256 frames = ~4.3 seconds
    ///
    /// # Formal Specification Alignment
    /// - **TLA+**: `QUEUE_LENGTH` in `specs/tla/InputQueue.tla` (uses 3 for model checking)
    /// - **Kani**: `INPUT_QUEUE_LENGTH` in `src/input_queue.rs` (uses 7 for tractable verification)
    /// - **Z3**: `INPUT_QUEUE_LENGTH` in `tests/test_z3_verification.rs` (uses 128)
    /// - **formal-spec.md**: INV-4 (queue length bounds), INV-5 (index validity)
    /// - **spec-divergences.md**: Documents why different values are used
    ///
    /// Default: 128
    pub queue_length: usize,
}

impl Default for InputQueueConfig {
    fn default() -> Self {
        Self {
            queue_length: INPUT_QUEUE_LENGTH,
        }
    }
}

impl std::fmt::Display for InputQueueConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Destructure to ensure all fields are included when new fields are added.
        let Self { queue_length } = self;
        write!(f, "InputQueueConfig {{ queue_length: {} }}", queue_length)
    }
}

impl InputQueueConfig {
    /// Creates a new `InputQueueConfig` with default values.
    pub fn new() -> Self {
        Self::default()
    }

    /// Configuration for high-latency networks.
    ///
    /// Uses a larger queue (256 frames = ~4.3 seconds at 60 FPS) to allow
    /// for higher frame delays and longer rollback windows.
    pub fn high_latency() -> Self {
        Self { queue_length: 256 }
    }

    /// Configuration for minimal memory usage.
    ///
    /// Uses a smaller queue (32 frames = ~0.5 seconds at 60 FPS).
    /// Suitable for games with low latency requirements.
    pub fn minimal() -> Self {
        Self { queue_length: 32 }
    }

    /// Configuration for standard networks.
    ///
    /// Uses the default queue size (128 frames = ~2.1 seconds at 60 FPS).
    pub fn standard() -> Self {
        Self::default()
    }

    /// Returns the maximum allowed frame delay for this configuration.
    ///
    /// This is always `queue_length - 1` to ensure the circular buffer
    /// doesn't overflow when advancing the queue head.
    #[must_use]
    pub fn max_frame_delay(&self) -> usize {
        self.queue_length.saturating_sub(1)
    }

    /// Validates that the given frame delay is valid for this configuration.
    ///
    /// # Errors
    ///
    /// Returns a [`FortressError`] if `frame_delay >= queue_length`.
    pub fn validate_frame_delay(&self, frame_delay: usize) -> Result<(), FortressError> {
        if frame_delay >= self.queue_length {
            return Err(InvalidRequestKind::FrameDelayTooLarge {
                delay: frame_delay,
                max_delay: self.max_frame_delay(),
            }
            .into());
        }
        Ok(())
    }

    /// Validates the configuration itself.
    ///
    /// # Errors
    ///
    /// Returns a [`FortressError`] if `queue_length < 2`.
    pub fn validate(&self) -> Result<(), FortressError> {
        if self.queue_length < 2 {
            return Err(InvalidRequestKind::QueueLengthTooSmall {
                length: self.queue_length,
            }
            .into());
        }
        Ok(())
    }
}

/// Controls how game states are saved for rollback.
///
/// This enum replaces the boolean `sparse_saving` parameter for improved API clarity.
/// Using an enum makes the code self-documenting and prevents accidentally passing
/// the wrong boolean value.
///
/// # Choosing a Save Mode
///
/// - **`SaveMode::EveryFrame`** (default): Saves state every frame. Best when:
///   - State serialization is fast
///   - You want minimal rollback distance
///   - You have sufficient memory for frame history
///
/// - **`SaveMode::Sparse`**: Only saves the minimum confirmed frame as a rollback
///   anchor. With [`DesyncDetection::On`](crate::DesyncDetection::On), it also
///   requests a save at each scheduled checksum frame, used only for its
///   checksum and never loaded, so that peers compare the same frames. Best when:
///   - State serialization is expensive (complex game state)
///   - You want to minimize save overhead
///   - You can tolerate potentially longer rollbacks
///
/// # Example
///
/// ```
/// use fortress_rollback::{SessionBuilder, SaveMode, Config};
///
/// # struct MyConfig;
/// # impl Config for MyConfig {
/// #     type Input = u32;
/// #     type State = ();
/// #     type Address = std::net::SocketAddr;
/// # }
/// // For games with expensive state serialization
/// let builder = SessionBuilder::<MyConfig>::new()
///     .with_save_mode(SaveMode::Sparse);
///
/// // For games with fast state serialization (default)
/// let builder = SessionBuilder::<MyConfig>::new()
///     .with_save_mode(SaveMode::EveryFrame);
/// ```
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveMode {
    /// Save game state every frame.
    ///
    /// This is the default mode. It provides the shortest possible rollback distance
    /// since the most recent confirmed state is always available. However, it requires
    /// a save operation every frame, which may be expensive for complex game states.
    ///
    /// Use this mode when:
    /// - Your game state is small or fast to serialize
    /// - You want minimal rollback distance
    /// - You have sufficient memory for the frame history
    #[default]
    EveryFrame,

    /// Only save the minimum confirmed frame.
    ///
    /// In this mode, only the frame for which all inputs from all players are confirmed
    /// correct will be saved. This dramatically reduces the number of save operations
    /// but may result in longer rollbacks when predictions are incorrect.
    ///
    /// With [`DesyncDetection::On`](crate::DesyncDetection::On), the session also
    /// requests a save at each scheduled checksum frame, every `interval` frames,
    /// on every pass through it. Peers need these checksums so they can compare the
    /// same frames. Rollback never loads these saves, but handle them like any
    /// other `SaveGameState` request, storing the full state and a checksum, and
    /// always restore from the cell a `LoadGameState` names.
    ///
    /// Use this mode when:
    /// - Saving your game state is expensive (large or complex state)
    /// - Advancing the game state is relatively cheap
    /// - You can tolerate longer rollbacks in exchange for fewer saves
    Sparse,
}

impl std::fmt::Display for SaveMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EveryFrame => write!(f, "EveryFrame"),
            Self::Sparse => write!(f, "Sparse"),
        }
    }
}

/// Controls how a [`P2PSession`] reacts when a remote peer's
/// **automatic disconnect-timeout** fires.
///
/// This setting governs ONLY the automatic timeout path. Explicit calls to
/// [`P2PSession::disconnect_player`] always preserve the legacy halt-on-drop
/// semantics regardless of this setting; explicit calls to
/// [`P2PSession::remove_player`] always perform a graceful drop regardless
/// of this setting. See those methods for details.
///
/// Defaults to [`DisconnectBehavior::Halt`] for back-compat with the legacy
/// GGRS-style behavior. Set [`DisconnectBehavior::ContinueWithout`] via
/// [`crate::SessionBuilder::with_disconnect_behavior`] to enable graceful
/// peer drop on auto-timeout, where the session continues advancing for the
/// remaining peers after a drop.
///
/// # Configure the same behavior on every peer
///
/// All peers in a mesh should be built with the **same** `DisconnectBehavior`
/// (and use the same disconnect entry point — [`P2PSession::remove_player`]
/// for graceful drops, [`P2PSession::disconnect_player`] for legacy halt). The
/// setting is local to each session; mixing policies across peers gives an
/// asymmetric outcome where some survivors keep advancing
/// ([`Self::ContinueWithout`]) while others halt ([`Self::Halt`], which
/// transitions to [`crate::SessionState::Synchronizing`] and stops producing
/// confirmed frames). A halted peer is no longer a live participant, so this is
/// not a desync among the peers that remain live — but it is almost never the
/// intended configuration. (Under the `hot-join` feature this matters twice:
/// an N-peer mesh *rejoin* requires the surviving peers to agree on the
/// dropped slot's freeze and to acknowledge the reopen, so survivors that
/// disagree about who is live — exactly what mixed policies produce — are
/// also the configuration most likely to leave the slot un-rejoinable.
/// Configure every peer identically.)
///
/// # Example
///
/// ```
/// use fortress_rollback::{Config, DisconnectBehavior, SessionBuilder};
///
/// # struct MyConfig;
/// # impl Config for MyConfig {
/// #     type Input = u8;
/// #     type State = ();
/// #     type Address = std::net::SocketAddr;
/// # }
/// // Continue the session for remaining peers after a drop, freezing the
/// // dropped peer's input at their last confirmed value.
/// let builder = SessionBuilder::<MyConfig>::new()
///     .with_disconnect_behavior(DisconnectBehavior::ContinueWithout);
/// ```
///
/// [`P2PSession`]: crate::P2PSession
/// [`P2PSession::disconnect_player`]: crate::P2PSession::disconnect_player
/// [`P2PSession::remove_player`]: crate::P2PSession::remove_player
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisconnectBehavior {
    /// Halt the session: no further frames advance once any peer drops.
    ///
    /// This is the legacy behavior inherited from GGRS. It is the default for
    /// back-compat: existing applications that do not opt into
    /// [`Self::ContinueWithout`] continue to observe the same
    /// session-stops-on-drop semantics.
    #[default]
    Halt,
    /// Continue the session with the remaining peers.
    ///
    /// The dropped peer's input queue is frozen (it repeats their last
    /// confirmed input forever), and a [`crate::FortressEvent::PeerDropped`]
    /// event is emitted. Remaining peers keep advancing frames using the
    /// frozen input — the game layer decides how to handle the gameplay
    /// impact (AI takeover, pause, end the match, etc.).
    ///
    /// An automatic timeout requires another live remote endpoint as an
    /// independent certificate witness **and** a strict majority of the agreed
    /// membership to remain locally reachable. Without both, the session fails
    /// closed in [`crate::SessionState::Synchronizing`] and emits no
    /// `PeerDropped` event; split components must not certify complementary
    /// successor histories and resume them after the link heals. Explicit
    /// [`P2PSession::remove_player`] calls retain the application-directed
    /// one-survivor path.
    ///
    /// **Note:** this setting governs only the **automatic** disconnect-timeout
    /// path. The legacy [`P2PSession::disconnect_player`] retains its original
    /// non-graceful semantics regardless of this setting; for an explicit
    /// graceful drop, use [`P2PSession::remove_player`]. A disconnect learned
    /// only from another peer's connection-status gossip, with no committed
    /// certificate (for example after that peer's `disconnect_player`), fails
    /// the session closed under either setting: freezing the slot from gossip
    /// alone could confirm inputs that differ from those of a peer still
    /// receiving them (#1003).
    ///
    /// [`P2PSession::disconnect_player`]: crate::P2PSession::disconnect_player
    /// [`P2PSession::remove_player`]: crate::P2PSession::remove_player
    ContinueWithout,
}

impl std::fmt::Display for DisconnectBehavior {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Halt => write!(f, "Halt"),
            Self::ContinueWithout => write!(f, "ContinueWithout"),
        }
    }
}

// =============================================================================
// Unit Tests
// =============================================================================

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;

// =============================================================================
// Kani Formal Verification Proofs for InputQueueConfig
// =============================================================================
//
// These proofs formally verify the validation constraints for configurable constants.
// This completes the Phase 11 gap analysis by adding formal verification for:
// - InputQueueConfig.validate() - queue_length >= 2
// - InputQueueConfig.validate_frame_delay() - frame_delay < queue_length
// - InputQueueConfig.max_frame_delay() - derivation is correct
//
// The proofs verify these constraints hold for ANY valid configuration within
// Kani's symbolic execution bounds.
#[cfg(kani)]
// Syntax-only cargo-mutants skip marker; Kani owns this cfg-disabled proof module.
#[cfg_attr(any(), mutants::skip)]
mod kani_config_proofs;
