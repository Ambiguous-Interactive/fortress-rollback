//! LEB128 varint encoding/decoding, isolated for source-linked verification.
//!
//! This module deliberately has **no dependencies outside `core`**: it does not
//! reference `crate::*`, `super::*`, allocation, or the RLE error type. The
//! production source can therefore be extracted unchanged by Hax/Aeneas (see
//! `.agents/skills/kani/references/kani-obligations.md`), while `rle.rs` maps
//! `VarintError` into the public [`FortressError`] at the seam.
//!
//! Keep it dependency-free: adding a `use crate::...`, a `Vec`, or a trait
//! object to this file breaks the extraction smoke package.
//!
//! [`FortressError`]: crate::FortressError

/// Error raised by [`decode`].
///
/// The variants carry exactly the data the RLE layer needs to reproduce its
/// public `RleDecodeReason` payload: the truncation point or the malformed
/// varint's starting offset.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum VarintError {
    /// The buffer ended before the varint terminator.
    Truncated {
        /// Offset at which the missing byte was expected.
        offset: usize,
        /// Length of the buffer that was too short.
        buffer_len: usize,
    },
    /// A continuation would overflow the `u64` payload.
    Malformed {
        /// Starting offset of the malformed varint.
        offset: usize,
    },
}

/// Result type for varint operations.
pub(crate) type VarintResult<T> = Result<T, VarintError>;

/// Returns the number of bytes needed to encode a value.
#[inline]
pub(crate) fn encoded_len(value: u64) -> usize {
    if value == 0 {
        return 1;
    }
    // Number of bits needed, divided by 7, rounded up
    let bits = 64 - value.leading_zeros() as usize;
    bits.div_ceil(7)
}

/// Encodes a value as a varint into the provided buffer.
/// Returns the number of bytes written.
#[inline]
pub(crate) fn encode(mut value: u64, buf: &mut [u8]) -> usize {
    let mut i = 0;
    while value >= 0x80 {
        if let Some(byte) = buf.get_mut(i) {
            *byte = (value as u8) | 0x80;
        } else {
            return i; // Buffer too small, return bytes written so far
        }
        value >>= 7;
        i += 1;
    }
    if let Some(byte) = buf.get_mut(i) {
        *byte = value as u8;
        i + 1
    } else {
        i // Buffer too small, return bytes written so far
    }
}

/// Decodes a varint from the buffer starting at offset.
/// Returns (decoded_value, bytes_consumed).
#[inline]
#[allow(clippy::while_let_loop)] // Multiple break conditions make while-let less clear
pub(crate) fn decode(buf: &[u8], offset: usize) -> VarintResult<(u64, usize)> {
    let mut value: u64 = 0;
    let mut shift = 0;
    let mut i = offset;

    loop {
        let byte = match buf.get(i) {
            Some(&b) => b,
            None => {
                return Err(VarintError::Truncated {
                    offset: i,
                    buffer_len: buf.len(),
                });
            },
        };
        if shift == 63 && byte > 1 {
            return Err(VarintError::Malformed { offset });
        }
        value |= ((byte & 0x7F) as u64) << shift;
        i += 1;

        if byte & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift >= 64 {
            return Err(VarintError::Malformed { offset });
        }
    }

    Ok((value, i - offset))
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::indexing_slicing)]
mod tests;
