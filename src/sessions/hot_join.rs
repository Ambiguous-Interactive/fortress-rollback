//! Hot-join snapshot serialization and capture/apply helpers.
//!
//! This module is the bridge between a host's saved `Config::State` and the
//! `StateSnapshot` wire message: it serializes/deserializes `Config::State`,
//! captures a snapshot from a host `SyncLayer`, and applies a received
//! snapshot on a joiner `SyncLayer`. Chunk 5's orchestration drives these
//! helpers; until then everything carries `#[allow(dead_code)]`.
//!
//! All items are `pub(crate)` and gated behind the `hot-join` feature.
//!
//! # Bounded deserialization (allocation and recursion depth)
//!
//! A received `StateSnapshot::state_bytes` is peer-controlled. The wire-level
//! [`decode_message`](crate::network::codec::decode_message) already bounds the
//! `state_bytes` *length prefix* to the packet, so the `&[u8]` reaching
//! `deserialize_state` is finite. But the bytes themselves still describe a
//! user `Config::State` whose `Deserialize` impl may contain length-prefixed
//! containers; a corrupt snapshot could claim an enormous embedded length.
//! `deserialize_state` therefore decodes through `codec::decode_bounded`, which
//! checks a string or byte-buffer length prefix against the bytes present
//! before anything is allocated (#983), and offers no size hint for a sequence
//! or map whose length comes from the input (#1002). A hostile length prefix
//! therefore cannot make serde's visitors reserve memory for elements that are
//! not present, and the decode yields at most one sequence or map entry per
//! input byte plus a fixed allowance for empty-encoded entries, so a prefix
//! over unit-like elements cannot drive unbounded work either (#1000). A
//! `Config::State` holding up to 4,096 empty-encoded entries always decodes;
//! one whose entries exceed its bytes plus that allowance fails. A hand-written
//! `Deserialize` implementation remains responsible for allocations it
//! performs directly, and for any input-derived `deserialize_tuple` length.
//!
//! The byte cap alone bounds *allocation* but not *recursion depth*: bincode
//! decodes a recursive type by recursing, and a pathologically deeply-nested
//! `Config::State` (e.g. `enum Tree { Leaf(u8), Node(Box<Tree>) }` nested
//! thousands deep) can be encoded in far fewer bytes than the
//! `MAX_BOUNDED_DECODE_LEN` cap yet still exhaust the call stack while decoding.
//! `codec::decode_bounded` therefore *also* bounds recursion depth: it decodes
//! through a depth-limited serde wrapper that **rejects** nesting beyond
//! `codec_depth::MAX_DECODE_DEPTH` with a recoverable `Err` instead of
//! overflowing the stack (B-codec). So a deeply-recursive snapshot blob from a
//! hostile peer is a clean decode error, not an uncatchable abort. (A
//! `Config::State` nested *within* that generous limit decodes normally; the
//! limit is far deeper than any realistic game state.) See `decode_bounded` /
//! `codec_depth` in the [`codec`](crate::network::codec) module for the full
//! allocation- and depth-bound analysis.

use crate::network::codec;
use crate::network::messages::{
    ChecksumBasis, ConnectionStatus, Message, MessageBody, MessageHeader,
};
use crate::report_violation;
use crate::sync_layer::SyncLayer;
use crate::telemetry::{ViolationKind, ViolationSeverity};
use crate::{
    Config, FortressError, FortressRequest, Frame, InvalidFrameReason, InvalidRequestKind,
    SerializationErrorKind,
};

#[cfg(feature = "hot-join")]
use crate::frame_info::PlayerInput;
#[cfg(feature = "hot-join")]
use crate::network::messages::StateSnapshot;
#[cfg(feature = "hot-join")]
use crate::{InputStatus, InputVec, InternalErrorKind, PlayerHandle};

/// Default cap for a complete encoded hot-join `StateSnapshot` message.
///
/// The built-in UDP sockets use a 4 KiB receive buffer, so the default keeps
/// host snapshots within what those sockets can receive as one datagram. Users
/// with custom transports or larger socket buffers can raise this through
/// `SessionBuilder::with_hot_join_max_snapshot_wire_bytes`.
#[cfg(feature = "hot-join")]
pub(crate) const DEFAULT_HOT_JOIN_MAX_SNAPSHOT_WIRE_BYTES: usize = 4096;

/// Serializes a host's `Config::State` into bincode-compatible bytes for a `StateSnapshot`.
///
/// Mirrors how the protocol `InputBytes` type maps serialization failures: the
/// codec encode is the should-never-happen path (a `Config::State` whose
/// `Serialize` impl fails), so a failure is reported via `report_violation!`
/// and surfaced as a structured serialization error rather than panicking.
///
/// # Errors
///
/// Returns [`FortressError::SerializationErrorStructured`] if the codec fails to
/// encode `state` (indicates a bug in the user's `Config::State` serialization).
// dead_code: consumed by chunk 5's host snapshot orchestration.
#[cfg(feature = "hot-join")]
#[allow(dead_code)]
pub(crate) fn serialize_state<T: Config>(state: &T::State) -> Result<Vec<u8>, FortressError> {
    codec::encode(state).map_err(|err| {
        report_violation!(
            ViolationSeverity::Critical,
            ViolationKind::InternalError,
            "Failed to serialize Config::State for hot-join snapshot: {}. This likely indicates a bug in your Config::State serialization.",
            err
        );
        FortressError::SerializationErrorStructured {
            kind: crate::SerializationErrorKind::Custom("hot-join state serialization failed"),
        }
    })
}

