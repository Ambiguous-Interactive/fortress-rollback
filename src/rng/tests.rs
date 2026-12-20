use super::*;

/// #1047: losing OS randomness weakens every protocol seed, so it is
/// reported once as a structured violation an application can observe,
/// not as a log line.
#[test]
fn os_entropy_failure_is_reported_once_as_a_violation() {
    let observer = std::sync::Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope =
        crate::telemetry::push_violation_observer(std::sync::Arc::clone(&observer)
            as std::sync::Arc<dyn crate::telemetry::ViolationObserver>);
    let reported = std::sync::atomic::AtomicBool::new(false);
    report_os_entropy_failure(&"no entropy source", &reported);
    assert_eq!(
        observer.violations().len(),
        1,
        "the first failure is reported"
    );
    report_os_entropy_failure(&"no entropy source", &reported);
    let violations = observer.violations();
    assert_eq!(
        violations.len(),
        1,
        "a later failure is not: {violations:?}"
    );
    let violation = &violations[0];
    assert_eq!(
        violation.kind,
        crate::telemetry::ViolationKind::Configuration
    );
    assert_eq!(
        violation.severity,
        crate::telemetry::ViolationSeverity::Warning
    );
    assert!(
        violation.message.contains("OS randomness is unavailable")
            && violation.message.contains("no entropy source"),
        "{}",
        violation.message
    );
}

struct ScriptedRng<const N: usize> {
    samples: [u32; N],
    consumed: usize,
}

impl<const N: usize> ScriptedRng<N> {
    const fn new(samples: [u32; N]) -> Self {
        Self {
            samples,
            consumed: 0,
        }
    }
}

impl<const N: usize> Rng for ScriptedRng<N> {
    fn next_u32(&mut self) -> u32 {
        let sample = self.samples[self.consumed];
        self.consumed += 1;
        sample
    }

    fn next_u64(&mut self) -> u64 {
        (u64::from(self.next_u32()) << 32) | u64::from(self.next_u32())
    }
}

#[test]
fn test_pcg32_deterministic() {
    let mut rng1 = Pcg32::seed_from_u64(12345);
    let mut rng2 = Pcg32::seed_from_u64(12345);

    for _ in 0..1000 {
        assert_eq!(rng1.next_u32(), rng2.next_u32());
    }
}

#[test]
fn test_pcg32_different_seeds() {
    let mut rng1 = Pcg32::seed_from_u64(12345);
    let mut rng2 = Pcg32::seed_from_u64(54321);

    // Should produce different sequences
    let mut same_count = 0;
    for _ in 0..100 {
        if rng1.next_u32() == rng2.next_u32() {
            same_count += 1;
        }
    }
    // Extremely unlikely to have more than a few collisions
    assert!(same_count < 10);
}

#[test]
fn test_pcg32_distribution() {
    let mut rng = Pcg32::seed_from_u64(42);
    let mut buckets = [0u32; 16];

    // Generate many values and check distribution
    for _ in 0..16000 {
        let val = rng.next_u32();
        let bucket = (val >> 28) as usize; // Use top 4 bits
        buckets[bucket] += 1;
    }

    // Each bucket should have roughly 1000 values (16000/16)
    // Allow significant variance for statistical tests
    for &count in &buckets {
        assert!(count > 500, "Bucket too low: {count}");
        assert!(count < 1500, "Bucket too high: {count}");
    }
}

#[test]
fn test_gen_range() {
    let mut rng = Pcg32::seed_from_u64(42);

    for _ in 0..1000 {
        let val = rng.gen_range(10..20);
        assert!(val >= 10);
        assert!(val < 20);
    }
}

#[test]
fn gen_range_uses_the_exact_span() {
    let mut rng = ScriptedRng::new([9]);

    assert_eq!(rng.gen_range(10..20), 19);
    assert_eq!(rng.consumed, 1);
}

#[test]
fn test_gen_bool() {
    let mut rng = Pcg32::seed_from_u64(42);

    // Test edge cases
    for _ in 0..100 {
        assert!(!rng.gen_bool(0.0));
        assert!(rng.gen_bool(1.0));
    }

    // Test 50% probability
    let mut true_count = 0;
    for _ in 0..10000 {
        if rng.gen_bool(0.5) {
            true_count += 1;
        }
    }
    // Should be roughly 5000, allow variance
    assert!(true_count > 4500, "Too few trues: {true_count}");
    assert!(true_count < 5500, "Too many trues: {true_count}");
}

