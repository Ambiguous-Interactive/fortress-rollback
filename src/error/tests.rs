//! Tests for `error`.
//!
//! Moved out of `error.rs` as a behavior-preserving module split (#593).
//! The module keeps the same `error::tests` path.

use super::*;

#[test]
fn test_prediction_threshold_display() {
    let err = FortressError::PredictionThreshold;
    let display = format!("{}", err);
    assert!(display.contains("Prediction threshold"));
    assert!(display.contains("cannot proceed"));
}

#[test]
fn test_invalid_request_display() {
    let err = FortressError::InvalidRequestStructured {
        kind: InvalidRequestKind::Custom("test error info"),
    };
    let display = format!("{}", err);
    assert!(display.contains("Invalid Request"));
    assert!(display.contains("test error info"));
}

#[test]
fn test_not_synchronized_display() {
    let err = FortressError::NotSynchronized;
    let display = format!("{}", err);
    assert!(display.contains("not yet synchronized"));
}

#[test]
fn test_mismatched_checksum_display() {
    let err = FortressError::MismatchedChecksum {
        current_frame: Frame::new(100),
        mismatched_frames: vec![Frame::new(95), Frame::new(96)],
    };
    let display = format!("{}", err);
    assert!(display.contains("checksum mismatch"));
    assert!(display.contains("100"));
}

#[test]
fn test_spectator_too_far_behind_display() {
    let err = FortressError::SpectatorTooFarBehind;
    let display = format!("{}", err);
    assert!(display.contains("spectator"));
    assert!(display.contains("behind"));
}

#[test]
fn test_spectator_divergence_display() {
    let err = FortressError::SpectatorDivergence {
        frame: Frame::new(12),
        player: PlayerHandle::new(1),
    };
    let display = format!("{}", err);
    assert!(display.contains("diverged"));
    assert!(display.contains("12"));
    assert!(display.contains("PlayerHandle(1)"));
}

#[test]
fn test_invalid_frame_display() {
    let err = FortressError::InvalidFrameStructured {
        frame: Frame::new(42),
        reason: InvalidFrameReason::Custom("frame is in the past"),
    };
    let display = format!("{}", err);
    assert!(display.contains("Invalid frame"));
    assert!(display.contains("42"));
    assert!(display.contains("frame is in the past"));
}

#[test]
fn test_invalid_player_handle_display() {
    let err = FortressError::InvalidPlayerHandle {
        handle: PlayerHandle(5),
        max_handle: PlayerHandle(3),
    };
    let display = format!("{}", err);
    assert!(display.contains("Invalid player handle"));
    assert!(display.contains('5'));
    assert!(display.contains('3'));
}

#[test]
fn test_missing_input_display() {
    let err = FortressError::MissingInput {
        player_handle: PlayerHandle(1),
        frame: Frame::new(50),
    };
    let display = format!("{}", err);
    assert!(display.contains("Missing input"));
    assert!(display.contains("player 1"));
    assert!(display.contains("frame 50"));
}

#[test]
fn test_serialization_error_display() {
    let err = FortressError::SerializationErrorStructured {
        kind: SerializationErrorKind::Custom("failed to serialize game state"),
    };
    let display = format!("{}", err);
    assert!(display.contains("Serialization error"));
    assert!(display.contains("failed to serialize game state"));
}

#[test]
fn test_internal_error_display() {
    let err = FortressError::InternalErrorStructured {
        kind: InternalErrorKind::Custom("unexpected state transition"),
    };
    let display = format!("{}", err);
    assert!(display.contains("Internal error"));
    assert!(display.contains("please report as bug"));
    assert!(display.contains("unexpected state transition"));
}

#[test]
fn test_socket_error_display() {
    let err = FortressError::SocketErrorStructured {
        kind: SocketErrorKind::Custom("connection refused"),
    };
    let display = format!("{}", err);
    assert!(display.contains("Socket error"));
    assert!(display.contains("connection refused"));
}

#[test]
fn test_error_debug() {
    let err = FortressError::PredictionThreshold;
    let debug = format!("{:?}", err);
    assert!(debug.contains("PredictionThreshold"));
}

#[test]
#[allow(clippy::redundant_clone)] // Testing Clone trait implementation
fn test_error_clone() {
    let err = FortressError::InvalidRequestStructured {
        kind: InvalidRequestKind::Custom("test"),
    };
    let cloned = err.clone();
    assert_eq!(err, cloned);
}

#[test]
fn test_error_partial_eq() {
    let err1 = FortressError::NotSynchronized;
    let err2 = FortressError::NotSynchronized;
    let err3 = FortressError::PredictionThreshold;
    assert_eq!(err1, err2);
    assert_ne!(err1, err3);
}

