//! Tests for `hot_join` helpers.
//!
//! Moved out of `hot_join.rs` as a behavior-preserving module split (#593).
//! The module keeps the same `sessions::hot_join::tests` path.

use super::*;
use crate::telemetry::InvariantChecker;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

/// The two-player snapshot with the default size limit and no exclusions.
fn capture_snapshot<T: Config>(
    sync_layer: &SyncLayer<T>,
    frame: Frame,
    num_players: usize,
) -> Result<Option<StateSnapshot>, FortressError>
where
    // `capture_snapshot_state` clones the saved state out of its cell.
    T::State: Clone,
{
    capture_snapshot_with_max_wire_bytes(
        sync_layer,
        frame,
        num_players,
        DEFAULT_HOT_JOIN_MAX_SNAPSHOT_WIRE_BYTES,
    )
}

fn capture_snapshot_with_max_wire_bytes<T: Config>(
    sync_layer: &SyncLayer<T>,
    frame: Frame,
    num_players: usize,
    max_snapshot_wire_bytes: usize,
) -> Result<Option<StateSnapshot>, FortressError>
where
    // `capture_snapshot_state` clones the saved state out of its cell.
    T::State: Clone,
{
    capture_snapshot_with_exclusions(
        sync_layer,
        frame,
        num_players,
        max_snapshot_wire_bytes,
        &[],
        ChecksumBasis::none(),
    )
}

fn capture_npeer_snapshot_with_max_wire_bytes<T: Config>(
    sync_layer: &SyncLayer<T>,
    frame: Frame,
    num_players: usize,
    max_snapshot_wire_bytes: usize,
    bridge_inputs: Vec<u8>,
    bridge_statuses: Vec<ConnectionStatus>,
) -> Result<Option<StateSnapshot>, FortressError>
where
    // `capture_snapshot_state` clones the saved state out of its cell.
    T::State: Clone,
{
    capture_npeer_snapshot_with_exclusions(
        sync_layer,
        frame,
        num_players,
        max_snapshot_wire_bytes,
        bridge_inputs,
        bridge_statuses,
        &[],
        ChecksumBasis::none(),
    )
}

/// A non-trivial state containing a `Vec` so we exercise variable-width
/// state and the bounded-decode path. Derives the bounds the `hot-join`
/// `Config::State` requires (and, under `sync-send`, `Send + Sync`, which a
/// `Vec`/`u32`-only struct satisfies automatically).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct VecState {
    counter: u32,
    items: Vec<u32>,
    label: String,
}

impl VecState {
    fn sample() -> Self {
        Self {
            counter: 0xDEAD_BEEF,
            items: vec![1, 2, 3, 4, 5, 0xFFFF_FFFF],
            label: "hot-join".to_owned(),
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Debug)]
struct TestInput {
    inp: u8,
}

struct TestConfig;

impl Config for TestConfig {
    type Input = TestInput;
    type State = VecState;
    type Address = SocketAddr;
}

#[derive(Clone, Debug, Default, Deserialize)]
struct FailingState;

impl Serialize for FailingState {
    fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        Err(serde::ser::Error::custom(
            "deliberate test state serialization failure",
        ))
    }
}

struct FailingStateConfig;

impl Config for FailingStateConfig {
    type Input = TestInput;
    type State = FailingState;
    type Address = SocketAddr;
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Deserialize)]
struct FailingInput;

impl Serialize for FailingInput {
    fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        Err(serde::ser::Error::custom(
            "deliberate test input serialization failure",
        ))
    }
}

struct FailingInputConfig;

impl Config for FailingInputConfig {
    type Input = FailingInput;
    type State = VecState;
    type Address = SocketAddr;
}

/// Builds a `SyncLayer` and saves `state` (with `checksum`) at frame `f` by
/// advancing to `f` then driving `save_current_state` + `cell.save`, mirror
/// of the sync_layer tests' save pattern.
fn layer_with_saved_state(
    num_players: usize,
    frame: Frame,
    state: VecState,
    checksum: Option<u128>,
) -> SyncLayer<TestConfig> {
    let mut layer = SyncLayer::<TestConfig>::new(num_players, 8);
    for _ in 0..frame.as_i32() {
        layer.advance_frame();
    }
    assert_eq!(layer.current_frame(), frame);
    let request = layer.save_current_state();
    match request {
        FortressRequest::SaveGameState { cell, frame: f } => {
            assert_eq!(f, frame);
            assert!(cell.save(frame, Some(state), checksum));
        },
        other => panic!("expected SaveGameState, got {other}"),
    }
    layer
}

#[test]
fn serialize_then_deserialize_roundtrips() {
    let original = VecState::sample();
    let bytes = serialize_state::<TestConfig>(&original).unwrap();
    let decoded = deserialize_state::<TestConfig>(&bytes).unwrap();
    assert_eq!(decoded, original);
}

#[test]
fn serialize_state_reports_failing_state_serialization() {
    let result = serialize_state::<FailingStateConfig>(&FailingState);

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured { .. })
    ));
}

#[test]
fn serialized_state_len_reports_failing_state_serialization() {
    let result = serialized_state_len::<FailingStateConfig>(&FailingState);

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured { .. })
    ));
}

#[test]
fn encode_bridge_inputs_reports_failing_input_serialization() {
    let inputs = [PlayerInput::new(Frame::new(3), FailingInput)];

    let result = encode_bridge_inputs::<FailingInputConfig>(&inputs);

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured { .. })
    ));
}

#[test]
fn decode_bridge_inputs_reports_impossible_player_count() {
    let result = decode_bridge_inputs::<TestConfig>(&[], usize::MAX);

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured { .. })
    ));
}

#[test]
fn snapshot_wire_len_reports_overflowing_payload_lengths() {
    let statuses = vec![ConnectionStatus::default(); 2];

    let result = snapshot_wire_len(
        Frame::new(5),
        2,
        None,
        usize::MAX,
        usize::MAX,
        &statuses,
        &[],
        &ChecksumBasis::none(),
    );

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured { .. })
    ));
}

#[test]
fn deserialize_rejects_trailing_bytes() {
    let original = VecState::sample();
    let mut bytes = serialize_state::<TestConfig>(&original).unwrap();
    bytes.push(0xAA);

    let result = deserialize_state::<TestConfig>(&bytes);

    assert!(
        matches!(
            result,
            Err(FortressError::SerializationErrorStructured { .. })
        ),
        "state bytes with nested trailing data must be rejected, got {result:?}"
    );
}

