use super::*;

/// Mirror of the test helper in `tests`; the production varint module is
/// allocation-free after the extraction seam.
fn encode_to_vec(value: u64) -> Vec<u8> {
    let mut buf = [0_u8; 10];
    let written = varint::encode(value, &mut buf);
    buf[..written].to_vec()
}

/// Mirror of the `tests` decode helper (no `Debug` on the seam error).
fn decode_varint_ok(buf: &[u8], offset: usize) -> (u64, usize) {
    match varint::decode(buf, offset) {
        Ok(decoded) => decoded,
        Err(varint::VarintError::Truncated { .. } | varint::VarintError::Malformed { .. }) => {
            panic!("expected a valid varint")
        },
    }
}
use crate::test_config::miri_case_count;
use proptest::prelude::*;

/// Maximum size for property tests to keep execution time reasonable
const MAX_TEST_SIZE: usize = 4096;

/// Generate arbitrary byte vectors of varying sizes
fn arbitrary_bytes(max_size: usize) -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(any::<u8>(), 0..=max_size)
}

/// Generate byte vectors with realistic game state patterns
/// (sparse data, runs of zeros/ones, mixed patterns)
fn game_state_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        // Random bytes (worst case for compression)
        arbitrary_bytes(1024),
        // Mostly zeros with sparse non-zero bytes (common game state)
        proptest::collection::vec(prop_oneof![9 => Just(0u8), 1 => any::<u8>()], 0..=1024),
        // Mostly 0xFF with sparse changes
        proptest::collection::vec(prop_oneof![9 => Just(255u8), 1 => any::<u8>()], 0..=1024),
        // Alternating runs of 0x00 and 0xFF
        (1..50usize, 1..50usize).prop_flat_map(|(zero_len, one_len)| {
            let zeros = vec![0u8; zero_len];
            let ones = vec![255u8; one_len];
            let mut pattern = zeros;
            pattern.extend(&ones);
            Just(pattern.into_iter().cycle().take(512).collect::<Vec<_>>())
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]
    /// Property: Roundtrip invariant - decode(encode(data)) == data for ALL inputs.
    ///
    /// This is THE fundamental property of any lossless compression algorithm.
    /// If this property fails, data corruption will occur in production.
    #[test]
    fn prop_roundtrip_invariant(data in arbitrary_bytes(MAX_TEST_SIZE)) {
        let encoded = encode(&data);
        let decoded = decode(&encoded).expect("decode should not fail on valid encoded data");
        prop_assert_eq!(
            data, decoded,
            "Roundtrip failed: encode/decode produced different data"
        );
    }

    /// Property: Roundtrip holds for game-state-like patterns.
    ///
    /// Tests with data patterns similar to what the compression layer sees
    /// (XOR-encoded game inputs with many zeros).
    #[test]
    fn prop_roundtrip_game_state_patterns(data in game_state_bytes()) {
        let encoded = encode(&data);
        let decoded = decode(&encoded).expect("decode should not fail");
        prop_assert_eq!(data, decoded, "Roundtrip failed for game state pattern");
    }

    /// Property: The one-pass capacity bound covers every encoded output.
    ///
    /// Small buffers skip the exact length pre-scan, so the conservative
    /// reservation must never be too small (that would make `Vec` grow
    /// infallibly on the hot network path).
    #[test]
    fn prop_single_pass_capacity_bounds_output(
        data in proptest::collection::vec(any::<u8>(), 0..=SINGLE_PASS_ENCODE_LIMIT),
    ) {
        let encoded = encode(&data);
        prop_assert!(
            encoded.len() <= single_pass_encode_capacity(data.len()),
            "encoded length {} exceeded one-pass capacity {} for input length {}",
            encoded.len(),
            single_pass_encode_capacity(data.len()),
            data.len()
        );
    }

    /// Property: Encoded length prediction is always accurate.
    ///
    /// encode_len_with_offset must exactly predict the encoded output length.
    /// An incorrect prediction could cause buffer overflows or underflows.
    #[test]
    fn prop_encode_len_prediction_accurate(data in arbitrary_bytes(MAX_TEST_SIZE)) {
        let predicted = encode_len_with_offset(&data, 0);
        let actual = encode(&data).len();
        prop_assert_eq!(
            predicted, actual,
            "Length prediction mismatch: predicted {}, actual {}",
            predicted, actual
        );
    }

    /// Property: Compression is bounded.
    ///
    /// RLE compression has a worst-case expansion factor. The worst case
    /// is alternating between compressible (0x00/0xFF) and non-compressible
    /// bytes, which would create a segment header for each byte.
    ///
    /// For N bytes of input, the worst case is roughly:
    /// - N segments (one per byte)
    /// - Each segment has at least 1 byte header + 0-1 data bytes
    /// - So worst case is approximately 2*N bytes
    ///
    /// However, this is a pathological case. For typical input, compression
    /// is much better. We verify that encoding never fails and decoded
    /// result is always correct (via roundtrip property above).
    #[test]
    fn prop_compression_bounded_expansion(data in arbitrary_bytes(MAX_TEST_SIZE)) {
        let encoded = encode(&data);

        // Worst case: alternating compressible/non-compressible creates
        // a segment for each byte. Each segment needs:
        // - 1-10 bytes for varint header
        // - 0-1 bytes for data (non-contiguous needs data, contiguous doesn't)
        //
        // In practice, the maximum overhead is bounded by the number of
        // state transitions in the data. For pathological data where every
        // byte switches between compressible/non-compressible, we could
        // theoretically get 2*len + overhead.
        //
        // However, the encode_len_with_offset function provides an exact
        // prediction, so we verify against that.
        let predicted = encode_len_with_offset(&data, 0);
        prop_assert_eq!(
            encoded.len(), predicted,
            "Encoded length {} doesn't match prediction {}",
            encoded.len(), predicted
        );
    }

    /// Property: Compressible data actually compresses.
    ///
    /// Long runs of 0x00 or 0xFF bytes should compress to much smaller output.
    #[test]
    fn prop_compressible_data_compresses(run_len in 10usize..1000, byte in prop_oneof![Just(0u8), Just(255u8)]) {
        let data = vec![byte; run_len];
        let encoded = encode(&data);

        // A run of N identical compressible bytes should encode to just a varint
        // varint(N << 2 | flags) which is at most ceil(log128(N * 4)) bytes
        // For N=1000, that's about 2 bytes (log128(4000) ≈ 1.7)
        let max_encoded = varint::encoded_len((run_len as u64) << 2) + 1;

        prop_assert!(
            encoded.len() <= max_encoded,
            "Compressible run of {} bytes encoded to {} bytes, expected at most {}",
            run_len, encoded.len(), max_encoded
        );
    }

    /// Property: Varint roundtrip - decode(encode(n)) == n for all u64 values.
    #[test]
    fn prop_varint_roundtrip(value in any::<u64>()) {
        let encoded = encode_to_vec(value);
        let (decoded, consumed) = decode_varint_ok(&encoded, 0);
        prop_assert_eq!(
            value, decoded,
            "Varint roundtrip failed: {} != {}",
            value, decoded
        );
        prop_assert_eq!(
            encoded.len(), consumed,
            "Varint consumed {} bytes, but encoded {} bytes",
            consumed, encoded.len()
        );
    }

    /// Property: Varint encoding length is optimal.
    ///
    /// For any value, the encoded length should be the minimum needed to
    /// represent that value in LEB128 format.
    #[test]
    fn prop_varint_length_optimal(value in any::<u64>()) {
        let encoded_len = varint::encoded_len(value);
        let actual_len = encode_to_vec(value).len();
        prop_assert_eq!(
            encoded_len, actual_len,
            "Varint length prediction mismatch for {}: predicted {}, actual {}",
            value, encoded_len, actual_len
        );

        // Also verify the length is optimal
        // LEB128 uses 7 bits per byte, so optimal length is ceil(bits_needed / 7)
        let bits_needed = if value == 0 { 1 } else { 64 - value.leading_zeros() as usize };
        let expected_len = bits_needed.div_ceil(7);
        prop_assert_eq!(
            actual_len, expected_len,
            "Varint encoding for {} used {} bytes but optimal is {}",
            value, actual_len, expected_len
        );
    }

    /// Property: Decode handles empty and single-byte inputs.
    #[test]
    fn prop_decode_small_inputs(byte in any::<u8>()) {
        // Empty input should decode to empty
        let empty_decoded = decode([]).expect("empty should decode");
        prop_assert_eq!(empty_decoded.len(), 0);

        // Single byte input (as raw data, not encoded)
        let single = vec![byte];
        let encoded = encode(&single);
        let decoded = decode(&encoded).expect("single byte should decode");
        prop_assert_eq!(single, decoded);
    }

    /// Property: Multiple encodes of same data produce identical output (determinism).
    ///
    /// Critical for rollback networking - encoding must be deterministic.
    #[test]
    fn prop_encode_deterministic(data in arbitrary_bytes(MAX_TEST_SIZE)) {
        let encoded1 = encode(&data);
        let encoded2 = encode(&data);
        prop_assert_eq!(
            encoded1, encoded2,
            "Encoding is non-deterministic!"
        );
    }

    /// Property: Decode is deterministic - same encoded input always produces same output.
    #[test]
    fn prop_decode_deterministic(data in arbitrary_bytes(MAX_TEST_SIZE)) {
        let encoded = encode(&data);
        let decoded1 = decode(&encoded).expect("decode 1");
        let decoded2 = decode(&encoded).expect("decode 2");
        prop_assert_eq!(
            decoded1, decoded2,
            "Decoding is non-deterministic!"
        );
    }
}