#[test]
fn test_gen_bool_one_is_true_for_maximum_sample() {
    struct MaximumRng;

    impl Rng for MaximumRng {
        fn next_u32(&mut self) -> u32 {
            u32::MAX
        }

        fn next_u64(&mut self) -> u64 {
            u64::MAX
        }
    }

    assert!(MaximumRng.gen_bool(1.0));
    assert!(MaximumRng.gen_bool(f64::INFINITY));
    assert!(!MaximumRng.gen_bool(0.0));
    assert!(!MaximumRng.gen_bool(f64::NEG_INFINITY));
    assert!(!MaximumRng.gen_bool(f64::NAN));
}

#[test]
fn gen_bool_every_probability_consumes_exactly_one_sample() {
    struct CountingRng {
        calls: usize,
    }

    impl Rng for CountingRng {
        fn next_u32(&mut self) -> u32 {
            self.calls += 1;
            u32::MAX
        }

        fn next_u64(&mut self) -> u64 {
            u64::MAX
        }
    }

    for probability in [
        f64::NAN,
        f64::NEG_INFINITY,
        -1.0,
        0.0,
        0.5,
        1.0,
        f64::INFINITY,
    ] {
        let mut rng = CountingRng { calls: 0 };
        let _ = rng.gen_bool(probability);
        assert_eq!(rng.calls, 1, "probability={probability:?}");
    }
}

#[test]
fn gen_bool_endpoints_preserve_the_seeded_stream_position() {
    for probability in [f64::NAN, 0.0, 1.0, f64::INFINITY] {
        let mut actual = Pcg32::seed_from_u64(42);
        let mut expected = Pcg32::seed_from_u64(42);

        let _ = actual.gen_bool(probability);
        let _ = expected.next_u32();

        assert_eq!(actual.next_u32(), expected.next_u32());
    }
}

#[test]
fn gen_bool_half_probability_has_an_exact_midpoint() {
    let mut below_midpoint = ScriptedRng::new([(1_u32 << 31) - 1]);
    let mut at_midpoint = ScriptedRng::new([1_u32 << 31]);

    assert!(below_midpoint.gen_bool(0.5));
    assert!(!at_midpoint.gen_bool(0.5));
    assert_eq!(below_midpoint.consumed, 1);
    assert_eq!(at_midpoint.consumed, 1);
}

#[test]
fn test_fill_bytes() {
    let expected_stream = [
        0xB9, 0xDC, 0x5D, 0x1D, 0xA4, 0x11, 0x6C, 0x72, 0xC0, 0xB6, 0x4F, 0xD4, 0xC3, 0x58, 0xB6,
        0x28, 0x08,
    ];

    for len in [0, 1, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17] {
        let mut rng = Pcg32::seed_from_u64(42);
        let mut buf = vec![0u8; len];
        rng.fill_bytes(&mut buf);
        assert_eq!(buf.as_slice(), &expected_stream[..len], "len={len}");
    }
}

#[test]
fn test_random_types() {
    let mut rng = Pcg32::seed_from_u64(42);

    // Just verify these don't panic and produce varied values
    let _: u8 = rng.gen();
    let _: u16 = rng.gen();
    let _: u32 = rng.gen();
    let _: u64 = rng.gen();
    let _: u128 = rng.gen();
    let _: i8 = rng.gen();
    let _: i16 = rng.gen();
    let _: i32 = rng.gen();
    let _: i64 = rng.gen();
    let _: bool = rng.gen();

    // f32 and f64 should be in [0, 1)
    for _ in 0..1000 {
        let f: f32 = rng.gen();
        assert!(f >= 0.0);
        assert!(f < 1.0);

        let d: f64 = rng.gen();
        assert!(d >= 0.0);
        assert!(d < 1.0);
    }
}

#[test]
fn test_thread_rng() {
    let val1: u32 = random();
    let val2: u32 = random();
    // Very unlikely to be equal
    assert_ne!(val1, val2, "Two random calls returned same value");
}