#[test]
fn test_error_implements_std_error() {
    let err: Box<dyn Error> = Box::new(FortressError::NotSynchronized);
    // This test verifies that FortressError implements std::error::Error
    assert!(err.source().is_none());
}

// =========================================================================
// Structured Error Type Tests
// =========================================================================

#[test]
fn test_index_out_of_bounds_display() {
    let err = IndexOutOfBounds {
        name: "input_queues",
        index: 5,
        length: 3,
    };
    let display = format!("{}", err);
    assert!(display.contains("input_queues"));
    assert!(display.contains('5'));
    assert!(display.contains('3'));
    assert!(display.contains("out of bounds"));
}

#[test]
fn test_invalid_frame_reason_null_frame() {
    let reason = InvalidFrameReason::NullFrame;
    let display = format!("{}", reason);
    assert!(display.contains("NULL_FRAME"));
}

#[test]
fn test_invalid_frame_reason_not_in_past() {
    let reason = InvalidFrameReason::NotInPast {
        current_frame: Frame::new(10),
    };
    let display = format!("{}", reason);
    assert!(display.contains("past"));
    assert!(display.contains("10"));
}

#[test]
fn test_invalid_frame_reason_outside_prediction_window() {
    let reason = InvalidFrameReason::OutsidePredictionWindow {
        current_frame: Frame::new(100),
        max_prediction: 8,
    };
    let display = format!("{}", reason);
    assert!(display.contains("prediction window"));
    assert!(display.contains("100"));
    assert!(display.contains('8'));
}

#[test]
fn test_invalid_frame_reason_wrong_saved_frame() {
    let reason = InvalidFrameReason::WrongSavedFrame {
        saved_frame: Frame::new(42),
    };
    let display = format!("{}", reason);
    assert!(display.contains("wrong frame"));
    assert!(display.contains("42"));
}

#[test]
fn test_invalid_frame_reason_not_confirmed() {
    let reason = InvalidFrameReason::NotConfirmed {
        confirmed_frame: Frame::new(50),
    };
    let display = format!("{}", reason);
    assert!(display.contains("not confirmed"));
    assert!(display.contains("50"));
}

#[test]
fn invalid_frame_reason_missing_state_display() {
    let reason = InvalidFrameReason::MissingState;
    let display = format!("{reason}");
    assert!(
        display.contains("saved state"),
        "Expected 'saved state' in: {display}"
    );
}

#[test]
fn invalid_frame_reason_replay_exhausted_display() {
    let reason = InvalidFrameReason::ReplayExhausted {
        last_frame: Frame::new(99),
    };
    let display = format!("{reason}");
    assert!(
        display.contains("replay exhausted"),
        "Expected 'replay exhausted' in: {display}"
    );
    assert!(display.contains("99"), "Expected '99' in: {display}");
}

#[test]
fn test_internal_error_kind_index_out_of_bounds() {
    let kind = InternalErrorKind::IndexOutOfBounds(IndexOutOfBounds {
        name: "states",
        index: 10,
        length: 5,
    });
    let display = format!("{}", kind);
    assert!(display.contains("states"));
    assert!(display.contains("10"));
    assert!(display.contains('5'));
}

#[test]
fn test_internal_error_kind_synchronized_inputs_failed() {
    let kind = InternalErrorKind::SynchronizedInputsFailed {
        frame: Frame::new(25),
    };
    let display = format!("{}", kind);
    assert!(display.contains("synchronized inputs"));
    assert!(display.contains("25"));
}

#[test]
fn test_internal_error_kind_empty_player_inputs() {
    let kind = InternalErrorKind::EmptyPlayerInputs;
    let display = format!("{}", kind);
    assert!(display.contains("empty"));
}

#[test]
fn test_invalid_frame_structured_display() {
    let err = FortressError::InvalidFrameStructured {
        frame: Frame::new(42),
        reason: InvalidFrameReason::NullFrame,
    };
    let display = format!("{}", err);
    assert!(display.contains("Invalid frame"));
    assert!(display.contains("42"));
    assert!(display.contains("NULL_FRAME"));
}

#[test]
fn test_internal_error_structured_display() {
    let err = FortressError::InternalErrorStructured {
        kind: InternalErrorKind::BufferIndexOutOfBounds,
    };
    let display = format!("{}", err);
    assert!(display.contains("Internal error"));
    assert!(display.contains("buffer index out of bounds"));
}

#[test]
fn test_internal_error_kind_disconnect_status_not_found() {
    let kind = InternalErrorKind::DisconnectStatusNotFound {
        player_handle: PlayerHandle(3),
    };
    let display = format!("{}", kind);
    assert!(display.contains("disconnect status"));
    assert!(display.contains("player handle 3"));
}

