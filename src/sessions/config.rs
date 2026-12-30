//! Configuration types for sessions.
//!
//! | Type | Configures | Presets |
//! | --- | --- | --- |
//! | `SyncConfig` | Sync handshake, retries, keepalives | `lan()`, `mobile()`, `competitive()`, ... |
//! | `ProtocolConfig` | Protocol buffers and warnings | `competitive()`, `mobile()`, `debug()`, ... |
//! | `SpectatorConfig` | Spectator buffer and catch-up | `fast_paced()`, `broadcast()`, ... |
//! | `InputQueueConfig` | Input queue length | `high_latency()`, `minimal()` |
//! | `SaveMode` | Which frames are saved | |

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

/// A function that returns the current [`Instant`].
///
/// Set as [`ProtocolConfig::clock`], it replaces [`Instant::now()`], so that tests and simulations
/// control the time.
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

/// Configuration of the sync handshake, retries and keepalives.
///
/// The defaults suit networks with less than 15% packet loss and less than 100 ms RTT. New fields
/// may be added, so build it with `..SyncConfig::default()`.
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
    /// Sync round trips needed before the connection counts as synchronized. More give more
    /// confidence but take longer.
    ///
    /// Default: 5
    pub num_sync_packets: u32,

    /// How long to wait for a sync reply before sending another request.
    ///
    /// Default: 200 ms
    pub sync_retry_interval: Duration,

    /// After this time without synchronizing, a `SyncTimeout` event is emitted once. The endpoint
    /// keeps trying. With `None` there is no event.
    ///
    /// Default: `Some` of 20 s
    pub sync_timeout: Option<Duration>,

    /// Unacknowledged inputs are sent again after this time without new input from the peer.
    ///
    /// Default: 200 ms
    pub running_retry_interval: Duration,

    /// A keepalive is sent after this time without sending anything, so that an idle link does not
    /// time out.
    ///
    /// Default: 200 ms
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
        // Destructured so that a new field cannot be forgotten.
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
    /// Returns the default configuration.
    pub fn new() -> Self {
        Self::default()
    }

    /// Checks the configuration. Network sessions call this when they start.
    ///
    /// There is no upper limit. A duration beyond the range of the clock never elapses.
    ///
    /// # Errors
    /// - Returns [`InvalidRequestKind::ConfigValueOutOfRange`] if
    ///   [`num_sync_packets`](Self::num_sync_packets) is zero.
    /// - Returns [`InvalidRequestKind::DurationConfigOutOfRange`] if an interval or the timeout is
    ///   shorter than 1 ms.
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

    /// Preset for high-latency networks (100-200 ms RTT): longer intervals, so fewer needless
    /// retries.
    pub fn high_latency() -> Self {
        Self {
            num_sync_packets: 5,
            sync_retry_interval: Duration::from_millis(400),
            sync_timeout: Some(Duration::from_secs(10)),
            running_retry_interval: Duration::from_millis(400),
            keepalive_interval: Duration::from_millis(400),
        }
    }

    /// Preset for lossy networks (5-15% packet loss in one direction): more sync round trips.
    ///
    /// Loss in both directions adds up, because a round trip needs both packets: 10% each way loses
    /// about 19% of round trips, 20% about 36%. Above 20% each way, consider [`Self::mobile()`].
    pub fn lossy() -> Self {
        Self {
            num_sync_packets: 8,
            sync_retry_interval: Duration::from_millis(200),
            sync_timeout: Some(Duration::from_secs(10)),
            running_retry_interval: Duration::from_millis(200),
            keepalive_interval: Duration::from_millis(200),
        }
    }

    /// Preset for a local network: short intervals and few round trips, to connect fast.
    pub fn lan() -> Self {
        Self {
            num_sync_packets: 3,
            sync_retry_interval: Duration::from_millis(100),
            sync_timeout: Some(Duration::from_secs(5)),
            running_retry_interval: Duration::from_millis(100),
            keepalive_interval: Duration::from_millis(100),
        }
    }

    /// Preset for mobile networks: jitter of 50-150 ms, RTT of 60-200 ms, 5-20% loss, and handoffs
    /// between WiFi and cellular.
    pub fn mobile() -> Self {
        Self {
            num_sync_packets: 10,
            sync_retry_interval: Duration::from_millis(350),
            sync_timeout: Some(Duration::from_secs(15)),
            running_retry_interval: Duration::from_millis(350),
            keepalive_interval: Duration::from_millis(300),
        }
    }

    /// Preset for competitive play on good networks: connects fast, and reports a bad network
    /// early.
    pub fn competitive() -> Self {
        Self {
            num_sync_packets: 4,
            sync_retry_interval: Duration::from_millis(100),
            sync_timeout: Some(Duration::from_secs(3)),
            running_retry_interval: Duration::from_millis(100),
            keepalive_interval: Duration::from_millis(100),
        }
    }

    /// Preset for **testing** with heavy loss (over 15%, or bursts of 8 packets and more).
    ///
    /// Not for production: it reports a failed connection only after 30 s.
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
            num_sync_packets: 20,
            sync_retry_interval: Duration::from_millis(250),
            sync_timeout: Some(Duration::from_secs(30)),
            running_retry_interval: Duration::from_millis(250),
            keepalive_interval: Duration::from_millis(200),
        }
    }

    /// Preset for automated **testing** under the worst simulated conditions (over 25% loss,
    /// repeated bursts, slow CI machines).
    ///
    /// Not for production: it reports a failed connection only after 60 s.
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
            num_sync_packets: 40,
            sync_retry_interval: Duration::from_millis(150),
            sync_timeout: Some(Duration::from_secs(60)),
            running_retry_interval: Duration::from_millis(150),
            keepalive_interval: Duration::from_millis(150),
        }
    }
}

