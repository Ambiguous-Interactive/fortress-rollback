use super::*;

#[test]
fn test_encode_decode() {
    let ref_input = vec![0, 0, 0, 1];
    let inp0: Vec<u8> = vec![0, 0, 1, 0];
    let inp1: Vec<u8> = vec![0, 0, 1, 1];
    let inp2: Vec<u8> = vec![0, 1, 0, 0];
    let inp3: Vec<u8> = vec![0, 1, 0, 1];
    let inp4: Vec<u8> = vec![0, 1, 1, 0];

    let pend_inp = vec![inp0, inp1, inp2, inp3, inp4];

    let encoded = encode(&ref_input, pend_inp.iter());
    let decoded = decode(&ref_input, &encoded).unwrap();

    assert_eq!(pend_inp, decoded);
}

#[test]
fn test_encode_decode_empty() {
    let ref_input = vec![0, 0, 0, 0];
    let pend_inp: Vec<Vec<u8>> = vec![];

    let encoded = encode(&ref_input, pend_inp.iter());
    let decoded = decode(&ref_input, &encoded).unwrap();

    assert_eq!(pend_inp, decoded);
}

#[test]
fn test_encode_decode_identical_inputs() {
    let ref_input = vec![1, 2, 3, 4];
    let inp0: Vec<u8> = vec![1, 2, 3, 4]; // Same as reference
    let inp1: Vec<u8> = vec![1, 2, 3, 4];
    let inp2: Vec<u8> = vec![1, 2, 3, 4];

    let pend_inp = vec![inp0, inp1, inp2];

    let encoded = encode(&ref_input, pend_inp.iter());
    let decoded = decode(&ref_input, &encoded).unwrap();

    assert_eq!(pend_inp, decoded);
}

#[test]
fn test_delta_encode_xor_property() {
    // XOR property: a ^ a = 0, so identical bytes should produce zeros
    let ref_bytes = vec![0xFF, 0xAA, 0x55];
    let inputs = [vec![0xFF, 0xAA, 0x55]]; // identical to reference

    let encoded = delta_encode(&ref_bytes, inputs.iter());

    // All bytes should be zero due to XOR with itself
    assert!(encoded.iter().all(|&b| b == 0));
}

#[test]
fn test_delta_encode_inverse_property() {
    // XOR is its own inverse: (a ^ b) ^ b = a
    let ref_bytes = vec![0x12, 0x34, 0x56, 0x78];
    let input = vec![0xAB, 0xCD, 0xEF, 0x01];
    let inputs = vec![input];

    let encoded = delta_encode(&ref_bytes, inputs.iter());
    let decoded = delta_decode(&ref_bytes, &encoded).unwrap();

    assert_eq!(decoded, inputs);
}

#[test]
fn test_delta_decode_empty_reference_returns_error() {
    let ref_bytes: Vec<u8> = vec![];
    let data = vec![1, 2, 3];

    let result = delta_decode(&ref_bytes, &data);
    assert!(result.is_err());
}

#[test]
fn test_delta_decode_misaligned_data_returns_error() {
    let ref_bytes = vec![1, 2, 3, 4];
    let data = vec![1, 2, 3]; // Not a multiple of 4

    let result = delta_decode(&ref_bytes, &data);
    assert!(result.is_err());
}

#[test]
fn delta_decode_rejects_frame_count_above_cap() {
    let ref_bytes = vec![0];
    let data = vec![0; MAX_DELTA_DECODED_FRAMES + 1];

    let result = delta_decode(&ref_bytes, &data);

    assert_eq!(
        result,
        Err(CompressionError::DeltaDecode {
            reason: DeltaDecodeReason::DecodedFrameCountExceedsMaximum {
                frame_count: MAX_DELTA_DECODED_FRAMES + 1,
                max: MAX_DELTA_DECODED_FRAMES,
            }
        })
    );
}

#[test]
fn test_encode_mismatched_input_returns_empty_batch() {
    let ref_bytes = vec![1, 2, 3, 4];
    let bad_input = vec![1, 2]; // Wrong length

    let encoded = encode(&ref_bytes, std::iter::once(&bad_input));

    assert!(encoded.is_empty(), "encoded is expected to be empty");
}

