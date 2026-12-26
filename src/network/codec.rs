//! Binary codec for network message serialization.
//!
//! This module provides a centralized, optimized interface for encoding and decoding
//! network messages using the bincode wire format. It uses the maintained
//! `bincode-next` fork behind an internal dependency alias and encapsulates the
//! configuration to ensure consistent, deterministic serialization across the codebase.
//!
//! # Design Rationale
//!
//! - **Centralized Configuration**: The bincode config is defined once, avoiding
//!   repeated `bincode::config::standard().with_little_endian().with_fixed_int_encoding()`
//!   calls.
//! - **Buffer Reuse**: Provides `encode_into` variants that write into existing
//!   buffers, reducing allocations in hot paths.
//! - **Clear Error Handling**: All functions return `Result` types with descriptive
//!   error variants.
//! - **Type Safety**: Generic over serde types, with
//!   [`decode_message()`] for bounded
//!   decoding of peer-controlled [`Message`] bytes.
//!
//! # Examples
//!
//! ```
//! use fortress_rollback::codec::{encode, decode, encode_into};
//!
//! // Encode any serializable type
//! let data: u32 = 42;
//! let bytes = encode(&data)?;
//!
//! // Decode from bytes
//! let (decoded, _bytes_read): (u32, _) = decode(&bytes)?;
//! assert_eq!(data, decoded);
//!
//! // Encode into a pre-allocated buffer (zero allocation)
//! let mut buffer = [0u8; 256];
//! let len = encode_into(&data, &mut buffer)?;
//! assert!(len <= buffer.len());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use serde::{de::DeserializeOwned, Serialize};
use std::fmt;
use std::hash::Hasher as _;
use std::io::{self, Write};

use crate::network::input_fingerprint::Claim;
#[cfg(feature = "hot-join")]
use crate::network::messages::{
    ChecksumBasis, JoinAborted, JoinCommitted, JoinRequest, ReactivateSlot, ReactivateSlotAck,
    StateSnapshot, StateSnapshotAck, MAX_CHECKSUM_BASIS_EVENTS,
};
use crate::network::messages::{
    ChecksumReport, ConnectionStatus, DropAbort, DropAbortReason, DropBackfill, DropCommit,
    DropOperationId, DropPrepare, DropReceipt, DropReport, DropReportStage, DropTarget, FloorReply,
    FloorRequest, Goodbye, Input, InputAck, Message, MessageBody, MessageHeader, QualityReply,
    QualityReport, SessionConfigBlock, SlotClaim, SyncReply, SyncRequest,
};
use crate::Frame;

/// Platform-independent digest of the coordinated-drop wire codec.
///
/// Encodes and decodes one representative message of every coordinated-drop
/// body shape (plus a `SyncRequest` control), hashing the exact bytes and the
/// round-trip outcome. The replay fixture pins the expected value and both the
/// browser and Godot/Emscripten probes call this function, so a width, layout,
/// or endianness regression in the wire codec fails on the runtime target
/// rather than only at compile time (issue #506).
///
/// The bodies use fixed inputs only; no peer-controlled length reaches an
/// allocation.
#[doc(hidden)]
#[must_use]
pub fn wire_codec_digest() -> u64 {
    let operation = DropOperationId {
        coordinator: 2,
        coordinator_generation: 7,
        sequence: 0x1020_3040,
        target_set_digest: 0x0102_0304_0506_0708,
        participant_set_digest: 0x1112_1314_1516_1718,
        terminal_epoch: 0x5566_7788,
    };
    // alloc-bound: fixed three-element test vectors.
    let targets = vec![
        DropTarget {
            handle: 1,
            generation: 2,
        },
        DropTarget {
            handle: 3,
            generation: 4,
        },
        DropTarget {
            handle: 5,
            generation: 6,
        },
    ];
    // alloc-bound: fixed participant list.
    let participants = vec![0_u16, 7, 8, 9];
    let abort_targets = targets.clone();
    // alloc-bound: fixed receipt list.
    let receipts = vec![
        DropReceipt {
            target: 1,
            available_from: Frame::new(0),
            contiguous_through: Frame::new(10),
        },
        DropReceipt {
            target: 3,
            available_from: Frame::new(2),
            contiguous_through: Frame::new(12),
        },
        DropReceipt {
            target: 5,
            available_from: Frame::new(4),
            contiguous_through: Frame::new(14),
        },
    ];
    let bodies = [
        MessageBody::SyncRequest(SyncRequest {
            random_request: 0xA1B2_C3D4,
            min_compat_version: crate::PROTOCOL_VERSION,
            features: 1,
            config: SessionConfigBlock {
                num_players: 3,
                input_bytes_per_player: 8,
                fps: 60,
                max_prediction: 8,
                desync_interval: 120,
                queue_length: 128,
                pending_output_limit: 64,
            },
            config_digest: 0x0F0E_0D0C_0B0A_0908,
            slots: SlotClaim {
                count: 1,
                digest: 0x1F1E_1D1C_1B1A_1918,
            },
        }),
        MessageBody::DropPrepare(DropPrepare {
            operation,
            targets,
            participants,
        }),
        MessageBody::DropReport(DropReport {
            operation,
            participant: 7,
            stage: DropReportStage::Ready,
            exposed_confirmed: Frame::new(20),
            cut: Frame::new(31),
            cut_digest: 0x0102_0304_0506_0708,
            receipts,
        }),
        MessageBody::DropBackfill(DropBackfill {
            operation,
            donor: 8,
            range_start: Frame::new(22),
            chunk_index: 1,
            chunk_count: 3,
            start_frame: Frame::new(24),
            frame_count: 2,
            bytes: vec![0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF],
        }),
        MessageBody::DropCommit(DropCommit {
            operation,
            cut: Frame::new(31),
            cut_digest: 0x1112_1314_1516_1718,
        }),
        MessageBody::DropAbort(DropAbort {
            operation,
            reason: DropAbortReason::ConflictingHistory,
            terminal_epoch: operation.terminal_epoch.saturating_add(1),
            targets: abort_targets,
        }),
    ];

    digest_message_bodies(bodies)
}

/// Hashes the exact encoded bytes and round-trip outcome of every body.
fn digest_message_bodies(bodies: impl IntoIterator<Item = MessageBody>) -> u64 {
    let mut hasher = crate::hash::DeterministicHasher::new();
    for body in bodies {
        let message = Message {
            header: MessageHeader::new(0x1234),
            body,
        };
        match encode(&message) {
            Ok(bytes) => {
                hasher.write(&bytes);
                hasher.write(&u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_le_bytes());
                match decode_message(&bytes) {
                    Ok((decoded, consumed)) => {
                        hasher.write(&[
                            u8::from(decoded == message),
                            u8::from(consumed == bytes.len()),
                        ]);
                    },
                    Err(_error) => hasher.write(&[0, 0]),
                }
            },
            Err(_error) => hasher.write(&[0]),
        }
    }
    hasher.finish()
}

/// Encodes and decodes one representative message of every hot-join body
/// shape, hashing the exact bytes and round-trip outcome.
///
/// Kept separate from [`wire_codec_digest`] so builds without the feature do
/// not change the core digest. The browser, Godot/Emscripten, and wasip1 probes
/// pin this value when they exercise hot-join support (issue #522).
#[cfg(feature = "hot-join")]
#[doc(hidden)]
#[must_use]
pub fn wire_codec_digest_hot_join() -> u64 {
    let snapshot = StateSnapshot {
        frame: Frame::new(41),
        num_players: 3,
        state_bytes: vec![0x10, 0x20, 0x30, 0x40],
        bridge_inputs: vec![0xAA, 0xBB, 0xCC],
        bridge_statuses: vec![
            ConnectionStatus {
                disconnected: false,
                last_frame: Frame::new(7),
                epoch: 2,
            },
            ConnectionStatus {
                disconnected: true,
                last_frame: Frame::new(9),
                epoch: 3,
            },
        ],
        certified_dropped: vec![1, 4],
        checksum: Some(0x0102_0304_0506_0708_090A_0B0C_0D0E_0F10),
        checksum_basis: crate::network::messages::ChecksumBasis::none(),
    };
    let bodies = [
        MessageBody::JoinRequest(JoinRequest { player_handle: 2 }),
        MessageBody::StateSnapshot(snapshot),
        MessageBody::StateSnapshotAck(StateSnapshotAck {
            frame: Frame::new(41),
        }),
        MessageBody::ReactivateSlot(ReactivateSlot {
            handle: 2,
            frame: Frame::new(41),
        }),
        MessageBody::ReactivateSlotAck(ReactivateSlotAck {
            handle: 2,
            frame: Frame::new(41),
            concluded: true,
        }),
        MessageBody::JoinCommitted(JoinCommitted {
            handle: 2,
            frame: Frame::new(41),
        }),
        MessageBody::JoinAborted(JoinAborted {
            handle: 2,
            frame: Frame::new(41),
        }),
    ];
    digest_message_bodies(bodies)
}

/// Best-effort classification of a rejected protocol datagram.
///
/// Variants carrying a value are rate-limited by variant family at socket
/// boundaries: multiple unsupported versions in one poll count as one class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WireRejectKind {
    /// The bytes resemble the legacy, unversioned protocol header.
    LegacyUnversionedSuspected,
    /// The packet declares a protocol version this build does not accept.
    UnsupportedVersion {
        /// Version byte observed on the wire.
        seen: u8,
    },
    /// The packet sets header flags this protocol version does not define.
    UnknownFlags {
        /// Flags byte observed on the wire.
        seen: u8,
    },
    /// The two-byte protocol sentinel does not match.
    BadSentinel,
    /// The packet is truncated or otherwise malformed.
    Malformed,
}

impl WireRejectKind {
    pub(super) const fn rate_limit_bit(self) -> u8 {
        match self {
            Self::LegacyUnversionedSuspected => 1 << 0,
            Self::UnsupportedVersion { .. } => 1 << 1,
            Self::UnknownFlags { .. } => 1 << 2,
            Self::BadSentinel => 1 << 3,
            Self::Malformed => 1 << 4,
        }
    }
}

impl fmt::Display for WireRejectKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LegacyUnversionedSuspected => f.write_str("suspected legacy unversioned packet"),
            Self::UnsupportedVersion { seen } => {
                write!(f, "unsupported protocol version {seen}")
            },
            Self::UnknownFlags { seen } => write!(f, "unknown protocol flags 0x{seen:02x}"),
            Self::BadSentinel => f.write_str("bad protocol sentinel"),
            Self::Malformed => f.write_str("malformed protocol packet"),
        }
    }
}

/// Classifies bytes that [`decode_message`] rejected.
///
/// This is a diagnostic helper, not a validator: because [`WireRejectKind`] has
/// no accepted variant, valid bytes also fall through to
/// [`WireRejectKind::Malformed`]. Bytes of any other protocol version classify as
/// [`WireRejectKind::UnsupportedVersion`]. The legacy test is intentionally heuristic and
/// may classify a malformed packet as legacy; valid connection IDs make the layouts
/// unambiguous.
#[must_use]
pub fn classify_wire_bytes(bytes: &[u8]) -> WireRejectKind {
    let legacy_discriminant = bytes.get(2).copied();
    let legacy_tail = bytes.get(3..6);
    if bytes.len() >= 6
        && legacy_discriminant.is_some_and(|variant| variant <= 16)
        && legacy_tail == Some(&[0, 0, 0])
    {
        return WireRejectKind::LegacyUnversionedSuspected;
    }

    let Some(sentinel) = bytes.get(..2) else {
        return WireRejectKind::Malformed;
    };
    if sentinel != super::WIRE_SENTINEL {
        return WireRejectKind::BadSentinel;
    }

    let Some(version) = bytes.get(2).copied() else {
        return WireRejectKind::Malformed;
    };
    if version != crate::PROTOCOL_VERSION {
        return WireRejectKind::UnsupportedVersion { seen: version };
    }

    let Some(flags) = bytes.get(3).copied() else {
        return WireRejectKind::Malformed;
    };
    if flags != 0 {
        return WireRejectKind::UnknownFlags { seen: flags };
    }

    WireRejectKind::Malformed
}