#[cfg(feature = "hot-join")]
fn hot_join_serialization_error(message: &'static str) -> FortressError {
    FortressError::SerializationErrorStructured {
        kind: SerializationErrorKind::Custom(message),
    }
}

#[cfg(feature = "hot-join")]
fn serialized_state_len<T: Config>(state: &T::State) -> Result<usize, FortressError> {
    codec::encoded_len(state).map_err(|err| {
        report_violation!(
            ViolationSeverity::Critical,
            ViolationKind::InternalError,
            "Failed to measure Config::State for hot-join snapshot: {}. This likely indicates a bug in your Config::State serialization.",
            err
        );
        hot_join_serialization_error("hot-join state serialization failed")
    })
}

#[cfg(feature = "hot-join")]
#[allow(clippy::too_many_arguments)]
fn snapshot_wire_len(
    frame: Frame,
    num_players: usize,
    checksum: Option<u128>,
    state_bytes_len: usize,
    bridge_inputs_len: usize,
    bridge_statuses: &[ConnectionStatus],
    certified_dropped: &[u16],
    checksum_basis: &ChecksumBasis,
) -> Result<usize, FortressError> {
    // The skeleton carries the (small, num_players-bounded) per-slot statuses
    // verbatim so their exact encoded footprint is measured rather than
    // approximated; only the two byte blobs are added arithmetically below.
    let skeleton_snapshot = StateSnapshot {
        frame,
        num_players,
        state_bytes: Vec::new(),
        bridge_inputs: Vec::new(),
        // alloc-bound: at most the session's validated num_players entries
        // (the capture sites pass their own connection-status table).
        bridge_statuses: bridge_statuses.to_vec(),
        checksum,
        // alloc-bound: at most the session's validated num_players handles.
        certified_dropped: certified_dropped.to_vec(),
        checksum_basis: ChecksumBasis::none(),
    };
    let empty_message = Message {
        header: MessageHeader::new(0),
        body: MessageBody::StateSnapshot(skeleton_snapshot),
    };

    let overhead = codec::encoded_len(&empty_message).map_err(|err| {
        report_violation!(
            ViolationSeverity::Critical,
            ViolationKind::InternalError,
            "Failed to measure hot-join StateSnapshot wire overhead: {}",
            err
        );
        hot_join_serialization_error("hot-join snapshot wire-size measurement failed")
    })?;

    overhead
        .checked_add(checksum_basis.events.len().saturating_mul(8))
        .and_then(|len| len.checked_add(state_bytes_len))
        .and_then(|len| len.checked_add(bridge_inputs_len))
        .ok_or_else(|| {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Hot-join snapshot wire length overflow: overhead {} + state {} + bridge {} bytes",
                overhead,
                state_bytes_len,
                bridge_inputs_len
            );
            hot_join_serialization_error("hot-join snapshot exceeds configured byte limit")
        })
}

#[cfg(feature = "hot-join")]
#[allow(clippy::too_many_arguments)]
fn validate_snapshot_wire_size(
    frame: Frame,
    num_players: usize,
    checksum: Option<u128>,
    state_bytes_len: usize,
    bridge_inputs_len: usize,
    bridge_statuses: &[ConnectionStatus],
    certified_dropped: &[u16],
    checksum_basis: &ChecksumBasis,
    max_snapshot_wire_bytes: usize,
) -> Result<(), FortressError> {
    if max_snapshot_wire_bytes == 0 {
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::Configuration,
            "Hot-join max snapshot wire bytes must be greater than zero"
        );
        return Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "hot_join_max_snapshot_wire_bytes",
                min: 1,
                max: u64::MAX,
                actual: 0,
            },
        });
    }

    let wire_len = snapshot_wire_len(
        frame,
        num_players,
        checksum,
        state_bytes_len,
        bridge_inputs_len,
        bridge_statuses,
        certified_dropped,
        checksum_basis,
    )?;
    if wire_len > max_snapshot_wire_bytes {
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::NetworkProtocol,
            "Hot-join snapshot at frame {} encodes to {} bytes (state {} bytes, bridge inputs {} bytes), exceeding configured max {}",
            frame,
            wire_len,
            state_bytes_len,
            bridge_inputs_len,
            max_snapshot_wire_bytes
        );
        return Err(hot_join_serialization_error(
            "hot-join snapshot exceeds configured byte limit",
        ));
    }

    Ok(())
}

