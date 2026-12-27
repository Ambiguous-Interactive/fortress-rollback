use super::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::net::SocketAddr;

// Test configuration
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Debug)]
struct TestInput {
    inp: u32,
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "hot-join", derive(Serialize, Deserialize))]
struct TestState;

struct TestConfig;

impl Config for TestConfig {
    type Input = TestInput;
    type State = TestState;
    type Address = SocketAddr;
}

struct OneByteInputConfig;

impl Config for OneByteInputConfig {
    type Input = u8;
    type State = TestState;
    type Address = SocketAddr;
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum BalancedVariableInput {
    Short,
    Medium(u32),
    Long(u64),
}

impl Default for BalancedVariableInput {
    fn default() -> Self {
        Self::Medium(0)
    }
}

struct BalancedVariableInputConfig;

impl Config for BalancedVariableInputConfig {
    type Input = BalancedVariableInput;
    type State = TestState;
    type Address = SocketAddr;
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
struct AllocatingDeserializeInput;

impl Serialize for AllocatingDeserializeInput {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_u8(0)
    }
}

impl<'de> Deserialize<'de> for AllocatingDeserializeInput {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let _payload = Vec::<u8>::deserialize(deserializer)?;
        Ok(Self)
    }
}

struct AllocatingDeserializeInputConfig;

impl Config for AllocatingDeserializeInputConfig {
    type Input = AllocatingDeserializeInput;
    type State = TestState;
    type Address = SocketAddr;
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Deserialize)]
struct FailingSerializeInput;

impl Serialize for FailingSerializeInput {
    fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        Err(serde::ser::Error::custom(
            "deliberate test serialization failure",
        ))
    }
}

struct FailingSerializeInputConfig;

impl Config for FailingSerializeInputConfig {
    type Input = FailingSerializeInput;
    type State = TestState;
    type Address = SocketAddr;
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Deserialize)]
struct FlaggedSerializeInput {
    fail: bool,
}

impl Serialize for FlaggedSerializeInput {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if self.fail {
            return Err(serde::ser::Error::custom(
                "deliberate per-player serialization failure",
            ));
        }
        serializer.serialize_u8(0)
    }
}

struct FlaggedSerializeInputConfig;

impl Config for FlaggedSerializeInputConfig {
    type Input = FlaggedSerializeInput;
    type State = TestState;
    type Address = SocketAddr;
}

// ==========================================
// Constructor Tests
// ==========================================

#[test]
fn zeroed_creates_correct_size_for_single_player() {
    let input_bytes = InputBytes::zeroed::<TestConfig>(1).unwrap();
    assert_eq!(input_bytes.frame, Frame::NULL);
    // TestInput is u32 = 4 bytes, so single player needs 4 bytes
    assert_eq!(input_bytes.bytes.len(), 4);
    assert!(input_bytes.bytes.iter().all(|&b| b == 0));
}

#[test]
fn zeroed_creates_correct_size_for_multiple_players() {
    let input_bytes = InputBytes::zeroed::<TestConfig>(4).unwrap();
    assert_eq!(input_bytes.frame, Frame::NULL);
    // 4 players * 4 bytes each = 16 bytes
    assert_eq!(input_bytes.bytes.len(), 16);
    assert!(input_bytes.bytes.iter().all(|&b| b == 0));
}

#[test]
fn zeroed_with_zero_players_creates_empty_bytes() {
    let input_bytes = InputBytes::zeroed::<TestConfig>(0).unwrap();
    assert_eq!(input_bytes.frame, Frame::NULL);
    assert!(
        input_bytes.bytes.is_empty(),
        "input_bytes.bytes is expected to be empty"
    );
}

#[test]
fn zeroed_reports_failing_default_input_serialization() {
    let Err(error) = InputBytes::zeroed::<FailingSerializeInputConfig>(1) else {
        panic!("a failing Config::Input serializer must fail zeroed input creation");
    };

    assert!(matches!(
        error,
        FortressError::SerializationErrorStructured {
            kind: SerializationErrorKind::EndpointCreationFailed,
        }
    ));
}

