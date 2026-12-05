//! Property tests for `InputQueue`.
//!
//! Moved out of `input_queue/mod.rs` as a behavior-preserving module
//! split (#593). The module path is unchanged.

use super::*;
use crate::test_config::miri_case_count;
use proptest::prelude::*;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Debug)]
struct TestInput {
    inp: u8,
}

struct TestConfig;

impl Config for TestConfig {
    type Input = TestInput;
    type State = Vec<u8>;
    type Address = SocketAddr;
}

fn test_queue(player_index: usize) -> InputQueue<TestConfig> {
    InputQueue::<TestConfig>::new(player_index)
        .expect("test_queue: InputQueue::new should succeed for valid player_index")
}

// Strategy for generating input values
fn input_value() -> impl Strategy<Value = u8> {
    any::<u8>()
}

// Strategy for generating number of frames to add (1-100)
fn frame_count() -> impl Strategy<Value = usize> {
    1usize..=100
}

// Strategy for generating frame delays (0-7)
fn frame_delay() -> impl Strategy<Value = usize> {
    0usize..=7
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]
    /// Property: Sequential inputs are always stored correctly
    #[test]
    fn prop_sequential_inputs_stored(
        count in frame_count(),
        seed in any::<u64>(),
    ) {
        let mut queue = test_queue(0);
        let mut rng = seed;

        // Add sequential inputs
        for i in 0..count as i32 {
            // Simple PRNG for deterministic "random" values
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let input_val = (rng >> 56) as u8;

            let input = PlayerInput::new(Frame::new(i), TestInput { inp: input_val });
            let result = queue.add_input(input);
            prop_assert_eq!(result, Frame::new(i));
        }

        prop_assert_eq!(queue.length, count);
        prop_assert_eq!(queue.last_added_frame, Frame::new(count as i32 - 1));
    }

    /// Property: Inputs can be retrieved after being added
    #[test]
    fn prop_input_retrieval(
        count in 1usize..=50,
    ) {
        let mut queue = test_queue(0);

        // Add inputs with frame number as value
        for i in 0..count as i32 {
            let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
            queue.add_input(input);
        }

        // Verify all inputs can be retrieved
        for i in 0..count as i32 {
            let confirmed = queue.confirmed_input(Frame::new(i)).unwrap();
            prop_assert_eq!(confirmed.input.inp, i as u8);
        }
    }

    /// Property: Discard preserves inputs after discard frame
    #[test]
    fn prop_discard_preserves_later_frames(
        total in 10usize..=50,
        discard_up_to in 0usize..=9,
    ) {
        let mut queue = test_queue(0);

        // Add inputs
        for i in 0..total as i32 {
            let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
            queue.add_input(input);
        }

        // Discard frames
        queue.discard_confirmed_frames(Frame::new(discard_up_to as i32));

        // All frames after discard_up_to should still be retrievable
        for i in (discard_up_to as i32 + 1)..(total as i32) {
            let result = queue.confirmed_input(Frame::new(i));
            prop_assert!(result.is_ok(), "Frame {} should be available", i);
        }
    }

    /// Property: Frame delay consistently shifts all inputs
    #[test]
    fn prop_frame_delay_shifts_inputs(
        delay in frame_delay(),
        count in 1usize..=30,
    ) {
        let mut queue = test_queue(0);
        queue.set_frame_delay(delay).expect("valid delay");

        // Add inputs
        for i in 0..count as i32 {
            let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
            queue.add_input(input);
        }

        // last_added_frame should be shifted by delay
        prop_assert_eq!(queue.last_added_frame, Frame::new((count as i32 - 1) + delay as i32));
    }

    /// Property: Prediction uses last confirmed input (RepeatLastConfirmed)
    /// This ensures determinism across peers because last_confirmed_input is synchronized.
    #[test]
    fn prop_prediction_uses_last_confirmed_input(
        count in 1usize..=20,
        last_value in input_value(),
    ) {
        let mut queue = test_queue(0);

        // Add inputs, with last one having specific value
        for i in 0..(count - 1) as i32 {
            let input = PlayerInput::new(Frame::new(i), TestInput { inp: 0 });
            queue.add_input(input);
        }
        // Add last input with known value - this becomes the last_confirmed_input
        let last_input = PlayerInput::new(
            Frame::new((count - 1) as i32),
            TestInput { inp: last_value },
        );
        queue.add_input(last_input);

        // Request frame beyond what we have
        let future_frame = Frame::new(count as i32 + 5);
        let (predicted, status) = queue.input(future_frame).expect("input");

        prop_assert_eq!(status, InputStatus::Predicted);
        // Prediction uses RepeatLastConfirmed, which returns last_confirmed_input
        prop_assert_eq!(predicted.inp, last_value);
    }

    /// Property: Queue length is bounded when regularly discarding old frames
    /// Note: The InputQueue asserts if length exceeds INPUT_QUEUE_LENGTH.
    /// In practice, discard_confirmed_frames() must be called regularly.
    #[test]
    fn prop_queue_length_bounded_with_discard(
        count in 1usize..=200,
    ) {
        let mut queue = test_queue(0);

        // Add inputs with periodic discard (simulating real usage)
        for i in 0..count as i32 {
            let input = PlayerInput::new(Frame::new(i), TestInput { inp: 0 });
            queue.add_input(input);

            // Discard old frames to prevent overflow (every 64 frames)
            if i > 64 && i % 32 == 0 {
                queue.discard_confirmed_frames(Frame::new(i - 32));
            }
        }

        // Length should never exceed INPUT_QUEUE_LENGTH
        prop_assert!(queue.length <= INPUT_QUEUE_LENGTH);
    }

    /// Property: Duplicate inputs are rejected
    #[test]
    fn prop_duplicate_inputs_rejected(
        frame in 0i32..100,
        value in input_value(),
    ) {
        let mut queue = test_queue(0);

        // Add inputs up to and including target frame
        for i in 0..=frame {
            let input = PlayerInput::new(Frame::new(i), TestInput { inp: value });
            queue.add_input(input);
        }

        let length_before = queue.length;

        // Try to add duplicate
        let duplicate = PlayerInput::new(Frame::new(frame), TestInput { inp: value });
        let result = queue.add_input(duplicate);

        prop_assert_eq!(result, Frame::NULL);
        prop_assert_eq!(queue.length, length_before);
    }

    /// Property: Non-sequential inputs are rejected
    #[test]
    fn prop_non_sequential_inputs_rejected(
        base_frame in 0i32..50,
        skip in 2i32..10,
    ) {
        let mut queue = test_queue(0);

        // Add inputs sequentially up to base_frame
        for i in 0..=base_frame {
            let input = PlayerInput::new(Frame::new(i), TestInput { inp: 0 });
            queue.add_input(input);
        }

        // Try to add non-sequential input (skipping frames)
        let skipped_frame = base_frame + skip;
        let input = PlayerInput::new(Frame::new(skipped_frame), TestInput { inp: 0 });
        let result = queue.add_input(input);

        prop_assert_eq!(result, Frame::NULL);
    }

    /// Property: First incorrect frame is detected when prediction differs
    #[test]
    fn prop_incorrect_frame_detection(
        count in 2usize..=20,
    ) {
        let mut queue = test_queue(0);

        // Add initial inputs with value 0
        for i in 0..(count - 1) as i32 {
            let input = PlayerInput::new(Frame::new(i), TestInput { inp: 0 });
            queue.add_input(input);
        }

        // Request the next frame (triggers prediction of 0)
        let predicted_frame = Frame::new((count - 1) as i32);
        let (predicted, _) = queue.input(predicted_frame).expect("input");
        prop_assert_eq!(predicted.inp, 0); // Prediction based on last input

        // Add actual input with DIFFERENT value
        let actual = PlayerInput::new(predicted_frame, TestInput { inp: 99 });
        queue.add_input(actual);

        // Should detect incorrect prediction
        prop_assert_eq!(queue.first_incorrect_frame(), predicted_frame);
    }

    /// Property: Reset prediction clears prediction state
    #[test]
    fn prop_reset_clears_state(
        count in 1usize..=10,
    ) {
        let mut queue = test_queue(0);

        // Add some inputs and trigger prediction
        for i in 0..count as i32 {
            let input = PlayerInput::new(Frame::new(i), TestInput { inp: 0 });
            queue.add_input(input);
        }
        let _ = queue.input(Frame::new(count as i32 + 5)).expect("input"); // Trigger prediction

        // Reset
        queue.reset_prediction();

        prop_assert_eq!(queue.prediction.frame, Frame::NULL);
        prop_assert_eq!(queue.first_incorrect_frame, Frame::NULL);
        prop_assert_eq!(queue.last_requested_frame, Frame::NULL);
    }
}