#[test]
fn test_delta_encode_mismatched_input_returns_empty_batch() {
    let ref_bytes = vec![1, 2, 3, 4];
    let good_input = vec![5, 6, 7, 8];
    let bad_input = vec![1, 2]; // Wrong length
    let inputs = [good_input.clone(), bad_input, good_input];

    let encoded = delta_encode(&ref_bytes, inputs.iter());

    // The infallible convenience wrapper reports the violation and returns
    // an empty batch rather than silently dropping the mismatched frame.
    assert!(encoded.is_empty(), "encoded is expected to be empty");
}

// =========================================================================
// CompressionError Tests
// =========================================================================

#[test]
fn test_compression_error_rle_decode_display() {
    let err = CompressionError::RleDecode {
        reason: RleDecodeReason::TruncatedData {
            offset: 10,
            buffer_len: 5,
        },
    };
    let display = format!("{}", err);
    assert!(display.contains("RLE decode error"));
    assert!(display.contains("truncated data"));
}

#[test]
fn test_compression_error_delta_decode_display() {
    let err = CompressionError::DeltaDecode {
        reason: DeltaDecodeReason::EmptyReference,
    };
    let display = format!("{}", err);
    assert!(display.contains("delta decode error"));
    assert!(display.contains("reference bytes is empty"));
}

#[test]
fn test_delta_decode_reason_empty_reference() {
    let reason = DeltaDecodeReason::EmptyReference;
    let display = format!("{}", reason);
    assert!(display.contains("reference bytes is empty"));
}

#[test]
fn test_delta_decode_reason_data_length_mismatch() {
    let reason = DeltaDecodeReason::DataLengthMismatch {
        data_len: 7,
        reference_len: 4,
    };
    let display = format!("{}", reason);
    assert!(display.contains("data length 7"));
    assert!(display.contains("reference length 4"));
}

#[test]
fn test_delta_decode_reason_reference_index_out_of_bounds() {
    let reason = DeltaDecodeReason::ReferenceIndexOutOfBounds {
        index: 5,
        length: 4,
    };
    let display = format!("{}", reason);
    assert!(display.contains("reference bytes index 5"));
    assert!(display.contains("length: 4"));
}

#[test]
fn test_delta_decode_reason_data_index_out_of_bounds() {
    let reason = DeltaDecodeReason::DataIndexOutOfBounds {
        index: 10,
        length: 8,
    };
    let display = format!("{}", reason);
    assert!(display.contains("data index 10"));
    assert!(display.contains("length: 8"));
}