/// Configuration of protocol timing, buffers and warnings.
///
/// The defaults suit most games. New fields may be added, so build it with
/// `..ProtocolConfig::default()`.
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
    /// Interval between quality reports, the small packets that measure the RTT.
    ///
    /// Default: 200 ms
    pub quality_report_interval: Duration,

    /// How long a disconnected endpoint waits before it shuts down and ignores every message.
    ///
    /// Default: 5 s
    pub shutdown_delay: Duration,

    /// How many checksums to keep for desync detection: this many of our own, and this many from
    /// each peer. More find older desyncs but use more memory.
    ///
    /// Our own are kept by schedule, whether or not a peer compared them. A frame saved without a
    /// checksum leaves a gap.
    ///
    /// Default: 32
    pub max_checksum_history: usize,

    /// How many unacknowledged input frames to keep per peer. A peer that reaches the limit is
    /// disconnected. It also limits how many frames one received packet may hold, so it must not
    /// exceed [`ProtocolConfig::MAX_PENDING_OUTPUT_LIMIT`].
    ///
    /// Every player peer must use the same value. The handshake rejects a mismatch with
    /// [`IncompatibleSessionReason::PendingOutputLimit`](crate::IncompatibleSessionReason::PendingOutputLimit)
    /// (#1044), because a receiver may delay an acknowledgement until half of its own limit is
    /// outstanding.
    ///
    /// With hot-join, keep it above twice the prediction window plus the input delay. A peer may
    /// have to queue that whole window for a joiner at once, and if it does not fit, the join ends.
    ///
    /// A spectator link does not compare it. Give a spectator at least its host's value: with a
    /// smaller one it cannot decode a backlog that the host may send, and the host drops it at the
    /// host's limit.
    ///
    /// Received inputs that the sender can still refer to are kept up to this limit too. A
    /// spectator's link to its host always keeps that many. A link between players keeps about one
    /// round trip of them, but at least the history that
    /// [`input_history_multiplier`](Self::input_history_multiplier) sets.
    ///
    /// Default: 256, also in every preset, so that peers on different presets can play together
    /// (#1173).
    pub pending_output_limit: usize,

    /// A warning is reported once, when more sync requests than this were sent. Successful requests
    /// count too, so keep it above `SyncConfig::num_sync_packets`. With the default 5 round trips,
    /// 10 means that about half failed.
    ///
    /// Default: 10
    pub sync_retry_warning_threshold: u32,

    /// A warning is reported once, if a sync request is still sent after this many milliseconds.
    ///
    /// Default: 3000
    pub sync_duration_warning_ms: u128,

    /// Received inputs are kept for at least `input_history_multiplier * max_prediction` frames
    /// behind the newest one. Inputs that the sender can still refer to are kept too, up to
    /// [`pending_output_limit`](Self::pending_output_limit). So a larger value rarely helps, also on
    /// a long link.
    ///
    /// Default: 2
    pub input_history_multiplier: usize,

    /// Seed for the protocol's random numbers: connection IDs, sync tokens and the secrets behind
    /// [`FortressEvent::InputMismatch`](crate::FortressEvent::InputMismatch).
    ///
    /// With a seed they are reproducible, for tests, replays and debugging. Without one they are
    /// unpredictable, which makes a connection harder to spoof. A player who knows the seed can
    /// send different inputs without being noticed, so set none in a match between strangers.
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
    /// Default: `None`
    pub protocol_rng_seed: Option<u64>,

    /// Replaces [`Instant::now()`] for every protocol timer, so that tests and simulations control
    /// the time.
    ///
    /// A session call that drives its endpoints, such as `add_local_input`, `advance_frame` or
    /// `poll_remote_clients`, reads the clock at most once, and all its endpoints share the
    /// reading. So a clock that moves on each read moves once per call. A session driven from a
    /// callback inside another session's call on the same clock shares that reading. A
    /// [`ChaosSocket`](crate::ChaosSocket) given the same clock reads it separately.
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
    /// Default: `None`
    pub clock: Option<ClockFn>,
}

