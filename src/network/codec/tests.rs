//! Codec tests.
//!
//! Moved out of `network/codec.rs` as a behavior-preserving module split
//! (#593). The module path is unchanged.

use super::*;
use crate::network::messages::{
    ChecksumReport, ConnectionStatus, FloorReply, FloorRequest, Input, InputAck, InputRequest,
    Message, MessageBody, MessageHeader, QualityReply, QualityReport, Ready, RelayedInput,
    SessionConfigBlock, SlotClaim, SyncReply, SyncRequest,
};

fn wire_prefix(conn_id: u32, variant: u8) -> Vec<u8> {
    let mut bytes = encode(&MessageHeader::new(conn_id)).unwrap();
    bytes.push(variant);
    bytes
}

fn keep_alive(conn_id: u32) -> Message {
    Message {
        header: MessageHeader::new(conn_id),
        body: MessageBody::KeepAlive,
    }
}

#[test]
fn shared_wire_golden_harness_accepts_current_v3_suite() {
    assert_wire_golden_suite(
        super::wire_golden_v7::WIRE_GOLDEN_VERSION,
        super::wire_golden_v7::fixtures(),
        super::wire_golden_v7::expected,
    );
}

fn drain_framed(decoder: &mut FrameDecoder, mut bytes: &[u8]) -> CodecResult<Vec<Message>> {
    let mut messages = Vec::new();
    while !bytes.is_empty() {
        let (message, consumed) = decoder.push(bytes)?;
        assert!(consumed > 0, "non-empty input must make progress");
        bytes = bytes
            .get(consumed..)
            .expect("decoder consumption is in bounds");
        if let Some(message) = message {
            messages.push(message);
        }
    }
    Ok(messages)
}

#[test]
fn encode_framed_prefixes_exact_payload_length_in_little_endian() {
    let message = keep_alive(0xABCD);
    let payload = encode(&message).unwrap();

    let framed = encode_framed(&message).unwrap();

    assert_eq!(
        framed.get(..4),
        Some((payload.len() as u32).to_le_bytes().as_slice())
    );
    assert_eq!(framed.get(4..), Some(payload.as_slice()));
    assert_eq!(framed.len(), payload.len() + 4);
}

#[test]
fn frame_decoder_accepts_every_single_split_of_prefix_and_payload() {
    let message = keep_alive(0xABCD);
    let framed = encode_framed(&message).unwrap();

    for split in 0..=framed.len() {
        let mut decoder = FrameDecoder::new();
        let (first, consumed) = decoder.push(&framed[..split]).unwrap();
        assert_eq!(consumed, split, "split {split}");
        assert_eq!(first, (split == framed.len()).then(|| message.clone()));
        let (second, consumed) = decoder.push(&framed[split..]).unwrap();
        assert_eq!(consumed, framed.len() - split, "split {split}");
        assert_eq!(second, (split != framed.len()).then(|| message.clone()));
        assert_eq!(decoder.buffered_len(), 0);
        assert_eq!(decoder.finish(), Ok(()));
    }
}

#[test]
fn frame_decoder_accepts_one_byte_chunks() {
    let message = keep_alive(0xABCD);
    let framed = encode_framed(&message).unwrap();
    let mut decoder = FrameDecoder::new();
    let mut decoded = None;

    for byte in &framed {
        let (next, consumed) = decoder.push(std::slice::from_ref(byte)).unwrap();
        assert_eq!(consumed, 1);
        assert!(decoded.is_none());
        if next.is_some() {
            decoded = next;
        }
    }

    assert_eq!(decoded, Some(message));
    assert_eq!(decoder.finish(), Ok(()));
}

#[test]
fn frame_decoder_consumes_only_one_of_multiple_frames_per_call() {
    let messages = [keep_alive(1), keep_alive(2), keep_alive(3)];
    let mut stream = Vec::new();
    for message in &messages {
        stream.extend_from_slice(&encode_framed(message).unwrap());
    }
    let first_len = encode_framed(&messages[0]).unwrap().len();
    let mut decoder = FrameDecoder::new();

    let (first, consumed) = decoder.push(&stream).unwrap();

    assert_eq!(first, Some(messages[0].clone()));
    assert_eq!(consumed, first_len);
    assert_eq!(
        drain_framed(&mut decoder, &stream[consumed..]).unwrap(),
        messages[1..]
    );
}

#[test]
fn frame_decoder_empty_input_is_inert() {
    let mut decoder = FrameDecoder::new();
    assert_eq!(decoder.push(&[]), Ok((None, 0)));
    assert_eq!(decoder.buffered_len(), 0);
    assert_eq!(decoder.finish(), Ok(()));
}

/// #982: a length prefix alone must not reserve the declared payload. A peer
/// that sends four bytes and stalls used to hold a 64 MiB reservation.
#[test]
fn frame_decoder_prefix_alone_reserves_no_payload() {
    let mut decoder = FrameDecoder::new();
    assert_eq!(
        decoder.push(&0x0400_0000_u32.to_le_bytes()).unwrap(),
        (None, 4)
    );
    assert!(
        decoder.payload.capacity() <= 4_096,
        "a 64 MiB declaration reserved {} bytes before any payload arrived",
        decoder.payload.capacity()
    );
}

/// #982: payload capacity grows with delivered bytes, at most twice what is
/// buffered and never past the declared length, and a 1 MiB frame fed in
/// 1 KiB pieces still decodes exactly. Under Miri the frame is 16 KiB, whose
/// 16 chunks still tell doubling (6 growths) from per-chunk growth (17): Miri's
/// cost here grows faster than linearly (21 s per seed at 16 KiB, 114 s at
/// 64 KiB), so 1 MiB took the network shard past its 30-minute timeout (#1011).
#[test]
fn frame_decoder_grows_payload_with_delivered_bytes() {
    let payload_len: usize = if cfg!(miri) { 16 * 1_024 } else { 1_048_576 };
    let message = Message {
        header: MessageHeader::new(7),
        body: MessageBody::Input(Input {
            fingerprint: None,
            peer_connect_status: vec![ConnectionStatus::default(); 2],
            start_frame: Frame::new(3),
            ack_frame: Frame::new(2),
            blank_reference: false,
            // alloc-bound: `payload_len` is a constant, 16 KiB or 1 MiB.
            bytes: vec![0x5A; payload_len],
        }),
    };
    let framed = encode_framed(&message).unwrap();
    let declared = framed.len() - 4;
    let mut decoder = FrameDecoder::new();
    let mut decoded = None;
    let mut growths = 0;
    let mut last_capacity = 0;
    for chunk in framed.chunks(1_024) {
        let (output, consumed) = decoder.push(chunk).unwrap();
        assert_eq!(consumed, chunk.len());
        if decoder.payload.capacity() != last_capacity {
            growths += 1;
            last_capacity = decoder.payload.capacity();
        }
        if output.is_some() {
            decoded = output;
            continue;
        }
        let buffered = decoder.payload.len();
        let capacity = decoder.payload.capacity();
        assert!(
            capacity <= declared,
            "capacity {capacity} past declared {declared}"
        );
        assert!(
            capacity <= 2 * buffered.max(1),
            "capacity {capacity} more than twice the {buffered} buffered bytes"
        );
    }
    // Doubling from the first 1 KiB chunk reaches the payload in
    // log2(chunks) + 2 steps (12 for 1 MiB, 6 for 16 KiB); growing to exactly
    // what each chunk needs would take one step per chunk and copy
    // quadratically.
    let chunks = payload_len / 1_024;
    let max_growths = chunks.ilog2() + 4;
    assert!(
        growths <= max_growths as usize,
        "payload grew {growths} times for {chunks} chunks"
    );
    assert_eq!(decoded, Some(message));
    assert_eq!(decoder.finish(), Ok(()));
}

/// A frame that arrives whole is reserved once at its exact size.
#[test]
fn frame_decoder_reserves_a_whole_frame_exactly() {
    let message = Message {
        header: MessageHeader::new(9),
        body: MessageBody::Input(Input {
            fingerprint: None,
            peer_connect_status: vec![ConnectionStatus::default(); 2],
            start_frame: Frame::new(3),
            ack_frame: Frame::new(2),
            blank_reference: false,
            bytes: vec![0xA5; 10_000],
        }),
    };
    let framed = encode_framed(&message).unwrap();
    let mut decoder = FrameDecoder::new();
    let (output, consumed) = decoder.push(&framed).unwrap();
    assert_eq!((output, consumed), (Some(message), framed.len()));
    // The buffer keeps its capacity for the next frame after it is cleared.
    assert_eq!(decoder.payload.capacity(), framed.len() - 4);
}

#[test]
fn frame_decoder_limit_validation_is_fail_closed() {
    assert!(FrameDecoder::try_with_max_frame_len(0).is_err());
    assert!(FrameDecoder::try_with_max_frame_len(DEFAULT_MAX_FRAME_LEN + 1).is_err());
    assert!(FrameDecoder::try_with_max_frame_len(usize::MAX).is_err());

    let decoder = FrameDecoder::try_with_max_frame_len(DEFAULT_MAX_FRAME_LEN).unwrap();
    assert_eq!(decoder.max_frame_len(), DEFAULT_MAX_FRAME_LEN);
    assert_eq!(FrameDecoder::new().max_frame_len(), DEFAULT_MAX_FRAME_LEN);
}