#[test]
fn test_random_value_can_call_random_recursively() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static CALLS: AtomicUsize = AtomicUsize::new(0);

    struct RecursiveRandom;

    impl RandomValue for RecursiveRandom {
        fn random<R: Rng + ?Sized>(rng: &mut R) -> Self {
            CALLS.fetch_add(1, Ordering::SeqCst);
            let _outer = rng.next_u32();
            let nested: u32 = random();
            let _ = nested;
            Self
        }
    }

    CALLS.store(0, Ordering::SeqCst);
    let _: RecursiveRandom = random();
    // The nested call samples `u32`, so only the outer sample reaches this
    // implementation. Reaching this assert at all proves the nested
    // `random()` re-entered the thread-local generator without deadlocking
    // the RefCell borrow.
    assert_eq!(
        CALLS.load(Ordering::SeqCst),
        1,
        "the custom implementation must run exactly once"
    );
}

/// #897: without `protocol_rng_seed`, connection IDs and handshake nonces
/// come from this seed. The elapsed time between two adjacent clock reads,
/// mixed with a thread ID that is the same for every process's main
/// thread, takes only a handful of values, so a restarted process repeats
/// its previous identity. Every draw must yield a distinct seed.
#[test]
fn entropy_seeds_are_distinct_across_draws() {
    let seeds: std::collections::BTreeSet<u64> = (0..1000).map(|_| timing_entropy_seed()).collect();
    assert!(
        seeds.len() >= 999,
        "only {} distinct seeds in 1000 draws",
        seeds.len()
    );
}

/// #897: a restarted process draws its first seed with the same counter,
/// thread, counter address (no ASLR) and, in a browser, no process ID.
/// Each source that differs across restarts must change the seed alone.
#[test]
fn entropy_seed_changes_with_each_restart_source() {
    let first_draw = EntropySources {
        os_entropy: None,
        wall_nanos: Some(1_765_000_000_000_000_000),
        draw: 0,
        counter_addr: 0x1000,
        process_id: None,
        thread: std::thread::current().id(),
        elapsed_nanos: 0,
    };
    let base = first_draw.seed();
    let one_ms_later = EntropySources {
        wall_nanos: first_draw.wall_nanos.map(|nanos| nanos + 1_000_000),
        ..first_draw
    };
    assert_ne!(
        one_ms_later.seed(),
        base,
        "wall-clock time alone must change the seed"
    );
    let other_pid = EntropySources {
        process_id: Some(4242),
        ..first_draw
    };
    assert_ne!(
        other_pid.seed(),
        base,
        "the process ID alone must change the seed"
    );
    let other_addr = EntropySources {
        counter_addr: 0x2000,
        ..first_draw
    };
    assert_ne!(
        other_addr.seed(),
        base,
        "the counter address alone must change the seed"
    );
    let other_os_entropy = EntropySources {
        os_entropy: Some(1),
        ..first_draw
    };
    assert_ne!(
        other_os_entropy.seed(),
        base,
        "OS randomness alone must change the seed"
    );
}

/// #911: two browser pages started in the same millisecond read the same
/// clock sample, and their identity sources match too: no process ID,
/// thread 1, and the same static address on every load. Within one
/// process the identity sources match by construction, so repeated draws
/// from one pinned sample model that pair. They must still differ.
#[test]
fn identical_clock_samples_draw_distinct_seeds() {
    let seeds: std::collections::BTreeSet<u64> = (0..64)
        .map(|_| seed_from_clock(ClockSample::PINNED))
        .collect();
    assert_eq!(
        seeds.len(),
        64,
        "64 draws from one clock sample gave {} distinct seeds",
        seeds.len()
    );
}

#[test]
fn test_seedable_from_entropy() {
    let mut rng = Pcg32::from_entropy();
    let mut previous = rng.next_u32();
    let mut saw_different = false;
    for _ in 0..8 {
        let next = rng.next_u32();
        saw_different |= next != previous;
        previous = next;
    }
    assert!(
        saw_different,
        "an entropy-seeded PCG must not emit a constant stream"
    );
}

// Test that known seed produces expected sequence (golden test)
#[test]
fn test_pcg32_golden() {
    let mut rng = Pcg32::seed_from_u64(0);

    // These values are from running the implementation with seed 0
    // They serve as a regression test to ensure we don't accidentally change the algorithm
    let expected = [
        0x348a463f_u32,
        0x4f205a1b_u32,
        0x2946c488_u32,
        0x805e36de_u32,
        0x79f994a9_u32,
    ];

    for &exp in &expected {
        assert_eq!(rng.next_u32(), exp, "Golden test failed");
    }
}

