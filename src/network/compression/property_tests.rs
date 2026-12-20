use super::test_support::lying;
use super::*;
use crate::test_config::miri_case_count;
use proptest::prelude::*;

// Strategy for generating valid input sizes (1-32 bytes)
fn input_size() -> impl Strategy<Value = usize> {
    1usize..=32
}

// Strategy for generating a reference buffer of a given size
fn reference_buffer(size: usize) -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(any::<u8>(), size)
}

// Strategy for generating pending inputs (1-16 inputs, each matching the reference size)
fn pending_inputs(size: usize, count: usize) -> impl Strategy<Value = Vec<Vec<u8>>> {
    proptest::collection::vec(proptest::collection::vec(any::<u8>(), size), count)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: miri_case_count(),
        ..ProptestConfig::default()
    })]
    /// Property: encode followed by decode is identity
    #[test]
    fn prop_encode_decode_roundtrip(
        size in input_size(),
        count in 1usize..=16,
    ) {
        let ref_strategy = reference_buffer(size);
        let pending_strategy = pending_inputs(size, count);

        // Use prop_flat_map to chain dependent strategies
        let combined = (ref_strategy, pending_strategy);
        proptest::test_runner::TestRunner::default()
            .run(&combined, |(ref_input, pend_inp)| {
                let encoded = encode(&ref_input, pend_inp.iter());
                let decoded = decode(&ref_input, &encoded).expect("decode should succeed");
                prop_assert_eq!(decoded, pend_inp);
                Ok(())
            })?;
    }

    /// Property: delta encoding XOR is self-inverse
    #[test]
    fn prop_delta_encode_inverse(
        size in input_size(),
        count in 1usize..=16,
    ) {
        let ref_strategy = reference_buffer(size);
        let pending_strategy = pending_inputs(size, count);

        let combined = (ref_strategy, pending_strategy);
        proptest::test_runner::TestRunner::default()
            .run(&combined, |(ref_bytes, inputs)| {
                let encoded = delta_encode(&ref_bytes, inputs.iter());
                let decoded = delta_decode(&ref_bytes, &encoded).expect("decode should succeed");
                prop_assert_eq!(decoded, inputs);
                Ok(())
            })?;
    }

    /// Property: identical inputs produce zero delta
    #[test]
    fn prop_identical_inputs_zero_delta(
        size in input_size(),
    ) {
        let ref_strategy = reference_buffer(size);

        proptest::test_runner::TestRunner::default()
            .run(&ref_strategy, |ref_bytes| {
                let inputs = [ref_bytes.clone()];
                let encoded = delta_encode(&ref_bytes, inputs.iter());
                prop_assert!(encoded.iter().all(|&b| b == 0));
                Ok(())
            })?;
    }

    /// Property: encoded size is deterministic
    #[test]
    fn prop_encoding_deterministic(
        size in input_size(),
        count in 1usize..=8,
    ) {
        let ref_strategy = reference_buffer(size);
        let pending_strategy = pending_inputs(size, count);

        let combined = (ref_strategy, pending_strategy);
        proptest::test_runner::TestRunner::default()
            .run(&combined, |(ref_input, pend_inp)| {
                let encoded1 = encode(&ref_input, pend_inp.iter());
                let encoded2 = encode(&ref_input, pend_inp.iter());
                prop_assert_eq!(encoded1, encoded2);
                Ok(())
            })?;
    }

    /// Property: empty input list produces empty output
    #[test]
    fn prop_empty_inputs(
        size in input_size(),
    ) {
        let ref_strategy = reference_buffer(size);

        proptest::test_runner::TestRunner::default()
            .run(&ref_strategy, |ref_input| {
                let pend_inp: Vec<Vec<u8>> = vec![];
                let encoded = encode(&ref_input, pend_inp.iter());
                let decoded = decode(&ref_input, &encoded).expect("decode should succeed");
                prop_assert!(decoded.is_empty());
                Ok(())
            })?;
    }

    /// Property: `delta_decode(ref, delta_encode(ref, inputs))` round-trips
    /// regardless of the (untrusted) iterator `size_hint` upper bound. The
    /// bulk pre-reservation is a performance hint only; correctness must not
    /// depend on it.
    #[test]
    fn prop_delta_roundtrip_independent_of_size_hint(
        size in input_size(),
        count in 1usize..=16,
        // A lie that is too low (0), exact (count), or too high (but not
        // absurd enough to fail allocation).
        hint_choice in 0usize..3,
    ) {
        let ref_strategy = reference_buffer(size);
        let pending_strategy = pending_inputs(size, count);

        let combined = (ref_strategy, pending_strategy);
        proptest::test_runner::TestRunner::default()
            .run(&combined, |(ref_bytes, inputs)| {
                let fake_upper = match hint_choice {
                    0 => Some(0),
                    1 => Some(inputs.len()),
                    _ => Some(inputs.len().saturating_add(64)),
                };
                let encoded =
                    delta_encode(&ref_bytes, lying(&inputs, fake_upper));
                let decoded =
                    delta_decode(&ref_bytes, &encoded).expect("decode should succeed");
                prop_assert_eq!(decoded, inputs);
                Ok(())
            })?;
    }
}
