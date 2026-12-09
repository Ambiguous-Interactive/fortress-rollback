//! Core tests for `InputQueue`.
//!
//! Moved out of `input_queue/mod.rs` as a behavior-preserving module
//! split (#593). The module path is unchanged.

use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

use super::*;

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Debug)]
struct TestInput {
    inp: u8,
}

#[derive(Clone, Debug)]
struct TestConfig;

impl Config for TestConfig {
    type Input = TestInput;
    type State = Vec<u8>;
    type Address = SocketAddr;
}

/// Helper to create a test queue, unwrapping the Option for test convenience.
fn test_queue(player_index: usize) -> InputQueue<TestConfig> {
    InputQueue::<TestConfig>::new(player_index).expect("Failed to create test queue")
}

/// Helper to assert that every queue field remains unchanged.
#[track_caller]
fn assert_queue_unchanged(queue: &InputQueue<TestConfig>, before: &InputQueue<TestConfig>) {
    assert_eq!(queue.head, before.head);
    assert_eq!(queue.tail, before.tail);
    assert_eq!(queue.length, before.length);
    assert_eq!(queue.first_frame, before.first_frame);
    assert_eq!(queue.last_added_frame, before.last_added_frame);
    assert_eq!(queue.first_incorrect_frame, before.first_incorrect_frame);
    assert_eq!(queue.last_requested_frame, before.last_requested_frame);
    assert_eq!(queue.frame_delay, before.frame_delay);
    assert_eq!(queue.player_index, before.player_index);
    assert_eq!(queue.queue_length, before.queue_length);
    assert_eq!(queue.inputs, before.inputs);
    assert_eq!(queue.prediction, before.prediction);
    assert_eq!(queue.last_confirmed_input, before.last_confirmed_input);
    assert_eq!(queue.reclaimed_floor_input, before.reclaimed_floor_input);
    assert_eq!(queue.frozen, before.frozen);
}

#[test]
fn circular_index_add_advances_without_wrap() {
    assert_eq!(circular_index_add(2, 3, 8), Some(5));
}

#[test]
fn circular_index_add_wraps_without_overflow() {
    assert_eq!(circular_index_add(6, 5, 8), Some(3));
}

#[test]
fn circular_index_add_handles_huge_offset() {
    assert_eq!(
        circular_index_add(usize::MAX - 2, usize::MAX - 1, usize::MAX),
        Some(usize::MAX - 3)
    );
}

#[test]
fn circular_index_add_rejects_invalid_modulus_or_index() {
    assert_eq!(circular_index_add(0, 1, 0), None);
    assert_eq!(circular_index_add(8, 1, 8), None);
}

#[test]
fn frame_distance_usize_rejects_overflow_or_negative_distance() {
    assert_eq!(
        frame_distance_usize(Frame::NULL, Frame::new(i32::MAX)),
        None
    );
    assert_eq!(frame_distance_usize(Frame::new(10), Frame::new(5)), None);
}

#[test]
fn input_rejects_overflowing_request_distance_without_panic() {
    let mut queue = test_queue(0);

    let result = queue.input(Frame::new(i32::MAX));

    assert!(result.is_none());
}

#[test]
fn discard_confirmed_frames_reports_index_and_offset_guard_failures() {
    let observer = std::sync::Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope =
        crate::telemetry::push_violation_observer(std::sync::Arc::clone(&observer)
            as std::sync::Arc<dyn crate::telemetry::ViolationObserver>);

    let mut overflow = test_queue(0);
    overflow.tail = 0;
    overflow.head = 1;
    overflow.length = 2;
    overflow.inputs[0] = PlayerInput::new(Frame::new(i32::MIN + 1), TestInput { inp: 0 });
    overflow.last_added_frame = Frame::new(200);
    overflow.discard_confirmed_frames(Frame::new(100));

    let mut oversized = test_queue(0);
    oversized.tail = 0;
    oversized.head = 2;
    oversized.length = 2;
    oversized.inputs[0] = PlayerInput::new(Frame::new(0), TestInput { inp: 0 });
    oversized.last_added_frame = Frame::new(10);
    oversized.discard_confirmed_frames(Frame::new(5));

    let mut misaligned = test_queue(0);
    misaligned.queue_length = 127;
    misaligned.tail = 127;
    misaligned.head = 0;
    misaligned.length = 2;
    misaligned.inputs[127] = PlayerInput::new(Frame::new(0), TestInput { inp: 0 });
    misaligned.last_added_frame = Frame::new(10);
    misaligned.discard_confirmed_frames(Frame::new(1));

    let messages: Vec<String> = observer
        .violations()
        .into_iter()
        .map(|violation| violation.message)
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("Discard frame distance")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message.contains("Discard offset 5 exceeds queue length 2")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message.contains("Failed to advance tail 127 by 1")),
        "{messages:?}"
    );
}

#[test]
fn input_reports_offset_mapping_and_prediction_bookkeeping_failures() {
    let observer = std::sync::Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope =
        crate::telemetry::push_violation_observer(std::sync::Arc::clone(&observer)
            as std::sync::Arc<dyn crate::telemetry::ViolationObserver>);

    let mut unmapped = test_queue(0);
    unmapped.queue_length = 127;
    unmapped.tail = 127;
    unmapped.length = 2;
    unmapped.inputs[127] = PlayerInput::new(Frame::new(0), TestInput { inp: 0 });
    assert!(unmapped.input(Frame::new(1)).is_none());

    let mut mismatched = test_queue(0);
    mismatched.tail = 127;
    mismatched.length = 2;
    mismatched.inputs[127] = PlayerInput::new(Frame::new(0), TestInput { inp: 0 });
    mismatched.inputs[0] = PlayerInput::new(Frame::new(99), TestInput { inp: 0 });
    assert!(mismatched.input(Frame::new(1)).is_none());

    let mut null_prediction = test_queue(0);
    null_prediction.tail = 0;
    null_prediction.length = 1;
    null_prediction.inputs[0] = PlayerInput::new(Frame::new(0), TestInput { inp: 0 });
    // A corrupted last-added frame of -2 makes the synthesized prediction
    // entry frame -1 (NULL), taking the defense-in-depth prediction guard.
    null_prediction.last_added_frame = Frame::new(-2);
    assert!(null_prediction.input(Frame::new(1)).is_none());

    let messages: Vec<String> = observer
        .violations()
        .into_iter()
        .map(|violation| violation.message)
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("Failed to map requested-frame offset 1")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message.contains("Prediction frame is null")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message.contains("Circular buffer index mismatch")),
        "{messages:?}"
    );
}

#[test]
fn add_input_by_frame_reports_structural_guard_failures() {
    let observer = std::sync::Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope =
        crate::telemetry::push_violation_observer(std::sync::Arc::clone(&observer)
            as std::sync::Arc<dyn crate::telemetry::ViolationObserver>);

    let mut non_sequential = test_queue(0);
    non_sequential.last_added_frame = Frame::new(0);
    assert!(!non_sequential.add_input_by_frame(
        PlayerInput::new(Frame::new(5), TestInput { inp: 5 }),
        Frame::new(5),
        None
    ));

    let mut underflow = test_queue(0);
    underflow.last_added_frame = Frame::NULL;
    assert!(!underflow.add_input_by_frame(
        PlayerInput::new(Frame::new(i32::MIN), TestInput { inp: 0 }),
        Frame::new(i32::MIN),
        None
    ));

    let mut missing_previous = test_queue(0);
    missing_previous.last_added_frame = Frame::new(0);
    missing_previous.head = 0;
    missing_previous.inputs.clear();
    assert!(!missing_previous.add_input_by_frame(
        PlayerInput::new(Frame::new(1), TestInput { inp: 1 }),
        Frame::new(1),
        None
    ));

    let mut missing_tail = test_queue(0);
    missing_tail.length = missing_tail.queue_length;
    missing_tail.tail = missing_tail.queue_length;
    assert!(!missing_tail.add_input_by_frame(
        PlayerInput::new(Frame::new(0), TestInput { inp: 0 }),
        Frame::new(0),
        None
    ));

    let mut tail_advance = test_queue(0);
    tail_advance.queue_length = 127;
    tail_advance.tail = 127;
    tail_advance.length = 127;
    tail_advance.inputs[127] = PlayerInput::new(Frame::new(0), TestInput { inp: 0 });
    assert!(!tail_advance.add_input_by_frame(
        PlayerInput::new(Frame::new(0), TestInput { inp: 0 }),
        Frame::new(0),
        Some(Frame::new(0))
    ));

    let mut invalid_head = test_queue(0);
    invalid_head.head = 128;
    assert!(!invalid_head.add_input_by_frame(
        PlayerInput::new(Frame::new(0), TestInput { inp: 0 }),
        Frame::new(0),
        None
    ));

    let mut head_advance = test_queue(0);
    head_advance.queue_length = 127;
    head_advance.head = 127;
    assert!(!head_advance.add_input_by_frame(
        PlayerInput::new(Frame::new(0), TestInput { inp: 0 }),
        Frame::new(0),
        None
    ));

    let mut length_overflow = test_queue(0);
    length_overflow.length = usize::MAX;
    assert!(!length_overflow.add_input_by_frame(
        PlayerInput::new(Frame::new(0), TestInput { inp: 0 }),
        Frame::new(0),
        None
    ));

    let mut queue_overflow = test_queue(0);
    queue_overflow.length = 200;
    assert!(!queue_overflow.add_input_by_frame(
        PlayerInput::new(Frame::new(0), TestInput { inp: 0 }),
        Frame::new(0),
        None
    ));

    let mut realigned = test_queue(0);
    realigned.last_added_frame = Frame::new(0);
    realigned.inputs[127] = PlayerInput::new(Frame::new(0), TestInput { inp: 0 });
    realigned.prediction = PlayerInput::new(Frame::new(5), TestInput { inp: 0 });
    assert!(realigned.add_input_by_frame(
        PlayerInput::new(Frame::new(1), TestInput { inp: 1 }),
        Frame::new(1),
        None
    ));

    let messages: Vec<String> = observer
        .violations()
        .into_iter()
        .map(|violation| violation.message)
        .collect();
    for expected in [
        "Input frame 5 is not sequential",
        "Frame underflow in InputQueue::add_input_by_frame prev",
        "Invalid previous_position 127 in add_input_by_frame",
        "Invalid tail index 128 while reclaiming",
        "Failed to advance tail 127 while reclaiming",
        "Invalid head index 128 in add_input_by_frame",
        "Failed to advance head 127 within queue length 127",
        "Queue length overflow while adding input",
        "Queue overflow: length 201 exceeds capacity 128",
        "Frame 1 doesn't match prediction frame 5",
    ] {
        assert!(
            messages.iter().any(|message| message.contains(expected)),
            "missing {expected:?}: {messages:?}"
        );
    }
}