#[test]
fn test_gen_range_usize_small() {
    let mut rng = Pcg32::seed_from_u64(42);

    for _ in 0..1000 {
        let val = rng.gen_range_usize(10..20);
        assert!(val >= 10);
        assert!(val < 20);
    }
}

#[test]
fn gen_range_usize_rejects_below_threshold_then_maps_exactly() {
    // For a span of six, 2^32 mod 6 is four. The first sample is rejected;
    // the sample equal to the threshold is accepted and maps to offset four.
    let mut rng = ScriptedRng::new([3, 4]);

    assert_eq!(rng.gen_range_usize(10..16), 14);
    assert_eq!(rng.consumed, 2);
}

#[test]
#[cfg(target_pointer_width = "64")]
fn gen_range_usize_large_span_rejects_then_maps_exactly() {
    // For a span of 2^32 + 1, 2^64 mod span is one. The first u64 sample
    // is rejected; the sample equal to the threshold is accepted.
    let end = (u32::MAX as usize) + 12;
    let mut rng = ScriptedRng::new([0, 0, 0, 1]);

    assert_eq!(rng.gen_range_usize(10..end), 11);
    assert_eq!(rng.consumed, 4);
}

#[test]
#[cfg(target_pointer_width = "64")]
fn test_gen_range_usize_large() {
    let mut rng = Pcg32::seed_from_u64(42);

    // Test with a range larger than u32::MAX. A 32-bit `usize` cannot even
    // represent `large_start`, so this range is 64-bit-only.
    let large_start: usize = (u32::MAX as usize) + 1000;
    let large_end: usize = large_start + 1000;

    for _ in 0..100 {
        let val = rng.gen_range_usize(large_start..large_end);
        assert!(val >= large_start);
        assert!(val < large_end);
    }
}

#[test]
fn test_gen_range_i64_inclusive() {
    let mut rng = Pcg32::seed_from_u64(42);

    for _ in 0..1000 {
        let val = rng.gen_range_i64_inclusive(-100..=100);
        assert!(val >= -100);
        assert!(val <= 100);
    }

    // Test with negative-only range
    for _ in 0..100 {
        let val = rng.gen_range_i64_inclusive(-50..=-10);
        assert!(val >= -50);
        assert!(val <= -10);
    }
}

#[test]
fn test_gen_range_single_value() {
    let mut rng = Pcg32::seed_from_u64(42);

    // Single value range should always return that value
    for _ in 0..100 {
        let val = rng.gen_range(42..43);
        assert_eq!(val, 42);
    }
}

/// A degenerate RNG that always returns a rejected sample must not stall
/// the samplers: each call consumes exactly the bounded attempt count plus
/// one fallback sample and stays in range.
#[test]
fn range_samplers_are_bounded_for_a_constant_zero_rng() {
    struct ConstantZeroRng {
        consumed: usize,
    }

    impl Rng for ConstantZeroRng {
        fn next_u32(&mut self) -> u32 {
            self.consumed += 1;
            0
        }

        fn next_u64(&mut self) -> u64 {
            self.consumed += 1;
            0
        }
    }

    let bounded = MAX_REJECTION_ATTEMPTS as usize + 1;
    let mut rng = ConstantZeroRng { consumed: 0 };

    assert_eq!(rng.gen_range(10..20), 10);
    assert_eq!(rng.consumed, bounded);

    rng.consumed = 0;
    assert_eq!(rng.gen_range_usize(10..20), 10);
    assert_eq!(rng.consumed, bounded);

    rng.consumed = 0;
    assert_eq!(rng.gen_range_i64_inclusive(-5..=5), -5);
    assert_eq!(rng.consumed, bounded);

    #[cfg(target_pointer_width = "64")]
    {
        // A span wider than `u32::MAX` takes the 64-bit branch, which draws
        // `u64` samples.
        let large_start = (u32::MAX as usize) + 10;
        let large_end = large_start + (u32::MAX as usize) + 2;
        rng.consumed = 0;
        assert_eq!(rng.gen_range_usize(large_start..large_end), large_start);
        assert_eq!(rng.consumed, bounded);
    }
}

