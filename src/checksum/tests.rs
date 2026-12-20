use super::*;

// -------------------------------------------------------------------------
// Edge case tests for specific known values
// -------------------------------------------------------------------------

#[test]
fn fletcher16_empty() {
    // Fletcher-16 of empty data is 0
    assert_eq!(fletcher16(&[]), 0);
}

#[test]
fn fletcher16_single_byte() {
    // Single byte: sum1 = byte, sum2 = byte, result = (byte << 8) | byte
    let result = fletcher16(&[1]);
    assert_eq!(result, (1 << 8) | 1);
}

#[test]
fn hash_bytes_fnv1a_empty() {
    // Empty input should produce the FNV offset basis
    let hash = hash_bytes_fnv1a(&[]);
    assert_eq!(hash, u128::from(0xcbf2_9ce4_8422_2325_u64));
}

#[test]
fn hash_bytes_fnv1a_single_byte() {
    // FNV-1a of [1]: offset_basis XOR 1, then multiply by prime
    // offset_basis = 0xcbf29ce484222325
    // prime = 0x100000001b3
    // 0xcbf29ce484222325 ^ 1 = 0xcbf29ce484222324
    // 0xcbf29ce484222324 * 0x100000001b3 = 0xaf63bc4c8601b62c
    let hash = hash_bytes_fnv1a(&[1]);
    assert_eq!(hash, u128::from(0xaf63_bc4c_8601_b62c_u64));
}

#[test]
fn compute_checksum_serializes_the_state_exactly_once() {
    use serde::Serializer;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct CountingState(Arc<AtomicUsize>);

    impl Serialize for CountingState {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            self.0.fetch_add(1, Ordering::Relaxed);
            serializer.serialize_u32(7)
        }
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let state = CountingState(Arc::clone(&calls));
    compute_checksum(&state).expect("counting state must serialize");
    assert_eq!(
        calls.load(Ordering::Relaxed),
        1,
        "checksum computation must not serialize the state twice"
    );

    calls.store(0, Ordering::Relaxed);
    compute_checksum_fletcher16(&state).expect("counting state must serialize");
    assert_eq!(
        calls.load(Ordering::Relaxed),
        1,
        "Fletcher-16 checksum computation must not serialize the state twice"
    );
}

// -------------------------------------------------------------------------
// Error type and Display tests
// -------------------------------------------------------------------------

#[test]
fn checksum_error_display() {
    let err = ChecksumError::SerializationFailed {
        algorithm: ChecksumAlgorithm::Fnv1a,
        message: "test error".to_string(),
    };
    let display = format!("{err}");
    assert!(display.contains("checksum failed"));
    assert!(display.contains("test error"));
    assert!(display.contains("FNV-1a"));
}

#[test]
fn checksum_error_fletcher16_display() {
    let err =
        ChecksumError::serialization_failed(ChecksumAlgorithm::Fletcher16, "serialize failed");
    let display = format!("{err}");
    assert!(display.contains("Fletcher-16"));
    assert!(display.contains("serialize failed"));
}

#[test]
fn checksum_algorithm_display() {
    assert_eq!(format!("{}", ChecksumAlgorithm::Fnv1a), "FNV-1a");
    assert_eq!(format!("{}", ChecksumAlgorithm::Fletcher16), "Fletcher-16");
}

// -------------------------------------------------------------------------
// Trait implementation tests
// -------------------------------------------------------------------------

#[test]
fn checksum_algorithm_is_copy() {
    let alg = ChecksumAlgorithm::Fnv1a;
    let alg2 = alg;
    assert_eq!(alg, alg2);
}

#[test]
fn checksum_error_equality() {
    let err1 = ChecksumError::serialization_failed(ChecksumAlgorithm::Fnv1a, "test");
    let err2 = ChecksumError::serialization_failed(ChecksumAlgorithm::Fnv1a, "test");
    let err3 = ChecksumError::serialization_failed(ChecksumAlgorithm::Fletcher16, "test");
    let err4 = ChecksumError::serialization_failed(ChecksumAlgorithm::Fnv1a, "different");

    assert_eq!(err1, err2);
    assert_ne!(err1, err3);
    assert_ne!(err1, err4);
}

// -------------------------------------------------------------------------
// Serialization semantics tests (field order matters)
// -------------------------------------------------------------------------

#[test]
fn compute_checksum_struct_field_order_matters() {
    #[derive(Serialize)]
    struct State1 {
        a: u32,
        b: u32,
    }

    #[derive(Serialize)]
    struct State2 {
        b: u32,
        a: u32,
    }

    let s1 = State1 { a: 1, b: 2 };
    let s2 = State2 { a: 1, b: 2 };

    let checksum1 = compute_checksum(&s1).unwrap();
    let checksum2 = compute_checksum(&s2).unwrap();

    // Field order affects serialization, so checksums differ
    assert_ne!(checksum1, checksum2);
}