#[test]
#[cfg(feature = "hot-join")]
fn advance_queue_head_and_reset_report_invalid_positions() {
    let observer = std::sync::Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope =
        crate::telemetry::push_violation_observer(std::sync::Arc::clone(&observer)
            as std::sync::Arc<dyn crate::telemetry::ViolationObserver>);

    let mut advance = test_queue(0);
    advance.first_frame = false;
    advance.head = 0;
    advance.inputs.clear();
    assert_eq!(advance.advance_queue_head(Frame::new(1), None), Frame::NULL);

    let mut phantom = test_queue(0);
    phantom.frame_delay = 0;
    phantom.inputs.clear();
    phantom.reset_to_frame(Frame::new(1));

    let messages: Vec<String> = observer
        .violations()
        .into_iter()
        .map(|violation| violation.message)
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("Invalid previous_position 127 in advance_queue_head")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message.contains("phantom previous slot index 0 out of bounds")),
        "{messages:?}"
    );
}

#[test]
fn advance_queue_head_gap_fill_reports_missing_previous_slot() {
    let observer = std::sync::Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope =
        crate::telemetry::push_violation_observer(std::sync::Arc::clone(&observer)
            as std::sync::Arc<dyn crate::telemetry::ViolationObserver>);
    let mut queue = test_queue(0);
    // A first input at frame 5 forces the initial-delay gap fill. Removing
    // the ring storage makes the replication source unaddressable, which the
    // fill loop must report rather than reading a stale slot.
    queue.first_frame = true;
    queue.head = 0;
    queue.inputs.clear();

    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(5), TestInput { inp: 1 })),
        Frame::NULL
    );
    assert!(
        observer
            .violations()
            .iter()
            .any(|violation| violation.message.contains("in gap fill loop")),
        "the unaddressable gap-fill source must be reported"
    );
}

#[test]
#[cfg(feature = "hot-join")]
fn reset_to_frame_reports_delayed_frame_underflow() {
    let observer = std::sync::Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope =
        crate::telemetry::push_violation_observer(std::sync::Arc::clone(&observer)
            as std::sync::Arc<dyn crate::telemetry::ViolationObserver>);
    let mut queue = test_queue(0);
    // A delay whose signed width is negative makes `delayed - 1` underflow.
    // Real callers validate the delay; this stages the internal-corruption
    // case the checked subtraction exists for.
    queue.frame_delay = 2_147_483_648;

    queue.reset_to_frame(Frame::new(0));

    assert!(
        observer.violations().iter().any(|violation| violation
            .message
            .contains("reset_to_frame last_added_frame underflowed")),
        "the delayed-frame underflow must be reported"
    );
}

#[test]
fn test_add_input_wrong_frame() {
    let mut queue = test_queue(0);
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 0 });
    assert_eq!(queue.add_input(input), Frame::new(0)); // fine
    let input_wrong_frame = PlayerInput::new(Frame::new(3), TestInput { inp: 0 });
    assert_eq!(queue.add_input(input_wrong_frame), Frame::NULL); // input dropped
}

#[test]
fn test_add_input_twice() {
    let mut queue = test_queue(0);
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 0 });
    assert_eq!(queue.add_input(input), Frame::new(0)); // fine
    assert_eq!(queue.add_input(input), Frame::NULL); // input dropped
}

#[test]
fn test_add_input_sequentially() {
    let mut queue = test_queue(0);
    for i in 0..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 0 });
        queue.add_input(input);
        assert_eq!(queue.last_added_frame, Frame::new(i));
        assert_eq!(queue.length, (i + 1) as usize);
    }
}

#[test]
fn test_input_sequentially() {
    let mut queue = test_queue(0);
    for i in 0..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
        assert_eq!(queue.last_added_frame, Frame::new(i));
        assert_eq!(queue.length, (i + 1) as usize);
        let (input_in_queue, _status) = queue
            .input(Frame::new(i))
            .expect("input should be available");
        assert_eq!(input_in_queue.inp, i as u8);
    }
}

#[test]
fn test_delayed_inputs() {
    let mut queue = test_queue(0);
    let delay: i32 = 2;
    queue.set_frame_delay(delay as usize).expect("valid delay");
    for i in 0..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
        assert_eq!(queue.last_added_frame, Frame::new(i + delay));
        assert_eq!(queue.length, (i + delay + 1) as usize);
        let (input_in_queue, _status) = queue
            .input(Frame::new(i))
            .expect("input should be available");
        let correct_input = std::cmp::max(0, i - delay) as u8;
        assert_eq!(input_in_queue.inp, correct_input);
    }
}

#[test]
fn test_confirmed_input_success() {
    let mut queue = test_queue(0);
    // Add inputs for frames 0-4
    for i in 0..5i32 {
        let input = PlayerInput::new(
            Frame::new(i),
            TestInput {
                inp: (i * 10) as u8,
            },
        );
        queue.add_input(input);
    }
    // Retrieve confirmed input for frame 2
    let confirmed = queue.confirmed_input(Frame::new(2)).unwrap();
    assert_eq!(confirmed.frame, Frame::new(2));
    assert_eq!(confirmed.input.inp, 20);
}

#[test]
fn test_confirmed_input_not_found() {
    let mut queue = test_queue(0);
    // Add inputs for frames 0-2
    for i in 0..3i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }
    // Try to get input for frame 10 which doesn't exist
    let result = queue.confirmed_input(Frame::new(10));
    assert!(result.is_err());
}

#[test]
fn confirmed_input_rejects_negative_frames_instead_of_wrapping() {
    let queue = test_queue(0);
    for frame in [Frame::NULL, Frame::new(-5)] {
        assert!(
            matches!(
                queue.confirmed_input(frame),
                Err(FortressError::InvalidRequestStructured {
                    kind: InvalidRequestKind::NoConfirmedInput { frame: rejected },
                }) if rejected == frame
            ),
            "negative frame {frame:?} must not wrap into a ring slot"
        );
    }
}

#[test]
fn test_discard_confirmed_frames_partial() {
    let mut queue = test_queue(0);
    // Add 10 inputs
    for i in 0..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }
    assert_eq!(queue.length, 10);

    // Discard frames up to 5
    queue.discard_confirmed_frames(Frame::new(5));

    // Should have discarded frames 0-4, keeping 5-9 (5 frames)
    assert_eq!(queue.length, 5);

    // Frame 5 should still be retrievable
    queue.confirmed_input(Frame::new(5)).unwrap();
}

#[test]
fn test_discard_confirmed_frames_all_but_one() {
    let mut queue = test_queue(0);
    // Add 10 inputs
    for i in 0..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }

    // Discard all frames (should keep at least the most recent)
    queue.discard_confirmed_frames(Frame::new(100));
    assert_eq!(queue.length, 1);
}

/// Chunk-N5 noise downgrade (S34 residual 5): discarding on an EMPTY
/// queue is a quiet no-op — nothing exists to discard, so no arm runs
/// and no state changes. The reactivation shape (a hot-join reopened
/// queue is `reset_to_frame`-blanked to `length == 0` while the
/// session's confirmed frame still trails the slot's first
/// post-reactivation input) used to land in the offset arm with an
/// Error-severity "Discard offset N exceeds queue length 0" violation
/// on every survivor advance, and the `frame >= last_added_frame` arm
/// would have fabricated `length = 1` out of a blanked slot.
#[cfg(feature = "hot-join")]
#[test]
fn discard_confirmed_frames_on_empty_queue_is_quiet_noop() {
    let mut queue = test_queue(0);
    queue.reset_to_frame(Frame::new(11));
    assert_eq!(queue.length, 0, "reset_to_frame blanks the ring");
    let (head, tail, last_added) = (queue.head, queue.tail, queue.last_added_frame);

    // The reactivation-window shape: discard below the activation frame
    // (the offset arm's noise trigger pre-downgrade)...
    queue.discard_confirmed_frames(Frame::new(9));
    // ...and at/above last_added (the arm that would fabricate
    // `length = 1` from a blanked slot).
    queue.discard_confirmed_frames(Frame::new(11));

    assert_eq!(queue.length, 0, "an empty queue stays empty");
    assert_eq!(
        (queue.head, queue.tail, queue.last_added_frame),
        (head, tail, last_added),
        "the no-op leaves the ring untouched"
    );
    // The queue still accepts its repositioned first input normally.
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(11), TestInput { inp: 7 })),
        Frame::new(11)
    );
}

/// Test that discard_confirmed_frames keeps the most recent input accessible
/// and maintains proper circular buffer invariants.
#[test]
fn test_discard_all_but_one_preserves_most_recent() {
    let mut queue = test_queue(0);

    // Add 5 inputs
    for i in 0..5i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }

    // Before discard: head=5, tail=0, length=5
    assert_eq!(queue.length, 5);
    assert_eq!(queue.head, 5);
    assert_eq!(queue.tail, 0);

    // Discard all - this triggers the "keep most recent" logic
    queue.discard_confirmed_frames(Frame::new(100));

    // Length should be 1 (keeping the most recent input)
    assert_eq!(queue.length, 1);

    // After fix: tail should point to the last input (head - 1 = 4)
    // This maintains the invariant: length = head - tail = 5 - 4 = 1
    assert_eq!(queue.tail, 4);
    assert_eq!(queue.head, 5);

    // Verify the invariants now pass
    assert!(
        queue.check_invariants().is_ok(),
        "Invariants should pass after discard_all_but_one"
    );

    // The most recent input (frame 4) should still be accessible
    let confirmed = queue.confirmed_input(Frame::new(4)).unwrap();
    assert_eq!(confirmed.input.inp, 4);
}

/// Regression test: discard_confirmed_frames with head at position 0 (wraparound edge case)
#[test]
fn test_discard_all_but_one_with_head_at_zero() {
    let mut queue = test_queue(0);

    // Fill the queue completely and then some to cause head wraparound
    // INPUT_QUEUE_LENGTH = 128, so adding 128 inputs will put head at 0
    for i in 0..128i32 {
        let input = PlayerInput::new(
            Frame::new(i),
            TestInput {
                inp: (i % 256) as u8,
            },
        );
        queue.add_input(input);
    }

    // Head should now be at 0 (wrapped around)
    assert_eq!(queue.head, 0);
    assert_eq!(queue.length, 128);

    // Discard all but most recent
    queue.discard_confirmed_frames(Frame::new(1000));

    // Should keep exactly 1 input
    assert_eq!(queue.length, 1);

    // Tail should be at 127 (head - 1 with wraparound: 0 - 1 = -1 -> 127)
    assert_eq!(queue.tail, 127);

    // Invariants should pass
    assert!(
        queue.check_invariants().is_ok(),
        "Invariants should pass with head at 0"
    );

    // The most recent input (frame 127) should be accessible
    let confirmed = queue.confirmed_input(Frame::new(127)).unwrap();
    assert_eq!(confirmed.input.inp, 127);
}

