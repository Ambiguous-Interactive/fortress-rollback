use super::*;
use serde::{Deserialize, Serialize};

#[test]
fn replay_construction_basic() {
    let replay = Replay::<u8> {
        num_players: 2,
        frames: vec![vec![1, 2], vec![3, 4]],
        checksums: vec![None, Some(42)],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 2,
            total_frames: 2,
            skipped_frames: 0,
        },
    };
    assert_eq!(replay.num_players, 2);
    assert_eq!(replay.total_frames(), 2);
    assert_eq!(replay.frames[0], vec![1, 2]);
    assert_eq!(replay.checksums[1], Some(42));
}

#[test]
fn replay_serialization_roundtrip() {
    let replay = Replay::<u8> {
        num_players: 2,
        frames: vec![vec![10, 20], vec![30, 40], vec![50, 60]],
        checksums: vec![None, Some(123), None],
        metadata: ReplayMetadata {
            library_version: "0.7.0".to_string(),
            num_players: 2,
            total_frames: 3,
            skipped_frames: 0,
        },
    };

    let bytes = replay.to_bytes().unwrap();
    let restored = Replay::<u8>::from_bytes(&bytes).unwrap();

    assert_eq!(restored.num_players, replay.num_players);
    assert_eq!(restored.frames, replay.frames);
    assert_eq!(restored.checksums, replay.checksums);
    assert_eq!(
        restored.metadata.library_version,
        replay.metadata.library_version
    );
    assert_eq!(restored.metadata.total_frames, replay.metadata.total_frames);
}

#[test]
fn replay_serialization_uses_fixed_little_endian_wire_bytes() {
    let replay = Replay::<u8> {
        num_players: 2,
        frames: vec![vec![10, 20], vec![30, 40], vec![50, 60]],
        checksums: vec![None, Some(123), None],
        metadata: ReplayMetadata {
            library_version: "0.7.0".to_string(),
            num_players: 2,
            total_frames: 3,
            skipped_frames: 0,
        },
    };
    let expected = vec![
        0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // num_players
        0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // frames.len
        0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // frame 0 len
        0x0A, 0x14, // frame 0 inputs
        0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // frame 1 len
        0x1E, 0x28, // frame 1 inputs
        0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // frame 2 len
        0x32, 0x3C, // frame 2 inputs
        0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // checksums.len
        0x00, // checksums[0] = None
        0x01, // checksums[1] = Some
        0x7B, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // checksum low bytes
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // checksum high bytes
        0x00, // checksums[2] = None
        0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // version.len
        0x30, 0x2E, 0x37, 0x2E, 0x30, // "0.7.0"
        0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // metadata.players
        0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // metadata.frames
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // skipped_frames
    ];

    let bytes = replay.to_bytes().unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(Replay::<u8>::from_bytes(&bytes).unwrap(), replay);
}

#[test]
fn replay_serialization_empty() {
    let replay = Replay::<u8> {
        num_players: 1,
        frames: vec![],
        checksums: vec![],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 1,
            total_frames: 0,
            skipped_frames: 0,
        },
    };

    let bytes = replay.to_bytes().unwrap();
    let restored = Replay::<u8>::from_bytes(&bytes).unwrap();
    assert_eq!(restored.total_frames(), 0);
    assert!(
        restored.frames.is_empty(),
        "restored.frames is expected to be empty"
    );
}

#[test]
fn replay_from_invalid_bytes_fails() {
    let result = Replay::<u8>::from_bytes(&[0xFF, 0xFF, 0xFF]);
    assert!(result.is_err());
}

#[test]
fn replay_from_bytes_rejects_allocating_input_length_bomb() {
    #[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
    struct AllocatingDeserializeInput;

    impl<'de> Deserialize<'de> for AllocatingDeserializeInput {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: serde::Deserializer<'de>,
        {
            let _payload = Vec::<u8>::deserialize(deserializer)?;
            Ok(Self)
        }
    }

    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&1_u64.to_le_bytes()); // frames.len
    bytes.extend_from_slice(&1_u64.to_le_bytes()); // frame0.inputs.len
    bytes.extend_from_slice(&u64::MAX.to_le_bytes()); // malicious input Vec len

    let error = Replay::<AllocatingDeserializeInput>::from_bytes(&bytes)
        .expect_err("nested input length bomb must be rejected before allocating");

    match error {
        codec::CodecError::DecodeError { message, operation } => {
            assert_eq!(operation, codec::CodecOperation::Decode);
            assert!(
                message.contains("frame 0, player 0"),
                "message was: {message}"
            );
        },
        other => panic!("expected replay decode error, got {other:?}"),
    }
}

