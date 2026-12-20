use super::varint;

/// Proof: varint::encoded_len returns correct length for all u64 values.
///
/// LEB128 encoding uses 7 bits per byte, so for a value with N bits,
/// we need ceil(N/7) bytes. For value 0, we need 1 byte.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Varint length calculation correctness
/// - Related: proof_varint_encoded_len_no_overflow, proof_varint_encode_single_byte
#[kani::proof]
fn proof_varint_encoded_len_correct() {
    let value: u64 = kani::any();

    let len = varint::encoded_len(value);

    // Length must be between 1 and 10 (max bytes for u64 LEB128)
    kani::assert(len >= 1, "encoded_len must be at least 1");
    kani::assert(len <= 10, "encoded_len must be at most 10 for u64");

    // Verify the length is optimal:
    // A value that fits in N bytes must satisfy: value < 128^N
    // Equivalently, value < (1 << (7*N))
    if len < 10 {
        // Value should not fit in fewer bytes
        let max_for_len_minus_1 = if len > 1 { 1u64 << (7 * (len - 1)) } else { 0 };
        kani::assert(
            value >= max_for_len_minus_1 || (len == 1 && value == 0),
            "Value should require at least this many bytes",
        );
    }
}

/// Proof: varint::encode produces correct output for small values.
///
/// For values < 128, the encoding is a single byte equal to the value.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Single-byte varint encoding correctness
/// - Related: proof_varint_encoded_len_correct, proof_varint_continuation_handling
#[kani::proof]
fn proof_varint_encode_single_byte() {
    let value: u64 = kani::any();
    kani::assume(value < 128);

    let mut buf = [0u8; 1];
    let written = varint::encode(value, &mut buf);

    kani::assert(written == 1, "Values < 128 should encode to 1 byte");
    kani::assert(
        buf[0] == value as u8,
        "Single byte encoding should equal value",
    );
    kani::assert(buf[0] & 0x80 == 0, "Continuation bit should not be set");
}

/// Proof: full-`u64` varint roundtrip with a fixed ten-byte buffer.
///
/// For every `u64`, encoding into a fixed ten-byte buffer writes exactly
/// `encoded_len(value)` bytes (never more than ten), and decoding from the
/// start recovers the value while consuming exactly the bytes written.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Full-domain LEB128 encode/decode roundtrip
/// - Related: proof_varint_roundtrip_small, proof_varint_encoded_len_correct
#[kani::proof]
#[kani::unwind(12)] // 10 encoded bytes plus loop overhead
fn proof_varint_full_u64_roundtrip_fixed_buffer() {
    let value: u64 = kani::any();
    let mut buf = [0u8; 10];

    let written = varint::encode(value, &mut buf);
    kani::assert(
        written == varint::encoded_len(value),
        "encode must write exactly encoded_len bytes",
    );
    kani::assert(written <= 10, "a u64 varint must fit ten bytes");

    let Ok((decoded, consumed)) = varint::decode(&buf, 0) else {
        kani::assert(false, "a valid encoding must decode");
        return;
    };
    kani::assert(decoded == value, "roundtrip must preserve every u64");
    kani::assert(
        consumed == written,
        "decode must consume exactly the written bytes",
    );
}

/// Proof: varint::decode terminates and returns valid consumed count on success.
///
/// This proves that the decode loop always terminates and, for valid inputs,
/// returns a valid number of consumed bytes.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Decode loop termination and bounds safety
/// - Related: proof_varint_decode_offset_safe, proof_varint_decode_empty_safe
#[kani::proof]
#[kani::unwind(5)] // 3 bytes + 2 for loop overhead
fn proof_varint_decode_terminates() {
    // Test with a small buffer to keep proof tractable
    let b0: u8 = kani::any();
    let b1: u8 = kani::any();
    let b2: u8 = kani::any();
    let buf = [b0, b1, b2];

    let result = varint::decode(&buf, 0);

    if let Ok((value, consumed)) = result {
        // Consumed must be in valid range (consumed is usize, always non-negative)
        kani::assert(
            consumed <= buf.len(),
            "consumed must not exceed buffer length",
        );

        // If first byte has continuation bit clear, should consume exactly 1
        if b0 & 0x80 == 0 {
            kani::assert(consumed == 1, "No continuation bit means 1 byte consumed");
            kani::assert(
                value == b0 as u64,
                "Single byte decode should equal byte value",
            );
        }
    }
}

