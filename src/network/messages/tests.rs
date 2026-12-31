use super::*;

#[test]
fn test_connection_status_default() {
    let status = ConnectionStatus::default();
    assert!(!status.disconnected);
    assert_eq!(status.last_frame, Frame::NULL);
}

#[test]
fn test_connection_status_debug_clone() {
    let status = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::new(100),
        epoch: 0,
    };
    let cloned = status;
    assert!(cloned.disconnected);
    assert_eq!(cloned.last_frame, Frame::new(100));
    let debug = format!("{:?}", status);
    assert!(debug.contains("ConnectionStatus"));
}

#[test]
fn test_connection_status_display_connected() {
    let status = ConnectionStatus {
        disconnected: false,
        last_frame: Frame::new(42),
        epoch: 5,
    };
    let display = format!("{}", status);
    assert_eq!(display, "Connected(last_frame=42, epoch=5)");
}

#[test]
fn test_connection_status_display_disconnected() {
    let status = ConnectionStatus {
        disconnected: true,
        last_frame: Frame::new(100),
        epoch: 3,
    };
    let display = format!("{}", status);
    assert_eq!(display, "Disconnected(last_frame=100, epoch=3)");
}

#[test]
fn test_connection_status_display_null_frame() {
    let status = ConnectionStatus::default();
    let display = format!("{}", status);
    assert_eq!(display, "Connected(last_frame=-1, epoch=0)");
}

#[test]
fn test_sync_request_default() {
    let req = SyncRequest::default();
    assert_eq!(req.random_request, 0);
}

#[test]
fn test_sync_reply_default() {
    let reply = SyncReply::default();
    assert_eq!(reply.random_reply, 0);
}

#[test]
fn test_input_default() {
    let input = Input::default();
    assert!(
        input.peer_connect_status.is_empty(),
        "input.peer_connect_status is expected to be empty"
    );
    assert_eq!(input.start_frame, Frame::NULL);
    assert_eq!(input.ack_frame, Frame::NULL);
    assert!(
        input.bytes.is_empty(),
        "input.bytes is expected to be empty"
    );
}

#[test]
fn test_input_debug() {
    let input = Input {
        fingerprint: None,
        peer_connect_status: vec![ConnectionStatus::default()],
        start_frame: Frame::new(10),
        ack_frame: Frame::new(5),
        blank_reference: false,
        bytes: vec![0xDE, 0xAD, 0xBE, 0xEF],
    };
    let debug = format!("{:?}", input);
    assert!(debug.contains("Input"));
    assert!(debug.contains("start_frame"));
    assert!(debug.contains("0xdeadbeef"));
}

#[test]
fn test_input_ack_default() {
    let ack = InputAck::default();
    assert_eq!(ack.ack_frame, Frame::NULL);
}

#[test]
fn test_quality_report_default() {
    let report = QualityReport::default();
    assert_eq!(report.frame_advantage, 0);
    assert_eq!(report.ping, 0);
}

#[test]
fn test_quality_reply_default() {
    let reply = QualityReply::default();
    assert_eq!(reply.pong, 0);
}

#[test]
fn test_checksum_report_default() {
    let report = ChecksumReport::default();
    assert_eq!(report.checksum, 0);
    assert_eq!(report.frame, Frame::default());
}

#[test]
fn test_message_header_default() {
    let header = MessageHeader::default();
    assert_eq!(header.sentinel, super::super::WIRE_SENTINEL);
    assert_eq!(header.protocol_version, crate::PROTOCOL_VERSION);
    assert_eq!(header.flags, 0);
    assert_eq!(header.conn_id, 1);
}

#[test]
fn test_message_body_variants() {
    // Test each variant can be created and compared
    let sync_req = MessageBody::SyncRequest(SyncRequest {
        random_request: 42,
        ..SyncRequest::default()
    });
    let sync_req2 = MessageBody::SyncRequest(SyncRequest {
        random_request: 42,
        ..SyncRequest::default()
    });
    assert_eq!(sync_req, sync_req2);

    let sync_reply = MessageBody::SyncReply(SyncReply {
        random_reply: 123,
        ..SyncReply::default()
    });
    let debug = format!("{:?}", sync_reply);
    assert!(debug.contains("SyncReply"));

    let input = MessageBody::Input(Input::default());
    assert!(matches!(input, MessageBody::Input(_)));

    let input_ack = MessageBody::InputAck(InputAck::default());
    assert!(matches!(input_ack, MessageBody::InputAck(_)));

    let quality_report = MessageBody::QualityReport(QualityReport::default());
    assert!(matches!(quality_report, MessageBody::QualityReport(_)));

    let quality_reply = MessageBody::QualityReply(QualityReply::default());
    assert!(matches!(quality_reply, MessageBody::QualityReply(_)));

    let checksum_report = MessageBody::ChecksumReport(ChecksumReport::default());
    assert!(matches!(checksum_report, MessageBody::ChecksumReport(_)));

    let floor_request = MessageBody::FloorRequest(FloorRequest { round_seq: 7 });
    assert!(matches!(floor_request, MessageBody::FloorRequest(_)));

    let floor_reply = MessageBody::FloorReply(FloorReply {
        round_seq: 7,
        floors: vec![Frame::new(4), Frame::NULL],
    });
    assert!(matches!(floor_reply, MessageBody::FloorReply(_)));

    let keep_alive = MessageBody::KeepAlive;
    assert!(matches!(keep_alive, MessageBody::KeepAlive));
}