#[test]
fn test_delta_decode_reason_allocation_failed() {
    let reason = DeltaDecodeReason::AllocationFailed {
        context: "test",
        requested_elements: 42,
    };
    let display = format!("{}", reason);
    assert!(display.contains("failed to reserve"));
    assert!(display.contains("test"));
    assert!(display.contains("42"));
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
fn test_delta_decode_reason_unknown() {
    let reason = DeltaDecodeReason::Unknown;
    let display = format!("{}", reason);
    assert!(display.contains("unknown delta decode error"));
}

#[test]
fn test_delta_decode_reason_is_copy() {
    let reason = DeltaDecodeReason::EmptyReference;
    let reason2 = reason;
    assert_eq!(reason, reason2);

    let reason_with_data = DeltaDecodeReason::DataLengthMismatch {
        data_len: 10,
        reference_len: 4,
    };
    let reason_with_data2 = reason_with_data;
    assert_eq!(reason_with_data, reason_with_data2);

    let reason_with_cap = DeltaDecodeReason::DecodedFrameCountExceedsMaximum {
        frame_count: 4097,
        max: 4096,
    };
    let reason_with_cap2 = reason_with_cap;
    assert_eq!(reason_with_cap, reason_with_cap2);
}

#[test]
fn test_compression_error_equality() {
    let err1 = CompressionError::DeltaDecode {
        reason: DeltaDecodeReason::EmptyReference,
    };
    let err2 = CompressionError::DeltaDecode {
        reason: DeltaDecodeReason::EmptyReference,
    };
    let err3 = CompressionError::RleDecode {
        reason: RleDecodeReason::BitfieldIndexOutOfBounds,
    };

    assert_eq!(err1, err2);
    assert_ne!(err1, err3);
}

#[test]
fn test_compression_error_is_copy() {
    let err = CompressionError::DeltaDecode {
        reason: DeltaDecodeReason::EmptyReference,
    };
    let err2 = err; // Copy
    assert_eq!(err, err2);

    let rle_err = CompressionError::RleDecode {
        reason: RleDecodeReason::BitfieldIndexOutOfBounds,
    };
    let rle_err2 = rle_err; // Copy
    assert_eq!(rle_err, rle_err2);
}

#[test]
fn test_compression_error_to_fortress_error() {
    // Test DeltaDecode conversion
    let delta_err = CompressionError::DeltaDecode {
        reason: DeltaDecodeReason::EmptyReference,
    };
    let fortress_err: FortressError = delta_err.into();
    match fortress_err {
        FortressError::InternalErrorStructured {
            kind: InternalErrorKind::DeltaDecodeError { reason },
        } => {
            assert_eq!(reason, DeltaDecodeReason::EmptyReference);
        },
        _ => panic!("Expected InternalErrorStructured with DeltaDecodeError"),
    }

    // Test RleDecode conversion
    let rle_err = CompressionError::RleDecode {
        reason: RleDecodeReason::BitfieldIndexOutOfBounds,
    };
    let fortress_err: FortressError = rle_err.into();
    match fortress_err {
        FortressError::InternalErrorStructured {
            kind: InternalErrorKind::RleDecodeError { reason },
        } => {
            assert_eq!(reason, RleDecodeReason::BitfieldIndexOutOfBounds);
        },
        _ => panic!("Expected InternalErrorStructured with RleDecodeError"),
    }
}

#[test]
fn test_delta_decode_returns_structured_error_for_empty_ref() {
    let result = delta_decode(&[], &[1, 2, 3, 4]);
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(
        err,
        CompressionError::DeltaDecode {
            reason: DeltaDecodeReason::EmptyReference
        }
    ));
}

#[test]
fn test_delta_decode_returns_structured_error_for_length_mismatch() {
    let result = delta_decode(&[1, 2, 3, 4], &[1, 2, 3]); // 3 is not multiple of 4
    assert!(result.is_err());
    let err = result.unwrap_err();
    match err {
        CompressionError::DeltaDecode {
            reason:
                DeltaDecodeReason::DataLengthMismatch {
                    data_len,
                    reference_len,
                },
        } => {
            assert_eq!(data_len, 3);
            assert_eq!(reference_len, 4);
        },
        _ => panic!("Expected DataLengthMismatch error"),
    }
}

// =========================================================================
// map_rle_error Helper Tests
// =========================================================================

/// Tests that `map_rle_error` correctly extracts a known `RleDecodeReason`
/// from a `FortressError::InternalErrorStructured` with `RleDecodeError`.
#[test]
fn test_map_rle_error_extracts_known_reason() {
    let error = FortressError::InternalErrorStructured {
        kind: InternalErrorKind::RleDecodeError {
            reason: RleDecodeReason::BitfieldIndexOutOfBounds,
        },
    };

    let result = map_rle_error(error);

    assert_eq!(
        result,
        CompressionError::RleDecode {
            reason: RleDecodeReason::BitfieldIndexOutOfBounds
        }
    );
}

/// Tests that `map_rle_error` falls back to `RleDecodeReason::Unknown`
/// when the `FortressError` is not an RLE decode error.
#[test]
fn test_map_rle_error_fallback_for_non_rle_error() {
    // Use a FortressError variant that is NOT an RleDecodeError
    let error = FortressError::InternalErrorStructured {
        kind: InternalErrorKind::BufferIndexOutOfBounds,
    };

    let result = map_rle_error(error);

    assert_eq!(
        result,
        CompressionError::RleDecode {
            reason: RleDecodeReason::Unknown
        }
    );
}

#[test]
fn test_map_rle_error_preserves_all_rle_reasons() {
    let reasons = [
        RleDecodeReason::BitfieldIndexOutOfBounds,
        RleDecodeReason::DestinationSliceOutOfBounds,
        RleDecodeReason::SourceSliceOutOfBounds,
        RleDecodeReason::TruncatedData {
            offset: 5,
            buffer_len: 3,
        },
        RleDecodeReason::MalformedVarint { offset: 2 },
        RleDecodeReason::DecodedLengthExceedsMaximum {
            decoded_len: 999,
            max: 64,
        },
        RleDecodeReason::AllocationFailed { requested_len: 42 },
        RleDecodeReason::Unknown,
    ];

    for reason in reasons {
        let error = FortressError::InternalErrorStructured {
            kind: InternalErrorKind::RleDecodeError { reason },
        };
        let result = map_rle_error(error);
        assert_eq!(result, CompressionError::RleDecode { reason });
    }
}