#[test]
fn frame_decoder_accepts_exact_limit_and_rejects_one_byte_over_before_payload() {
    let message = keep_alive(1);
    let payload = encode(&message).unwrap();
    let mut exact = FrameDecoder::try_with_max_frame_len(payload.len()).unwrap();
    assert_eq!(
        exact.push(&encode_framed(&message).unwrap()).unwrap(),
        (Some(message), payload.len() + 4)
    );

    let mut over = FrameDecoder::try_with_max_frame_len(payload.len() - 1).unwrap();
    let prefix = u32::try_from(payload.len()).unwrap().to_le_bytes();
    let error = over.push(&prefix).expect_err("over-limit prefix must fail");
    assert!(error.to_string().contains("exceeds maximum"));
    assert!(over.push(&[]).unwrap_err().to_string().contains("poisoned"));
}

#[test]
fn frame_decoder_rejects_zero_length_and_remains_poisoned_until_reset() {
    let mut decoder = FrameDecoder::new();
    let error = decoder.push(&0_u32.to_le_bytes()).unwrap_err();
    assert!(error.to_string().contains("must be non-zero"));
    assert!(decoder
        .finish()
        .unwrap_err()
        .to_string()
        .contains("poisoned"));
    assert!(decoder
        .push(&encode_framed(&keep_alive(1)).unwrap())
        .unwrap_err()
        .to_string()
        .contains("poisoned"));

    decoder.reset();

    assert_eq!(
        drain_framed(&mut decoder, &encode_framed(&keep_alive(1)).unwrap()).unwrap(),
        vec![keep_alive(1)]
    );
}

#[test]
fn frame_decoder_malformed_or_trailing_payload_poison_decoder() {
    let valid_payload = encode(&keep_alive(1)).unwrap();
    let cases = [vec![0xFF], {
        let mut trailing = valid_payload;
        trailing.push(0);
        trailing
    }];

    for payload in cases {
        let mut framed = u32::try_from(payload.len()).unwrap().to_le_bytes().to_vec();
        framed.extend_from_slice(&payload);
        let mut decoder = FrameDecoder::new();

        assert!(decoder.push(&framed).is_err());
        assert!(decoder
            .push(&[])
            .unwrap_err()
            .to_string()
            .contains("poisoned"));
    }
}

#[test]
fn frame_decoder_finish_distinguishes_partial_prefix_and_payload() {
    let framed = encode_framed(&keep_alive(1)).unwrap();
    for prefix_len in 1..4 {
        let mut decoder = FrameDecoder::new();
        assert_eq!(decoder.push(&framed[..prefix_len]), Ok((None, prefix_len)));
        let error = decoder.finish().unwrap_err();
        assert!(error.to_string().contains("incomplete length prefix"));
    }

    let mut decoder = FrameDecoder::new();
    let partial_len = framed.len() - 1;
    assert_eq!(
        decoder.push(&framed[..partial_len]),
        Ok((None, partial_len))
    );
    let error = decoder.finish().unwrap_err();
    assert!(error.to_string().contains("incomplete frame payload"));
    assert!(error.to_string().contains("8 of 9"));
}

#[test]
fn encode_framed_limit_helper_accepts_exact_and_rejects_over_limit() {
    let message = keep_alive(1);
    let payload_len = encode(&message).unwrap().len();

    assert!(encode_framed_with_max_len(&message, payload_len).is_ok());
    let error = encode_framed_with_max_len(&message, payload_len - 1).unwrap_err();
    assert!(error.to_string().contains("exceeds maximum"));
}

#[test]
fn test_encode_decode_roundtrip_primitive() {
    let original: u32 = 12345;
    let bytes = encode(&original).unwrap();
    let (decoded, len): (u32, _) = decode(&bytes).unwrap();
    assert_eq!(original, decoded);
    assert_eq!(len, bytes.len());
}

#[test]
fn test_encode_decode_roundtrip_message() {
    let original = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::SyncRequest(SyncRequest {
            random_request: 999,
            ..SyncRequest::default()
        }),
    };
    let bytes = encode(&original).unwrap();
    let (decoded, _) = decode_message(&bytes).unwrap();
    assert_eq!(original, decoded);
}

#[test]
fn codec_wire_format_uses_fixed_little_endian_bytes() {
    assert_eq!(
        crate::PROTOCOL_VERSION,
        7,
        "wire bytes changed without a version bump"
    );
    let cases = [
        (
            "sync_request",
            Message {
                header: MessageHeader::new(0xABCD),
                body: MessageBody::SyncRequest(SyncRequest {
                    random_request: 999,
                    min_compat_version: crate::PROTOCOL_VERSION,
                    features: 1,
                    config: SessionConfigBlock {
                        num_players: 2,
                        input_bytes_per_player: 4,
                        fps: 60,
                        max_prediction: 8,
                        desync_interval: 60,
                        queue_length: 128,
                        pending_output_limit: 64,
                    },
                    config_digest: 0x5082_C060_858A_E1C8,
                    slots: SlotClaim {
                        count: 2,
                        digest: 0x0102_0304_0506_0708,
                    },
                }),
            },
            vec![
                0xF5, 0x52, 0x07, 0x00, // sentinel, version, flags
                0xCD, 0xAB, 0x00, 0x00, // conn_id
                0x00, // MessageBody::SyncRequest tag
                0xE7, 0x03, 0x00, 0x00, // random_request
                0x07, // min_compat_version
                0x01, 0x00, 0x00, 0x00, // features
                0x02, 0x00, // config.num_players
                0x04, 0x00, // config.input_bytes_per_player
                0x3C, 0x00, 0x00, 0x00, // config.fps
                0x08, 0x00, // config.max_prediction
                0x3C, 0x00, 0x00, 0x00, // config.desync_interval
                0x80, 0x00, 0x00, 0x00, // config.queue_length
                0x40, 0x00, 0x00, 0x00, // config.pending_output_limit
                0xC8, 0xE1, 0x8A, 0x85, 0x60, 0xC0, 0x82, 0x50, // config_digest
                0x02, 0x00, // slots.count
                0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, // slots.digest
            ],
        ),
        (
            "quality_report",
            Message {
                header: MessageHeader::new(0x1234),
                body: MessageBody::QualityReport(QualityReport {
                    frame_advantage: -2,
                    ping: 0x0102_0304_0506_0708_090A_0B0C_0D0E_0F10,
                }),
            },
            vec![
                0xF5, 0x52, 0x07, 0x00, // sentinel, version, flags
                0x34, 0x12, 0x00, 0x00, // MessageHeader::conn_id
                0x04, // MessageBody::QualityReport tag
                0xFE, 0xFF, // frame_advantage: i16 -2
                0x10, 0x0F, 0x0E, 0x0D, 0x0C, 0x0B, 0x0A, 0x09, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03,
                0x02, 0x01, // ping: u128
            ],
        ),
        (
            "goodbye",
            Message {
                header: MessageHeader::new(0x1234),
                body: MessageBody::Goodbye(Goodbye { reason: 7 }),
            },
            vec![
                0xF5, 0x52, 0x07, 0x00, // sentinel, version, flags
                0x34, 0x12, 0x00, 0x00, // MessageHeader::conn_id
                0x11, // MessageBody::Goodbye tag 17
                0x07, // reason
            ],
        ),
    ];

    for (name, original, expected) in cases {
        let bytes = encode(&original).unwrap();
        assert_eq!(bytes, expected, "encoded bytes for {name}");

        let (manual, consumed) = decode_message(&bytes).unwrap();
        assert_eq!(manual, original, "manual decode for {name}");
        assert_eq!(consumed, bytes.len(), "consumed bytes for {name}");
    }
}

#[test]
fn decode_message_rejects_every_truncated_handshake_field() {
    let message = Message {
        header: MessageHeader::new(1),
        body: MessageBody::SyncRequest(SyncRequest {
            random_request: 7,
            min_compat_version: 1,
            features: 1,
            config: SessionConfigBlock {
                num_players: 2,
                input_bytes_per_player: 4,
                fps: 60,
                max_prediction: 8,
                desync_interval: 60,
                queue_length: 128,
                pending_output_limit: 64,
            },
            config_digest: 0x5082_C060_858A_E1C8,
            slots: SlotClaim {
                count: 2,
                digest: 0x0102_0304_0506_0708,
            },
        }),
    };
    let bytes = encode(&message).unwrap();
    assert_eq!(bytes.len(), 58);

    for len in 0..bytes.len() {
        assert!(
            decode_message(&bytes[..len]).is_err(),
            "truncated handshake prefix of {len} bytes must be rejected"
        );
    }
    assert_eq!(decode_message(&bytes).unwrap(), (message, bytes.len()));
}