#[test]
fn deserialize_rejects_oversized_length_without_oom() {
    // Bincode (fixed-int) encodes `VecState` as: u32 counter (4B),
    // u64 Vec len + elements, u64 String len + bytes. We hand-craft bytes
    // that decode the counter fine, then claim a `Vec<u32>` length of
    // u64::MAX. The bounded decoder must reject this WITHOUT attempting a
    // ~16 EiB allocation or panicking.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0u32.to_le_bytes()); // counter
    bytes.extend_from_slice(&u64::MAX.to_le_bytes()); // items Vec len (absurd)
                                                      // (no element bytes follow; the cap must trip before reading any)

    let result = deserialize_state::<TestConfig>(&bytes);

    assert!(
        matches!(
            result,
            Err(FortressError::SerializationErrorStructured { .. })
        ),
        "huge embedded length must be rejected as a serialization error, got {result:?}"
    );
}

#[test]
fn deserialize_rejects_oversized_string_length_without_oom() {
    // Same guard for the native byte-buffer decode path (String/Vec<u8>),
    // which bincode would otherwise allocate up-front as vec![0u8; len].
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0u32.to_le_bytes()); // counter
    bytes.extend_from_slice(&0u64.to_le_bytes()); // items: empty Vec
    bytes.extend_from_slice(&u64::MAX.to_le_bytes()); // String len (absurd)

    let result = deserialize_state::<TestConfig>(&bytes);

    assert!(
        matches!(
            result,
            Err(FortressError::SerializationErrorStructured { .. })
        ),
        "huge embedded String length must be rejected, got {result:?}"
    );
}

#[test]
fn deserialize_rejects_truncated_bytes() {
    let original = VecState::sample();
    let bytes = serialize_state::<TestConfig>(&original).unwrap();
    // Drop the trailing half so the decode runs out of input mid-state.
    let truncated = &bytes[..bytes.len() / 2];

    let result = deserialize_state::<TestConfig>(truncated);

    assert!(
        matches!(
            result,
            Err(FortressError::SerializationErrorStructured { .. })
        ),
        "truncated bytes must be rejected, got {result:?}"
    );
}

#[test]
fn capture_snapshot_reads_saved_state() {
    let frame = Frame::new(3);
    let state = VecState::sample();
    let checksum = Some(0x1234_5678_9ABC_DEF0_u128);
    let layer = layer_with_saved_state(2, frame, state.clone(), checksum);

    let snapshot = capture_snapshot(&layer, frame, 2)
        .unwrap()
        .expect("a saved state exists at the frame");

    assert_eq!(snapshot.frame, frame);
    assert_eq!(snapshot.num_players, 2);
    assert_eq!(snapshot.checksum, checksum);
    // state_bytes must decode back to the saved state.
    let decoded = deserialize_state::<TestConfig>(&snapshot.state_bytes).unwrap();
    assert_eq!(decoded, state);
}

#[test]
fn capture_snapshot_rejects_oversized_wire_message_before_allocating_state_bytes() {
    let frame = Frame::new(3);
    let state = VecState {
        counter: 7,
        items: vec![42; 256],
        label: "too-large-for-test-cap".to_owned(),
    };
    let layer = layer_with_saved_state(2, frame, state, Some(0x1234));

    let result = capture_snapshot_with_max_wire_bytes(&layer, frame, 2, 64);

    assert!(
        matches!(
            result,
            Err(FortressError::SerializationErrorStructured {
                kind: SerializationErrorKind::Custom(
                    "hot-join snapshot exceeds configured byte limit"
                ),
            })
        ),
        "oversized snapshots must be rejected with a structured serialization error"
    );
}

#[test]
fn capture_snapshot_with_zero_wire_limit_is_rejected() {
    let frame = Frame::new(1);
    let layer = layer_with_saved_state(2, frame, VecState::sample(), None);

    let result = capture_snapshot_with_max_wire_bytes(&layer, frame, 2, 0);

    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "hot_join_max_snapshot_wire_bytes",
                min: 1,
                actual: 0,
                ..
            }
        })
    ));
}

#[test]
fn capture_snapshot_absent_frame_returns_none() {
    // Frame 0 has no saved state (nothing was ever saved).
    let layer = SyncLayer::<TestConfig>::new(2, 8);

    let snapshot = capture_snapshot(&layer, Frame::new(0), 2).unwrap();

    assert!(snapshot.is_none());
}

/// Saves `state`/`checksum` at the layer's *current* frame, asserting the
/// emitted `SaveGameState` request targets that frame. Unlike
/// `layer_with_saved_state`, it operates in place so a test can save at
/// several frames in sequence.
fn save_at_current_frame(
    layer: &mut SyncLayer<TestConfig>,
    state: VecState,
    checksum: Option<u128>,
) {
    let current = layer.current_frame();
    match layer.save_current_state() {
        FortressRequest::SaveGameState { cell, frame } => {
            assert_eq!(frame, current);
            assert!(cell.save(frame, Some(state), checksum));
        },
        other => panic!("expected SaveGameState, got {other}"),
    }
}

#[test]
fn capture_snapshot_returns_none_after_wraparound() {
    // The saved-states buffer holds `max_prediction + 1` cells, indexed by
    // `frame % buffer_len`. With max_prediction = 2 the buffer is 3 cells, so
    // frame 0 and frame 3 (= buffer_len) collide on slot 0. Saving frame 3
    // overwrites frame 0's slot, and the `cell.frame() == frame` guard in
    // `capture_snapshot_state` must then reject a request for the now-stale
    // frame 0 rather than returning frame 3's (wrong) state.
    let buffer_len = 3; // max_prediction (2) + 1
    let mut layer = SyncLayer::<TestConfig>::new(2, buffer_len - 1);

    // Save a distinct state at frame 0.
    let frame0_state = VecState {
        counter: 0,
        items: vec![0],
        label: "frame-0".to_owned(),
    };
    save_at_current_frame(&mut layer, frame0_state, Some(0));
    // Frame 0 is initially recoverable.
    assert!(capture_snapshot(&layer, Frame::new(0), 2)
        .unwrap()
        .is_some());

    // Advance and save through frame `buffer_len`, whose slot collides with
    // frame 0's and overwrites it.
    let wrap_frame = Frame::new(buffer_len as i32);
    let mut saved_wrap = false;
    for _ in 0..buffer_len {
        layer.advance_frame();
        let frame = layer.current_frame();
        save_at_current_frame(
            &mut layer,
            VecState {
                counter: frame.as_i32() as u32,
                items: vec![frame.as_i32() as u32],
                label: "later".to_owned(),
            },
            Some(frame.as_i32() as u128),
        );
        saved_wrap |= frame == wrap_frame;
    }
    assert!(saved_wrap, "must have saved at the wraparound frame");
    // Sanity: the colliding slot now holds the wraparound frame's state.
    assert!(capture_snapshot(&layer, wrap_frame, 2).unwrap().is_some());

    // Frame 0's slot is stale, so the guard rejects it with Ok(None).
    let result = capture_snapshot(&layer, Frame::new(0), 2);
    assert!(matches!(result, Ok(None)), "got {result:?}");
}

