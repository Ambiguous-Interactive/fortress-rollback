//! Hot-join codec tests.
//!
//! Moved out of `network/codec.rs` as a behavior-preserving module split
//! (#593). The module path is unchanged.

use super::*;
use crate::network::messages::{
    JoinAborted, JoinCommitted, JoinRequest, Message, MessageBody, MessageHeader, ReactivateSlot,
    ReactivateSlotAck, StateSnapshot, StateSnapshotAck,
};

fn wire_prefix(conn_id: u32, variant: u32) -> Vec<u8> {
    let mut bytes = encode(&MessageHeader::new(conn_id)).unwrap();
    bytes.extend_from_slice(&variant.to_le_bytes());
    bytes
}

fn roundtrip(original: Message) {
    let bytes = encode(&original).unwrap();
    // The generic bincode decode is the authority for the wire format; the manual
    // bounded decoder must agree with it byte-for-byte.
    let generic: Message = decode_value(&bytes).unwrap();
    let (manual, consumed) = decode_message(&bytes).unwrap();

    assert_eq!(generic, original, "generic bincode decode must roundtrip");
    assert_eq!(manual, original, "manual bounded decode must roundtrip");
    assert_eq!(
        consumed,
        bytes.len(),
        "manual decode must consume all bytes"
    );
}

#[test]
fn decode_message_roundtrips_join_request() {
    roundtrip(Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::JoinRequest(JoinRequest { player_handle: 3 }),
    });
}

#[test]
fn decode_message_roundtrips_state_snapshot_with_checksum() {
    roundtrip(Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::StateSnapshot(StateSnapshot {
            frame: Frame::new(42),
            num_players: 4,
            state_bytes: vec![0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0x02],
            bridge_inputs: Vec::new(),
            bridge_statuses: Vec::new(),
            checksum: Some(0x0102_0304_0506_0708_090A_0B0C_0D0E_0F10),
            certified_dropped: Vec::new(),
            checksum_basis: crate::network::messages::ChecksumBasis::none(),
        }),
    });
}

/// The N-peer serve shape: a snapshot carrying non-empty bridge inputs
/// (the confirmed inputs at `S` for all slots) AND per-slot connection
/// statuses must roundtrip through the manual bounded decoder
/// byte-for-byte.
#[test]
fn decode_message_roundtrips_state_snapshot_with_bridge_inputs() {
    roundtrip(Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::StateSnapshot(StateSnapshot {
            frame: Frame::new(42),
            num_players: 3,
            state_bytes: vec![0xDE, 0xAD, 0xBE, 0xEF],
            bridge_inputs: vec![0x11, 0x22, 0x33],
            bridge_statuses: vec![
                ConnectionStatus {
                    disconnected: false,
                    last_frame: Frame::new(42),
                    epoch: 0,
                },
                ConnectionStatus {
                    disconnected: true,
                    last_frame: Frame::new(17),
                    epoch: 0,
                },
                ConnectionStatus {
                    disconnected: true,
                    last_frame: Frame::NULL,
                    epoch: 0,
                },
            ],
            checksum: Some(0x0102_0304_0506_0708_090A_0B0C_0D0E_0F10),
            certified_dropped: vec![1, 3],
            checksum_basis: crate::network::messages::ChecksumBasis {
                base: 30,
                floor: Frame::NULL,
                events: vec![(Frame::new(70), 1)],
            },
        }),
    });
}