/// Proof: varint::decode handles offset correctly.
///
/// Decoding at different offsets should not cause buffer overflow.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Offset parameter bounds safety
/// - Related: proof_varint_decode_terminates, proof_varint_decode_empty_safe
#[kani::proof]
#[kani::unwind(4)]
fn proof_varint_decode_offset_safe() {
    let b0: u8 = kani::any();
    let b1: u8 = kani::any();
    let buf = [b0, b1];

    let offset: usize = kani::any();
    kani::assume(offset <= buf.len());

    let result = varint::decode(&buf, offset);

    if let Ok((_value, consumed)) = result {
        // Consumed bytes should not exceed remaining buffer
        kani::assert(
            consumed <= buf.len() - offset,
            "Should not consume more than available",
        );
    }
}

/// Proof: varint roundtrip is correct for small values.
///
/// For values that fit in 2 bytes (< 16384), verify encode/decode roundtrip.
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Encode/decode roundtrip correctness
/// - Related: proof_varint_encode_single_byte, proof_varint_continuation_handling
#[kani::proof]
#[kani::unwind(5)]
fn proof_varint_roundtrip_small() {
    let value: u64 = kani::any();
    kani::assume(value < 16384); // Keep proof tractable

    let mut encoded = [0_u8; 10];
    let written = varint::encode(value, &mut encoded);
    let Ok((decoded, consumed)) = varint::decode(&encoded, 0) else {
        kani::assert(false, "a valid encoding must decode");
        return;
    };

    kani::assert(decoded == value, "Roundtrip should preserve value");
    kani::assert(consumed == written, "Should consume all encoded bytes");
}

/// Proof: varint::encoded_len never overflows.
///
/// The calculation `bits.div_ceil(7)` should never overflow for any u64.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: No overflow in length calculation
/// - Related: proof_varint_encoded_len_correct
#[kani::proof]
fn proof_varint_encoded_len_no_overflow() {
    let value: u64 = kani::any();

    // This should never panic
    let len = varint::encoded_len(value);

    // Maximum bits needed is 64, ceil(64/7) = 10
    kani::assert(len <= 10, "Length should never exceed 10");
}

/// Proof: Empty buffer decode is safe.
///
/// Decoding from an empty buffer should return an error without panicking.
///
/// - Tier: 1 (Fast, <30s)
/// - Verifies: Empty input handling safety
/// - Related: proof_varint_decode_terminates, proof_varint_decode_offset_safe
#[kani::proof]
fn proof_varint_decode_empty_safe() {
    let buf: [u8; 0] = [];
    let result = varint::decode(&buf, 0);

    kani::assert(result.is_err(), "Empty buffer should return an error");
}

/// Proof: Continuation bit handling is correct.
///
/// A varint with all continuation bits set should consume all available bytes
/// (up to the overflow limit).
///
/// - Tier: 2 (Medium, 30s-2min)
/// - Verifies: Multi-byte varint decoding correctness
/// - Related: proof_varint_encode_single_byte, proof_varint_roundtrip_small
#[kani::proof]
#[kani::unwind(4)]
fn proof_varint_continuation_handling() {
    // Create buffer with first byte having continuation, second without
    let byte1: u8 = kani::any();
    let byte2: u8 = kani::any();
    kani::assume(byte1 & 0x80 != 0); // First has continuation
    kani::assume(byte2 & 0x80 == 0); // Second doesn't

    let buf = [byte1, byte2];
    let Ok((value, consumed)) = varint::decode(&buf, 0) else {
        kani::assert(false, "two-byte varint with a terminator must decode");
        return;
    };

    kani::assert(consumed == 2, "Should consume both bytes");

    // Verify decoded value
    let expected = ((byte1 & 0x7F) as u64) | (((byte2 & 0x7F) as u64) << 7);
    kani::assert(value == expected, "Decoded value should be correct");
}