#[test]
fn classify_wire_bytes_uses_stable_reject_precedence() {
    let legacy = [0x34, 0x12, 16, 0, 0, 0];
    let mut bad_sentinel = wire_prefix(1, 7);
    bad_sentinel[0] = 0;
    let mut unsupported = wire_prefix(1, 7);
    unsupported[2] = crate::PROTOCOL_VERSION.saturating_add(1);
    let mut unknown_flags = wire_prefix(1, 7);
    unknown_flags[3] = 0x80;
    let valid = wire_prefix(1, 7);

    let cases = [
        (
            legacy.as_slice(),
            WireRejectKind::LegacyUnversionedSuspected,
        ),
        (bad_sentinel.as_slice(), WireRejectKind::BadSentinel),
        (
            unsupported.as_slice(),
            WireRejectKind::UnsupportedVersion {
                seen: crate::PROTOCOL_VERSION.saturating_add(1),
            },
        ),
        (
            unknown_flags.as_slice(),
            WireRejectKind::UnknownFlags { seen: 0x80 },
        ),
        (&[0xF5][..], WireRejectKind::Malformed),
        (valid.as_slice(), WireRejectKind::Malformed),
    ];

    for (bytes, expected) in cases {
        assert_eq!(classify_wire_bytes(bytes), expected, "bytes={bytes:02x?}");
    }

    let sentinel_collision_legacy = [0xF5, 0x52, 1, 0, 0, 0];
    assert_eq!(
        classify_wire_bytes(&sentinel_collision_legacy),
        WireRejectKind::LegacyUnversionedSuspected,
        "the documented best-effort legacy heuristic takes precedence"
    );
}

#[test]
fn decode_message_rejects_every_invalid_v2_header_before_body_decode() {
    let valid = wire_prefix(1, 7);
    for len in 0..valid.len() {
        assert!(
            decode_message(&valid[..len]).is_err(),
            "truncated prefix of {len} bytes must be rejected"
        );
    }

    let mut invalid_headers = Vec::new();
    let mut bad_sentinel = valid.clone();
    bad_sentinel[1] ^= 1;
    invalid_headers.push(bad_sentinel);
    let mut unsupported = valid.clone();
    unsupported[2] = crate::PROTOCOL_VERSION.saturating_add(1);
    invalid_headers.push(unsupported);
    let mut released_v1 = valid.clone();
    released_v1[2] = 1;
    invalid_headers.push(released_v1);
    let mut flags = valid;
    flags[3] = 1;
    invalid_headers.push(flags);
    invalid_headers.push(wire_prefix(0, 7));
    invalid_headers.push(wire_prefix(0x1234_0000, 7));

    for bytes in invalid_headers {
        assert!(
            decode_message(&bytes).is_err(),
            "invalid header must be rejected: {bytes:02x?}"
        );
    }

    for conn_id in [1, u32::MAX] {
        let bytes = wire_prefix(conn_id, 7);
        assert_eq!(
            decode_message(&bytes),
            Ok((
                Message {
                    header: MessageHeader::new(conn_id),
                    body: MessageBody::KeepAlive,
                },
                bytes.len(),
            ))
        );
    }
}

#[cfg(not(feature = "hot-join"))]
#[test]
fn decode_message_recognizes_disabled_hot_join_discriminants() {
    for variant in 10..=16 {
        let bytes = wire_prefix(1, variant);
        let error = decode_message(&bytes).expect_err("disabled body must be rejected");
        assert!(
            error
                .to_string()
                .contains("requires the disabled hot-join feature"),
            "variant {variant} should be recognized, not reported as unknown: {error}"
        );
        assert_eq!(classify_wire_bytes(&bytes), WireRejectKind::Malformed);
    }
}

#[test]
fn decode_message_roundtrips_every_body_variant() {
    let messages = [
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::SyncRequest(SyncRequest {
                random_request: 999,
                ..SyncRequest::default()
            }),
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::SyncReply(SyncReply {
                random_reply: 123,
                ..SyncReply::default()
            }),
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::Input(Input {
                fingerprint: None,
                peer_connect_status: vec![
                    ConnectionStatus {
                        disconnected: false,
                        last_frame: Frame::new(10),
                        // Non-zero epoch spanning both u16 bytes (> 255) pins
                        // the connect-status `epoch` wire round-trip.
                        epoch: 513,
                    },
                    ConnectionStatus {
                        disconnected: true,
                        last_frame: Frame::new(20),
                        epoch: 7,
                    },
                ],
                start_frame: Frame::new(100),
                ack_frame: Frame::new(50),
                blank_reference: true,
                bytes: vec![1, 2, 3, 4, 5],
            }),
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::InputAck(InputAck {
                ack_frame: Frame::new(77),
            }),
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::QualityReport(QualityReport {
                frame_advantage: -2,
                ping: 1_000,
            }),
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::QualityReply(QualityReply { pong: 2_000 }),
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::ChecksumReport(ChecksumReport {
                checksum: 0xDEAD_BEEF,
                frame: Frame::new(88),
                basis_token: 0,
            }),
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::KeepAlive,
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::FloorRequest(FloorRequest { round_seq: 42 }),
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::FloorReply(FloorReply {
                round_seq: 42,
                floors: vec![Frame::new(4), Frame::new(-1), Frame::new(10)],
            }),
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::Goodbye(Goodbye { reason: 3 }),
        },
    ];

    for original in messages {
        let bytes = encode(&original).unwrap();
        let (manual, consumed) = decode_message(&bytes).unwrap();

        assert_eq!(manual, original);
        assert_eq!(consumed, bytes.len());
    }
}

fn drop_operation() -> DropOperationId {
    DropOperationId {
        coordinator: 2,
        coordinator_generation: 7,
        sequence: 0x1020_3040,
        target_set_digest: 0x0102_0304_0506_0708,
        participant_set_digest: 0x1112_1314_1516_1718,
        terminal_epoch: 0,
    }
}

fn drop_bodies() -> Vec<(u8, MessageBody)> {
    vec![
        (
            18,
            MessageBody::DropPrepare(DropPrepare {
                operation: drop_operation(),
                targets: vec![
                    DropTarget {
                        handle: 4,
                        generation: 9,
                    },
                    DropTarget {
                        handle: 5,
                        generation: 9,
                    },
                ],
                participants: vec![0, 1, 2, 3],
            }),
        ),
        (
            19,
            MessageBody::DropReport(DropReport {
                operation: drop_operation(),
                participant: 1,
                stage: DropReportStage::Inventory,
                exposed_confirmed: Frame::new(30),
                cut: Frame::NULL,
                cut_digest: 0,
                receipts: vec![
                    DropReceipt {
                        target: 4,
                        available_from: Frame::new(10),
                        contiguous_through: Frame::new(31),
                    },
                    DropReceipt {
                        target: 5,
                        available_from: Frame::new(11),
                        contiguous_through: Frame::new(31),
                    },
                ],
                history: DropHistory {
                    start: Frame::new(22),
                    digest: 0x2122_2324_2526_2728,
                },
            }),
        ),
        (
            20,
            MessageBody::DropBackfill(DropBackfill {
                operation: drop_operation(),
                donor: 0,
                range_start: Frame::NULL,
                chunk_index: 1,
                chunk_count: 3,
                start_frame: Frame::new(24),
                frame_count: 2,
                bytes: vec![0xAA, 0xBB, 0xCC, 0xDD],
            }),
        ),
        (
            21,
            MessageBody::DropCommit(DropCommit {
                operation: drop_operation(),
                cut: Frame::new(31),
                cut_digest: 0x1112_1314_1516_1718,
            }),
        ),
        (
            22,
            MessageBody::DropAbort(DropAbort {
                operation: drop_operation(),
                reason: DropAbortReason::ConflictingHistory,
                terminal_epoch: 0,
                targets: vec![
                    DropTarget {
                        handle: 4,
                        generation: 9,
                    },
                    DropTarget {
                        handle: 5,
                        generation: 9,
                    },
                ],
            }),
        ),
    ]
}