// The bincode configuration used throughout Fortress Rollback.
//
// We use `standard()` with `fixed_int_encoding()` for several reasons:
// - Fixed-size integers ensure deterministic message sizes (important for rollback)
// - Standard config is compatible with most platforms
// - No variable-length encoding overhead for small integers
//
// This is a zero-cost abstraction - the config is computed at compile time.
fn config() -> impl bincode::config::Config {
    bincode::config::standard()
        .with_little_endian()
        .with_fixed_int_encoding()
}

struct FallibleVecWriter<'a> {
    buffer: &'a mut Vec<u8>,
}

impl Write for FallibleVecWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.buffer
            .try_reserve(buf.len())
            .map_err(|_err| io::Error::other("failed to reserve output buffer"))?;
        self.buffer.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct CountingWriter {
    len: usize,
}

impl Write for CountingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.len = self
            .len
            .checked_add(buf.len())
            .ok_or_else(|| io::Error::other("encoded length overflow"))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Represents what operation was being performed when a codec error occurred.
///
/// This helps with debugging by indicating what we were trying to encode or decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodecOperation {
    /// Encoding a network message.
    EncodeMessage,
    /// Decoding a network message.
    DecodeMessage,
    /// Encoding into a buffer.
    EncodeIntoBuffer,
    /// Appending to a buffer.
    AppendToBuffer,
    /// A generic encoding operation.
    Encode,
    /// A generic decoding operation.
    Decode,
}

impl fmt::Display for CodecOperation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EncodeMessage => write!(f, "encoding network message"),
            Self::DecodeMessage => write!(f, "decoding network message"),
            Self::EncodeIntoBuffer => write!(f, "encoding into buffer"),
            Self::AppendToBuffer => write!(f, "appending to buffer"),
            Self::Encode => write!(f, "encoding"),
            Self::Decode => write!(f, "decoding"),
        }
    }
}

/// Errors that can occur during encoding or decoding.
///
/// # Why String for Error Messages?
///
/// Unlike other error types in this crate that use structured enums for zero-allocation
/// error construction, `CodecError` stores error messages as `String`. This design choice
/// is intentional:
///
/// 1. **Bincode errors are opaque**: The underlying `bincode::error::EncodeError` and
///    `bincode::error::DecodeError` types don't expose structured information about
///    failure reasons. They only provide a `Display` implementation for human-readable
///    messages.
///
/// 2. **Error source preservation**: Converting bincode errors to strings preserves
///    the diagnostic information that would otherwise be lost. The bincode library
///    may report issues like "unexpected end of input", "invalid enum variant", or
///    "sequence too long" - all as formatted strings.
///
/// 3. **Not on the hot path**: Codec errors occur during message deserialization
///    failures, which are exceptional conditions (corrupted data, protocol mismatch).
///    These are not hot-path operations where zero-allocation matters.
///
/// 4. **Simpler API**: Since bincode doesn't provide a structured error API, creating
///    our own structured error types would require pattern-matching on error message
///    strings, which would be fragile and could break with bincode updates.
///
/// For hot-path error handling (like RLE decode errors in compression), we use
/// structured enums. See [`CompressionError`]
/// and [`RleDecodeReason`] for examples.
///
/// [`CompressionError`]: crate::network::compression::CompressionError
/// [`RleDecodeReason`]: crate::RleDecodeReason
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecError {
    /// The encoding operation failed.
    EncodeError {
        /// The underlying bincode error message.
        ///
        /// This is a `String` because bincode errors are opaque - they don't expose
        /// structured failure reasons, only human-readable messages via `Display`.
        message: String,
        /// The operation that was being performed.
        operation: CodecOperation,
    },
    /// The decoding operation failed.
    DecodeError {
        /// The underlying bincode error message.
        ///
        /// This is a `String` because bincode errors are opaque - they don't expose
        /// structured failure reasons, only human-readable messages via `Display`.
        message: String,
        /// The operation that was being performed.
        operation: CodecOperation,
    },
    /// The provided buffer was too small for encoding.
    BufferTooSmall {
        /// The required buffer size (0 if unknown).
        required: usize,
        /// The actual buffer size provided.
        provided: usize,
    },
}

impl CodecError {
    /// Creates a new encode error with the given message and operation.
    pub fn encode(message: impl Into<String>, operation: CodecOperation) -> Self {
        Self::EncodeError {
            message: message.into(),
            operation,
        }
    }

    /// Creates a new decode error with the given message and operation.
    pub fn decode(message: impl Into<String>, operation: CodecOperation) -> Self {
        Self::DecodeError {
            message: message.into(),
            operation,
        }
    }
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EncodeError { message, operation } => {
                write!(f, "encoding failed while {operation}: {message}")
            },
            Self::DecodeError { message, operation } => {
                write!(f, "decoding failed while {operation}: {message}")
            },
            Self::BufferTooSmall { required, provided } => {
                if *required > 0 {
                    write!(
                        f,
                        "buffer too small: needed {required} bytes, but only {provided} provided"
                    )
                } else {
                    write!(f, "buffer too small: only {provided} bytes provided")
                }
            },
        }
    }
}

impl std::error::Error for CodecError {}

/// Result type for codec operations.
pub type CodecResult<T> = Result<T, CodecError>;

/// Hard payload-byte ceiling for one length-prefixed stream frame.
///
/// A stream frame is a four-byte little-endian payload length followed by one
/// encoded [`Message`]. The prefix itself is not included in this limit. The
/// ceiling matches the crate's existing 64 MiB hostile-decode ceiling, keeping
/// a peer-controlled stream length from driving an unbounded allocation.
pub const DEFAULT_MAX_FRAME_LEN: usize = crate::rle::DEFAULT_MAX_DECODED_LEN;

fn decode_message_error(message: impl Into<String>) -> CodecError {
    CodecError::decode(message, CodecOperation::DecodeMessage)
}

fn take_bytes<'a>(
    bytes: &'a [u8],
    cursor: &mut usize,
    len: usize,
    field: &'static str,
) -> CodecResult<&'a [u8]> {
    let end = cursor
        .checked_add(len)
        .ok_or_else(|| decode_message_error(format!("{} offset overflow", field)))?;
    let slice = bytes
        .get(*cursor..end)
        .ok_or_else(|| decode_message_error(format!("truncated {}", field)))?;
    *cursor = end;
    Ok(slice)
}

fn read_array<const N: usize>(
    bytes: &[u8],
    cursor: &mut usize,
    field: &'static str,
) -> CodecResult<[u8; N]> {
    let slice = take_bytes(bytes, cursor, N, field)?;
    let mut out = [0_u8; N];
    out.copy_from_slice(slice);
    Ok(out)
}

fn read_u16(bytes: &[u8], cursor: &mut usize, field: &'static str) -> CodecResult<u16> {
    Ok(u16::from_le_bytes(read_array(bytes, cursor, field)?))
}

fn read_u32(bytes: &[u8], cursor: &mut usize, field: &'static str) -> CodecResult<u32> {
    Ok(u32::from_le_bytes(read_array(bytes, cursor, field)?))
}

fn read_u64(bytes: &[u8], cursor: &mut usize, field: &'static str) -> CodecResult<u64> {
    Ok(u64::from_le_bytes(read_array(bytes, cursor, field)?))
}

fn read_i16(bytes: &[u8], cursor: &mut usize, field: &'static str) -> CodecResult<i16> {
    Ok(i16::from_le_bytes(read_array(bytes, cursor, field)?))
}

fn read_i32(bytes: &[u8], cursor: &mut usize, field: &'static str) -> CodecResult<i32> {
    Ok(i32::from_le_bytes(read_array(bytes, cursor, field)?))
}

/// Reads one wire frame using the complete public [`Frame`] value domain.
///
/// Every non-negative `i32` through `i32::MAX` is valid. `Frame::NULL` is
/// additionally accepted only for fields whose protocol semantics explicitly
/// allow the sentinel. There is deliberately no smaller "sane" upper bound:
/// imposing one here would reject frame values that the public type supports.
fn read_frame(
    bytes: &[u8],
    cursor: &mut usize,
    field: &'static str,
    allow_null: bool,
) -> CodecResult<Frame> {
    let value = read_i32(bytes, cursor, field)?;
    if value < 0 && !(allow_null && value == Frame::NULL.as_i32()) {
        return Err(decode_message_error(format!(
            "invalid negative frame {value} for {field}"
        )));
    }
    Ok(Frame::new(value))
}

fn read_u128(bytes: &[u8], cursor: &mut usize, field: &'static str) -> CodecResult<u128> {
    Ok(u128::from_le_bytes(read_array(bytes, cursor, field)?))
}

fn read_bool(bytes: &[u8], cursor: &mut usize, field: &'static str) -> CodecResult<bool> {
    let value = read_array::<1>(bytes, cursor, field)?[0];
    match value {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(decode_message_error(format!(
            "invalid boolean value {} for {}",
            other, field
        ))),
    }
}

fn read_usize(bytes: &[u8], cursor: &mut usize, field: &'static str) -> CodecResult<usize> {
    let value = u64::from_le_bytes(read_array(bytes, cursor, field)?);
    usize::try_from(value)
        .map_err(|_err| decode_message_error(format!("{} length exceeds usize", field)))
}

/// Reads a player handle or player count.
///
/// The session configuration carries `num_players` as a `u16`, so no valid
/// handle or count exceeds that domain. Bounding here keeps malformed-input
/// acceptance identical on 32-bit and 64-bit targets instead of making the
/// same bytes decode on one pointer width and fail on the other.
#[cfg(feature = "hot-join")]
fn read_player_domain(bytes: &[u8], cursor: &mut usize, field: &'static str) -> CodecResult<usize> {
    let value = read_u64(bytes, cursor, field)?;
    if value > u64::from(u16::MAX) {
        return Err(decode_message_error(format!(
            "{} exceeds the u16 player domain",
            field
        )));
    }
    usize::try_from(value).map_err(|_err| decode_message_error(format!("{} exceeds usize", field)))
}

fn decode_connection_status(bytes: &[u8], cursor: &mut usize) -> CodecResult<ConnectionStatus> {
    // Field order MUST match the `ConnectionStatus` declaration (serde/bincode
    // serializes struct fields in declaration order): `disconnected`,
    // `last_frame`, then `epoch`.
    Ok(ConnectionStatus {
        disconnected: read_bool(bytes, cursor, "connection_status.disconnected")?,
        last_frame: read_frame(bytes, cursor, "connection_status.last_frame", true)?,
        epoch: read_u16(bytes, cursor, "connection_status.epoch")?,
    })
}