#[test]
fn apply_snapshot_seeks_injects_and_returns_load() {
    let frame = Frame::new(4);
    let state = VecState::sample();
    let checksum = Some(0xABCD_u128);

    // Host captures at frame F.
    let host = layer_with_saved_state(2, frame, state.clone(), checksum);
    let snapshot = capture_snapshot(&host, frame, 2).unwrap().unwrap();

    // Fresh joiner applies it.
    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    let request = apply_snapshot(&mut joiner, &snapshot, 2).unwrap();

    match request {
        FortressRequest::LoadGameState { cell, frame: f } => {
            assert_eq!(f, frame);
            assert_eq!(cell.load(), Some(state.clone()));
            assert_eq!(cell.checksum(), checksum);
        },
        other => panic!("expected LoadGameState, got {other}"),
    }

    // Joiner is positioned at the activation frame.
    assert_eq!(joiner.current_frame(), frame);
    assert_eq!(joiner.last_saved_frame(), frame);
    // The seek + inject must leave the sync layer internally consistent.
    assert!(joiner.check_invariants().is_ok());

    // Re-capturing on the joiner now round-trips the same state (proves the
    // inject wrote the cell at the right slot and the seek/cell wiring
    // cohere).
    let recaptured = capture_snapshot(&joiner, frame, 2).unwrap().unwrap();
    let recaptured_state = deserialize_state::<TestConfig>(&recaptured.state_bytes).unwrap();
    assert_eq!(recaptured_state, state);
    assert_eq!(recaptured.checksum, checksum);
}

#[test]
fn apply_snapshot_num_players_mismatch_errs() {
    let frame = Frame::new(2);
    let state = VecState::sample();
    let host = layer_with_saved_state(2, frame, state, None);
    // Snapshot says num_players=2.
    let snapshot = capture_snapshot(&host, frame, 2).unwrap().unwrap();

    let mut joiner = SyncLayer::<TestConfig>::new(3, 8);
    // Joiner expects 3.
    let result = apply_snapshot(&mut joiner, &snapshot, 3);

    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::PlayerCountMismatch {
                expected: 3,
                actual: 2,
            }
        })
    ));
    // No state mutation: joiner is untouched.
    assert_eq!(joiner.current_frame(), Frame::new(0));
    assert_eq!(joiner.last_saved_frame(), Frame::NULL);
}

#[test]
fn apply_snapshot_negative_frame_errs() {
    let snapshot = StateSnapshot {
        frame: Frame::new(-5),
        num_players: 2,
        state_bytes: serialize_state::<TestConfig>(&VecState::sample()).unwrap(),
        bridge_inputs: Vec::new(),
        bridge_statuses: Vec::new(),
        checksum: None,
        certified_dropped: Vec::new(),
        checksum_basis: crate::network::messages::ChecksumBasis::none(),
    };

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    let result = apply_snapshot(&mut joiner, &snapshot, 2);

    assert!(matches!(
        result,
        Err(FortressError::InvalidFrameStructured {
            frame,
            reason: InvalidFrameReason::MustBeNonNegative,
        }) if frame == Frame::new(-5)
    ));
    // No mutation.
    assert_eq!(joiner.current_frame(), Frame::new(0));
    assert_eq!(joiner.last_saved_frame(), Frame::NULL);
}

#[test]
fn apply_snapshot_corrupt_state_bytes_leaves_joiner_unmutated() {
    // Valid `num_players` and `frame` so the snapshot passes both up-front
    // validations and reaches the deserialize step, but `state_bytes` cannot
    // decode to `VecState` (three bytes is far too short for even the u32
    // counter + u64 Vec len). This pins the "deserialize BEFORE mutate"
    // ordering: the decode must fail and the fresh joiner must be untouched.
    let snapshot = StateSnapshot {
        frame: Frame::new(4),
        num_players: 2,
        state_bytes: vec![0xFF, 0xFF, 0xFF],
        bridge_inputs: Vec::new(),
        bridge_statuses: Vec::new(),
        checksum: None,
        certified_dropped: Vec::new(),
        checksum_basis: crate::network::messages::ChecksumBasis::none(),
    };

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    let result = apply_snapshot(&mut joiner, &snapshot, 2);

    // The corrupt bytes surface as a serialization/decode error. (`result` is
    // not formatted: `FortressRequest<TestConfig>` is not `Debug`.)
    assert!(
        matches!(
            result,
            Err(FortressError::SerializationErrorStructured { .. })
        ),
        "corrupt state_bytes must be a serialization error"
    );
    // Critically, the joiner is still at its fresh-layer values: `seek_to_frame`
    // would have set `current_frame` to the snapshot frame (4) had deserialize
    // run after the seek, so these assertions fail if the ordering regresses.
    assert_eq!(joiner.current_frame(), Frame::new(0));
    assert_eq!(joiner.last_saved_frame(), Frame::NULL);
}

