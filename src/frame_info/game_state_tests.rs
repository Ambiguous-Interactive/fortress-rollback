use super::*;

// ==========================================
// GameState Tests
// ==========================================

#[test]
fn default_state_has_null_frame() {
    let state: GameState<u32> = GameState::default();
    assert_eq!(state.frame, Frame::NULL);
    assert!(state.data.is_none());
    assert!(state.checksum.is_none());
}

#[test]
fn game_state_stores_frame() {
    let state = GameState {
        frame: Frame::new(42),
        data: Some(123u32),
        checksum: None,
    };
    assert_eq!(state.frame, Frame::new(42));
}

#[test]
fn game_state_stores_data() {
    let state = GameState {
        frame: Frame::new(0),
        data: Some("test state".to_string()),
        checksum: None,
    };
    assert_eq!(state.data, Some("test state".to_string()));
}

#[test]
fn game_state_stores_checksum() {
    let state = GameState {
        frame: Frame::new(0),
        data: Some(0u8),
        checksum: Some(0xDEAD_BEEF),
    };
    assert_eq!(state.checksum, Some(0xDEAD_BEEF));
}

#[test]
#[allow(clippy::redundant_clone)]
fn game_state_clone_preserves_all_fields() {
    let state = GameState {
        frame: Frame::new(100),
        data: Some(vec![1, 2, 3]),
        checksum: Some(12345),
    };
    let cloned = state.clone();
    assert_eq!(cloned.frame, Frame::new(100));
    assert_eq!(cloned.data, Some(vec![1, 2, 3]));
    assert_eq!(cloned.checksum, Some(12345));
}

#[test]
fn game_state_debug_format() {
    let state = GameState {
        frame: Frame::new(5),
        data: Some(42u32),
        checksum: Some(100),
    };
    let debug_str = format!("{:?}", state);
    assert!(debug_str.contains("frame"));
    assert!(debug_str.contains("data"));
    assert!(debug_str.contains("checksum"));
}

#[test]
fn game_state_with_none_data() {
    let state: GameState<String> = GameState {
        frame: Frame::new(10),
        data: None,
        checksum: Some(999),
    };
    assert!(state.data.is_none());
    assert_eq!(state.checksum, Some(999));
}

#[test]
fn game_state_max_frame_value() {
    let state = GameState {
        frame: Frame::new(i32::MAX),
        data: Some(0u8),
        checksum: None,
    };
    assert_eq!(state.frame, Frame::new(i32::MAX));
}

#[test]
fn game_state_max_checksum_value() {
    let state = GameState {
        frame: Frame::new(0),
        data: Some(0u8),
        checksum: Some(u128::MAX),
    };
    assert_eq!(state.checksum, Some(u128::MAX));
}

#[test]
fn game_state_complex_data_type() {
    #[derive(Clone, Debug, PartialEq)]
    struct ComplexState {
        position: (f32, f32),
        velocity: (f32, f32),
        health: i32,
    }

    let state = GameState {
        frame: Frame::new(50),
        data: Some(ComplexState {
            position: (1.5, 2.5),
            velocity: (-0.5, 0.0),
            health: 100,
        }),
        checksum: Some(0xCAFEBABE),
    };

    assert_eq!(state.frame, Frame::new(50));
    assert_eq!(state.data.as_ref().unwrap().health, 100);
    assert_eq!(state.checksum, Some(0xCAFEBABE));
}
