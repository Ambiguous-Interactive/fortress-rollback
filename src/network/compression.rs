// special thanks to james7132
//!
//! # Compression Module
//!
//! This module provides XOR delta encoding and RLE compression for network messages.
//!
//! # Note
//!
//! These functions are re-exported in [`__internal`](crate::__internal) for testing and fuzzing.
//! They are not part of the stable public API.

use std::error::Error;
use std::fmt;

use crate::error::{allocation_failed, try_reserve_hint};
use crate::report_violation;
use crate::rle;
use crate::telemetry::{ViolationKind, ViolationSeverity};
use crate::{FortressError, InternalErrorKind, RleDecodeReason};

/// Maximum number of per-frame buffers [`delta_decode`] will produce.
///
/// The RLE byte cap bounds decoded bytes, but a tiny reference (for example one byte)
/// can otherwise fan that into millions of `Vec<u8>` frame buffers. Keep the frame
/// count separately bounded before reserving the outer `Vec<Vec<u8>>`.
pub const MAX_DELTA_DECODED_FRAMES: usize = 4096;

// =============================================================================
// Compression Error Types
// =============================================================================

/// Represents why a delta decode operation failed.
///
/// Using an enum instead of String allows for zero-allocation error construction
/// and programmatic error inspection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeltaDecodeReason {
    /// The reference bytes were empty.
    EmptyReference,
    /// The data length is not a multiple of the reference length.
    DataLengthMismatch {
        /// The length of the data buffer.
        data_len: usize,
        /// The length of the reference buffer.
        reference_len: usize,
    },
    /// The reference bytes index was out of bounds.
    ReferenceIndexOutOfBounds {
        /// The index that was out of bounds.
        index: usize,
        /// The length of the reference buffer.
        length: usize,
    },
    /// The data index was out of bounds.
    DataIndexOutOfBounds {
        /// The index that was out of bounds.
        index: usize,
        /// The length of the data buffer.
        length: usize,
    },
    /// The delta-decoded byte stream would produce too many per-frame buffers.
    DecodedFrameCountExceedsMaximum {
        /// Number of decoded frame buffers declared by the byte stream.
        frame_count: usize,
        /// Maximum allowed number of decoded frame buffers.
        max: usize,
    },
    /// The decoder could not reserve memory for decoded delta output.
    AllocationFailed {
        /// Static context for the allocation site.
        context: &'static str,
        /// Number of elements requested at the allocation site.
        requested_elements: usize,
    },
}

impl fmt::Display for DeltaDecodeReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyReference => write!(f, "reference bytes is empty"),
            Self::DataLengthMismatch {
                data_len,
                reference_len,
            } => {
                write!(
                    f,
                    "data length {} is not a multiple of reference length {}",
                    data_len, reference_len
                )
            },
            Self::ReferenceIndexOutOfBounds { index, length } => {
                write!(
                    f,
                    "reference bytes index {} out of bounds (length: {})",
                    index, length
                )
            },
            Self::DataIndexOutOfBounds { index, length } => {
                write!(f, "data index {} out of bounds (length: {})", index, length)
            },
            Self::DecodedFrameCountExceedsMaximum { frame_count, max } => {
                write!(
                    f,
                    "decoded frame count {} exceeds maximum {}",
                    frame_count, max
                )
            },
            Self::AllocationFailed {
                context,
                requested_elements,
            } => {
                write!(
                    f,
                    "failed to reserve {} elements for {}",
                    requested_elements, context
                )
            },
        }
    }
}

/// Error type for compression and decompression operations.
///
/// This error type distinguishes between RLE encoding/decoding errors and
/// delta encoding/decoding errors, allowing callers to handle each type
/// appropriately.
///
/// # Structured Error Data
///
/// Both variants use structured reason types ([`RleDecodeReason`] and
/// `DeltaDecodeReason`) instead of strings, enabling zero-allocation error
/// construction on hot paths and programmatic error inspection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompressionError {
    /// An error occurred during RLE decoding.
    RleDecode {
        /// The structured reason for the RLE decode failure.
        reason: RleDecodeReason,
    },
    /// An error occurred during delta decoding.
    DeltaDecode {
        /// The structured reason for the delta decode failure.
        reason: DeltaDecodeReason,
    },
}

impl fmt::Display for CompressionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RleDecode { reason } => {
                write!(f, "RLE decode error: {}", reason)
            },
            Self::DeltaDecode { reason } => {
                write!(f, "delta decode error: {}", reason)
            },
        }
    }
}

impl Error for CompressionError {}

impl From<CompressionError> for FortressError {
    fn from(err: CompressionError) -> Self {
        match err {
            CompressionError::RleDecode { reason } => Self::InternalErrorStructured {
                kind: InternalErrorKind::RleDecodeError { reason },
            },
            CompressionError::DeltaDecode { .. } => Self::InternalErrorStructured {
                kind: InternalErrorKind::Custom("delta decode failed"),
            },
        }
    }
}

