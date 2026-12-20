use super::*;
use crate::test_config::miri_case_count;
use proptest::prelude::*;
use serde::Deserialize;

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]
    /// Property: compute_checksum is deterministic for any serializable state
    #[test]
    fn prop_checksum_deterministic(
        frame in any::<u32>(),
        x in any::<f32>().prop_filter("finite", |f| f.is_finite()),
        y in any::<f32>().prop_filter("finite", |f| f.is_finite()),
    ) {
        #[derive(Serialize, Deserialize)]
        struct State { frame: u32, x: f32, y: f32 }

        let state = State { frame, x, y };
        let checksum1 = compute_checksum(&state).expect("should serialize");
        let checksum2 = compute_checksum(&state).expect("should serialize");

        prop_assert_eq!(checksum1, checksum2, "Same state must produce same checksum");
    }

    /// Property: different struct states produce different checksums
    ///
    /// This test verifies checksum differentiation for **struct-wrapped values**,
    /// which is the common case in game state serialization. The struct wrapper
    /// affects serialization format (field ordering, struct markers in some formats).
    ///
    /// See also: `prop_checksum_different_primitives` which tests raw primitives.
    /// Both are kept separate because:
    /// 1. Struct serialization may differ from primitive serialization
    /// 2. This test uses u32 (common frame counter type) vs u64 in the primitive test
    /// 3. Having both provides confidence that checksums differentiate at multiple levels
    #[test]
    fn prop_different_frames_different_checksums(
        frame1 in any::<u32>(),
        frame2 in any::<u32>(),
    ) {
        prop_assume!(frame1 != frame2);

        #[derive(Serialize)]
        struct State { frame: u32 }

        let checksum1 = compute_checksum(&State { frame: frame1 }).expect("should serialize");
        let checksum2 = compute_checksum(&State { frame: frame2 }).expect("should serialize");

        prop_assert_ne!(checksum1, checksum2, "Different frames should produce different checksums");
    }

    /// Property: fletcher16 is deterministic
    #[test]
    fn prop_fletcher16_deterministic(data in any::<Vec<u8>>()) {
        let checksum1 = fletcher16(&data);
        let checksum2 = fletcher16(&data);
        prop_assert_eq!(checksum1, checksum2);
    }

    /// Property: block accumulation is bit-identical to the per-byte form,
    /// including across the 4096-byte block boundaries.
    #[test]
    fn prop_fletcher16_matches_bytewise_reference(
        data in proptest::collection::vec(any::<u8>(), 0..12_000)
    ) {
        let mut reference_sum1: u16 = 0;
        let mut reference_sum2: u16 = 0;
        for &byte in &data {
            reference_sum1 = (reference_sum1 + u16::from(byte)) % 255;
            reference_sum2 = (reference_sum2 + reference_sum1) % 255;
        }
        let reference = (reference_sum2 << 8) | reference_sum1;
        prop_assert_eq!(fletcher16(&data), reference);
    }

    /// Property: fletcher16 components are bounded by mod-255 arithmetic
    ///
    /// The Fletcher-16 algorithm computes two sums (sum1 and sum2) where each
    /// is reduced modulo 255. This test verifies that the output components
    /// respect those bounds: each byte of the checksum must be in [0, 254].
    #[test]
    fn prop_fletcher16_modular_bounds(data in any::<Vec<u8>>()) {
        let checksum = fletcher16(&data);
        // Extract the two components: high byte is sum2, low byte is sum1
        let high_byte = checksum >> 8;
        let low_byte = checksum & 0xFF;
        // Both components are computed mod 255, so must be <= 254
        prop_assert!(high_byte <= 254, "sum2 should be in range [0, 254] due to mod 255");
        prop_assert!(low_byte <= 254, "sum1 should be in range [0, 254] due to mod 255");
    }

    /// Property: hash_bytes_fnv1a is deterministic
    #[test]
    fn prop_hash_bytes_deterministic(data in any::<Vec<u8>>()) {
        let hash1 = hash_bytes_fnv1a(&data);
        let hash2 = hash_bytes_fnv1a(&data);
        prop_assert_eq!(hash1, hash2);
    }

    /// Property: hash_bytes_fnv1a fits in u64 range (since underlying is u64)
    #[test]
    fn prop_hash_bytes_in_u64_range(data in any::<Vec<u8>>()) {
        let hash = hash_bytes_fnv1a(&data);
        prop_assert!(hash <= u128::from(u64::MAX), "FNV-1a produces 64-bit result");
    }

    /// Property: compute_checksum_fletcher16 is deterministic
    #[test]
    fn prop_fletcher16_checksum_deterministic(value in any::<u64>()) {
        let checksum1 = compute_checksum_fletcher16(&value).expect("should serialize");
        let checksum2 = compute_checksum_fletcher16(&value).expect("should serialize");
        prop_assert_eq!(checksum1, checksum2);
    }

    // Note on "different inputs → different outputs" tests:
    //
    // We AVOID testing arbitrary byte sequences (Vec<u8>) because collisions are
    // unpredictable and would make tests flaky.
    //
    // We DO test primitives like u64 because:
    // 1. Different u64 values serialize to different byte patterns (bijective)
    // 2. With 64-bit hash space, collision probability is ~1/2^64 (negligible)
    // 3. This validates the hash algorithm distinguishes different serializations
    //
    // The key insight: determinism is the critical property, but differentiation
    // testing is acceptable when the input space guarantees distinct serializations.

    /// Property: different primitive values produce different checksums
    ///
    /// This test verifies checksum differentiation for **raw primitive values**,
    /// testing the hash algorithm's ability to distinguish between different byte
    /// patterns without struct wrapper overhead.
    ///
    /// See also: `prop_different_frames_different_checksums` which tests struct-wrapped
    /// values. Both are kept separate because:
    /// 1. Primitive serialization is simpler (just the bytes) vs struct serialization
    /// 2. This test uses u64 (larger value space) vs u32 in the struct test
    /// 3. Having both provides confidence at the serialization and hashing layers
    #[test]
    fn prop_checksum_different_primitives(
        val1 in any::<u64>(),
        val2 in any::<u64>(),
    ) {
        prop_assume!(val1 != val2);

        let checksum1 = compute_checksum(&val1).expect("should serialize");
        let checksum2 = compute_checksum(&val2).expect("should serialize");

        prop_assert_ne!(checksum1, checksum2, "Different values should produce different checksums");
    }

    /// Property: nested structures produce deterministic checksums
    #[test]
    fn prop_checksum_nested_deterministic(
        inner_val in any::<i32>(),
        outer_count in any::<u64>(),
    ) {
        #[derive(Serialize, Deserialize)]
        struct Inner { value: i32 }

        #[derive(Serialize, Deserialize)]
        struct Outer { inner: Inner, count: u64 }

        let state = Outer {
            inner: Inner { value: inner_val },
            count: outer_count,
        };

        let checksum1 = compute_checksum(&state).expect("should serialize");
        let checksum2 = compute_checksum(&state).expect("should serialize");

        prop_assert_eq!(checksum1, checksum2, "Nested structs must produce deterministic checksums");
    }

    /// Property: tuples produce deterministic checksums
    #[test]
    fn prop_checksum_tuples_deterministic(
        a in any::<i32>(),
        b in any::<i32>(),
        c in any::<i32>(),
    ) {
        let tuple = (a, b, c);
        let checksum1 = compute_checksum(&tuple).expect("should serialize");
        let checksum2 = compute_checksum(&tuple).expect("should serialize");

        prop_assert_eq!(checksum1, checksum2, "Tuples must produce deterministic checksums");
    }

    /// Property: vectors produce deterministic checksums
    #[test]
    fn prop_checksum_vecs_deterministic(data in any::<Vec<i32>>()) {
        let checksum1 = compute_checksum(&data).expect("should serialize");
        let checksum2 = compute_checksum(&data).expect("should serialize");

        prop_assert_eq!(checksum1, checksum2, "Vectors must produce deterministic checksums");
    }

    /// Property: different container types produce different checksums
    #[test]
    fn prop_checksum_different_containers(
        val_u32 in any::<u32>(),
        val_tuple in (any::<i32>(), any::<i32>(), any::<i32>()),
    ) {
        let checksum_u32 = compute_checksum(&val_u32).expect("should serialize");
        let checksum_tuple = compute_checksum(&val_tuple).expect("should serialize");

        // Different types should produce different checksums
        prop_assert_ne!(checksum_u32, checksum_tuple, "Different types should produce different checksums");
    }
}