#[test]
fn test_floor_request_default() {
    let req = FloorRequest::default();
    assert_eq!(req.round_seq, 0);
}

#[test]
fn test_floor_reply_default() {
    let reply = FloorReply::default();
    assert_eq!(reply.round_seq, 0);
    assert!(
        reply.floors.is_empty(),
        "reply.floors is expected to be empty"
    );
}

#[test]
fn test_floor_round_serialization() {
    use crate::network::codec;

    let request = Message {
        header: MessageHeader::new(0x1234),
        body: MessageBody::FloorRequest(FloorRequest { round_seq: 9 }),
    };
    let serialized = codec::encode(&request).expect("serialization should succeed");
    let (deserialized, _) =
        codec::decode_message(&serialized).expect("deserialization should succeed");
    assert_eq!(request, deserialized);

    let reply = Message {
        header: MessageHeader::new(0x1234),
        body: MessageBody::FloorReply(FloorReply {
            round_seq: 9,
            floors: vec![Frame::new(4), Frame::new(10), Frame::NULL, Frame::new(0)],
        }),
    };
    let serialized = codec::encode(&reply).expect("serialization should succeed");
    let (deserialized, _) =
        codec::decode_message(&serialized).expect("deserialization should succeed");
    assert_eq!(reply, deserialized);
}

#[test]
#[allow(clippy::redundant_clone)] // Testing Clone trait implementation
fn test_message_clone_eq() {
    let msg = Message {
        header: MessageHeader::new(0x1234),
        body: MessageBody::KeepAlive,
    };
    let cloned = msg.clone();
    assert_eq!(msg, cloned);
}

#[test]
fn test_message_serialization() {
    use crate::network::codec;

    let msg = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::SyncRequest(SyncRequest {
            random_request: 999,
            ..SyncRequest::default()
        }),
    };

    // Test that serialization/deserialization roundtrips correctly
    let serialized = codec::encode(&msg).expect("serialization should succeed");
    let (deserialized, _) =
        codec::decode_message(&serialized).expect("deserialization should succeed");
    assert_eq!(msg, deserialized);
}

#[test]
fn test_input_serialization() {
    use crate::network::codec;

    let input = Input {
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
    };

    let message = Message {
        header: MessageHeader::new(1),
        body: MessageBody::Input(input),
    };
    let serialized = codec::encode(&message).expect("serialization should succeed");
    let (deserialized, _) =
        codec::decode_message(&serialized).expect("deserialization should succeed");
    assert_eq!(message, deserialized);
}

#[test]
fn input_wire_layout_has_no_disconnect_flag() {
    let message = Message {
        header: MessageHeader::new(1),
        body: MessageBody::Input(Input::default()),
    };

    assert_eq!(
        message.encoded_len(),
        20,
        "v6 Input is header(8) + tag(1) + start(4) + ack(4) + blank-reference(1) \
         + status-len(1) + bytes-len(1)"
    );
}

#[test]
fn test_bytes_debug_empty() {
    let input = Input {
        fingerprint: None,
        peer_connect_status: vec![],
        start_frame: Frame::NULL,
        ack_frame: Frame::NULL,
        blank_reference: false,
        bytes: vec![],
    };
    let debug = format!("{:?}", input);
    assert!(debug.contains("0x")); // Empty bytes should still show "0x" prefix
}

