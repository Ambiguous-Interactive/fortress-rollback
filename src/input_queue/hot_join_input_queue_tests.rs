//! Hot-join tests for `InputQueue`.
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

fn test_queue(player_index: usize) -> InputQueue<TestConfig> {
    InputQueue::<TestConfig>::new(player_index).expect("Failed to create test queue")
}

/// Test 1: a frozen queue ignores inputs until it is reset.
#[test]
fn a_frozen_queue_accepts_inputs_again_after_a_reset() {
    let mut queue = test_queue(0);

    // Add a couple of inputs so the queue has real state.
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 1 })),
        Frame::new(0)
    );
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(1), TestInput { inp: 2 })),
        Frame::new(1)
    );

    queue.freeze();
    assert!(queue.is_frozen());

    // While frozen, add_input is a no-op: it returns the existing
    // last_added_frame (1), NOT a newly-accepted frame, and does not advance.
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(2), TestInput { inp: 3 })),
        Frame::new(1)
    );
    assert_eq!(queue.last_added_frame, Frame::new(1));

    queue.reset_to_frame(Frame::new(2));
    assert!(!queue.is_frozen());

    // After the reset, the next sequential input (frame 2) is accepted.
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(2), TestInput { inp: 3 })),
        Frame::new(2)
    );
    assert_eq!(queue.last_added_frame, Frame::new(2));
}

/// Test 2: `reset_to_frame` to a non-zero frame (delay 0) accepts inputs at F.
#[test]
fn reset_to_frame_nonzero_accepts_at_frame() {
    let mut queue = test_queue(0);
    let f = Frame::new(50);

    queue.reset_to_frame(f);
    assert!(!queue.is_frozen());

    // add_input(input @ F) is accepted (returns F, not NULL).
    assert_eq!(
        queue.add_input(PlayerInput::new(f, TestInput { inp: 7 })),
        f
    );

    // input(F) returns the just-added input as Confirmed.
    let (value, status) = queue.input(f).expect("input at F should be available");
    assert_eq!(value.inp, 7);
    assert_eq!(status, InputStatus::Confirmed);

    // input(F+1) is a prediction (no real input yet).
    let (_pred, pred_status) = queue
        .input(Frame::new(51))
        .expect("input at F+1 should predict");
    assert_eq!(pred_status, InputStatus::Predicted);

    // Sequential adds continue to be accepted.
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(51), TestInput { inp: 8 })),
        Frame::new(51)
    );
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(52), TestInput { inp: 9 })),
        Frame::new(52)
    );
}

#[test]
fn freeze_at_prevalidated_cut_rejects_an_invalid_cut() {
    let mut queue = test_queue(0);
    queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 1 }));
    let confirmed = queue.last_confirmed_input;

    queue.freeze_at_prevalidated_cut(Frame::new(99));

    assert!(!queue.is_frozen());
    assert_eq!(queue.last_confirmed_input, confirmed);
}

#[test]
fn reset_to_frame_reports_overflow_without_mutating_queue() {
    let mut queue = test_queue(0);
    queue
        .set_frame_delay(1)
        .expect("delay 1 is within the ring");
    queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 1 }));
    let last_added = queue.last_added_frame;
    let length = queue.length;

    queue.reset_to_frame(Frame::new(i32::MAX));

    assert_eq!(queue.last_added_frame, last_added);
    assert_eq!(queue.length, length);
}

/// Test 2 (delay variant): reset honors a non-zero frame_delay.
#[test]
fn reset_to_frame_with_delay_accepts_at_frame() {
    let mut queue = test_queue(0);
    queue.set_frame_delay(2).expect("valid delay");
    let f = Frame::new(50);

    queue.reset_to_frame(f);

    // With delay 2, add_input(input @ F) is accepted and reports the
    // delayed frame F + delay = 52.
    assert_eq!(
        queue.add_input(PlayerInput::new(f, TestInput { inp: 7 })),
        Frame::new(52)
    );
    // Subsequent sequential user frames are accepted.
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(51), TestInput { inp: 8 })),
        Frame::new(53)
    );
}