#[test]
fn coordinated_drop_v7_goldens_roundtrip() {
    for (tag, body) in drop_bodies() {
        let original = Message {
            header: MessageHeader::new(0x1234),
            body,
        };
        let bytes = encode(&original).unwrap();
        let expected: &[u8] = match tag {
            18 => &[
                0xF5, 0x52, 0x07, 0x00, 0x34, 0x12, 0x00, 0x00, 0x12, 0x02, 0x00, 0x07, 0x00, 0x40,
                0x30, 0x20, 0x10, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, 0x18, 0x17, 0x16,
                0x15, 0x14, 0x13, 0x12, 0x11, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x04, 0x00, 0x09, 0x00, 0x05, 0x00, 0x09, 0x00, 0x04, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x02, 0x00, 0x03, 0x00,
            ],
            19 => &[
                0xF5, 0x52, 0x07, 0x00, 0x34, 0x12, 0x00, 0x00, 0x13, 0x02, 0x00, 0x07, 0x00, 0x40,
                0x30, 0x20, 0x10, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, 0x18, 0x17, 0x16,
                0x15, 0x14, 0x13, 0x12, 0x11, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x1E, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x16, 0x00, 0x00, 0x00, 0x28, 0x27, 0x26, 0x25, 0x24, 0x23, 0x22,
                0x21, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x0A, 0x00, 0x00,
                0x00, 0x1F, 0x00, 0x00, 0x00, 0x05, 0x00, 0x0B, 0x00, 0x00, 0x00, 0x1F, 0x00, 0x00,
                0x00,
            ],
            20 => &[
                0xF5, 0x52, 0x07, 0x00, 0x34, 0x12, 0x00, 0x00, 0x14, 0x02, 0x00, 0x07, 0x00, 0x40,
                0x30, 0x20, 0x10, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, 0x18, 0x17, 0x16,
                0x15, 0x14, 0x13, 0x12, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF,
                0xFF, 0x01, 0x00, 0x03, 0x00, 0x18, 0x00, 0x00, 0x00, 0x02, 0x00, 0x04, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x00, 0xAA, 0xBB, 0xCC, 0xDD,
            ],
            21 => &[
                0xF5, 0x52, 0x07, 0x00, 0x34, 0x12, 0x00, 0x00, 0x15, 0x02, 0x00, 0x07, 0x00, 0x40,
                0x30, 0x20, 0x10, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, 0x18, 0x17, 0x16,
                0x15, 0x14, 0x13, 0x12, 0x11, 0x00, 0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00, 0x18,
                0x17, 0x16, 0x15, 0x14, 0x13, 0x12, 0x11,
            ],
            22 => &[
                0xF5, 0x52, 0x07, 0x00, 0x34, 0x12, 0x00, 0x00, 0x16, 0x02, 0x00, 0x07, 0x00, 0x40,
                0x30, 0x20, 0x10, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, 0x18, 0x17, 0x16,
                0x15, 0x14, 0x13, 0x12, 0x11, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x09,
                0x00, 0x05, 0x00, 0x09, 0x00,
            ],
            other => panic!("missing coordinated-drop golden for tag {other}"),
        };
        assert_eq!(
            bytes, expected,
            "immutable protocol-v7 golden for tag {tag}"
        );
        assert_eq!(bytes.get(8), Some(&tag));
        assert_eq!(original.encoded_len(), bytes.len());

        let (manual, consumed) = decode_message(&bytes).unwrap();
        assert_eq!(manual, original, "manual decode for drop tag {tag}");
        assert_eq!(consumed, bytes.len());
    }
}

#[test]
fn wire_codec_digest_is_pinned() {
    assert_eq!(wire_codec_digest(), 4_767_911_621_724_095_937);
}

#[cfg(feature = "hot-join")]
#[test]
fn wire_codec_hot_join_digest_is_pinned() {
    assert_eq!(wire_codec_digest_hot_join(), 173_993_050_971_081_772);
}

#[test]
fn drop_operation_decode_errors_name_each_body_prefix() {
    let prefixes = [
        (18_u8, "drop_prepare"),
        (19, "drop_report"),
        (20, "drop_backfill"),
        (21, "drop_commit"),
        (22, "drop_abort"),
    ];
    // Header (8) + tag (1), then the operation fields in wire order.
    let fields = [
        (9, "coordinator"),
        (11, "coordinator_generation"),
        (13, "sequence"),
        (17, "target_set_digest"),
        (25, "participant_set_digest"),
        (33, "terminal_epoch"),
    ];
    for (tag, body) in drop_bodies() {
        let message = Message {
            header: MessageHeader::new(1),
            body,
        };
        let bytes = encode(&message).unwrap();
        let prefix = prefixes
            .iter()
            .find_map(|(candidate, prefix)| (*candidate == tag).then_some(*prefix))
            .expect("known drop tag");
        for (offset, field) in fields {
            let truncated = bytes
                .get(..offset)
                .expect("field start within the header, variant, and operation");
            let error = decode_message(truncated).unwrap_err().to_string();
            let expected = format!("{prefix}.operation.{field}");
            assert!(
                error.ends_with(&expected),
                "tag {tag} must name exactly {expected}: {error}"
            );
        }
    }
}

#[test]
fn coordinated_drop_decoder_rejects_invalid_typed_discriminants() {
    let report = Message {
        header: MessageHeader::new(1),
        body: drop_bodies().remove(1).1,
    };
    let mut report_bytes = encode(&report).unwrap();
    report_bytes[39..43].copy_from_slice(&5_u32.to_le_bytes());
    let report_error = decode_message(&report_bytes).unwrap_err();
    assert!(report_error
        .to_string()
        .contains("invalid drop report stage 5"));

    let abort = Message {
        header: MessageHeader::new(1),
        body: MessageBody::DropAbort(DropAbort {
            operation: drop_operation(),
            reason: DropAbortReason::Superseded,
            terminal_epoch: 0,
            targets: Vec::new(),
        }),
    };
    let mut abort_bytes = encode(&abort).unwrap();
    abort_bytes[37..41].copy_from_slice(&7_u32.to_le_bytes());
    let abort_error = decode_message(&abort_bytes).unwrap_err();
    assert!(abort_error
        .to_string()
        .contains("invalid drop abort reason 7"));
}

#[test]
fn coordinated_drop_report_stages_and_abort_reasons_roundtrip_exhaustively() {
    for stage in [
        DropReportStage::Inventory,
        DropReportStage::Ready,
        DropReportStage::Committed,
        DropReportStage::Donor,
        DropReportStage::TargetAck,
    ] {
        let message = Message {
            header: MessageHeader::new(1),
            body: MessageBody::DropReport(DropReport {
                operation: drop_operation(),
                participant: 1,
                stage,
                exposed_confirmed: Frame::new(2),
                cut: Frame::new(3),
                cut_digest: 4,
                receipts: Vec::new(),
                history: DropHistory::NONE,
            }),
        };
        let bytes = encode(&message).unwrap();
        assert_eq!(decode_message(&bytes).unwrap().0, message);
    }

    for reason in [
        DropAbortReason::Superseded,
        DropAbortReason::MissingHistory,
        DropAbortReason::ConflictingHistory,
        DropAbortReason::ParticipantLost,
        DropAbortReason::Timeout,
        DropAbortReason::GenerationChanged,
        DropAbortReason::ResourceLimit,
    ] {
        let message = Message {
            header: MessageHeader::new(1),
            body: MessageBody::DropAbort(DropAbort {
                operation: drop_operation(),
                reason,
                terminal_epoch: 0xDEAD_BEEF,
                targets: Vec::new(),
            }),
        };
        let bytes = encode(&message).unwrap();
        assert_eq!(decode_message(&bytes).unwrap().0, message);
    }
}

#[test]
fn coordinated_drop_decoder_rejects_unrepresentable_vector_lengths_before_allocating() {
    let prepare = Message {
        header: MessageHeader::new(1),
        body: MessageBody::DropPrepare(DropPrepare {
            operation: drop_operation(),
            targets: Vec::new(),
            participants: Vec::new(),
        }),
    };
    let mut bytes = encode(&prepare).unwrap();
    bytes[40..48].copy_from_slice(&u64::MAX.to_le_bytes());
    let error = decode_message(&bytes).unwrap_err();
    assert!(error.to_string().contains("drop_prepare.targets"));
    assert!(
        error.to_string().contains("exceeds") || error.to_string().contains("overflows"),
        "unexpected length-bound error: {error}"
    );
}

/// A `ConnectionStatus` with arbitrary field values (used by the wire-size
/// property strategies for both `Input` and `StateSnapshot`).
fn arb_connection_status() -> impl proptest::strategy::Strategy<Value = ConnectionStatus> {
    use proptest::prelude::*;
    (any::<bool>(), any::<i32>(), any::<u16>()).prop_map(|(disconnected, frame, epoch)| {
        ConnectionStatus {
            disconnected,
            last_frame: Frame::new(frame),
            epoch,
        }
    })
}