/// The fixed wire footprint, in bytes, of one encoded [`ConnectionStatus`].
//
// 1-byte bool + 4-byte fixed-int i32 + 2-byte fixed-int u16.
#[cfg(feature = "hot-join")]
const CONNECTION_STATUS_WIRE_LEN: usize = 7;

/// The fixed wire footprint, in bytes, of one encoded [`Frame`] (a fixed-int
/// `i32`). Used to bound length-prefixed `Vec<Frame>` decodes (e.g. a
/// [`FloorReply`]'s `floors`).
const FRAME_WIRE_LEN: usize = 4;

/// Rejects a length prefix that cannot possibly fit in the unread input bytes,
/// *before* any memory is reserved for it.
///
/// Decoders read an element count from an untrusted `&[u8]`, then reserve a
/// `Vec` sized by that count. Even fallible reservation (`try_reserve_exact`)
/// only prevents an allocator *abort*; it can still *succeed* at a huge
/// speculative allocation when the count is attacker-chosen, which is the
/// memory-exhaustion DoS of the RUSTSEC-2022-0035 class. Calling this first
/// makes that impossible: a count whose minimum wire footprint exceeds the
/// remaining bytes is rejected outright.
///
/// `min_encoded_len` is the smallest wire footprint of a single element -- a
/// length prefix, an option/tag byte, or a fixed-size record -- so
/// `len * min_encoded_len` is a lower bound on the bytes the count *claims* to
/// describe. The multiplication is `checked_mul`, so the bound itself is
/// overflow-safe and a pathological count is rejected rather than wrapping.
pub(crate) fn ensure_length_within_remaining(
    bytes: &[u8],
    cursor: usize,
    len: usize,
    min_encoded_len: usize,
    field: &'static str,
) -> CodecResult<()> {
    let remaining = bytes.len().saturating_sub(cursor);
    let min_bytes = len.checked_mul(min_encoded_len).ok_or_else(|| {
        decode_message_error(format!("{field} length {len} overflows the byte bound"))
    })?;
    if min_bytes > remaining {
        return Err(decode_message_error(format!(
            "{field} length {len} exceeds the {remaining} remaining byte(s)"
        )));
    }
    Ok(())
}

fn decode_session_config(
    bytes: &[u8],
    cursor: &mut usize,
    fields: [&'static str; 7],
) -> CodecResult<SessionConfigBlock> {
    let [num_players, input_bytes_per_player, fps, max_prediction, desync_interval, queue_length, pending_output_limit] =
        fields;

    Ok(SessionConfigBlock {
        num_players: read_u16(bytes, cursor, num_players)?,
        input_bytes_per_player: read_u16(bytes, cursor, input_bytes_per_player)?,
        fps: read_u32(bytes, cursor, fps)?,
        max_prediction: read_u16(bytes, cursor, max_prediction)?,
        desync_interval: read_u32(bytes, cursor, desync_interval)?,
        queue_length: read_u32(bytes, cursor, queue_length)?,
        pending_output_limit: read_u32(bytes, cursor, pending_output_limit)?,
    })
}

fn decode_sync_request(bytes: &[u8], cursor: &mut usize) -> CodecResult<SyncRequest> {
    Ok(SyncRequest {
        random_request: read_u32(bytes, cursor, "sync_request.random_request")?,
        min_compat_version: read_array::<1>(bytes, cursor, "sync_request.min_compat_version")?[0],
        features: read_u32(bytes, cursor, "sync_request.features")?,
        config: decode_session_config(
            bytes,
            cursor,
            [
                "sync_request.config.num_players",
                "sync_request.config.input_bytes_per_player",
                "sync_request.config.fps",
                "sync_request.config.max_prediction",
                "sync_request.config.desync_interval",
                "sync_request.config.queue_length",
                "sync_request.config.pending_output_limit",
            ],
        )?,
        config_digest: read_u64(bytes, cursor, "sync_request.config_digest")?,
        slots: SlotClaim {
            count: read_u16(bytes, cursor, "sync_request.slots.count")?,
            digest: read_u64(bytes, cursor, "sync_request.slots.digest")?,
        },
    })
}

fn decode_sync_reply(bytes: &[u8], cursor: &mut usize) -> CodecResult<SyncReply> {
    Ok(SyncReply {
        random_reply: read_u32(bytes, cursor, "sync_reply.random_reply")?,
        min_compat_version: read_array::<1>(bytes, cursor, "sync_reply.min_compat_version")?[0],
        features: read_u32(bytes, cursor, "sync_reply.features")?,
        config: decode_session_config(
            bytes,
            cursor,
            [
                "sync_reply.config.num_players",
                "sync_reply.config.input_bytes_per_player",
                "sync_reply.config.fps",
                "sync_reply.config.max_prediction",
                "sync_reply.config.desync_interval",
                "sync_reply.config.queue_length",
                "sync_reply.config.pending_output_limit",
            ],
        )?,
        config_digest: read_u64(bytes, cursor, "sync_reply.config_digest")?,
        slots: SlotClaim {
            count: read_u16(bytes, cursor, "sync_reply.slots.count")?,
            digest: read_u64(bytes, cursor, "sync_reply.slots.digest")?,
        },
        secret: read_u128(bytes, cursor, "sync_reply.secret")?,
    })
}

/// Reads a length in base 128, as `Input` writes it. Each length has one encoding, and no length
/// takes more than five bytes.
fn read_varint(bytes: &[u8], cursor: &mut usize, field: &'static str) -> CodecResult<u64> {
    let mut value = 0_u64;
    for shift in [0, 7, 14, 21, 28] {
        let [byte] = read_array::<1>(bytes, cursor, field)?;
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            if byte == 0 && shift != 0 {
                return Err(decode_message_error(format!("{field} is padded")));
            }
            return Ok(value);
        }
    }
    Err(decode_message_error(format!("{field} is too long")))
}

/// Reads a status of an `Input`: one byte, or a marker and the full status.
fn decode_input_status(
    bytes: &[u8],
    cursor: &mut usize,
    base: Frame,
) -> CodecResult<ConnectionStatus> {
    const FIELD: &str = "input.peer_connect_status";
    let [first] = read_array::<1>(bytes, cursor, FIELD)?;
    if first == ConnectionStatus::FULL {
        let status = decode_connection_status(bytes, cursor)?;
        if status.short(base).is_some() {
            return Err(decode_message_error(format!("{FIELD} is padded")));
        }
        return Ok(status);
    }
    if first & ConnectionStatus::FULL != 0 {
        return Err(decode_message_error(format!(
            "invalid marker 0x{first:02x} for {FIELD}"
        )));
    }
    ConnectionStatus::from_short(first, base)
        .filter(|status| status.last_frame.is_null() || status.last_frame.is_valid())
        .ok_or_else(|| decode_message_error(format!("invalid frame for {FIELD}")))
}

fn decode_input(bytes: &[u8], cursor: &mut usize) -> CodecResult<Input> {
    let start_frame = Frame::new(read_i32(bytes, cursor, "input.start_frame")?);
    let ack_frame = Frame::new(read_i32(bytes, cursor, "input.ack_frame")?);
    let [flags] = read_array::<1>(bytes, cursor, "input.flags")?;
    let known = if flags & Input::FINGERPRINT == 0 {
        Input::BLANK_REFERENCE
    } else {
        Input::BLANK_REFERENCE | Input::FINGERPRINT | Input::STARTS
    };
    if flags & !known != 0 {
        return Err(decode_message_error(format!(
            "invalid value 0x{flags:02x} for input.flags"
        )));
    }
    let blank_reference = flags & Input::BLANK_REFERENCE != 0;
    let fingerprint = if flags & Input::FINGERPRINT != 0 {
        let sum = read_u32(bytes, cursor, "input.fingerprint.sum")?;
        let starts = if flags & Input::STARTS == 0 {
            0
        } else {
            read_u32(bytes, cursor, "input.fingerprint.starts")?
        };
        if starts == 0 && flags & Input::STARTS != 0 {
            return Err(decode_message_error(
                "input.fingerprint.starts is zero but sent".to_owned(),
            ));
        }
        Some(Claim { sum, starts })
    } else {
        None
    };

    let status_len = read_varint(bytes, cursor, "input.peer_connect_status.len")?;
    // A status takes one byte here and eight in memory. The player count is a `u16`, which bounds
    // that growth for a frame of any size.
    let status_len = u16::try_from(status_len).map(usize::from).map_err(|_err| {
        decode_message_error(format!(
            "input.peer_connect_status length {status_len} exceeds the u16 player domain"
        ))
    })?;
    ensure_length_within_remaining(bytes, *cursor, status_len, 1, "input.peer_connect_status")?;
    let mut peer_connect_status = Vec::new();
    peer_connect_status
        .try_reserve_exact(status_len)
        .map_err(|_err| {
            decode_message_error(format!(
                "failed to reserve {status_len} connection status entries"
            ))
        })?;
    let base = ConnectionStatus::short_base(start_frame, ack_frame);
    for _ in 0..status_len {
        peer_connect_status.push(decode_input_status(bytes, cursor, base)?);
    }

    // No packet is as long as a length that a 32-bit `usize` cannot hold.
    let byte_len = usize::try_from(read_varint(bytes, cursor, "input.bytes.len")?)
        .map_err(|_err| decode_message_error("truncated input.bytes"))?;
    let byte_slice = take_bytes(bytes, cursor, byte_len, "input.bytes")?;
    let mut input_bytes = Vec::new();
    input_bytes.try_reserve_exact(byte_len).map_err(|_err| {
        decode_message_error(format!("failed to reserve {byte_len} input bytes"))
    })?;
    input_bytes.extend_from_slice(byte_slice);

    Ok(Input {
        peer_connect_status,
        start_frame,
        ack_frame,
        blank_reference,
        fingerprint,
        bytes: input_bytes,
    })
}

/// Decodes a [`FloorReply`] body: a `u32` `round_seq` followed by a
/// length-prefixed `Vec<Frame>` of per-slot pessimistic floors (the
/// double-failure-relay connected-relay reorder fix). The floor vector is
/// bounded like the message's other length-prefixed vectors — the length prefix
/// is validated against the remaining packet bytes (`FRAME_WIRE_LEN` per
/// element) before `try_reserve_exact`, so a hostile/garbled length cannot
/// over-reserve.
/// The field is advisory: a receiver reads it via `.get(slot)` and falls back
/// to `last_frame` for a missing/`Frame::NULL` slot.
fn decode_floor_reply(bytes: &[u8], cursor: &mut usize) -> CodecResult<FloorReply> {
    let round_seq = read_u32(bytes, cursor, "floor_reply.round_seq")?;
    let floor_len = read_usize(bytes, cursor, "floor_reply.floors.len")?;
    ensure_length_within_remaining(
        bytes,
        *cursor,
        floor_len,
        FRAME_WIRE_LEN,
        "floor_reply.floors",
    )?;
    let mut floors = Vec::new();
    floors.try_reserve_exact(floor_len).map_err(|_err| {
        decode_message_error(format!(
            "failed to reserve {} floor reply entries",
            floor_len
        ))
    })?;
    for _ in 0..floor_len {
        floors.push(read_frame(bytes, cursor, "floor_reply.floors", true)?);
    }
    Ok(FloorReply { round_seq, floors })
}