#[test]
fn test_internal_error_kind_endpoint_not_found_for_remote() {
    let kind = InternalErrorKind::EndpointNotFoundForRemote {
        player_handle: PlayerHandle(5),
    };
    let display = format!("{}", kind);
    assert!(display.contains("endpoint not found"));
    assert!(display.contains("remote player 5"));
}

#[test]
fn test_internal_error_kind_endpoint_not_found_for_spectator() {
    let kind = InternalErrorKind::EndpointNotFoundForSpectator {
        player_handle: PlayerHandle(7),
    };
    let display = format!("{}", kind);
    assert!(display.contains("endpoint not found"));
    assert!(display.contains("spectator 7"));
}

#[test]
fn test_structured_errors_are_copy() {
    // Verify that structured error types are Copy (important for hot path)
    let iob = IndexOutOfBounds {
        name: "test",
        index: 1,
        length: 2,
    };
    let iob2 = iob; // Copy
    assert_eq!(iob, iob2);

    let reason = InvalidFrameReason::NullFrame;
    let reason2 = reason; // Copy
    assert_eq!(reason, reason2);

    let kind = InternalErrorKind::EmptyPlayerInputs;
    let kind2 = kind; // Copy
    assert_eq!(kind, kind2);
}

// =========================================================================
// RLE Decode Reason Tests
// =========================================================================

#[test]
fn test_rle_decode_reason_bitfield_index_out_of_bounds() {
    let reason = RleDecodeReason::BitfieldIndexOutOfBounds;
    let display = format!("{}", reason);
    assert!(display.contains("bitfield index out of bounds"));
}

#[test]
fn test_rle_decode_reason_destination_slice_out_of_bounds() {
    let reason = RleDecodeReason::DestinationSliceOutOfBounds;
    let display = format!("{}", reason);
    assert!(display.contains("destination slice out of bounds"));
}

#[test]
fn test_rle_decode_reason_source_slice_out_of_bounds() {
    let reason = RleDecodeReason::SourceSliceOutOfBounds;
    let display = format!("{}", reason);
    assert!(display.contains("source slice out of bounds"));
}

#[test]
fn test_rle_decode_reason_truncated_data() {
    let reason = RleDecodeReason::TruncatedData {
        offset: 100,
        buffer_len: 50,
    };
    let display = format!("{}", reason);
    assert!(display.contains("truncated data"));
    assert!(display.contains("100"));
    assert!(display.contains("50"));
}

#[test]
fn test_rle_decode_reason_malformed_varint() {
    let reason = RleDecodeReason::MalformedVarint { offset: 10 };
    let display = format!("{}", reason);
    assert!(display.contains("malformed varint"));
    assert!(display.contains("10"));
}

#[test]
fn test_rle_decode_reason_decoded_length_exceeds_maximum() {
    let reason = RleDecodeReason::DecodedLengthExceedsMaximum {
        decoded_len: 100_000,
        max: 64,
    };
    let display = format!("{}", reason);
    assert!(display.contains("decoded length"));
    assert!(display.contains("exceeds maximum"));
    assert!(display.contains("100000"));
    assert!(display.contains("64"));
}

#[test]
fn test_rle_decode_reason_allocation_failed() {
    let reason = RleDecodeReason::AllocationFailed { requested_len: 42 };
    let display = format!("{}", reason);
    assert!(display.contains("failed to reserve"));
    assert!(display.contains("42"));
}

#[test]
fn test_rle_decode_reason_unknown() {
    let reason = RleDecodeReason::Unknown;
    let display = format!("{}", reason);
    assert!(display.contains("unknown RLE decode error"));
}

#[test]
fn test_delta_decode_reason_decoded_frame_count_exceeds_maximum() {
    let reason = DeltaDecodeReason::DecodedFrameCountExceedsMaximum {
        frame_count: 4097,
        max: 4096,
    };
    let display = format!("{}", reason);
    assert!(display.contains("decoded frame count"));
    assert!(display.contains("4097"));
    assert!(display.contains("4096"));
}

#[test]
fn test_internal_error_kind_rle_decode_error() {
    let kind = InternalErrorKind::RleDecodeError {
        reason: RleDecodeReason::BitfieldIndexOutOfBounds,
    };
    let display = format!("{}", kind);
    assert!(display.contains("RLE decode failed"));
    assert!(display.contains("bitfield index out of bounds"));
}

#[test]
fn test_internal_error_kind_delta_encode_empty_reference() {
    let kind = InternalErrorKind::DeltaEncodeEmptyReference;
    let display = format!("{}", kind);
    assert!(display.contains("delta encode failed"));
    assert!(display.contains("reference bytes is empty"));
}

