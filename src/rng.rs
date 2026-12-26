//! Internal random number generator implementation based on PCG32.
//!
//! This module provides a minimal, high-quality PRNG that replaces the `rand` crate
//! dependency. Only seeding reaches outside it: `SeedableRng::from_entropy` reads OS
//! randomness through `getrandom`.
//!
//! # PCG32 Algorithm
//!
//! PCG (Permuted Congruential Generator) is a family of simple fast space-efficient
//! statistically good algorithms for random number generation. PCG32 specifically:
//! - Has 64 bits of state, producing 32-bit output
//! - Period of 2^64
//! - Passes TestU01 statistical tests
//! - Is fast and simple to implement
//!
//! Reference: <https://www.pcg-random.org/>
//!
//! # Usage
//!
//! ```rust
//! use fortress_rollback::rng::{Pcg32, Rng, SeedableRng, random};
//!
//! // Global random (thread-local)
//! let value: u32 = random();
//!
//! // Seeded RNG for deterministic behavior
//! let mut rng = Pcg32::seed_from_u64(12345);
//! let value = rng.gen_range(0..100);
//! ```

use crate::{
    report_violation,
    telemetry::{ViolationKind, ViolationSeverity},
};
use std::cell::RefCell;

/// PCG32 random number generator.
///
/// A minimal implementation of the PCG-XSH-RR variant with 64-bit state.
/// Suitable for game development and testing, but NOT cryptographically secure.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Pcg32 {
    state: u64,
    inc: u64,
}

/// Default increment for single-stream PCG32.
/// This is a standard value from the PCG paper.
const PCG_DEFAULT_INCREMENT: u64 = 1442695040888963407;

/// Multiplier constant for the LCG step.
/// This is the standard multiplier for 64-bit state PCG.
const PCG_MULTIPLIER: u64 = 6364136223846793005;

impl Pcg32 {
    /// Creates a new PCG32 generator with the given state and stream.
    ///
    /// The stream (increment) allows for multiple independent sequences.
    /// The increment must be odd; if even, it will be made odd by OR-ing with 1.
    #[must_use]
    pub const fn new(state: u64, stream: u64) -> Self {
        // The increment must be odd
        let inc = (stream << 1) | 1;
        // Initialize state to 0, then advance once, then add the initial state
        // This is the standard PCG seeding procedure
        let mut pcg = Self { state: 0, inc };
        // Can't call non-const fn in const context, so we inline the step
        pcg.state = pcg.state.wrapping_mul(PCG_MULTIPLIER).wrapping_add(pcg.inc);
        pcg.state = pcg.state.wrapping_add(state);
        pcg.state = pcg.state.wrapping_mul(PCG_MULTIPLIER).wrapping_add(pcg.inc);
        pcg
    }