/// Regression guard for the Critical frame-indexing bug: after
/// `reset_to_frame(F)` the circular buffer must be realigned so that
/// `confirmed_input` (which indexes absolutely as `inputs[f % queue_length]`)
/// finds the input added at `F`. F is chosen so that `F % queue_length != 0`
/// (50 % 128 == 50); under the old `head = tail = 0` code the input for F
/// landed at slot 0 while `confirmed_input` read slot 50, returning
/// `NoConfirmedInput`. Covers both delay 0 and a delay > 0 case.
#[test]
fn reset_to_frame_then_confirmed_input_roundtrips() {
    // --- delay 0 ---
    {
        let mut queue = test_queue(0);
        let f = Frame::new(50);
        assert_ne!(f.as_i32() as usize % queue.queue_length(), 0);

        queue.reset_to_frame(f);

        // Accept the joiner's real input at the activation frame.
        assert_eq!(
            queue.add_input(PlayerInput::new(f, TestInput { inp: 7 })),
            f
        );

        // confirmed_input(F + delay) == confirmed_input(F) returns the added
        // value (this is the assertion that fails under the old code).
        let confirmed = queue
            .confirmed_input(f)
            .expect("confirmed_input(F) must find the input added after reset");
        assert_eq!(confirmed.frame, f);
        assert_eq!(confirmed.input.inp, 7);

        // input(F) still reports Confirmed via the tail-relative path.
        let (value, status) = queue.input(f).expect("input at F should be available");
        assert_eq!(value.inp, 7);
        assert_eq!(status, InputStatus::Confirmed);

        // A second sequential add is also addressable by confirmed_input.
        assert_eq!(
            queue.add_input(PlayerInput::new(Frame::new(51), TestInput { inp: 8 })),
            Frame::new(51)
        );
        let confirmed_next = queue
            .confirmed_input(Frame::new(51))
            .expect("confirmed_input(F+1) must find the second input");
        assert_eq!(confirmed_next.input.inp, 8);

        // Discard + invariants still hold after the realigned writes.
        queue.discard_confirmed_frames(Frame::new(51));
        assert!(queue.check_invariants().is_ok());
    }

    // --- delay > 0 ---
    {
        let mut queue = test_queue(0);
        let delay = 3usize;
        queue.set_frame_delay(delay).expect("valid delay");
        let f = Frame::new(50);
        let delayed = Frame::new(f.as_i32() + delay as i32); // 53
        assert_ne!(delayed.as_i32() as usize % queue.queue_length(), 0);

        queue.reset_to_frame(f);

        // add_input(input @ F) is accepted and reports the delayed frame.
        assert_eq!(
            queue.add_input(PlayerInput::new(f, TestInput { inp: 7 })),
            delayed
        );

        // confirmed_input is keyed by the DELAYED frame (that is the frame
        // actually stored in the queue).
        let confirmed = queue
            .confirmed_input(delayed)
            .expect("confirmed_input(F+delay) must find the input added after reset");
        assert_eq!(confirmed.frame, delayed);
        assert_eq!(confirmed.input.inp, 7);

        // input(F+delay) reports Confirmed: with frame delay the input is
        // stored at its DELAYED frame, and the simulation queries `input` by
        // that stored frame (the queue stamps slots with `frame + delay`).
        let (value, status) = queue
            .input(delayed)
            .expect("input at F+delay should be available");
        assert_eq!(value.inp, 7);
        assert_eq!(status, InputStatus::Confirmed);

        // Second sequential add: confirmed_input(F+1+delay) works.
        assert_eq!(
            queue.add_input(PlayerInput::new(Frame::new(51), TestInput { inp: 8 })),
            Frame::new(54)
        );
        let confirmed_next = queue
            .confirmed_input(Frame::new(54))
            .expect("confirmed_input(F+1+delay) must find the second input");
        assert_eq!(confirmed_next.input.inp, 8);

        queue.discard_confirmed_frames(Frame::new(54));
        assert!(queue.check_invariants().is_ok());
    }
}