#[test]
fn test_internal_error_kind_delta_encode_input_length_mismatch() {
    let kind = InternalErrorKind::DeltaEncodeInputLengthMismatch {
        input_len: 7,
        reference_len: 4,
    };
    let display = format!("{}", kind);
    assert!(display.contains("delta encode failed"));
    assert!(display.contains("input length 7"));
    assert!(display.contains("reference length 4"));
}

#[test]
fn test_internal_error_kind_input_encode_length_mismatch() {
    let kind = InternalErrorKind::InputEncodeLengthMismatch {
        player: 2,
        input_len: 12,
        expected_len: 8,
    };
    let display = format!("{}", kind);
    assert!(display.contains("input encode failed"));
    assert!(display.contains("player 2"));
    assert!(display.contains("input length 12"));
    assert!(display.contains("expected length 8"));
}

#[test]
fn test_rle_decode_reason_is_copy() {
    // Verify RleDecodeReason is Copy (important for hot path)
    let reason = RleDecodeReason::BitfieldIndexOutOfBounds;
    let reason2 = reason; // Copy
    assert_eq!(reason, reason2);

    let reason_with_data = RleDecodeReason::TruncatedData {
        offset: 10,
        buffer_len: 5,
    };
    let reason_with_data2 = reason_with_data; // Copy
    assert_eq!(reason_with_data, reason_with_data2);

    let reason_unknown = RleDecodeReason::Unknown;
    let reason_unknown2 = reason_unknown; // Copy
    assert_eq!(reason_unknown, reason_unknown2);
}

// =========================================================================
// InvalidRequestKind Tests
// =========================================================================

#[test]
fn test_invalid_request_kind_player_handle_in_use() {
    let kind = InvalidRequestKind::PlayerHandleInUse {
        handle: PlayerHandle(3),
    };
    let display = format!("{}", kind);
    assert!(display.contains("player handle 3"));
    assert!(display.contains("already in use"));
}

#[test]
fn test_invalid_request_kind_not_local_player() {
    let kind = InvalidRequestKind::NotLocalPlayer {
        handle: PlayerHandle(2),
    };
    let display = format!("{}", kind);
    assert!(display.contains("player handle 2"));
    assert!(display.contains("local player"));
}

#[test]
fn test_invalid_request_kind_not_remote_player_or_spectator() {
    let kind = InvalidRequestKind::NotRemotePlayerOrSpectator {
        handle: PlayerHandle(1),
    };
    let display = format!("{}", kind);
    assert!(display.contains("player handle 1"));
    assert!(display.contains("remote player or spectator"));
}

#[test]
fn test_invalid_request_kind_missing_local_input() {
    let kind = InvalidRequestKind::MissingLocalInput;
    let display = format!("{}", kind);
    assert!(display.contains("missing local input"));
}

#[test]
fn test_invalid_request_kind_no_confirmed_input() {
    let kind = InvalidRequestKind::NoConfirmedInput {
        frame: Frame::new(42),
    };
    let display = format!("{}", kind);
    assert!(display.contains("no confirmed input"));
    assert!(display.contains("42"));
}

#[test]
fn test_invalid_request_kind_config_value_out_of_range() {
    let kind = InvalidRequestKind::ConfigValueOutOfRange {
        field: "fps",
        min: 1,
        max: 120,
        actual: 0,
    };
    let display = format!("{}", kind);
    assert!(display.contains("fps"));
    assert!(display.contains("out of range"));
    assert!(display.contains('0'));
    assert!(display.contains('1'));
    assert!(display.contains("120"));
}

#[test]
fn test_invalid_request_kind_frame_delay_too_large() {
    let kind = InvalidRequestKind::FrameDelayTooLarge {
        delay: 10,
        max_delay: 5,
    };
    let display = format!("{}", kind);
    assert!(display.contains("frame delay"));
    assert!(display.contains("10"));
    assert!(display.contains('5'));
}

#[test]
fn test_invalid_request_kind_queue_length_too_small() {
    let kind = InvalidRequestKind::QueueLengthTooSmall { length: 1 };
    let display = format!("{}", kind);
    assert!(display.contains("queue length"));
    assert!(display.contains('1'));
    assert!(display.contains("minimum is 2"));
}

#[test]
fn test_invalid_request_kind_event_queue_size_too_small() {
    let kind = InvalidRequestKind::EventQueueSizeTooSmall { size: 5 };
    let display = format!("{}", kind);
    assert!(display.contains("event queue size"));
    assert!(display.contains('5'));
    assert!(display.contains("minimum is 10"));
}