    /// Generates the next 32-bit random value.
    #[inline]
    #[must_use]
    pub fn next_u32(&mut self) -> u32 {
        let old_state = self.state;
        // Advance internal state
        self.state = old_state
            .wrapping_mul(PCG_MULTIPLIER)
            .wrapping_add(self.inc);
        // Calculate output using XSH-RR (xor-shift, random rotate)
        let xorshifted = (((old_state >> 18) ^ old_state) >> 27) as u32;
        let rot = (old_state >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    /// Generates the next 64-bit random value by combining two 32-bit values.
    #[inline]
    #[must_use]
    pub fn next_u64(&mut self) -> u64 {
        let high = u64::from(self.next_u32());
        let low = u64::from(self.next_u32());
        (high << 32) | low
    }
}

/// Trait for seeding random number generators.
///
/// Provides a simple interface for creating deterministic RNG instances.
pub trait SeedableRng: Sized {
    /// Creates a new RNG seeded from a 64-bit value.
    ///
    /// Different seeds produce different (statistically independent) sequences.
    #[must_use]
    fn seed_from_u64(seed: u64) -> Self;

    /// Creates a new RNG with a random seed derived from operating-system
    /// randomness, the clock, and process identity.
    ///
    /// This hashes 64 bits of OS randomness with wall-clock time, process and
    /// thread identity, and timing. It is sufficient for game PRNGs but NOT
    /// cryptographically secure: the 64-bit seed and the PCG32 stream are not
    /// designed to resist an observer.
    ///
    /// On Linux the OS read can block once, very early after boot, until the
    /// kernel's entropy pool is initialized. If OS randomness is unavailable the
    /// seed falls back to the clock and process identity, and the first failure
    /// is reported once as a [`ViolationKind::Configuration`] warning through the
    /// current violation observer.
    #[must_use]
    fn from_entropy() -> Self;
}

impl SeedableRng for Pcg32 {
    fn seed_from_u64(seed: u64) -> Self {
        Self::new(seed, PCG_DEFAULT_INCREMENT)
    }

    fn from_entropy() -> Self {
        Self::seed_from_u64(timing_entropy_seed())
    }
}

/// Maximum rejection-sampling attempts before falling back to the final sample.
///
/// Rejection sampling is unbiased but only terminates on a sample at or above
/// the threshold. A degenerate RNG that always returns a rejected value (a test
/// double, or a future wrapper bug) would otherwise spin forever, so each
/// sampler below is bounded and maps its last sample with modulo after the
/// bound. For any span that needs more than one attempt, reaching the fallback
/// requires at least 32 consecutive rejections (probability below 2^-32 for
/// ordinary spans), so the observable distribution is unchanged in practice.
const MAX_REJECTION_ATTEMPTS: u32 = 32;

/// Trait for random number generation.
///
/// Provides methods for generating random values of various types.
pub trait Rng {
    /// Returns the next 32-bit random value.
    fn next_u32(&mut self) -> u32;

    /// Returns the next 64-bit random value.
    fn next_u64(&mut self) -> u64;

    /// Generates a random value of type `T`.
    fn gen<T: RandomValue>(&mut self) -> T {
        T::random(self)
    }

    /// Generates a random `u32` value in the given range `[low, high)`.
    ///
    /// # Empty Range Behavior
    /// If `range.is_empty()`, reports a violation via telemetry and returns `range.start`.
    fn gen_range(&mut self, range: std::ops::Range<u32>) -> u32 {
        if range.is_empty() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::Configuration,
                "gen_range called with empty range [{}..{})",
                range.start,
                range.end
            );
            return range.start;
        }
        let span = range.end - range.start;

        // Use rejection sampling to avoid bias, bounded so a degenerate RNG
        // cannot stall the caller. See [`MAX_REJECTION_ATTEMPTS`].
        let threshold = span.wrapping_neg() % span;
        for _ in 0..MAX_REJECTION_ATTEMPTS {
            let random_value = self.next_u32();
            if random_value >= threshold {
                return range.start + random_value % span;
            }
        }
        range.start + self.next_u32() % span
    }