/// Compares every field. A [`ClockFn`] cannot be compared, so only whether a clock is set counts.
impl PartialEq for ProtocolConfig {
    fn eq(&self, other: &Self) -> bool {
        // Destructured so that a new field cannot be forgotten.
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
        // Destructured so that a new field cannot be forgotten.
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

/// [`ProtocolConfig::pending_output_limit`] of the default and of every preset. The handshake
/// compares it, so a preset with its own value could not play with the others (#1173).
const PRESET_PENDING_OUTPUT_LIMIT: usize = 256;

impl Default for ProtocolConfig {
    fn default() -> Self {
        Self {
            quality_report_interval: Duration::from_millis(200),
            shutdown_delay: Duration::from_secs(5),
            max_checksum_history: 32,
            pending_output_limit: PRESET_PENDING_OUTPUT_LIMIT,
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
        // Destructured so that a new field cannot be forgotten.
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
    /// The largest allowed [`ProtocolConfig::pending_output_limit`]: as many frames as the decoder
    /// accepts in one packet, so a valid sender never sends a batch that the receiver must reject.
    pub const MAX_PENDING_OUTPUT_LIMIT: usize =
        crate::network::compression::MAX_DELTA_DECODED_FRAMES;

    /// Returns the default configuration.
    pub fn new() -> Self {
        Self::default()
    }

    /// Preset for competitive and LAN play: more frequent quality reports and a shorter shutdown.
    pub fn competitive() -> Self {
        Self {
            quality_report_interval: Duration::from_millis(100),
            shutdown_delay: Duration::from_secs(3),
            max_checksum_history: 32,
            pending_output_limit: PRESET_PENDING_OUTPUT_LIMIT,
            sync_retry_warning_threshold: 10,
            sync_duration_warning_ms: 2000,
            input_history_multiplier: 2,
            protocol_rng_seed: None,
            clock: None,
        }
    }

    /// Preset for high-latency connections: rarer quality reports, and warnings only for much
    /// slower handshakes.
    pub fn high_latency() -> Self {
        Self {
            quality_report_interval: Duration::from_millis(400),
            shutdown_delay: Duration::from_secs(10),
            max_checksum_history: 64,
            pending_output_limit: PRESET_PENDING_OUTPUT_LIMIT,
            sync_retry_warning_threshold: 20,
            sync_duration_warning_ms: 10000,
            input_history_multiplier: 3,
            protocol_rng_seed: None,
            clock: None,
        }
    }

    /// Preset for debugging: early warnings, a long history and a long shutdown.
    pub fn debug() -> Self {
        Self {
            quality_report_interval: Duration::from_millis(500),
            shutdown_delay: Duration::from_secs(30),
            max_checksum_history: 128,
            pending_output_limit: PRESET_PENDING_OUTPUT_LIMIT,
            sync_retry_warning_threshold: 5,
            sync_duration_warning_ms: 1000,
            input_history_multiplier: 4,
            protocol_rng_seed: None,
            clock: None,
        }
    }

    /// Preset for mobile networks: rare quality reports, more history, and warnings only for much
    /// slower handshakes.
    pub fn mobile() -> Self {
        Self {
            quality_report_interval: Duration::from_millis(350),
            shutdown_delay: Duration::from_secs(15),
            max_checksum_history: 64,
            pending_output_limit: PRESET_PENDING_OUTPUT_LIMIT,
            sync_retry_warning_threshold: 25,
            sync_duration_warning_ms: 12000,
            input_history_multiplier: 3,
            protocol_rng_seed: None,
            clock: None,
        }
    }

    /// The default configuration with a seed for the protocol's random numbers, for tests, replays
    /// and debugging.
    ///
    /// To control the time too, set [`clock`](Self::clock).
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

    /// Checks the configuration. Network sessions call this when they start.
    ///
    /// # Errors
    /// Returns a [`FortressError`] if a duration is shorter than 1 ms, a count or threshold is
    /// zero, or [`pending_output_limit`](Self::pending_output_limit) exceeds
    /// [`Self::MAX_PENDING_OUTPUT_LIMIT`].
    pub fn validate(&self) -> Result<(), FortressError> {
        if self.quality_report_interval < Duration::from_millis(1) {
            return Err(InvalidRequestKind::DurationConfigOutOfRange {
                field: "quality_report_interval",
                min_ms: 1,
                max_ms: u64::MAX,
                actual_ms: self.quality_report_interval.as_millis() as u64,
            }
            .into());
        }

        if self.shutdown_delay < Duration::from_millis(1) {
            return Err(InvalidRequestKind::DurationConfigOutOfRange {
                field: "shutdown_delay",
                min_ms: 1,
                max_ms: u64::MAX,
                actual_ms: self.shutdown_delay.as_millis() as u64,
            }
            .into());
        }

        if self.max_checksum_history < 1 {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "max_checksum_history",
                min: 1,
                max: u64::MAX,
                actual: self.max_checksum_history as u64,
            }
            .into());
        }

        if !(1..=Self::MAX_PENDING_OUTPUT_LIMIT).contains(&self.pending_output_limit) {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "pending_output_limit",
                min: 1,
                max: Self::MAX_PENDING_OUTPUT_LIMIT as u64,
                actual: self.pending_output_limit as u64,
            }
            .into());
        }

        if self.sync_retry_warning_threshold < 1 {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "sync_retry_warning_threshold",
                min: 1,
                max: u64::MAX,
                actual: self.sync_retry_warning_threshold as u64,
            }
            .into());
        }

        if self.sync_duration_warning_ms < 1 {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "sync_duration_warning_ms",
                min: 1,
                max: u64::MAX,
                actual: self.sync_duration_warning_ms as u64,
            }
            .into());
        }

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