#[test]
fn test_invalid_request_kind_zero_players() {
    let kind = InvalidRequestKind::ZeroPlayers;
    let display = format!("{}", kind);
    assert!(display.contains("players"));
    assert!(display.contains("greater than 0"));
}

#[test]
fn test_invalid_request_kind_zero_fps() {
    let kind = InvalidRequestKind::ZeroFps;
    let display = format!("{}", kind);
    assert!(display.contains("FPS"));
    assert!(display.contains("greater than 0"));
}

#[test]
fn test_invalid_request_kind_zero_buffer_size() {
    let kind = InvalidRequestKind::ZeroBufferSize;
    let display = format!("{}", kind);
    assert!(display.contains("buffer size"));
    assert!(display.contains("greater than 0"));
}

#[test]
fn test_invalid_request_kind_no_spectator_hosts() {
    let display = InvalidRequestKind::NoSpectatorHosts.to_string();

    assert!(display.contains("no spectator hosts"));
}

#[test]
fn test_invalid_request_kind_duplicate_spectator_host() {
    let display = InvalidRequestKind::DuplicateSpectatorHost {
        first_index: 2,
        duplicate_index: 5,
    }
    .to_string();

    assert!(display.contains("index 5"));
    assert!(display.contains("index 2"));
}

#[test]
fn test_invalid_request_kind_not_enough_players() {
    let kind = InvalidRequestKind::NotEnoughPlayers {
        expected: 4,
        actual: 2,
    };
    let display = format!("{}", kind);
    assert!(display.contains("not enough players"));
    assert!(display.contains('4'));
    assert!(display.contains('2'));
}

#[test]
fn test_invalid_request_kind_check_distance_too_large() {
    let kind = InvalidRequestKind::CheckDistanceTooLarge {
        check_dist: 20,
        max_prediction: 10,
    };
    let display = format!("{}", kind);
    assert!(display.contains("check distance"));
    assert!(display.contains("20"));
    assert!(display.contains("10"));
}

#[test]
fn test_invalid_request_kind_max_frames_behind_invalid() {
    let kind = InvalidRequestKind::MaxFramesBehindInvalid {
        value: 100,
        buffer_size: 50,
    };
    let display = format!("{}", kind);
    assert!(display.contains("max frames behind"));
    assert!(display.contains("100"));
    assert!(display.contains("50"));
}

#[test]
fn test_invalid_request_kind_catchup_speed_invalid() {
    let kind = InvalidRequestKind::CatchupSpeedInvalid {
        speed: 5,
        max_frames_behind: 2,
    };
    let display = format!("{}", kind);
    assert!(display.contains("catchup speed"));
    assert!(display.contains('5'));
    assert!(display.contains('2'));
}

#[test]
fn test_invalid_request_kind_disconnect_invalid_handle() {
    let kind = InvalidRequestKind::DisconnectInvalidHandle {
        handle: PlayerHandle(99),
    };
    let display = format!("{}", kind);
    assert!(display.contains("disconnect"));
    assert!(display.contains("99"));
    assert!(display.contains("invalid"));
}

#[test]
fn test_invalid_request_kind_disconnect_local_player() {
    let kind = InvalidRequestKind::DisconnectLocalPlayer {
        handle: PlayerHandle(0),
    };
    let display = format!("{}", kind);
    assert!(display.contains("disconnect"));
    assert!(display.contains("local player"));
    assert!(display.contains('0'));
}

#[test]
fn test_invalid_request_kind_already_disconnected() {
    let kind = InvalidRequestKind::AlreadyDisconnected {
        handle: PlayerHandle(2),
    };
    let display = format!("{}", kind);
    assert!(display.contains("already disconnected"));
    assert!(display.contains('2'));
}

#[test]
fn test_invalid_request_kind_wrong_protocol_state() {
    let kind = InvalidRequestKind::WrongProtocolState {
        current_state: "Running",
        expected_state: "Synchronizing",
    };
    let display = format!("{}", kind);
    assert!(display.contains("wrong protocol state"));
    assert!(display.contains("Running"));
    assert!(display.contains("Synchronizing"));
}

#[test]
fn test_invalid_request_kind_not_supported() {
    let kind = InvalidRequestKind::NotSupported {
        operation: "add_local_input",
    };
    let display = format!("{}", kind);
    assert!(display.contains("add_local_input"));
    assert!(display.contains("not supported"));
}

#[test]
fn test_invalid_request_kind_not_supported_converts_to_error() {
    let kind = InvalidRequestKind::NotSupported {
        operation: "poll_remote_clients",
    };
    let error: FortressError = kind.into();
    match error {
        FortressError::InvalidRequestStructured { kind: k } => {
            assert_eq!(k, kind);
        },
        _ => panic!("Expected InvalidRequestStructured"),
    }
}

