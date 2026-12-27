use super::*;

/// Default window size for tests (matches TimeSyncConfig::default())
const FRAME_WINDOW_SIZE: usize = 30;

#[test]
fn test_advance_frame_no_advantage() {
    let mut time_sync = TimeSync::default();

    for i in 0..60i32 {
        let local_adv = 0;
        let remote_adv = 0;
        time_sync.advance_frame(Frame::new(i), local_adv, remote_adv)
    }

    assert_eq!(time_sync.average_frame_advantage(), 0);
}

#[test]
fn test_advance_frame_local_advantage() {
    let mut time_sync = TimeSync::default();

    for i in 0..60i32 {
        let local_adv = 5;
        let remote_adv = -5;
        time_sync.advance_frame(Frame::new(i), local_adv, remote_adv)
    }

    assert_eq!(time_sync.average_frame_advantage(), -5);
}

#[test]
fn test_advance_frame_small_remote_advantage() {
    let mut time_sync = TimeSync::default();

    for i in 0..60i32 {
        let local_adv = -1;
        let remote_adv = 1;
        time_sync.advance_frame(Frame::new(i), local_adv, remote_adv)
    }

    assert_eq!(time_sync.average_frame_advantage(), 1);
}

#[test]
fn test_advance_frame_remote_advantage() {
    let mut time_sync = TimeSync::default();

    for i in 0..60i32 {
        let local_adv = -4;
        let remote_adv = 4;
        time_sync.advance_frame(Frame::new(i), local_adv, remote_adv)
    }

    assert_eq!(time_sync.average_frame_advantage(), 4);
}

#[test]
fn test_advance_frame_big_remote_advantage() {
    let mut time_sync = TimeSync::default();

    for i in 0..60i32 {
        let local_adv = -40;
        let remote_adv = 40;
        time_sync.advance_frame(Frame::new(i), local_adv, remote_adv)
    }

    assert_eq!(time_sync.average_frame_advantage(), 40);
}

#[test]
fn test_new_creates_default() {
    let time_sync = TimeSync::new();
    // All values should be zero initially
    assert_eq!(time_sync.average_frame_advantage(), 0);
}

#[test]
fn test_window_sliding_behavior() {
    let mut time_sync = TimeSync::default();

    // Fill window with local advantage of 10
    for i in 0..FRAME_WINDOW_SIZE {
        time_sync.advance_frame(Frame::new(i as i32), 10, -10);
    }
    assert_eq!(time_sync.average_frame_advantage(), -10);

    // Now fill window with remote advantage of 10 (overwriting old values)
    for i in FRAME_WINDOW_SIZE..(FRAME_WINDOW_SIZE * 2) {
        time_sync.advance_frame(Frame::new(i as i32), -10, 10);
    }
    // Should now show remote advantage
    assert_eq!(time_sync.average_frame_advantage(), 10);
}

#[test]
fn test_cached_sums_track_rolling_overwrites() {
    let mut time_sync = TimeSync::with_config(TimeSyncConfig { window_size: 3 });
    let samples = [(0, 4, -2), (1, -3, 7), (2, 5, 9), (3, -8, 6), (4, 2, -4)];

    for (frame, local, remote) in samples {
        time_sync.advance_frame(Frame::new(frame), local, remote);

        let expected_local: i128 = time_sync.local.iter().copied().map(i128::from).sum();
        let expected_remote: i128 = time_sync.remote.iter().copied().map(i128::from).sum();
        assert_eq!(time_sync.local_sum, expected_local);
        assert_eq!(time_sync.remote_sum, expected_remote);
        assert_eq!(
            time_sync.average_frame_advantage(),
            i32::try_from((expected_remote - expected_local) / 6).unwrap()
        );
    }

    let sums_before_invalid = (time_sync.local_sum, time_sync.remote_sum);
    time_sync.advance_frame(Frame::NULL, i32::MAX, i32::MIN);
    assert_eq!(
        (time_sync.local_sum, time_sync.remote_sum),
        sums_before_invalid
    );
}

#[test]
fn test_partial_window_fill() {
    let mut time_sync = TimeSync::default();

    // Only fill half the window with values
    for i in 0..(FRAME_WINDOW_SIZE / 2) {
        time_sync.advance_frame(Frame::new(i as i32), 10, -10);
    }

    // Average should be diluted by zeros in other half
    // (10 * 15 + 0 * 15) / 30 = 5 for local
    // (-10 * 15 + 0 * 15) / 30 = -5 for remote
    // (remote_avg - local_avg) / 2 = (-5 - 5) / 2 = -5
    assert_eq!(time_sync.average_frame_advantage(), -5);
}

#[test]
fn test_asymmetric_advantages() {
    let mut time_sync = TimeSync::default();

    // Asymmetric case: local is 0, remote is ahead
    for i in 0..FRAME_WINDOW_SIZE {
        time_sync.advance_frame(Frame::new(i as i32), 0, 6);
    }

    // remote_avg = 6, local_avg = 0
    // (6 - 0) / 2 = 3
    assert_eq!(time_sync.average_frame_advantage(), 3);
}