#[test]
fn apply_snapshot_rejects_a_basis_slot_outside_the_player_count_without_mutation() {
    let snapshot = StateSnapshot {
        frame: Frame::new(4),
        num_players: 2,
        state_bytes: serialize_state::<TestConfig>(&VecState::sample()).unwrap(),
        bridge_inputs: Vec::new(),
        bridge_statuses: Vec::new(),
        checksum: None,
        certified_dropped: Vec::new(),
        checksum_basis: crate::network::messages::ChecksumBasis {
            base: 0,
            floor: Frame::NULL,
            events: vec![(Frame::new(6), 2)],
        },
    };

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    let result = apply_snapshot(&mut joiner, &snapshot, 2);

    assert!(
        matches!(
            result,
            Err(FortressError::SerializationErrorStructured { .. })
        ),
        "a basis naming slot 2 for a 2-player session must reject"
    );
    // Rejection happens before the seek/inject.
    assert_eq!(joiner.current_frame(), Frame::new(0));
    assert_eq!(joiner.last_saved_frame(), Frame::NULL);
}

#[test]
fn apply_snapshot_rejects_a_negative_basis_floor_without_mutation() {
    let snapshot = StateSnapshot {
        frame: Frame::new(4),
        num_players: 2,
        state_bytes: serialize_state::<TestConfig>(&VecState::sample()).unwrap(),
        bridge_inputs: Vec::new(),
        bridge_statuses: Vec::new(),
        checksum: None,
        certified_dropped: Vec::new(),
        checksum_basis: crate::network::messages::ChecksumBasis {
            base: 0,
            floor: Frame::NULL,
            events: vec![(Frame::new(-2), 1)],
        },
    };

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    let result = apply_snapshot(&mut joiner, &snapshot, 2);

    assert!(
        matches!(
            result,
            Err(FortressError::SerializationErrorStructured { .. })
        ),
        "a negative freeze floor must reject even with no fold floor (#561)"
    );
    assert_eq!(joiner.current_frame(), Frame::new(0));
    assert_eq!(joiner.last_saved_frame(), Frame::NULL);
}

#[test]
fn apply_snapshot_older_than_joiner_saved_frame_leaves_joiner_unmutated() {
    let snapshot_frame = Frame::new(3);
    let host = layer_with_saved_state(2, snapshot_frame, VecState::sample(), Some(0xAA));
    let snapshot = capture_snapshot(&host, snapshot_frame, 2)
        .unwrap()
        .expect("host saved the snapshot frame");

    let mut joiner = layer_with_saved_state(2, Frame::new(5), VecState::sample(), Some(0xBB));
    let current_before = joiner.current_frame();
    let saved_before = joiner.last_saved_frame();
    let confirmed_before = joiner.last_confirmed_frame();

    let result = apply_snapshot(&mut joiner, &snapshot, 2);

    match result {
        Err(FortressError::InvalidFrameStructured { frame, reason }) => {
            assert_eq!(frame, snapshot_frame);
            assert!(matches!(
                reason,
                InvalidFrameReason::Custom("seek target is older than last_saved_frame")
            ));
        },
        _ => panic!("Expected InvalidFrameStructured error"),
    }
    assert_eq!(joiner.current_frame(), current_before);
    assert_eq!(joiner.last_saved_frame(), saved_before);
    assert_eq!(joiner.last_confirmed_frame(), confirmed_before);
    assert!(joiner.check_invariants().is_ok());
}

#[test]
fn apply_snapshot_on_non_fresh_same_frame_leaves_joiner_unmutated() {
    let snapshot_frame = Frame::new(5);
    let host = layer_with_saved_state(2, snapshot_frame, VecState::sample(), Some(0xAA));
    let snapshot = capture_snapshot(&host, snapshot_frame, 2)
        .unwrap()
        .expect("host saved the snapshot frame");

    let mut joiner = layer_with_saved_state(2, snapshot_frame, VecState::sample(), Some(0xBB));
    let current_before = joiner.current_frame();
    let saved_before = joiner.last_saved_frame();
    let confirmed_before = joiner.last_confirmed_frame();

    let result = apply_snapshot(&mut joiner, &snapshot, 2);

    match result {
        Err(FortressError::InvalidRequestStructured { kind }) => {
            assert!(matches!(
                kind,
                InvalidRequestKind::Custom("seek_to_frame requires a fresh SyncLayer")
            ));
        },
        _ => panic!("Expected InvalidRequestStructured error"),
    }
    assert_eq!(joiner.current_frame(), current_before);
    assert_eq!(joiner.last_saved_frame(), saved_before);
    assert_eq!(joiner.last_confirmed_frame(), confirmed_before);
    assert!(joiner.check_invariants().is_ok());
}

fn sample_bridge_wire(values: &[u8]) -> Vec<u8> {
    let inputs: Vec<PlayerInput<TestInput>> = values
        .iter()
        .map(|&inp| PlayerInput::new(Frame::new(0), TestInput { inp }))
        .collect();
    encode_bridge_inputs::<TestConfig>(&inputs).unwrap()
}

#[test]
fn bridge_inputs_roundtrip_in_handle_order() {
    let wire = sample_bridge_wire(&[7, 9, 42]);
    // TestInput is one byte wide under the fixed-int codec.
    assert_eq!(wire.len(), 3);

    let decoded = decode_bridge_inputs::<TestConfig>(&wire, 3).unwrap();

    assert_eq!(
        decoded,
        vec![
            TestInput { inp: 7 },
            TestInput { inp: 9 },
            TestInput { inp: 42 }
        ]
    );
}

#[test]
fn decode_bridge_inputs_rejects_trailing_bytes() {
    let mut wire = sample_bridge_wire(&[7, 9]);
    wire.push(0xFF); // one trailing byte after the two decoded inputs

    let result = decode_bridge_inputs::<TestConfig>(&wire, 2);

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured { .. })
    ));
}

#[test]
fn decode_bridge_inputs_rejects_truncated_blob() {
    let wire = sample_bridge_wire(&[7]); // one input present, two expected

    let result = decode_bridge_inputs::<TestConfig>(&wire, 2);

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured { .. })
    ));
}

#[test]
fn decode_bridge_inputs_rejects_empty_blob() {
    // The fail-closed core of the serve-shape discrimination: an N-peer
    // joiner must never invent bridge inputs from a bridge-less snapshot.
    let result = decode_bridge_inputs::<TestConfig>(&[], 2);

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured { .. })
    ));
}

/// Two-player N-peer capture statuses: slot 0 live through `frame`,
/// slot 1 (the joining slot) frozen strictly below it.
fn sample_statuses(frame: Frame) -> Vec<ConnectionStatus> {
    vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: frame,
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(frame.as_i32() - 2),
            epoch: 0,
        },
    ]
}