/// A strategy producing an arbitrary [`Message`] of any body variant with
/// arbitrary field values and (bounded) collection lengths, covering the
/// hot-join variants when the feature is enabled.
fn arb_message() -> impl proptest::strategy::Strategy<Value = Message> {
    use proptest::collection::vec as pvec;
    use proptest::prelude::*;
    use proptest::strategy::{BoxedStrategy, Union};

    // `bodies` is only pushed to under the hot-join feature; without it the
    // `vec!` literal is the complete set.
    #[cfg_attr(not(feature = "hot-join"), allow(unused_mut))]
    let mut bodies: Vec<BoxedStrategy<MessageBody>> = vec![
        (
            any::<u32>(),
            any::<u8>(),
            any::<u32>(),
            any::<u16>(),
            any::<u16>(),
            any::<u32>(),
            any::<u16>(),
            any::<u32>(),
            any::<u32>(),
            any::<u32>(),
            (any::<u64>(), any::<u16>(), any::<u64>()),
        )
            .prop_map(
                |(
                    random_request,
                    min_compat_version,
                    features,
                    num_players,
                    input_bytes_per_player,
                    fps,
                    max_prediction,
                    desync_interval,
                    queue_length,
                    pending_output_limit,
                    (config_digest, count, digest),
                )| {
                    MessageBody::SyncRequest(SyncRequest {
                        random_request,
                        min_compat_version,
                        features,
                        config: SessionConfigBlock {
                            num_players,
                            input_bytes_per_player,
                            fps,
                            max_prediction,
                            desync_interval,
                            queue_length,
                            pending_output_limit,
                        },
                        config_digest,
                        slots: SlotClaim { count, digest },
                    })
                },
            )
            .boxed(),
        (
            any::<u32>(),
            any::<u8>(),
            any::<u32>(),
            any::<u16>(),
            any::<u16>(),
            any::<u32>(),
            any::<u16>(),
            any::<u32>(),
            any::<u32>(),
            any::<u32>(),
            (any::<u64>(), any::<u16>(), any::<u64>(), any::<u128>()),
        )
            .prop_map(
                |(
                    random_reply,
                    min_compat_version,
                    features,
                    num_players,
                    input_bytes_per_player,
                    fps,
                    max_prediction,
                    desync_interval,
                    queue_length,
                    pending_output_limit,
                    (config_digest, count, digest, secret),
                )| {
                    MessageBody::SyncReply(SyncReply {
                        secret,
                        random_reply,
                        min_compat_version,
                        features,
                        config: SessionConfigBlock {
                            num_players,
                            input_bytes_per_player,
                            fps,
                            max_prediction,
                            desync_interval,
                            queue_length,
                            pending_output_limit,
                        },
                        config_digest,
                        slots: SlotClaim { count, digest },
                    })
                },
            )
            .boxed(),
        (
            pvec(arb_connection_status(), 0..8),
            any::<i32>(),
            any::<i32>(),
            any::<bool>(),
            any::<Option<(u32, u32)>>(),
            pvec(any::<u8>(), 0..64),
        )
            .prop_map(
                |(peer_connect_status, start, ack, blank_reference, fingerprint, bytes)| {
                    MessageBody::Input(Input {
                        fingerprint: fingerprint.map(|(sum, starts)| Claim { sum, starts }),
                        peer_connect_status,
                        start_frame: Frame::new(start),
                        ack_frame: Frame::new(ack),
                        blank_reference,
                        bytes,
                    })
                },
            )
            .boxed(),
        any::<i32>()
            .prop_map(|f| {
                MessageBody::InputAck(InputAck {
                    ack_frame: Frame::new(f),
                })
            })
            .boxed(),
        (any::<i16>(), any::<u128>())
            .prop_map(|(frame_advantage, ping)| {
                MessageBody::QualityReport(QualityReport {
                    frame_advantage,
                    ping,
                })
            })
            .boxed(),
        any::<u128>()
            .prop_map(|pong| MessageBody::QualityReply(QualityReply { pong }))
            .boxed(),
        (any::<u128>(), any::<i32>(), any::<u64>())
            .prop_map(|(checksum, f, basis_token)| {
                MessageBody::ChecksumReport(ChecksumReport {
                    checksum,
                    frame: Frame::new(f),
                    basis_token,
                })
            })
            .boxed(),
        Just(MessageBody::KeepAlive).boxed(),
        any::<u32>()
            .prop_map(|round_seq| MessageBody::FloorRequest(FloorRequest { round_seq }))
            .boxed(),
        (any::<u32>(), pvec(any::<i32>().prop_map(Frame::new), 0..8))
            .prop_map(|(round_seq, floors)| {
                MessageBody::FloorReply(FloorReply { round_seq, floors })
            })
            .boxed(),
        (any::<u16>(), any::<i32>().prop_map(Frame::new))
            .prop_map(|(player, frame)| MessageBody::InputRequest(InputRequest { player, frame }))
            .boxed(),
        (
            any::<u16>(),
            pvec(arb_connection_status(), 0..8),
            any::<i32>().prop_map(Frame::new),
            pvec(any::<u8>(), 0..64),
        )
            .prop_map(|(player, peer_connect_status, start_frame, bytes)| {
                let input = Input {
                    peer_connect_status,
                    start_frame,
                    bytes,
                    ..Input::default()
                };
                MessageBody::RelayedInput(RelayedInput { player, input })
            })
            .boxed(),
        any::<bool>()
            .prop_map(|all| MessageBody::Ready(Ready { all }))
            .boxed(),
        any::<u8>()
            .prop_map(|reason| MessageBody::Goodbye(Goodbye { reason }))
            .boxed(),
        (
            pvec(
                (any::<u16>(), any::<u16>())
                    .prop_map(|(handle, generation)| DropTarget { handle, generation }),
                0..4,
            ),
            pvec(any::<u16>(), 0..4),
        )
            .prop_map(|(targets, participants)| {
                MessageBody::DropPrepare(DropPrepare {
                    operation: drop_operation(),
                    targets,
                    participants,
                })
            })
            .boxed(),
        (
            any::<u16>(),
            0_u8..3,
            any::<i32>(),
            any::<i32>(),
            any::<u64>(),
            pvec(
                (any::<u16>(), any::<i32>(), any::<i32>()).prop_map(
                    |(target, available, through)| DropReceipt {
                        target,
                        available_from: Frame::new(available),
                        contiguous_through: Frame::new(through),
                    },
                ),
                0..4,
            ),
        )
            .prop_map(|(participant, stage, exposed, cut, cut_digest, receipts)| {
                let stage = match stage {
                    0 => DropReportStage::Inventory,
                    1 => DropReportStage::Ready,
                    _ => DropReportStage::Committed,
                };
                MessageBody::DropReport(DropReport {
                    operation: drop_operation(),
                    participant,
                    stage,
                    exposed_confirmed: Frame::new(exposed),
                    cut: Frame::new(cut),
                    cut_digest,
                    receipts,
                    history: DropHistory::NONE,
                })
            })
            .boxed(),
        (
            any::<u16>(),
            any::<u16>(),
            any::<i32>(),
            any::<u16>(),
            pvec(any::<u8>(), 0..64),
        )
            .prop_map(|(chunk_index, chunk_count, start, frame_count, bytes)| {
                MessageBody::DropBackfill(DropBackfill {
                    operation: drop_operation(),
                    donor: 0,
                    range_start: Frame::NULL,
                    chunk_index,
                    chunk_count,
                    start_frame: Frame::new(start),
                    frame_count,
                    bytes,
                })
            })
            .boxed(),
        (any::<i32>(), any::<u64>())
            .prop_map(|(cut, cut_digest)| {
                MessageBody::DropCommit(DropCommit {
                    operation: drop_operation(),
                    cut: Frame::new(cut),
                    cut_digest,
                })
            })
            .boxed(),
        (0_u8..7)
            .prop_map(|reason| {
                let reason = match reason {
                    0 => DropAbortReason::Superseded,
                    1 => DropAbortReason::MissingHistory,
                    2 => DropAbortReason::ConflictingHistory,
                    3 => DropAbortReason::ParticipantLost,
                    4 => DropAbortReason::Timeout,
                    5 => DropAbortReason::GenerationChanged,
                    _ => DropAbortReason::ResourceLimit,
                };
                MessageBody::DropAbort(DropAbort {
                    operation: drop_operation(),
                    reason,
                    terminal_epoch: 0,
                    targets: Vec::new(),
                })
            })
            .boxed(),
    ];

    #[cfg(feature = "hot-join")]
    {
        use crate::network::messages::{
            JoinAborted, JoinCommitted, JoinRequest, ReactivateSlot, ReactivateSlotAck,
            StateSnapshot, StateSnapshotAck,
        };
        bodies.push(
            any::<usize>()
                .prop_map(|player_handle| MessageBody::JoinRequest(JoinRequest { player_handle }))
                .boxed(),
        );
        bodies.push(
            (
                any::<i32>(),
                any::<usize>(),
                pvec(any::<u8>(), 0..64),
                pvec(any::<u8>(), 0..32),
                pvec(arb_connection_status(), 0..8),
                proptest::option::of(any::<u128>()),
                pvec(any::<u16>(), 0..8),
            )
                .prop_map(
                    |(
                        f,
                        num_players,
                        state_bytes,
                        bridge_inputs,
                        bridge_statuses,
                        checksum,
                        certified_dropped,
                    )| {
                        MessageBody::StateSnapshot(StateSnapshot {
                            frame: Frame::new(f),
                            num_players,
                            state_bytes,
                            bridge_inputs,
                            bridge_statuses,
                            checksum,
                            certified_dropped,
                            checksum_basis: crate::network::messages::ChecksumBasis::none(),
                        })
                    },
                )
                .boxed(),
        );
        bodies.push(
            any::<i32>()
                .prop_map(|f| {
                    MessageBody::StateSnapshotAck(StateSnapshotAck {
                        frame: Frame::new(f),
                    })
                })
                .boxed(),
        );
        bodies.push(
            (any::<usize>(), any::<i32>())
                .prop_map(|(handle, f)| {
                    MessageBody::ReactivateSlot(ReactivateSlot {
                        handle,
                        frame: Frame::new(f),
                    })
                })
                .boxed(),
        );
        bodies.push(
            (any::<usize>(), any::<i32>(), any::<bool>())
                .prop_map(|(handle, f, concluded)| {
                    MessageBody::ReactivateSlotAck(ReactivateSlotAck {
                        handle,
                        frame: Frame::new(f),
                        concluded,
                    })
                })
                .boxed(),
        );
        bodies.push(
            (any::<usize>(), any::<i32>())
                .prop_map(|(handle, f)| {
                    MessageBody::JoinCommitted(JoinCommitted {
                        handle,
                        frame: Frame::new(f),
                    })
                })
                .boxed(),
        );
        bodies.push(
            (any::<usize>(), any::<i32>())
                .prop_map(|(handle, f)| {
                    MessageBody::JoinAborted(JoinAborted {
                        handle,
                        frame: Frame::new(f),
                    })
                })
                .boxed(),
        );
    }

    (
        any::<u32>().prop_filter("valid connection ID", |id| {
            super::super::is_valid_conn_id(*id)
        }),
        Union::new(bodies),
    )
        .prop_map(|(conn_id, body)| Message {
            header: MessageHeader::new(conn_id),
            body,
        })
}