/// Verifies that `decode()` rejects an RLE decompression bomb (a tiny
/// packet claiming a huge decoded length) rather than attempting an
/// unbounded allocation that would abort the process.
#[test]
fn decode_rle_bomb_through_compression_returns_rle_error() {
    // Arrange: a single contiguous-run header claiming a length far above
    // the cap. Reuse the public rle internals to build the varint.
    let bomb_len = (crate::rle::DEFAULT_MAX_DECODED_LEN as u64) + 1;
    let header = (bomb_len << 2) | 1; // repeat=1, bit=0 (zero fill)
    let bomb = {
        // LEB128-encode the header inline (varint module is private to rle).
        let mut buf = Vec::new();
        let mut value = header;
        while value >= 0x80 {
            buf.push((value as u8) | 0x80);
            value >>= 7;
        }
        buf.push(value as u8);
        buf
    };
    let reference = &[0x01, 0x02, 0x03, 0x04];

    // Act
    let result = decode(reference, &bomb);

    // Assert: surfaced as the structured RLE bound error.
    match result {
        Err(CompressionError::RleDecode { reason }) => {
            assert!(
                matches!(reason, RleDecodeReason::DecodedLengthExceedsMaximum { .. }),
                "expected DecodedLengthExceedsMaximum, got: {:?}",
                reason
            );
        },
        other => panic!("expected RleDecode error, got: {:?}", other),
    }
}

/// #898: skipping a stale prefix returns exactly the matching suffix of
/// the full decode, at every offset including past the end, and the
/// whole batch is still validated, so a malformed packet fails the same
/// way whatever the offset.
#[test]
fn decode_from_returns_the_suffix_and_validates_the_whole_batch() {
    let reference = vec![1, 2, 3];
    let inputs = [vec![3, 4, 5], vec![5, 6, 7], vec![9, 9, 9], vec![0, 1, 2]];
    let encoded = try_encode(&reference, inputs.iter()).unwrap();
    let full = decode_with_max_len(&reference, &encoded, 64).unwrap();
    assert_eq!(full, inputs.to_vec());
    for first_frame in 0..=inputs.len() + 2 {
        let suffix = decode_with_max_len_from(&reference, &encoded, 64, first_frame).unwrap();
        let expected = full.get(first_frame..).unwrap_or_default().to_vec();
        assert_eq!(suffix, expected, "first_frame {first_frame}");
        assert!(
            suffix.capacity() <= expected.len().max(1),
            "first_frame {first_frame}"
        );
    }

    // A batch that is not a whole number of frames fails at every offset,
    // even one that would skip every frame.
    // 12 encoded bytes are not a multiple of a 5-byte reference.
    let short_reference = vec![1, 2, 3, 4, 5];
    for first_frame in [0, 1, 5] {
        assert!(matches!(
            decode_with_max_len_from(&short_reference, &encoded, 64, first_frame),
            Err(CompressionError::DeltaDecode {
                reason: DeltaDecodeReason::DataLengthMismatch { .. }
            })
        ));
    }
    // The decoded-length limit still covers the whole batch.
    assert!(matches!(
        decode_with_max_len_from(&reference, &encoded, 11, 3),
        Err(CompressionError::RleDecode {
            reason: RleDecodeReason::DecodedLengthExceedsMaximum { .. }
        })
    ));
}

#[test]
fn decode_with_max_len_uses_caller_configured_limit() {
    let reference = vec![1, 2];
    let inputs = [vec![3, 4], vec![5, 6]];
    let encoded = try_encode(&reference, inputs.iter()).unwrap();

    let low_limit_result = decode_with_max_len(&reference, &encoded, 3);

    assert!(matches!(
        low_limit_result,
        Err(CompressionError::RleDecode {
            reason: RleDecodeReason::DecodedLengthExceedsMaximum { .. }
        })
    ));
    let decoded = decode_with_max_len(&reference, &encoded, 4).unwrap();
    assert_eq!(decoded, inputs.to_vec());
}