/// Encodes input bytes using XOR delta encoding followed by RLE compression.
///
/// This compatibility wrapper returns an empty vector and reports a violation
/// when [`try_encode`] fails. Because an empty pending-input iterator also
/// encodes successfully to an empty vector, callers that need to distinguish
/// valid empty output from failure must use [`try_encode`].
pub fn encode<'a>(reference: &[u8], pending_input: impl Iterator<Item = &'a Vec<u8>>) -> Vec<u8> {
    match try_encode(reference, pending_input) {
        Ok(encoded) => encoded,
        Err(err) => {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "encode: failed to compress input batch: {:?}",
                err
            );
            Vec::new()
        },
    }
}

/// Encodes input bytes using fallible delta-buffer and RLE allocation.
///
/// # Errors
///
/// Returns a structured [`FortressError`] when the reference/input widths are
/// invalid or an output allocation is refused.
pub fn try_encode<'a>(
    reference: &[u8],
    pending_input: impl Iterator<Item = &'a Vec<u8>>,
) -> Result<Vec<u8>, FortressError> {
    // first, do a XOR encoding to the reference input (will probably lead to a lot of same bits in sequence)
    let buf = try_delta_encode(reference, pending_input)?;
    // then, RLE encode the buffer (making use of the property mentioned above)
    rle::try_encode(buf)
}

/// Performs XOR delta encoding against a reference.
///
/// This compatibility wrapper returns an empty vector and reports a violation
/// when [`try_delta_encode`] fails. Because an empty pending-input iterator also
/// encodes successfully to an empty vector, callers that need to distinguish
/// valid empty output from failure must use [`try_delta_encode`].
pub fn delta_encode<'a>(
    ref_bytes: &[u8],
    pending_input: impl Iterator<Item = &'a Vec<u8>>,
) -> Vec<u8> {
    match try_delta_encode(ref_bytes, pending_input) {
        Ok(encoded) => encoded,
        Err(err) => {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "delta_encode: failed to encode input batch: {:?}",
                err
            );
            Vec::new()
        },
    }
}

/// Performs XOR delta encoding against a reference with fallible allocation.
///
/// # Errors
///
/// Returns a structured [`FortressError`] when the reference is empty, an input
/// width differs from the reference, or output allocation is refused.
pub fn try_delta_encode<'a>(
    ref_bytes: &[u8],
    pending_input: impl Iterator<Item = &'a Vec<u8>>,
) -> Result<Vec<u8>, FortressError> {
    let mut bytes = Vec::new();
    try_delta_encode_into(ref_bytes, pending_input, &mut bytes)?;
    Ok(bytes)
}

/// Performs XOR delta encoding against a reference into a caller-owned buffer.
///
/// The scratch buffer is cleared first and keeps its capacity across calls, so
/// the network send path can encode every packet without allocating a fresh
/// delta buffer. The output bytes are identical to [`try_delta_encode`].
///
/// # Errors
///
/// Returns a structured [`FortressError`] when the reference is empty, an input
/// width differs from the reference, or output allocation is refused.
pub(crate) fn try_delta_encode_into<'a>(
    ref_bytes: &[u8],
    pending_input: impl Iterator<Item = &'a Vec<u8>>,
    bytes: &mut Vec<u8>,
) -> Result<(), FortressError> {
    bytes.clear();
    if ref_bytes.is_empty() {
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::NetworkProtocol,
            "delta_encode: reference bytes is empty"
        );
        return Err(FortressError::InternalErrorStructured {
            kind: InternalErrorKind::Custom("delta encode failed: reference bytes is empty"),
        });
    }

    // Bind the iterator before reading its size hint (`size_hint` borrows it).
    // Each ACCEPTED input contributes exactly `ref_bytes.len()` bytes, so the
    // common case is a single allocation of `upper * ref_bytes.len()`. The hint
    // is untrusted, so `try_reserve_hint` is best-effort: it reserves with
    // saturating arithmetic and silently ignores failure. The in-loop guard
    // below is the load-bearing, panic-free growth path, so this pre-reservation
    // can never make the output differ from pure incremental growth for any
    // iterator (honest or adversarial) -- see `try_reserve_hint`'s docs.
    let (_lower, upper) = pending_input.size_hint();
    try_reserve_hint(bytes, upper, ref_bytes.len());

    for input in pending_input {
        let input_bytes = input;
        // Each pending frame must represent exactly one reference-sized input
        // chunk. Skipping mismatches would collapse the frame stream and make
        // receivers assign later bytes to the wrong sequential frames.
        if input_bytes.len() != ref_bytes.len() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "delta_encode: input length {} does not match reference length {}",
                input_bytes.len(),
                ref_bytes.len()
            );
            return Err(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::Custom(
                    "delta encode failed: input length does not match reference length",
                ),
            });
        }

        // The bulk pre-reservation above covers the common case in a single
        // allocation; `Vec::try_reserve` is a documented no-op (returns `Ok`
        // without reallocating) when capacity already suffices, so this guards
        // only a hint that under-reported (or was absent) without re-checking
        // spare capacity by hand.
        let requested = bytes.len().saturating_add(input_bytes.len());
        // reserve-in-loop: fallible guard that only fires when an untrusted size_hint under-reported (or was absent), keeping growth panic-free.
        let reserved = bytes.try_reserve(input_bytes.len());
        reserved.map_err(|_err| allocation_failed("compression.delta_encode", requested))?;
        for (reference_byte, input_byte) in ref_bytes.iter().zip(input_bytes.iter()) {
            bytes.push(reference_byte ^ input_byte);
        }
    }
    Ok(())
}