/// Configuration of a spectator session: its buffer, stream delay, catch-up and rewind.
///
/// New fields may be added, so build it with `..SpectatorConfig::default()`.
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
    /// How many frames of input to buffer, at least 1. More tolerates more jitter but uses more
    /// memory.
    ///
    /// A spectator with several hosts drops a host that runs more than this many frames past the
    /// last resolved frame. To follow another host after the first one times out, make it larger
    /// than the frames played during a disconnect timeout plus `stream_delay`.
    ///
    /// A session whose buffers cannot be allocated fails to start with an error.
    ///
    /// Default: 60 (1 second at 60 FPS)
    pub buffer_size: usize,

    /// How many frames each `advance_frame` plays while playback is more than `max_frames_behind`
    /// behind.
    ///
    /// More catches up faster but may stutter. With `0`, `advance_frame` returns no requests while
    /// playback is that far behind. Once every host has left, it still plays the buffered frames,
    /// one per call, and then returns [`FortressError::SpectatorStreamEnded`].
    ///
    /// Default: 1
    pub catchup_speed: usize,

    /// Catch-up starts when playback is more than this many frames behind the newest frame that
    /// `stream_delay` allows.
    ///
    /// Default: 10
    pub max_frames_behind: usize,

    /// How many frames to hold playback back from the newest received one, for example so that
    /// players cannot use a broadcast to spy on each other. Must be less than
    /// [`buffer_size`](Self::buffer_size).
    ///
    /// Default: 0
    pub stream_delay: usize,

    /// Whether to save the state of every frame, so that [`seek_to_frame`] can go to a frame that
    /// is still buffered. Each advance then comes with a [`SaveGameState`] request. Without it,
    /// [`seek_to_frame`] returns an error.
    ///
    /// Default: `false`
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
        // Destructured so that a new field cannot be forgotten.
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
    /// Returns the default configuration.
    pub fn new() -> Self {
        Self::default()
    }

    /// Checks the configuration. Spectator sessions call this when they start.
    ///
    /// # Errors
    /// Returns a [`FortressError`] if [`buffer_size`](Self::buffer_size) is `0`, or if
    /// [`stream_delay`](Self::stream_delay) is not less than it.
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

    /// Preset for fast-paced games: a larger buffer and faster catch-up.
    pub fn fast_paced() -> Self {
        Self {
            buffer_size: 90,
            catchup_speed: 2,
            max_frames_behind: 15,
            stream_delay: 0,
            enable_rewind: false,
        }
    }

    /// Preset for slow connections: a larger buffer, and catch-up starts later.
    pub fn slow_connection() -> Self {
        Self {
            buffer_size: 120,
            catchup_speed: 1,
            max_frames_behind: 20,
            stream_delay: 0,
            enable_rewind: false,
        }
    }

    /// Preset for local viewing: a small buffer, and catch-up starts early.
    pub fn local() -> Self {
        Self {
            buffer_size: 30,
            catchup_speed: 2,
            max_frames_behind: 5,
            stream_delay: 0,
            enable_rewind: false,
        }
    }

    /// Preset for broadcasts and replay viewers: a buffer of 3 seconds at 60 FPS, and catch-up
    /// starts late, so playback stays smooth.
    pub fn broadcast() -> Self {
        Self {
            buffer_size: 180,
            catchup_speed: 1,
            max_frames_behind: 30,
            stream_delay: 0,
            enable_rewind: false,
        }
    }

    /// Preset for mobile networks: a buffer of 2 seconds at 60 FPS, and catch-up starts late.
    pub fn mobile() -> Self {
        Self {
            buffer_size: 120,
            catchup_speed: 1,
            max_frames_behind: 25,
            stream_delay: 0,
            enable_rewind: false,
        }
    }
}