#[test]
fn snapshot_wire_len_counts_checksum_basis_events() {
    let empty = snapshot_wire_len(
        Frame::new(5),
        2,
        None,
        0,
        0,
        &[],
        &[],
        &ChecksumBasis::none(),
    )
    .unwrap();
    let basis = ChecksumBasis {
        base: 7,
        floor: Frame::NULL,
        events: vec![(Frame::new(1), 1), (Frame::new(2), 3)],
    };
    let with_events = snapshot_wire_len(Frame::new(5), 2, None, 0, 0, &[], &[], &basis).unwrap();
    assert_eq!(
        with_events,
        empty + basis.events.len() * 8,
        "each basis event adds one Frame and one u32 to the wire budget"
    );
}

#[test]
fn capture_npeer_snapshot_includes_bridge_inputs_in_wire_budget() {
    let frame = Frame::new(3);
    let state = VecState::sample();
    let layer = layer_with_saved_state(2, frame, state, Some(0x55));
    let state_len = serialized_state_len::<TestConfig>(&VecState::sample()).unwrap();
    // The exact complete wire length of the bridge-less, status-less
    // message: the 2-peer capture fits this budget exactly ...
    let exact_budget = snapshot_wire_len(
        frame,
        2,
        Some(0x55),
        state_len,
        0,
        &[],
        &[],
        &ChecksumBasis::none(),
    )
    .unwrap();
    assert!(
        capture_snapshot_with_max_wire_bytes(&layer, frame, 2, exact_budget)
            .unwrap()
            .is_some()
    );

    // ... so an N-peer capture carrying two bridge bytes plus two
    // per-slot statuses must overflow it (the budget check must count
    // both fields).
    let result = capture_npeer_snapshot_with_max_wire_bytes(
        &layer,
        frame,
        2,
        exact_budget,
        sample_bridge_wire(&[7, 9]),
        sample_statuses(frame),
    );

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured {
            kind: SerializationErrorKind::Custom("hot-join snapshot exceeds configured byte limit"),
        })
    ));
}

#[test]
fn capture_npeer_snapshot_rejects_empty_bridge_inputs() {
    let frame = Frame::new(3);
    let layer = layer_with_saved_state(2, frame, VecState::sample(), None);

    let result = capture_npeer_snapshot_with_max_wire_bytes(
        &layer,
        frame,
        2,
        4096,
        Vec::new(),
        sample_statuses(frame),
    );

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured { .. })
    ));
}

#[test]
fn capture_npeer_snapshot_rejects_status_count_mismatch() {
    let frame = Frame::new(3);
    let layer = layer_with_saved_state(2, frame, VecState::sample(), None);

    // One status for a two-player capture: fail closed at the producer.
    let mut statuses = sample_statuses(frame);
    statuses.truncate(1);
    let result = capture_npeer_snapshot_with_max_wire_bytes(
        &layer,
        frame,
        2,
        4096,
        sample_bridge_wire(&[7, 9]),
        statuses,
    );

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured { .. })
    ));
}

#[test]
fn capture_npeer_snapshot_rejects_slot_frozen_above_snapshot_frame() {
    let frame = Frame::new(3);
    let layer = layer_with_saved_state(2, frame, VecState::sample(), None);

    // A slot frozen ABOVE the snapshot frame has real ring history in
    // (S, f0] that the snapshot + one-frame bridge cannot carry: the
    // capture must refuse (the serve retries at a later S).
    let mut statuses = sample_statuses(frame);
    if let Some(status) = statuses.get_mut(1) {
        status.last_frame = Frame::new(frame.as_i32() + 1);
    }
    let result = capture_npeer_snapshot_with_max_wire_bytes(
        &layer,
        frame,
        2,
        4096,
        sample_bridge_wire(&[7, 9]),
        statuses,
    );

    assert!(matches!(
        result,
        Err(FortressError::SerializationErrorStructured { .. })
    ));
}

#[test]
fn apply_npeer_snapshot_bridges_one_frame_and_positions_real_from_f() {
    let snapshot_frame = Frame::new(4);
    let activation_frame = Frame::new(5);
    let state = VecState::sample();
    let checksum = Some(0xABCD_u128);
    let host = layer_with_saved_state(2, snapshot_frame, state.clone(), checksum);
    let bridge_wire = sample_bridge_wire(&[7, 9]);
    let snapshot = capture_npeer_snapshot_with_max_wire_bytes(
        &host,
        snapshot_frame,
        2,
        4096,
        bridge_wire,
        sample_statuses(snapshot_frame),
    )
    .unwrap()
    .expect("a saved state exists at S");
    assert_eq!(
        snapshot.frame, snapshot_frame,
        "the N-peer snapshot is at S"
    );
    let bridge_inputs = decode_bridge_inputs::<TestConfig>(&snapshot.bridge_inputs, 2).unwrap();

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    let (load, bridge) = apply_npeer_snapshot(
        &mut joiner,
        &snapshot,
        &bridge_inputs,
        2,
        PlayerHandle::new(1), // the joining slot
    )
    .unwrap();

    // Request 1: LoadGameState at exactly S.
    match load {
        FortressRequest::LoadGameState { cell, frame } => {
            assert_eq!(frame, snapshot_frame);
            assert_eq!(cell.load(), Some(state));
            assert_eq!(cell.checksum(), checksum);
        },
        other => panic!("expected LoadGameState, got {other}"),
    }
    // Request 2: the bridge AdvanceFrame carrying the inputs in handle
    // order — the joining slot presented Disconnected (it was frozen at S
    // on every peer), the others Confirmed.
    match bridge {
        FortressRequest::AdvanceFrame { inputs } => {
            assert_eq!(
                inputs.as_slice(),
                &[
                    (TestInput { inp: 7 }, crate::InputStatus::Confirmed),
                    (TestInput { inp: 9 }, crate::InputStatus::Disconnected),
                ]
            );
        },
        other => panic!("expected AdvanceFrame, got {other}"),
    }

    // The layer simulated the bridge: current = F = S + 1 (the precise
    // point a verbatim 2-peer apply_snapshot reuse gets wrong — it stops
    // at S), with the snapshot still the last save.
    assert_eq!(joiner.current_frame(), activation_frame);
    assert_eq!(joiner.last_saved_frame(), snapshot_frame);
    assert!(joiner.check_invariants().is_ok());

    // The carried inputs are stored confirmed at S ...
    assert_eq!(
        joiner
            .confirmed_input(PlayerHandle::new(0), snapshot_frame)
            .unwrap()
            .input,
        TestInput { inp: 7 }
    );
    // ... and every queue accepts its first REAL input at exactly F —
    // including the JOINING slot's own queue (carried frozen below S,
    // but seeded anyway: it goes live at F).
    joiner.add_remote_input(
        PlayerHandle::new(0),
        PlayerInput::new(activation_frame, TestInput { inp: 11 }),
    );
    assert_eq!(
        joiner
            .confirmed_input(PlayerHandle::new(0), activation_frame)
            .unwrap()
            .input,
        TestInput { inp: 11 }
    );
    joiner.add_remote_input(
        PlayerHandle::new(1),
        PlayerInput::new(activation_frame, TestInput { inp: 13 }),
    );
    assert_eq!(
        joiner
            .confirmed_input(PlayerHandle::new(1), activation_frame)
            .unwrap()
            .input,
        TestInput { inp: 13 },
        "the joining slot's own queue accepts its first real input at F"
    );
}