#[test]
fn test_invalid_request_kind_custom() {
    let kind = InvalidRequestKind::Custom("custom error message");
    let display = format!("{}", kind);
    assert!(display.contains("custom error message"));
}

#[test]
fn test_invalid_request_kind_is_copy() {
    // Verify InvalidRequestKind is Copy (important for hot path)
    let kind = InvalidRequestKind::ZeroPlayers;
    let kind2 = kind; // Copy
    assert_eq!(kind, kind2);

    let kind_with_data = InvalidRequestKind::PlayerHandleInUse {
        handle: PlayerHandle(1),
    };
    let kind_with_data2 = kind_with_data; // Copy
    assert_eq!(kind_with_data, kind_with_data2);

    let kind_not_supported = InvalidRequestKind::NotSupported {
        operation: "test_op",
    };
    let kind_not_supported2 = kind_not_supported; // Copy
    assert_eq!(kind_not_supported, kind_not_supported2);
}

// =========================================================================
// SerializationErrorKind Tests
// =========================================================================

#[test]
fn test_serialization_error_kind_endpoint_creation_failed() {
    let kind = SerializationErrorKind::EndpointCreationFailed;
    let display = format!("{}", kind);
    assert!(display.contains("failed to create"));
    assert!(display.contains("endpoint"));
    assert!(display.contains("remote players"));
}

#[test]
fn test_serialization_error_kind_spectator_endpoint_creation_failed() {
    let kind = SerializationErrorKind::SpectatorEndpointCreationFailed;
    let display = format!("{}", kind);
    assert!(display.contains("failed to create"));
    assert!(display.contains("endpoint"));
    assert!(display.contains("spectators"));
}

#[test]
fn test_serialization_error_kind_input_serialized_size_zero() {
    let kind = SerializationErrorKind::InputSerializedSizeZero;
    let display = format!("{}", kind);
    assert!(display.contains("Config::Input"));
    assert!(display.contains("at least one byte"));
}

#[test]
fn test_serialization_error_kind_input_serialized_frame_too_large() {
    let kind = SerializationErrorKind::InputSerializedFrameTooLarge {
        frame_len: 100,
        max: 64,
    };
    let display = format!("{}", kind);
    assert!(display.contains("serialized input frame length 100"));
    assert!(display.contains("maximum decodable length 64"));
}

#[test]
fn test_serialization_error_kind_custom() {
    let kind = SerializationErrorKind::Custom("custom serialization error");
    let display = format!("{}", kind);
    assert!(display.contains("custom serialization error"));
}

#[test]
fn test_serialization_error_kind_is_copy() {
    // Verify SerializationErrorKind is Copy (important for hot path)
    let kind = SerializationErrorKind::EndpointCreationFailed;
    let kind2 = kind; // Copy
    assert_eq!(kind, kind2);
}

// =========================================================================
// SocketErrorKind Tests
// =========================================================================

#[test]
fn test_socket_error_kind_bind_failed() {
    let kind = SocketErrorKind::BindFailed { port: 8080 };
    let display = format!("{}", kind);
    assert!(display.contains("failed to bind"));
    assert!(display.contains("8080"));
}

#[test]
fn test_socket_error_kind_bind_failed_after_retries() {
    let kind = SocketErrorKind::BindFailedAfterRetries {
        port: 9000,
        attempts: 5,
    };
    let display = format!("{}", kind);
    assert!(display.contains("failed to bind"));
    assert!(display.contains("9000"));
    assert!(display.contains('5'));
    assert!(display.contains("attempts"));
}

#[test]
fn test_socket_error_kind_custom() {
    let kind = SocketErrorKind::Custom("custom socket error");
    let display = format!("{}", kind);
    assert!(display.contains("custom socket error"));
}

#[test]
fn test_socket_error_kind_is_copy() {
    // Verify SocketErrorKind is Copy (important for hot path)
    let kind = SocketErrorKind::BindFailed { port: 8080 };
    let kind2 = kind; // Copy
    assert_eq!(kind, kind2);
}

// =========================================================================
// FortressError Structured Variant Tests
// =========================================================================

#[test]
fn test_invalid_request_structured_display() {
    let err = FortressError::InvalidRequestStructured {
        kind: InvalidRequestKind::ZeroPlayers,
    };
    let display = format!("{}", err);
    assert!(display.contains("Invalid Request"));
    assert!(display.contains("players"));
}

#[test]
fn test_serialization_error_structured_display() {
    let err = FortressError::SerializationErrorStructured {
        kind: SerializationErrorKind::EndpointCreationFailed,
    };
    let display = format!("{}", err);
    assert!(display.contains("Serialization error"));
    assert!(display.contains("endpoint"));
}