#[test]
fn state_snapshot_checksum_basis_rejects_noncanonical_events() {
    let message = |basis| Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::StateSnapshot(StateSnapshot {
            frame: Frame::new(10),
            num_players: 2,
            state_bytes: Vec::new(),
            bridge_inputs: Vec::new(),
            bridge_statuses: Vec::new(),
            checksum: None,
            certified_dropped: Vec::new(),
            checksum_basis: basis,
        }),
    };
    let invalid = [
        crate::network::messages::ChecksumBasis {
            base: 0,
            floor: Frame::NULL,
            events: vec![(Frame::new(2), 1), (Frame::new(2), 1)],
        },
        crate::network::messages::ChecksumBasis {
            base: 0,
            floor: Frame::NULL,
            events: vec![(Frame::new(3), 1), (Frame::new(2), 2)],
        },
        crate::network::messages::ChecksumBasis {
            base: 0,
            floor: Frame::new(4),
            events: vec![(Frame::new(4), 1)],
        },
        crate::network::messages::ChecksumBasis {
            base: 0,
            floor: Frame::NULL,
            events: vec![(Frame::new(2), 1), (Frame::new(6), 1)],
        },
        crate::network::messages::ChecksumBasis {
            base: 0,
            floor: Frame::NULL,
            events: vec![(Frame::new(-2), 1)],
        },
    ];
    for basis in invalid {
        let bytes = encode(&message(basis)).unwrap();
        assert!(
            decode_message(&bytes).is_err(),
            "non-canonical checksum basis must reject at decode"
        );
    }

    // Slot zero is a valid player handle, not a zero multiplicity.
    let canonical = message(crate::network::messages::ChecksumBasis {
        base: 0,
        floor: Frame::NULL,
        events: vec![(Frame::new(2), 0)],
    });
    roundtrip(canonical);
}

#[cfg(feature = "hot-join")]
#[test]
fn decode_message_rejects_handles_and_counts_outside_the_u16_domain() {
    let huge = u64::MAX.to_le_bytes();
    for variant in [10_u32, 13, 14, 15, 16] {
        let mut bytes = wire_prefix(1, variant);
        bytes.extend_from_slice(&huge);
        if variant != 10 {
            bytes.extend_from_slice(&0_i32.to_le_bytes());
        }
        let error = decode_message(&bytes)
            .expect_err("an oversized hot-join handle must reject on every target");
        assert!(
            error.to_string().contains("u16 player domain"),
            "variant {variant} rejection: {error}"
        );
    }

    // StateSnapshot: header (8) + variant (4) + frame (4), then num_players.
    let snapshot = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::StateSnapshot(StateSnapshot {
            frame: Frame::new(4),
            num_players: 2,
            state_bytes: Vec::new(),
            bridge_inputs: Vec::new(),
            bridge_statuses: Vec::new(),
            checksum: None,
            certified_dropped: Vec::new(),
            checksum_basis: crate::network::messages::ChecksumBasis::none(),
        }),
    };
    let mut bytes = encode(&snapshot).unwrap();
    bytes[16..24].copy_from_slice(&huge);
    let error = decode_message(&bytes)
        .expect_err("an oversized snapshot player count must reject on every target");
    assert!(error.to_string().contains("u16 player domain"));

    // The highest value in the domain remains accepted.
    let mut boundary = wire_prefix(1, 10);
    boundary.extend_from_slice(&u64::from(u16::MAX).to_le_bytes());
    let (message, consumed) = decode_message(&boundary).expect("u16::MAX handle accepts");
    assert_eq!(consumed, boundary.len());
    assert!(matches!(
        message.body,
        MessageBody::JoinRequest(JoinRequest { player_handle })
            if player_handle == usize::from(u16::MAX)
    ));
}

#[test]
fn state_snapshot_checksum_basis_event_cap_is_exact() {
    let events = |count: usize| {
        (0..count)
            .map(|index| {
                (
                    Frame::new(i32::try_from(index).expect("fits")),
                    u32::try_from(index).expect("fits"),
                )
            })
            .collect::<Vec<_>>()
    };
    let snapshot = |events| StateSnapshot {
        frame: Frame::new(10),
        num_players: 2,
        state_bytes: Vec::new(),
        bridge_inputs: Vec::new(),
        bridge_statuses: Vec::new(),
        checksum: None,
        certified_dropped: Vec::new(),
        checksum_basis: crate::network::messages::ChecksumBasis {
            base: 0,
            floor: Frame::NULL,
            events,
        },
    };

    for count in [
        crate::network::messages::MAX_CHECKSUM_BASIS_EVENTS,
        crate::network::messages::MAX_CHECKSUM_BASIS_EVENTS + 1,
    ] {
        let message = Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::StateSnapshot(snapshot(events(count))),
        };
        let bytes = encode(&message).unwrap();
        let result = decode_message(&bytes);
        if count == crate::network::messages::MAX_CHECKSUM_BASIS_EVENTS {
            assert_eq!(result, Ok((message, bytes.len())));
        } else {
            let error = result.expect_err("over-cap basis must reject");
            assert!(
                error.to_string().contains("above the"),
                "over-cap rejection names the event cap: {error}"
            );
        }
    }
}