/// Integration test: verifies that `decode()` returns the expected error
/// when given malformed RLE data.
#[test]
fn test_decode_with_malformed_rle_data_returns_rle_error() {
    // Create malformed RLE data that triggers a TruncatedData error.
    // RLE varint format: bit0=repeat flag, remaining bits=length
    // 0x04 means: repeat=0 (bit0=0), len=2 (0x04 >> 1 = 2)
    // This says "copy 2 literal bytes" but provides none, causing truncation.
    let malformed_rle_data: &[u8] = &[0x04];
    let reference = &[0x01, 0x02, 0x03, 0x04];

    let result = decode(reference, malformed_rle_data);

    assert!(result.is_err());
    let err = result.unwrap_err();
    match err {
        CompressionError::RleDecode { reason } => {
            // The RLE decoder should detect the truncation and return a
            // TruncatedData error with the offset that exceeded the buffer.
            assert!(
                matches!(reason, RleDecodeReason::TruncatedData { .. }),
                "Expected TruncatedData error, got: {:?}",
                reason
            );
        },
        CompressionError::DeltaDecode { .. } => {
            panic!("Expected RleDecode error, got DeltaDecode");
        },
    }
}

// =========================================================================
// try_delta_encode: bulk-reservation + untrusted size_hint hardening
// =========================================================================

use super::test_support::lying;

#[test]
fn try_delta_encode_multi_input_output_is_byte_identical_and_preallocated() {
    // Arrange
    let ref_bytes = vec![0x01, 0x02, 0x03, 0x04];
    let inputs = vec![
        vec![0x10, 0x20, 0x30, 0x40],
        vec![0xFF, 0x00, 0xFF, 0x00],
        vec![0x01, 0x02, 0x03, 0x04],
    ];
    // Expected output: per-input XOR against the reference, concatenated.
    let mut expected = Vec::new();
    for input in &inputs {
        for (r, i) in ref_bytes.iter().zip(input.iter()) {
            expected.push(r ^ i);
        }
    }

    // Act: an ExactSizeIterator (slice iter) gives a tight upper bound.
    let encoded = try_delta_encode(&ref_bytes, inputs.iter())
        .expect("encode should succeed for matching lengths");

    // Assert: byte-identical output and a single up-front allocation that
    // already covers the full output (no doubling re-grow needed).
    assert_eq!(encoded, expected);
    assert!(
        encoded.capacity() >= expected.len(),
        "expected capacity >= {}, got {}",
        expected.len(),
        encoded.capacity()
    );
}

#[test]
fn try_encode_with_scratch_is_byte_identical_and_reuses_the_delta_buffer() {
    let ref_bytes = vec![0x01, 0x02, 0x03, 0x04];
    let inputs = [
        vec![0x10, 0x20, 0x30, 0x40],
        vec![0xFF, 0x00, 0xFF, 0x00],
        vec![0x01, 0x02, 0x03, 0x04],
    ];
    let expected = try_encode(&ref_bytes, inputs.iter()).expect("reference encode");

    let mut scratch = Vec::new();
    let first =
        try_encode_with_scratch(&ref_bytes, inputs.iter(), &mut scratch).expect("scratch encode");
    assert_eq!(first, expected, "scratch path must preserve the wire bytes");
    let warmed_capacity = scratch.capacity();
    assert!(
        warmed_capacity > 0,
        "the first encode must warm the scratch"
    );

    let second = try_encode_with_scratch(&ref_bytes, inputs.iter(), &mut scratch)
        .expect("second scratch encode");
    assert_eq!(second, expected);
    assert_eq!(
        scratch.capacity(),
        warmed_capacity,
        "a warmed scratch buffer must not reallocate"
    );
}

#[test]
fn try_delta_encode_underreporting_hint_still_correct() {
    // Arrange: a size_hint that under-reports (claims 1 upper but yields 3).
    let ref_bytes = vec![0xAA, 0xBB];
    let inputs = vec![vec![0x01, 0x02], vec![0x03, 0x04], vec![0x05, 0x06]];
    let mut expected = Vec::new();
    for input in &inputs {
        for (r, i) in ref_bytes.iter().zip(input.iter()) {
            expected.push(r ^ i);
        }
    }

    // Act
    let encoded = try_delta_encode(&ref_bytes, lying(&inputs, Some(1)))
        .expect("under-reporting hint must not break correctness");

    // Assert: the in-loop fallible growth guard handled the extra inputs.
    assert_eq!(encoded, expected);
}

