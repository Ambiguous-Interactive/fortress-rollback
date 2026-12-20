use crate::error::allocation_failed;
use crate::report_violation;
use crate::telemetry::{ViolationKind, ViolationSeverity};
use crate::{FortressError, Frame};

/// Default window size for time synchronization frame advantage calculation.
const DEFAULT_FRAME_WINDOW_SIZE: usize = 30;

/// Configuration for time synchronization behavior.
///
/// The time sync system tracks local and remote frame advantages over a
/// sliding window to calculate how fast/slow this peer should run relative
/// to the other peer(s).
///
/// # Example
///
/// ```
/// use fortress_rollback::TimeSyncConfig;
///
/// // For more responsive sync (may cause more fluctuation)
/// let responsive_config = TimeSyncConfig {
///     window_size: 15,
///     ..TimeSyncConfig::default()
/// };
///
/// // For smoother sync (slower to adapt to changes)
/// let smooth_config = TimeSyncConfig {
///     window_size: 60,
///     ..TimeSyncConfig::default()
/// };
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use = "TimeSyncConfig has no effect unless passed to SessionBuilder::with_time_sync_config()"]
pub struct TimeSyncConfig {
    /// The number of frames to average when calculating frame advantage.
    /// A larger window provides a more stable (less jittery) sync but
    /// is slower to react to network changes. A smaller window reacts
    /// faster but may cause more fluctuation in game speed.
    ///
    /// Default: 30 frames (0.5 seconds at 60 FPS)
    pub window_size: usize,
}

impl Default for TimeSyncConfig {
    fn default() -> Self {
        Self {
            window_size: DEFAULT_FRAME_WINDOW_SIZE,
        }
    }
}

impl std::fmt::Display for TimeSyncConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Destructure to ensure all fields are included when new fields are added.
        let Self { window_size } = self;
        write!(f, "TimeSyncConfig {{ window_size: {} }}", window_size)
    }
}

impl TimeSyncConfig {
    /// Creates a new `TimeSyncConfig` with default values.
    pub fn new() -> Self {
        Self::default()
    }

    /// Configuration preset for responsive synchronization.
    ///
    /// Uses a smaller window to react quickly to network changes,
    /// at the cost of potentially more fluctuation in game speed.
    pub fn responsive() -> Self {
        Self { window_size: 15 }
    }

    /// Configuration preset for smooth synchronization.
    ///
    /// Uses a larger window to provide stable, smooth synchronization,
    /// at the cost of slower adaptation to network changes.
    pub fn smooth() -> Self {
        Self { window_size: 60 }
    }

    /// Configuration preset for LAN play.
    ///
    /// Uses a small window since LAN connections are typically stable.
    pub fn lan() -> Self {
        Self { window_size: 10 }
    }

    /// Configuration preset for mobile/cellular networks.
    ///
    /// Uses a very large window to smooth out the high jitter and
    /// variability typical of mobile connections. This prevents
    /// constant speed adjustments that would feel jarring to players.
    ///
    /// Trade-off: Slower adaptation to actual network condition changes,
    /// but much smoother gameplay during normal mobile network variance.
    pub fn mobile() -> Self {
        Self { window_size: 90 }
    }

    /// Configuration preset for competitive/esports scenarios.
    ///
    /// Uses a smaller window for faster adaptation to network changes,
    /// prioritizing accurate sync over smooth speed transitions.
    /// Assumes good, stable network conditions.
    pub fn competitive() -> Self {
        Self { window_size: 20 }
    }
}

/// Handles time synchronization between peers.
///
/// TimeSync tracks frame advantage differentials between local and remote peers,
/// using a rolling window average to smooth out network jitter.
///
/// # Note
///
/// This type is re-exported in [`__internal`](crate::__internal) for testing and fuzzing.
/// It is not part of the stable public API.
#[derive(Debug)]
pub struct TimeSync {
    local: Vec<i32>,
    remote: Vec<i32>,
    local_sum: i128,
    remote_sum: i128,
    window_size: usize,
}

impl Default for TimeSync {
    fn default() -> Self {
        Self::with_config(TimeSyncConfig::default())
    }
}