#[test]
fn test_frame_wraparound_modulo() {
    let mut time_sync = TimeSync::default();

    // Use frame numbers larger than window size to test modulo
    let large_frame = Frame::new(1000);
    time_sync.advance_frame(large_frame, 5, -5);

    // The value should be stored at position 1000 % 30 = 10
    assert_eq!(time_sync.local[10], 5);
    assert_eq!(time_sync.remote[10], -5);
}

#[test]
fn test_advance_frame_null_frame_skipped() {
    let mut time_sync = TimeSync::default();

    // Initialize with some known values first
    time_sync.advance_frame(Frame::new(0), 10, 20);
    assert_eq!(time_sync.local[0], 10);
    assert_eq!(time_sync.remote[0], 20);

    // Advance with NULL frame - should be skipped
    time_sync.advance_frame(Frame::NULL, 99, 99);

    // Values should not have changed (NULL frame is skipped)
    // Note: NULL is -1, which would wrap to a large index if not handled
    // The test passes if we don't panic
    assert_eq!(time_sync.local[0], 10); // unchanged
}

#[test]
fn test_advance_frame_negative_frame_skipped() {
    let mut time_sync = TimeSync::default();

    // Initialize with some known values first
    time_sync.advance_frame(Frame::new(5), 10, 20);
    let before = (time_sync.local.clone(), time_sync.remote.clone());

    // A negative frame is invalid and must not write anywhere. `-5` would
    // wrap to ring position 25 if the validity check regressed.
    time_sync.advance_frame(Frame::new(-5), 99, 99);

    assert_eq!(
        (time_sync.local.clone(), time_sync.remote.clone()),
        before,
        "a negative frame must be skipped without mutating the ring"
    );
    assert_eq!(time_sync.local[25], 0);
    assert_eq!(time_sync.remote[25], 0);
}

// ==========================================================================
// Data-Driven Tests for TimeSyncConfig Presets
// ==========================================================================

/// Test data structure for config preset verification
struct ConfigPresetTestCase {
    name: &'static str,
    config: TimeSyncConfig,
    expected_window_size: usize,
}

/// Data-driven test for all configuration presets
#[test]
fn test_config_presets_data_driven() {
    let test_cases = [
        ConfigPresetTestCase {
            name: "default",
            config: TimeSyncConfig::default(),
            expected_window_size: 30,
        },
        ConfigPresetTestCase {
            name: "new",
            config: TimeSyncConfig::new(),
            expected_window_size: 30,
        },
        ConfigPresetTestCase {
            name: "responsive",
            config: TimeSyncConfig::responsive(),
            expected_window_size: 15,
        },
        ConfigPresetTestCase {
            name: "smooth",
            config: TimeSyncConfig::smooth(),
            expected_window_size: 60,
        },
        ConfigPresetTestCase {
            name: "lan",
            config: TimeSyncConfig::lan(),
            expected_window_size: 10,
        },
        ConfigPresetTestCase {
            name: "mobile",
            config: TimeSyncConfig::mobile(),
            expected_window_size: 90,
        },
        ConfigPresetTestCase {
            name: "competitive",
            config: TimeSyncConfig::competitive(),
            expected_window_size: 20,
        },
    ];

    for test_case in &test_cases {
        let ts = TimeSync::with_config(test_case.config);
        assert_eq!(
            ts.window_size, test_case.expected_window_size,
            "Config preset '{}' should have window_size={}, got={}",
            test_case.name, test_case.expected_window_size, ts.window_size
        );
        assert_eq!(
            ts.local.len(),
            test_case.expected_window_size,
            "Config preset '{}' should have local.len()={}, got={}",
            test_case.name,
            test_case.expected_window_size,
            ts.local.len()
        );
        assert_eq!(
            ts.remote.len(),
            test_case.expected_window_size,
            "Config preset '{}' should have remote.len()={}, got={}",
            test_case.name,
            test_case.expected_window_size,
            ts.remote.len()
        );
        // Initial average should always be 0
        assert_eq!(
            ts.average_frame_advantage(),
            0,
            "Config preset '{}' should have initial average=0, got={}",
            test_case.name,
            ts.average_frame_advantage()
        );
    }
}

// ==========================================================================
// TimeSyncConfig Display Tests
// ==========================================================================

#[test]
fn test_time_sync_config_display() {
    let config = TimeSyncConfig { window_size: 30 };
    assert_eq!(config.to_string(), "TimeSyncConfig { window_size: 30 }");

    let config = TimeSyncConfig { window_size: 60 };
    assert_eq!(config.to_string(), "TimeSyncConfig { window_size: 60 }");
}

// ==========================================================================
// Edge Case Tests
// ==========================================================================