#[test]
fn apply_npeer_snapshot_bridge_count_mismatch_leaves_joiner_unmutated() {
    let snapshot_frame = Frame::new(4);
    let host = layer_with_saved_state(2, snapshot_frame, VecState::sample(), None);
    let snapshot = capture_npeer_snapshot_with_max_wire_bytes(
        &host,
        snapshot_frame,
        2,
        4096,
        sample_bridge_wire(&[7, 9]),
        sample_statuses(snapshot_frame),
    )
    .unwrap()
    .unwrap();

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    // Only one carried input for a two-player snapshot: fail closed.
    let result = apply_npeer_snapshot(
        &mut joiner,
        &snapshot,
        &[TestInput { inp: 7 }],
        2,
        PlayerHandle::new(1),
    );

    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::PlayerCountMismatch {
                expected: 2,
                actual: 1,
            }
        })
    ));
    assert_eq!(joiner.current_frame(), Frame::new(0));
    assert_eq!(joiner.last_saved_frame(), Frame::NULL);
}

/// #935: the seed positions each queue so the joiner's first real input lands
/// at the activation frame. A rejected seed must fail the apply (the caller
/// fails closed) instead of going live with an unpositioned queue whose later
/// inputs are dropped silently.
#[test]
fn apply_npeer_snapshot_fails_when_a_seed_input_is_rejected() {
    let snapshot_frame = Frame::new(4);
    let host = layer_with_saved_state(2, snapshot_frame, VecState::sample(), None);
    let snapshot = capture_npeer_snapshot_with_max_wire_bytes(
        &host,
        snapshot_frame,
        2,
        4096,
        sample_bridge_wire(&[7, 9]),
        sample_statuses(snapshot_frame),
    )
    .unwrap()
    .unwrap();
    let bridge_inputs = decode_bridge_inputs::<TestConfig>(&snapshot.bridge_inputs, 2).unwrap();

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    // Drop the joining slot's queue, so its seed at S is rejected.
    joiner.truncate_input_queues_for_test(1);
    let result = apply_npeer_snapshot(
        &mut joiner,
        &snapshot,
        &bridge_inputs,
        2,
        PlayerHandle::new(1),
    );

    assert!(
        matches!(
            result,
            Err(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::Custom(_)
            })
        ),
        "a rejected seed must fail the apply: {:?}",
        result.as_ref().err()
    );
}

/// #935: an input delay raised on the joining slot before the apply stores the
/// seed above `S`, so the joiner's first real input could not land at `F`.
/// The apply must fail instead of returning a mispositioned queue.
#[test]
fn apply_npeer_snapshot_fails_when_a_seed_lands_above_the_snapshot_frame() {
    let snapshot_frame = Frame::new(4);
    let host = layer_with_saved_state(2, snapshot_frame, VecState::sample(), None);
    let snapshot = capture_npeer_snapshot_with_max_wire_bytes(
        &host,
        snapshot_frame,
        2,
        4096,
        sample_bridge_wire(&[7, 9]),
        sample_statuses(snapshot_frame),
    )
    .unwrap()
    .unwrap();
    let bridge_inputs = decode_bridge_inputs::<TestConfig>(&snapshot.bridge_inputs, 2).unwrap();

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    joiner
        .set_frame_delay(PlayerHandle::new(1), 1)
        .expect("raise the joining slot's delay before the apply");
    let result = apply_npeer_snapshot(
        &mut joiner,
        &snapshot,
        &bridge_inputs,
        2,
        PlayerHandle::new(1),
    );

    assert!(
        matches!(
            result,
            Err(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::Custom(_)
            })
        ),
        "a seed stored above S must fail the apply: {:?}",
        result.as_ref().err()
    );
}