#[test]
fn message_body_kind_maps_every_variant() {
    let cases: &[(MessageBody, MessageKind)] = &[
        (
            MessageBody::SyncRequest(SyncRequest::default()),
            MessageKind::SyncRequest,
        ),
        (
            MessageBody::SyncReply(SyncReply::default()),
            MessageKind::SyncReply,
        ),
        (MessageBody::Input(Input::default()), MessageKind::Input),
        (
            MessageBody::InputAck(InputAck::default()),
            MessageKind::InputAck,
        ),
        (
            MessageBody::QualityReport(QualityReport::default()),
            MessageKind::QualityReport,
        ),
        (
            MessageBody::QualityReply(QualityReply::default()),
            MessageKind::QualityReply,
        ),
        (
            MessageBody::ChecksumReport(ChecksumReport::default()),
            MessageKind::ChecksumReport,
        ),
        (MessageBody::KeepAlive, MessageKind::KeepAlive),
        (
            MessageBody::FloorRequest(FloorRequest::default()),
            MessageKind::FloorRequest,
        ),
        (
            MessageBody::FloorReply(FloorReply::default()),
            MessageKind::FloorReply,
        ),
        (
            MessageBody::Goodbye(Goodbye::default()),
            MessageKind::Goodbye,
        ),
        (
            MessageBody::DropPrepare(DropPrepare::default()),
            MessageKind::DropPrepare,
        ),
        (
            MessageBody::DropReport(DropReport {
                operation: DropOperationId::default(),
                participant: 0,
                stage: DropReportStage::Inventory,
                exposed_confirmed: Frame::NULL,
                cut: Frame::NULL,
                cut_digest: 0,
                receipts: Vec::new(),
                history: DropHistory::NONE,
            }),
            MessageKind::DropReport,
        ),
        (
            MessageBody::DropBackfill(DropBackfill {
                operation: DropOperationId::default(),
                donor: 0,
                range_start: Frame::NULL,
                chunk_index: 0,
                chunk_count: 1,
                start_frame: Frame::NULL,
                frame_count: 0,
                bytes: Vec::new(),
            }),
            MessageKind::DropBackfill,
        ),
        (
            MessageBody::DropCommit(DropCommit {
                operation: DropOperationId::default(),
                cut: Frame::NULL,
                cut_digest: 0,
            }),
            MessageKind::DropCommit,
        ),
        (
            MessageBody::DropAbort(DropAbort {
                operation: DropOperationId::default(),
                reason: DropAbortReason::Superseded,
                terminal_epoch: 0,
                targets: Vec::new(),
            }),
            MessageKind::DropAbort,
        ),
        (
            MessageBody::InputRequest(InputRequest {
                player: 0,
                frame: Frame::NULL,
            }),
            MessageKind::InputRequest,
        ),
        (MessageBody::Ready(Ready { all: false }), MessageKind::Ready),
        (
            MessageBody::RelayedInput(RelayedInput {
                player: 0,
                input: Input::default(),
            }),
            MessageKind::RelayedInput,
        ),
    ];
    for (body, expected) in cases {
        assert_eq!(body.kind(), *expected, "body.kind() for {body:?}");
        // Message::kind() delegates to its body.
        let msg = Message {
            header: MessageHeader::default(),
            body: body.clone(),
        };
        assert_eq!(msg.kind(), *expected, "Message::kind() for {body:?}");
    }
    {
        let hot_cases: &[(MessageBody, MessageKind)] = &[
            (
                MessageBody::JoinRequest(JoinRequest { player_handle: 0 }),
                MessageKind::JoinRequest,
            ),
            (
                MessageBody::StateSnapshot(StateSnapshot {
                    frame: Frame::NULL,
                    num_players: 2,
                    state_bytes: vec![],
                    bridge_inputs: vec![],
                    bridge_statuses: vec![],
                    checksum: None,
                    certified_dropped: Vec::new(),
                    checksum_basis: ChecksumBasis::none(),
                }),
                MessageKind::StateSnapshot,
            ),
            (
                MessageBody::StateSnapshotAck(StateSnapshotAck { frame: Frame::NULL }),
                MessageKind::StateSnapshotAck,
            ),
            (
                MessageBody::ReactivateSlot(ReactivateSlot {
                    handle: 0,
                    frame: Frame::NULL,
                }),
                MessageKind::ReactivateSlot,
            ),
            (
                MessageBody::ReactivateSlotAck(ReactivateSlotAck {
                    handle: 0,
                    frame: Frame::NULL,
                    concluded: false,
                }),
                MessageKind::ReactivateSlotAck,
            ),
            (
                MessageBody::JoinCommitted(JoinCommitted {
                    handle: 0,
                    frame: Frame::NULL,
                }),
                MessageKind::JoinCommitted,
            ),
            (
                MessageBody::JoinAborted(JoinAborted {
                    handle: 0,
                    frame: Frame::NULL,
                }),
                MessageKind::JoinAborted,
            ),
        ];
        for (body, expected) in hot_cases {
            assert_eq!(body.kind(), *expected, "body.kind() for {body:?}");
        }
    }
}