/// Configuration of the input queues.
///
/// New fields may be added, so build it with `..InputQueueConfig::default()`.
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
    /// How many frames of input each player's queue can span, at least 2. At 60 FPS, 128 frames are
    /// about 2.1 seconds.
    ///
    /// The prediction window plus the input delay must be less than this. With three or more
    /// machines the window counts twice. A longer queue allows
    /// more of both but uses more memory. A session whose queues cannot be allocated fails to start
    /// with an error.
    ///
    /// Every player peer must use the same value. The handshake rejects a mismatch with
    /// [`IncompatibleSessionReason::QueueLength`](crate::IncompatibleSessionReason::QueueLength)
    /// (#912), because a P2P session stores `2 * queue_length` inputs per player, which fits a peer
    /// at any allowed delay only if the lengths match (#894). Spectators do not compare it.
    ///
    /// The formal models use other values; see `docs/specs/spec-divergences.md`.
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
        // Destructured so that a new field cannot be forgotten.
        let Self { queue_length } = self;
        write!(f, "InputQueueConfig {{ queue_length: {} }}", queue_length)
    }
}

impl InputQueueConfig {
    /// Returns the default configuration.
    pub fn new() -> Self {
        Self::default()
    }

    /// Preset with a queue of 256 frames, for longer input delays and prediction windows. Every
    /// player peer needs the same queue length.
    pub fn high_latency() -> Self {
        Self { queue_length: 256 }
    }