fn decode_drop_operation_id(
    bytes: &[u8],
    cursor: &mut usize,
    prefix: &'static str,
) -> CodecResult<DropOperationId> {
    let coordinator = match prefix {
        "drop_prepare" => "drop_prepare.operation.coordinator",
        "drop_report" => "drop_report.operation.coordinator",
        "drop_backfill" => "drop_backfill.operation.coordinator",
        "drop_commit" => "drop_commit.operation.coordinator",
        "drop_abort" => "drop_abort.operation.coordinator",
        _ => "drop.operation.coordinator",
    };
    let coordinator_generation = match prefix {
        "drop_prepare" => "drop_prepare.operation.coordinator_generation",
        "drop_report" => "drop_report.operation.coordinator_generation",
        "drop_backfill" => "drop_backfill.operation.coordinator_generation",
        "drop_commit" => "drop_commit.operation.coordinator_generation",
        "drop_abort" => "drop_abort.operation.coordinator_generation",
        _ => "drop.operation.coordinator_generation",
    };
    let sequence = match prefix {
        "drop_prepare" => "drop_prepare.operation.sequence",
        "drop_report" => "drop_report.operation.sequence",
        "drop_backfill" => "drop_backfill.operation.sequence",
        "drop_commit" => "drop_commit.operation.sequence",
        "drop_abort" => "drop_abort.operation.sequence",
        _ => "drop.operation.sequence",
    };
    let target_set_digest = match prefix {
        "drop_prepare" => "drop_prepare.operation.target_set_digest",
        "drop_report" => "drop_report.operation.target_set_digest",
        "drop_backfill" => "drop_backfill.operation.target_set_digest",
        "drop_commit" => "drop_commit.operation.target_set_digest",
        "drop_abort" => "drop_abort.operation.target_set_digest",
        _ => "drop.operation.target_set_digest",
    };
    let participant_set_digest = match prefix {
        "drop_prepare" => "drop_prepare.operation.participant_set_digest",
        "drop_report" => "drop_report.operation.participant_set_digest",
        "drop_backfill" => "drop_backfill.operation.participant_set_digest",
        "drop_commit" => "drop_commit.operation.participant_set_digest",
        "drop_abort" => "drop_abort.operation.participant_set_digest",
        _ => "drop.operation.participant_set_digest",
    };
    let terminal_epoch = match prefix {
        "drop_prepare" => "drop_prepare.operation.terminal_epoch",
        "drop_report" => "drop_report.operation.terminal_epoch",
        "drop_backfill" => "drop_backfill.operation.terminal_epoch",
        "drop_commit" => "drop_commit.operation.terminal_epoch",
        "drop_abort" => "drop_abort.operation.terminal_epoch",
        _ => "drop.operation.terminal_epoch",
    };
    Ok(DropOperationId {
        coordinator: read_u16(bytes, cursor, coordinator)?,
        coordinator_generation: read_u16(bytes, cursor, coordinator_generation)?,
        sequence: read_u32(bytes, cursor, sequence)?,
        target_set_digest: read_u64(bytes, cursor, target_set_digest)?,
        participant_set_digest: read_u64(bytes, cursor, participant_set_digest)?,
        terminal_epoch: read_u32(bytes, cursor, terminal_epoch)?,
    })
}

fn decode_drop_prepare(bytes: &[u8], cursor: &mut usize) -> CodecResult<DropPrepare> {
    let operation = decode_drop_operation_id(bytes, cursor, "drop_prepare")?;
    let target_len = read_usize(bytes, cursor, "drop_prepare.targets.len")?;
    ensure_length_within_remaining(bytes, *cursor, target_len, 4, "drop_prepare.targets")?;
    // alloc-bound: the peer-controlled count must fit as fixed 4-byte records
    // in this already-bounded packet before any reservation is attempted.
    let mut targets = Vec::new();
    targets.try_reserve_exact(target_len).map_err(|_err| {
        decode_message_error(format!("failed to reserve {target_len} drop targets"))
    })?;
    for _ in 0..target_len {
        targets.push(DropTarget {
            handle: read_u16(bytes, cursor, "drop_prepare.targets.handle")?,
            generation: read_u16(bytes, cursor, "drop_prepare.targets.generation")?,
        });
    }

    let participant_len = read_usize(bytes, cursor, "drop_prepare.participants.len")?;
    ensure_length_within_remaining(
        bytes,
        *cursor,
        participant_len,
        2,
        "drop_prepare.participants",
    )?;
    // alloc-bound: the count is bounded by fixed u16 records remaining in the packet.
    let mut participants = Vec::new();
    participants
        .try_reserve_exact(participant_len)
        .map_err(|_err| {
            decode_message_error(format!(
                "failed to reserve {participant_len} drop participants"
            ))
        })?;
    for _ in 0..participant_len {
        participants.push(read_u16(bytes, cursor, "drop_prepare.participants.handle")?);
    }
    Ok(DropPrepare {
        operation,
        targets,
        participants,
    })
}

fn decode_drop_report_stage(bytes: &[u8], cursor: &mut usize) -> CodecResult<DropReportStage> {
    match read_u32(bytes, cursor, "drop_report.stage")? {
        0 => Ok(DropReportStage::Inventory),
        1 => Ok(DropReportStage::Ready),
        2 => Ok(DropReportStage::Committed),
        3 => Ok(DropReportStage::Donor),
        4 => Ok(DropReportStage::TargetAck),
        other => Err(decode_message_error(format!(
            "invalid drop report stage {other}"
        ))),
    }
}

fn decode_drop_report(bytes: &[u8], cursor: &mut usize) -> CodecResult<DropReport> {
    let operation = decode_drop_operation_id(bytes, cursor, "drop_report")?;
    let participant = read_u16(bytes, cursor, "drop_report.participant")?;
    let stage = decode_drop_report_stage(bytes, cursor)?;
    let exposed_confirmed = read_frame(bytes, cursor, "drop_report.exposed_confirmed", true)?;
    let cut = read_frame(bytes, cursor, "drop_report.cut", true)?;
    let cut_digest = read_u64(bytes, cursor, "drop_report.cut_digest")?;
    let receipt_len = read_usize(bytes, cursor, "drop_report.receipts.len")?;
    ensure_length_within_remaining(bytes, *cursor, receipt_len, 10, "drop_report.receipts")?;
    // alloc-bound: each peer-controlled entry has a checked fixed 10-byte footprint.
    let mut receipts = Vec::new();
    receipts.try_reserve_exact(receipt_len).map_err(|_err| {
        decode_message_error(format!("failed to reserve {receipt_len} drop receipts"))
    })?;
    for _ in 0..receipt_len {
        receipts.push(DropReceipt {
            target: read_u16(bytes, cursor, "drop_report.receipts.target")?,
            available_from: read_frame(bytes, cursor, "drop_report.receipts.available_from", true)?,
            contiguous_through: read_frame(
                bytes,
                cursor,
                "drop_report.receipts.contiguous_through",
                true,
            )?,
        });
    }
    Ok(DropReport {
        operation,
        participant,
        stage,
        exposed_confirmed,
        cut,
        cut_digest,
        receipts,
    })
}

fn decode_drop_backfill(bytes: &[u8], cursor: &mut usize) -> CodecResult<DropBackfill> {
    let operation = decode_drop_operation_id(bytes, cursor, "drop_backfill")?;
    let donor = read_u16(bytes, cursor, "drop_backfill.donor")?;
    let range_start = read_frame(bytes, cursor, "drop_backfill.range_start", true)?;
    let chunk_index = read_u16(bytes, cursor, "drop_backfill.chunk_index")?;
    let chunk_count = read_u16(bytes, cursor, "drop_backfill.chunk_count")?;
    let start_frame = read_frame(bytes, cursor, "drop_backfill.start_frame", true)?;
    let frame_count = read_u16(bytes, cursor, "drop_backfill.frame_count")?;
    let byte_len = read_usize(bytes, cursor, "drop_backfill.bytes.len")?;
    let source = take_bytes(bytes, cursor, byte_len, "drop_backfill.bytes")?;
    // alloc-bound: `byte_len` has already been proven to fit in the unread packet.
    let mut payload = Vec::new();
    payload.try_reserve_exact(byte_len).map_err(|_err| {
        decode_message_error(format!("failed to reserve {byte_len} drop backfill bytes"))
    })?;
    payload.extend_from_slice(source);
    Ok(DropBackfill {
        operation,
        donor,
        range_start,
        chunk_index,
        chunk_count,
        start_frame,
        frame_count,
        bytes: payload,
    })
}

fn decode_drop_abort_reason(bytes: &[u8], cursor: &mut usize) -> CodecResult<DropAbortReason> {
    match read_u32(bytes, cursor, "drop_abort.reason")? {
        0 => Ok(DropAbortReason::Superseded),
        1 => Ok(DropAbortReason::MissingHistory),
        2 => Ok(DropAbortReason::ConflictingHistory),
        3 => Ok(DropAbortReason::ParticipantLost),
        4 => Ok(DropAbortReason::Timeout),
        5 => Ok(DropAbortReason::GenerationChanged),
        6 => Ok(DropAbortReason::ResourceLimit),
        other => Err(decode_message_error(format!(
            "invalid drop abort reason {other}"
        ))),
    }
}

/// Reads a bincode `Option<u128>` encoded under fixed-int config: a one-byte
/// tag (0 = `None`, 1 = `Some`) followed by a 16-byte little-endian `u128` when
/// the tag is 1.
#[cfg(feature = "hot-join")]
fn read_option_u128(
    bytes: &[u8],
    cursor: &mut usize,
    field: &'static str,
) -> CodecResult<Option<u128>> {
    let tag = read_array::<1>(bytes, cursor, field)?[0];
    match tag {
        0 => Ok(None),
        1 => Ok(Some(read_u128(bytes, cursor, field)?)),
        other => Err(decode_message_error(format!(
            "invalid option tag {} for {}",
            other, field
        ))),
    }
}