/// Deserializes a `Config::State` from peer-controlled snapshot bytes.
///
/// Decodes through `codec::decode_bounded` so a corrupt or malicious snapshot
/// cannot trigger an oversized allocation through the deserializer: a string or
/// byte buffer is allocated only for bytes that are present, input-sized
/// sequences and maps offer no size hint (so visitors reserve only for elements
/// that actually decoded), and `bytes` longer than `MAX_BOUNDED_DECODE_LEN`
/// (64 MiB) is rejected outright.
/// Hand-written `Deserialize` implementations remain responsible for
/// allocations they perform directly. See
/// `codec::decode_bounded` for the full bincode allocation-bound analysis. The
/// incoming `bytes` slice is itself already bounded to the packet by chunk-2's
/// [`decode_message`](crate::network::codec::decode_message).
///
/// # Allocation AND recursion depth are bounded
///
/// The byte cap bounds memory; `codec::decode_bounded` additionally bounds stack
/// depth. A `Config::State` that is recursive (e.g. a linked/tree type holding
/// `Box<Self>`) can be encoded deeply nested in far fewer bytes than the cap, and
/// bincode decodes it by recursing — so it decodes through a depth-limited serde
/// wrapper that **rejects** nesting beyond `codec_depth::MAX_DECODE_DEPTH` with a
/// recoverable `Err` rather than overflowing the stack. A state nested within
/// that (generous) limit decodes normally; see the
/// [module docs](self#bounded-deserialization-allocation-and-recursion-depth).
///
/// # Errors
///
/// Returns [`FortressError::SerializationErrorStructured`] if `bytes` are
/// truncated, malformed, contain trailing bytes, exceed the bounded-decode cap,
/// declare a string or byte-buffer length past the bytes present, or are
/// nested past the recursion-depth limit. These malformed Serde structures
/// yield `Err` rather than an oversized deserializer allocation or
/// stack-overflow abort.
// dead_code: consumed by chunk 5's joiner snapshot orchestration.
#[cfg(feature = "hot-join")]
#[allow(dead_code)]
pub(crate) fn deserialize_state<T: Config>(bytes: &[u8]) -> Result<T::State, FortressError> {
    // alloc-bound: delegated to codec::decode_bounded, which allocates strings
    // and byte buffers only for bytes present, offers no input-sized size
    // hints, and pre-rejects an over-cap input length. A
    // malicious huge-length prefix yields Err here, never an OOM (#983).
    codec::decode_bounded::<T::State>(bytes).map_err(|err| {
        // Not a should-never-happen path: peer bytes are untrusted, so a decode
        // failure is an ordinary rejected-input outcome, reported at Warning.
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::NetworkProtocol,
            "Failed to deserialize hot-join snapshot state ({} byte(s)): {}",
            bytes.len(),
            err
        );
        FortressError::SerializationErrorStructured {
            kind: crate::SerializationErrorKind::Custom("hot-join state deserialization failed"),
        }
    })
}

/// Captures a `StateSnapshot` from a host's saved state at `frame`.
///
/// Reads the saved state and checksum at `frame` via
/// `SyncLayer::capture_snapshot_state`, serializes the state, and builds a
/// `StateSnapshot { frame, num_players, state_bytes, bridge_inputs: [], checksum, certified_dropped: Vec::new(), checksum_basis }`
/// (the 2-peer serve shape: empty bridge inputs).
///
/// Returns `Ok(None)` when there is no valid saved state at `frame` (the slot is
/// empty or has wrapped to a different frame), so the host can wait or skip
/// rather than treat a not-yet-available frame as an error.
///
/// # Errors
///
/// Returns [`FortressError::SerializationErrorStructured`] only if serializing
/// the (present) saved state fails — see `serialize_state`.
// dead_code: consumed by chunk 5's host snapshot orchestration.
#[cfg(feature = "hot-join")]
#[allow(dead_code)]
pub(crate) fn capture_snapshot<T: Config>(
    sync_layer: &SyncLayer<T>,
    frame: Frame,
    num_players: usize,
) -> Result<Option<StateSnapshot>, FortressError>
where
    // `capture_snapshot_state` clones the saved state out of its cell.
    T::State: Clone,
{
    capture_snapshot_with_max_wire_bytes(
        sync_layer,
        frame,
        num_players,
        DEFAULT_HOT_JOIN_MAX_SNAPSHOT_WIRE_BYTES,
    )
}

/// Captures a host snapshot after validating the complete encoded wire length.
///
/// This is the configurable form used by P2P hot-join orchestration. It measures
/// the serialized state before allocating `state_bytes` so an over-limit state is
/// rejected deterministically instead of being repeatedly encoded into packets
/// a built-in socket cannot receive.
#[cfg(feature = "hot-join")]
#[allow(dead_code)]
pub(crate) fn capture_snapshot_with_max_wire_bytes<T: Config>(
    sync_layer: &SyncLayer<T>,
    frame: Frame,
    num_players: usize,
    max_snapshot_wire_bytes: usize,
) -> Result<Option<StateSnapshot>, FortressError>
where
    // `capture_snapshot_state` clones the saved state out of its cell.
    T::State: Clone,
{
    capture_snapshot_with_exclusions(
        sync_layer,
        frame,
        num_players,
        max_snapshot_wire_bytes,
        &[],
        ChecksumBasis::none(),
    )
}