#[test]
fn try_from_inputs_reports_failing_default_input_serialization() {
    let inputs = BTreeMap::new();
    let Err(error) = InputBytes::try_from_inputs::<FailingSerializeInputConfig>(1, &inputs) else {
        panic!("a failing Config::Input serializer must fail input serialization");
    };

    assert!(matches!(
        error,
        FortressError::SerializationErrorStructured {
            kind: SerializationErrorKind::EndpointCreationFailed,
        }
    ));
}

#[test]
fn try_from_inputs_reports_per_player_serialization_failure() {
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(Frame::new(1), FlaggedSerializeInput { fail: true }),
    );

    let Err(error) = InputBytes::try_from_inputs::<FlaggedSerializeInputConfig>(1, &inputs) else {
        panic!("a failing per-player serializer must fail input serialization");
    };

    assert!(matches!(
        error,
        FortressError::SerializationErrorStructured {
            kind: SerializationErrorKind::EndpointCreationFailed,
        }
    ));
}

#[test]
fn log_input_decode_error_reports_every_rejection_kind() {
    let observer = std::sync::Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope = crate::telemetry::push_violation_observer(observer.clone());
    let errors = [
        InputBytesDecodeError::AllocationFailed {
            requested_players: usize::MAX,
        },
        InputBytesDecodeError::ZeroPlayers,
        InputBytesDecodeError::ByteLengthNotDivisible {
            byte_len: 5,
            num_players: 2,
        },
        InputBytesDecodeError::PlayerByteRangeOutOfBounds {
            player: 1,
            start: 4,
            end: 8,
            byte_len: 5,
        },
        InputBytesDecodeError::PlayerDecodeFailed { player: 1 },
        InputBytesDecodeError::PlayerDecodeTrailingBytes {
            player: 1,
            consumed: 3,
            slice_len: 4,
        },
    ];

    for error in errors {
        log_input_decode_error(error);
    }

    assert_eq!(
        observer
            .violations_of_kind(crate::telemetry::ViolationKind::NetworkProtocol)
            .len(),
        errors.len()
    );
}

#[test]
fn zeroed_reports_allocation_failure_without_relabeling_it_as_serialization() {
    let Err(error) = InputBytes::zeroed::<OneByteInputConfig>(usize::MAX) else {
        panic!("oversized zeroed input buffer unexpectedly succeeded");
    };
    // `usize::MAX` is 32-bit on 32-bit targets; the diagnostic widens it.
    let expected = u64::try_from(usize::MAX).unwrap_or(u64::MAX);

    assert!(matches!(
        error,
        FortressError::InvalidRequestStructured {
            kind: crate::InvalidRequestKind::AllocationFailed {
                context: "input_bytes.zeroed",
                requested_elements,
            }
        } if requested_elements == expected
    ));
}

// ==========================================
// from_inputs Tests
// ==========================================

#[test]
fn from_inputs_creates_correct_bytes() {
    let frame = Frame::new(42);
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(frame, TestInput { inp: 12345 }),
    );

    let input_bytes = InputBytes::from_inputs::<TestConfig>(1, &inputs);
    assert_eq!(input_bytes.frame, frame);
    assert_eq!(input_bytes.bytes.len(), 4);
}

#[test]
fn from_inputs_multiple_players() {
    let frame = Frame::new(10);
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(frame, TestInput { inp: 100 }),
    );
    inputs.insert(
        PlayerHandle::new(1),
        PlayerInput::new(frame, TestInput { inp: 200 }),
    );

    let input_bytes = InputBytes::from_inputs::<TestConfig>(2, &inputs);
    assert_eq!(input_bytes.frame, frame);
    assert_eq!(input_bytes.bytes.len(), 8); // 2 players * 4 bytes
}