#[cfg(feature = "hot-join")]
fn decode_state_snapshot(bytes: &[u8], cursor: &mut usize) -> CodecResult<StateSnapshot> {
    let frame = Frame::new(read_i32(bytes, cursor, "state_snapshot.frame")?);
    let num_players = read_player_domain(bytes, cursor, "state_snapshot.num_players")?;

    let state_len = read_usize(bytes, cursor, "state_snapshot.state_bytes.len")?;
    // alloc-bound: `state_len` is a peer-controlled length prefix. Before reserving,
    // it is validated against the bytes still remaining in this packet
    // (`ensure_length_within_remaining`, min element footprint 1 byte/`u8`), so a
    // count larger than the buffer can describe is rejected outright. Only then do we
    // `try_reserve_exact` and copy exactly `state_len` bytes via `take_bytes`, which
    // bounds-checks the slice. This is the same pattern as `decode_input`'s `bytes`.
    ensure_length_within_remaining(bytes, *cursor, state_len, 1, "state_snapshot.state_bytes")?;
    let state_slice = take_bytes(bytes, cursor, state_len, "state_snapshot.state_bytes")?;
    let mut state_bytes = Vec::new();
    state_bytes.try_reserve_exact(state_len).map_err(|_err| {
        decode_message_error(format!("failed to reserve {} state bytes", state_len))
    })?;
    state_bytes.extend_from_slice(state_slice);

    let bridge_len = read_usize(bytes, cursor, "state_snapshot.bridge_inputs.len")?;
    // alloc-bound: `bridge_len` is a peer-controlled length prefix, validated
    // against the bytes still remaining in this packet before reserving (same
    // pattern as `state_bytes` above). The session layer additionally bounds
    // the field semantically when consuming it: the blob must decode to exactly
    // the receiver's already-validated `num_players` fixed-width inputs.
    ensure_length_within_remaining(
        bytes,
        *cursor,
        bridge_len,
        1,
        "state_snapshot.bridge_inputs",
    )?;
    let bridge_slice = take_bytes(bytes, cursor, bridge_len, "state_snapshot.bridge_inputs")?;
    let mut bridge_inputs = Vec::new();
    bridge_inputs
        .try_reserve_exact(bridge_len)
        .map_err(|_err| {
            decode_message_error(format!(
                "failed to reserve {} bridge input bytes",
                bridge_len
            ))
        })?;
    bridge_inputs.extend_from_slice(bridge_slice);

    let statuses_len = read_usize(bytes, cursor, "state_snapshot.bridge_statuses.len")?;
    // alloc-bound: `statuses_len` is a peer-controlled length prefix, validated
    // against the bytes still remaining in this packet before reserving (the
    // exact `decode_input` peer_connect_status pattern, min element footprint
    // CONNECTION_STATUS_WIRE_LEN). The session layer additionally bounds the
    // field semantically when consuming it: it must hold exactly the
    // receiver's already-validated `num_players` entries.
    ensure_length_within_remaining(
        bytes,
        *cursor,
        statuses_len,
        CONNECTION_STATUS_WIRE_LEN,
        "state_snapshot.bridge_statuses",
    )?;
    let mut bridge_statuses = Vec::new();
    bridge_statuses
        .try_reserve_exact(statuses_len)
        .map_err(|_err| {
            decode_message_error(format!(
                "failed to reserve {} bridge status entries",
                statuses_len
            ))
        })?;
    for _ in 0..statuses_len {
        bridge_statuses.push(decode_connection_status(bytes, cursor)?);
    }

    let dropped_len = read_usize(bytes, cursor, "state_snapshot.certified_dropped.len")?;
    // alloc-bound: the peer-controlled count is validated against the bytes
    // still remaining in this packet before reserving (2 bytes per handle).
    ensure_length_within_remaining(
        bytes,
        *cursor,
        dropped_len,
        2,
        "state_snapshot.certified_dropped",
    )?;
    let mut certified_dropped = Vec::new();
    certified_dropped
        .try_reserve_exact(dropped_len)
        .map_err(|_err| {
            decode_message_error(format!(
                "failed to reserve {dropped_len} certified-dropped handles"
            ))
        })?;
    for _ in 0..dropped_len {
        certified_dropped.push(read_u16(
            bytes,
            cursor,
            "state_snapshot.certified_dropped.handle",
        )?);
    }

    let checksum = read_option_u128(bytes, cursor, "state_snapshot.checksum")?;
    let basis_base = read_u64(bytes, cursor, "state_snapshot.checksum_basis.base")?;
    let basis_floor = read_frame(bytes, cursor, "state_snapshot.checksum_basis.floor", true)?;
    let events_len = read_usize(bytes, cursor, "state_snapshot.checksum_basis.events.len")?;
    if events_len > MAX_CHECKSUM_BASIS_EVENTS {
        return Err(decode_message_error(format!(
            "state_snapshot.checksum_basis has {events_len} events, above the {MAX_CHECKSUM_BASIS_EVENTS} cap"
        )));
    }
    ensure_length_within_remaining(
        bytes,
        *cursor,
        events_len,
        8,
        "state_snapshot.checksum_basis.events",
    )?;
    let mut basis_events = Vec::new();
    basis_events.try_reserve_exact(events_len).map_err(|_err| {
        decode_message_error(format!(
            "failed to reserve {events_len} checksum basis events"
        ))
    })?;
    for _ in 0..events_len {
        let floor = read_frame(
            bytes,
            cursor,
            "state_snapshot.checksum_basis.event.floor",
            false,
        )?;
        let slot = read_u32(bytes, cursor, "state_snapshot.checksum_basis.event.slot")?;
        if slot > u32::from(u16::MAX) {
            return Err(decode_message_error(format!(
                "state_snapshot.checksum_basis event slot {slot} is outside the u16 player domain"
            )));
        }
        basis_events.push((floor, slot));
    }
    let checksum_basis = ChecksumBasis {
        base: basis_base,
        floor: basis_floor,
        events: basis_events,
    };
    if !checksum_basis.is_valid() {
        return Err(decode_message_error(
            "state_snapshot.checksum_basis is not canonical or bounded",
        ));
    }

    Ok(StateSnapshot {
        frame,
        num_players,
        state_bytes,
        bridge_inputs,
        bridge_statuses,
        certified_dropped,
        checksum,
        checksum_basis,
    })
}

/// Encodes a value into a new `Vec<u8>`.
///
/// This is the simplest encoding function but allocates a new vector.
/// For hot paths where you have a reusable buffer, prefer [`encode_into`].
///
/// # Examples
///
/// ```
/// use fortress_rollback::codec::encode;
///
/// let data: u32 = 42;
/// let bytes = encode(&data)?;
/// assert!(!bytes.is_empty());
/// # Ok::<(), fortress_rollback::codec::CodecError>(())
/// ```
pub fn encode<T: Serialize>(value: &T) -> CodecResult<Vec<u8>> {
    let len = encoded_len(value)?;
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(len).map_err(|_err| {
        CodecError::encode("failed to reserve output buffer", CodecOperation::Encode)
    })?;
    encode_append(value, &mut buffer)?;
    Ok(buffer)
}

/// Encodes a value into a new `Vec<u8>` with a single serialization pass.
///
/// [`encode`] first counts the exact encoded length (one complete
/// serialization) and then serializes again into an exactly reserved buffer.
/// That is the right trade-off when the bytes are reused or must land in one
/// allocation, but checksums only consume the bytes once. This variant skips
/// the counting pass and lets [`FallibleVecWriter`] grow a fallibly reserved
/// buffer, halving serializer work.
pub(crate) fn encode_single_pass<T: Serialize>(value: &T) -> CodecResult<Vec<u8>> {
    let mut buffer = Vec::new();
    buffer.try_reserve(256).map_err(|_err| {
        CodecError::encode("failed to reserve output buffer", CodecOperation::Encode)
    })?;
    encode_append(value, &mut buffer)?;
    Ok(buffer)
}

/// Encodes one network [`Message`] for a byte-stream transport.
///
/// The returned bytes contain a four-byte little-endian `u32` payload length,
/// followed by exactly the bytes produced by [`encode`] for `message`. The
/// length excludes the four-byte prefix. Datagram and message-oriented
/// transports should continue to use [`encode`] directly.
///
/// # Errors
///
/// Returns [`CodecError::EncodeError`] if the message cannot be encoded, its
/// payload exceeds [`DEFAULT_MAX_FRAME_LEN`], its length cannot fit in `u32`,
/// framed-length arithmetic overflows, or the output allocation cannot be
/// reserved.
///
/// # Examples
///
/// ```
/// use fortress_rollback::{codec::encode_framed, Message};
///
/// fn write_frame(message: &Message) -> Result<Vec<u8>, fortress_rollback::codec::CodecError> {
///     encode_framed(message)
/// }
/// # let _ = write_frame;
/// ```
pub fn encode_framed(message: &Message) -> CodecResult<Vec<u8>> {
    encode_framed_with_max_len(message, DEFAULT_MAX_FRAME_LEN)
}

fn encode_framed_with_max_len(message: &Message, max_frame_len: usize) -> CodecResult<Vec<u8>> {
    const PREFIX_LEN: usize = std::mem::size_of::<u32>();

    let payload_len = encoded_len(message)?;
    if payload_len > max_frame_len {
        return Err(CodecError::encode(
            format!("frame payload length {payload_len} exceeds maximum {max_frame_len}"),
            CodecOperation::EncodeMessage,
        ));
    }
    let wire_payload_len = u32::try_from(payload_len).map_err(|_err| {
        CodecError::encode(
            format!("frame payload length {payload_len} does not fit in u32"),
            CodecOperation::EncodeMessage,
        )
    })?;
    let framed_len = PREFIX_LEN.checked_add(payload_len).ok_or_else(|| {
        CodecError::encode(
            "framed message length overflow",
            CodecOperation::EncodeMessage,
        )
    })?;
    let mut framed = Vec::new();
    framed.try_reserve_exact(framed_len).map_err(|_err| {
        CodecError::encode(
            format!("failed to reserve {framed_len} framed message bytes"),
            CodecOperation::EncodeMessage,
        )
    })?;
    framed.extend_from_slice(&wire_payload_len.to_le_bytes());
    let written = encode_append(message, &mut framed)?;
    if written != payload_len {
        return Err(CodecError::encode(
            format!(
                "framed message length changed while encoding: counted {payload_len}, wrote {written}"
            ),
            CodecOperation::EncodeMessage,
        ));
    }
    Ok(framed)
}

/// Incremental decoder for length-prefixed network messages on byte streams.
///
/// Each frame starts with a four-byte little-endian `u32` payload length that
/// excludes the prefix, followed by one encoded [`Message`]. A decoder buffers
/// only an incomplete prefix or payload and yields at most one message from each
/// [`push`](Self::push) call. The returned consumed-byte count lets callers feed
/// the unconsumed suffix back immediately without an unbounded internal message
/// queue.
///
/// A malformed frame poisons the decoder because a corrupt length may make later
/// byte boundaries untrustworthy. Call [`reset`](Self::reset) only after the
/// underlying stream has been discarded or re-established; it is not a safe way
/// to resynchronize within a corrupt stream.
///
/// # Examples
///
/// ```
/// use fortress_rollback::{codec::FrameDecoder, Message};
/// # use fortress_rollback::codec::CodecError;
///
/// fn read_chunk<'a>(
///     decoder: &mut FrameDecoder,
///     mut bytes: &'a [u8],
///     mut on_message: impl FnMut(Message),
/// ) -> Result<&'a [u8], fortress_rollback::codec::CodecError> {
///     while !bytes.is_empty() {
///         let (message, consumed) = decoder.push(bytes)?;
///         bytes = bytes.get(consumed..).unwrap_or_default();
///         if let Some(message) = message {
///             on_message(message);
///         }
///         if consumed == 0 {
///             break;
///         }
///     }
///     Ok(bytes)
/// }
/// # fn main() -> Result<(), CodecError> {
/// # let mut decoder = FrameDecoder::new();
/// # let _suffix = read_chunk(&mut decoder, &[], |_message| {})?;
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct FrameDecoder {
    max_frame_len: usize,
    prefix: [u8; std::mem::size_of::<u32>()],
    prefix_len: usize,
    expected_payload_len: Option<usize>,
    payload: Vec<u8>,
    poisoned: bool,
}

impl FrameDecoder {
    const PREFIX_LEN: usize = std::mem::size_of::<u32>();

    /// Creates a decoder with the [`DEFAULT_MAX_FRAME_LEN`] payload ceiling.
    #[must_use]
    pub fn new() -> Self {
        Self {
            max_frame_len: DEFAULT_MAX_FRAME_LEN,
            prefix: [0; Self::PREFIX_LEN],
            prefix_len: 0,
            expected_payload_len: None,
            payload: Vec::new(),
            poisoned: false,
        }
    }