    /// Preset with a queue of 32 frames, to save memory. Every player peer needs the same queue
    /// length.
    pub fn minimal() -> Self {
        Self { queue_length: 32 }
    }

    /// The default queue of 128 frames.
    pub fn standard() -> Self {
        Self::default()
    }

    /// Returns the largest input delay this queue allows: `queue_length - 1`. A session also counts
    /// the prediction window against that limit, twice with three or more machines.
    #[must_use]
    pub fn max_frame_delay(&self) -> usize {
        self.queue_length.saturating_sub(1)
    }

    /// Checks an input delay against [`Self::max_frame_delay`].
    ///
    /// # Errors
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

    /// Checks the configuration. P2P and sync-test sessions call this when they start.
    ///
    /// # Errors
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

/// Which frames a session saves for rollback. In lockstep (a prediction window of 0) it saves none
/// for rollback in either mode.
///
/// Use [`Self::EveryFrame`] unless saving your state is expensive compared with advancing it.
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
    /// Saves every frame. A rollback goes back only to the first wrong frame, at the cost of a save
    /// per frame. This is the default.
    #[default]
    EveryFrame,

    /// Saves a confirmed frame only when the last saved one is about to leave the prediction
    /// window, or during a rollback. So there are fewer saves but longer rollbacks.
    ///
    /// With [`DesyncDetection::On`](crate::DesyncDetection::On), the session also asks for a save
    /// at each scheduled checksum frame, on every pass through it, so that peers compare the same
    /// frames. Rollback never loads these. Still handle them like any other `SaveGameState`
    /// request, with the full state and a checksum, and always restore from the cell that
    /// `LoadGameState` names.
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

/// What a [`P2PSession`] does when a peer times out or says goodbye. A peer that reaches
/// [`ProtocolConfig::pending_output_limit`] counts as timed out.
///
/// This session's own calls do not depend on it: [`P2PSession::remove_player`] always asks the
/// peers to drop the player and go on, and [`P2PSession::halt_and_disconnect`] of a remote player
/// always ends the session that calls it.
///
/// **Use the same behavior on every peer.** Each session applies its own, so with a mix some peers
/// go on while others halt. With hot-join, such a mix can also keep a dropped player from
/// rejoining, because the survivors must agree on the slot.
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
/// [`P2PSession::halt_and_disconnect`]: crate::P2PSession::halt_and_disconnect
/// [`P2PSession::remove_player`]: crate::P2PSession::remove_player
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisconnectBehavior {
    /// End the session: no frame advances after a peer times out or says goodbye. This is the
    /// default, as in GGRS.
    #[default]
    Halt,
    /// Go on without the peer. Its input repeats the last confirmed one, and a
    /// [`crate::FortressEvent::PeerDropped`] event tells the game, which decides what that means
    /// (an AI takes over, the match ends, and so on).
    ///
    /// After a timeout, this needs another live remote peer **and** a strict majority of the
    /// members still reachable, the lost peer counted as a member. Otherwise the session fails
    /// closed: it goes to [`crate::SessionState::Synchronizing`] and emits no `PeerDropped`, so
    /// that the two sides of a split cannot both go on. A goodbye and [`P2PSession::remove_player`]
    /// skip that check, so in a two-player session the remaining player can go on alone. With three
    /// or more members, the removal itself still needs a strict majority to agree, or the session
    /// fails closed.
    ///
    /// The session also fails closed if two other peers report a removal that it took no part in.
    /// The word of one peer is not enough: it is ignored while the named player is still heard
    /// (#1283). Under [`Self::Halt`], one report is enough.
    ///
    /// [`P2PSession::halt_and_disconnect`]: crate::P2PSession::halt_and_disconnect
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

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;

#[cfg(kani)]
mod kani_config_proofs;