#[test]
fn test_next_u64_combines_correctly() {
    let mut rng = Pcg32::seed_from_u64(42);

    // Verify u64 covers full range (tests high bits are populated)
    let mut has_high_bits = false;
    for _ in 0..1000 {
        let val = rng.next_u64();
        if val > u64::from(u32::MAX) {
            has_high_bits = true;
            break;
        }
    }
    assert!(
        has_high_bits,
        "next_u64 should produce values with high bits set"
    );
}

// =========================================================================
// Empty Range Tests (violation reporting with graceful fallback)
// =========================================================================

/// Tests that gen_range with an empty range (start == end) returns start
/// instead of panicking. A violation is reported via telemetry.
#[test]
fn test_gen_range_empty_returns_start() {
    let mut rng = Pcg32::seed_from_u64(42);

    // Empty range (start == end)
    let result = rng.gen_range(100..100);
    assert_eq!(result, 100, "Empty range should return start value");

    // Test with different start values
    let result = rng.gen_range(0..0);
    assert_eq!(result, 0, "Empty range at 0 should return 0");

    let result = rng.gen_range(u32::MAX..u32::MAX);
    assert_eq!(result, u32::MAX, "Empty range at MAX should return MAX");
}

/// Reversed exclusive ranges are empty and use the same deterministic
/// fallback as equal-bound ranges.
#[test]
#[allow(clippy::reversed_empty_ranges)]
fn test_gen_range_reversed_returns_start() {
    let mut rng = Pcg32::seed_from_u64(42);

    assert_eq!(rng.gen_range(100..50), 100);
    assert_eq!(rng.gen_range(u32::MAX..0), u32::MAX);
}

/// Tests that gen_range_usize with an empty range returns start
/// instead of panicking. A violation is reported via telemetry.
#[test]
fn test_gen_range_usize_empty_returns_start() {
    let mut rng = Pcg32::seed_from_u64(42);

    // Empty range
    let result = rng.gen_range_usize(500..500);
    assert_eq!(result, 500, "Empty range should return start value");

    // Test with different start values
    let result = rng.gen_range_usize(0..0);
    assert_eq!(result, 0, "Empty range at 0 should return 0");
}

/// Reversed exclusive ranges are empty and use the same deterministic
/// fallback as equal-bound ranges.
#[test]
#[allow(clippy::reversed_empty_ranges)]
fn test_gen_range_usize_reversed_returns_start() {
    let mut rng = Pcg32::seed_from_u64(42);

    assert_eq!(rng.gen_range_usize(100..50), 100);
    assert_eq!(rng.gen_range_usize(usize::MAX..0), usize::MAX);
}

/// Tests that gen_range_i64_inclusive with an invalid range (start > end)
/// returns start instead of panicking. A violation is reported via telemetry.
#[test]
#[allow(clippy::reversed_empty_ranges)] // Intentionally testing invalid ranges
fn test_gen_range_i64_inclusive_invalid_returns_start() {
    let mut rng = Pcg32::seed_from_u64(42);

    // Invalid range (start > end)
    let result = rng.gen_range_i64_inclusive(100..=-50);
    assert_eq!(result, 100, "Invalid range should return start value");

    let result = rng.gen_range_i64_inclusive(50..=10);
    assert_eq!(result, 50, "Invalid range should return start value");

    // Negative range with start > end
    let result = rng.gen_range_i64_inclusive(-10..=-100);
    assert_eq!(result, -10, "Invalid range should return start value");
}

/// Tests that gen_range_i64_inclusive with a single value range (start == end)
/// is valid and returns that value. This is NOT an error case.
#[test]
fn test_gen_range_i64_inclusive_single_value_is_valid() {
    let mut rng = Pcg32::seed_from_u64(42);

    // Single value range (start == end) is valid for inclusive ranges
    for _ in 0..10 {
        let result = rng.gen_range_i64_inclusive(42..=42);
        assert_eq!(
            result, 42,
            "Single value inclusive range should return that value"
        );
    }

    // Test with different values
    let result = rng.gen_range_i64_inclusive(-100..=-100);
    assert_eq!(result, -100, "Single value inclusive range should work");

    let result = rng.gen_range_i64_inclusive(0..=0);
    assert_eq!(result, 0, "Single value inclusive range should work");
}