    /// Creates a decoder with a smaller, caller-selected payload ceiling.
    ///
    /// # Errors
    ///
    /// Returns [`CodecError::DecodeError`] when `max_frame_len` is zero or
    /// exceeds the hard [`DEFAULT_MAX_FRAME_LEN`] ceiling.
    pub fn try_with_max_frame_len(max_frame_len: usize) -> CodecResult<Self> {
        if max_frame_len == 0 || max_frame_len > DEFAULT_MAX_FRAME_LEN {
            return Err(CodecError::decode(
                format!(
                    "frame decoder maximum must be in 1..={DEFAULT_MAX_FRAME_LEN}, got {max_frame_len}"
                ),
                CodecOperation::DecodeMessage,
            ));
        }
        Ok(Self {
            max_frame_len,
            ..Self::new()
        })
    }

    /// Feeds stream bytes into the decoder and yields at most one message.
    ///
    /// The returned `usize` is the exact number of bytes consumed from `input`.
    /// When `input` contains more than one frame, this method stops after the
    /// first and leaves the suffix to the caller. Partial prefixes and payloads
    /// are buffered and return `Ok((None, input.len()))`. Empty input is inert.
    ///
    /// # Errors
    ///
    /// Returns [`CodecError::DecodeError`] if a declared payload is zero or
    /// exceeds this decoder's limit, allocation fails, the completed payload is
    /// not exactly one valid [`Message`], or the decoder was already poisoned by
    /// an earlier error. Every error poisons the decoder until [`reset`](Self::reset).
    pub fn push(&mut self, input: &[u8]) -> CodecResult<(Option<Message>, usize)> {
        if self.poisoned {
            return Err(Self::poisoned_error());
        }
        if input.is_empty() {
            return Ok((None, 0));
        }

        let mut consumed = 0;
        if self.expected_payload_len.is_none() {
            let prefix_needed = Self::PREFIX_LEN.saturating_sub(self.prefix_len);
            let take = prefix_needed.min(input.len());
            let Some(source) = input.get(..take) else {
                return self.poison("frame prefix slice out of bounds");
            };
            let Some(prefix_end) = self.prefix_len.checked_add(take) else {
                return self.poison("frame prefix offset overflow");
            };
            let Some(destination) = self.prefix.get_mut(self.prefix_len..prefix_end) else {
                return self.poison("frame prefix destination out of bounds");
            };
            destination.copy_from_slice(source);
            self.prefix_len = prefix_end;
            consumed = take;

            if self.prefix_len < Self::PREFIX_LEN {
                return Ok((None, consumed));
            }

            let declared = usize::try_from(u32::from_le_bytes(self.prefix)).map_err(|_err| {
                self.poisoned = true;
                CodecError::decode(
                    "frame payload length does not fit in usize",
                    CodecOperation::DecodeMessage,
                )
            })?;
            if declared == 0 {
                return self.poison("frame payload length must be non-zero");
            }
            if declared > self.max_frame_len {
                return self.poison(format!(
                    "frame payload length {declared} exceeds maximum {}",
                    self.max_frame_len
                ));
            }
            // No payload capacity is reserved yet: a peer that declares a
            // large frame and then stalls must not hold memory it never sent
            // (#982). `reserve_payload` grows the buffer as bytes arrive.
            self.expected_payload_len = Some(declared);
        }

        let Some(expected) = self.expected_payload_len else {
            return self.poison("frame decoder lost its expected payload length");
        };
        let payload_needed = expected.saturating_sub(self.payload.len());
        let available = input.len().saturating_sub(consumed);
        let take = payload_needed.min(available);
        let Some(input_end) = consumed.checked_add(take) else {
            return self.poison("frame input offset overflow");
        };
        let Some(source) = input.get(consumed..input_end) else {
            return self.poison("frame payload slice out of bounds");
        };
        if let Err(_err) = self.reserve_payload(take, expected) {
            return self.poison(format!(
                "failed to reserve {take} more of {expected} frame payload bytes"
            ));
        }
        // alloc-bound: `reserve_payload` already made room for `take` bytes
        // that arrived in `input`, so this copy never grows the buffer.
        self.payload.extend_from_slice(source);
        consumed = input_end;

        if self.payload.len() < expected {
            return Ok((None, consumed));
        }

        match decode_message(&self.payload) {
            Ok((message, decoded_len)) if decoded_len == expected => {
                self.prefix_len = 0;
                self.expected_payload_len = None;
                self.payload.clear();
                Ok((Some(message), consumed))
            },
            Ok((_message, decoded_len)) => self.poison(format!(
                "decoded frame consumed {decoded_len} bytes, expected {expected}"
            )),
            Err(error) => {
                self.poisoned = true;
                Err(error)
            },
        }
    }

    /// Makes room for `additional` more payload bytes that have already
    /// arrived: to double the capacity, or to exactly what is needed when one
    /// chunk is larger, and never past `expected`.
    ///
    /// Within one frame, capacity therefore stays within twice the buffered
    /// payload and within the declared length, which `push` bounded by
    /// `max_frame_len`. Doubling
    /// keeps a frame fed in small pieces to amortized linear copying, and a
    /// frame that arrives whole is reserved once at its exact size.
    fn reserve_payload(
        &mut self,
        additional: usize,
        expected: usize,
    ) -> Result<(), std::collections::TryReserveError> {
        let needed = self.payload.len().saturating_add(additional);
        let capacity = self.payload.capacity();
        if needed <= capacity {
            return Ok(());
        }
        let target = capacity.saturating_mul(2).min(expected).max(needed);
        // alloc-bound: `target` is at most `max(expected, needed)`; `needed`
        // counts only delivered bytes and `expected <= max_frame_len`.
        self.payload
            .try_reserve_exact(target.saturating_sub(self.payload.len()))
    }

    /// Verifies that the stream ended exactly between frames.
    /// # Errors
    ///
    /// Returns [`CodecError::DecodeError`] if the decoder is poisoned or holds an
    /// incomplete length prefix or payload. An incomplete end poisons the decoder.
    pub fn finish(&mut self) -> CodecResult<()> {
        if self.poisoned {
            return Err(Self::poisoned_error());
        }
        if self.prefix_len == 0 && self.expected_payload_len.is_none() {
            return Ok(());
        }
        if let Some(expected) = self.expected_payload_len {
            return self.poison(format!(
                "incomplete frame payload: buffered {} of {expected} bytes",
                self.payload.len()
            ));
        }
        self.poison(format!(
            "incomplete length prefix: buffered {} of {} bytes",
            self.prefix_len,
            Self::PREFIX_LEN
        ))
    }

    /// Clears all buffered state and releases its payload allocation.
    ///
    /// Use this only for a new or otherwise independently re-established stream;
    /// reset cannot locate a trustworthy boundary in the stream that failed.
    pub fn reset(&mut self) {
        self.prefix = [0; Self::PREFIX_LEN];
        self.prefix_len = 0;
        self.expected_payload_len = None;
        self.payload = Vec::new();
        self.poisoned = false;
    }

    /// Returns the configured maximum payload size, excluding the prefix.
    #[must_use]
    pub const fn max_frame_len(&self) -> usize {
        self.max_frame_len
    }

    /// Returns the number of prefix and payload bytes currently buffered.
    #[must_use]
    pub fn buffered_len(&self) -> usize {
        self.prefix_len.saturating_add(self.payload.len())
    }

    fn poison<T>(&mut self, message: impl Into<String>) -> CodecResult<T> {
        self.poisoned = true;
        Err(CodecError::decode(message, CodecOperation::DecodeMessage))
    }

    fn poisoned_error() -> CodecError {
        CodecError::decode(
            "frame decoder is poisoned; reset it only for a new stream",
            CodecOperation::DecodeMessage,
        )
    }
}

impl Default for FrameDecoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Encodes a value into an existing byte slice.
///
/// Returns the number of bytes written. This is more efficient than [`encode`]
/// when you have a pre-allocated buffer, as it avoids allocation.
///
/// # Errors
///
/// Returns [`CodecError::BufferTooSmall`] if the buffer is not large enough.
///
/// # Examples
///
/// ```
/// use fortress_rollback::codec::encode_into;
///
/// let data: u32 = 42;
/// let mut buffer = [0u8; 64];
/// let len = encode_into(&data, &mut buffer)?;
/// assert!(len > 0);
/// assert!(len <= buffer.len());
/// # Ok::<(), fortress_rollback::codec::CodecError>(())
/// ```
pub fn encode_into<T: Serialize>(value: &T, buffer: &mut [u8]) -> CodecResult<usize> {
    bincode::serde::encode_into_slice(value, buffer, config()).map_err(|e| {
        // Check if this is a buffer-too-small error
        let msg = e.to_string();
        if msg.contains("UnexpectedEnd") || msg.contains("not enough") {
            CodecError::BufferTooSmall {
                required: 0, // bincode doesn't tell us the required size
                provided: buffer.len(),
            }
        } else {
            CodecError::encode(msg, CodecOperation::EncodeIntoBuffer)
        }
    })
}

/// Encodes a value by appending to an existing `Vec<u8>`.
///
/// This is useful when building up a message incrementally. The vector
/// will be extended as needed.
///
/// # Examples
///
/// ```
/// use fortress_rollback::codec::encode_append;
///
/// let mut buffer = Vec::new();
/// encode_append(&42u32, &mut buffer)?;
/// encode_append(&"hello", &mut buffer)?;
/// assert!(!buffer.is_empty());
/// # Ok::<(), fortress_rollback::codec::CodecError>(())
/// ```
pub fn encode_append<T: Serialize>(value: &T, buffer: &mut Vec<u8>) -> CodecResult<usize> {
    let start_len = buffer.len();
    let mut writer = FallibleVecWriter { buffer };
    bincode::serde::encode_into_std_write(value, &mut writer, config())
        .map(|_| buffer.len() - start_len)
        .map_err(|e| CodecError::encode(e.to_string(), CodecOperation::AppendToBuffer))
}

/// Computes the encoded length without allocating an output buffer.
pub(crate) fn encoded_len<T: Serialize>(value: &T) -> CodecResult<usize> {
    let mut writer = CountingWriter { len: 0 };
    bincode::serde::encode_into_std_write(value, &mut writer, config())
        .map(|_| writer.len)
        .map_err(|e| CodecError::encode(e.to_string(), CodecOperation::Encode))
}

/// Decodes a value from a byte slice.
///
/// Returns the decoded value and the number of bytes consumed.
///
/// This uses the crate's generic bincode configuration and is not
/// allocation-bounded. Do not use it for peer-controlled bytes whose decoded
/// type can contain length-prefixed containers such as `Vec`, `String`, or maps.
/// For received network [`Message`] bytes, use [`decode_message`] instead.
///
/// # Examples
///
/// ```
/// use fortress_rollback::codec::{encode, decode};
///
/// let original: u32 = 42;
/// let bytes = encode(&original)?;
/// let (decoded, bytes_read): (u32, _) = decode(&bytes)?;
/// assert_eq!(original, decoded);
/// assert_eq!(bytes_read, bytes.len());
/// # Ok::<(), fortress_rollback::codec::CodecError>(())
/// ```
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> CodecResult<(T, usize)> {
    bincode::serde::decode_from_slice(bytes, config())
        .map_err(|e| CodecError::decode(e.to_string(), CodecOperation::Decode))
}