    /// Generates a random `usize` value in the given range `[low, high)`.
    ///
    /// # Empty Range Behavior
    /// If `range.is_empty()`, reports a violation via telemetry and returns `range.start`.
    fn gen_range_usize(&mut self, range: std::ops::Range<usize>) -> usize {
        if range.is_empty() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::Configuration,
                "gen_range_usize called with empty range [{}..{})",
                range.start,
                range.end
            );
            return range.start;
        }
        let span = range.end - range.start;

        if span <= u32::MAX as usize {
            // Use 32-bit arithmetic for smaller ranges, bounded so a degenerate
            // RNG cannot stall the caller. See [`MAX_REJECTION_ATTEMPTS`].
            let threshold = (span as u32).wrapping_neg() % (span as u32);
            for _ in 0..MAX_REJECTION_ATTEMPTS {
                let random_value = self.next_u32();
                if random_value >= threshold {
                    return range.start + (random_value % span as u32) as usize;
                }
            }
            range.start + (self.next_u32() % span as u32) as usize
        } else {
            // Use 64-bit arithmetic for larger ranges, with the same bound.
            let span64 = span as u64;
            let threshold = span64.wrapping_neg() % span64;
            for _ in 0..MAX_REJECTION_ATTEMPTS {
                let random_value = self.next_u64();
                if random_value >= threshold {
                    return range.start + (random_value % span64) as usize;
                }
            }
            range.start + (self.next_u64() % span64) as usize
        }
    }

    /// Generates a random `i64` value in the given inclusive range `[low, high]`.
    ///
    /// # Empty Range Behavior
    /// If `start > end`, reports a violation via telemetry and returns `start`.
    fn gen_range_i64_inclusive(&mut self, range: std::ops::RangeInclusive<i64>) -> i64 {
        let start = *range.start();
        let end = *range.end();
        if start > end {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::Configuration,
                "gen_range_i64_inclusive called with invalid range [{}..={}]",
                start,
                end
            );
            return start;
        }

        // Calculate span as u64 to handle full i64 range
        let span = (end as i128 - start as i128 + 1) as u64;

        // Special case: full range
        if span == 0 {
            // This means the range is the entire i64 range (2^64 values when including overflow)
            return self.next_u64() as i64;
        }

        // Use rejection sampling for unbiased results, bounded so a degenerate
        // RNG cannot stall the caller. See [`MAX_REJECTION_ATTEMPTS`].
        let threshold = span.wrapping_neg() % span;
        for _ in 0..MAX_REJECTION_ATTEMPTS {
            let random_value = self.next_u64();
            if random_value >= threshold {
                return start.wrapping_add((random_value % span) as i64);
            }
        }
        start.wrapping_add((self.next_u64() % span) as i64)
    }

    /// Generates a random boolean with the given probability of being `true`.
    ///
    /// `probability` should be in the range `[0.0, 1.0]`.
    /// Values outside this range are clamped; `NaN` behaves as `0.0`. Every
    /// call consumes exactly one `u32` sample, including endpoint values.
    fn gen_bool(&mut self, probability: f64) -> bool {
        let random_value = self.next_u32();
        let bounded_probability = if probability.is_nan() {
            0.0
        } else {
            probability.clamp(0.0, 1.0)
        };

        // A u32 has 2^32 equiprobable values. Scaling by the full sample-space
        // size makes 0.5 split it exactly and keeps both endpoint contracts total.
        let sample_space = f64::from(u32::MAX) + 1.0;
        let threshold = (bounded_probability * sample_space) as u64;
        u64::from(random_value) < threshold
    }

    /// Fills the given slice with random bytes.
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        let mut chunks = dest.chunks_exact_mut(4);
        for chunk in chunks.by_ref() {
            let val = self.next_u32().to_le_bytes();
            chunk.copy_from_slice(&val);
        }
        // Handle remaining bytes
        let remainder = chunks.into_remainder();
        if !remainder.is_empty() {
            let val = self.next_u32().to_le_bytes();
            if let Some(val_slice) = val.get(..remainder.len()) {
                remainder.copy_from_slice(val_slice);
            }
        }
    }
}

impl Rng for Pcg32 {
    #[inline]
    fn next_u32(&mut self) -> u32 {
        Self::next_u32(self)
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        Self::next_u64(self)
    }
}

/// Trait for types that can be randomly generated.
pub trait RandomValue {
    /// Generates a random value of this type.
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self;
}

impl RandomValue for u8 {
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
        rng.next_u32() as Self
    }
}

impl RandomValue for u16 {
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
        rng.next_u32() as Self
    }
}

impl RandomValue for u32 {
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
        rng.next_u32()
    }
}

impl RandomValue for u64 {
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
        rng.next_u64()
    }
}

impl RandomValue for i8 {
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
        rng.next_u32() as Self
    }
}

impl RandomValue for i16 {
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
        rng.next_u32() as Self
    }
}

impl RandomValue for i32 {
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
        rng.next_u32() as Self
    }
}

impl RandomValue for i64 {
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
        rng.next_u64() as Self
    }
}

impl RandomValue for u128 {
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
        let high = Self::from(rng.next_u64());
        let low = Self::from(rng.next_u64());
        (high << 64) | low
    }
}

impl RandomValue for f32 {
    /// Generates a random `f32` in the range `[0.0, 1.0)`.
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
        // Use the upper 24 bits (f32 has 24 bits of mantissa precision)
        let val = rng.next_u32() >> 8;
        val as Self / (1u32 << 24) as Self
    }
}