#[test]
fn from_inputs_empty_map_creates_empty_bytes() {
    let inputs = BTreeMap::new();
    let input_bytes = InputBytes::from_inputs::<TestConfig>(0, &inputs);
    assert_eq!(input_bytes.frame, Frame::NULL);
    assert!(
        input_bytes.bytes.is_empty(),
        "input_bytes.bytes is expected to be empty"
    );
}

#[test]
fn from_inputs_uses_first_non_null_frame() {
    let frame1 = Frame::NULL;
    let frame2 = Frame::new(100);
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(frame1, TestInput { inp: 1 }),
    );
    inputs.insert(
        PlayerHandle::new(1),
        PlayerInput::new(frame2, TestInput { inp: 2 }),
    );

    let input_bytes = InputBytes::from_inputs::<TestConfig>(2, &inputs);
    // Should use frame2 since frame1 is NULL
    assert_eq!(input_bytes.frame, frame2);
}

#[test]
fn from_inputs_partial_players() {
    // Only player 0 has input, but we have 2 players
    let frame = Frame::new(50);
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(frame, TestInput { inp: 42 }),
    );

    let input_bytes = InputBytes::from_inputs::<TestConfig>(2, &inputs);
    // Only serializes inputs that exist - results in 4 bytes for player 0
    assert_eq!(input_bytes.bytes.len(), 4);
}

#[test]
fn map_and_slot_input_sources_encode_identically() {
    let frame = Frame::new(50);
    let player_zero = PlayerInput::new(frame, TestInput { inp: 42 });
    let player_two = PlayerInput::new(frame, TestInput { inp: 99 });
    let mut map = BTreeMap::new();
    map.insert(PlayerHandle::new(2), player_two);
    map.insert(PlayerHandle::new(0), player_zero);
    let slots = vec![Some(player_zero), None, Some(player_two)];

    let from_map = InputBytes::try_from_inputs::<TestConfig>(3, &map).unwrap();
    let from_slots = InputBytes::try_from_inputs::<TestConfig>(3, slots.as_slice()).unwrap();

    assert_eq!(from_slots.frame, from_map.frame);
    assert_eq!(from_slots.bytes, from_map.bytes);
}

#[test]
fn ordered_slice_serializable_len_pre_reserves_the_complete_batch() {
    let frame = Frame::new(7);
    let inputs = [
        PlayerInput::new(frame, TestInput { inp: 1 }),
        PlayerInput::new(frame, TestInput { inp: 2 }),
        PlayerInput::new(frame, TestInput { inp: 3 }),
    ];
    let from_slice = InputBytes::try_from_inputs::<TestConfig>(3, inputs.as_slice()).unwrap();

    // `TestInput` is four encoded bytes, so the complete-slice estimate must
    // reserve the twelve-byte batch up front. A truncated estimate would
    // grow the buffer instead and weaken the bounded-allocation contract.
    assert_eq!(from_slice.bytes.len(), 12);
    assert_eq!(
        from_slice.bytes.capacity(),
        12,
        "the ordered-slice source must pre-reserve every serializable player"
    );
}

#[test]
fn ordered_slice_input_source_matches_map_with_blanks_and_truncation() {
    let frame = Frame::new(50);
    let blank = PlayerInput::blank_input(Frame::NULL);
    let player_one = PlayerInput::new(frame, TestInput { inp: 11 });
    let player_two = PlayerInput::new(frame, TestInput { inp: 22 });

    let mut map = BTreeMap::new();
    map.insert(PlayerHandle::new(0), blank);
    map.insert(PlayerHandle::new(1), player_one);
    map.insert(PlayerHandle::new(2), player_two);
    let ordered = [blank, player_one, player_two];

    for num_players in [1_usize, 3] {
        let from_map = InputBytes::try_from_inputs::<TestConfig>(num_players, &map).unwrap();
        let from_slice =
            InputBytes::try_from_inputs::<TestConfig>(num_players, ordered.as_slice()).unwrap();
        assert_eq!(
            (from_slice.frame, from_slice.bytes),
            (from_map.frame, from_map.bytes),
            "ordered slice must match the map for {num_players} players"
        );
    }
}