/// Captures a host snapshot with the certified-dropped membership exclusions
/// that a fresh joiner must import.
#[cfg(feature = "hot-join")]
pub(crate) fn capture_snapshot_with_exclusions<T: Config>(
    sync_layer: &SyncLayer<T>,
    frame: Frame,
    num_players: usize,
    max_snapshot_wire_bytes: usize,
    certified_dropped: &[u16],
    checksum_basis: ChecksumBasis,
) -> Result<Option<StateSnapshot>, FortressError>
where
    // `capture_snapshot_state` clones the saved state out of its cell.
    T::State: Clone,
{
    let Some((state, checksum)) = sync_layer.capture_snapshot_state(frame) else {
        return Ok(None);
    };
    let state_len = serialized_state_len::<T>(&state)?;
    validate_snapshot_wire_size(
        frame,
        num_players,
        checksum,
        state_len,
        0,
        &[],
        certified_dropped,
        &checksum_basis,
        max_snapshot_wire_bytes,
    )?;
    let state_bytes = serialize_state::<T>(&state)?;
    Ok(Some(StateSnapshot {
        frame,
        num_players,
        state_bytes,
        // 2-peer serve shape: snapshot.frame == F, no bridge and no per-slot
        // statuses. Emptiness (of both fields) is the wire discriminator the
        // joiner roles validate fail-closed.
        bridge_inputs: Vec::new(),
        bridge_statuses: Vec::new(),
        // alloc-bound: at most the session's validated num_players handles.
        certified_dropped: certified_dropped.to_vec(),
        checksum,
        checksum_basis,
    }))
}

/// Captures an **N-peer** serve snapshot at the snapshot frame `S`, embedding
/// the already-encoded bridge-input blob (the confirmed inputs at `S` for all
/// `num_players` slots — see [`encode_bridge_inputs`]) and the coordinator's
/// per-slot connection statuses at `S` (see
/// [`StateSnapshot::bridge_statuses`]). The complete wire length, *including*
/// the bridge inputs and statuses, is validated against
/// `max_snapshot_wire_bytes` before allocating `state_bytes`.
///
/// Producer-side fail-closed validation:
/// - `bridge_inputs` must be non-empty and `bridge_statuses` must hold
///   exactly `num_players` entries (the serve-shape discriminator — the
///   joiner must never invent either field);
/// - every disconnected status must satisfy `last_frame <= frame`: a slot
///   frozen ABOVE the snapshot frame has real ring history in
///   `(frame, last_frame]` that the snapshot + one-frame bridge cannot carry,
///   so the joiner could never reproduce it (an N>=4 corner; refusing the
///   capture defers the serve into its Phase-4 abort, and the retry's later
///   `S` clears the condition — honest, never wrong).
#[cfg(feature = "hot-join")]
#[allow(dead_code)]
pub(crate) fn capture_npeer_snapshot_with_max_wire_bytes<T: Config>(
    sync_layer: &SyncLayer<T>,
    frame: Frame,
    num_players: usize,
    max_snapshot_wire_bytes: usize,
    bridge_inputs: Vec<u8>,
    bridge_statuses: Vec<ConnectionStatus>,
) -> Result<Option<StateSnapshot>, FortressError>
where
    // `capture_snapshot_state` clones the saved state out of its cell.
    T::State: Clone,
{
    capture_npeer_snapshot_with_exclusions(
        sync_layer,
        frame,
        num_players,
        max_snapshot_wire_bytes,
        bridge_inputs,
        bridge_statuses,
        &[],
        ChecksumBasis::none(),
    )
}

