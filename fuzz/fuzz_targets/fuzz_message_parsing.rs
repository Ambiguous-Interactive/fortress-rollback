//! Fuzz target for network message deserialization.
//!
//! This target tests that arbitrary bytes cannot crash the message deserializer.
//! It ensures that malformed or malicious network data is handled gracefully
//! without panicking or causing undefined behavior.
//!
//! # Safety Properties Tested
//! - No panics on arbitrary input
//! - No unbounded memory allocation
//! - Graceful error handling for invalid data
//! - One encoding for each accepted message

#![no_main]

use libfuzzer_sys::fuzz_target;

// Import the codec from the public API
use fortress_rollback::{codec, PROTOCOL_VERSION};

/// The header and tag of an `Input`, the body with short lengths and statuses.
const INPUT_PREFIX: [u8; 9] = [0xF5, 0x52, PROTOCOL_VERSION, 0, 1, 0, 0, 0, 2];

fn check(data: &[u8]) {
    let Ok((message, consumed)) = codec::decode_message(data) else {
        return;
    };
    // Each message has one encoding, so the accepted bytes come back.
    let encoded = codec::encode(&message).expect("a decoded message must encode");
    assert_eq!(data.get(..consumed), Some(encoded.as_slice()));
}

fuzz_target!(|data: &[u8]| {
    check(data);
    let mut input = INPUT_PREFIX.to_vec();
    input.extend_from_slice(data);
    check(&input);
});
