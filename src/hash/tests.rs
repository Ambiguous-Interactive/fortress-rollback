use super::*;

#[test]
fn test_deterministic_hasher_consistency() {
    // Same value should always produce the same hash
    let hash1 = fnv1a_hash(&42u32);
    let hash2 = fnv1a_hash(&42u32);
    assert_eq!(hash1, hash2);
}

#[test]
fn test_deterministic_hasher_different_values() {
    // Different values should produce different hashes
    let hash1 = fnv1a_hash(&42u32);
    let hash2 = fnv1a_hash(&43u32);
    assert_ne!(hash1, hash2);
}

#[test]
fn test_deterministic_hasher_strings() {
    let hash1 = fnv1a_hash(&"hello");
    let hash2 = fnv1a_hash(&"hello");
    assert_eq!(hash1, hash2);

    let hash3 = fnv1a_hash(&"world");
    assert_ne!(hash1, hash3);
}

#[test]
fn test_deterministic_hasher_structs() {
    #[derive(Hash)]
    struct TestStruct {
        a: i32,
        b: String,
    }

    let s1 = TestStruct {
        a: 42,
        b: "test".to_string(),
    };
    let s2 = TestStruct {
        a: 42,
        b: "test".to_string(),
    };

    assert_eq!(fnv1a_hash(&s1), fnv1a_hash(&s2));
}

#[test]
fn test_deterministic_hasher_empty() {
    // Empty write should still produce offset basis
    let hasher = DeterministicHasher::new();
    assert_eq!(hasher.finish(), FNV_OFFSET_BASIS);
}

#[test]
fn test_deterministic_hasher_incremental() {
    // Incremental hashing should be consistent
    let mut hasher1 = DeterministicHasher::new();
    hasher1.write(b"hello");
    hasher1.write(b"world");
    let hash1 = hasher1.finish();

    let mut hasher2 = DeterministicHasher::new();
    hasher2.write(b"hello");
    hasher2.write(b"world");
    let hash2 = hasher2.finish();

    assert_eq!(hash1, hash2);
}

#[test]
fn test_build_hasher() {
    use std::collections::HashMap;

    // Verify DeterministicBuildHasher can be used with HashMap
    let mut map: HashMap<i32, &str, DeterministicBuildHasher> =
        HashMap::with_hasher(DeterministicBuildHasher);
    map.insert(1, "one");
    map.insert(2, "two");

    assert_eq!(map.get(&1), Some(&"one"));
    assert_eq!(map.get(&2), Some(&"two"));
}

#[test]
fn test_known_fnv1a_values() {
    // Test against known FNV-1a values for verification
    // FNV-1a("") = offset basis = 0xcbf29ce484222325
    let mut hasher = DeterministicHasher::new();
    hasher.write(b"");
    assert_eq!(hasher.finish(), 0xcbf2_9ce4_8422_2325);

    // FNV-1a("a") = 0xaf63dc4c8601ec8c
    let mut hasher = DeterministicHasher::new();
    hasher.write(b"a");
    assert_eq!(hasher.finish(), 0xaf63_dc4c_8601_ec8c);

    // FNV-1a("foobar") = 0x85944171f73967e8
    let mut hasher = DeterministicHasher::new();
    hasher.write(b"foobar");
    assert_eq!(hasher.finish(), 0x8594_4171_f739_67e8);
}

#[test]
fn integer_writers_match_fixed_width_little_endian_bytes() {
    let mut expected = DeterministicHasher::new();
    expected.write(&0x0102u16.to_le_bytes());
    expected.write(&0x0102_0304u32.to_le_bytes());
    expected.write(&0x0102_0304_0506_0708u64.to_le_bytes());
    expected.write(&0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10u128.to_le_bytes());
    expected.write(&7u64.to_le_bytes());
    expected.write(&u64::try_from(usize::MAX).unwrap_or(u64::MAX).to_le_bytes());
    expected.write(&(-0x0102i16).to_le_bytes());
    expected.write(&(-0x0102_0304i32).to_le_bytes());
    expected.write(&(-0x0102_0304_0506_0708i64).to_le_bytes());
    expected.write(&(-9i64).to_le_bytes());
    expected.write(&i64::try_from(isize::MIN).unwrap_or(i64::MIN).to_le_bytes());

    let mut actual = DeterministicHasher::new();
    actual.write_u16(0x0102);
    actual.write_u32(0x0102_0304);
    actual.write_u64(0x0102_0304_0506_0708);
    actual.write_u128(0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10);
    actual.write_usize(7);
    actual.write_usize(usize::MAX);
    actual.write_i16(-0x0102);
    actual.write_i32(-0x0102_0304);
    actual.write_i64(-0x0102_0304_0506_0708);
    actual.write_isize(-9);
    actual.write_isize(isize::MIN);

    assert_eq!(
        actual.finish(),
        expected.finish(),
        "integer writers must emit fixed-width little-endian bytes"
    );
}

#[test]
fn fnv1a_hash_is_independent_of_pointer_width() {
    // The constants are the native (64-bit little-endian) values and are
    // asserted again from the browser WASM lane, so a 32-bit build that
    // falls back to `to_ne_bytes` for `usize`/`isize`/slice lengths is
    // detected as a cross-target checksum divergence.
    assert_eq!(
        fnv1a_hash(&[1u8, 2, 3]),
        0x01ef_76d4_29b1_1552,
        "slice length prefix must be a fixed-width u64"
    );
    assert_eq!(
        fnv1a_hash(&7usize),
        0x4bd7_a317_074c_5b62,
        "usize must hash as a fixed-width u64"
    );
    assert_eq!(
        fnv1a_hash(&(-9isize)),
        0x2ee4_949c_2c7d_0345,
        "isize must hash as a fixed-width i64"
    );
}