/// Test 3: `reset_to_frame(0)` reproduces fresh-queue behavior.
#[test]
fn reset_to_frame_zero_matches_fresh_queue() {
    let mut queue = test_queue(0);
    // Mutate the queue first so reset has something to undo.
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 1 })),
        Frame::new(0)
    );
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(1), TestInput { inp: 2 })),
        Frame::new(1)
    );

    queue.reset_to_frame(Frame::new(0));

    // Matches a fresh queue: first-input path is taken.
    assert_eq!(queue.last_added_frame, Frame::NULL);
    assert!(queue.first_frame);
    assert!(!queue.is_frozen());

    // add_input(input @ 0) is accepted.
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 5 })),
        Frame::new(0)
    );
    let (value, status) = queue
        .input(Frame::new(0))
        .expect("input at 0 should be available");
    assert_eq!(value.inp, 5);
    assert_eq!(status, InputStatus::Confirmed);
}

/// Test 4: `reset_to_frame` preserves `last_confirmed_input`, so a
/// pre-real-input prediction equals the preserved confirmed value.
#[test]
fn reset_to_frame_preserves_last_confirmed_input() {
    let mut queue = test_queue(0);

    // `last_confirmed_input` is set by the add_input path (see
    // `add_input_by_frame`). Add an input with a distinctive, non-default
    // value so we can tell a preserved prediction from a default one.
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 200 })),
        Frame::new(0)
    );
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 200 }));

    // Reset forward to a later activation frame.
    let f = Frame::new(10);
    queue.reset_to_frame(f);

    // White-box: the field itself is preserved (not cleared to None).
    assert_eq!(queue.last_confirmed_input, Some(TestInput { inp: 200 }));

    // Behavioral: input(F) before any real input predicts the preserved
    // confirmed value (200), NOT the default (0).
    let (value, status) = queue.input(f).expect("input at F should predict");
    assert_eq!(status, InputStatus::Predicted);
    assert_eq!(value.inp, 200);
}

/// Test 5: freeze then `reset_to_frame(F)` leaves the queue unfrozen and
/// accepting at F (the host reactivation path).
#[test]
fn reset_to_frame_after_freeze_reactivates() {
    let mut queue = test_queue(0);
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 1 })),
        Frame::new(0)
    );
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(1), TestInput { inp: 2 })),
        Frame::new(1)
    );

    queue.freeze();
    assert!(queue.is_frozen());

    let f = Frame::new(20);
    queue.reset_to_frame(f);

    // Reset unfreezes the queue (reactivation).
    assert!(!queue.is_frozen());

    // And it accepts the joiner's real input at the activation frame.
    assert_eq!(
        queue.add_input(PlayerInput::new(f, TestInput { inp: 42 })),
        f
    );
    let (value, status) = queue.input(f).expect("input at F should be available");
    assert_eq!(value.inp, 42);
    assert_eq!(status, InputStatus::Confirmed);
}

/// `refreeze_with_value` after a `reset_to_frame` reopen restores the
/// frozen state with the caller-captured *pre-reopen* frozen value (the
/// N-peer survivor `JoinAborted` path), and re-blocks `add_input`. The
/// joiner input confirmed by the reopened queue (which overwrote
/// `last_confirmed_input`) must NOT leak into the restored value.
#[test]
fn refreeze_with_value_after_reset_restores_pre_reopen_value() {
    let mut queue = test_queue(0);
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 7 })),
        Frame::new(0)
    );
    queue.freeze();
    // The caller captures the agreed frozen value BEFORE the reopen.
    let pre_reopen_value = queue.last_confirmed_input;
    assert_eq!(pre_reopen_value, Some(TestInput { inp: 7 }));

    // Reopen at the activation frame (the survivor reopen), then accept the
    // joiner's real input at F — the aborted attempt's residue, which
    // overwrites the queue's tracked last-confirmed input.
    let f = Frame::new(20);
    queue.reset_to_frame(f);
    assert!(!queue.is_frozen());
    assert_eq!(
        queue.add_input(PlayerInput::new(f, TestInput { inp: 99 })),
        f
    );
    assert_eq!(
            queue.last_confirmed_input,
            Some(TestInput { inp: 99 }),
            "the accepted real input overwrites last_confirmed_input (why the caller must capture pre-reopen)"
        );

    // Abort: re-freeze with the captured value. The frozen value must be
    // the PRE-reopen value, and further inputs are silently ignored again
    // (the frozen no-op returns the existing last_added_frame and mutates
    // nothing).
    queue.refreeze_with_value(pre_reopen_value);
    assert!(queue.is_frozen());
    assert_eq!(queue.last_confirmed_input, pre_reopen_value);
    assert_eq!(
        queue.add_input(PlayerInput::new(
            safe_frame_add!(f, 1, "test"),
            TestInput { inp: 100 }
        )),
        f,
        "a re-frozen queue must ignore inputs (no-op returns last_added_frame)"
    );
    assert_eq!(
        queue.last_confirmed_input, pre_reopen_value,
        "the ignored input must not alter the restored frozen value"
    );
}