/// Decodes a network [`Message`] without allocating from untrusted length prefixes.
///
/// This mirrors the crate's bincode configuration for the fixed network message
/// schema, but checks every variable-length field against the remaining packet
/// bytes before reserving memory.
///
/// Custom [`NonBlockingSocket`](crate::NonBlockingSocket) implementations should
/// use this for received peer bytes instead of generic bincode decoding. Generic
/// serde decoding cannot validate the `Message` schema's length-prefixed fields
/// before allocating for them.
///
/// # Errors
///
/// Returns [`CodecError::DecodeError`] when the message is truncated, contains an
/// invalid variant or boolean, contains an invalid connection-status,
/// floor-gossip, or checksum-report frame value, has trailing bytes, or declares
/// a length that cannot fit in the remaining packet.
pub fn decode_message(bytes: &[u8]) -> CodecResult<(Message, usize)> {
    let mut cursor = 0;
    let sentinel = read_array(bytes, &mut cursor, "message.header.sentinel")?;
    if sentinel != super::WIRE_SENTINEL {
        return Err(decode_message_error("invalid message header sentinel"));
    }
    let protocol_version =
        read_array::<1>(bytes, &mut cursor, "message.header.protocol_version")?[0];
    if protocol_version != crate::PROTOCOL_VERSION {
        return Err(decode_message_error(format!(
            "unsupported protocol version {protocol_version}"
        )));
    }
    let flags = read_array::<1>(bytes, &mut cursor, "message.header.flags")?[0];
    if flags != 0 {
        return Err(decode_message_error(format!(
            "unknown protocol flags 0x{flags:02x}"
        )));
    }
    let conn_id = read_u32(bytes, &mut cursor, "message.header.conn_id")?;
    if !super::is_valid_conn_id(conn_id) {
        return Err(decode_message_error(format!(
            "invalid connection ID 0x{conn_id:08x}"
        )));
    }
    let header = MessageHeader {
        sentinel,
        protocol_version,
        flags,
        conn_id,
    };
    let [variant] = read_array::<1>(bytes, &mut cursor, "message.body.variant")?;
    let body = match variant {
        0 => MessageBody::SyncRequest(decode_sync_request(bytes, &mut cursor)?),
        1 => MessageBody::SyncReply(decode_sync_reply(bytes, &mut cursor)?),
        2 => MessageBody::Input(decode_input(bytes, &mut cursor)?),
        3 => MessageBody::InputAck(InputAck {
            ack_frame: Frame::new(read_i32(bytes, &mut cursor, "input_ack.ack_frame")?),
        }),
        4 => MessageBody::QualityReport(QualityReport {
            frame_advantage: read_i16(bytes, &mut cursor, "quality_report.frame_advantage")?,
            ping: read_u128(bytes, &mut cursor, "quality_report.ping")?,
        }),
        5 => MessageBody::QualityReply(QualityReply {
            pong: read_u128(bytes, &mut cursor, "quality_reply.pong")?,
        }),
        6 => MessageBody::ChecksumReport(ChecksumReport {
            checksum: read_u128(bytes, &mut cursor, "checksum_report.checksum")?,
            frame: read_frame(bytes, &mut cursor, "checksum_report.frame", false)?,
            basis_token: read_u64(bytes, &mut cursor, "checksum_report.basis_token")?,
        }),
        7 => MessageBody::KeepAlive,
        // Floor-round variants (double-failure-relay connected-relay reorder fix,
        // S55), appended after the original core block — see the `MessageBody`
        // enum comment. Hot-join variants occupy discriminants 10..=16 in every
        // build; builds without the feature recognize and reject them below.
        8 => MessageBody::FloorRequest(FloorRequest {
            round_seq: read_u32(bytes, &mut cursor, "floor_request.round_seq")?,
        }),
        9 => MessageBody::FloorReply(decode_floor_reply(bytes, &mut cursor)?),
        #[cfg(feature = "hot-join")]
        10 => MessageBody::JoinRequest(JoinRequest {
            player_handle: read_player_domain(bytes, &mut cursor, "join_request.player_handle")?,
        }),
        #[cfg(feature = "hot-join")]
        11 => MessageBody::StateSnapshot(decode_state_snapshot(bytes, &mut cursor)?),
        #[cfg(feature = "hot-join")]
        12 => MessageBody::StateSnapshotAck(StateSnapshotAck {
            frame: Frame::new(read_i32(bytes, &mut cursor, "state_snapshot_ack.frame")?),
        }),
        #[cfg(feature = "hot-join")]
        13 => MessageBody::ReactivateSlot(ReactivateSlot {
            handle: read_player_domain(bytes, &mut cursor, "reactivate_slot.handle")?,
            frame: Frame::new(read_i32(bytes, &mut cursor, "reactivate_slot.frame")?),
        }),
        #[cfg(feature = "hot-join")]
        14 => MessageBody::ReactivateSlotAck(ReactivateSlotAck {
            handle: read_player_domain(bytes, &mut cursor, "reactivate_slot_ack.handle")?,
            frame: Frame::new(read_i32(bytes, &mut cursor, "reactivate_slot_ack.frame")?),
            concluded: read_bool(bytes, &mut cursor, "reactivate_slot_ack.concluded")?,
        }),
        #[cfg(feature = "hot-join")]
        15 => MessageBody::JoinCommitted(JoinCommitted {
            handle: read_player_domain(bytes, &mut cursor, "join_committed.handle")?,
            frame: Frame::new(read_i32(bytes, &mut cursor, "join_committed.frame")?),
        }),
        #[cfg(feature = "hot-join")]
        16 => MessageBody::JoinAborted(JoinAborted {
            handle: read_player_domain(bytes, &mut cursor, "join_aborted.handle")?,
            frame: Frame::new(read_i32(bytes, &mut cursor, "join_aborted.frame")?),
        }),
        #[cfg(not(feature = "hot-join"))]
        10..=16 => {
            return Err(decode_message_error(format!(
                "message body variant {variant} requires the disabled hot-join feature"
            )))
        },
        17 => MessageBody::Goodbye(Goodbye {
            reason: read_array::<1>(bytes, &mut cursor, "goodbye.reason")?[0],
        }),
        18 => MessageBody::DropPrepare(decode_drop_prepare(bytes, &mut cursor)?),
        19 => MessageBody::DropReport(decode_drop_report(bytes, &mut cursor)?),
        20 => MessageBody::DropBackfill(decode_drop_backfill(bytes, &mut cursor)?),
        21 => MessageBody::DropCommit(DropCommit {
            operation: decode_drop_operation_id(bytes, &mut cursor, "drop_commit")?,
            cut: read_frame(bytes, &mut cursor, "drop_commit.cut", true)?,
            cut_digest: read_u64(bytes, &mut cursor, "drop_commit.cut_digest")?,
        }),
        22 => {
            let operation = decode_drop_operation_id(bytes, &mut cursor, "drop_abort")?;
            let reason = decode_drop_abort_reason(bytes, &mut cursor)?;
            let terminal_epoch = read_u32(bytes, &mut cursor, "drop_abort.terminal_epoch")?;
            let target_len = read_usize(bytes, &mut cursor, "drop_abort.targets.len")?;
            ensure_length_within_remaining(bytes, cursor, target_len, 4, "drop_abort.targets")?;
            // alloc-bound: the length is validated against the remaining packet
            // bytes, so the vector is bounded by the datagram size.
            let mut targets = Vec::new();
            targets.try_reserve_exact(target_len).map_err(|_err| {
                decode_message_error(format!("failed to reserve {target_len} drop abort targets"))
            })?;
            for _ in 0..target_len {
                targets.push(DropTarget {
                    handle: read_u16(bytes, &mut cursor, "drop_abort.targets.handle")?,
                    generation: read_u16(bytes, &mut cursor, "drop_abort.targets.generation")?,
                });
            }
            MessageBody::DropAbort(DropAbort {
                operation,
                reason,
                terminal_epoch,
                targets,
            })
        },
        other => {
            return Err(decode_message_error(format!(
                "unknown message body variant {}",
                other
            )))
        },
    };

    if cursor != bytes.len() {
        return Err(decode_message_error(format!(
            "message has {} trailing byte(s)",
            bytes.len() - cursor
        )));
    }

    Ok((Message { header, body }, cursor))
}

/// Decodes a value from a byte slice, ignoring the bytes consumed.
///
/// This is a convenience function when you don't care about how many bytes were read.
/// Like [`decode`], this is not allocation-bounded; use [`decode_message`] for
/// received peer [`Message`] bytes instead of generic bincode decoding.
///
/// # Examples
///
/// ```
/// use fortress_rollback::codec::{encode, decode_value};
///
/// let original: u32 = 42;
/// let bytes = encode(&original)?;
/// let decoded: u32 = decode_value(&bytes)?;
/// assert_eq!(original, decoded);
/// # Ok::<(), fortress_rollback::codec::CodecError>(())
/// ```
pub fn decode_value<T: DeserializeOwned>(bytes: &[u8]) -> CodecResult<T> {
    decode(bytes).map(|(value, _)| value)
}

/// Compile-time byte limit [`decode_bounded`] applies to the bytes a decoded
/// value claims.
///
/// Through serde, bincode charges each primitive, string and byte buffer
/// against a configured `Limit` before reading it. With the default no-limit
/// config, an owned string or byte buffer whose length prefix claims `u64::MAX`
/// is allocated as `vec![0u8; u64::MAX]` *before* any data is read (an
/// allocator-abort / OOM DoS, the RUSTSEC-2022-0035 class). Even under the
/// limit, a prefix just inside it allocates that much before the read fails, so
/// the depth wrapper also decodes owned strings and byte buffers through their
/// borrowed form (#983), and offers no size hint for an input-sized sequence or
/// map, which bincode never charges (#1002). Decoding
/// peer-controlled bytes into a user `Config::State` must use these bounds.
///
/// This mirrors [`crate::rle::DEFAULT_MAX_DECODED_LEN`] (64 MiB): a single
/// rollback state snapshot far below it, far above any plausible decode buffer.
pub(crate) const MAX_BOUNDED_DECODE_LEN: usize = crate::rle::DEFAULT_MAX_DECODED_LEN;