#[test]
fn try_from_inputs_rejects_variable_width_per_player_input() {
    let default_len = codec::encoded_len(&BalancedVariableInput::default()).unwrap();
    let short_len = codec::encoded_len(&BalancedVariableInput::Short).unwrap();
    let long_len = codec::encoded_len(&BalancedVariableInput::Long(7)).unwrap();
    assert_eq!(
        short_len + long_len,
        default_len * 2,
        "test fixture must keep the aggregate width balanced"
    );

    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(Frame::new(50), BalancedVariableInput::Short),
    );
    inputs.insert(
        PlayerHandle::new(1),
        PlayerInput::new(Frame::new(50), BalancedVariableInput::Long(7)),
    );

    let result = InputBytes::try_from_inputs::<BalancedVariableInputConfig>(2, &inputs);
    assert!(matches!(
        result,
        Err(FortressError::InternalErrorStructured {
            kind: InternalErrorKind::InputEncodeLengthMismatch {
                player: 0,
                input_len,
                expected_len
            }
        }) if input_len == short_len && expected_len == default_len
    ));
}

// ==========================================
// to_player_inputs Tests
// ==========================================

#[test]
fn to_player_inputs_roundtrip_single_player() {
    let frame = Frame::new(99);
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(frame, TestInput { inp: 0xDEAD_BEEF }),
    );

    let input_bytes = InputBytes::from_inputs::<TestConfig>(1, &inputs);
    let player_inputs = input_bytes.to_player_inputs::<TestConfig>(1);

    assert_eq!(player_inputs.len(), 1);
    assert_eq!(player_inputs[0].frame, frame);
    assert_eq!(player_inputs[0].input.inp, 0xDEAD_BEEF);
}

#[test]
fn to_player_inputs_roundtrip_multiple_players() {
    let frame = Frame::new(50);
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(frame, TestInput { inp: 111 }),
    );
    inputs.insert(
        PlayerHandle::new(1),
        PlayerInput::new(frame, TestInput { inp: 222 }),
    );
    inputs.insert(
        PlayerHandle::new(2),
        PlayerInput::new(frame, TestInput { inp: 333 }),
    );

    let input_bytes = InputBytes::from_inputs::<TestConfig>(3, &inputs);
    let player_inputs = input_bytes.to_player_inputs::<TestConfig>(3);

    assert_eq!(player_inputs.len(), 3);
    assert_eq!(player_inputs[0].input.inp, 111);
    assert_eq!(player_inputs[1].input.inp, 222);
    assert_eq!(player_inputs[2].input.inp, 333);
}

#[test]
fn to_player_inputs_with_zero_players_returns_empty() {
    let input_bytes = InputBytes::zeroed::<TestConfig>(0).unwrap();
    let player_inputs = input_bytes.to_player_inputs::<TestConfig>(0);
    assert!(
        player_inputs.is_empty(),
        "player_inputs is expected to be empty"
    );
}

#[test]
fn to_player_inputs_mismatched_size_returns_partial() {
    let input_bytes = InputBytes {
        frame: Frame::new(10),
        bytes: vec![1, 2, 3, 4, 5], // 5 bytes, not divisible by 2
    };

    // Should return empty because bytes not divisible by num_players
    let player_inputs = input_bytes.to_player_inputs::<TestConfig>(2);
    assert!(
        player_inputs.is_empty(),
        "player_inputs is expected to be empty"
    );
}

#[test]
fn to_player_inputs_rejects_padded_per_player_slices() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&123_u32.to_le_bytes());
    bytes.push(0xAA);
    bytes.extend_from_slice(&456_u32.to_le_bytes());
    bytes.push(0xBB);
    let input_bytes = InputBytes {
        frame: Frame::new(10),
        bytes,
    };

    let player_inputs = input_bytes.to_player_inputs::<TestConfig>(2);

    assert!(
        player_inputs.is_empty(),
        "player_inputs is expected to be empty"
    );
}