/// S34 fix round 1, MAJOR-1 (unit half): a SECOND dead slot (carried
/// `{disconnected, f0' < S}`) must be presented `Disconnected` on the
/// bridge AND left frozen at its carried value — every survivor's
/// simulation of `F` serves it through the frozen branch
/// (`last_confirmed_input`, `Disconnected`), so a joiner that bridges it
/// `Confirmed` and leaves the queue unfrozen serves the DEFAULT input
/// with the right status afterwards: a silent value desync.
#[test]
fn apply_npeer_snapshot_freezes_carried_disconnected_slot_with_carried_value() {
    let snapshot_frame = Frame::new(4);
    let activation_frame = Frame::new(5);
    let host = layer_with_saved_state(3, snapshot_frame, VecState::sample(), None);
    let statuses = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: snapshot_frame,
            epoch: 0,
        },
        // The second dead slot, frozen strictly below S.
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        },
        // The joining slot itself.
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(3),
            epoch: 0,
        },
    ];
    let snapshot = capture_npeer_snapshot_with_max_wire_bytes(
        &host,
        snapshot_frame,
        3,
        4096,
        sample_bridge_wire(&[7, 9, 11]),
        statuses,
    )
    .unwrap()
    .unwrap();
    let bridge_inputs = decode_bridge_inputs::<TestConfig>(&snapshot.bridge_inputs, 3).unwrap();

    let mut joiner = SyncLayer::<TestConfig>::new(3, 8);
    let (_load, bridge) = apply_npeer_snapshot(
        &mut joiner,
        &snapshot,
        &bridge_inputs,
        3,
        PlayerHandle::new(2), // the joining slot
    )
    .unwrap();

    // Bridge statuses from the carried predicate: the live slot
    // Confirmed, BOTH dead slots Disconnected.
    match bridge {
        FortressRequest::AdvanceFrame { inputs } => {
            assert_eq!(
                inputs.as_slice(),
                &[
                    (TestInput { inp: 7 }, crate::InputStatus::Confirmed),
                    (TestInput { inp: 9 }, crate::InputStatus::Disconnected),
                    (TestInput { inp: 11 }, crate::InputStatus::Disconnected),
                ]
            );
        },
        other => panic!("expected AdvanceFrame, got {other}"),
    }

    // From F onward the dead slot must serve its CARRIED value through
    // the frozen branch, exactly as every survivor serves it. The
    // statuses below are what the joiner session stamps at apply: live
    // slots connected through S, the dead slot's carried status
    // verbatim, the (now live) own slot connected through S.
    let stamped = [
        ConnectionStatus {
            disconnected: false,
            last_frame: snapshot_frame,
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: true,
            last_frame: Frame::new(2),
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: false,
            last_frame: snapshot_frame,
            epoch: 0,
        },
    ];
    let at_f = joiner
        .synchronized_inputs(&stamped)
        .expect("synchronized inputs at F");
    assert_eq!(joiner.current_frame(), activation_frame);
    assert_eq!(
        at_f.get(1).copied(),
        Some((TestInput { inp: 9 }, crate::InputStatus::Disconnected)),
        "the second dead slot serves its carried frozen value (not the \
             default input) with Disconnected at F — the queue must be \
             frozen with the carried value at apply"
    );
}

/// S34 fix round 1, CRITICAL-2 (unit half): a slot whose carried freeze
/// frame EQUALS the snapshot frame (`f0 == S`) is presented `Confirmed`
/// on the bridge — `synchronized_inputs`' frozen branch requires
/// `last_frame < S`, so every survivor's history of `S` serves the
/// slot's real frame-`S` input with a non-`Disconnected` status.
#[test]
fn apply_npeer_snapshot_presents_slot_frozen_at_snapshot_frame_confirmed() {
    let snapshot_frame = Frame::new(4);
    let host = layer_with_saved_state(2, snapshot_frame, VecState::sample(), None);
    let statuses = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: snapshot_frame,
            epoch: 0,
        },
        // The joining slot, frozen exactly AT the snapshot frame.
        ConnectionStatus {
            disconnected: true,
            last_frame: snapshot_frame,
            epoch: 0,
        },
    ];
    let snapshot = capture_npeer_snapshot_with_max_wire_bytes(
        &host,
        snapshot_frame,
        2,
        4096,
        sample_bridge_wire(&[7, 9]),
        statuses,
    )
    .unwrap()
    .unwrap();
    let bridge_inputs = decode_bridge_inputs::<TestConfig>(&snapshot.bridge_inputs, 2).unwrap();

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    let (_load, bridge) = apply_npeer_snapshot(
        &mut joiner,
        &snapshot,
        &bridge_inputs,
        2,
        PlayerHandle::new(1),
    )
    .unwrap();

    match bridge {
        FortressRequest::AdvanceFrame { inputs } => {
            assert_eq!(
                inputs.as_slice(),
                &[
                    (TestInput { inp: 7 }, crate::InputStatus::Confirmed),
                    (TestInput { inp: 9 }, crate::InputStatus::Confirmed),
                ],
                "f0 == S presents the slot's real frame-S input Confirmed \
                     (the frozen branch requires last_frame < S)"
            );
        },
        other => panic!("expected AdvanceFrame, got {other}"),
    }
}

/// S34 fix round 1: status-count and frozen-bound validation precede any
/// joiner-layer mutation.
#[test]
fn apply_npeer_snapshot_status_count_mismatch_leaves_joiner_unmutated() {
    let snapshot_frame = Frame::new(4);
    let host = layer_with_saved_state(2, snapshot_frame, VecState::sample(), None);
    let mut snapshot = capture_npeer_snapshot_with_max_wire_bytes(
        &host,
        snapshot_frame,
        2,
        4096,
        sample_bridge_wire(&[7, 9]),
        sample_statuses(snapshot_frame),
    )
    .unwrap()
    .unwrap();
    snapshot.bridge_statuses.truncate(1);
    let bridge_inputs = decode_bridge_inputs::<TestConfig>(&snapshot.bridge_inputs, 2).unwrap();

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    let result = apply_npeer_snapshot(
        &mut joiner,
        &snapshot,
        &bridge_inputs,
        2,
        PlayerHandle::new(1),
    );

    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::PlayerCountMismatch {
                expected: 2,
                actual: 1,
            }
        })
    ));
    assert_eq!(joiner.current_frame(), Frame::new(0));
    assert_eq!(joiner.last_saved_frame(), Frame::NULL);
}

#[test]
fn end_to_end_vec_contents_survive_the_bridge() {
    // Full bridge: host state with Vec contents -> capture_snapshot ->
    // serialize bytes (snapshot.state_bytes) -> deserialize/apply_snapshot
    // on joiner -> joiner cell holds the SAME Vec contents.
    let frame = Frame::new(6);
    let state = VecState {
        counter: 7,
        items: vec![10, 20, 30, 40, 50, 60, 70, 80, 90, 100],
        label: "end-to-end".to_owned(),
    };
    let checksum = Some(0x0F0F_0F0F_u128);

    let host = layer_with_saved_state(2, frame, state.clone(), checksum);
    let snapshot = capture_snapshot(&host, frame, 2).unwrap().unwrap();

    // The wire `state_bytes` decode back to the same Vec independently.
    let on_wire = deserialize_state::<TestConfig>(&snapshot.state_bytes).unwrap();
    assert_eq!(on_wire.items, state.items);

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    let request = apply_snapshot(&mut joiner, &snapshot, 2).unwrap();

    let loaded = match request {
        FortressRequest::LoadGameState { cell, frame: f } => {
            assert_eq!(f, frame);
            cell.load().expect("injected cell holds the state")
        },
        other => panic!("expected LoadGameState, got {other}"),
    };
    assert_eq!(loaded, state);
    assert_eq!(loaded.items, state.items);
}