#[test]
fn state_snapshot_checksum_basis_slot_domain_is_exact() {
    let snapshot = |slot: u32| StateSnapshot {
        frame: Frame::new(10),
        num_players: 2,
        state_bytes: Vec::new(),
        bridge_inputs: Vec::new(),
        bridge_statuses: Vec::new(),
        checksum: None,
        certified_dropped: Vec::new(),
        checksum_basis: crate::network::messages::ChecksumBasis {
            base: 0,
            floor: Frame::NULL,
            events: vec![(Frame::new(1), slot)],
        },
    };
    let max_slot = u32::from(u16::MAX);

    let message = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::StateSnapshot(snapshot(max_slot)),
    };
    let bytes = encode(&message).expect("encode a boundary slot");
    assert_eq!(
        decode_message(&bytes),
        Ok((message, bytes.len())),
        "u16::MAX is inside the u16 player domain and must decode"
    );

    let over = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::StateSnapshot(snapshot(max_slot + 1)),
    };
    let bytes = encode(&over).expect("encode an out-of-domain slot");
    let error = decode_message(&bytes).expect_err("slot above u16::MAX must reject");
    assert!(
        error.to_string().contains("u16 player domain"),
        "out-of-domain rejection names the player domain: {error}"
    );
}

#[test]
fn decode_message_roundtrips_state_snapshot_without_checksum() {
    roundtrip(Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::StateSnapshot(StateSnapshot {
            frame: Frame::new(7),
            num_players: 2,
            state_bytes: vec![1, 2, 3, 4, 5],
            bridge_inputs: Vec::new(),
            bridge_statuses: Vec::new(),
            checksum: None,
            certified_dropped: Vec::new(),
            checksum_basis: crate::network::messages::ChecksumBasis::none(),
        }),
    });
}

#[test]
fn decode_message_roundtrips_state_snapshot_empty_state_bytes() {
    roundtrip(Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::StateSnapshot(StateSnapshot {
            frame: Frame::new(0),
            num_players: 1,
            state_bytes: Vec::new(),
            bridge_inputs: Vec::new(),
            bridge_statuses: Vec::new(),
            checksum: None,
            certified_dropped: Vec::new(),
            checksum_basis: crate::network::messages::ChecksumBasis::none(),
        }),
    });
}

#[test]
fn decode_message_roundtrips_state_snapshot_ack() {
    roundtrip(Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::StateSnapshotAck(StateSnapshotAck {
            frame: Frame::new(99),
        }),
    });
}