impl TimeSync {
    /// Creates a new TimeSync with default configuration.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new TimeSync with the given configuration.
    #[must_use]
    pub fn with_config(config: TimeSyncConfig) -> Self {
        match Self::try_with_config(config) {
            Ok(time_sync) => time_sync,
            Err(error) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::FrameSync,
                    "TimeSync allocation failed for config {}: {}. Falling back to a one-frame window.",
                    config,
                    error
                );
                Self {
                    local: vec![0; 1],
                    remote: vec![0; 1],
                    local_sum: 0,
                    remote_sum: 0,
                    window_size: 1,
                }
            },
        }
    }

    /// Creates a new `TimeSync`, returning an error if the requested buffers
    /// cannot be reserved.
    pub(crate) fn try_with_config(config: TimeSyncConfig) -> Result<Self, FortressError> {
        let window_size = config.window_size.max(1);
        let mut local = Vec::new();
        local
            .try_reserve_exact(window_size)
            .map_err(|_err| allocation_failed("time_sync.local", window_size))?;
        local.extend(std::iter::repeat_n(0, window_size));

        let mut remote = Vec::new();
        remote
            .try_reserve_exact(window_size)
            .map_err(|_err| allocation_failed("time_sync.remote", window_size))?;
        remote.extend(std::iter::repeat_n(0, window_size));

        Ok(Self {
            local,
            remote,
            local_sum: 0,
            remote_sum: 0,
            window_size,
        })
    }

    /// Advances the time sync state for a frame.
    pub fn advance_frame(&mut self, frame: Frame, local_adv: i32, remote_adv: i32) {
        // Handle NULL or negative frames gracefully - this can happen if input serialization
        // fails (returns Frame::NULL), or in edge cases during initialization.
        // We skip the update rather than panic on invalid array index.
        if frame.is_null() || frame.as_i32() < 0 {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::FrameSync,
                "TimeSync::advance_frame called with invalid frame {:?}, skipping update",
                frame
            );
            return;
        }
        let index = frame.as_i32() as usize % self.window_size;
        if let Some(local_slot) = self.local.get_mut(index) {
            self.local_sum += i128::from(local_adv) - i128::from(*local_slot);
            *local_slot = local_adv;
        }
        if let Some(remote_slot) = self.remote.get_mut(index) {
            self.remote_sum += i128::from(remote_adv) - i128::from(*remote_slot);
            *remote_slot = remote_adv;
        }
    }

    /// Calculates the average frame advantage between local and remote peers.
    ///
    /// Uses integer-only arithmetic for determinism across platforms.
    /// The formula `(remote_sum - local_sum) / (2 * count)` is mathematically
    /// equivalent to `((remote_avg - local_avg) / 2)` but avoids floating-point
    /// operations that could produce different results due to compiler optimizations,
    /// FPU rounding modes, or platform-specific implementations.
    #[must_use]
    pub fn average_frame_advantage(&self) -> i32 {
        // `usize` is at most 64 bits on supported Rust targets, so this conversion
        // cannot fail. Keep the fallback defensive for hypothetical wider targets.
        let count = i128::try_from(self.local.len()).unwrap_or(i128::MAX / 2);

        // Integer division: (remote_sum - local_sum) / (2 * count)
        // This avoids floating-point non-determinism while producing equivalent results.
        let average = (self.remote_sum - self.local_sum) / (2 * count);
        i32::try_from(average).unwrap_or(if average.is_negative() {
            i32::MIN
        } else {
            i32::MAX
        })
    }

    /// Test-only: deterministically seeds the rolling window so that
    /// [`average_frame_advantage`](Self::average_frame_advantage) returns exactly
    /// `target`.
    ///
    /// Fills every remote slot with `2 * target` and every local slot with `0`,
    /// so the average reduces to `(remote_sum - local_sum) / (2 * count)`
    /// `= (2 * target * count) / (2 * count) = target`. This lets session-level
    /// tests pin a known frame advantage without running a full sync handshake.
    #[cfg(test)]
    pub(crate) fn seed_average_for_tests(&mut self, target: i32) {
        let doubled = target.saturating_mul(2);
        self.remote.fill(doubled);
        self.local.fill(0);
        let count = i128::try_from(self.remote.len()).unwrap_or(i128::MAX);
        self.remote_sum = i128::from(doubled) * count;
        self.local_sum = 0;
    }
}

// #########
// # TESTS #
// #########

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod sync_layer_tests;

// =============================================================================
// Property-Based Tests
//
// These tests use proptest to verify invariants hold under random inputs.
// They are critical for ensuring the TimeSync implementation handles all
// edge cases correctly.
// =============================================================================

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod property_tests;

// =============================================================================
// Kani Formal Verification Proofs
//
// These proofs use Kani (https://model-checking.github.io/kani/) to formally
// verify safety properties of the TimeSync implementation. They prove:
//
// 1. No integer overflow in sum/average calculations
// 2. Window index is always in bounds
// 3. Division by zero is impossible
//
// Run with: cargo kani --tests
// =============================================================================

#[cfg(kani)]
// Syntax-only cargo-mutants skip marker; Kani owns this cfg-disabled proof module.
#[cfg_attr(any(), mutants::skip)]
mod kani_proofs;