proptest::proptest! {
    /// The D1 regression artifact: `Message::encoded_len` is arithmetic and
    /// alloc-free, so it can silently drift from the real wire format if a
    /// field width or the codec configuration ever changes. This asserts it
    /// equals the exact serialized byte count for arbitrary messages of every
    /// variant — the property that makes it a trustworthy bandwidth meter.
    #[cfg_attr(miri, ignore)] // arbitrary-message proptest takes ~11 minutes on Windows Miri
    #[test]
    fn encoded_len_matches_exact_wire_bytes(msg in arb_message()) {
        let encoded = encode(&msg).expect("arbitrary message must encode");
        proptest::prop_assert_eq!(
            msg.encoded_len(),
            encoded.len(),
            "encoded_len diverged from wire bytes for {:?}",
            msg
        );
    }

    /// Stream framing is an envelope only: it must preserve the exact
    /// current protocol bytes for every body variant.
    #[cfg_attr(miri, ignore)] // arbitrary-message proptest takes ~8 minutes on Windows Miri
    #[test]
    fn encode_framed_wraps_exact_arbitrary_message_bytes(msg in arb_message()) {
        let payload = encode(&msg).expect("arbitrary message must encode");
        let framed = encode_framed(&msg).expect("bounded arbitrary message must frame");
        let prefix = u32::try_from(payload.len())
            .expect("property payload is tiny")
            .to_le_bytes();

        proptest::prop_assert_eq!(framed.get(..4), Some(prefix.as_slice()));
        proptest::prop_assert_eq!(framed.get(4..), Some(payload.as_slice()));
    }

    /// Arbitrary fragmentation of both the length prefix and payload cannot
    /// change the decoded message or byte-consumption accounting.
    #[cfg_attr(miri, ignore)] // proptest takes ~2 minutes on Windows Miri; every split is unit-tested
    #[test]
    fn frame_decoder_roundtrips_keep_alive_at_arbitrary_split(
        conn_low in 1_u32..=u32::from(u16::MAX),
        split_seed in proptest::prelude::any::<usize>(),
    ) {
        let message = keep_alive(conn_low);
        let framed = encode_framed(&message).expect("keep-alive must frame");
        let split = split_seed % (framed.len() + 1);
        let mut decoder = FrameDecoder::new();

        let (first, first_consumed) = decoder
            .push(&framed[..split])
            .expect("first fragment must decode or buffer");
        let (second, second_consumed) = decoder
            .push(&framed[split..])
            .expect("second fragment must complete or be empty");

        proptest::prop_assert_eq!(first_consumed, split);
        proptest::prop_assert_eq!(second_consumed, framed.len() - split);
        proptest::prop_assert_eq!(first.or(second), Some(message));
        proptest::prop_assert_eq!(decoder.finish(), Ok(()));
    }

    /// A single read may contain many complete frames, but each `push`
    /// yields exactly one and reports the suffix boundary without buffering
    /// an unbounded decoded-message queue.
    #[cfg_attr(miri, ignore)] // proptest takes ~4 minutes on Windows Miri; deterministic coverage remains
    #[test]
    fn frame_decoder_preserves_arbitrary_concatenated_frame_order(
        conn_lows in proptest::collection::vec(1_u32..=u32::from(u16::MAX), 0..32),
    ) {
        let messages: Vec<_> = conn_lows.into_iter().map(keep_alive).collect();
        let mut stream = Vec::new();
        for message in &messages {
            stream.extend_from_slice(
                &encode_framed(message).expect("keep-alive must frame")
            );
        }
        let mut decoder = FrameDecoder::new();

        let decoded = drain_framed(&mut decoder, &stream)
            .expect("concatenated valid frames must decode");

        proptest::prop_assert_eq!(decoded, messages);
        proptest::prop_assert_eq!(decoder.finish(), Ok(()));
    }
}

/// Documents why D1 was a real defect: the old accounting charged
/// `std::mem::size_of_val(&msg)` — the constant in-memory `Message` size,
/// which is identical for a bare `KeepAlive` and a fully-loaded `Input`
/// because `Vec` payloads live on the heap. Wire size differs by hundreds of
/// bytes; `encoded_len` reports the truth.
#[test]
fn size_of_val_is_constant_while_wire_size_is_not_d1() {
    let tiny = Message {
        header: MessageHeader::new(0),
        body: MessageBody::KeepAlive,
    };
    let heavy = Message {
        header: MessageHeader::new(0),
        body: MessageBody::Input(Input {
            fingerprint: None,
            peer_connect_status: vec![ConnectionStatus::default(); 16],
            start_frame: Frame::new(10_000),
            ack_frame: Frame::new(9_999),
            blank_reference: false,
            bytes: vec![0xAB; 128],
        }),
    };

    // The old metric: identical for both, regardless of payload.
    assert_eq!(
        std::mem::size_of_val(&tiny),
        std::mem::size_of_val(&heavy),
        "in-memory size is payload-independent — the D1 fiction"
    );

    // The truth: wire footprints differ by hundreds of bytes, and
    // `encoded_len` matches the serialized length exactly for each.
    assert_eq!(tiny.encoded_len(), encode(&tiny).unwrap().len());
    assert_eq!(heavy.encoded_len(), encode(&heavy).unwrap().len());
    let heavy_len = heavy.encoded_len();
    let tiny_len = tiny.encoded_len();
    assert!(
        heavy_len > tiny_len + 200,
        "loaded Input must dwarf KeepAlive on the wire"
    );
}

#[test]
fn decode_message_roundtrips_input_without_generic_vec_decode() {
    let original = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::Input(Input {
            fingerprint: None,
            peer_connect_status: vec![
                ConnectionStatus {
                    disconnected: false,
                    last_frame: Frame::new(10),
                    epoch: 0,
                },
                ConnectionStatus {
                    disconnected: true,
                    last_frame: Frame::new(20),
                    epoch: 0,
                },
            ],
            start_frame: Frame::new(100),
            ack_frame: Frame::new(50),
            blank_reference: true,
            bytes: vec![1, 2, 3, 4, 5],
        }),
    };
    let bytes = encode(&original).unwrap();

    let (decoded, consumed) = decode_message(&bytes).unwrap();

    assert_eq!(decoded, original);
    assert_eq!(consumed, bytes.len());
}

/// The packet of an `Input` with start frame 100 and ack frame 50, up to its first list.
fn input_prefix() -> Vec<u8> {
    let mut bytes = wire_prefix(0xABCD, 2);
    bytes.extend_from_slice(&100_i32.to_le_bytes()); // start_frame
    bytes.extend_from_slice(&50_i32.to_le_bytes()); // ack_frame
    bytes.push(0); // blank_reference
    bytes
}

fn decode_error(bytes: &[u8]) -> String {
    decode_message(bytes).unwrap_err().to_string()
}

fn input_message(ack_frame: Frame, peer_connect_status: Vec<ConnectionStatus>) -> Message {
    Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::Input(Input {
            peer_connect_status,
            ack_frame,
            ..Input::default()
        }),
    }
}

/// A hostile length is refused before memory is reserved for it, and each length has one encoding.
#[test]
fn decode_message_bounds_the_input_lengths() {
    let five_gib = [0xFF, 0xFF, 0xFF, 0xFF, 0x13];
    for (lengths, expected) in [
        (&five_gib[..], "exceeds the u16 player domain"),
        // 65,536 statuses, one more than a session can have.
        (&[0x80, 0x80, 0x04], "exceeds the u16 player domain"),
        (&[0xFF, 0xFF, 0x03], "exceeds the 0 remaining byte(s)"),
        (&[0x01], "exceeds the 0 remaining byte(s)"),
        (&[0x80, 0x00], "peer_connect_status.len is padded"),
        (&[0x80; 5], "peer_connect_status.len is too long"),
        (&[0x80], "truncated input.peer_connect_status.len"),
        // No statuses, then the length of the inputs.
        (
            &[0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x13],
            "truncated input.bytes",
        ),
        (&[0x00, 0x01], "truncated input.bytes"),
        (&[0x00, 0x81, 0x00], "input.bytes.len is padded"),
        (
            &[0x00, 0x80, 0x80, 0x80, 0x80, 0x80],
            "input.bytes.len is too long",
        ),
        (&[0x00], "truncated input.bytes.len"),
    ] {
        let mut bytes = input_prefix();
        bytes.extend_from_slice(lengths);
        let error = decode_error(&bytes);
        assert!(error.ends_with(expected), "{lengths:02x?}: {error}");
    }
}