/// Regression test: multiple consecutive discard_all_but_one operations maintain invariants
#[test]
fn test_multiple_discards_maintain_invariants() {
    let mut queue = test_queue(0);

    for cycle in 0..3 {
        // Add some inputs
        for i in 0..10i32 {
            let frame = Frame::new(cycle * 10 + i);
            let input = PlayerInput::new(frame, TestInput { inp: i as u8 });
            queue.add_input(input);
        }

        // Discard all but most recent
        queue.discard_confirmed_frames(Frame::new(10000));

        // Should have exactly 1 input
        assert_eq!(queue.length, 1, "Cycle {} should have length 1", cycle);

        // Invariants should pass
        assert!(
            queue.check_invariants().is_ok(),
            "Invariants should pass after cycle {}",
            cycle
        );
    }
}

/// Regression test: verify discard preserves the correct frame value, not just any input
#[test]
fn test_discard_all_preserves_correct_frame_value() {
    let mut queue = test_queue(0);

    // Add inputs with unique values to verify we keep the RIGHT one
    for i in 0..5i32 {
        let input = PlayerInput::new(
            Frame::new(i),
            TestInput {
                inp: (i * 10 + 5) as u8,
            },
        );
        queue.add_input(input);
    }

    // Last added is frame 4, with value 45
    queue.discard_confirmed_frames(Frame::new(100));

    assert_eq!(queue.length, 1);

    // Verify we kept frame 4 with value 45
    let input = queue.confirmed_input(Frame::new(4)).unwrap();
    assert_eq!(input.input.inp, 45);
    assert_eq!(input.frame, Frame::new(4));
}

/// Regression test: full lifecycle of add -> discard -> add maintains invariants
#[test]
fn test_full_lifecycle_maintains_invariants() {
    let mut queue = test_queue(0);

    // Phase 1: Add initial inputs
    for i in 0..5i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }
    assert!(queue.check_invariants().is_ok(), "Phase 1 invariants");

    // Phase 2: Partial discard
    queue.discard_confirmed_frames(Frame::new(2));
    assert!(queue.check_invariants().is_ok(), "Phase 2 invariants");

    // Phase 3: Add more inputs
    for i in 5..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }
    assert!(queue.check_invariants().is_ok(), "Phase 3 invariants");

    // Phase 4: Discard all but one
    queue.discard_confirmed_frames(Frame::new(100));
    assert!(queue.check_invariants().is_ok(), "Phase 4 invariants");
    assert_eq!(queue.length, 1);

    // Phase 5: Continue adding
    for i in 10..15i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }
    assert!(queue.check_invariants().is_ok(), "Phase 5 invariants");

    // Should now have 6 inputs (1 kept + 5 new)
    assert_eq!(queue.length, 6);
}

#[test]
fn test_discard_confirmed_frames_respects_last_requested() {
    let mut queue = test_queue(0);
    // Add 10 inputs
    for i in 0..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }

    // Request frame 3 (this sets last_requested_frame)
    let _ = queue.input(Frame::new(3)).expect("input");

    // Try to discard up to frame 8, but should only discard up to 3
    queue.discard_confirmed_frames(Frame::new(8));

    // Frame 3 should still be available
    queue.confirmed_input(Frame::new(3)).unwrap();
}

#[test]
fn test_discard_nothing_when_frame_before_tail() {
    let mut queue = test_queue(0);
    // Add inputs for frames 0-9
    for i in 0..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }
    let initial_length = queue.length;

    // Discard frame -1 (before any frames)
    queue.discard_confirmed_frames(Frame::new(-1));

    // Nothing should be discarded
    assert_eq!(queue.length, initial_length);
}

#[test]
fn test_reset_prediction() {
    let mut queue = test_queue(0);
    // Add a couple of inputs
    for i in 0..3i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }

    // Request a frame beyond what we have (triggers prediction)
    let (_, status) = queue.input(Frame::new(5)).expect("input");
    assert_eq!(status, InputStatus::Predicted);
    assert!(queue.prediction.frame.as_i32() >= 0);

    // Reset prediction
    queue.reset_prediction();
    assert_eq!(queue.prediction.frame, Frame::NULL);
    assert_eq!(queue.first_incorrect_frame, Frame::NULL);
    assert_eq!(queue.last_requested_frame, Frame::NULL);
}

#[test]
fn test_prediction_returns_last_confirmed_input() {
    let mut queue = test_queue(0);
    // Add inputs with specific values
    for i in 0..3i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 42 }); // All inputs are 42
        queue.add_input(input);
    }

    // Request frame 5 (beyond what we have)
    let (predicted_input, status) = queue.input(Frame::new(5)).expect("input");
    assert_eq!(status, InputStatus::Predicted);
    // Prediction uses RepeatLastConfirmed - returns last confirmed input (42)
    assert_eq!(predicted_input.inp, 42);
}

#[test]
fn test_first_incorrect_frame_detection() {
    let mut queue = test_queue(0);
    // Add initial input with a specific value
    let input0 = PlayerInput::new(Frame::new(0), TestInput { inp: 10 });
    queue.add_input(input0);

    // Request frame 1 (triggers prediction using RepeatLastConfirmed = 10)
    let (predicted, status) = queue.input(Frame::new(1)).expect("input");
    assert_eq!(status, InputStatus::Predicted);
    assert_eq!(predicted.inp, 10); // Predicted to be last confirmed (10)

    // Now add the actual input for frame 1 with DIFFERENT value
    let input1 = PlayerInput::new(Frame::new(1), TestInput { inp: 99 }); // Different from 10!
    queue.add_input(input1);

    // The first incorrect frame should be detected (prediction was 10, actual was 99)
    assert_eq!(queue.first_incorrect_frame(), Frame::new(1));
}

#[test]
fn test_first_incorrect_frame_correct_prediction() {
    let mut queue = test_queue(0);
    // Add initial input with specific value
    let input0 = PlayerInput::new(Frame::new(0), TestInput { inp: 42 });
    queue.add_input(input0);

    // Request frame 1 (triggers prediction using RepeatLastConfirmed = 42)
    let _ = queue.input(Frame::new(1)).expect("input");

    // Add actual input for frame 1 with SAME value (correct prediction)
    let input1 = PlayerInput::new(Frame::new(1), TestInput { inp: 42 }); // Same as prediction
    queue.add_input(input1);

    // No incorrect frame should be detected
    assert_eq!(queue.first_incorrect_frame(), Frame::NULL);
}

#[test]
fn test_queue_wraparound() {
    let mut queue = test_queue(0);

    // Add more inputs than queue capacity to test wraparound
    // We add INPUT_QUEUE_LENGTH inputs, then discard some, then add more
    for i in 0..64i32 {
        let input = PlayerInput::new(
            Frame::new(i),
            TestInput {
                inp: (i % 256) as u8,
            },
        );
        queue.add_input(input);
    }

    // Discard old frames
    queue.discard_confirmed_frames(Frame::new(60));

    // Add more inputs that will wrap around
    for i in 64..100i32 {
        let input = PlayerInput::new(
            Frame::new(i),
            TestInput {
                inp: (i % 256) as u8,
            },
        );
        queue.add_input(input);
    }

    // Verify we can still retrieve the most recent inputs
    let confirmed = queue.confirmed_input(Frame::new(99)).unwrap();
    assert_eq!(confirmed.input.inp, 99);
}

#[test]
fn test_input_returns_confirmed_status() {
    let mut queue = test_queue(0);
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 5 });
    queue.add_input(input);

    let (retrieved, status) = queue.input(Frame::new(0)).expect("input");
    assert_eq!(status, InputStatus::Confirmed);
    assert_eq!(retrieved.inp, 5);
}

#[test]
fn test_input_returns_predicted_status() {
    let mut queue = test_queue(0);
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 5 });
    queue.add_input(input);

    // Request frame beyond what we have
    let (_, status) = queue.input(Frame::new(10)).expect("input");
    assert_eq!(status, InputStatus::Predicted);
}

#[test]
fn test_frame_delay_change_increase() {
    let mut queue = test_queue(0);

    // Start with delay of 2 from the beginning
    queue.set_frame_delay(2).expect("valid delay");

    // Add first input (frame 0)
    let input0 = PlayerInput::new(Frame::new(0), TestInput { inp: 1 });
    queue.add_input(input0);
    // With delay 2, frame 0 becomes frame 2 in the queue
    assert_eq!(queue.last_added_frame, Frame::new(2));

    // Add second input (frame 1)
    let input1 = PlayerInput::new(Frame::new(1), TestInput { inp: 2 });
    queue.add_input(input1);
    // With delay 2, frame 1 becomes frame 3 in the queue
    assert_eq!(queue.last_added_frame, Frame::new(3));
}

/// Increasing frame delay mid-session replicates the most recently added
/// input across the new gap so subsequent sequential inputs continue to be
/// accepted at `input.frame + new_delay == last_added_frame + 1`.
#[test]
fn test_frame_delay_increase_mid_session_replicates_last_input() {
    let mut queue = test_queue(0);

    // Add inputs at frames 0..=2 with delay 0.
    for i in 0..=2i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        assert_eq!(queue.add_input(input), Frame::new(i));
    }
    assert_eq!(queue.last_added_frame, Frame::new(2));

    // Increase delay mid-session to 2. Two filler frames (3 and 4) should be
    // replicated from the last input (frame 2, inp=2).
    queue.set_frame_delay(2).expect("increase mid-session ok");
    assert_eq!(queue.last_added_frame, Frame::new(4));

    // Replicated frames should be confirmable and equal to the previous input.
    let frame3 = queue
        .confirmed_input(Frame::new(3))
        .expect("frame 3 replicated");
    let frame4 = queue
        .confirmed_input(Frame::new(4))
        .expect("frame 4 replicated");
    assert_eq!(frame3.input.inp, 2);
    assert_eq!(frame4.input.inp, 2);

    // Adding a new input at frame 3 (with delay 2) should land at frame 5.
    let new_input = PlayerInput::new(Frame::new(3), TestInput { inp: 99 });
    assert_eq!(queue.add_input(new_input), Frame::new(5));
    assert_eq!(queue.last_added_frame, Frame::new(5));
    let frame5 = queue.confirmed_input(Frame::new(5)).expect("frame 5 added");
    assert_eq!(frame5.input.inp, 99);
}

/// Decreasing frame delay mid-session is unsupported and must return a
/// `InputDelayDecreaseUnsupported` error.
#[test]
fn test_frame_delay_decrease_mid_session_returns_error() {
    let mut queue = test_queue(0);
    queue.set_frame_delay(2).expect("initial delay 2");

    // Add a single input so we are mid-session.
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 1 });
    queue.add_input(input);
    let before = queue.clone();

    let err = queue
        .set_frame_delay(1)
        .expect_err("decrease should be rejected");
    match err {
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::InputDelayDecreaseUnsupported { current, requested },
        } => {
            assert_eq!(current, 2);
            assert_eq!(requested, 1);
        },
        other => panic!("unexpected error variant: {other:?}"),
    }
    assert_queue_unchanged(&queue, &before);
}

