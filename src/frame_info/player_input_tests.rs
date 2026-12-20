use super::*;

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default, Debug)]
struct TestInput {
    inp: u8,
}

// ==========================================
// Constructor Tests
// ==========================================

#[test]
fn new_creates_player_input() {
    let input = PlayerInput::new(Frame::new(5), TestInput { inp: 42 });
    assert_eq!(input.frame, Frame::new(5));
    assert_eq!(input.input.inp, 42);
}

#[test]
fn blank_input_uses_default() {
    let input = PlayerInput::<TestInput>::blank_input(Frame::new(10));
    assert_eq!(input.frame, Frame::new(10));
    assert_eq!(input.input, TestInput::default());
}

#[test]
fn blank_input_with_null_frame() {
    let input = PlayerInput::<TestInput>::blank_input(Frame::NULL);
    assert_eq!(input.frame, Frame::NULL);
    assert_eq!(input.input, TestInput::default());
}

// ==========================================
// Equality Tests (equal method)
// ==========================================

#[test]
fn test_input_equality() {
    let input1 = PlayerInput::new(Frame::new(0), TestInput { inp: 5 });
    let input2 = PlayerInput::new(Frame::new(0), TestInput { inp: 5 });
    assert!(input1.equal(&input2, false));
}

#[test]
fn test_input_equality_input_only() {
    let input1 = PlayerInput::new(Frame::new(0), TestInput { inp: 5 });
    let input2 = PlayerInput::new(Frame::new(5), TestInput { inp: 5 });
    assert!(input1.equal(&input2, true)); // different frames, but does not matter
}

#[test]
fn test_input_equality_fail() {
    let input1 = PlayerInput::new(Frame::new(0), TestInput { inp: 5 });
    let input2 = PlayerInput::new(Frame::new(0), TestInput { inp: 7 });
    assert!(!input1.equal(&input2, false)); // different bits
}

#[test]
fn equal_different_frames_input_only_true() {
    let input1 = PlayerInput::new(Frame::new(100), TestInput { inp: 50 });
    let input2 = PlayerInput::new(Frame::new(200), TestInput { inp: 50 });
    // With input_only=true, frames are ignored
    assert!(input1.equal(&input2, true));
}

#[test]
fn equal_different_frames_input_only_false() {
    let input1 = PlayerInput::new(Frame::new(100), TestInput { inp: 50 });
    let input2 = PlayerInput::new(Frame::new(200), TestInput { inp: 50 });
    // With input_only=false, frames matter
    assert!(!input1.equal(&input2, false));
}

#[test]
fn equal_null_frames() {
    let input1 = PlayerInput::new(Frame::NULL, TestInput { inp: 10 });
    let input2 = PlayerInput::new(Frame::NULL, TestInput { inp: 10 });
    assert!(input1.equal(&input2, false));
}

// ==========================================
// PartialEq Trait Tests
// ==========================================

#[test]
fn partial_eq_same_inputs() {
    let input1 = PlayerInput::new(Frame::new(0), TestInput { inp: 5 });
    let input2 = PlayerInput::new(Frame::new(0), TestInput { inp: 5 });
    assert_eq!(input1, input2);
}

#[test]
fn partial_eq_different_inputs() {
    let input1 = PlayerInput::new(Frame::new(0), TestInput { inp: 5 });
    let input2 = PlayerInput::new(Frame::new(0), TestInput { inp: 6 });
    assert_ne!(input1, input2);
}

#[test]
fn partial_eq_different_frames() {
    let input1 = PlayerInput::new(Frame::new(0), TestInput { inp: 5 });
    let input2 = PlayerInput::new(Frame::new(1), TestInput { inp: 5 });
    assert_ne!(input1, input2);
}

// ==========================================
// Clone/Copy Tests
// ==========================================

#[test]
#[allow(clippy::clone_on_copy)]
fn clone_preserves_data() {
    let input = PlayerInput::new(Frame::new(42), TestInput { inp: 99 });
    let cloned = input.clone();
    assert_eq!(input, cloned);
}

#[test]
fn copy_semantics() {
    let input = PlayerInput::new(Frame::new(1), TestInput { inp: 2 });
    let copied = input; // Should copy, not move
    assert_eq!(input.frame, copied.frame);
    assert_eq!(input.input, copied.input);
}

// ==========================================
// Debug Tests
// ==========================================

#[test]
fn debug_format_contains_fields() {
    let input = PlayerInput::new(Frame::new(10), TestInput { inp: 20 });
    let debug_str = format!("{:?}", input);
    assert!(debug_str.contains("frame"));
    assert!(debug_str.contains("input"));
}

// ==========================================
// Edge Cases
// ==========================================

#[test]
fn max_frame_value() {
    let input = PlayerInput::new(Frame::new(i32::MAX), TestInput { inp: 0 });
    assert_eq!(input.frame, Frame::new(i32::MAX));
}

#[test]
fn max_input_value() {
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: u8::MAX });
    assert_eq!(input.input.inp, u8::MAX);
}

#[test]
fn frame_zero() {
    let input = PlayerInput::new(Frame::new(0), TestInput { inp: 1 });
    assert_eq!(input.frame, Frame::new(0));
}

// ==========================================
// Complex Input Type Tests
// ==========================================

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default, Debug)]
struct ComplexInput {
    x: i16,
    y: i16,
    buttons: u32,
}

#[test]
fn complex_input_new() {
    let input = PlayerInput::new(
        Frame::new(55),
        ComplexInput {
            x: -100,
            y: 200,
            buttons: 0b1111,
        },
    );
    assert_eq!(input.frame, Frame::new(55));
    assert_eq!(input.input.x, -100);
    assert_eq!(input.input.y, 200);
    assert_eq!(input.input.buttons, 0b1111);
}

#[test]
fn complex_input_blank() {
    let input = PlayerInput::<ComplexInput>::blank_input(Frame::new(99));
    assert_eq!(input.frame, Frame::new(99));
    assert_eq!(input.input, ComplexInput::default());
}

#[test]
fn complex_input_equal() {
    let input1 = PlayerInput::new(
        Frame::new(1),
        ComplexInput {
            x: 10,
            y: 20,
            buttons: 30,
        },
    );
    let input2 = PlayerInput::new(
        Frame::new(1),
        ComplexInput {
            x: 10,
            y: 20,
            buttons: 30,
        },
    );
    assert!(input1.equal(&input2, false));
    assert!(input1.equal(&input2, true));
}