/// Hand-crafts a `StateSnapshot` wire buffer whose `state_bytes` length prefix
/// claims `u64::MAX` while the buffer holds no payload. The bounded decoder must
/// reject this via `ensure_length_within_remaining` *before* reserving, never
/// panicking or attempting a giant allocation. Mirrors
/// `decode_message_rejects_input_bytes_length_that_exceeds_packet_bytes`.
#[test]
fn decode_message_rejects_state_bytes_length_that_exceeds_packet_bytes() {
    let mut bytes = wire_prefix(0xABCD, 11);
    bytes.extend_from_slice(&0_i32.to_le_bytes()); // frame
    bytes.extend_from_slice(&2_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&u64::MAX.to_le_bytes()); // state_bytes len (absurd)

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A `state_bytes` length that fits in `usize` but exceeds the remaining bytes
/// (claims 100 bytes when only a few remain) must also be rejected before reserve.
#[test]
fn decode_message_rejects_state_bytes_length_larger_than_remaining() {
    let mut bytes = wire_prefix(0xABCD, 11);
    bytes.extend_from_slice(&0_i32.to_le_bytes()); // frame
    bytes.extend_from_slice(&2_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&100_u64.to_le_bytes()); // state_bytes len
    bytes.extend_from_slice(&[0xAA, 0xBB]); // only 2 bytes of payload present

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A `checksum` option tag other than 0/1 is invalid under bincode's encoding.
#[test]
fn decode_message_rejects_invalid_checksum_option_tag() {
    let mut bytes = wire_prefix(0xABCD, 11);
    bytes.extend_from_slice(&0_i32.to_le_bytes()); // frame
    bytes.extend_from_slice(&1_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // state_bytes len = 0
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // bridge_inputs len = 0
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // bridge_statuses len = 0
    bytes.push(2); // invalid option tag (only 0 or 1 valid)

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// Hand-crafts a `StateSnapshot` wire buffer whose `bridge_inputs` length
/// prefix claims `u64::MAX` while the buffer holds no payload. The bounded
/// decoder must reject this via `ensure_length_within_remaining` *before*
/// reserving, never panicking or attempting a giant allocation. Mirrors
/// `decode_message_rejects_state_bytes_length_that_exceeds_packet_bytes`.
#[test]
fn decode_message_rejects_bridge_inputs_length_that_exceeds_packet_bytes() {
    let mut bytes = wire_prefix(0xABCD, 11);
    bytes.extend_from_slice(&0_i32.to_le_bytes()); // frame
    bytes.extend_from_slice(&2_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // state_bytes len = 0
    bytes.extend_from_slice(&u64::MAX.to_le_bytes()); // bridge_inputs len (absurd)

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A `bridge_inputs` length that fits in `usize` but exceeds the remaining
/// bytes (claims 100 bytes when only a few remain) must also be rejected
/// before reserve.
#[test]
fn decode_message_rejects_bridge_inputs_length_larger_than_remaining() {
    let mut bytes = wire_prefix(0xABCD, 11);
    bytes.extend_from_slice(&0_i32.to_le_bytes()); // frame
    bytes.extend_from_slice(&2_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // state_bytes len = 0
    bytes.extend_from_slice(&100_u64.to_le_bytes()); // bridge_inputs len
    bytes.extend_from_slice(&[0xAA, 0xBB]); // only 2 bytes of payload present

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A snapshot buffer truncated mid-`bridge_inputs` payload (the length
/// prefix itself missing) must be rejected, never read out of bounds.
#[test]
fn decode_message_rejects_snapshot_truncated_before_bridge_inputs() {
    let mut bytes = wire_prefix(0xABCD, 11);
    bytes.extend_from_slice(&0_i32.to_le_bytes()); // frame
    bytes.extend_from_slice(&2_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // state_bytes len = 0
                                                   // bridge_inputs length prefix omitted entirely.

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// Hand-crafts a `StateSnapshot` wire buffer whose `bridge_statuses`
/// length prefix claims `u64::MAX` while the buffer holds no payload. The
/// bounded decoder must reject this via `ensure_length_within_remaining`
/// (min element footprint `CONNECTION_STATUS_WIRE_LEN`) *before*
/// reserving — mirrors the `bridge_inputs` battery.
#[test]
fn decode_message_rejects_bridge_statuses_length_that_exceeds_packet_bytes() {
    let mut bytes = wire_prefix(0xABCD, 11);
    bytes.extend_from_slice(&0_i32.to_le_bytes()); // frame
    bytes.extend_from_slice(&2_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // state_bytes len = 0
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // bridge_inputs len = 0
    bytes.extend_from_slice(&u64::MAX.to_le_bytes()); // bridge_statuses len (absurd)

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A `bridge_statuses` length that fits in `usize` but whose minimum wire
/// footprint (`CONNECTION_STATUS_WIRE_LEN` = 7 bytes per status) exceeds the
/// remaining bytes must also be rejected before reserve.
#[test]
fn decode_message_rejects_bridge_statuses_length_larger_than_remaining() {
    let mut bytes = wire_prefix(0xABCD, 11);
    bytes.extend_from_slice(&0_i32.to_le_bytes()); // frame
    bytes.extend_from_slice(&2_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // state_bytes len = 0
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // bridge_inputs len = 0
    bytes.extend_from_slice(&100_u64.to_le_bytes()); // bridge_statuses len
    bytes.extend_from_slice(&[0xAA, 0xBB, 0xCC]); // only 3 payload bytes present

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A snapshot buffer truncated before the `bridge_statuses` length prefix
/// must be rejected, never read out of bounds.
#[test]
fn decode_message_rejects_snapshot_truncated_before_bridge_statuses() {
    let mut bytes = wire_prefix(0xABCD, 11);
    bytes.extend_from_slice(&0_i32.to_le_bytes()); // frame
    bytes.extend_from_slice(&2_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // state_bytes len = 0
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // bridge_inputs len = 0
                                                   // bridge_statuses length prefix omitted entirely.

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A snapshot buffer truncated mid-`bridge_statuses` payload (the prefix
/// claims one status but fewer than its `CONNECTION_STATUS_WIRE_LEN` = 7
/// record bytes are present) must be rejected, never read out of bounds.
/// Because the record is fixed-width, this is caught by the pre-reserve
/// length bound (`1 * 7 > remaining`), before any element is decoded.
#[test]
fn decode_message_rejects_snapshot_truncated_inside_bridge_statuses() {
    let mut bytes = wire_prefix(0xABCD, 11);
    bytes.extend_from_slice(&0_i32.to_le_bytes()); // frame
    bytes.extend_from_slice(&2_u64.to_le_bytes()); // num_players
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // state_bytes len = 0
    bytes.extend_from_slice(&0_u64.to_le_bytes()); // bridge_inputs len = 0
    bytes.extend_from_slice(&1_u64.to_le_bytes()); // bridge_statuses len = 1
    bytes.extend_from_slice(&[0, 0xAA, 0xBB]); // 3 of the 7 status bytes

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A valid snapshot buffer with extra trailing bytes must be rejected.
#[test]
fn decode_message_rejects_trailing_bytes_after_snapshot() {
    let original = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::StateSnapshot(StateSnapshot {
            frame: Frame::new(5),
            num_players: 2,
            state_bytes: vec![7, 8, 9],
            bridge_inputs: vec![4, 5],
            bridge_statuses: Vec::new(),
            checksum: Some(123),
            certified_dropped: Vec::new(),
            checksum_basis: crate::network::messages::ChecksumBasis::none(),
        }),
    };
    let mut bytes = encode(&original).unwrap();
    bytes.push(0); // trailing byte

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

#[test]
fn decode_message_roundtrips_reactivate_slot() {
    roundtrip(Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::ReactivateSlot(ReactivateSlot {
            handle: 2,
            frame: Frame::new(42),
        }),
    });
}

#[test]
fn decode_message_roundtrips_reactivate_slot_ack() {
    roundtrip(Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::ReactivateSlotAck(ReactivateSlotAck {
            handle: 2,
            frame: Frame::new(42),
            concluded: true,
        }),
    });
}

/// A `ReactivateSlot` buffer truncated mid-`frame` (the `handle` is present but
/// the trailing `i32` is missing) must be rejected, never panicking or reading
/// out of bounds.
#[test]
fn decode_message_rejects_truncated_reactivate_slot() {
    let mut bytes = wire_prefix(0xABCD, 13);
    bytes.extend_from_slice(&3_u64.to_le_bytes()); // handle
                                                   // frame (i32) omitted entirely.

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A `ReactivateSlotAck` buffer truncated mid-`frame` must likewise be rejected.
#[test]
fn decode_message_rejects_truncated_reactivate_slot_ack() {
    let mut bytes = wire_prefix(0xABCD, 14);
    bytes.extend_from_slice(&3_u64.to_le_bytes()); // handle
                                                   // frame (i32) omitted entirely.

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A valid `ReactivateSlot` buffer with an extra trailing byte must be rejected
/// by the trailing-bytes check.
#[test]
fn decode_message_rejects_trailing_bytes_after_reactivate_slot() {
    let original = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::ReactivateSlot(ReactivateSlot {
            handle: 1,
            frame: Frame::new(7),
        }),
    };
    let mut bytes = encode(&original).unwrap();
    bytes.push(0); // trailing byte

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A valid `ReactivateSlotAck` buffer with an extra trailing byte must be
/// rejected by the trailing-bytes check.
#[test]
fn decode_message_rejects_trailing_bytes_after_reactivate_slot_ack() {
    let original = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::ReactivateSlotAck(ReactivateSlotAck {
            handle: 1,
            frame: Frame::new(7),
            concluded: false,
        }),
    };
    let mut bytes = encode(&original).unwrap();
    bytes.push(0); // trailing byte

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

#[test]
fn decode_message_rejects_a_non_boolean_reactivate_slot_ack_concluded() {
    let packet = |flag: u8| {
        let mut bytes = encode(&Message {
            header: MessageHeader::new(0xABCD),
            body: MessageBody::ReactivateSlotAck(ReactivateSlotAck {
                handle: 1,
                frame: Frame::new(7),
                concluded: false,
            }),
        })
        .unwrap();
        *bytes.last_mut().unwrap() = flag; // concluded is the body's last byte
        bytes
    };

    for flag in [2_u8, 0x80, u8::MAX] {
        assert!(
            matches!(
                decode_message(&packet(flag)),
                Err(CodecError::DecodeError { .. })
            ),
            "flag byte {flag}"
        );
    }
    for (flag, expected) in [(0_u8, false), (1, true)] {
        let (decoded, _) = decode_message(&packet(flag)).expect("a boolean flag decodes");
        assert!(
            matches!(
                decoded.body,
                MessageBody::ReactivateSlotAck(ReactivateSlotAck { concluded, .. }) if concluded == expected
            ),
            "flag byte {flag}"
        );
    }
}

#[test]
fn decode_message_roundtrips_join_committed() {
    roundtrip(Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::JoinCommitted(JoinCommitted {
            handle: 2,
            frame: Frame::new(42),
        }),
    });
}

#[test]
fn decode_message_roundtrips_join_aborted() {
    roundtrip(Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::JoinAborted(JoinAborted {
            handle: 2,
            frame: Frame::new(42),
        }),
    });
}

/// A `JoinCommitted` buffer truncated mid-`frame` (the `handle` is present but
/// the trailing `i32` is missing) must be rejected, never panicking or reading
/// out of bounds. Mirrors `decode_message_rejects_truncated_reactivate_slot`.
#[test]
fn decode_message_rejects_truncated_join_committed() {
    let mut bytes = wire_prefix(0xABCD, 15);
    bytes.extend_from_slice(&3_u64.to_le_bytes()); // handle
                                                   // frame (i32) omitted entirely.

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A `JoinAborted` buffer truncated mid-`frame` must likewise be rejected.
#[test]
fn decode_message_rejects_truncated_join_aborted() {
    let mut bytes = wire_prefix(0xABCD, 16);
    bytes.extend_from_slice(&3_u64.to_le_bytes()); // handle
                                                   // frame (i32) omitted entirely.

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A valid `JoinCommitted` buffer with an extra trailing byte must be rejected
/// by the trailing-bytes check.
#[test]
fn decode_message_rejects_trailing_bytes_after_join_committed() {
    let original = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::JoinCommitted(JoinCommitted {
            handle: 1,
            frame: Frame::new(7),
        }),
    };
    let mut bytes = encode(&original).unwrap();
    bytes.push(0); // trailing byte

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}

/// A valid `JoinAborted` buffer with an extra trailing byte must be rejected
/// by the trailing-bytes check.
#[test]
fn decode_message_rejects_trailing_bytes_after_join_aborted() {
    let original = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::JoinAborted(JoinAborted {
            handle: 1,
            frame: Frame::new(7),
        }),
    };
    let mut bytes = encode(&original).unwrap();
    bytes.push(0); // trailing byte

    let result = decode_message(&bytes);

    assert!(matches!(result, Err(CodecError::DecodeError { .. })));
}