/// Increasing frame delay mid-session must be transactional: if the queue
/// cannot accept all filler frames, no filler frame or delay update remains.
#[test]
fn test_frame_delay_increase_gap_fill_failure_preserves_state() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 4).expect("valid queue length");

    for i in 0..4i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        assert_eq!(queue.add_input(input), Frame::new(i));
    }
    assert_eq!(queue.length, queue.queue_length);
    queue.check_invariants().expect("full queue is valid");
    let before = queue.clone();

    let err = queue
        .set_frame_delay(1)
        .expect_err("full queue cannot accept gap-fill frame");
    match err {
        FortressError::InternalErrorStructured {
            kind: InternalErrorKind::InputQueueGapFillFailed { frame },
        } => {
            assert_eq!(frame, Frame::new(4));
        },
        other => panic!("unexpected error variant: {other:?}"),
    }

    assert_queue_unchanged(&queue, &before);
    queue
        .check_invariants()
        .expect("failed delay increase preserves invariants");
    assert!(
        queue.confirmed_input(Frame::new(4)).is_err(),
        "failed gap fill must not leave a filler frame behind"
    );
}

/// At the terminal frame, saturating frame addition can produce a candidate
/// equal to `last_added_frame`. A rejected insert must still fail the whole
/// delay update even though that equality makes the postcondition appear to
/// hold.
#[test]
fn frame_delay_increase_at_maximum_frame_reports_rejected_insert() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 4).expect("valid queue length");
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 7 })),
        Frame::new(0)
    );
    queue.last_added_frame = Frame::new(i32::MAX);
    let before = queue.clone();

    let error = queue
        .set_frame_delay(1)
        .expect_err("a rejected saturated filler must fail the delay update");
    assert!(matches!(
        error,
        FortressError::InternalErrorStructured {
            kind: InternalErrorKind::InputQueueGapFillFailed { frame }
        } if frame == Frame::new(i32::MAX)
    ));
    assert_queue_unchanged(&queue, &before);
}

/// A full recovery batch may need every ring slot for frames at or after
/// the rollback point. Older confirmed history must be reclaimed without
/// evicting that rollback point or corrupting the full-ring head/tail
/// invariant.
#[test]
fn full_prediction_recovery_reclaims_only_history_before_rollback() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 4).expect("valid queue length");

    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 1 })),
        Frame::new(0)
    );
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(1), TestInput { inp: 1 })),
        Frame::new(1)
    );
    let (predicted, status) = queue
        .input(Frame::new(4))
        .expect("prediction through frame 4");
    assert_eq!(predicted.inp, 1);
    assert_eq!(status, InputStatus::Predicted);

    // Frame 2 differs from this queue's frozen prediction, but another
    // player may require a global rollback from frame 1. Filling through
    // frame 5 therefore reclaims frame 0 and moves floor frame 1 into the
    // bounded side slot.
    for frame in 2..=5i32 {
        assert_eq!(
            queue.add_input_reclaiming_before(
                PlayerInput::new(Frame::new(frame), TestInput { inp: frame as u8 }),
                Frame::new(1),
            ),
            Frame::new(frame)
        );
    }

    assert_eq!(queue.first_incorrect_frame, Frame::new(2));
    assert_eq!(queue.length, 4);
    queue
        .check_invariants()
        .expect("reclaimed full ring is valid");
    assert_eq!(
        queue
            .confirmed_input(Frame::new(1))
            .expect("global rollback floor remains in the side slot")
            .input
            .inp,
        1
    );
    queue.last_requested_frame = Frame::new(1);
    queue.discard_confirmed_frames(Frame::new(100));
    assert_eq!(
        queue
            .confirmed_input(Frame::new(1))
            .expect("discard clamp must retain the requested floor")
            .input
            .inp,
        1
    );
    for frame in 2..=5i32 {
        assert_eq!(
            queue
                .confirmed_input(Frame::new(frame))
                .expect("rollback-window input remains")
                .input
                .inp,
            frame as u8
        );
    }

    // The ring now starts at the rollback point. A further append cannot
    // safely reclaim anything and must leave the queue byte-for-byte
    // unchanged instead of overwriting the tail before reporting failure.
    let before = queue.clone();
    assert_eq!(
        queue.add_input_reclaiming_before(
            PlayerInput::new(Frame::new(6), TestInput { inp: 6 }),
            Frame::new(1),
        ),
        Frame::NULL
    );
    assert_queue_unchanged(&queue, &before);
}

/// Setting the frame delay to its current value is a no-op even mid-session.
#[test]
fn test_frame_delay_no_op_when_unchanged() {
    let mut queue = test_queue(0);
    queue.set_frame_delay(1).expect("initial delay 1");

    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 7 });
    queue.add_input(input);
    let last_added_before = queue.last_added_frame;

    // Setting to the same value should be a no-op (no gap fill, no error).
    queue
        .set_frame_delay(1)
        .expect("no-op set should succeed mid-session");
    assert_eq!(queue.frame_delay(), 1);
    assert_eq!(queue.last_added_frame, last_added_before);
}

/// Initial-setup case: setting the frame delay before any inputs are added
/// should always succeed (including decreases) because there are no queued
/// inputs to invalidate.
#[test]
fn test_frame_delay_initial_setup_no_inputs_yet() {
    let mut queue = test_queue(0);
    assert_eq!(queue.frame_delay(), 0);

    queue.set_frame_delay(5).expect("set delay to 5");
    assert_eq!(queue.frame_delay(), 5);

    // Decreasing before any inputs is allowed because last_added_frame is NULL.
    queue.set_frame_delay(2).expect("decrease before inputs");
    assert_eq!(queue.frame_delay(), 2);

    queue.set_frame_delay(0).expect("decrease to zero");
    assert_eq!(queue.frame_delay(), 0);
}

#[test]
fn test_blank_prediction_on_frame_zero() {
    let mut queue = test_queue(0);

    // Request frame 0 without any inputs (edge case)
    // This should return a blank prediction
    let (predicted, status) = queue.input(Frame::new(0)).expect("input");
    assert_eq!(status, InputStatus::Predicted);
    assert_eq!(predicted.inp, TestInput::default().inp);
}

// ==========================================
// Invariant Checker Tests
// ==========================================

#[test]
fn test_invariant_checker_new_queue() {
    let queue = test_queue(0);
    queue.check_invariants().unwrap();
}

#[test]
fn test_invariant_checker_after_add_input() {
    let mut queue = test_queue(0);
    for i in 0..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
        assert!(
            queue.check_invariants().is_ok(),
            "Invariants broken after adding frame {}",
            i
        );
    }
}

#[test]
fn test_invariant_checker_after_discard() {
    let mut queue = test_queue(0);
    for i in 0..20i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }

    queue.discard_confirmed_frames(Frame::new(10));
    queue.check_invariants().unwrap();
}

#[test]
fn test_invariant_checker_with_frame_delay() {
    let mut queue = test_queue(0);
    queue.set_frame_delay(5).expect("valid delay");

    for i in 0..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
        queue.check_invariants().unwrap();
    }
}

#[test]
fn test_invariant_checker_after_reset_prediction() {
    let mut queue = test_queue(0);
    for i in 0..5i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 0 });
        queue.add_input(input);
    }
    let _ = queue.input(Frame::new(10)).expect("input"); // Trigger prediction

    queue.reset_prediction();
    queue.check_invariants().unwrap();
}

// ========================================================================
// Frame Delay Bounds Checking Tests
// These tests verify the fix for a Kani-discovered edge case where
// frame_delay >= INPUT_QUEUE_LENGTH could cause circular buffer overflow.
// ========================================================================

/// Regression test: set_frame_delay rejects delay >= INPUT_QUEUE_LENGTH
/// This constraint was discovered through Kani formal verification.
#[test]
fn test_set_frame_delay_rejects_excessive_delay() {
    let mut queue = test_queue(0);

    // Delay exactly at the limit should fail
    let result = queue.set_frame_delay(INPUT_QUEUE_LENGTH);
    assert!(result.is_err());
    if let Err(FortressError::InvalidRequestStructured {
        kind: InvalidRequestKind::FrameDelayTooLarge { delay, max_delay },
    }) = result
    {
        assert_eq!(delay, INPUT_QUEUE_LENGTH);
        assert_eq!(max_delay, INPUT_QUEUE_LENGTH - 1);
    } else {
        panic!(
            "Expected InvalidRequestStructured with FrameDelayTooLarge, got {:?}",
            result
        );
    }

    // Delay well above limit should also fail
    let result = queue.set_frame_delay(INPUT_QUEUE_LENGTH + 100);
    assert!(result.is_err());
}

/// Test: Maximum allowed delay (INPUT_QUEUE_LENGTH - 1) should be accepted
#[test]
fn test_set_frame_delay_accepts_max_valid_delay() {
    let mut queue = test_queue(0);

    // Delay at MAX_FRAME_DELAY should succeed
    queue.set_frame_delay(MAX_FRAME_DELAY).unwrap();
    assert_eq!(queue.frame_delay, MAX_FRAME_DELAY);
}

/// Test: Zero delay should be accepted (common case)
#[test]
fn test_set_frame_delay_accepts_zero() {
    let mut queue = test_queue(0);

    queue.set_frame_delay(0).unwrap();
    assert_eq!(queue.frame_delay, 0);
}

/// Test: Typical game delays (1-8 frames) should all be accepted
#[test]
fn test_set_frame_delay_accepts_typical_values() {
    for delay in 1..=8 {
        let mut queue = test_queue(0);
        let result = queue.set_frame_delay(delay);
        assert!(result.is_ok(), "Delay {} should be accepted", delay);
        assert_eq!(queue.frame_delay, delay);
    }
}

/// Test: `frame_delay()` getter returns the value set by `set_frame_delay()`
#[test]
fn test_frame_delay_getter_round_trip() {
    // In tests: unwrap is allowed
    let mut queue = test_queue(0);
    assert_eq!(queue.frame_delay(), 0);

    queue.set_frame_delay(3).unwrap();
    assert_eq!(queue.frame_delay(), 3);

    queue.set_frame_delay(0).unwrap();
    assert_eq!(queue.frame_delay(), 0);

    queue.set_frame_delay(MAX_FRAME_DELAY).unwrap();
    assert_eq!(queue.frame_delay(), MAX_FRAME_DELAY);
}

/// Test: After successful delay set, adding inputs works correctly
#[test]
fn test_frame_delay_with_inputs_after_set() {
    let mut queue = test_queue(0);
    queue.set_frame_delay(3).expect("valid delay");

    // Add input at frame 0
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 42 });
    let result = queue.add_input(input);

    // Should be stored at frame 0 + 3 = 3
    assert_eq!(result, Frame::new(3));
    assert_eq!(queue.last_added_frame, Frame::new(3));
    queue.check_invariants().unwrap();
}