/// The inputs' length takes one byte per started group of seven bits.
#[test]
fn input_lengths_roundtrip_at_every_size_boundary() {
    let sizes = [(0, 1), (127, 1), (128, 2), (16_383, 2), (16_384, 3)];
    let count = if cfg!(miri) { 3 } else { sizes.len() }; // 16 KiB takes over a minute under Miri
    for &(len, length_bytes) in sizes.iter().take(count) {
        let message = Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::Input(Input {
                bytes: vec![0xA5; len],
                ..Input::default()
            }),
        };
        let bytes = encode(&message).unwrap();
        assert_eq!(bytes.len(), 19 + length_bytes + len);
        assert_eq!(bytes.len(), message.encoded_len());
        assert_eq!(decode_message(&bytes), Ok((message, bytes.len())));
    }
}

/// Every status survives, whatever the ack frame, and takes one byte exactly when its epoch is 0
/// and its frame is 32 below to 31 above the ack frame.
#[test]
fn input_statuses_roundtrip_in_one_byte_or_in_full() {
    let step = if cfg!(miri) { 17 } else { 1 }; // every distance takes 4 minutes on Windows Miri
    let near = |ack: i32| {
        (-34..=34)
            .step_by(step)
            .filter_map(move |distance| ack.checked_add(distance))
    };
    for ack in [-1, 0, 20, 50, 1_000_000, i32::MAX - 31, i32::MAX] {
        for frame in near(ack)
            .chain([-1, 0, i32::MAX])
            .filter(|&frame| frame >= -1)
        {
            for disconnected in [false, true] {
                for epoch in [0, 1, u16::MAX] {
                    let status = ConnectionStatus {
                        disconnected,
                        last_frame: Frame::new(frame),
                        epoch,
                    };
                    let message = input_message(Frame::new(ack), vec![status; 3]);
                    let bytes = encode(&message).unwrap();
                    let distance = i64::from(frame) - i64::from(ack);
                    let short = epoch == 0 && (-32..=31).contains(&distance);
                    let width = if short { 1 } else { 8 };
                    assert_eq!(bytes.len(), 20 + 3 * width, "{status} at ack {ack}");
                    assert_eq!(bytes.len(), message.encoded_len());
                    assert_eq!(decode_message(&bytes), Ok((message, bytes.len())));
                }
            }
        }
    }
}

/// A host has no ack frame for its spectators, so their statuses count from the start frame.
#[test]
fn input_statuses_without_an_ack_frame_count_from_the_start_frame() {
    for start in [0, 31, 1_000, 1_000_000] {
        let status = |distance: i32| ConnectionStatus {
            last_frame: Frame::new(start + distance),
            ..ConnectionStatus::default()
        };
        let message = Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::Input(Input {
                peer_connect_status: vec![status(0), status(31), status(32)],
                start_frame: Frame::new(start),
                ack_frame: Frame::NULL,
                ..Input::default()
            }),
        };
        let bytes = encode(&message).unwrap();
        assert_eq!(bytes.len(), 20 + 1 + 1 + 8, "start {start}");
        assert_eq!(bytes.len(), message.encoded_len());
        assert_eq!(decode_message(&bytes), Ok((message, bytes.len())));
    }
}

#[test]
fn decode_message_rejects_malformed_input_statuses() {
    let ack_at = |ack: i32, status: &[u8]| {
        let mut bytes = wire_prefix(0xABCD, 2);
        bytes.extend_from_slice(&0_i32.to_le_bytes()); // start_frame
        bytes.extend_from_slice(&ack.to_le_bytes()); // ack_frame
        bytes.extend_from_slice(&[0, 1]); // blank_reference, one status
        bytes.extend_from_slice(status);
        bytes.push(0); // no inputs
        bytes
    };
    let full = |disconnected: u8, frame: i32, epoch: u16| {
        let mut status = vec![0x80, disconnected];
        status.extend_from_slice(&frame.to_le_bytes());
        status.extend_from_slice(&epoch.to_le_bytes());
        status
    };
    assert!(decode_message(&ack_at(50, &[32])).is_ok());
    assert!(decode_message(&ack_at(50, &full(0, 100, 0))).is_ok());
    for (ack, status, expected) in [
        // One below the null frame, one past the last frame, and an ack frame below both.
        (0, vec![30], "invalid frame"),
        (i32::MAX, vec![33], "invalid frame"),
        (i32::MIN, vec![0], "invalid frame"),
        (50, vec![0x81], "invalid marker 0x81"),
        (50, vec![0xFF], "invalid marker 0xff"),
        (50, full(0, 50, 0), "padded"),
        (50, full(0, -2, 1), "invalid negative frame -2"),
        (50, full(2, 100, 0), "invalid boolean value 2"),
    ] {
        let error = decode_error(&ack_at(ack, &status));
        assert!(error.contains(expected), "{status:02x?} at {ack}: {error}");
    }
}

/// `Input` has one byte of flags. Four bytes of fingerprint follow only if their flag is set, and
/// then four more for the players' first frames (#1260).
#[test]
fn decode_message_reads_the_input_flags_and_refuses_unknown_ones() {
    let packet = |flags: u8, fingerprint: &[u8]| {
        let mut bytes = input_prefix();
        bytes.pop();
        bytes.push(flags);
        bytes.extend_from_slice(fingerprint);
        bytes.extend_from_slice(&[0, 0]); // both lengths
        bytes
    };

    for flags in (4..=u8::MAX).filter(|flags| !matches!(flags, 6 | 7)) {
        let error = decode_error(&packet(flags, &[1, 2, 3, 4, 5, 6, 7, 8]));
        assert!(error.contains("input.flags"), "{flags:#x}: {error}");
    }
    for (flags, blank, fingerprint) in [
        (0, false, None),
        (1, true, None),
        (2, false, Some((0x0403_0201, 0))),
        (3, true, Some((0x0403_0201, 0))),
        (6, false, Some((0x0403_0201, 0x0807_0605))),
        (7, true, Some((0x0403_0201, 0x0807_0605))),
    ] {
        let extra: &[u8] = match fingerprint {
            None => &[],
            Some((_, 0)) => &[1, 2, 3, 4],
            Some(_) => &[1, 2, 3, 4, 5, 6, 7, 8],
        };
        let fingerprint = fingerprint.map(|(sum, starts)| Claim { sum, starts });
        let bytes = packet(flags, extra);
        let (decoded, consumed) = decode_message(&bytes).expect("known flags decode");
        assert_eq!(consumed, bytes.len());
        assert_eq!(encode(&decoded).unwrap(), bytes);
        let MessageBody::Input(input) = decoded.body else {
            panic!("not an input");
        };
        assert_eq!(
            (input.blank_reference, input.fingerprint),
            (blank, fingerprint)
        );
    }
    for (flags, extra) in [(2, 1), (6, 4), (6, 7)] {
        let cut = packet(flags, &vec![1; extra]);
        assert!(decode_message(&cut).is_err(), "a cut fingerprint");
    }
    // Zero has a shorter form, and each message has only one.
    let error = decode_error(&packet(6, &[1, 2, 3, 4, 0, 0, 0, 0]));
    assert!(error.contains("input.fingerprint.starts"), "{error}");
}

#[test]
fn decode_message_allows_null_connection_status_and_floor_frames() {
    let messages = [
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::Input(Input {
                peer_connect_status: vec![ConnectionStatus::default()],
                ..Input::default()
            }),
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::FloorReply(FloorReply {
                round_seq: 1,
                floors: vec![Frame::NULL],
            }),
        },
    ];

    for message in messages {
        let bytes = encode(&message).unwrap();
        let result = decode_message(&bytes);
        assert_eq!(result, Ok((message, bytes.len())));
    }
}

#[test]
fn decode_message_accepts_maximum_frame_for_all_d12_fields() {
    let maximum = Frame::new(i32::MAX);
    let messages = [
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::Input(Input {
                peer_connect_status: vec![ConnectionStatus {
                    disconnected: false,
                    last_frame: maximum,
                    epoch: 0,
                }],
                ..Input::default()
            }),
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::FloorReply(FloorReply {
                round_seq: 1,
                floors: vec![maximum],
            }),
        },
        Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::ChecksumReport(ChecksumReport {
                checksum: 7,
                frame: maximum,
                basis_token: u64::MAX,
            }),
        },
    ];

    for message in messages {
        let bytes = encode(&message).unwrap();
        assert_eq!(decode_message(&bytes), Ok((message, bytes.len())));
    }
}

#[test]
fn decode_message_rejects_negative_floor_reply_frame() {
    let message = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::FloorReply(FloorReply {
            round_seq: 1,
            floors: vec![Frame::new(5)],
        }),
    };
    let mut bytes = encode(&message).unwrap();
    // header (8) + tag (1) + round sequence (4) + floors length (8)
    bytes[21..25].copy_from_slice(&(-2_i32).to_le_bytes());

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