#[test]
fn try_to_player_inputs_exact_rejects_padded_per_player_slices() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&123_u32.to_le_bytes());
    bytes.push(0xAA);
    bytes.extend_from_slice(&456_u32.to_le_bytes());
    bytes.push(0xBB);
    let input_bytes = InputBytes {
        frame: Frame::new(10),
        bytes,
    };

    let err = input_bytes
        .try_to_player_inputs_exact::<TestConfig>(2)
        .unwrap_err();

    assert!(matches!(
        err,
        InputBytesDecodeError::PlayerDecodeTrailingBytes {
            player: 0,
            consumed: 4,
            slice_len: 5,
        }
    ));
}

#[test]
fn try_to_player_inputs_exact_rejects_allocating_input_length_bomb() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&u64::MAX.to_le_bytes());
    let input_bytes = InputBytes {
        frame: Frame::new(10),
        bytes,
    };

    let err = input_bytes
        .try_to_player_inputs_exact::<AllocatingDeserializeInputConfig>(1)
        .unwrap_err();

    assert!(matches!(
        err,
        InputBytesDecodeError::PlayerDecodeFailed { player: 0 }
    ));
}

#[test]
fn player_byte_range_rejects_arithmetic_overflow() {
    let result = InputBytes::player_byte_range(usize::MAX, 2, usize::MAX);

    assert!(matches!(
        result,
        Err(InputBytesDecodeError::PlayerByteRangeOutOfBounds {
            player: usize::MAX,
            end: usize::MAX,
            ..
        })
    ));
}

// ==========================================
// Clone Tests
// ==========================================

#[test]
#[allow(clippy::redundant_clone)]
fn clone_preserves_data() {
    let input_bytes = InputBytes {
        frame: Frame::new(123),
        bytes: vec![1, 2, 3, 4],
    };

    let cloned = input_bytes.clone();
    assert_eq!(cloned.frame, Frame::new(123));
    assert_eq!(cloned.bytes, vec![1, 2, 3, 4]);
}

#[test]
fn clone_is_independent() {
    let mut input_bytes = InputBytes {
        frame: Frame::new(100),
        bytes: vec![10, 20, 30],
    };

    let cloned = input_bytes.clone();

    // Modify original
    input_bytes.frame = Frame::new(999);
    input_bytes.bytes[0] = 0xFF;

    // Clone should be unchanged
    assert_eq!(cloned.frame, Frame::new(100));
    assert_eq!(cloned.bytes[0], 10);
}

// ==========================================
// Edge Case Tests
// ==========================================

#[test]
fn frame_null_handling() {
    let input_bytes = InputBytes {
        frame: Frame::NULL,
        bytes: vec![0, 0, 0, 0],
    };

    let player_inputs = input_bytes.to_player_inputs::<TestConfig>(1);
    assert_eq!(player_inputs.len(), 1);
    assert_eq!(player_inputs[0].frame, Frame::NULL);
}

#[test]
fn large_player_count() {
    let input_bytes = InputBytes::zeroed::<TestConfig>(100).unwrap();
    // 100 players * 4 bytes = 400 bytes
    assert_eq!(input_bytes.bytes.len(), 400);

    let player_inputs = input_bytes.to_player_inputs::<TestConfig>(100);
    assert_eq!(player_inputs.len(), 100);
    // All inputs should be default (zeroed)
    for input in &player_inputs {
        assert_eq!(input.input, TestInput::default());
    }
}

#[test]
fn max_frame_value() {
    let max_frame = Frame::new(i32::MAX);
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(max_frame, TestInput { inp: 42 }),
    );

    let input_bytes = InputBytes::from_inputs::<TestConfig>(1, &inputs);
    let player_inputs = input_bytes.to_player_inputs::<TestConfig>(1);

    assert_eq!(player_inputs[0].frame, max_frame);
}