/// Test: Drive the queue for many frames at delay=0, increase the delay
/// mid-session, drive many more frames, and verify both the structural
/// invariants and the integrity of the gap-fill replication.
#[test]
fn test_set_frame_delay_increase_after_many_frames() {
    let mut queue = test_queue(0);

    // Phase 1: 50 frames at delay=0.
    for i in 0..50i32 {
        let added = queue.add_input(PlayerInput::new(
            Frame::new(i),
            TestInput {
                inp: (i & 0xff) as u8,
            },
        ));
        assert_eq!(added, Frame::new(i));
    }
    assert_eq!(queue.last_added_frame, Frame::new(49));
    queue
        .check_invariants()
        .expect("invariants hold after phase 1");

    // Mid-session increase: delay 0 -> 3. Replicates the last input
    // (frame 49, inp=49) across frames 50, 51, 52.
    queue
        .set_frame_delay(3)
        .expect("mid-session increase should succeed");
    assert_eq!(queue.last_added_frame, Frame::new(52));
    queue
        .check_invariants()
        .expect("invariants hold after delay increase");

    // Replicated frames carry the last pre-change input value.
    for f in 50..=52i32 {
        let inp = queue
            .confirmed_input(Frame::new(f))
            .expect("replicated frame is confirmed");
        assert_eq!(
            inp.input.inp, 49,
            "replicated frame {f} should hold the last pre-change input value"
        );
    }

    // Phase 2: 30 more frames at delay=3. Each user input lands at
    // current_frame + 3 in queue space.
    for j in 0..30i32 {
        let user_frame = Frame::new(50 + j); // user-side frame
        let expected_queue_frame = Frame::new(50 + j + 3);
        let added = queue.add_input(PlayerInput::new(
            user_frame,
            TestInput {
                inp: (100 + j) as u8,
            },
        ));
        assert_eq!(
            added, expected_queue_frame,
            "user frame {user_frame:?} with delay 3 should land at {expected_queue_frame:?}"
        );
    }
    // After 30 user frames added at delay 3, last_added_frame = 49 + 3 + 30 = 82.
    assert_eq!(queue.last_added_frame, Frame::new(82));
    queue
        .check_invariants()
        .expect("invariants hold after phase 2");

    // Spot-check: queue holds the post-change inputs at the right frames.
    for j in 0..30i32 {
        let queue_frame = Frame::new(53 + j);
        let inp = queue
            .confirmed_input(queue_frame)
            .expect("post-change frame is confirmed");
        assert_eq!(inp.input.inp, (100 + j) as u8);
    }
}

/// Test: After rejected delay, queue state remains unchanged
#[test]
fn test_rejected_frame_delay_preserves_state() {
    let mut queue = test_queue(0);

    // Set a valid delay first
    queue.set_frame_delay(5).expect("valid delay");
    assert_eq!(queue.frame_delay, 5);

    // Try to set an invalid delay
    let result = queue.set_frame_delay(INPUT_QUEUE_LENGTH);
    assert!(result.is_err());

    // Original delay should be preserved
    assert_eq!(queue.frame_delay, 5);
}

/// Test: Ensure the constant relationship is correct
#[test]
fn test_max_frame_delay_constant_is_correct() {
    assert_eq!(
        MAX_FRAME_DELAY,
        INPUT_QUEUE_LENGTH - 1,
        "MAX_FRAME_DELAY should be INPUT_QUEUE_LENGTH - 1"
    );
}

// ==========================================
// Queue Length Configuration Tests
// ==========================================

#[test]
fn test_with_queue_length_minimum() {
    // Queue length of 2 is the minimum
    let queue = InputQueue::<TestConfig>::with_queue_length(0, 2);
    assert!(queue.is_some());
    let queue = queue.unwrap();
    assert_eq!(queue.queue_length(), 2);
}

#[test]
fn test_with_queue_length_below_minimum_fails() {
    // Queue length of 1 should fail
    let queue = InputQueue::<TestConfig>::with_queue_length(0, 1);
    assert!(queue.is_none());

    // Queue length of 0 should fail
    let queue = InputQueue::<TestConfig>::with_queue_length(0, 0);
    assert!(queue.is_none());
}

#[test]
fn try_with_queue_length_below_minimum_returns_structured_error() {
    // The fallible constructor returns the structured error directly (and
    // does NOT log a violation itself — only its infallible wrapper does, so
    // an invalid queue length produces a single violation, not duplicates).
    let err = InputQueue::<TestConfig>::try_with_queue_length(0, 1).unwrap_err();
    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::QueueLengthTooSmall { length: 1 }
        }
    ));
}

#[test]
fn try_with_queue_length_reports_allocation_failure_for_impossible_length() {
    let err = InputQueue::<TestConfig>::try_with_queue_length(0, usize::MAX).unwrap_err();
    // The error reports the requested element count through a `u64`, which
    // is `usize::MAX` on 64-bit targets and `u32::MAX` on 32-bit targets.
    let expected = u64::try_from(usize::MAX).unwrap_or(u64::MAX);

    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::AllocationFailed {
                context: "input_queue.inputs",
                requested_elements,
            }
        } if requested_elements == expected
    ));
}

#[test]
fn test_with_queue_length_custom() {
    let queue = InputQueue::<TestConfig>::with_queue_length(0, 64);
    assert!(queue.is_some());
    let queue = queue.unwrap();
    assert_eq!(queue.queue_length(), 64);
    assert_eq!(queue.max_frame_delay(), 63);
}

#[test]
fn test_max_frame_delay_depends_on_queue_length() {
    let queue = InputQueue::<TestConfig>::with_queue_length(0, 16).unwrap();
    assert_eq!(queue.max_frame_delay(), 15);

    let queue = InputQueue::<TestConfig>::with_queue_length(0, 256).unwrap();
    assert_eq!(queue.max_frame_delay(), 255);
}

// ==========================================
// Edge Cases in input() Method
// ==========================================

#[test]
fn test_input_returns_none_when_prediction_error_exists() {
    let mut queue = test_queue(0);

    // Add inputs and trigger a prediction error
    for i in 0..3i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 0 });
        queue.add_input(input);
    }

    // Request frame 3 (triggers prediction of 0)
    let _ = queue.input(Frame::new(3)).expect("prediction");

    // Add actual input with different value to trigger mismatch
    let actual = PlayerInput::new(Frame::new(3), TestInput { inp: 99 });
    queue.add_input(actual);

    // Now first_incorrect_frame should be set
    assert_eq!(queue.first_incorrect_frame(), Frame::new(3));

    // Calling input() when prediction error exists should return None
    let result = queue.input(Frame::new(4));
    assert!(result.is_none());
}

#[test]
fn test_input_returns_none_when_frame_before_tail() {
    let mut queue = test_queue(0);

    // Add inputs for frames 0-9
    for i in 0..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }

    // Discard frames 0-4 (keep 5-9)
    queue.discard_confirmed_frames(Frame::new(5));

    // Try to get frame 3 which was discarded - should return None
    let result = queue.input(Frame::new(3));
    assert!(result.is_none());
}

// ==========================================
// Multiple Prediction Continuations
// ==========================================

#[test]
fn test_consecutive_predictions_advance_frame() {
    let mut queue = test_queue(0);

    // Add initial inputs
    for i in 0..3i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 10 });
        queue.add_input(input);
    }

    // Request a predicted frame ABOVE the first missing frame (3). The
    // episode must enter at the first missing frame, not the requested one,
    // so the sequential arrival for frame 3 is compared.
    let (_pred1, status1) = queue.input(Frame::new(5)).expect("prediction 1");
    assert_eq!(status1, InputStatus::Predicted);
    assert_eq!(queue.prediction.frame, Frame::new(3));

    // Now add the actual input for frame 3 (correct prediction). It must be
    // ACCEPTED (the old requested-frame entry semantics made this arrival
    // miss `prediction.frame` and bail with Frame::NULL).
    let input3 = PlayerInput::new(Frame::new(3), TestInput { inp: 10 }); // Same as prediction
    assert_eq!(queue.add_input(input3), Frame::new(3));

    // Prediction advances to exactly the next missing frame; the episode
    // stays live because last_requested_frame (5) is not reached yet.
    assert_eq!(queue.prediction.frame, Frame::new(4));
    assert_eq!(queue.first_incorrect_frame(), Frame::NULL);
}

// ==========================================
// Prediction-episode entry frame (finding F17)
// ==========================================

/// A prediction episode RE-ENTERED after a rollback (`reset_prediction`)
/// must start at the queue's first missing frame, not at the requested
/// frame. This is the rollback re-simulation shape: the re-sim's first
/// `input()` request can be ABOVE this queue's missing window when another
/// queue's misprediction triggered the rollback (ordinary N>=3
/// cross-endpoint jitter).
#[test]
fn prediction_reentry_after_reset_enters_at_first_missing_frame_not_requested() {
    let mut queue = test_queue(0);
    for i in 0..=4i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 10 });
        assert_eq!(queue.add_input(input), Frame::new(i));
    }

    // First episode: frames 5..=7 are served as predictions.
    for f in 5..=7i32 {
        let (_, status) = queue.input(Frame::new(f)).expect("prediction");
        assert_eq!(status, InputStatus::Predicted);
    }
    assert_eq!(queue.prediction.frame, Frame::new(5));

    // A rollback elsewhere resets prediction, then the re-simulation's
    // first request for this queue lands at frame 7 — above the queue's
    // first missing frame 5.
    queue.reset_prediction();
    let (_, status) = queue.input(Frame::new(7)).expect("re-entry prediction");
    assert_eq!(status, InputStatus::Predicted);
    assert_eq!(
        queue.prediction.frame,
        Frame::new(5),
        "episode re-entry must land at the first missing frame (5), not the requested frame (7)"
    );
}

/// An arrival INSIDE a re-entered episode's missing window must be
/// compared against the episode's frozen value: a mismatch sets
/// `first_incorrect_frame` to exactly that frame. Under the old
/// requested-frame entry semantics this arrival (below the episode frame)
/// was added but its comparison silently skipped — no rollback ever
/// re-simulated the window (finding F17).
#[test]
fn arrival_below_reentered_episode_request_mismatch_sets_first_incorrect() {
    let mut queue = test_queue(0);
    for i in 0..=4i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 10 });
        assert_eq!(queue.add_input(input), Frame::new(i));
    }
    let _ = queue.input(Frame::new(6)).expect("first episode");
    queue.reset_prediction();
    // Re-enter at requested frame 8; first missing frame is 5.
    let _ = queue.input(Frame::new(8)).expect("re-entry prediction");

    // The real input for frame 5 arrives and DIFFERS from the frozen
    // prediction (10): the comparison must fire.
    let input5 = PlayerInput::new(Frame::new(5), TestInput { inp: 99 });
    assert_eq!(queue.add_input(input5), Frame::new(5));
    assert_eq!(
        queue.first_incorrect_frame(),
        Frame::new(5),
        "mismatching in-window arrival must set first_incorrect_frame"
    );
}