impl RandomValue for f64 {
    /// Generates a random `f64` in the range `[0.0, 1.0)`.
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
        // Use the upper 53 bits (f64 has 53 bits of mantissa precision)
        let val = rng.next_u64() >> 11;
        val as Self / (1u64 << 53) as Self
    }
}

impl RandomValue for bool {
    fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
        rng.next_u32() & 1 == 1
    }
}

// Thread-local RNG for convenient random() function

thread_local! {
    static THREAD_RNG: RefCell<Pcg32> = RefCell::new(Pcg32::from_entropy());
}

/// Generates a random value using the thread-local RNG.
///
/// This is the simplest way to get a random value:
///
/// ```rust
/// use fortress_rollback::rng::random;
///
/// let value: u32 = random();
/// let coin_flip: bool = random();
/// ```
///
/// Custom [`RandomValue`] implementations may call `random()` recursively. The
/// thread-local generator is borrowed only while producing each primitive
/// sample, so user code is never invoked while its storage is borrowed.
#[must_use]
pub fn random<T: RandomValue>() -> T {
    let mut rng = thread_rng();
    T::random(&mut rng)
}

/// Returns a reference to the thread-local RNG.
///
/// Useful when you need to call multiple RNG methods without
/// repeated thread-local lookups.
#[must_use]
pub fn thread_rng() -> ThreadRng {
    ThreadRng { _private: () }
}

/// A handle to the thread-local random number generator.
///
/// This is lightweight (zero-sized) and just provides access to the thread-local RNG.
#[derive(Debug)]
pub struct ThreadRng {
    _private: (),
}

impl Rng for ThreadRng {
    #[inline]
    fn next_u32(&mut self) -> u32 {
        THREAD_RNG.with(|rng| rng.borrow_mut().next_u32())
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        THREAD_RNG.with(|rng| rng.borrow_mut().next_u64())
    }
}

/// Gets a non-deterministic seed for RNG initialization from OS randomness,
/// the clock, and process identity; see [`EntropySources`] for what it hashes.
///
/// # Non-Determinism Warning
///
/// This function is intentionally non-deterministic. It uses OS randomness and
/// timing information that vary between runs. This is appropriate for:
/// - Casual random number generation via `random()`
/// - Non-critical randomness in tests
/// - Network protocol identifiers where uniqueness matters more than reproducibility
///
/// For deterministic behavior (required for game state simulation), always use
/// [`Pcg32::seed_from_u64`] with a fixed seed instead.
///
/// This is NOT cryptographically secure, but provides sufficient
/// entropy for game PRNGs where unpredictability isn't critical.
///
fn timing_entropy_seed() -> u64 {
    use std::sync::atomic::Ordering;
    use web_time::{Instant, SystemTime, UNIX_EPOCH};

    let now = Instant::now();
    let wall_nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|since_epoch| since_epoch.as_nanos());
    seed_from_clock(ClockSample {
        wall_nanos,
        draw: ENTROPY_DRAWS.fetch_add(1, Ordering::Relaxed),
        elapsed_nanos: now.elapsed().as_nanos(),
    })
}

/// Counts seed draws in this process; its address is also a seed source.
static ENTROPY_DRAWS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Set once the first OS-randomness failure has been reported.
static OS_ENTROPY_FAILURE_REPORTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// 64 bits of OS randomness, or `None` when the platform cannot supply them
/// (for example a JavaScript host without `crypto.getRandomValues`). The seed
/// then falls back to the clock and process identity, so peers started
/// together may draw the same seed; the first failure is reported once as a
/// [`ViolationKind::Configuration`] warning.
fn os_entropy() -> Option<u64> {
    match getrandom::u64() {
        Ok(value) => Some(value),
        Err(error) => {
            report_os_entropy_failure(&error, &OS_ENTROPY_FAILURE_REPORTED);
            None
        },
    }
}

/// 128 bits of OS randomness for a secret, or 0 if there is none: a seeded generator would let a
/// player who sees some of its output work out the rest.
pub(crate) fn os_secret() -> u128 {
    let mut bytes = [0; 16];
    match getrandom::fill(&mut bytes) {
        Ok(()) => u128::from_le_bytes(bytes),
        Err(error) => {
            report_os_entropy_failure(&error, &OS_ENTROPY_FAILURE_REPORTED);
            0
        },
    }
}