#[test]
fn replay_from_bytes_rejects_configured_byte_limit() {
    let replay = Replay::<u8> {
        num_players: 1,
        frames: vec![vec![7]],
        checksums: vec![None],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 1,
            total_frames: 1,
            skipped_frames: 0,
        },
    };
    let bytes = replay.to_bytes().unwrap();

    let result = Replay::<u8>::from_bytes_with_config(
        &bytes,
        ReplayDecodeConfig::new().max_bytes(bytes.len() - 1),
    );

    assert!(result.is_err());
    let restored = Replay::<u8>::from_bytes_with_config(
        &bytes,
        ReplayDecodeConfig::new().max_bytes(bytes.len()),
    )
    .unwrap();
    assert_eq!(restored, replay);
}

#[test]
fn replay_from_bytes_rejects_pathological_frame_count_without_allocating() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&u64::MAX.to_le_bytes()); // frames.len

    let result = Replay::<u8>::from_bytes(&bytes);

    assert!(result.is_err());
}

#[test]
fn replay_from_bytes_rejects_huge_frame_count_via_byte_bound() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&1_000_000_000_u64.to_le_bytes()); // frames.len

    let err = match Replay::<u8>::from_bytes(&bytes) {
        Ok(_) => panic!("huge frame count must be rejected before allocating"),
        Err(err) => err.to_string(),
    };

    // The byte bound fired before any large reservation was attempted.
    assert!(err.contains("frames"), "message was: {err}");
    // On 64-bit targets the element-count x minimum-length product does
    // not overflow and reports "exceeds the 0 remaining byte(s)"; on
    // 32-bit targets that product overflows and reports "overflows the
    // byte bound". Both reject the frame count before allocating.
    assert!(
        err.contains("exceeds") || err.contains("overflows"),
        "message was: {err}"
    );
}

#[test]
fn replay_from_bytes_rejects_huge_frame_inputs_len_via_byte_bound() {
    let mut bytes = Vec::new();
    // The player domain caps a frame at u16::MAX inputs; keep the count
    // valid but far larger than the bytes present so the byte bound, not
    // the domain check, is what rejects it.
    bytes.extend_from_slice(&u64::from(u16::MAX).to_le_bytes()); // num_players
    bytes.extend_from_slice(&1_u64.to_le_bytes()); // frames.len
    bytes.extend_from_slice(&u64::from(u16::MAX).to_le_bytes()); // frame0.inputs.len

    let err = match Replay::<u8>::from_bytes(&bytes) {
        Ok(_) => panic!("huge per-frame input count must be rejected before allocating"),
        Err(err) => err.to_string(),
    };

    assert!(err.contains("frame.inputs"), "message was: {err}");
    assert!(err.contains("exceeds"), "message was: {err}");
}

#[test]
fn replay_from_bytes_rejects_truncated_checksums_via_byte_bound() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&2_u64.to_le_bytes()); // frames.len
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // frame0.inputs.len
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // frame1.inputs.len
    bytes.extend_from_slice(&2_u64.to_le_bytes()); // checksums.len (no payload follows)

    let err = match Replay::<u8>::from_bytes(&bytes) {
        Ok(_) => panic!("truncated checksums must be rejected before allocating"),
        Err(err) => err.to_string(),
    };

    assert!(err.contains("checksums"), "message was: {err}");
    assert!(err.contains("exceeds"), "message was: {err}");
}

#[test]
fn replay_from_bytes_accepts_zero_sized_inputs() {
    // A zero-sized input occupies no wire bytes and `try_reserve_exact` is a
    // no-op for it, so the byte bound is skipped for it (see
    // `reserve_replay_vec`). A valid zero-sized replay round-trips unchanged.
    #[derive(Copy, Clone, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
    struct Zst;

    let replay = Replay::<Zst> {
        num_players: 2,
        frames: vec![vec![Zst, Zst]; 5],
        checksums: vec![None; 5],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 2,
            total_frames: 5,
            skipped_frames: 0,
        },
    };

    let bytes = replay.to_bytes().unwrap();
    let restored = Replay::<Zst>::from_bytes(&bytes).unwrap();
    assert_eq!(restored, replay);
}