/// Captures an N-peer snapshot with the certified-dropped membership
/// exclusions that a fresh joiner must import.
#[cfg(feature = "hot-join")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn capture_npeer_snapshot_with_exclusions<T: Config>(
    sync_layer: &SyncLayer<T>,
    frame: Frame,
    num_players: usize,
    max_snapshot_wire_bytes: usize,
    bridge_inputs: Vec<u8>,
    bridge_statuses: Vec<ConnectionStatus>,
    certified_dropped: &[u16],
    checksum_basis: ChecksumBasis,
) -> Result<Option<StateSnapshot>, FortressError>
where
    // `capture_snapshot_state` clones the saved state out of its cell.
    T::State: Clone,
{
    if bridge_inputs.is_empty() {
        // Fail closed at the producer: an N-peer snapshot without bridge
        // inputs would be indistinguishable from the 2-peer serve shape and
        // the joiner must never invent them. (A zero-width `Config::Input`
        // cannot reach this arm dishonestly: network sessions reject it at
        // endpoint construction — `SerializationErrorKind::InputSerializedSizeZero`
        // via `validate_default_input_wire_size` — so a non-zero player count
        // always encodes to a non-empty blob.)
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::InternalError,
            "N-peer hot-join snapshot at frame {} captured with empty bridge inputs",
            frame
        );
        return Err(hot_join_serialization_error(
            "hot-join N-peer snapshot requires bridge inputs",
        ));
    }
    if bridge_statuses.len() != num_players {
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::InternalError,
            "N-peer hot-join snapshot at frame {} captured with {} per-slot statuses for {} players",
            frame,
            bridge_statuses.len(),
            num_players
        );
        return Err(hot_join_serialization_error(
            "hot-join N-peer snapshot requires one connection status per slot",
        ));
    }
    if bridge_statuses
        .iter()
        .any(|status| status.disconnected && status.last_frame > frame)
    {
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::NetworkProtocol,
            "Deferring the N-peer hot-join capture at frame {}: a slot is frozen above the snapshot frame ({:?}); the joiner cannot reproduce its post-snapshot ring history (the serve aborts/retries at a later S)",
            frame,
            bridge_statuses
        );
        return Err(hot_join_serialization_error(
            "hot-join N-peer snapshot cannot carry a slot frozen above the snapshot frame",
        ));
    }
    let Some((state, checksum)) = sync_layer.capture_snapshot_state(frame) else {
        return Ok(None);
    };
    let state_len = serialized_state_len::<T>(&state)?;
    validate_snapshot_wire_size(
        frame,
        num_players,
        checksum,
        state_len,
        bridge_inputs.len(),
        &bridge_statuses,
        certified_dropped,
        &checksum_basis,
        max_snapshot_wire_bytes,
    )?;
    let state_bytes = serialize_state::<T>(&state)?;
    Ok(Some(StateSnapshot {
        frame,
        num_players,
        state_bytes,
        bridge_inputs,
        bridge_statuses,
        // alloc-bound: at most the session's validated num_players handles.
        certified_dropped: certified_dropped.to_vec(),
        checksum,
        checksum_basis,
    }))
}

/// Applies a received `StateSnapshot` to a fresh joiner [`SyncLayer`] and
/// returns the [`FortressRequest::LoadGameState`] the joiner must emit.
///
/// Steps, in order:
/// 1. Validate `snapshot.num_players == expected_num_players` (the wire input
///    width is fixed by the reserved-slot model, so a count mismatch means the
///    snapshot is for a different session shape and must be rejected).
/// 2. Validate `snapshot.frame` is non-negative.
/// 3. Deserialize the state (bounded; see `deserialize_state`).
/// 4. `SyncLayer::seek_to_frame` — resets every input queue and the frame
///    counters to the activation frame.
/// 5. `SyncLayer::inject_snapshot_state` — writes the saved-states cell at the
///    frame and sets `last_saved_frame`.
///
/// **Order matters:** seek THEN inject. `seek_to_frame` is restricted to fresh
/// layers and repositions the queues plus frame counters while deliberately
/// leaving `last_saved_frame == Frame::NULL`. `inject_snapshot_state` then
/// requires `frame == current_frame`, writes the cell, and sets
/// `last_saved_frame` to the activation frame. Reversing the order is rejected
/// because it would otherwise advance the saved-frame watermark before the layer
/// is positioned at that frame.
///
/// # Errors
///
/// - [`FortressError::InvalidRequestStructured`] with
///   [`InvalidRequestKind::PlayerCountMismatch`] if the player counts differ (in
///   either direction).
/// - [`FortressError::InvalidFrameStructured`] with
///   [`InvalidFrameReason::MustBeNonNegative`] if `snapshot.frame` is negative or
///   [`Frame::NULL`].
/// - [`FortressError::SerializationErrorStructured`] if the state fails to
///   deserialize (see `deserialize_state`).
/// - Any error `SyncLayer::seek_to_frame` can return.
/// - [`FortressError::InvalidFrameStructured`] with
///   [`InvalidFrameReason::Custom`] if the joiner's `last_saved_frame` is
///   already later than `snapshot.frame` (the helper is for fresh joiner layers;
///   applying an older snapshot to a running layer would violate sync-layer
///   frame ordering).
/// - [`FortressError::InvalidRequestStructured`] with
///   [`InvalidRequestKind::Custom`](crate::InvalidRequestKind::Custom) if the
///   joiner layer is otherwise non-fresh.
/// - Any error `SyncLayer::inject_snapshot_state` can return.
// dead_code: consumed by chunk 5's joiner snapshot orchestration.
#[cfg(feature = "hot-join")]
#[allow(dead_code)]
pub(crate) fn apply_snapshot<T: Config>(
    sync_layer: &mut SyncLayer<T>,
    snapshot: &StateSnapshot,
    expected_num_players: usize,
) -> Result<FortressRequest<T>, FortressError> {
    if snapshot.num_players != expected_num_players {
        return Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::PlayerCountMismatch {
                expected: expected_num_players,
                actual: snapshot.num_players,
            },
        });
    }

    if snapshot.frame.as_i32() < 0 {
        return Err(FortressError::InvalidFrameStructured {
            frame: snapshot.frame,
            reason: InvalidFrameReason::MustBeNonNegative,
        });
    }

    if !snapshot.checksum_basis.is_valid() {
        return Err(hot_join_serialization_error(
            "hot-join snapshot carries a non-canonical checksum basis",
        ));
    }
    if !snapshot
        .checksum_basis
        .slots_are_valid_for(expected_num_players)
    {
        return Err(hot_join_serialization_error(
            "hot-join snapshot checksum basis names a slot outside the player count",
        ));
    }

    // Deserialize BEFORE mutating the layer so a corrupt snapshot leaves the
    // joiner untouched (no partial seek/inject on a rejected snapshot).
    let state = deserialize_state::<T>(&snapshot.state_bytes)?;

    // Order: seek (resets queues + frame counters, leaves last_saved_frame NULL)
    // THEN inject (writes the cell + sets last_saved_frame).
    sync_layer.seek_to_frame(snapshot.frame)?;
    sync_layer.inject_snapshot_state(snapshot.frame, state, snapshot.checksum)
}