#[test]
fn test_socket_error_structured_display() {
    let err = FortressError::SocketErrorStructured {
        kind: SocketErrorKind::BindFailed { port: 8080 },
    };
    let display = format!("{}", err);
    assert!(display.contains("Socket error"));
    assert!(display.contains("8080"));
}

// =========================================================================
// From Implementations Tests
// =========================================================================

#[test]
fn test_from_invalid_request_kind() {
    let kind = InvalidRequestKind::ZeroPlayers;
    let err: FortressError = kind.into();
    assert_eq!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ZeroPlayers
        }
    );
}

#[test]
fn test_from_serialization_error_kind() {
    let kind = SerializationErrorKind::EndpointCreationFailed;
    let err: FortressError = kind.into();
    assert_eq!(
        err,
        FortressError::SerializationErrorStructured {
            kind: SerializationErrorKind::EndpointCreationFailed
        }
    );
}

#[test]
fn test_from_socket_error_kind() {
    let kind = SocketErrorKind::BindFailed { port: 8080 };
    let err: FortressError = kind.into();
    assert_eq!(
        err,
        FortressError::SocketErrorStructured {
            kind: SocketErrorKind::BindFailed { port: 8080 }
        }
    );
}

// =========================================================================
// New Variant Tests (Review Feedback)
// =========================================================================

#[test]
fn test_invalid_request_kind_duration_config_out_of_range() {
    let kind = InvalidRequestKind::DurationConfigOutOfRange {
        field: "disconnect_timeout",
        min_ms: 100,
        max_ms: 60000,
        actual_ms: 50,
    };
    let display = format!("{}", kind);
    assert!(display.contains("duration configuration"));
    assert!(display.contains("disconnect_timeout"));
    assert!(display.contains("50ms"));
    assert!(display.contains("100ms"));
    assert!(display.contains("60000ms"));
}

#[test]
fn test_invalid_request_kind_invalid_local_player_handle() {
    let kind = InvalidRequestKind::InvalidLocalPlayerHandle {
        handle: PlayerHandle(5),
        num_players: 4,
    };
    let display = format!("{}", kind);
    assert!(display.contains("invalid local player handle"));
    assert!(display.contains('5'));
    assert!(display.contains("num_players is 4"));
}

#[test]
fn test_invalid_request_kind_invalid_remote_player_handle() {
    let kind = InvalidRequestKind::InvalidRemotePlayerHandle {
        handle: PlayerHandle(10),
        num_players: 2,
    };
    let display = format!("{}", kind);
    assert!(display.contains("invalid remote player handle"));
    assert!(display.contains("10"));
    assert!(display.contains("num_players is 2"));
}

#[test]
fn test_invalid_request_kind_invalid_spectator_handle() {
    let kind = InvalidRequestKind::InvalidSpectatorHandle {
        handle: PlayerHandle(3),
        num_players: 2,
    };
    let display = format!("{}", kind);
    assert!(display.contains("invalid spectator handle"));
    assert!(display.contains('3'));
    assert!(display.contains("num_players is 2"));
}

#[test]
fn test_invalid_request_kind_input_delay_too_large() {
    let kind = InvalidRequestKind::InputDelayTooLarge {
        delay_frames: 660,
        fps: 60,
        max_seconds_limit: 10,
    };
    let display = format!("{}", kind);
    assert!(display.contains("input delay"));
    assert!(display.contains("660"));
    assert!(display.contains("11.00s")); // 660 / 60 = 11.00
    assert!(display.contains("10s")); // max_seconds_limit
}

#[test]
fn test_invalid_request_kind_input_delay_too_large_with_zero_fps() {
    // Test the defensive branch that handles fps=0 without panicking
    let kind = InvalidRequestKind::InputDelayTooLarge {
        delay_frames: 100,
        fps: 0,
        max_seconds_limit: 10,
    };
    let display = format!("{}", kind);
    assert!(display.contains("input delay"));
    assert!(display.contains("100"));
    assert!(
        display.contains("inf"),
        "Should display infinity for zero fps: {display}"
    );
}

#[test]
fn test_new_variants_are_copy() {
    // Verify new variants remain Copy (important for hot path)
    let kind1 = InvalidRequestKind::DurationConfigOutOfRange {
        field: "test",
        min_ms: 0,
        max_ms: 100,
        actual_ms: 50,
    };
    let kind1_copy = kind1; // Copy
    assert_eq!(kind1, kind1_copy);

    let kind2 = InvalidRequestKind::InvalidLocalPlayerHandle {
        handle: PlayerHandle(1),
        num_players: 2,
    };
    let kind2_copy = kind2; // Copy
    assert_eq!(kind2, kind2_copy);

    let kind3 = InvalidRequestKind::InputDelayTooLarge {
        delay_frames: 10,
        fps: 60,
        max_seconds_limit: 1,
    };
    let kind3_copy = kind3; // Copy
    assert_eq!(kind3, kind3_copy);
}