/// The matching counterpart: an in-window arrival that EQUALS the frozen
/// prediction is accepted, leaves `first_incorrect_frame` unset, and
/// advances the episode to the next missing frame.
#[test]
fn arrival_below_reentered_episode_request_match_does_not_set_first_incorrect() {
    let mut queue = test_queue(0);
    for i in 0..=4i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 10 });
        assert_eq!(queue.add_input(input), Frame::new(i));
    }
    let _ = queue.input(Frame::new(6)).expect("first episode");
    queue.reset_prediction();
    let _ = queue.input(Frame::new(8)).expect("re-entry prediction");

    // The real input for frame 5 matches the frozen prediction.
    let input5 = PlayerInput::new(Frame::new(5), TestInput { inp: 10 });
    assert_eq!(queue.add_input(input5), Frame::new(5));
    assert_eq!(queue.first_incorrect_frame(), Frame::NULL);
    // Episode advances per-arrival and stays live until the requested
    // frame (8) is confirmed.
    assert_eq!(queue.prediction.frame, Frame::new(6));
}

/// A queue that has never accepted an input enters its prediction episode
/// at frame 0 — the frame `advance_queue_head` gap-fills a virgin queue
/// from — even when the first request arrives at a later frame (a session
/// that advanced several frames before this peer's first input landed).
/// Every gap-filled and real arrival is then compared.
#[test]
fn prediction_entry_on_virgin_queue_starts_at_frame_zero() {
    let mut queue = test_queue(0);

    // First-ever request lands at frame 3 (the session is 3 frames in).
    let (value, status) = queue.input(Frame::new(3)).expect("virgin prediction");
    assert_eq!(status, InputStatus::Predicted);
    assert_eq!(value, TestInput::default());
    assert_eq!(
        queue.prediction.frame,
        Frame::new(0),
        "virgin-queue episode must enter at frame 0, the first physical add"
    );

    // The peer's first real input arrives stamped at frame 2 (e.g. the
    // sender used input delay 2): `advance_queue_head` gap-fills frames 0
    // and 1 with the blank input, which matches the blank prediction, and
    // the real frame-2 input differs — the mismatch must be detected.
    let real = PlayerInput::new(Frame::new(2), TestInput { inp: 7 });
    assert_eq!(queue.add_input(real), Frame::new(2));
    assert_eq!(
        queue.first_incorrect_frame(),
        Frame::new(2),
        "the first differing arrival on a virgin queue must be detected"
    );
}

/// The value-coincidence hazard is closed by construction: a mismatch in
/// the middle of the missing window is detected even when the LAST arrival
/// of the window equals the frozen prediction. Under the old
/// requested-frame entry semantics only the arrival at the requested frame
/// was compared; here that arrival (frame 6, value 10) coincides with the
/// frozen value, so the frame-4 divergence (42, already applied as 10)
/// would have been permanently swallowed — no rollback, no event.
#[test]
fn swallowed_window_mismatch_with_coinciding_boundary_value_sets_first_incorrect() {
    let mut queue = test_queue(0);
    for i in 0..=2i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: 10 });
        assert_eq!(queue.add_input(input), Frame::new(i));
    }

    // Episode 1 applies the frozen value (10) for frames 3..=6.
    for f in 3..=6i32 {
        let (value, status) = queue.input(Frame::new(f)).expect("prediction");
        assert_eq!(status, InputStatus::Predicted);
        assert_eq!(value.inp, 10);
    }

    // Rollback elsewhere; the re-simulation re-enters at requested frame 6.
    queue.reset_prediction();
    let _ = queue.input(Frame::new(6)).expect("re-entry prediction");
    assert_eq!(queue.prediction.frame, Frame::new(3));

    // Arrivals: 3 matches, 4 DIFFERS (the simulated trajectory applied 10
    // for frame 4), 5 and 6 match the frozen value again.
    for (frame, value) in [(3i32, 10u8), (4, 42), (5, 10), (6, 10)] {
        let input = PlayerInput::new(Frame::new(frame), TestInput { inp: value });
        assert_eq!(queue.add_input(input), Frame::new(frame));
    }
    assert_eq!(
        queue.first_incorrect_frame(),
        Frame::new(4),
        "the in-window divergence must be detected even though the \
             requested-frame arrival coincides with the frozen value"
    );
}

// ==========================================
// confirmed_input Edge Cases
// ==========================================

#[test]
fn test_confirmed_input_at_tail() {
    let mut queue = test_queue(0);

    // Add frames 0-9
    for i in 0..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }

    // Discard frames before 5
    queue.discard_confirmed_frames(Frame::new(5));

    // Frame 5 (now at tail) should be retrievable
    let confirmed = queue.confirmed_input(Frame::new(5)).unwrap();
    assert_eq!(confirmed.input.inp, 5);
}

#[test]
fn test_confirmed_input_at_head() {
    let mut queue = test_queue(0);

    // Add frames 0-9
    for i in 0..10i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        queue.add_input(input);
    }

    // Frame 9 (most recent, at head-1) should be retrievable
    let confirmed = queue.confirmed_input(Frame::new(9)).unwrap();
    assert_eq!(confirmed.input.inp, 9);
}

// ==========================================
// Debug Trait Tests
// ==========================================

#[test]
fn test_input_queue_debug() {
    let queue = test_queue(0);
    let debug_str = format!("{:?}", queue);
    assert!(debug_str.contains("InputQueue"));
    assert!(debug_str.contains("head"));
    assert!(debug_str.contains("tail"));
}

// ==========================================
// Clone and Copy Trait Tests
// ==========================================

#[test]
fn test_input_queue_clone() {
    let mut original = test_queue(0);

    // Add some data
    for i in 0..5i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        original.add_input(input);
    }

    let cloned = original.clone();

    // Verify clone has same state
    assert_eq!(cloned.length, original.length);
    assert_eq!(cloned.head, original.head);
    assert_eq!(cloned.tail, original.tail);
    assert_eq!(cloned.last_added_frame, original.last_added_frame);
}

// ==========================================
// Constant Value Tests
// ==========================================

#[test]
fn test_input_queue_length_constant() {
    // Verify INPUT_QUEUE_LENGTH is the expected value (128 in production)
    assert_eq!(INPUT_QUEUE_LENGTH, 128);
}

#[test]
fn test_input_queue_length_is_power_of_two() {
    // Power of two is beneficial for modular arithmetic
    assert!(INPUT_QUEUE_LENGTH.is_power_of_two());
}

// ==========================================
// Freeze (graceful peer drop) Tests
// ==========================================

#[test]
fn test_freeze_no_op_on_add_input() {
    // In tests: unwrap is allowed
    let mut queue = test_queue(0);
    // Add a few inputs to give the queue a known state.
    for i in 0..3i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        assert_eq!(queue.add_input(input), Frame::new(i));
    }

    // Snapshot the queue state before freezing.
    let last_added_before = queue.last_added_frame;
    let length_before = queue.length;
    let head_before = queue.head;
    let tail_before = queue.tail;

    // Freeze the queue and assert the flag observably changed.
    assert!(!queue.is_frozen());
    queue.freeze();
    assert!(queue.is_frozen());

    // Attempting to add an input now must be a no-op and return the
    // existing last_added_frame (not Frame::NULL — that would signal a
    // drop, which callers may handle differently from "frozen").
    let frame_4_input = PlayerInput::new(Frame::new(3), TestInput { inp: 99 });
    let returned = queue.add_input(frame_4_input);
    assert_eq!(
        returned, last_added_before,
        "frozen add_input must return last_added_frame, not Frame::NULL"
    );

    // Queue state must be entirely unchanged.
    assert_eq!(queue.last_added_frame, last_added_before);
    assert_eq!(queue.length, length_before);
    assert_eq!(queue.head, head_before);
    assert_eq!(queue.tail, tail_before);

    // Repeated calls remain no-ops.
    assert_eq!(queue.add_input(frame_4_input), last_added_before);
    assert_eq!(queue.length, length_before);
}

#[test]
fn test_freeze_no_op_on_set_frame_delay() {
    let mut queue = test_queue(0);
    for i in 0..3i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        assert_eq!(queue.add_input(input), Frame::new(i));
    }

    queue.freeze();
    let before = queue.clone();

    queue
        .set_frame_delay(2)
        .expect("valid frame-delay request on frozen queue should be a no-op");

    assert_queue_unchanged(&queue, &before);
}

#[test]
fn test_freeze_no_op_on_set_frame_delay_with_oversized_delay() {
    // Regression: even an out-of-range `delay` must be a silent no-op on a
    // frozen queue. The frozen guard must precede the `FrameDelayTooLarge`
    // validation; otherwise we surface an error for a peer that is gone.
    let mut queue = test_queue(0);
    for i in 0..3i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: i as u8 });
        assert_eq!(queue.add_input(input), Frame::new(i));
    }

    queue.freeze();
    let before = queue.clone();
    let oversized = queue.max_frame_delay() + 1;

    queue
        .set_frame_delay(oversized)
        .expect("oversized frame-delay on a frozen queue must be a silent no-op, not an error");

    assert_queue_unchanged(&queue, &before);
}

#[test]
fn test_freeze_prediction_returns_last_confirmed_with_disconnected_status() {
    // In tests: unwrap is allowed.
    // Queue-level note: the input() method returns InputStatus::Predicted
    // when serving a frame past the queue. The Disconnected status is
    // reported at the SyncLayer level using `connect_status.disconnected`
    // (see SyncLayer::synchronized_inputs), not by the queue itself.
    // This test verifies the queue keeps producing the last confirmed
    // value even after freezing, so the SyncLayer can deterministically
    // hand it back to the game with Disconnected status.
    let mut queue = test_queue(0);
    for i in 0..3i32 {
        let input = PlayerInput::new(Frame::new(i), TestInput { inp: (i + 1) as u8 });
        queue.add_input(input);
    }
    // last_confirmed_input is the input added at frame 2 (value 3).
    queue.freeze();

    // Request a frame past the queue's last_added_frame. The queue is
    // now in a state where the frame is not in the buffer, so it returns
    // a prediction based on last_confirmed_input.
    let (returned_input, status) = queue
        .input(Frame::new(10))
        .expect("frozen queue should still serve predictions");

    // Last confirmed input had inp = 3.
    assert_eq!(
        returned_input.inp, 3,
        "frozen queue must keep returning the last confirmed input"
    );
    // Status at the queue level is Predicted; SyncLayer reinterprets
    // this as Disconnected when connect_status[i].disconnected = true.
    assert_eq!(status, InputStatus::Predicted);
}

// ----------------------------------------------------------------------
// Frozen-value rollback (graceful peer drop, under-loss convergence)
// ----------------------------------------------------------------------

/// Adds sequential confirmed inputs `first..=last` with payload `inp == frame`.
fn fill_sequential_from(queue: &mut InputQueue<TestConfig>, first: i32, last: i32) {
    for f in first..=last {
        let input = TestInput {
            inp: u8::try_from(f).expect("frame fits in u8 for test"),
        };
        assert_eq!(
            queue.add_input(PlayerInput::new(Frame::new(f), input)),
            Frame::new(f)
        );
    }
}