#[test]
fn decode_message_rejects_negative_checksum_frame() {
    for frame in [Frame::NULL, Frame::new(-2)] {
        let message = Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::ChecksumReport(ChecksumReport {
                checksum: 7,
                frame,
                basis_token: 0,
            }),
        };
        let bytes = encode(&message).unwrap();

        let result = decode_message(&bytes);

        assert!(matches!(result, Err(CodecError::DecodeError { .. })));
    }
}

#[test]
fn take_bytes_rejects_offset_overflow_and_preserves_cursor() {
    let bytes = [0_u8];
    let mut cursor = usize::MAX;

    let result = take_bytes(&bytes, &mut cursor, 1, "overflowing.field");

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
    assert_eq!(cursor, usize::MAX);
}

#[test]
fn decode_message_rejects_trailing_bytes() {
    let original = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::KeepAlive,
    };
    let mut bytes = encode(&original).unwrap();
    bytes.push(0);

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

#[test]
fn test_encode_into_buffer() {
    let value: u32 = 42;
    let mut buffer = [0u8; 64];
    let len = encode_into(&value, &mut buffer).unwrap();
    assert!(len > 0);
    assert!(len <= 64);

    // Verify we can decode from the same buffer
    let (decoded, _): (u32, _) = decode(&buffer[..len]).unwrap();
    assert_eq!(value, decoded);
}

#[test]
fn test_encode_into_buffer_too_small() {
    let value: u64 = 0x1234_5678_9ABC_DEF0;
    let mut buffer = [0u8; 1]; // Too small for a u64
    let result = encode_into(&value, &mut buffer);
    assert!(matches!(
        result,
        Err(CodecError::BufferTooSmall { .. }) | Err(CodecError::EncodeError { .. })
    ));
}

#[test]
fn test_encode_append() {
    let mut buffer = Vec::new();
    let len1 = encode_append(&42u32, &mut buffer).unwrap();
    let len2 = encode_append(&"test", &mut buffer).unwrap();
    assert_eq!(buffer.len(), len1 + len2);
}

#[test]
fn test_decode_value_convenience() {
    let original: u32 = 42;
    let bytes = encode(&original).unwrap();
    let decoded: u32 = decode_value(&bytes).unwrap();
    assert_eq!(original, decoded);
}

#[test]
fn test_decode_invalid_data() {
    let invalid_bytes = [0xFF, 0xFF, 0xFF];
    let result: CodecResult<(u64, _)> = decode(&invalid_bytes);
    assert!(result.is_err());
}

#[test]
fn test_codec_error_display() {
    let err = CodecError::EncodeError {
        message: "test error".to_string(),
        operation: CodecOperation::Encode,
    };
    assert!(err.to_string().contains("encoding failed"));
    assert!(err.to_string().contains("encoding"));

    let err = CodecError::DecodeError {
        message: "test error".to_string(),
        operation: CodecOperation::Decode,
    };
    assert!(err.to_string().contains("decoding failed"));
    assert!(err.to_string().contains("decoding"));

    let err = CodecError::BufferTooSmall {
        required: 100,
        provided: 10,
    };
    let msg = err.to_string();
    assert!(msg.contains("buffer too small"));
    assert!(msg.contains("100"));
    assert!(msg.contains("10"));
}

#[test]
fn test_codec_operation_display() {
    assert!(format!("{}", CodecOperation::Encode).contains("encoding"));
    assert!(format!("{}", CodecOperation::Decode).contains("decoding"));
    assert!(format!("{}", CodecOperation::EncodeMessage).contains("network message"));
    assert!(format!("{}", CodecOperation::DecodeMessage).contains("network message"));
    assert!(format!("{}", CodecOperation::EncodeIntoBuffer).contains("buffer"));
    assert!(format!("{}", CodecOperation::AppendToBuffer).contains("buffer"));
}

#[test]
fn test_codec_error_helper_methods() {
    let encode_err = CodecError::encode("test", CodecOperation::Encode);
    assert!(matches!(encode_err, CodecError::EncodeError { .. }));

    let decode_err = CodecError::decode("test", CodecOperation::Decode);
    assert!(matches!(decode_err, CodecError::DecodeError { .. }));
}

#[test]
fn test_codec_error_equality() {
    let err1 = CodecError::encode("test", CodecOperation::Encode);
    let err2 = CodecError::encode("test", CodecOperation::Encode);
    let err3 = CodecError::encode("different", CodecOperation::Encode);
    let err4 = CodecError::encode("test", CodecOperation::EncodeMessage);

    assert_eq!(err1, err2);
    assert_ne!(err1, err3);
    assert_ne!(err1, err4);
}

#[test]
fn test_codec_operation_is_copy() {
    let op = CodecOperation::Encode;
    let op2 = op;
    assert_eq!(op, op2);
}

#[test]
fn test_encoding_is_deterministic() {
    let msg = Message {
        header: MessageHeader::new(0x1234),
        body: MessageBody::KeepAlive,
    };
    let bytes1 = encode(&msg).unwrap();
    let bytes2 = encode(&msg).unwrap();
    assert_eq!(
        bytes1, bytes2,
        "Encoding must be deterministic for rollback networking"
    );
}

#[test]
fn test_encode_into_message() {
    let msg = Message {
        header: MessageHeader::new(0x1234),
        body: MessageBody::KeepAlive,
    };
    let mut buffer = [0u8; 256];
    let len = encode_into(&msg, &mut buffer).unwrap();

    let (decoded, _) = decode_message(&buffer[..len]).unwrap();
    assert_eq!(msg, decoded);
}

pub(super) fn assert_wire_golden_suite(
    wire_version: u8,
    fixtures: Vec<(&'static str, Message)>,
    expected: fn(&MessageBody) -> &'static [u8],
) {
    use crate::metrics::MessageKind;

    assert_eq!(wire_version, crate::PROTOCOL_VERSION);
    assert_eq!(fixtures.len(), MessageKind::COUNT);
    let mut seen_kinds = [false; MessageKind::COUNT];
    for (variant, message) in fixtures {
        let kind = message.kind();
        let kind_index = MessageKind::ALL
            .iter()
            .position(|candidate| *candidate == kind)
            .expect("message kind must belong to MessageKind::ALL");
        let seen = seen_kinds
            .get_mut(kind_index)
            .expect("message kind index must be in bounds");
        assert!(!*seen, "duplicate fixture for {kind:?}");
        *seen = true;

        let expected_bytes = expected(&message.body);
        let encoded = encode(&message).expect("fixture must encode");
        assert_eq!(encoded, expected_bytes, "encoded bytes for {variant}");
        assert_eq!(
            message.encoded_len(),
            expected_bytes.len(),
            "encoded length for {variant}"
        );
        if !matches!(
            &message.body,
            MessageBody::JoinRequest(_)
                | MessageBody::StateSnapshot(_)
                | MessageBody::StateSnapshotAck(_)
                | MessageBody::ReactivateSlot(_)
                | MessageBody::ReactivateSlotAck(_)
                | MessageBody::JoinCommitted(_)
                | MessageBody::JoinAborted(_)
        ) || cfg!(feature = "hot-join")
        {
            let (manual, consumed) =
                decode_message(expected_bytes).expect("enabled fixture must manually decode");
            assert_eq!(manual, message, "manual decode for {variant}");
            assert_eq!(
                consumed,
                expected_bytes.len(),
                "consumed bytes for {variant}"
            );
        }
    }
    assert!(seen_kinds.into_iter().all(std::convert::identity));
}

/// The simulation lies with this helper, so it must change what it says and nothing else.
#[test]
fn mutate_input_frame_changes_one_frame_or_the_reference_of_all() {
    const BLANK: [u8; 2] = [0; 2];
    // The frame to change, whether the packet has a blank reference, which of the inputs of frames
    // 10 to 12 change, and what the function returns. Frame 9 is the reference of all three.
    for (frame, blank_reference, changed, returned) in [
        (8, false, 0..0, false),
        (9, false, 0..3, false),
        (9, true, 0..0, false),
        (10, false, 0..1, true),
        (12, true, 2..3, true),
        (13, false, 0..0, false),
    ] {
        let mut inputs: Vec<Vec<u8>> = vec![vec![1, 2], vec![3, 4], vec![5, 6]];
        let mut message = Message {
            header: MessageHeader::new(1),
            body: MessageBody::Input(Input {
                start_frame: Frame::new(10),
                blank_reference,
                bytes: crate::network::compression::try_encode(&BLANK, inputs.iter()).unwrap(),
                ..Input::default()
            }),
        };
        let result =
            crate::__internal::mutate_input_frame(&mut message, 2, Frame::new(frame), 0x80);
        assert_eq!(result, returned, "frame {frame}, blank: {blank_reference}");
        for input in &mut inputs[changed] {
            input[0] ^= 0x80;
        }
        let MessageBody::Input(input) = message.body else {
            panic!("the kind of the message changed");
        };
        let decoded = crate::network::compression::decode(&BLANK, &input.bytes).unwrap();
        assert_eq!(decoded, inputs, "frame {frame}, blank: {blank_reference}");
    }
}