/// [`try_encode`] with a caller-owned reusable XOR-delta scratch buffer.
///
/// The returned RLE output is still freshly allocated because it becomes the
/// queued message body, but the intermediate delta buffer does not allocate per
/// send once the scratch has warmed up.
pub(crate) fn try_encode_with_scratch<'a>(
    reference: &[u8],
    pending_input: impl Iterator<Item = &'a Vec<u8>>,
    scratch: &mut Vec<u8>,
) -> Result<Vec<u8>, FortressError> {
    try_delta_encode_into(reference, pending_input, scratch)?;
    rle::try_encode(scratch)
}

/// Maps an RLE error to a `CompressionError`.
///
/// Extracts the [`RleDecodeReason`] from a [`FortressError`] if it's an RLE decode error,
/// otherwise returns a fallback with [`RleDecodeReason::Unknown`].
fn map_rle_error(e: FortressError) -> CompressionError {
    match e {
        FortressError::InternalErrorStructured {
            kind: InternalErrorKind::RleDecodeError { reason },
        } => CompressionError::RleDecode { reason },
        other => {
            // Fallback for non-RLE FortressError variants
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "map_rle_error: unexpected FortressError variant in RLE decode path: {:?}",
                other
            );
            CompressionError::RleDecode {
                reason: RleDecodeReason::Unknown,
            }
        },
    }
}

/// Decodes RLE-compressed XOR delta-encoded data.
///
/// This convenience wrapper uses [`rle::DEFAULT_MAX_DECODED_LEN`] as the
/// decoded RLE cap. Network protocol receive paths and other untrusted callers
/// with a tighter semantic limit should use [`decode_with_max_len`] instead.
///
/// # Errors
///
/// Returns a `CompressionError` if:
/// - RLE decoding fails (e.g., truncated or malformed data)
/// - Delta decoding fails (e.g., empty reference, length mismatch, too many output frames)
pub fn decode(reference: &[u8], data: &[u8]) -> Result<Vec<Vec<u8>>, CompressionError> {
    decode_with_max_len(reference, data, rle::DEFAULT_MAX_DECODED_LEN)
}

/// Decodes RLE-compressed XOR delta-encoded data with a caller-provided decoded-length limit.
///
/// Prefer this over [`decode`] for peer-controlled bytes when the caller can
/// derive a smaller maximum decoded size from protocol configuration.
pub fn decode_with_max_len(
    reference: &[u8],
    data: &[u8],
    max_decoded_len: usize,
) -> Result<Vec<Vec<u8>>, CompressionError> {
    decode_with_max_len_from(reference, data, max_decoded_len, 0)
}

/// [`decode_with_max_len`] that returns only the frames from index
/// `first_frame` on (#898).
///
/// The whole batch is RLE-decoded and validated exactly as
/// [`decode_with_max_len`] does, so a malformed packet fails the same way.
/// Every frame XORs against the same `reference`, so the frames before
/// `first_frame` are skipped without being materialized. A `first_frame` at
/// or past the batch length returns no frames.
pub(crate) fn decode_with_max_len_from(
    reference: &[u8],
    data: &[u8],
    max_decoded_len: usize,
    first_frame: usize,
) -> Result<Vec<Vec<u8>>, CompressionError> {
    // decode the RLE encoding first
    let buf = rle::decode_with_max_len(data, max_decoded_len).map_err(map_rle_error)?;

    // decode the delta-encoding
    delta_decode_from(reference, &buf, first_frame)
}

/// Decodes XOR delta-encoded data against a reference.
///
/// # Errors
///
/// Returns a `CompressionError::DeltaDecode` if:
/// - The reference bytes are empty
/// - The data length is not a multiple of the reference length
/// - An index is out of bounds during decoding
pub fn delta_decode(ref_bytes: &[u8], data: &[u8]) -> Result<Vec<Vec<u8>>, CompressionError> {
    delta_decode_from(ref_bytes, data, 0)
}