/// Adds sequential confirmed inputs `0..=last` with payload `inp == frame`.
fn fill_sequential(queue: &mut InputQueue<TestConfig>, last: i32) {
    for f in 0..=last {
        let added = queue.add_input(PlayerInput::new(
            Frame::new(f),
            TestInput {
                inp: u8::try_from(f).expect("frame fits in u8 for test"),
            },
        ));
        assert_eq!(added, Frame::new(f), "input {f} should be accepted");
    }
}

#[test]
fn retained_input_range_tracks_exact_contiguous_history_after_discard() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 8).expect("valid test queue");
    fill_sequential(&mut queue, 7);
    queue.discard_confirmed_frames(Frame::new(4));

    assert_eq!(
        queue.retained_input_range(),
        Some(RetainedInputRange {
            first: Frame::new(4),
            last: Frame::new(7),
        })
    );
}

#[test]
fn within_one_slot_observation_latches_at_exact_retained_length() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 4).expect("valid test queue");

    fill_sequential(&mut queue, 1);
    assert!(
        !queue.within_one_slot_of_capacity_seen(),
        "length two is the adjacent negative for a four-slot ring"
    );

    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(2), TestInput { inp: 2 })),
        Frame::new(2)
    );
    assert!(queue.within_one_slot_of_capacity_seen());

    queue.discard_confirmed_frames(Frame::new(2));
    assert!(
        queue.within_one_slot_of_capacity_seen(),
        "the observation must remain monotonic after occupancy falls"
    );
}

#[test]
fn physical_capacity_observation_latches_one_slot_below_the_ring() {
    // A P2P ring holds twice the configured length (#894): the configured bit
    // latches at 3 retained, the physical bit only at 7 of 8 slots.
    let mut queue =
        InputQueue::<TestConfig>::try_with_ring_capacity(0, 4, 8).expect("valid test queue");

    fill_sequential(&mut queue, 2);
    assert!(queue.within_one_slot_of_capacity_seen());
    assert!(!queue.within_one_slot_of_physical_capacity_seen());

    fill_sequential_from(&mut queue, 3, 5);
    assert!(
        !queue.within_one_slot_of_physical_capacity_seen(),
        "six retained is the adjacent negative for an eight-slot ring"
    );

    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(6), TestInput { inp: 6 })),
        Frame::new(6)
    );
    assert!(queue.within_one_slot_of_physical_capacity_seen());

    queue.discard_confirmed_frames(Frame::new(6));
    assert!(
        queue.within_one_slot_of_physical_capacity_seen(),
        "the observation must remain monotonic after occupancy falls"
    );
}

#[test]
fn configured_length_ring_latches_both_observations_together() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 4).expect("valid test queue");
    fill_sequential(&mut queue, 1);
    assert!(!queue.within_one_slot_of_physical_capacity_seen());
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(2), TestInput { inp: 2 })),
        Frame::new(2)
    );
    assert!(queue.within_one_slot_of_capacity_seen());
    assert!(queue.within_one_slot_of_physical_capacity_seen());
}

#[test]
fn high_frame_modulo_does_not_count_as_retained_capacity() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 8).expect("valid test queue");
    for raw_frame in 0..=65i32 {
        let frame = Frame::new(raw_frame);
        assert_eq!(
            queue.add_input(PlayerInput::new(frame, TestInput { inp: 1 })),
            frame
        );
        queue.discard_confirmed_frames(frame);
    }
    assert!(
        !queue.within_one_slot_of_capacity_seen(),
        "many wrapped ring indices with at most two retained entries must not count"
    );
}

#[test]
fn matching_overlap_and_missing_suffix_install_transactionally() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 8).expect("valid test queue");
    fill_sequential(&mut queue, 3);
    let backfill = [
        PlayerInput::new(Frame::new(2), TestInput { inp: 2 }),
        PlayerInput::new(Frame::new(3), TestInput { inp: 3 }),
        PlayerInput::new(Frame::new(4), TestInput { inp: 40 }),
        PlayerInput::new(Frame::new(5), TestInput { inp: 50 }),
    ];

    assert_eq!(
        queue
            .install_missing_backfill(&backfill, Frame::new(0))
            .expect("matching overlap plus suffix is valid"),
        2
    );
    assert_eq!(queue.last_added_frame(), Frame::new(5));
    assert_eq!(
        queue.confirmed_input(Frame::new(2)).unwrap().input,
        TestInput { inp: 2 },
        "overlap must remain byte-identical"
    );
    assert_eq!(
        queue.confirmed_input(Frame::new(5)).unwrap().input,
        TestInput { inp: 50 }
    );
}

#[test]
fn conflicting_overlap_rejects_without_mutating_queue() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 8).expect("valid test queue");
    fill_sequential(&mut queue, 3);
    let before = queue.clone();
    let backfill = [
        PlayerInput::new(Frame::new(2), TestInput { inp: 99 }),
        PlayerInput::new(Frame::new(4), TestInput { inp: 40 }),
    ];

    assert_eq!(
        queue.install_missing_backfill(&backfill, Frame::new(0)),
        Err(RetainedHistoryError::NonSequential {
            expected: Frame::new(3),
            actual: Frame::new(4),
        })
    );
    assert_queue_unchanged(&queue, &before);

    let conflict = [PlayerInput::new(Frame::new(2), TestInput { inp: 99 })];
    assert_eq!(
        queue.install_missing_backfill(&conflict, Frame::new(0)),
        Err(RetainedHistoryError::ConflictingOverlap {
            frame: Frame::new(2),
        })
    );
    assert_queue_unchanged(&queue, &before);
}

#[test]
fn evicted_overlap_prefix_is_skipped_for_backfill_suffix() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 8).expect("valid test queue");
    fill_sequential(&mut queue, 2);
    queue.discard_confirmed_frames(Frame::new(1));
    assert!(
        queue
            .retained_confirmed_input(Frame::new(0))
            .is_err_and(|error| matches!(error, RetainedHistoryError::MissingRetainedInput { .. })),
        "frame 0 must be outside the retained range"
    );

    let backfill = [
        PlayerInput::new(Frame::new(0), TestInput { inp: 0 }),
        PlayerInput::new(Frame::new(1), TestInput { inp: 1 }),
        PlayerInput::new(Frame::new(2), TestInput { inp: 2 }),
        PlayerInput::new(Frame::new(3), TestInput { inp: 3 }),
    ];
    assert_eq!(
        queue
            .install_missing_backfill(&backfill, Frame::new(0))
            .expect("an evicted overlap prefix must not block the suffix"),
        1
    );
    assert_eq!(queue.last_added_frame(), Frame::new(3));
    assert_eq!(
        queue
            .confirmed_input(Frame::new(3))
            .expect("installed")
            .input,
        TestInput { inp: 3 }
    );
}

#[test]
fn reclaimed_floor_overlap_conflict_is_rejected() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 4).expect("valid test queue");
    fill_sequential(&mut queue, 3);
    // Evict frames 0 and 1 while keeping frame 0 in the reclaimed rollback
    // slot: the ring then holds 2..=5 and `confirmed_input(0)` still
    // returns the frame-0 value.
    assert_eq!(
        queue
            .install_missing_backfill(
                &[PlayerInput::new(Frame::new(4), TestInput { inp: 4 })],
                Frame::new(0),
            )
            .expect("frame 4 fits by evicting the floor"),
        1
    );
    assert_eq!(
        queue
            .install_missing_backfill(
                &[PlayerInput::new(Frame::new(5), TestInput { inp: 5 })],
                Frame::new(2),
            )
            .expect("frame 5 fits by evicting frame 1"),
        1
    );
    assert!(
        queue.retained_confirmed_input(Frame::new(0)).is_err(),
        "frame 0 is no longer contiguous with the retained ring"
    );
    assert_eq!(
        queue
            .confirmed_input(Frame::new(0))
            .expect("the reclaimed floor slot remains observable")
            .input,
        TestInput { inp: 0 }
    );
    let before = queue.clone();

    assert_eq!(
        queue.install_missing_backfill(
            &[PlayerInput::new(Frame::new(0), TestInput { inp: 99 })],
            Frame::new(0),
        ),
        Err(RetainedHistoryError::ConflictingOverlap {
            frame: Frame::new(0),
        }),
        "a conflicting backfill for the reclaimed floor must not be skipped"
    );
    assert_queue_unchanged(&queue, &before);
    assert_eq!(
        queue.install_missing_backfill(
            &[PlayerInput::new(Frame::new(0), TestInput { inp: 0 })],
            Frame::new(0),
        ),
        Ok(0),
        "a matching reclaimed-floor value is a harmless already-satisfied overlap"
    );
    assert_queue_unchanged(&queue, &before);
}

#[test]
fn evicted_prefix_then_retained_conflict_rejects_transactionally() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 8).expect("valid test queue");
    fill_sequential(&mut queue, 2);
    queue.discard_confirmed_frames(Frame::new(1));
    let before = queue.clone();

    // Frame 0 is evicted (skip), frame 1 is retained and conflicts, and the
    // suffix is otherwise valid. The conflict must still abort the whole
    // install and leave the queue byte-for-byte unchanged; skipping the
    // evicted prefix must not skip subsequent overlap comparisons.
    let backfill = [
        PlayerInput::new(Frame::new(0), TestInput { inp: 0 }),
        PlayerInput::new(Frame::new(1), TestInput { inp: 99 }),
        PlayerInput::new(Frame::new(2), TestInput { inp: 2 }),
        PlayerInput::new(Frame::new(3), TestInput { inp: 3 }),
    ];
    assert_eq!(
        queue.install_missing_backfill(&backfill, Frame::new(0)),
        Err(RetainedHistoryError::ConflictingOverlap {
            frame: Frame::new(1),
        }),
        "a retained conflict after an evicted prefix must reject the install"
    );
    assert_queue_unchanged(&queue, &before);
}

#[test]
fn gapped_backfill_rejects_without_mutating_queue() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 8).expect("valid test queue");
    fill_sequential(&mut queue, 2);
    let before = queue.clone();
    let backfill = [PlayerInput::new(Frame::new(4), TestInput { inp: 40 })];

    assert_eq!(
        queue.install_missing_backfill(&backfill, Frame::new(0)),
        Err(RetainedHistoryError::GapBeforeBackfill {
            expected: Frame::new(3),
            actual: Frame::new(4),
        })
    );
    assert_queue_unchanged(&queue, &before);
}

#[test]
fn backfill_capacity_failure_is_prevalidated_before_any_append() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 4).expect("valid test queue");
    fill_sequential(&mut queue, 3);
    let before = queue.clone();
    let backfill = [
        PlayerInput::new(Frame::new(4), TestInput { inp: 40 }),
        PlayerInput::new(Frame::new(5), TestInput { inp: 50 }),
    ];

    assert_eq!(
        queue.install_missing_backfill(&backfill, Frame::new(0)),
        Err(RetainedHistoryError::CapacityExhausted {
            oldest: Frame::new(1),
            reclaim_before: Frame::new(0),
        })
    );
    assert_queue_unchanged(&queue, &before);
}