// ==========================================
// Frame Arithmetic Error Tests
// ==========================================

#[test]
fn test_frame_arithmetic_overflow_display() {
    let err = FortressError::FrameArithmeticOverflow {
        frame: Frame::new(i32::MAX),
        operand: 1,
        operation: "add",
    };
    let display = format!("{}", err);
    assert!(display.contains("Frame arithmetic overflow"));
    assert!(display.contains("add"));
    assert!(display.contains('1'));
}

#[test]
fn test_frame_arithmetic_overflow_sub_display() {
    let err = FortressError::FrameArithmeticOverflow {
        frame: Frame::new(i32::MIN),
        operand: 1,
        operation: "sub",
    };
    let display = format!("{}", err);
    assert!(display.contains("Frame arithmetic overflow"));
    assert!(display.contains("sub"));
}

#[test]
fn test_frame_value_too_large_display() {
    let too_large = (i32::MAX as usize) + 1;
    let err = FortressError::FrameValueTooLarge { value: too_large };
    let display = format!("{}", err);
    assert!(display.contains("Frame value too large"));
    assert!(display.contains(&too_large.to_string()));
    assert!(display.contains(&i32::MAX.to_string()));
}

#[test]
fn test_frame_arithmetic_overflow_debug() {
    let err = FortressError::FrameArithmeticOverflow {
        frame: Frame::new(100),
        operand: 50,
        operation: "add",
    };
    let debug = format!("{:?}", err);
    assert!(debug.contains("FrameArithmeticOverflow"));
    assert!(debug.contains("100"));
    assert!(debug.contains("50"));
    assert!(debug.contains("add"));
}

#[test]
fn test_frame_value_too_large_debug() {
    let err = FortressError::FrameValueTooLarge { value: 12345 };
    let debug = format!("{:?}", err);
    assert!(debug.contains("FrameValueTooLarge"));
    assert!(debug.contains("12345"));
}

#[test]
fn test_frame_errors_are_clone_and_eq() {
    let err1 = FortressError::FrameArithmeticOverflow {
        frame: Frame::new(100),
        operand: 1,
        operation: "add",
    };
    let err1_clone = err1.clone();
    assert_eq!(err1, err1_clone);

    let err2 = FortressError::FrameValueTooLarge { value: 999 };
    let err2_clone = err2.clone();
    assert_eq!(err2, err2_clone);
}

// =========================================================================
// try_reserve_hint
// =========================================================================

#[test]
fn try_reserve_hint_none_upper_is_noop() {
    // Arrange
    let mut vec: Vec<u8> = Vec::new();

    // Act
    try_reserve_hint(&mut vec, None, 4);

    // Assert: no reservation requested, no capacity added.
    assert_eq!(vec.capacity(), 0);
}

#[test]
fn try_reserve_hint_some_upper_reserves_at_least_upper_times_per_item() {
    // Arrange
    let mut vec: Vec<u32> = Vec::new();

    // Act
    try_reserve_hint(&mut vec, Some(10), 3);

    // Assert: capacity covers upper * per_item = 30 elements.
    assert!(
        vec.capacity() >= 30,
        "expected capacity >= 30, got {}",
        vec.capacity()
    );
}

#[test]
fn try_reserve_hint_per_item_zero_reserves_nothing() {
    // Arrange
    let mut vec: Vec<u8> = Vec::new();

    // Act: per_item == 0 means a zero-byte request regardless of upper.
    try_reserve_hint(&mut vec, Some(usize::MAX), 0);

    // Assert
    assert_eq!(vec.capacity(), 0);
}

#[test]
fn try_reserve_hint_saturating_overflow_is_silent_noop_not_panic() {
    // Arrange: an adversarial size_hint that would overflow usize on
    // multiply must saturate (never panic/abort). The resulting impossible
    // reservation fails, and best-effort discards it silently.
    let mut vec: Vec<u64> = Vec::new();

    // Act: usize::MAX * 8 saturates to usize::MAX; the fallible reserve fails
    // and is ignored, leaving the vector untouched.
    try_reserve_hint(&mut vec, Some(usize::MAX), 8);

    // Assert: no panic, no abort, no capacity gained.
    assert_eq!(vec.capacity(), 0);
    assert_eq!(vec.len(), 0);
}