#[test]
fn replay_roundtrips_zero_sized_inputs_with_many_players() {
    // Regression guard for the zero-sized-input byte-bound exemption. A replay of
    // zero-sized inputs encodes its per-frame input count in a fixed number
    // of bytes no matter how large that count is, so the count can legitimately
    // exceed the bytes that follow it. Here num_players (64) far exceeds the
    // few tens of trailing bytes: applying the byte bound to a zero-sized
    // element (as a byte-carrying one is bounded) would reject this replay
    // even though `validate` accepts it and `to_bytes` produced it -- a
    // round-trip/self-consistency break. The byte bound is skipped for
    // zero-sized elements, while the separate cumulative CPU-work limit
    // remains far above this valid replay, so the round-trip holds.
    #[derive(Copy, Clone, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
    struct Zst;

    let replay = Replay::<Zst> {
        num_players: 64,
        frames: vec![vec![Zst; 64]; 1],
        checksums: vec![None; 1],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 64,
            total_frames: 1,
            skipped_frames: 0,
        },
    };

    replay.validate().unwrap();
    let bytes = replay.to_bytes().unwrap();
    let restored = Replay::<Zst>::from_bytes(&bytes).unwrap();
    assert_eq!(restored, replay);
}

#[test]
fn replay_from_bytes_rejects_zero_sized_input_count_bomb() {
    #[derive(Copy, Clone, PartialEq, Eq, Default, Debug, Deserialize)]
    struct Zst;

    // A single frame is capped at the u16 player domain, so cross the
    // cumulative zero-sized-input limit with multiple valid-width frames.
    let players = u64::from(u16::MAX);
    let frame_count = (MAX_ZERO_SIZED_INPUTS / usize::from(u16::MAX)) + 2;
    let frame_count_u64 = u64::try_from(frame_count).unwrap();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&players.to_le_bytes()); // num_players
    bytes.extend_from_slice(&frame_count_u64.to_le_bytes()); // frames.len
    for _ in 0..frame_count {
        bytes.extend_from_slice(&players.to_le_bytes()); // frame.inputs.len
    }

    let error = Replay::<Zst>::from_bytes(&bytes)
        .expect_err("zero-sized input count bomb must fail before its decode loop");
    let message = error.to_string();
    assert!(message.contains("zero-sized replay input count"));
    assert!(message.contains("exceeds hard limit"));
}

#[test]
fn replay_from_bytes_rejects_zero_sized_count_bomb_from_header() {
    #[derive(Copy, Clone, PartialEq, Eq, Default, Debug, Deserialize)]
    struct Zst;

    // The two header lengths alone exceed the cumulative limit. Omit every
    // frame length prefix: the decoder must reject from the header, not
    // stop on the missing first frame's input count.
    let players = u64::from(u16::MAX);
    let frame_count = (MAX_ZERO_SIZED_INPUTS / usize::from(u16::MAX)) + 2;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&players.to_le_bytes()); // num_players
    bytes.extend_from_slice(&u64::try_from(frame_count).unwrap().to_le_bytes()); // frames.len

    let error = Replay::<Zst>::from_bytes(&bytes)
        .expect_err("the header count product alone must be rejected");
    let message = error.to_string();
    assert!(message.contains("zero-sized replay input count"));
    assert!(message.contains("exceeds hard limit"));
    assert!(!message.contains("truncated"));
}

#[test]
fn replay_from_bytes_rejects_zero_sized_count_product_overflow() {
    #[derive(Copy, Clone, PartialEq, Eq, Default, Debug, Deserialize)]
    struct Zst;

    // `usize::MAX * u16::MAX` overflows on every supported target width.
    // Only the two header lengths are present; the product check must fail
    // before the frame vector bound or a frame read.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&u64::from(u16::MAX).to_le_bytes()); // num_players
    bytes.extend_from_slice(&u64::try_from(usize::MAX).unwrap().to_le_bytes()); // frames.len

    let error =
        Replay::<Zst>::from_bytes(&bytes).expect_err("the header count product must not overflow");
    assert!(error.to_string().contains("count overflow"));
}

#[test]
fn zero_sized_input_limit_counts_across_frames() {
    assert_eq!(
        accumulate_zero_sized_input_count(MAX_ZERO_SIZED_INPUTS - 3, 3).unwrap(),
        MAX_ZERO_SIZED_INPUTS
    );

    let error = accumulate_zero_sized_input_count(MAX_ZERO_SIZED_INPUTS - 3, 4)
        .expect_err("the cumulative limit must include every frame");
    assert!(error.to_string().contains("exceeds hard limit"));

    let overflow = accumulate_zero_sized_input_count(usize::MAX, 1)
        .expect_err("cumulative count arithmetic must not wrap");
    assert!(overflow.to_string().contains("count overflow"));
}