/// Encodes the N-peer bridge inputs — the confirmed inputs at the snapshot
/// frame `S` for all slots, in handle order — into the
/// [`StateSnapshot::bridge_inputs`] wire blob: each `Config::Input` is
/// `codec`-encoded (fixed width by the network-input-width rule) and the
/// encodings are concatenated with no per-element framing.
///
/// # Errors
///
/// Returns [`FortressError::SerializationErrorStructured`] if any input fails
/// to encode (indicates a bug in the user's `Config::Input` serialization).
#[cfg(feature = "hot-join")]
pub(crate) fn encode_bridge_inputs<T: Config>(
    inputs: &[PlayerInput<T::Input>],
) -> Result<Vec<u8>, FortressError> {
    // alloc-bound: grown by `encode_append`'s fallible writer to exactly
    // `inputs.len()` (== the session's validated num_players) × the fixed
    // `Config::Input` encoded width.
    let mut bytes = Vec::new();
    for player_input in inputs {
        codec::encode_append(&player_input.input, &mut bytes).map_err(|err| {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::InternalError,
                "Failed to serialize a hot-join bridge input: {}. This likely indicates a bug in your Config::Input serialization.",
                err
            );
            hot_join_serialization_error("hot-join bridge input serialization failed")
        })?;
    }
    Ok(bytes)
}

/// Decodes a received [`StateSnapshot::bridge_inputs`] blob into exactly
/// `num_players` inputs, in handle order, requiring the blob to be consumed
/// completely (no trailing bytes). An empty blob with `num_players > 0` is
/// rejected — the N-peer joiner must never invent bridge inputs.
///
/// # Errors
///
/// Returns [`FortressError::SerializationErrorStructured`] if the blob is
/// truncated, malformed, has trailing bytes, or any element fails the bounded
/// decode. `codec::decode_bounded_with_consumed` caps recursion, allocates
/// strings and byte buffers only for bytes present, and offers no size hint
/// for input-sized sequences and maps, so a hostile length prefix passed through the
/// deserializer yields `Err`; a hand-written
/// `Deserialize` implementation remains responsible for allocations it
/// performs directly.
#[cfg(feature = "hot-join")]
pub(crate) fn decode_bridge_inputs<T: Config>(
    bytes: &[u8],
    num_players: usize,
) -> Result<Vec<T::Input>, FortressError> {
    let mut inputs = Vec::new();
    // alloc-bound: `num_players` is the receiver's own session-validated
    // player count (the caller rejects a snapshot whose `num_players`
    // mismatches before decoding the blob), so this reserves at most
    // num_players entries of the fixed-width `Config::Input`.
    inputs.try_reserve_exact(num_players).map_err(|_err| {
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::InternalError,
            "Failed to reserve {} hot-join bridge inputs",
            num_players
        );
        hot_join_serialization_error("hot-join bridge input allocation failed")
    })?;
    let mut cursor = 0_usize;
    for _ in 0..num_players {
        let remaining = bytes
            .get(cursor..)
            .ok_or_else(|| hot_join_serialization_error("hot-join bridge inputs truncated"))?;
        let (input, consumed) = codec::decode_bounded_with_consumed::<T::Input>(remaining)
            .map_err(|err| {
                // Peer bytes are untrusted: a decode failure is an ordinary
                // rejected-input outcome, reported at Warning.
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Failed to deserialize a hot-join bridge input ({} byte(s) remaining): {}",
                    remaining.len(),
                    err
                );
                hot_join_serialization_error("hot-join bridge input deserialization failed")
            })?;
        cursor = cursor
            .checked_add(consumed)
            .ok_or_else(|| hot_join_serialization_error("hot-join bridge input cursor overflow"))?;
        inputs.push(input);
    }
    if cursor != bytes.len() {
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::NetworkProtocol,
            "Hot-join bridge inputs have {} trailing byte(s) after {} decoded input(s)",
            bytes.len().saturating_sub(cursor),
            num_players
        );
        return Err(hot_join_serialization_error(
            "hot-join bridge inputs have trailing bytes",
        ));
    }
    Ok(inputs)
}