/// `refreeze_with_value` is idempotent on an already-frozen queue given the
/// same value.
#[test]
fn refreeze_with_value_is_idempotent_when_frozen() {
    let mut queue = test_queue(0);
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 7 })),
        Frame::new(0)
    );
    queue.freeze();
    let frozen_value = queue.last_confirmed_input;

    queue.refreeze_with_value(frozen_value);

    assert!(queue.is_frozen());
    assert_eq!(queue.last_confirmed_input, frozen_value);
}

/// Test 6: `reset_to_frame` with a negative frame is a no-op and does not panic.
#[test]
fn reset_to_frame_negative_is_noop() {
    let mut queue = test_queue(0);
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 1 })),
        Frame::new(0)
    );
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(1), TestInput { inp: 2 })),
        Frame::new(1)
    );

    let before = queue.clone();

    // NULL frame: no-op.
    queue.reset_to_frame(Frame::NULL);
    assert_eq!(queue.head, before.head);
    assert_eq!(queue.tail, before.tail);
    assert_eq!(queue.length, before.length);
    assert_eq!(queue.first_frame, before.first_frame);
    assert_eq!(queue.last_added_frame, before.last_added_frame);
    assert_eq!(queue.last_confirmed_input, before.last_confirmed_input);
    assert_eq!(queue.frozen, before.frozen);

    // A different negative frame: also a no-op.
    queue.reset_to_frame(Frame::new(-5));
    assert_eq!(queue.last_added_frame, before.last_added_frame);
    assert_eq!(queue.length, before.length);
}

/// Hot-join seeding: after `reset_to_frame(F)` a prediction episode enters
/// at the activation frame `F` — the repositioned queue's first missing
/// frame — even when the first request lands beyond it, so the joiner's
/// real activation-frame input is compared against the preserved frozen
/// value and a divergence triggers a rollback.
#[test]
fn prediction_entry_after_reset_to_frame_starts_at_activation_frame() {
    let mut queue = test_queue(0);
    // The frozen value preserved across the reset (the prediction base).
    assert_eq!(
        queue.add_input(PlayerInput::new(Frame::new(0), TestInput { inp: 200 })),
        Frame::new(0)
    );
    queue.freeze();

    let f = Frame::new(20);
    queue.reset_to_frame(f);

    // The host advances past the activation frame before the joiner's real
    // inputs arrive: the first request lands at frame 23.
    let (value, status) = queue.input(Frame::new(23)).expect("prediction after reset");
    assert_eq!(status, InputStatus::Predicted);
    assert_eq!(value.inp, 200, "prediction uses the preserved frozen value");
    assert_eq!(
        queue.prediction.frame, f,
        "episode must enter at the activation frame, not the requested frame"
    );

    // The joiner's real activation-frame input differs from the frozen
    // value: the misprediction must be detected at exactly F.
    assert_eq!(
        queue.add_input(PlayerInput::new(f, TestInput { inp: 42 })),
        f
    );
    assert_eq!(queue.first_incorrect_frame(), f);
}
