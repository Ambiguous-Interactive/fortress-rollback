use super::*;
use crate::InvalidRequestKind;

// ================
// Test-only types
// ================

/// Test-only error type for RLE decoding failures.
///
/// This struct is only used in tests to verify error display formatting.
/// Production code uses the structured `RleDecodeReason` variants via
/// `FortressError::InternalErrorStructured`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RleDecodeError {
    message: String,
}

impl RleDecodeError {
    /// Creates a new RLE decode error with the given message.
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for RleDecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RLE decode error: {}", self.message)
    }
}

impl std::error::Error for RleDecodeError {}

// ================
// Varint tests
// ================

/// Test-only replacement for the extracted `encode_to_vec` helper: the
/// production seam intentionally keeps the varint module allocation-free.
fn encode_to_vec(value: u64) -> Vec<u8> {
    let mut buf = [0_u8; 10];
    let written = varint::encode(value, &mut buf);
    buf[..written].to_vec()
}

/// Decodes a valid varint without requiring `Debug` on the error type
/// (the `Debug` derive is deliberately absent so the production module
/// extracts through Aeneas).
fn decode_varint_ok(buf: &[u8], offset: usize) -> (u64, usize) {
    match varint::decode(buf, offset) {
        Ok(decoded) => decoded,
        Err(varint::VarintError::Truncated { .. } | varint::VarintError::Malformed { .. }) => {
            panic!("expected a valid varint")
        },
    }
}

#[test]
fn test_varint_encode_decode_zero() {
    let mut buf = [0u8; 10];
    let written = varint::encode(0, &mut buf);
    assert_eq!(written, 1);
    assert_eq!(buf[0], 0);

    let (decoded, consumed) = decode_varint_ok(&buf, 0);
    assert_eq!(decoded, 0);
    assert_eq!(consumed, 1);
}

#[test]
fn test_varint_encode_decode_small() {
    for value in 1..128u64 {
        let mut buf = [0u8; 10];
        let written = varint::encode(value, &mut buf);
        assert_eq!(written, 1, "value {} should encode to 1 byte", value);

        let (decoded, consumed) = decode_varint_ok(&buf, 0);
        assert_eq!(decoded, value);
        assert_eq!(consumed, 1);
    }
}

#[test]
fn test_varint_encode_decode_medium() {
    for value in [128u64, 255, 256, 1000, 16383, 16384] {
        let encoded = encode_to_vec(value);
        let (decoded, consumed) = decode_varint_ok(&encoded, 0);
        assert_eq!(decoded, value, "Failed for value {}", value);
        assert_eq!(consumed, encoded.len());
    }
}

#[test]
fn test_varint_encode_decode_large() {
    for value in [u32::MAX as u64, u64::MAX / 2, u64::MAX] {
        let encoded = encode_to_vec(value);
        let (decoded, _consumed) = decode_varint_ok(&encoded, 0);
        assert_eq!(decoded, value, "Failed for value {}", value);
    }
}

#[test]
fn test_varint_encoded_len() {
    assert_eq!(varint::encoded_len(0), 1);
    assert_eq!(varint::encoded_len(1), 1);
    assert_eq!(varint::encoded_len(127), 1);
    assert_eq!(varint::encoded_len(128), 2);
    assert_eq!(varint::encoded_len(16383), 2);
    assert_eq!(varint::encoded_len(16384), 3);
}

// ================
// RLE encode/decode tests
// ================

#[test]
fn test_encode_decode_empty() {
    let data: Vec<u8> = vec![];
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn try_encode_distinguishes_valid_empty_output_from_allocation_failure() {
    let empty = try_encode([]).expect("empty input is valid");
    assert!(empty.is_empty(), "empty is expected to be empty");

    let error = try_encode_with_offset_and_reserve(&[1_u8], 0, |_, _| {
        Vec::<u8>::new().try_reserve(usize::MAX)
    })
    .expect_err("injected allocation refusal must be observable");
    assert!(matches!(
        error,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::AllocationFailed {
                context: "rle.encode",
                requested_elements: 2,
            },
        }
    ));
}