/// S34 fix round 2, MAJOR-A (the round-2 reviewer's probe, promoted): a
/// joiner that ever re-simulates the bridge frame — concretely, a
/// `SaveMode::Sparse` joiner whose first rollback lands before its first
/// post-apply sparse save has `frame_to_load = last_saved = S`
/// (`adjust_gamestate`'s sparse arm) — replays `S -> F` through
/// `synchronized_inputs(S)` with the connection statuses the session
/// STAMPED at apply (`apply_buffered_npeer_snapshot`: own slot
/// `{connected, S}`), not the CARRIED statuses the original bridge used.
/// Without a reactivation floor on the joiner's own slot (every
/// survivor/coordinator reopen site arms one), an own slot carried
/// `{disconnected, f0 < S}` (the COMMON shape) originally presented
/// `Disconnected` but replays `Confirmed` — a silent cross-peer desync
/// for any disconnect-folding app. The fix arms the floor at apply; this
/// test pins replay == original presentation.
#[test]
fn apply_npeer_snapshot_bridge_frame_replay_presents_original_statuses() {
    let snapshot_frame = Frame::new(4);
    let activation_frame = Frame::new(5);
    let host = layer_with_saved_state(2, snapshot_frame, VecState::sample(), Some(0xAB));
    let snapshot = capture_npeer_snapshot_with_max_wire_bytes(
        &host,
        snapshot_frame,
        2,
        4096,
        sample_bridge_wire(&[7, 9]),
        sample_statuses(snapshot_frame), // joining slot frozen at S - 2 < S
    )
    .unwrap()
    .unwrap();
    let bridge_inputs = decode_bridge_inputs::<TestConfig>(&snapshot.bridge_inputs, 2).unwrap();

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    let (_load, bridge) = apply_npeer_snapshot(
        &mut joiner,
        &snapshot,
        &bridge_inputs,
        2,
        PlayerHandle::new(1), // the joining slot
    )
    .unwrap();
    let original = match bridge {
        FortressRequest::AdvanceFrame { inputs } => inputs,
        other => panic!("expected AdvanceFrame, got {other}"),
    };
    assert_eq!(joiner.current_frame(), activation_frame);

    // Exactly what `apply_buffered_npeer_snapshot` stamps for this
    // snapshot: live slot {connected, min(carried, S)} = {connected, S},
    // own (joining) slot {connected, S}.
    let stamped = [
        ConnectionStatus {
            disconnected: false,
            last_frame: snapshot_frame,
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: false,
            last_frame: snapshot_frame,
            epoch: 0,
        },
    ];

    // The Sparse rollback: load the only saved state (S), then re-request
    // the bridge frame the way `adjust_gamestate`'s re-simulation does.
    joiner
        .load_frame(snapshot_frame)
        .expect("S is saved and inside the prediction window");
    assert_eq!(joiner.current_frame(), snapshot_frame);
    let replayed = joiner
        .synchronized_inputs(&stamped)
        .expect("replay of the bridge frame");

    assert_eq!(
        replayed.as_slice(),
        original.as_slice(),
        "re-simulating the bridge frame S must reproduce the original \
             bridge presentation exactly (status included); a divergence \
             desyncs any app that folds the Disconnected bit after a \
             Sparse-mode rollback to S"
    );
}

/// S34 fix round 2, MAJOR-A boundary pin: an own slot carried frozen
/// exactly AT `S` (`f0 == S`, the idle-lobby drop) has an EMPTY floor
/// window `(f0, F)` — its real frame-`S` input was ring-seeded and both
/// the original bridge and any replay of `S` must present it
/// `Confirmed` from the ring. The fix must therefore NOT arm a floor for
/// this shape (an over-armed floor would fail the replay closed at
/// `S <= frozen_bound` even though the ring holds the real entry).
#[test]
fn apply_npeer_snapshot_replay_at_freeze_equals_snapshot_boundary_stays_confirmed() {
    let snapshot_frame = Frame::new(4);
    let host = layer_with_saved_state(2, snapshot_frame, VecState::sample(), Some(0xAC));
    let statuses = vec![
        ConnectionStatus {
            disconnected: false,
            last_frame: snapshot_frame,
            epoch: 0,
        },
        // The joining slot, frozen exactly AT the snapshot frame.
        ConnectionStatus {
            disconnected: true,
            last_frame: snapshot_frame,
            epoch: 0,
        },
    ];
    let snapshot = capture_npeer_snapshot_with_max_wire_bytes(
        &host,
        snapshot_frame,
        2,
        4096,
        sample_bridge_wire(&[7, 9]),
        statuses,
    )
    .unwrap()
    .unwrap();
    let bridge_inputs = decode_bridge_inputs::<TestConfig>(&snapshot.bridge_inputs, 2).unwrap();

    let mut joiner = SyncLayer::<TestConfig>::new(2, 8);
    let (_load, bridge) = apply_npeer_snapshot(
        &mut joiner,
        &snapshot,
        &bridge_inputs,
        2,
        PlayerHandle::new(1),
    )
    .unwrap();
    let original = match bridge {
        FortressRequest::AdvanceFrame { inputs } => inputs,
        other => panic!("expected AdvanceFrame, got {other}"),
    };
    // The boundary presents the real frame-S input Confirmed mesh-wide
    // (S34 fix round 1, CRITICAL-2).
    assert_eq!(
        original.as_slice(),
        &[
            (TestInput { inp: 7 }, InputStatus::Confirmed),
            (TestInput { inp: 9 }, InputStatus::Confirmed),
        ]
    );

    let stamped = [
        ConnectionStatus {
            disconnected: false,
            last_frame: snapshot_frame,
            epoch: 0,
        },
        ConnectionStatus {
            disconnected: false,
            last_frame: snapshot_frame,
            epoch: 0,
        },
    ];
    joiner
        .load_frame(snapshot_frame)
        .expect("S is saved and inside the prediction window");
    let replayed = joiner
            .synchronized_inputs(&stamped)
            .expect("replay of the bridge frame at the f0 == S boundary must serve the seeded ring entry, not fail closed");

    assert_eq!(
        replayed.as_slice(),
        original.as_slice(),
        "the f0 == S boundary must replay Confirmed from the seeded ring \
             (no floor window exists for an empty (f0, F))"
    );
}