#[test]
fn max_input_value() {
    let frame = Frame::new(1);
    let mut inputs = BTreeMap::new();
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(frame, TestInput { inp: u32::MAX }),
    );

    let input_bytes = InputBytes::from_inputs::<TestConfig>(1, &inputs);
    let player_inputs = input_bytes.to_player_inputs::<TestConfig>(1);

    assert_eq!(player_inputs[0].input.inp, u32::MAX);
}

#[test]
fn preserves_player_order() {
    let frame = Frame::new(5);
    let mut inputs = BTreeMap::new();
    // Insert in reverse order to verify ordering is maintained
    inputs.insert(
        PlayerHandle::new(3),
        PlayerInput::new(frame, TestInput { inp: 3 }),
    );
    inputs.insert(
        PlayerHandle::new(2),
        PlayerInput::new(frame, TestInput { inp: 2 }),
    );
    inputs.insert(
        PlayerHandle::new(1),
        PlayerInput::new(frame, TestInput { inp: 1 }),
    );
    inputs.insert(
        PlayerHandle::new(0),
        PlayerInput::new(frame, TestInput { inp: 0 }),
    );

    let input_bytes = InputBytes::from_inputs::<TestConfig>(4, &inputs);
    let player_inputs = input_bytes.to_player_inputs::<TestConfig>(4);

    // Verify order is 0, 1, 2, 3 (ascending by handle)
    for (i, input) in player_inputs.iter().enumerate() {
        assert_eq!(input.input.inp, i as u32);
    }
}

// ==========================================
// Complex Input Type Test
// ==========================================

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Debug)]
struct ComplexInput {
    x: i32,
    y: i32,
    buttons: u16,
    flags: u8,
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "hot-join", derive(Serialize, Deserialize))]
struct ComplexState;

struct ComplexConfig;

impl Config for ComplexConfig {
    type Input = ComplexInput;
    type State = ComplexState;
    type Address = SocketAddr;
}

#[test]
fn complex_input_roundtrip() {
    let frame = Frame::new(77);
    let complex_input = ComplexInput {
        x: -500,
        y: 1000,
        buttons: 0b1010_1010,
        flags: 0xFF,
    };

    let mut inputs = BTreeMap::new();
    inputs.insert(PlayerHandle::new(0), PlayerInput::new(frame, complex_input));

    let input_bytes = InputBytes::from_inputs::<ComplexConfig>(1, &inputs);
    let player_inputs = input_bytes.to_player_inputs::<ComplexConfig>(1);

    assert_eq!(player_inputs.len(), 1);
    assert_eq!(player_inputs[0].frame, frame);
    assert_eq!(player_inputs[0].input.x, -500);
    assert_eq!(player_inputs[0].input.y, 1000);
    assert_eq!(player_inputs[0].input.buttons, 0b1010_1010);
    assert_eq!(player_inputs[0].input.flags, 0xFF);
}

// Methods that only tests call. They live here because the package leaves this file out (#1269).

impl InputBytes {
    /// Creates an InputBytes from the given inputs.
    ///
    /// If serialization fails (which should never happen with a properly implemented Config::Input),
    /// returns an empty InputBytes and logs an error via the violation reporter.
    pub fn from_inputs<T: Config>(
        num_players: usize,
        inputs: &BTreeMap<PlayerHandle, PlayerInput<T::Input>>,
    ) -> Self {
        match Self::try_from_inputs::<T>(num_players, inputs) {
            Ok(input_bytes) => input_bytes,
            Err(err) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "Failed to serialize input bytes: {:?}",
                    err
                );
                Self {
                    frame: Frame::NULL,
                    bytes: Vec::new(),
                }
            },
        }
    }

    /// Converts InputBytes to a vector of PlayerInput.
    ///
    /// If the data is malformed or deserialization fails, returns an empty vector and logs an error.
    pub fn to_player_inputs<T: Config>(&self, num_players: usize) -> Vec<PlayerInput<T::Input>> {
        match self.try_to_player_inputs_exact::<T>(num_players) {
            Ok(player_inputs) => player_inputs.into_vec(),
            Err(err) => {
                log_input_decode_error(err);
                Vec::new()
            },
        }
    }
}