/// Applies a received **N-peer** `StateSnapshot` (snapshot frame `S`, carried
/// bridge inputs and per-slot connection statuses for all slots at `S`) to a
/// fresh joiner [`SyncLayer`] and simulates the one bridge frame, returning
/// the two requests the joiner must emit **in order**: `LoadGameState(S)`
/// then `AdvanceFrame` with the carried inputs (deterministically reproducing
/// every peer's state at the activation frame `F = S + 1`).
///
/// Steps, in order:
/// 1. Validate `bridge_inputs.len() == expected_num_players`, and the same
///    for `snapshot.bridge_statuses` (fail-closed: a snapshot without exactly
///    one carried input + status per slot must never be bridged — the joiner
///    cannot invent the missing values), plus the per-status frozen bound
///    (`disconnected ⇒ last_frame <= S`; a slot frozen above `S` has ring
///    history the bridge cannot carry).
/// 2. Delegate to [`apply_snapshot`] for the validated seek + inject core
///    (num_players/frame validation, bounded deserialize **before** any
///    mutation, `seek_to_frame(S)`, `inject_snapshot_state`). The reuse
///    boundary is deliberate: the 2-peer apply positions the layer at the
///    load frame and stops (the joiner is real from `F == snapshot.frame`);
///    the N-peer path must continue below — the design's "the 2-peer apply
///    must not be reused verbatim" point.
/// 3. Per slot, replicate exactly what every survivor's layer holds at `S`
///    (S34 fix round 1 — CRITICAL-2 + MAJOR-1):
///    - a slot carried `{disconnected, last_frame < S}` was served through
///      `synchronized_inputs`' frozen branch on every peer: do NOT seed its
///      ring (no peer has a real frame-`S` entry); instead freeze the queue
///      at the carried value (the agreed frozen input) so frames `>= F`
///      serve `(carried value, Disconnected)` exactly like every survivor;
///    - a slot carried `{disconnected, last_frame == S}` froze exactly AT
///      `S`: its real frame-`S` input exists in every peer's ring, so seed
///      the ring at `S` **then** freeze at the carried value;
///    - a live slot (and the joining slot itself, which goes live at `F`)
///      is seeded at `S` (the seek positioned each queue to accept `S`
///      next, and the add also seeds `last_confirmed_input`), so its first
///      **real** input lands at exactly `F`.
/// 4. Advance the layer's frame counter to `F` and build the bridge
///    `AdvanceFrame`, deriving each slot's [`InputStatus`] from the SAME
///    predicate `synchronized_inputs` evaluates at `S` on every survivor:
///    `disconnected && last_frame < S` ⇒ [`InputStatus::Disconnected`], else
///    [`InputStatus::Confirmed`]. In particular the `f0 == S` boundary (the
///    idle-lobby drop) presents the slot's real frame-`S` input `Confirmed`
///    mesh-wide; hardcoding the joining slot `Disconnected` desyncs any game
///    whose state folds the disconnected bit.
/// 5. Arm the joiner's own [`SyncLayer::set_reactivation_floor`] when the
///    own slot was carried `{disconnected, f0 < S}` (S34 fix round 2), so a
///    later re-simulation of the bridge frame `S` — possible for a
///    `SaveMode::Sparse` joiner whose first rollback reloads
///    `last_saved = S` — presents the own slot exactly as the original
///    bridge did (`(carried value, Disconnected)`), even though the session
///    stamps the own slot `{connected, S}` at apply. The `f0 == S` boundary
///    arms nothing: its floor window `(f0, F)` is empty and the seeded ring
///    entry already replays `Confirmed`, matching the original bridge.
///
/// # Errors
///
/// Everything [`apply_snapshot`] can return, plus
/// [`InvalidRequestKind::PlayerCountMismatch`] when the carried input or
/// status count differs from `expected_num_players`, and
/// [`FortressError::SerializationErrorStructured`] when a carried status is
/// frozen above the snapshot frame. Validation precedes every mutation: on a
/// validation `Err` the joiner layer is untouched. After the layer is reset to
/// `S`, [`FortressError::InternalErrorStructured`] (`Custom`) is returned when
/// a seed input is not stored at exactly `S` (#935). That happens when a
/// queue is missing, or when the joiner's input delay is non-zero, so the
/// seed lands at `S + delay` (`set_input_delay` now rejects a non-zero delay
/// while `HotJoining`). The caller tears the joiner down (#953). (The
/// post-validation freeze loop's [`SyncLayer::refreeze_player_with_value`] is
/// infallible for the already-validated handles; its error arm is
/// defensively surfaced but unreachable in correct code — the same holds for
/// the post-bridge [`SyncLayer::set_reactivation_floor`] arm.)
#[cfg(feature = "hot-join")]
pub(crate) fn apply_npeer_snapshot<T: Config>(
    sync_layer: &mut SyncLayer<T>,
    snapshot: &StateSnapshot,
    bridge_inputs: &[T::Input],
    expected_num_players: usize,
    local_handle: PlayerHandle,
) -> Result<(FortressRequest<T>, FortressRequest<T>), FortressError> {
    if bridge_inputs.len() != expected_num_players {
        return Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::PlayerCountMismatch {
                expected: expected_num_players,
                actual: bridge_inputs.len(),
            },
        });
    }
    if snapshot.bridge_statuses.len() != expected_num_players {
        return Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::PlayerCountMismatch {
                expected: expected_num_players,
                actual: snapshot.bridge_statuses.len(),
            },
        });
    }
    if snapshot
        .bridge_statuses
        .iter()
        .any(|status| status.disconnected && status.last_frame > snapshot.frame)
    {
        return Err(hot_join_serialization_error(
            "hot-join N-peer snapshot carries a slot frozen above the snapshot frame",
        ));
    }

    let load = apply_snapshot(sync_layer, snapshot, expected_num_players)?;

    let mut inputs = InputVec::<T::Input>::new();
    for (idx, (input, status)) in bridge_inputs
        .iter()
        .zip(snapshot.bridge_statuses.iter())
        .enumerate()
    {
        let handle = PlayerHandle::new(idx);
        // The survivors' frame-S presentation predicate (see step 4 above).
        let disconnected_below_s = status.disconnected && status.last_frame < snapshot.frame;
        if handle == local_handle || !disconnected_below_s {
            // Seed the ring at S: a live slot (or one frozen exactly AT S)
            // has its real frame-S input in every peer's ring — and the
            // JOINING slot itself must always be seeded regardless of its
            // carried freeze frame, because it goes live at F and the seed is
            // what positions its queue (and `last_confirmed_input`) so the
            // joiner's first real local input lands at exactly F. A rejected
            // seed fails the apply (the caller fails closed) rather than going
            // live with an unpositioned queue that drops later inputs (#935).
            if !sync_layer.add_remote_input(handle, PlayerInput::new(snapshot.frame, *input)) {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InputQueue,
                    "hot-join N-peer snapshot seed for player handle {} was not stored at frame {}; \
                     failing the apply instead of leaving the queue unpositioned",
                    handle.as_usize(),
                    snapshot.frame
                );
                return Err(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::Custom(
                        "hot-join snapshot seed input not stored at the snapshot frame",
                    ),
                });
            }
        }
        if status.disconnected && handle != local_handle {
            // A (second) dead slot stays dead on the joiner: freeze its
            // queue at the carried value so frames >= F serve
            // (carried value, Disconnected) exactly like every survivor's
            // frozen branch. Infallible for the validated handle range; the
            // defensive arm surfaces (never silently swallows) the
            // impossible failure.
            sync_layer.refreeze_player_with_value(handle, Some(*input))?;
        }
        let input_status = if disconnected_below_s {
            InputStatus::Disconnected
        } else {
            InputStatus::Confirmed
        };
        inputs.push((*input, input_status));
    }
    sync_layer.advance_frame();

    // S34 fix round 2 (MAJOR-A): arm the joiner's own pre-activation serving
    // floor, making the joiner uniform with every survivor/coordinator reopen
    // site (which all call `SyncLayer::set_reactivation_floor`). The carried
    // statuses govern only the FIRST bridge presentation above; a later
    // re-simulation of the bridge frame `S` (e.g. a `SaveMode::Sparse`
    // rollback to `last_saved = S`) goes through `synchronized_inputs` with
    // the session-STAMPED table, where the own slot is `{connected, S}` —
    // without the floor the replay would present the own slot's carried
    // frozen input `Confirmed` where the original bridge (and every
    // survivor's history of `S`) presented it `Disconnected`. The floor
    // serves frames in `(f0, F)` as `(carried value, Disconnected)` — the
    // queue's `last_confirmed_input` is the just-seeded carried value — and
    // fails closed at `<= f0` exactly like the survivor sites. Armed only
    // for a carried `f0 < S`: at the `f0 == S` boundary the window
    // `(f0, F)` is empty and a replay of `S` must serve the seeded ring
    // entry `Confirmed`, which the ring itself does.
    if let Some(own) = snapshot.bridge_statuses.get(local_handle.as_usize()) {
        if own.disconnected && own.last_frame < snapshot.frame {
            // Infallible for the validated handle range (the carried status
            // exists at the handle's index, and the status count was
            // validated against `expected_num_players` above); the defensive
            // arm surfaces (never silently swallows) the impossible failure.
            let activation_frame = sync_layer.current_frame();
            sync_layer.set_reactivation_floor(local_handle, activation_frame, own.last_frame)?;
        }
    }

    Ok((load, FortressRequest::AdvanceFrame { inputs }))
}

#[cfg(all(test, feature = "hot-join"))]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;
