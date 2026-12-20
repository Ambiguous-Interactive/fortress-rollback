use super::*;
use crate::test_config::miri_case_count;
use proptest::prelude::*;

/// Maximum frame value for property tests (keep tractable)
const MAX_FRAME: i32 = 10_000;

/// Maximum advantage value for property tests
const MAX_ADVANTAGE: i32 = 100;

/// Generate valid frame numbers (non-negative)
fn valid_frame() -> impl Strategy<Value = Frame> {
    (0..MAX_FRAME).prop_map(Frame::new)
}

/// Generate advantage values (can be negative)
fn advantage_value() -> impl Strategy<Value = i32> {
    -MAX_ADVANTAGE..=MAX_ADVANTAGE
}

/// Generate window sizes (reasonable range)
fn window_size() -> impl Strategy<Value = usize> {
    1..=100usize
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]
    /// Property: Window index is always in bounds.
    ///
    /// For any valid frame number and window size, the computed index
    /// (frame % window_size) must be within [0, window_size).
    #[test]
    fn prop_window_index_in_bounds(
        frame in valid_frame(),
        local_adv in advantage_value(),
        remote_adv in advantage_value(),
        window_size in window_size(),
    ) {
        let config = TimeSyncConfig { window_size };
        let mut ts = TimeSync::with_config(config);

        // This should not panic due to out-of-bounds access
        ts.advance_frame(frame, local_adv, remote_adv);

        // Verify the index computation
        let expected_index = frame.as_i32() as usize % window_size;
        prop_assert!(expected_index < window_size);
        prop_assert_eq!(ts.local[expected_index], local_adv);
        prop_assert_eq!(ts.remote[expected_index], remote_adv);
    }

    /// Property: Average is bounded by min/max of window values.
    ///
    /// The average frame advantage should be within a reasonable range
    /// given the input values.
    #[test]
    fn prop_average_bounded_by_inputs(
        local_adv in advantage_value(),
        remote_adv in advantage_value(),
    ) {
        let mut ts = TimeSync::default();

        // Fill entire window with same values
        for i in 0..30 {
            ts.advance_frame(Frame::new(i), local_adv, remote_adv);
        }

        let avg = ts.average_frame_advantage();
        let expected = (remote_adv - local_adv) / 2;

        // Should be exactly the expected value when window is uniform
        prop_assert_eq!(avg, expected);
    }

    /// Property: Average is deterministic.
    ///
    /// Same sequence of inputs produces same average.
    #[test]
    fn prop_average_deterministic(
        frames in proptest::collection::vec(
            (valid_frame(), advantage_value(), advantage_value()),
            1..100
        ),
    ) {
        let mut ts1 = TimeSync::default();
        let mut ts2 = TimeSync::default();

        for (frame, local, remote) in &frames {
            ts1.advance_frame(*frame, *local, *remote);
            ts2.advance_frame(*frame, *local, *remote);
        }

        prop_assert_eq!(
            ts1.average_frame_advantage(),
            ts2.average_frame_advantage(),
            "Same inputs should produce same average"
        );
    }

    /// Property: NULL frames don't modify state.
    ///
    /// Calling advance_frame with Frame::NULL should leave the window unchanged.
    #[test]
    fn prop_null_frame_no_effect(
        initial_frames in proptest::collection::vec(
            (0..30i32, advantage_value(), advantage_value()),
            10..30
        ),
    ) {
        let mut ts = TimeSync::default();

        // Initialize with known values
        for (frame_val, local, remote) in &initial_frames {
            ts.advance_frame(Frame::new(*frame_val), *local, *remote);
        }

        let avg_before = ts.average_frame_advantage();

        // Attempt update with NULL frame
        ts.advance_frame(Frame::NULL, 999, 999);

        let avg_after = ts.average_frame_advantage();

        // Average should be unchanged (NULL frame is skipped)
        prop_assert_eq!(avg_before, avg_after, "NULL frame should not modify state");
    }

    /// Property: Negative frames don't modify state.
    ///
    /// Calling advance_frame with negative frame should leave the window unchanged.
    #[test]
    fn prop_negative_frame_no_effect(
        initial_frames in proptest::collection::vec(
            (0..30i32, advantage_value(), advantage_value()),
            10..30
        ),
        neg_frame in -1000..-1i32,
    ) {
        let mut ts = TimeSync::default();

        // Initialize with known values
        for (frame_val, local, remote) in &initial_frames {
            ts.advance_frame(Frame::new(*frame_val), *local, *remote);
        }

        let avg_before = ts.average_frame_advantage();

        // Attempt update with negative frame
        ts.advance_frame(Frame::new(neg_frame), 999, 999);

        let avg_after = ts.average_frame_advantage();

        prop_assert_eq!(avg_before, avg_after, "Negative frame should not modify state");
    }

    /// Property: Window slides correctly.
    ///
    /// Older values should be overwritten as new frames advance beyond the window.
    #[test]
    fn prop_window_slides(window_size in 5..50usize) {
        let config = TimeSyncConfig { window_size };
        let mut ts = TimeSync::with_config(config);

        // Fill window with local advantage = 10
        for i in 0..window_size {
            ts.advance_frame(Frame::new(i as i32), 10, -10);
        }

        let avg_initial = ts.average_frame_advantage();

        // Now overwrite with local advantage = -10 (remote advantage)
        for i in 0..window_size {
            ts.advance_frame(Frame::new((window_size + i) as i32), -10, 10);
        }

        let avg_after = ts.average_frame_advantage();

        // The window should have completely different values now
        // Initial: local=10, remote=-10 => avg = (-10 - 10) / 2 = -10
        // After: local=-10, remote=10 => avg = (10 - (-10)) / 2 = 10
        prop_assert_eq!(avg_initial, -10, "Initial average incorrect");
        prop_assert_eq!(avg_after, 10, "After-slide average incorrect");
    }

    /// Property: Average formula is mathematically correct.
    ///
    /// average = (remote_avg - local_avg) / 2
    #[test]
    fn prop_average_formula_correct(
        local_adv in advantage_value(),
        remote_adv in advantage_value(),
    ) {
        let mut ts = TimeSync::default();

        // Fill with uniform values
        for i in 0..30 {
            ts.advance_frame(Frame::new(i), local_adv, remote_adv);
        }

        let avg = ts.average_frame_advantage();

        // Expected: (remote - local) / 2
        // Note: integer division truncates toward zero
        let expected = (remote_adv - local_adv) / 2;
        prop_assert_eq!(avg, expected);
    }

    /// Property: Custom window size is respected.
    #[test]
    fn prop_custom_window_size_respected(window_size in 1..100usize) {
        let config = TimeSyncConfig { window_size };
        let ts = TimeSync::with_config(config);

        prop_assert_eq!(ts.window_size, window_size);
        prop_assert_eq!(ts.local.len(), window_size);
        prop_assert_eq!(ts.remote.len(), window_size);
    }
}