#[test]
fn replay_from_bytes_validates_decoded_replay_by_default() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // frames.len
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // checksums.len
    bytes.extend_from_slice(&4_u64.to_le_bytes()); // metadata.library_version.len
    bytes.extend_from_slice(b"test");
    bytes.extend_from_slice(&1_u64.to_le_bytes()); // metadata.num_players
    bytes.extend_from_slice(&99_u64.to_le_bytes()); // metadata.total_frames mismatch
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // metadata.skipped_frames

    let result = Replay::<u8>::from_bytes(&bytes);

    assert!(result.is_err());
    let decoded =
        Replay::<u8>::from_bytes_with_config(&bytes, ReplayDecodeConfig::new().validate(false))
            .unwrap();
    assert_eq!(decoded.metadata.total_frames, 99);
}

#[test]
fn replay_from_bytes_supports_pre_skipped_frames_metadata() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // frames.len
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // checksums.len
    bytes.extend_from_slice(&4_u64.to_le_bytes()); // metadata.library_version.len
    bytes.extend_from_slice(b"test");
    bytes.extend_from_slice(&1_u64.to_le_bytes()); // metadata.num_players
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // metadata.total_frames

    let decoded = Replay::<u8>::from_bytes(&bytes).unwrap();

    assert_eq!(decoded.metadata.skipped_frames, 0);
}

#[test]
fn replay_metadata_fields() {
    let meta = ReplayMetadata {
        library_version: "1.2.3".to_string(),
        num_players: 4,
        total_frames: 1000,
        skipped_frames: 0,
    };
    assert_eq!(meta.library_version, "1.2.3");
    assert_eq!(meta.num_players, 4);
    assert_eq!(meta.total_frames, 1000);
}

#[test]
fn replay_recorder_basic() {
    let mut recorder = ReplayRecorder::<u8>::new(2);
    assert_eq!(recorder.recorded_frames(), 0);

    recorder.record_frame(vec![1, 2], None);
    recorder.record_frame(vec![3, 4], Some(99));
    assert_eq!(recorder.recorded_frames(), 2);

    let replay = recorder.into_replay();
    assert_eq!(replay.num_players, 2);
    assert_eq!(replay.total_frames(), 2);
    assert_eq!(replay.frames[0], vec![1, 2]);
    assert_eq!(replay.frames[1], vec![3, 4]);
    assert_eq!(replay.checksums[0], None);
    assert_eq!(replay.checksums[1], Some(99));
    assert_eq!(replay.metadata.num_players, 2);
    assert_eq!(replay.metadata.total_frames, 2);
}

#[test]
fn replay_recorder_empty_into_replay() {
    let recorder = ReplayRecorder::<u8>::new(3);
    let replay = recorder.into_replay();
    assert_eq!(replay.num_players, 3);
    assert_eq!(replay.total_frames(), 0);
    assert!(
        replay.frames.is_empty(),
        "replay.frames is expected to be empty"
    );
}

#[test]
fn replay_clone() {
    let replay = Replay::<u8> {
        num_players: 2,
        frames: vec![vec![1, 2]],
        checksums: vec![None],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 2,
            total_frames: 1,
            skipped_frames: 0,
        },
    };
    let cloned = replay.clone();
    assert_eq!(cloned.num_players, replay.num_players);
    assert_eq!(cloned.frames, replay.frames);
}

#[test]
fn replay_serialization_deterministic() {
    let replay = Replay::<u8> {
        num_players: 2,
        frames: vec![vec![10, 20], vec![30, 40]],
        checksums: vec![None, Some(42)],
        metadata: ReplayMetadata {
            library_version: "0.7.0".to_string(),
            num_players: 2,
            total_frames: 2,
            skipped_frames: 0,
        },
    };

    let bytes1 = replay.to_bytes().unwrap();
    let bytes2 = replay.to_bytes().unwrap();
    assert_eq!(bytes1, bytes2, "Replay serialization must be deterministic");
}

#[test]
fn validate_valid_replay_succeeds() {
    let replay = Replay::<u8> {
        num_players: 2,
        frames: vec![vec![1, 2], vec![3, 4]],
        checksums: vec![None, None],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 2,
            total_frames: 2,
            skipped_frames: 0,
        },
    };
    replay.validate().unwrap();
}

#[test]
fn validate_empty_replay_succeeds() {
    let replay = Replay::<u8> {
        num_players: 1,
        frames: vec![],
        checksums: vec![],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 1,
            total_frames: 0,
            skipped_frames: 0,
        },
    };
    replay.validate().unwrap();
}