/// [`delta_decode`] that validates the whole of `data` but materializes only
/// the frames from index `first_frame` on.
fn delta_decode_from(
    ref_bytes: &[u8],
    data: &[u8],
    first_frame: usize,
) -> Result<Vec<Vec<u8>>, CompressionError> {
    // Validate preconditions - return error instead of panicking
    if ref_bytes.is_empty() {
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::NetworkProtocol,
            "delta_decode: reference bytes is empty"
        );
        return Err(CompressionError::DeltaDecode {
            reason: DeltaDecodeReason::EmptyReference,
        });
    }

    if data.len() % ref_bytes.len() != 0 {
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::NetworkProtocol,
            "delta_decode: data length {} is not a multiple of reference length {}",
            data.len(),
            ref_bytes.len()
        );
        return Err(CompressionError::DeltaDecode {
            reason: DeltaDecodeReason::DataLengthMismatch {
                data_len: data.len(),
                reference_len: ref_bytes.len(),
            },
        });
    }

    let out_size = data.len() / ref_bytes.len();
    if out_size > MAX_DELTA_DECODED_FRAMES {
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::NetworkProtocol,
            "delta_decode: decoded frame count {} exceeds maximum {}",
            out_size,
            MAX_DELTA_DECODED_FRAMES
        );
        return Err(CompressionError::DeltaDecode {
            reason: DeltaDecodeReason::DecodedFrameCountExceedsMaximum {
                frame_count: out_size,
                max: MAX_DELTA_DECODED_FRAMES,
            },
        });
    }

    let first_frame = first_frame.min(out_size);
    let kept = out_size.saturating_sub(first_frame);
    let mut output = Vec::new();
    output
        .try_reserve_exact(kept)
        .map_err(|_err| CompressionError::DeltaDecode {
            reason: DeltaDecodeReason::AllocationFailed {
                context: "compression.delta_decode.output",
                requested_elements: kept,
            },
        })?;

    for output_index in first_frame..out_size {
        let mut buffer = Vec::new();
        // reserve-in-loop: one fresh decoded-input buffer per output slot, reserved once to its exact bounded size (`ref_bytes.len()`).
        buffer.try_reserve_exact(ref_bytes.len()).map_err(|_err| {
            CompressionError::DeltaDecode {
                reason: DeltaDecodeReason::AllocationFailed {
                    context: "compression.delta_decode.buffer",
                    requested_elements: ref_bytes.len(),
                },
            }
        })?;
        for byte_index in 0..ref_bytes.len() {
            let data_idx = ref_bytes.len() * output_index + byte_index;
            // Use .copied() to convert Option<&u8> to Option<u8> for clearer XOR semantics
            let ref_byte =
                ref_bytes
                    .get(byte_index)
                    .copied()
                    .ok_or(CompressionError::DeltaDecode {
                        reason: DeltaDecodeReason::ReferenceIndexOutOfBounds {
                            index: byte_index,
                            length: ref_bytes.len(),
                        },
                    })?;
            let data_byte = data
                .get(data_idx)
                .copied()
                .ok_or(CompressionError::DeltaDecode {
                    reason: DeltaDecodeReason::DataIndexOutOfBounds {
                        index: data_idx,
                        length: data.len(),
                    },
                })?;
            // XOR values directly (both are now u8, not &u8)
            buffer.push(ref_byte ^ data_byte);
        }
        output.push(buffer);
    }

    Ok(output)
} // #########
  // # TESTS #
  // #########

/// Shared test-only adversarial-iterator scaffolding (single source of truth
/// for both the unit-test and proptest modules below).
#[cfg(test)]
mod test_support {
    /// An iterator wrapper that reports an arbitrary (possibly false)
    /// `size_hint` upper bound while yielding the underlying items unchanged.
    pub(super) struct LyingHint<'a> {
        inner: std::slice::Iter<'a, Vec<u8>>,
        fake_upper: Option<usize>,
    }

    impl<'a> Iterator for LyingHint<'a> {
        type Item = &'a Vec<u8>;

        fn next(&mut self) -> Option<Self::Item> {
            self.inner.next()
        }

        fn size_hint(&self) -> (usize, Option<usize>) {
            // Lower bound stays 0 (always valid); the upper bound is the lie.
            (0, self.fake_upper)
        }
    }

    /// Build a [`LyingHint`] over `items` that reports `fake_upper` as its
    /// `size_hint` upper bound.
    pub(super) fn lying(items: &[Vec<u8>], fake_upper: Option<usize>) -> LyingHint<'_> {
        LyingHint {
            inner: items.iter(),
            fake_upper,
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod compression_tests;

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod property_tests;