/// Reports the first OS-randomness failure that `reported` has not seen.
fn report_os_entropy_failure(
    error: &dyn std::fmt::Display,
    reported: &std::sync::atomic::AtomicBool,
) {
    if !reported.swap(true, std::sync::atomic::Ordering::Relaxed) {
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::Configuration,
            "OS randomness is unavailable ({}); protocol RNG seeds fall back to the clock \
             and process identity, so peers started together may share a seed. Set \
             `ProtocolConfig::protocol_rng_seed` to choose seeds explicitly.",
            error
        );
    }
}

/// The clock-derived inputs of one seed draw. Two browser pages started in
/// the same millisecond read the same sample (#911).
#[derive(Clone, Copy)]
struct ClockSample {
    wall_nanos: Option<u128>,
    draw: u64,
    elapsed_nanos: u128,
}

impl ClockSample {
    /// A fixed sample: what two pages that start together both read.
    #[cfg(any(test, feature = "test-probes"))]
    const PINNED: Self = Self {
        wall_nanos: Some(1_765_000_000_000_000_000),
        draw: 0,
        elapsed_nanos: 0,
    };
}

/// Hashes `clock` with this process's identity sources into one seed.
fn seed_from_clock(clock: ClockSample) -> u64 {
    // `std::process::id` panics on targets without processes.
    #[cfg(not(target_family = "wasm"))]
    let process_id = Some(std::process::id());
    #[cfg(target_family = "wasm")]
    let process_id = None;
    EntropySources {
        os_entropy: os_entropy(),
        wall_nanos: clock.wall_nanos,
        draw: clock.draw,
        counter_addr: std::ptr::addr_of!(ENTROPY_DRAWS).addr(),
        process_id,
        thread: std::thread::current().id(),
        elapsed_nanos: clock.elapsed_nanos,
    }
    .seed()
}

/// Diagnostics/testing surface (hidden; **not** part of the stable public
/// API): draws a seed from one fixed clock sample, as two browser pages that
/// start in the same millisecond would. Runtime probes call it twice and
/// require different seeds (#911).
#[cfg(any(test, feature = "test-probes"))]
#[doc(hidden)]
#[must_use]
pub fn diagnostic_seed_from_pinned_clock() -> u64 {
    seed_from_clock(ClockSample::PINNED)
}

/// The values [`timing_entropy_seed`] hashes into one seed (#897, #911).
///
/// The thread-local RNG draws its seed once per thread, so the first draw of
/// every process sees the same counter and, for the main thread, the same
/// thread ID. A restarted process must differ in something else:
/// - `os_entropy`: 64 bits from the operating system (`crypto.getRandomValues`
///   in browsers). It is the only source that separates two browser pages
///   started in the same millisecond (#911). `None` if the OS source fails;
///   the seed then rests on the sources below.
/// - `wall_nanos`: time since the Unix epoch, at millisecond resolution in
///   browsers.
/// - `process_id`: native targets only; `std::process::id` panics on wasm.
/// - `counter_addr`: varies per process on most native targets under ASLR.
///
/// `draw` separates draws within one process, and `thread` separates threads.
/// `elapsed_nanos` is the time between two clock reads and adds a little
/// jitter on native targets.
struct EntropySources {
    os_entropy: Option<u64>,
    wall_nanos: Option<u128>,
    draw: u64,
    counter_addr: usize,
    process_id: Option<u32>,
    thread: std::thread::ThreadId,
    elapsed_nanos: u128,
}

impl EntropySources {
    fn seed(&self) -> u64 {
        use crate::hash::DeterministicHasher;
        use std::hash::{Hash, Hasher};

        let mut hasher = DeterministicHasher::new();
        self.os_entropy.hash(&mut hasher);
        self.wall_nanos.hash(&mut hasher);
        self.draw.hash(&mut hasher);
        self.counter_addr.hash(&mut hasher);
        self.process_id.hash(&mut hasher);
        self.thread.hash(&mut hasher);
        self.elapsed_nanos.hash(&mut hasher);
        hasher.finish()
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

// =============================================================================
// Property-Based Tests
// =============================================================================

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod property_tests;