#[test]
fn backfill_wrap_preserves_contiguous_reclaim_floor_range() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 4).expect("valid test queue");
    fill_sequential(&mut queue, 3);

    assert_eq!(
        queue
            .install_missing_backfill(
                &[PlayerInput::new(Frame::new(4), TestInput { inp: 40 },)],
                Frame::new(0),
            )
            .expect("rollback floor may move into the bounded side slot"),
        1
    );
    assert_eq!(
        queue.retained_input_range(),
        Some(RetainedInputRange {
            first: Frame::new(0),
            last: Frame::new(4),
        })
    );
    assert_eq!(
        queue.confirmed_input(Frame::new(0)).unwrap().input,
        TestInput { inp: 0 }
    );
    assert_eq!(
        queue.confirmed_input(Frame::new(4)).unwrap().input,
        TestInput { inp: 40 }
    );
}

#[test]
fn physically_stale_but_discarded_overlap_is_ignored_transactionally() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 8).expect("valid test queue");
    fill_sequential(&mut queue, 7);
    queue.discard_confirmed_frames(Frame::new(4));
    let before = queue.clone();

    assert_eq!(
        queue
            .install_missing_backfill(
                &[PlayerInput::new(Frame::new(2), TestInput { inp: 2 })],
                Frame::new(4),
            )
            .expect("a fully-overlapping stale chunk is a no-op"),
        0
    );
    assert_queue_unchanged(&queue, &before);
}

#[test]
fn backfill_larger_than_fixed_queue_bound_is_rejected() {
    let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 4).expect("valid test queue");
    let before = queue.clone();
    let backfill = (0..5)
        .map(|frame| {
            PlayerInput::new(
                Frame::new(frame),
                TestInput {
                    inp: u8::try_from(frame).expect("small test frame"),
                },
            )
        })
        .collect::<Vec<_>>();

    assert_eq!(
        queue.install_missing_backfill(&backfill, Frame::new(0)),
        Err(RetainedHistoryError::TooManyInputs {
            count: 5,
            maximum: 4,
        })
    );
    assert_queue_unchanged(&queue, &before);
}

#[test]
fn freeze_at_cut_requires_retained_input_before_mutation() {
    let mut queue = test_queue(0);
    fill_sequential(&mut queue, 5);
    let before = queue.clone();

    assert_eq!(
        queue.validate_freeze_at_cut(Frame::new(10)),
        Err(RetainedHistoryError::MissingRetainedInput {
            frame: Frame::new(10),
        })
    );
    assert_queue_unchanged(&queue, &before);

    queue
        .validate_freeze_at_cut(Frame::new(3))
        .expect("cut is retained");
    queue.freeze_at_prevalidated_cut(Frame::new(3));
    assert!(queue.is_frozen());
    assert_eq!(queue.last_confirmed_input(), Some(TestInput { inp: 3 }));
}

#[test]
fn freeze_at_rolls_last_confirmed_input_back_to_earlier_frame() {
    let mut queue = test_queue(0);
    fill_sequential(&mut queue, 5);
    // Most-recently confirmed value is frame 5's payload.
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 5 }));

    // Freeze at an EARLIER frame: last_confirmed_input must roll back to it.
    queue.freeze_at(Frame::new(2));
    assert!(queue.is_frozen());
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 2 }));
}

#[test]
fn freeze_at_with_null_frame_leaves_value_unchanged() {
    let mut queue = test_queue(0);
    fill_sequential(&mut queue, 5);
    let before_value = queue.last_confirmed_input;

    queue.freeze_at(Frame::NULL);
    assert!(queue.is_frozen());
    // NULL freeze frame: value left exactly as the most-recent confirmed.
    assert_eq!(queue.last_confirmed_input, before_value);
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 5 }));
}

/// Test-only capture of `report_violation!` output.
///
/// `freeze_at` (and its siblings) report violations through the global
/// `report_violation!` macro, which routes to `TracingObserver` — a
/// `tracing::warn!` / `error!` event, not a per-session observer. To assert
/// *whether* a violation fired during a focused call, these helpers install a
/// thread-local capturing subscriber for the duration of `f`. Thread-local
/// (`tracing::subscriber::with_default`), so tests running in parallel never
/// observe each other's events.
mod violation_capture {
    use std::sync::{Arc, Mutex};

    use tracing::field::{Field, Visit};
    use tracing::{Event, Level, Subscriber};
    use tracing_subscriber::layer::{Context, Layer};
    use tracing_subscriber::prelude::*;

    /// A single captured tracing event: its severity level and message text.
    #[derive(Clone, Debug)]
    pub(super) struct Captured {
        pub level: Level,
        pub message: String,
    }

    /// Captures the special `message` field (the formatted violation text);
    /// all other fields default through `record_debug` and are ignored.
    #[derive(Default)]
    struct MessageVisitor {
        message: String,
    }

    impl Visit for MessageVisitor {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                self.message = format!("{value:?}");
            }
        }
    }

    struct CaptureLayer {
        events: Arc<Mutex<Vec<Captured>>>,
    }

    impl<S: Subscriber> Layer<S> for CaptureLayer {
        fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
            let mut visitor = MessageVisitor::default();
            event.record(&mut visitor);
            if let Ok(mut events) = self.events.lock() {
                events.push(Captured {
                    level: *event.metadata().level(),
                    message: visitor.message,
                });
            }
        }
    }

    /// Runs `f` with a thread-local capturing subscriber and returns its
    /// result alongside every tracing event emitted during the call.
    pub(super) fn capture<R>(f: impl FnOnce() -> R) -> (R, Vec<Captured>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(CaptureLayer {
            events: Arc::clone(&events),
        });
        let result = tracing::subscriber::with_default(subscriber, f);
        let captured = events.lock().expect("capture mutex poisoned").clone();
        (result, captured)
    }

    /// The captured events that `report_violation!` would emit — WARN
    /// (`Warning`) or ERROR (`Error`/`Critical`). INFO/DEBUG/TRACE noise is
    /// filtered out so the assertion is about violations specifically.
    pub(super) fn violations(events: &[Captured]) -> Vec<&Captured> {
        events
            .iter()
            .filter(|e| e.level == Level::WARN || e.level == Level::ERROR)
            .collect()
    }
}

#[test]
fn freeze_at_with_null_frame_emits_no_violation() {
    // `Frame::NULL` is the expected "no agreed freeze frame yet" signal
    // (a reserved hot-join slot frozen from frame 0 with no confirmed inputs;
    // a peer dropped before any confirmed input). It must NOT report a
    // violation — mirroring the already-correct `set_frozen_value_at` NULL
    // no-op. Regression test for the spurious-Warning defect: RED before the
    // fix, which reported a `Warning` for *every* NULL freeze.
    let ((), events) = violation_capture::capture(|| {
        let mut queue = test_queue(0);
        fill_sequential(&mut queue, 5);
        queue.freeze_at(Frame::NULL);
        assert!(queue.is_frozen());
    });
    let violations = violation_capture::violations(&events);
    assert!(
        violations.is_empty(),
        "freeze_at(NULL) must not report a violation, got: {violations:?}"
    );
}

#[test]
fn freeze_at_with_missing_nonnull_frame_still_warns() {
    // A *non-NULL* freeze frame with no confirmed input in the ring (evicted,
    // or never received) is the genuinely-unexpected case and MUST still
    // surface a `Warning`. Guards the fix against over-correction: it
    // silences only the expected NULL case, never a real miss.
    let ((), events) = violation_capture::capture(|| {
        let mut queue = test_queue(0);
        fill_sequential(&mut queue, 5);
        // Frame 100 was never added: `roll_confirmed_input_to` fails.
        queue.freeze_at(Frame::new(100));
        assert!(queue.is_frozen());
    });
    let violations = violation_capture::violations(&events);
    assert_eq!(
        violations.len(),
        1,
        "freeze_at(non-NULL missing frame) must report exactly one violation, got: {violations:?}"
    );
    assert_eq!(violations[0].level, tracing::Level::WARN);
    assert!(
        violations[0]
            .message
            .contains("no confirmed input at agreed freeze frame"),
        "unexpected violation message: {:?}",
        violations[0].message
    );
}

#[test]
fn freeze_at_with_present_frame_emits_no_violation() {
    // The happy path (a non-NULL frame WITH a confirmed input) rolls the
    // value and must not warn.
    let ((), events) = violation_capture::capture(|| {
        let mut queue = test_queue(0);
        fill_sequential(&mut queue, 5);
        queue.freeze_at(Frame::new(2));
        assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 2 }));
    });
    let violations = violation_capture::violations(&events);
    assert!(
        violations.is_empty(),
        "freeze_at(present frame) must not report a violation, got: {violations:?}"
    );
}

#[test]
fn set_frozen_value_at_lowers_already_frozen_value_to_earlier_frame() {
    // The key NEW behavior: a survivor that initially froze "high" must be
    // corrected DOWN to the global-min agreed frame `F` once it converges.
    let mut queue = test_queue(0);
    fill_sequential(&mut queue, 5);

    // Initial freeze at frame 4 (the survivor's own higher received frame).
    queue.freeze_at(Frame::new(4));
    assert!(queue.is_frozen());
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 4 }));

    // The disconnect machinery converges F DOWN to frame 2 and re-rolls.
    queue.set_frozen_value_at(Frame::new(2));
    assert!(queue.is_frozen());
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 2 }));
}

#[test]
fn set_frozen_value_at_with_null_frame_leaves_value_unchanged() {
    let mut queue = test_queue(0);
    fill_sequential(&mut queue, 5);
    queue.freeze_at(Frame::new(4));
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 4 }));

    queue.set_frozen_value_at(Frame::NULL);
    // NULL agreed frame: no-op.
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 4 }));
}

#[test]
fn set_frozen_value_at_on_unfrozen_queue_is_noop() {
    let mut queue = test_queue(0);
    fill_sequential(&mut queue, 5);
    // NOT frozen.
    assert!(!queue.is_frozen());
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 5 }));

    queue.set_frozen_value_at(Frame::new(2));
    // Must not mutate a live queue, and must not freeze it.
    assert!(!queue.is_frozen());
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 5 }));
}

#[test]
fn set_frozen_value_at_with_missing_frame_leaves_value_unchanged() {
    // Evicted/missing-frame fail-safe: requesting a frame that has no
    // confirmed input (here, a frame far beyond what was ever added) must
    // leave the frozen value untouched rather than clobbering it.
    let mut queue = test_queue(0);
    fill_sequential(&mut queue, 5);
    queue.freeze_at(Frame::new(4));
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 4 }));

    // Frame 100 was never added: confirmed_input(100) errors -> no-op.
    queue.set_frozen_value_at(Frame::new(100));
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 4 }));
}