/// Test window_size of 0 is corrected to 1
#[test]
fn test_window_size_zero_corrected_to_one() {
    let config = TimeSyncConfig { window_size: 0 };
    let ts = TimeSync::with_config(config);

    assert_eq!(ts.window_size, 1, "Window size 0 should be corrected to 1");
    assert_eq!(ts.local.len(), 1, "Local vec should have length 1");
    assert_eq!(ts.remote.len(), 1, "Remote vec should have length 1");
}

#[test]
fn try_with_config_reports_allocation_failure_for_impossible_window() {
    let err = TimeSync::try_with_config(TimeSyncConfig {
        window_size: usize::MAX,
    })
    .unwrap_err();
    // `usize::MAX` is 32-bit on 32-bit targets; the diagnostic widens it.
    let expected = u64::try_from(usize::MAX).unwrap_or(u64::MAX);

    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: crate::InvalidRequestKind::AllocationFailed {
                context: "time_sync.local",
                requested_elements,
            }
        } if requested_elements == expected
    ));
}

#[test]
fn with_config_falls_back_to_one_frame_window_on_allocation_failure() {
    let ts = TimeSync::with_config(TimeSyncConfig {
        window_size: usize::MAX,
    });

    assert_eq!(ts.window_size, 1);
    assert_eq!(ts.local.len(), 1);
    assert_eq!(ts.remote.len(), 1);
}

/// Test window_size of 1 (minimum valid)
#[test]
fn test_window_size_minimum_one() {
    let config = TimeSyncConfig { window_size: 1 };
    let mut ts = TimeSync::with_config(config);

    // With window size 1, every frame overwrites the same index
    ts.advance_frame(Frame::new(0), 10, 5);
    assert_eq!(ts.average_frame_advantage(), -2); // (5 - 10) / 2 = -2.5 truncated

    ts.advance_frame(Frame::new(1), -10, 10);
    assert_eq!(ts.average_frame_advantage(), 10); // (10 - (-10)) / 2 = 10

    // Verify all frames map to index 0
    assert_eq!(ts.local[0], -10);
    assert_eq!(ts.remote[0], 10);
}

/// Test i32::MAX frame number doesn't cause panic
#[test]
fn test_large_frame_number() {
    let mut ts = TimeSync::default();

    // Very large frame number should work (modulo wraps)
    let large_frame = Frame::new(i32::MAX);
    ts.advance_frame(large_frame, 5, 10);

    // Should be stored at i32::MAX % 30 = 7
    let expected_index = (i32::MAX as usize) % 30;
    assert_eq!(
        ts.local[expected_index], 5,
        "Large frame value should map to index {}, got local[{}]={}",
        expected_index, expected_index, ts.local[expected_index]
    );
}

/// Test that extreme advantage values don't cause overflow in average calculation
#[test]
fn test_extreme_advantage_values() {
    let mut ts = TimeSync::default();

    // Fill with large but not overflowing values
    // 30 * 1000 = 30000, well within i32 range
    for i in 0..30 {
        ts.advance_frame(Frame::new(i), 1000, -1000);
    }

    let avg = ts.average_frame_advantage();
    assert_eq!(
        avg, -1000,
        "Average should be -1000 for local=1000, remote=-1000"
    );
}

/// Test mixed positive and negative values average correctly
#[test]
fn test_mixed_advantage_values() {
    let mut ts = TimeSync::default();

    // Alternate between positive and negative values
    for i in 0..30 {
        if i % 2 == 0 {
            ts.advance_frame(Frame::new(i), 10, -10);
        } else {
            ts.advance_frame(Frame::new(i), -10, 10);
        }
    }

    // Should average to 0 (equal positive and negative)
    let avg = ts.average_frame_advantage();
    assert_eq!(avg, 0, "Mixed values should average to 0");
}

/// Test frame=0 specifically (boundary case)
#[test]
fn test_frame_zero() {
    let mut ts = TimeSync::default();

    ts.advance_frame(Frame::new(0), 42, -42);

    assert_eq!(ts.local[0], 42, "Frame 0 should map to index 0");
    assert_eq!(ts.remote[0], -42, "Frame 0 should map to index 0");
}

// Methods that only tests call. They live here because the package leaves this file out (#1269).

impl TimeSync {
    /// Test-only: deterministically seeds the rolling window so that
    /// [`average_frame_advantage`](Self::average_frame_advantage) returns exactly
    /// `target`.
    ///
    /// Fills every remote slot with `2 * target` and every local slot with `0`,
    /// so the average reduces to `(remote_sum - local_sum) / (2 * count)`
    /// `= (2 * target * count) / (2 * count) = target`. This lets session-level
    /// tests pin a known frame advantage without running a full sync handshake.
    pub(crate) fn seed_average_for_tests(&mut self, target: i32) {
        let doubled = target.saturating_mul(2);
        self.remote.fill(doubled);
        self.local.fill(0);
        let count = i128::try_from(self.remote.len()).unwrap_or(i128::MAX);
        self.remote_sum = i128::from(doubled) * count;
        self.local_sum = 0;
    }
}