#[test]
fn validate_frames_checksums_mismatch_fails() {
    let replay = Replay::<u8> {
        num_players: 1,
        frames: vec![vec![1], vec![2]],
        checksums: vec![None],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 1,
            total_frames: 2,
            skipped_frames: 0,
        },
    };
    assert!(replay.validate().is_err());
}

#[test]
fn validate_wrong_num_inputs_per_frame_fails() {
    let replay = Replay::<u8> {
        num_players: 2,
        frames: vec![vec![1, 2], vec![3]], // second frame has only 1 input
        checksums: vec![None, None],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 2,
            total_frames: 2,
            skipped_frames: 0,
        },
    };
    assert!(replay.validate().is_err());
}

#[test]
fn from_bytes_rejects_player_counts_outside_the_u16_domain() {
    let mut bytes = u64::MAX.to_le_bytes().to_vec();
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // frames.len
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // checksums.len
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // metadata.library_version.len
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // metadata.num_players
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // metadata.total_frames

    let error = Replay::<u32>::from_bytes(&bytes)
        .expect_err("an oversized replay player count must reject on every target");
    assert!(
        error.to_string().contains("u16 player domain"),
        "oversized replay count rejection: {error}"
    );

    // The highest value in the domain remains a valid empty replay.
    let replay = Replay::<u32> {
        num_players: usize::from(u16::MAX),
        frames: Vec::new(),
        checksums: Vec::new(),
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: usize::from(u16::MAX),
            total_frames: 0,
            skipped_frames: 0,
        },
    };
    replay.validate().expect("u16::MAX player count is valid");
    let encoded = replay.to_bytes().expect("empty replay encodes");
    assert_eq!(
        Replay::<u32>::from_bytes(&encoded).expect("boundary replay accepts"),
        replay
    );
}

#[test]
fn validate_metadata_num_players_mismatch_fails() {
    let replay = Replay::<u8> {
        num_players: 2,
        frames: vec![vec![1, 2]],
        checksums: vec![None],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 3, // mismatch
            total_frames: 1,
            skipped_frames: 0,
        },
    };
    assert!(replay.validate().is_err());
}

#[test]
fn validate_metadata_total_frames_mismatch_fails() {
    let replay = Replay::<u8> {
        num_players: 1,
        frames: vec![vec![1]],
        checksums: vec![None],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 1,
            total_frames: 99, // mismatch
            skipped_frames: 0,
        },
    };
    assert!(replay.validate().is_err());
}

#[test]
fn replay_partial_eq() {
    let replay1 = Replay::<u8> {
        num_players: 2,
        frames: vec![vec![1, 2]],
        checksums: vec![None],
        metadata: ReplayMetadata {
            library_version: "test".to_string(),
            num_players: 2,
            total_frames: 1,
            skipped_frames: 0,
        },
    };
    let replay2 = replay1.clone();
    assert_eq!(replay1, replay2);
}

#[test]
fn replay_display() {
    let replay = Replay::<u8> {
        num_players: 2,
        frames: vec![vec![1, 2]; 10],
        checksums: vec![None; 10],
        metadata: ReplayMetadata {
            library_version: "0.7.0".to_string(),
            num_players: 2,
            total_frames: 10,
            skipped_frames: 0,
        },
    };
    let display = format!("{}", replay);
    assert!(display.contains("2 players"));
    assert!(display.contains("10 frames"));
    assert!(display.contains("0.7.0"));
}

#[test]
fn replay_metadata_display() {
    let meta = ReplayMetadata {
        library_version: "1.0.0".to_string(),
        num_players: 4,
        total_frames: 100,
        skipped_frames: 0,
    };
    let display = format!("{}", meta);
    assert!(display.contains("4 players"));
    assert!(display.contains("100 frames"));
    assert!(display.contains("1.0.0"));
}

#[test]
fn replay_metadata_partial_eq() {
    let meta1 = ReplayMetadata {
        library_version: "test".to_string(),
        num_players: 2,
        total_frames: 10,
        skipped_frames: 0,
    };
    let meta2 = meta1.clone();
    assert_eq!(meta1, meta2);
}

// Methods that only tests call. They live here because the package leaves this file out (#1269).

impl<I> ReplayRecorder<I> {
    /// Returns the number of frames recorded so far.
    pub(crate) fn recorded_frames(&self) -> usize {
        self.frames.len()
    }

    /// Returns the number of skipped frames recorded so far.
    pub(crate) fn skipped_frames(&self) -> usize {
        self.skipped_frames
    }
}