#[test]
fn test_encode_decode_all_zeros() {
    let data = vec![0u8; 100];
    let encoded = encode(&data);
    // Should compress well
    assert!(encoded.len() < data.len(), "Should compress zeros");
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn test_encode_decode_all_ones() {
    let data = vec![255u8; 100];
    let encoded = encode(&data);
    // Should compress well
    assert!(encoded.len() < data.len(), "Should compress 0xFF bytes");
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn test_encode_decode_mixed() {
    let data = vec![0, 0, 0, 0, 255, 255, 1, 2, 3, 4, 0, 0];
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn test_encode_decode_no_compression() {
    // Data with no repeated 0x00 or 0xFF bytes
    let data: Vec<u8> = (1..=50).collect();
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn test_encode_decode_alternating() {
    let mut data = Vec::new();
    for _ in 0..10 {
        data.extend_from_slice(&[0, 0, 0, 0]);
        data.extend_from_slice(&[255, 255, 255, 255]);
    }
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn test_encode_decode_single_byte() {
    for byte in [0u8, 1, 127, 128, 254, 255] {
        let data = vec![byte];
        let encoded = encode(&data);
        let decoded = decode(&encoded).unwrap();
        assert_eq!(data, decoded, "Failed for byte {}", byte);
    }
}

#[test]
fn test_encode_decode_xor_pattern() {
    // This is similar to what the compression module uses
    let reference = [1u8, 2, 3, 4];
    let inputs: Vec<Vec<u8>> = vec![
        vec![1, 2, 3, 5], // XOR = [0, 0, 0, 1]
        vec![1, 2, 4, 4], // XOR = [0, 0, 1, 0]
        vec![1, 3, 3, 4], // XOR = [0, 1, 0, 0]
    ];

    // XOR encode (simulating delta_encode)
    let mut xor_data = Vec::new();
    for input in &inputs {
        for (r, i) in reference.iter().zip(input.iter()) {
            xor_data.push(r ^ i);
        }
    }

    let encoded = encode(&xor_data);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(xor_data, decoded);
}

#[test]
fn test_compression_ratio() {
    // Long run of zeros should compress very well
    let data = vec![0u8; 1000];
    let encoded = encode(&data);
    // Should be just a few bytes (varint for length)
    assert!(
        encoded.len() < 10,
        "1000 zeros should compress to < 10 bytes, got {}",
        encoded.len()
    );
}

#[test]
fn test_decode_invalid_truncated() {
    // 1..=100 is entirely non-contiguous: the encoding declares the full
    // 100-byte payload after a length varint. Cutting the payload short
    // must be rejected, never silently accepted as a partial decode.
    let data: Vec<u8> = (1..=100).collect();
    let encoded = encode(&data);
    assert!(encoded.len() > 5);

    let result = decode(&encoded[..5]);
    assert!(
        result.is_err(),
        "a truncated non-contiguous payload must fail, got {result:?}"
    );
}

#[test]
fn test_encode_preserves_trailing_zeros() {
    let data = vec![1, 2, 3, 0, 0, 0];
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn test_roundtrip_random_patterns() {
    // Test various patterns that might occur in game input compression
    let patterns: Vec<Vec<u8>> = vec![
        vec![0, 0, 0, 1, 0, 0, 0], // sparse set bit
        vec![255, 255, 0, 0, 255, 255],
        vec![1, 0, 0, 0, 0, 0, 0, 0, 1],
        vec![128, 64, 32, 16, 8, 4, 2, 1],
        (0..255).collect(), // all byte values
    ];

    for (i, pattern) in patterns.iter().enumerate() {
        let encoded = encode(pattern);
        let decoded = decode(&encoded).unwrap();
        assert_eq!(pattern, &decoded, "Pattern {} failed roundtrip", i);
    }
}

#[test]
fn test_encode_len_matches_actual() {
    let test_cases: Vec<Vec<u8>> = vec![
        vec![],
        vec![0],
        vec![255],
        vec![1, 2, 3],
        vec![0, 0, 0, 0],
        vec![255, 255, 255, 255],
        vec![0, 1, 0, 1, 0],
        (0..100).collect(),
    ];

    for data in test_cases {
        let predicted = encode_len_with_offset(&data, 0);
        let encoded = encode(&data);
        assert_eq!(
            predicted,
            encoded.len(),
            "Length mismatch for data {:?}",
            data
        );
    }
}

/// Straightforward cursor form of the encoder, kept only as the
/// characterization oracle for [`write_encoded`] (pre-#727 shape).
fn reference_write_encoded(slice: &[u8], enc: &mut Vec<u8>) {
    let mut cursor = 0_usize;
    while let Some(&byte) = slice.get(cursor) {
        let start = cursor;
        cursor += 1;
        if byte == 0 || byte == 255 {
            while slice.get(cursor) == Some(&byte) {
                cursor += 1;
            }
            write_contiguous(enc, (cursor - start) as u64, byte);
        } else {
            while let Some(&next) = slice.get(cursor) {
                if next == 0 || next == 255 {
                    break;
                }
                cursor += 1;
            }
            write_noncontiguous_slice(enc, slice.get(start..cursor).unwrap_or_default());
        }
    }
}

#[test]
#[cfg(any(debug_assertions, feature = "paranoid"))]
fn scan_advance_budget_allows_exactly_the_input_length() {
    // #787: the debug/paranoid budget is the control that keeps a mutated
    // advance from spinning the scan. Exactly input_len advances are valid
    // (one per input byte); the next one stops the scan.
    let mut scanned = 0_usize;
    for _ in 0..3 {
        assert!(
            charge_scan_advance(&mut scanned, 3),
            "every advance within the input length must be allowed"
        );
    }
    assert!(
        !charge_scan_advance(&mut scanned, 3),
        "an advance past the input length must stop the scan"
    );
}

#[test]
fn write_encoded_matches_the_cursor_reference_on_exhaustive_short_inputs() {
    // Differential oracle: every byte string of length 0..=6 over the
    // run-relevant alphabet, compared byte-for-byte against the pre-#727
    // cursor implementation. This also covers every run/transition shape
    // the fast scan can take at the input boundary.
    let alphabet = [0_u8, 1, 254, 255];
    let mut checked = 0_usize;
    for len in 0..=6 {
        let combinations = alphabet.len().pow(len as u32);
        for mut index in 0..combinations {
            let mut input = Vec::with_capacity(len);
            for _ in 0..len {
                input.push(alphabet[index % alphabet.len()]);
                index /= alphabet.len();
            }

            let mut expected = Vec::new();
            reference_write_encoded(&input, &mut expected);
            assert_eq!(
                encode(&input),
                expected,
                "encoding diverged from the cursor reference for {input:?}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 5_461, "exhaustive input count changed");
}

#[test]
fn write_encoded_matches_the_cursor_reference_on_deterministic_patterns() {
    // Longer mixed patterns exercise multi-run scans past the single-pass
    // limit, including long zero/0xFF runs and interleaved raw bytes.
    let mut state = 0x1234_5678_u32;
    let mut inputs = Vec::new();
    for size in [7, 31, 64, 255, 256, 4096, 4097] {
        let mut input = Vec::with_capacity(size);
        for _ in 0..size {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            input.push(match state % 5 {
                0 => 0,
                1 => 255,
                2 => 254,
                _ => (state >> 24) as u8,
            });
        }
        inputs.push(input);
    }
    inputs.push(vec![0_u8; 4096]);
    inputs.push(vec![255_u8; 4096]);
    inputs.push((1..=250).collect());

    for input in inputs {
        let mut expected = Vec::new();
        reference_write_encoded(&input, &mut expected);
        assert_eq!(
            encode(&input),
            expected,
            "encoding diverged from the cursor reference for a {}-byte pattern",
            input.len()
        );
    }
}

/// Tab-separated golden corpus produced by
/// `scripts/dev/rle_encode_golden.py`.
///
/// Kept as data rather than Rust literals so regenerating it yields a
/// reviewable diff instead of `rustfmt` reflow, and so the large boundary
/// inputs stay readable.
use super::encode_golden::ENCODE_GOLDEN_TSV;

/// Decodes an even-length lowercase hex string from the golden corpus.
fn decode_golden_hex(digits: &str) -> Vec<u8> {
    assert!(
        digits.len() % 2 == 0,
        "golden corpus hex must have an even number of digits: {digits:?}"
    );
    digits
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair).expect("golden hex digits are ASCII");
            u8::from_str_radix(text, 16).expect("golden hex digits are [0-9a-f]")
        })
        .collect()
}

/// Expands one `<directive>:<body>` input spec from the golden corpus.
fn materialize_golden_input(spec: &str) -> Vec<u8> {
    let (directive, body) = spec
        .split_once(':')
        .expect("golden input spec has a directive prefix");
    match directive {
        "hex" => decode_golden_hex(body),
        "run" => {
            let (byte_text, count_text) = body
                .split_once(':')
                .expect("run spec is <byte hex>:<count>");
            let byte = decode_golden_hex(byte_text);
            assert_eq!(byte.len(), 1, "run spec byte must be exactly one byte");
            vec![byte[0]; count_text.parse().expect("run count is decimal")]
        },
        "parts" => body
            .split(';')
            .flat_map(|part| {
                let (byte_text, count_text) = part
                    .split_once(':')
                    .expect("part spec is <byte hex>:<count>");
                let byte = decode_golden_hex(byte_text);
                assert_eq!(byte.len(), 1, "part spec byte must be exactly one byte");
                std::iter::repeat_n(byte[0], count_text.parse().expect("part count is decimal"))
            })
            .collect(),
        other => panic!("unknown golden input directive: {other}"),
    }
}

#[test]
fn encode_matches_the_independent_golden_corpus() {
    // Third witness for the encoder, independent of this crate's own logic:
    // the expected bytes come from a Python re-implementation of the wire
    // format documented at the top of this module. A mistake copied into
    // both `write_encoded` and its in-file `reference_write_encoded` helper
    // would satisfy the differential tests but still diverge here (#786).
    let mut checked = 0_usize;
    for raw_line in ENCODE_GOLDEN_TSV.lines() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(
            fields.len(),
            3,
            "golden row must have three tab-separated fields: {line:?}"
        );
        let (name, spec, expected_hex) = (fields[0], fields[1], fields[2]);

        let input = materialize_golden_input(spec);
        let encoded = encode(&input);
        let expected = if expected_hex == "-" {
            Vec::new()
        } else {
            decode_golden_hex(expected_hex)
        };

        assert_eq!(
            encoded,
            expected,
            "encoding diverged from the independent golden corpus for \
             {name} ({} input bytes)",
            input.len()
        );
        checked += 1;
    }
    assert_eq!(checked, 30, "golden corpus case count changed");
}

// ======================
// Mutation testing gaps
// ======================

#[test]
fn test_rle_decode_error_display() {
    let err = RleDecodeError::new("test error message");
    let display = format!("{}", err);
    assert!(display.contains("test error message"));
    assert!(display.contains("RLE decode error"));
}

#[test]
fn test_contiguous_zeros_vs_ones_distinguished() {
    // This tests that the bit flag (|= 2) correctly distinguishes 0x00 from 0xFF
    let zeros = vec![0u8; 10];
    let ones = vec![255u8; 10];

    let encoded_zeros = encode(&zeros);
    let encoded_ones = encode(&ones);

    // They should encode differently (the bit flag differs)
    assert_ne!(
        encoded_zeros, encoded_ones,
        "0x00 and 0xFF runs should encode differently"
    );

    // Both should decode correctly
    let decoded_zeros = decode(&encoded_zeros).unwrap();
    let decoded_ones = decode(&encoded_ones).unwrap();

    assert_eq!(zeros, decoded_zeros);
    assert_eq!(ones, decoded_ones);
}

#[test]
fn test_contiguous_bit_flag_in_encoding() {
    // Verify the exact encoding format: value = len << 2 | bit << 1 | 1
    // For zeros: value = len << 2 | 0 << 1 | 1 = len << 2 | 1
    // For ones:  value = len << 2 | 1 << 1 | 1 = len << 2 | 3

    let zeros = vec![0u8; 4]; // len=4, expected varint value = 4<<2 | 1 = 17
    let encoded_zeros = encode(&zeros);
    assert_eq!(encoded_zeros.len(), 1);
    assert_eq!(encoded_zeros[0], 17); // 0b10001

    let ones = vec![255u8; 4]; // len=4, expected varint value = 4<<2 | 3 = 19
    let encoded_ones = encode(&ones);
    assert_eq!(encoded_ones.len(), 1);
    assert_eq!(encoded_ones[0], 19); // 0b10011
}

#[test]
fn test_noncontiguous_start_after_first_byte() {
    // Test the condition: if !contiguous && i > 0
    // This tests that non-contiguous sequences starting after index 0 are handled
    let data = vec![1, 2, 3]; // All non-zero, non-255
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);

    // Verify the encoding format: value = len << 1 | 0
    // len=3, value = 3 << 1 | 0 = 6
    assert_eq!(encoded[0], 6);
    assert_eq!(&encoded[1..], &[1, 2, 3]);
}

#[test]
fn test_mixed_contiguous_noncontiguous_boundary() {
    // Test transitions at exact boundaries
    let data = vec![0, 1]; // Contiguous zero, then non-contiguous 1
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);

    let data2 = vec![1, 0]; // Non-contiguous 1, then contiguous zero
    let encoded2 = encode(&data2);
    let decoded2 = decode(&encoded2).unwrap();
    assert_eq!(data2, decoded2);
}

#[test]
fn test_encode_len_with_various_patterns() {
    // Test encode_len_with_offset with various patterns to ensure correctness
    let patterns: Vec<Vec<u8>> = vec![
        vec![1],                          // Single non-contiguous
        vec![0],                          // Single contiguous zero
        vec![255],                        // Single contiguous one
        vec![1, 2],                       // Two non-contiguous
        vec![0, 0],                       // Two contiguous zeros
        vec![255, 255],                   // Two contiguous ones
        vec![0, 1],                       // Mixed
        vec![1, 0],                       // Mixed reversed
        vec![0, 0, 0, 1, 2, 3, 255, 255], // Complex mix
    ];

    for pattern in patterns {
        let predicted = encode_len_with_offset(&pattern, 0);
        let actual = encode(&pattern).len();
        assert_eq!(
            predicted, actual,
            "Length prediction failed for {:?}: predicted {}, actual {}",
            pattern, predicted, actual
        );
    }
}

#[test]
fn test_varint_multi_byte_accumulation() {
    // Test that varint decode correctly accumulates bits across multiple bytes
    // Value 128 encodes as [0x80, 0x01]
    let value = 128u64;
    let encoded = encode_to_vec(value);
    assert_eq!(encoded, vec![0x80, 0x01]);

    let (decoded, consumed) = decode_varint_ok(&encoded, 0);
    assert_eq!(decoded, value);
    assert_eq!(consumed, 2);

    // Value 300 = 0b100101100 encodes as [0xAC, 0x02]
    // Low 7 bits: 0101100 = 44 + 0x80 = 0xAC
    // High bits: 10 = 2
    let value2 = 300u64;
    let encoded2 = encode_to_vec(value2);
    let (decoded2, consumed2) = decode_varint_ok(&encoded2, 0);
    assert_eq!(decoded2, value2);
    assert_eq!(consumed2, encoded2.len());
}

#[test]
fn varint_decode_rejects_truncated_continuation() {
    let result = varint::decode(&[0x80], 0);

    assert!(matches!(
        result,
        Err(varint::VarintError::Truncated {
            offset: 1,
            buffer_len: 1,
        })
    ));
}

#[test]
fn varint_decode_rejects_overflowing_header() {
    let result = varint::decode(&[0xFF; 10], 0);

    assert!(matches!(
        result,
        Err(varint::VarintError::Malformed { offset: 0 })
    ));
}

#[test]
fn decode_rejects_truncated_varint_header() {
    let result = decode([0x80]);

    assert!(matches!(
        result,
        Err(FortressError::InternalErrorStructured {
            kind: InternalErrorKind::RleDecodeError {
                reason: RleDecodeReason::TruncatedData { .. },
            },
        })
    ));
}

#[test]
fn test_decode_boundary_conditions() {
    // Test decode at exact boundaries
    let data = vec![0u8; 1]; // Minimum contiguous
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);

    // Test with non-contiguous at exact buffer boundary
    let data2 = vec![1u8]; // Single non-contiguous byte
    let encoded2 = encode(&data2);
    let decoded2 = decode(&encoded2).unwrap();
    assert_eq!(data2, decoded2);
}

#[test]
fn test_decode_len_overflow_check() {
    // Test that decode_len_with_offset returns error for invalid data
    // Create data that claims more bytes than available
    let invalid = vec![100u8]; // Claims 50 bytes (100 >> 1 = 50), but none available
    let result = decode_len_with_offset(&invalid, 0, DEFAULT_MAX_DECODED_LEN);
    assert!(result.is_err(), "Should error on truncated data");
}

// ======================================
// Decompression-bomb / allocation bounds
// ======================================

/// Asserts the given error is the `DecodedLengthExceedsMaximum` RLE reason.
#[track_caller]
fn assert_decoded_length_exceeds_maximum(result: RleResult<Vec<u8>>) {
    match result {
        Err(FortressError::InternalErrorStructured {
            kind:
                InternalErrorKind::RleDecodeError {
                    reason: RleDecodeReason::DecodedLengthExceedsMaximum { max, .. },
                },
        }) => {
            assert_eq!(
                max, DEFAULT_MAX_DECODED_LEN,
                "reported max should be the default limit"
            );
        },
        other => panic!("expected DecodedLengthExceedsMaximum, got {:?}", other),
    }
}

#[test]
fn decode_tiny_input_claiming_huge_contiguous_run_returns_error() {
    // Arrange: a single contiguous-run header that claims a length far
    // larger than the cap. Format: varint(length << 2 | bit << 1 | 1).
    // The length is NOT backed by buffer bytes, so this tiny packet would
    // drive an enormous `vec![0u8; len]` without the cap.
    let bomb_len = (DEFAULT_MAX_DECODED_LEN as u64) + 1;
    let header = (bomb_len << 2) | 1; // repeat=1, bit=0 (zero fill)
    let bomb = encode_to_vec(header);

    // Act
    let result = decode(&bomb);

    // Assert: rejected with the structured error rather than OOM/abort.
    assert_decoded_length_exceeds_maximum(result);
}

#[test]
fn decode_run_length_with_high_bits_set_is_rejected_not_truncated() {
    // Regression for 32-bit truncation: choose a run length whose LOW 32
    // bits are a small, in-cap value (7) but whose full u64 value is far
    // above the cap (2^32 + 7). On a 32-bit target (`usize == u32`) the old
    // `(next >> 2) as usize` would truncate this to 7 and slip past the cap;
    // `checked_run_len` compares the full u64 against the cap first, so it is
    // rejected on every target. Format: varint(length << 2 | 1) (repeat=1).
    let length = (1u64 << 32) | 7;
    assert!(length > DEFAULT_MAX_DECODED_LEN as u64);
    assert_eq!(length as u32 as u64, 7); // truncates to an in-cap value
    let header = (length << 2) | 1;
    let bomb = encode_to_vec(header);

    assert_decoded_length_exceeds_maximum(decode(&bomb));
}

#[test]
fn decode_raw_run_length_with_high_bits_set_is_rejected_not_truncated() {
    // Same truncation defense for the raw (non-repeat) run branch. Format:
    // varint(length << 1 | 0) (repeat=0).
    let length = (1u64 << 32) | 7;
    let header = length << 1;
    let bomb = encode_to_vec(header);

    assert_decoded_length_exceeds_maximum(decode(&bomb));
}

#[test]
fn decode_len_accumulation_overflow_returns_error() {
    // Arrange: two maximal contiguous-run headers. Each claims a length of
    // u64::MAX >> 2; summed (and even individually) they exceed the cap, and
    // the accumulation would overflow usize without checked arithmetic.
    let huge = (u64::MAX << 2) | 1; // repeat=1, length = u64::MAX >> 2
    let mut data = encode_to_vec(huge);
    data.extend(encode_to_vec(huge));

    // Act
    let result = decode(&data);

    // Assert: errors instead of panicking on overflow.
    assert_decoded_length_exceeds_maximum(result);
}

#[test]
fn checked_buffer_end_rejects_offset_overflow() {
    let result = checked_buffer_end(usize::MAX, 1, usize::MAX);

    assert!(matches!(
        result,
        Err(FortressError::InternalErrorStructured {
            kind: InternalErrorKind::RleDecodeError {
                reason: RleDecodeReason::TruncatedData { .. },
            },
        })
    ));
}

#[test]
fn checked_decoded_end_rejects_pointer_overflow() {
    let result = checked_decoded_end(usize::MAX, 1, usize::MAX);

    assert!(matches!(
        result,
        Err(FortressError::InternalErrorStructured {
            kind: InternalErrorKind::RleDecodeError {
                reason: RleDecodeReason::BitfieldIndexOutOfBounds,
            },
        })
    ));
}

#[test]
#[cfg_attr(miri, ignore)] // 300K-element loop + roundtrip is too heavy under Miri
fn decode_large_but_valid_buffer_roundtrips_under_cap() {
    // Arrange: a few hundred KB of mixed data well under the default limit.
    let mut data = Vec::with_capacity(300 * 1024);
    for i in 0..(300 * 1024) {
        // Mix runs of zeros/0xFF with arbitrary bytes so both code paths run.
        data.push(match i % 7 {
            0 | 1 => 0u8,
            2 | 3 => 255u8,
            other => (other * 31 + 1) as u8,
        });
    }
    assert!(data.len() < DEFAULT_MAX_DECODED_LEN);

    // Act
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();

    // Assert: roundtrip succeeds and stays within the bound.
    assert_eq!(data, decoded);
    assert!(decoded.len() <= DEFAULT_MAX_DECODED_LEN);
}

#[test]
#[cfg_attr(miri, ignore)] // allocates default 64 MiB + scans 64M bytes; too heavy under Miri
fn decode_at_exactly_default_max_decoded_len_is_accepted() {
    // Arrange: a contiguous run claiming exactly the default limit in zeros.
    // This is the boundary case (<=) and must be accepted, not rejected.
    let header = ((DEFAULT_MAX_DECODED_LEN as u64) << 2) | 1; // repeat=1, bit=0
    let encoded = encode_to_vec(header);

    // Act
    let decoded = decode(&encoded).unwrap();

    // Assert: exactly the cap, all zero-filled.
    assert_eq!(decoded.len(), DEFAULT_MAX_DECODED_LEN);
    assert!(decoded.iter().all(|&b| b == 0));
}

#[test]
fn test_decode_with_trailing_data() {
    // Ensure decoding handles exact boundaries correctly
    let data = vec![0, 0, 0, 0, 1, 2, 3, 4];
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
    assert_eq!(decoded.len(), data.len());
}

#[test]
fn test_long_noncontiguous_sequence() {
    // Test longer non-contiguous sequences for length calculation
    let data: Vec<u8> = (1..=200).map(|i| (i % 254 + 1) as u8).collect();
    let predicted = encode_len_with_offset(&data, 0);
    let encoded = encode(&data);
    assert_eq!(predicted, encoded.len());

    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn test_alternating_single_bytes() {
    // Alternating 0 and 255, which creates many small contiguous runs
    let data: Vec<u8> = (0..20).map(|i| if i % 2 == 0 { 0 } else { 255 }).collect();
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn test_encode_decode_with_offset_consistency() {
    // Test that try_encode_with_offset and decode_with_offset maintain consistency
    let data = vec![0, 0, 1, 2, 255, 255, 3, 4, 0, 0];
    let encoded = try_encode_with_offset(&data, 0).unwrap();
    let decoded = decode_with_offset(&encoded, 0, DEFAULT_MAX_DECODED_LEN).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn test_decode_noncontiguous_exact_length() {
    // Test decoding a non-contiguous sequence where we read exactly the right amount
    let data = vec![1, 2, 3, 4, 5];
    let encoded = encode(&data);

    // Verify the structure: header byte + 5 data bytes
    // header = len << 1 = 5 << 1 = 10
    assert_eq!(encoded[0], 10);
    assert_eq!(&encoded[1..], &[1, 2, 3, 4, 5]);

    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

// ============================
// Additional mutation tests
// ============================

#[test]
fn test_first_byte_zero_starts_contiguous() {
    // When i == 0 and byte is 0, we should NOT write non-contiguous first
    // This tests the `i > 0` condition in `!contiguous && i > 0`
    let data = vec![0, 0, 0]; // Starts with contiguous zeros
    let encoded = encode(&data);

    // Should be a single contiguous encoding: len=3 << 2 | 1 = 13
    assert_eq!(encoded.len(), 1);
    assert_eq!(encoded[0], 13);

    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn test_first_byte_nonzero_starts_noncontiguous() {
    // When i == 0 and byte is non-zero (not 0 or 255), starts non-contiguous
    let data = vec![1, 0, 0]; // Non-contiguous 1, then contiguous zeros
    let encoded = encode(&data);

    // First: non-contiguous header (1 << 1 = 2) + byte 1
    // Then: contiguous zeros (2 << 2 | 1 = 9)
    assert_eq!(encoded[0], 2); // header for 1 non-contiguous byte
    assert_eq!(encoded[1], 1); // the byte itself
    assert_eq!(encoded[2], 9); // header for 2 contiguous zeros

    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn test_noncontiguous_to_contiguous_at_index_1() {
    // Tests i == 1 specifically (boundary of i > 0 check)
    let data = vec![1, 0]; // One non-contiguous, then contiguous
    let encoded = encode(&data);

    // Non-contiguous: 1 << 1 = 2, followed by byte 1
    // Contiguous zeros: 1 << 2 | 1 = 5
    assert_eq!(encoded[0], 2);
    assert_eq!(encoded[1], 1);
    assert_eq!(encoded[2], 5);

    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);
}

#[test]
fn test_write_contiguous_flag_is_1_not_xor() {
    // Tests that |= 1 cannot be replaced with ^= 1
    // For a new value (starting at 0), |= 1 and ^= 1 give the same result
    // But if we have other bits set, they differ
    // Actually, for len=1, zeros: value = 1 << 2 | 1 = 5 (binary: 101)
    // The mutation |= 1 -> ^= 1 would give 4 (binary: 100) for an already-set bit

    // Test: encode [0], decode, verify correct
    let data = vec![0u8];
    let encoded = encode(&data);
    // Expected: 1 << 2 | 1 = 5
    assert_eq!(encoded[0], 5);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);

    // Test: encode [0, 0], decode, verify correct
    let data2 = vec![0u8, 0];
    let encoded2 = encode(&data2);
    // Expected: 2 << 2 | 1 = 9
    assert_eq!(encoded2[0], 9);
    let decoded2 = decode(&encoded2).unwrap();
    assert_eq!(data2, decoded2);
}

#[test]
fn test_write_contiguous_ones_flag_is_2_not_xor() {
    // Tests that |= 2 cannot be replaced with ^= 2
    // For 0xFF bytes: value = len << 2 | 2 | 1 = len << 2 | 3

    let data = vec![255u8];
    let encoded = encode(&data);
    // Expected: 1 << 2 | 3 = 7
    assert_eq!(encoded[0], 7);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(data, decoded);

    // Check decoding produces correct bytes
    assert_eq!(decoded[0], 255);
}

#[test]
fn test_zeros_and_ones_have_different_flags() {
    // Verify that zeros (bit=0) and ones (bit=1) encode to different values
    let zeros = vec![0u8; 5];
    let ones = vec![255u8; 5];

    let encoded_zeros = encode(&zeros);
    let encoded_ones = encode(&ones);

    // Zeros: 5 << 2 | 0 << 1 | 1 = 21
    // Ones:  5 << 2 | 1 << 1 | 1 = 23
    assert_eq!(encoded_zeros[0], 21);
    assert_eq!(encoded_ones[0], 23);

    // They must be different
    assert_ne!(encoded_zeros[0], encoded_ones[0]);
}

#[test]
fn test_varint_decode_accumulates_correctly() {
    // Tests that |= is used (not ^=) in varint decode
    // For multi-byte values, using ^= would corrupt the value

    // Value 256 = 0x100 encodes as [0x80, 0x02] in LEB128
    // First byte: 0x80 (128 with continuation bit)
    // Second byte: 0x02 (2, final byte)
    // Decoded: (128 & 0x7F) | (2 << 7) = 0 | 256 = 256
    let value = 256u64;
    let encoded = encode_to_vec(value);

    let (decoded, consumed) = decode_varint_ok(&encoded, 0);
    assert_eq!(decoded, value);
    assert_eq!(consumed, encoded.len());

    // Another test: 0x3FFF (16383) - max 2-byte value
    let value2 = 16383u64;
    let encoded2 = encode_to_vec(value2);
    let (decoded2, _) = decode_varint_ok(&encoded2, 0);
    assert_eq!(decoded2, value2);

    // Test 0x4000 (16384) - first 3-byte value
    let value3 = 16384u64;
    let encoded3 = encode_to_vec(value3);
    let (decoded3, _) = decode_varint_ok(&encoded3, 0);
    assert_eq!(decoded3, value3);
}

#[test]
fn test_encode_len_contiguous_partial_calculation() {
    // Tests the encode_len_with_offset calculations for contiguous sequences
    // Specifically: len += varint::encoded_len(partial_len << 2) as u64;

    // Single zero byte: partial_len=1, 1<<2=4, varint_len(4)=1
    let data1 = vec![0u8];
    assert_eq!(encode_len_with_offset(&data1, 0), 1);

    // 32 zero bytes: partial_len=32, 32<<2=128, varint_len(128)=2
    let data2 = vec![0u8; 32];
    assert_eq!(encode_len_with_offset(&data2, 0), 2);
}

#[test]
fn test_encode_len_noncontiguous_calculation() {
    // Tests the encode_len calculations for non-contiguous sequences
    // Specifically: len += partial_len + varint::encoded_len(partial_len << 1)

    // 1 non-contiguous byte: 1 + varint_len(2) = 1 + 1 = 2
    let data1 = vec![1u8];
    assert_eq!(encode_len_with_offset(&data1, 0), 2);

    // 64 non-contiguous bytes: 64 + varint_len(128) = 64 + 2 = 66
    let data2: Vec<u8> = (1..=64).collect();
    assert_eq!(encode_len_with_offset(&data2, 0), 66);
}

#[test]
fn test_decode_contiguous_boundary_exact() {
    // Test that decoding stops exactly at the right boundary
    // This catches issues with >= vs > comparisons

    let data = vec![0u8; 10];
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();

    // Must have exactly 10 bytes
    assert_eq!(decoded.len(), 10);
    for &byte in &decoded {
        assert_eq!(byte, 0);
    }
}

#[test]
fn test_decode_noncontiguous_boundary_exact() {
    // Test decoding non-contiguous at exact boundary
    let data: Vec<u8> = vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
    let encoded = encode(&data);
    let decoded = decode(&encoded).unwrap();

    assert_eq!(decoded.len(), 10);
    assert_eq!(decoded, data);
}

#[test]
fn test_mixed_sequence_length_prediction() {
    // Complex mix to test encode_len thoroughly
    let data = vec![
        0, 0, 0, // 3 zeros
        1, 2, 3, 4, 5, // 5 non-contiguous
        255, 255, 255, 255, // 4 ones
        6, 7, 8, // 3 non-contiguous
        0, 0, // 2 zeros
    ];

    let predicted = encode_len_with_offset(&data, 0);
    let actual = encode(&data).len();
    assert_eq!(predicted, actual);

    let decoded = decode(encode(&data)).unwrap();
    assert_eq!(data, decoded);
}