#[test]
fn try_delta_encode_absent_hint_still_correct() {
    // Arrange: size_hint upper bound is None.
    let ref_bytes = vec![0x0F, 0xF0];
    let inputs = vec![vec![0x11, 0x22], vec![0x33, 0x44]];
    let mut expected = Vec::new();
    for input in &inputs {
        for (r, i) in ref_bytes.iter().zip(input.iter()) {
            expected.push(r ^ i);
        }
    }

    // Act
    let encoded = try_delta_encode(&ref_bytes, lying(&inputs, None))
        .expect("absent hint must rely on per-iteration growth");

    // Assert
    assert_eq!(encoded, expected);
}

#[test]
fn try_delta_encode_absurd_hint_still_encodes_correctly() {
    // Arrange: an adversarial upper bound of usize::MAX would, multiplied by
    // the reference length, request an impossible allocation. The bulk
    // pre-reservation is best-effort, so this impossible request is silently
    // discarded and the in-loop guard encodes correctly anyway.
    let ref_bytes = vec![0x01, 0x02, 0x03, 0x04];
    let inputs = vec![vec![0x10, 0x20, 0x30, 0x40]];

    // Act
    let result = try_delta_encode(&ref_bytes, lying(&inputs, Some(usize::MAX)));

    // Assert: correct XOR output, never an abort or a spurious error.
    assert_eq!(result, Ok(vec![0x11, 0x22, 0x33, 0x44]));
}

#[test]
fn delta_encode_absurd_hint_still_encodes_correctly() {
    // Arrange: the infallible wrapper must produce the correct encoding even
    // for an adversarial size_hint -- the best-effort bulk reservation
    // cannot change the output, and growth stays panic-free.
    let ref_bytes = vec![0x01, 0x02, 0x03, 0x04];
    let inputs = vec![vec![0x10, 0x20, 0x30, 0x40]];

    // Act
    let encoded = delta_encode(&ref_bytes, lying(&inputs, Some(usize::MAX)));

    // Assert
    assert_eq!(encoded, vec![0x11, 0x22, 0x33, 0x44]);
}

#[test]
fn try_delta_encode_length_mismatched_inputs_are_rejected() {
    // Arrange: a mismatched-length input must reject the whole batch.
    // Silently skipping it would collapse the frame stream.
    let ref_bytes = vec![0x01, 0x02, 0x03];
    let inputs = [
        vec![0x10, 0x20], // wrong length -> reject
        vec![0xAA, 0xBB, 0xCC],
    ];

    // Act
    let err = try_delta_encode(&ref_bytes, inputs.iter())
        .expect_err("mismatched input length must reject the batch");

    // Assert
    assert!(matches!(
        err,
        FortressError::InternalErrorStructured {
            kind: InternalErrorKind::DeltaEncodeInputLengthMismatch {
                input_len: 2,
                reference_len: 3
            }
        }
    ));
}

#[test]
fn try_delta_encode_empty_iterator_yields_empty_output() {
    // Arrange
    let ref_bytes = vec![0x01, 0x02, 0x03, 0x04];
    let inputs: Vec<Vec<u8>> = Vec::new();

    // Act
    let encoded =
        try_delta_encode(&ref_bytes, inputs.iter()).expect("empty input must produce empty output");

    // Assert
    assert_eq!(encoded, Vec::<u8>::new());
}

#[test]
fn try_delta_encode_empty_reference_is_rejected() {
    // Arrange: receivers reject empty references, so senders must not emit
    // batches based on one.
    let ref_bytes: Vec<u8> = Vec::new();
    let inputs = [Vec::<u8>::new()];

    // Act
    let err = try_delta_encode(&ref_bytes, inputs.iter())
        .expect_err("empty reference must reject the batch");

    // Assert
    assert!(matches!(
        err,
        FortressError::InternalErrorStructured {
            kind: InternalErrorKind::DeltaEncodeEmptyReference
        }
    ));
}