/// Decodes a value from a byte slice with a fixed per-decode byte limit, so a
/// corrupt or malicious length prefix cannot trigger an oversized allocation.
///
/// Identical to [`decode_value`] except for its allocation bounds:
///
/// - The bincode config carries a
///   [`Limit`](bincode::config::Configuration::with_limit) of
///   [`MAX_BOUNDED_DECODE_LEN`] bytes, which rejects a claimed primitive, string
///   or byte buffer once the running total would pass it.
/// - The depth-limited wrapper decodes owned strings and byte buffers through
///   bincode's borrowed form, which checks a declared length against the bytes
///   actually present before anything is allocated. A length prefix past the
///   end of `bytes` is an error that allocates nothing.
/// - The wrapper offers no size hint for a sequence or map whose length comes
///   from the input, which bincode does not charge against the limit, so a
///   visitor reserves only as elements actually decode, however many its
///   length prefixes declare (#1002). A hand-written visitor that allocates
///   from its own reading of the bytes is outside these bounds.
/// - `bytes` is pre-rejected when it is itself longer than the cap.
///
/// As with every Serde decoder, this accounts for allocation requested through
/// the deserializer; it cannot police allocation performed directly inside a
/// hand-written `Deserialize` impl.
///
/// Use this (not [`decode_value`]) for any value reconstructed from
/// peer-controlled bytes whose type can contain a length-prefixed container.
///
/// # Bounds both *allocation* and *recursion depth*
///
/// The byte limit above caps total bytes allocated; on its own it does **not**
/// cap the decode's call stack. bincode decodes a recursive type (one
/// transitively containing `Box<Self>`, `Vec<Self>`, etc.) by recursing once per
/// level of nesting, and a deeply-nested value can be encoded in far fewer bytes
/// than [`MAX_BOUNDED_DECODE_LEN`] (each level adds only a tag/length byte or
/// two), so a malicious blob could stay under the byte cap yet overflow the
/// stack mid-decode — an uncatchable abort, not a recoverable `Err`. Because
/// `Config::State` is only `DeserializeOwned` (it may legitimately be
/// recursive), this function decodes through
/// [`deserialize_depth_limited`](super::codec_depth::deserialize_depth_limited),
/// which **rejects** nesting deeper than
/// [`MAX_DECODE_DEPTH`](super::codec_depth::MAX_DECODE_DEPTH) with a recoverable
/// `Err` before the stack can overflow. A `Send` bound (which a thread-stack
/// trick would require) is therefore not needed, and no value shallower than the
/// limit is affected.
///
/// # Errors
///
/// Returns [`CodecError::DecodeError`] when `bytes` exceeds the byte cap, when a
/// declared string or byte-buffer length exceeds the cap or the bytes present,
/// when container nesting exceeds
/// [`MAX_DECODE_DEPTH`](super::codec_depth::MAX_DECODE_DEPTH), when the value
/// yields more sequence and map entries than one per input byte plus
/// [`EMPTY_ENTRY_ALLOWANCE`](super::codec_depth::EMPTY_ENTRY_ALLOWANCE), or when
/// bincode otherwise fails to decode, including truncated input or trailing
/// bytes.
#[cfg(feature = "hot-join")]
pub(crate) fn decode_bounded<T: DeserializeOwned>(bytes: &[u8]) -> CodecResult<T> {
    // alloc-bound: the same bounds as `decode_bounded_with_consumed`: the
    // pre-reject, the bincode `Limit`, and the depth wrapper's borrowed
    // strings and absent input-sized size hints. This path additionally bounds
    // recursion DEPTH via the depth-limited deserializer below.
    reject_over_cap(bytes.len())?;
    let config = bounded_decode_config();
    // A serde seed preserves the existing depth-limited deserializer while
    // allowing bincode to report exact consumption from its borrowed slice
    // reader. This rejects bytes hidden inside `StateSnapshot::state_bytes`;
    // exact outer-message consumption alone cannot see that nested padding.
    let seed = super::codec_depth::DepthLimitedSeed::<T>::new(
        super::codec_depth::MAX_DECODE_DEPTH,
        super::codec_depth::entry_budget_for(bytes.len()),
    );
    // The budget came from `bytes.len()`, and the check below makes that the
    // consumed length, so the entries drawn need no second check.
    let ((value, _drawn), consumed) =
        bincode::serde::seed_decode_from_slice(seed, bytes, config)
            .map_err(|e| CodecError::decode(e.to_string(), CodecOperation::Decode))?;
    if consumed != bytes.len() {
        return Err(CodecError::decode(
            format!(
                "bounded value has {} trailing byte(s)",
                bytes.len() - consumed
            ),
            CodecOperation::Decode,
        ));
    }
    Ok(value)
}

/// [`decode_bounded`] variant that also returns the number of bytes consumed,
/// for callers that decode several bounded values back-to-back from one slice
/// (e.g. the hot-join bridge-input blob: `num_players` fixed-width inputs
/// concatenated) and must verify exact consumption.
///
/// This path applies both the Serde-managed allocation limit and the shared
/// recursion-depth limit. Although `Config::Input` is `Copy`, a hand-written
/// `Deserialize` impl can recursively decode and discard a non-`Copy` helper
/// before returning the input value, so the returned type alone does not prove
/// that decoding is non-recursive.
pub(crate) fn decode_bounded_with_consumed<T: DeserializeOwned>(
    bytes: &[u8],
) -> CodecResult<(T, usize)> {
    // alloc-bound: string and byte-buffer sizes here are bounded by
    // `bytes.len()`, itself at most MAX_BOUNDED_DECODE_LEN (64 MiB). (1)
    // `bytes` is pre-rejected when longer than the cap. (2) Owned strings and
    // byte buffers decode through bincode's borrowed form (see `codec_depth`),
    // so a length prefix past the input errs before anything is allocated, and
    // a valid one copies only bytes that are present. (3) Input-sized sequences
    // and maps, whose declared counts bincode does not charge against its
    // `Limit`, offer no size hint, so visitors reserve only for elements that
    // actually decoded (#1002). (4) The depth wrapper charges every
    // input-sized sequence element and map entry against a budget of one per
    // input byte plus `EMPTY_ENTRY_ALLOWANCE`, so elements whose encoding is
    // empty cannot make a length prefix drive unbounded work (#1000). A
    // custom `Deserialize`
    // implementation remains responsible for any allocation it performs
    // without going through the deserializer.
    reject_over_cap(bytes.len())?;
    decode_bounded_prefix_with_consumed(bytes)
}

/// Decodes one allocation-bounded value from the front of a potentially larger
/// byte stream and returns its consumed length.
///
/// Unlike [`decode_bounded_with_consumed`], this does not reject the source
/// slice merely because the *remaining stream* exceeds
/// [`MAX_BOUNDED_DECODE_LEN`]. The bincode `Limit` still caps every
/// deserializer-accounted byte claim made by this one value before allocation,
/// strings and byte buffers are checked against the bytes present, input-sized
/// sequences and maps offer no size hint, and the depth-limited seed
/// rejects recursive decoding past the shared limit.
/// This is required by replay files, which concatenate many individually
/// bounded inputs and intentionally allow a caller-controlled total file-size
/// policy larger than the per-value cap.
///
/// The value's sequence and map entries are charged against one per byte of
/// the remaining stream (capped at [`MAX_BOUNDED_DECODE_LEN`]) plus
/// [`EMPTY_ENTRY_ALLOWANCE`](super::codec_depth::EMPTY_ENTRY_ALLOWANCE) while it
/// decodes, and afterwards against one per byte it consumed plus the same
/// allowance (#1000). The second check keeps a stream of many short values
/// from drawing the whole stream's budget once per value, which would make
/// decoding it quadratic.
pub(crate) fn decode_bounded_prefix_with_consumed<T: DeserializeOwned>(
    bytes: &[u8],
) -> CodecResult<(T, usize)> {
    let config = bounded_decode_config();
    // The `Limit` caps the bytes this one value consumes, so the entry budget
    // comes from at most that many bytes of the remaining stream.
    let seed = super::codec_depth::DepthLimitedSeed::<T>::new(
        super::codec_depth::MAX_DECODE_DEPTH,
        super::codec_depth::entry_budget_for(bytes.len().min(MAX_BOUNDED_DECODE_LEN)),
    );
    let ((value, drawn), consumed) = bincode::serde::seed_decode_from_slice(seed, bytes, config)
        .map_err(|e| CodecError::decode(e.to_string(), CodecOperation::Decode))?;
    let budget = super::codec_depth::entry_budget_for(consumed);
    if drawn > budget {
        return Err(CodecError::decode(
            format!(
                "bounded value drew {drawn} sequence and map entries from {consumed} byte(s), \
                 above its entry budget of {budget}"
            ),
            CodecOperation::Decode,
        ));
    }
    Ok((value, consumed))
}

/// Rejects an input slice longer than [`MAX_BOUNDED_DECODE_LEN`] before any
/// decode begins — the first of the two allocation bounds shared by
/// [`decode_bounded`] and [`decode_bounded_with_consumed`].
fn reject_over_cap(len: usize) -> CodecResult<()> {
    if len > MAX_BOUNDED_DECODE_LEN {
        return Err(CodecError::decode(
            format!("input length {len} exceeds bounded-decode cap {MAX_BOUNDED_DECODE_LEN}"),
            CodecOperation::Decode,
        ));
    }
    Ok(())
}

/// The bincode config for bounded peer-decodes: the shared codec config
/// ([`config`]'s `standard().with_little_endian().with_fixed_int_encoding()`,
/// kept byte-for-byte identical) plus a [`MAX_BOUNDED_DECODE_LEN`] byte limit.
/// `with_limit` is an inherent method on the concrete `Configuration`, so this
/// is built from the concrete base rather than the `impl Config` return of
/// [`config`].
fn bounded_decode_config() -> impl bincode::config::Config {
    bincode::config::standard()
        .with_little_endian()
        .with_fixed_int_encoding()
        .with_limit::<MAX_BOUNDED_DECODE_LEN>()
}

#[cfg(test)]
fn assert_wire_golden_suite(
    wire_version: u8,
    fixtures: Vec<(&'static str, Message)>,
    expected: fn(&MessageBody) -> &'static [u8],
) {
    use crate::metrics::MessageKind;

    assert_eq!(wire_version, crate::PROTOCOL_VERSION);
    assert_eq!(fixtures.len(), MessageKind::COUNT);
    let mut seen_kinds = [false; MessageKind::COUNT];
    for (variant, message) in fixtures {
        let kind = message.kind();
        let kind_index = MessageKind::ALL
            .iter()
            .position(|candidate| *candidate == kind)
            .expect("message kind must belong to MessageKind::ALL");
        let seen = seen_kinds
            .get_mut(kind_index)
            .expect("message kind index must be in bounds");
        assert!(!*seen, "duplicate fixture for {kind:?}");
        *seen = true;

        let expected_bytes = expected(&message.body);
        let encoded = encode(&message).expect("fixture must encode");
        assert_eq!(encoded, expected_bytes, "encoded bytes for {variant}");
        assert_eq!(
            message.encoded_len(),
            expected_bytes.len(),
            "encoded length for {variant}"
        );
        if !matches!(
            &message.body,
            MessageBody::JoinRequest(_)
                | MessageBody::StateSnapshot(_)
                | MessageBody::StateSnapshotAck(_)
                | MessageBody::ReactivateSlot(_)
                | MessageBody::ReactivateSlotAck(_)
                | MessageBody::JoinCommitted(_)
                | MessageBody::JoinAborted(_)
        ) || cfg!(feature = "hot-join")
        {
            let (manual, consumed) =
                decode_message(expected_bytes).expect("enabled fixture must manually decode");
            assert_eq!(manual, message, "manual decode for {variant}");
            assert_eq!(
                consumed,
                expected_bytes.len(),
                "consumed bytes for {variant}"
            );
        }
    }
    assert!(seen_kinds.into_iter().all(std::convert::identity));
}

#[cfg(test)]
#[path = "wire_golden_v6.rs"]
mod wire_golden_v6;

// The released v1-v5 suites are frozen bytes. Their Rust literals build the
// current message structs, which v4, v5 and v6 changed, so they are checked as
// packet bytes rather than compiled. The immutable legacy-0.9 fixture module imports
// the historical v1 name for its opposite-direction framing checks.
#[cfg(test)]
#[path = "released_wire_goldens.rs"]
mod released_wire_goldens;
#[cfg(test)]
use self::released_wire_goldens::v1 as wire_golden_v1;

#[cfg(test)]
#[path = "wire_golden_legacy_0_9.rs"]
mod wire_golden_legacy_0_9;

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;

#[cfg(all(test, feature = "hot-join"))]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod hot_join_tests;
