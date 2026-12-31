//! # Fortress Rollback
//!
//! <p align="center">
//!   <img src="https://raw.githubusercontent.com/wallstop/fortress-rollback/main/docs/assets/logo-banner.svg" alt="Fortress Rollback" width="400">
//! </p>
//!
//! Fortress Rollback is a correctness-first peer-to-peer rollback networking library for
//! deterministic multiplayer games, written in 100% safe Rust (`#![forbid(unsafe_code)]`) and
//! hardened with extensive testing and formal verification (TLA+, Kani, Z3). The callback-style
//! API common to rollback libraries is replaced with a simple request-driven control flow:
//! instead of registering callback functions, Fortress Rollback returns a list of requests for
//! the user to fulfill.
//!
//! It began as a fortified fork of the [`ggrs`](https://github.com/gschup/ggrs) crate (itself
//! inspired by the GGPO network SDK) and has since grown its own feature set.

#![forbid(unsafe_code)]
#![deny(warnings)] // Treat all warnings as errors (matches CI behavior)
#![deny(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]
#![deny(rustdoc::private_intra_doc_links)]
#![deny(rustdoc::invalid_codeblock_attributes)]
#![warn(rustdoc::invalid_html_tags)]
#![warn(rustdoc::bare_urls)]
// The zero-panic policy, checked by plain `cargo clippy` too and not only by the `No Panics Check`
// job of ci-safety.yml. Tests, loom models and Kani proofs are exempt. A deliberate exception needs
// a scoped `#[allow(...)]` with a reason.
#![cfg_attr(
    not(any(test, loom, kani)),
    deny(
        clippy::indexing_slicing,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable
    )
)]
use std::{fmt::Debug, hash::Hash};

#[cfg(feature = "json")]
mod json;

#[cfg(feature = "json")]
pub use json::JsonSerializationError;

pub use error::{
    FortressError, IndexOutOfBounds, InternalErrorKind, InvalidFrameReason, InvalidRequestKind,
    RleDecodeReason, SerializationErrorKind, SocketErrorKind,
};

/// `Result` with [`FortressError`] as the default error type.
///
/// It is not named `Result`, so that a glob import of this crate or its prelude does not shadow the
/// standard one.
///
/// # Examples
///
/// Using the default error type:
///
/// ```
/// use fortress_rollback::{FortressResult, FortressError};
///
/// fn process_frame() -> FortressResult<()> {
///     // Returns Result<(), FortressError>
///     Ok(())
/// }
/// ```
///
/// Overriding the error type:
///
/// ```
/// use fortress_rollback::FortressResult;
///
/// fn custom_operation() -> FortressResult<String, std::io::Error> {
///     // Returns Result<String, std::io::Error>
///     Ok("success".to_string())
/// }
/// ```
///
/// You can also alias it locally if you prefer a shorter name:
///
/// ```
/// use fortress_rollback::FortressResult as Result;
///
/// fn my_function() -> Result<()> {
///     Ok(())
/// }
/// ```
pub type FortressResult<T, E = FortressError> = std::result::Result<T, E>;

#[cfg(feature = "hot-join")]
pub use metrics::HotJoinMetrics;
pub use metrics::{
    EventKind, EventKindCounts, MessageKind, MessageKindCounts, PeerMetrics,
    RollbackDepthHistogram, SessionMetrics, SocketMetrics,
};
pub use network::chaos_socket::{ChaosConfig, ChaosConfigBuilder, ChaosSocket, ChaosStats};
pub use network::codec;
pub use network::messages::Message;
pub use network::network_stats::NetworkStats;
pub use network::udp_socket::UdpNonBlockingSocket;
pub use replay::{Replay, ReplayDecodeConfig, ReplayMetadata, MAX_ZERO_SIZED_INPUTS};
use serde::{de::DeserializeOwned, Serialize};
pub use sessions::builder::SessionBuilder;
pub use sessions::config::{
    ClockFn, DisconnectBehavior, InputQueueConfig, ProtocolConfig, SaveMode, SpectatorConfig,
    SyncConfig,
};
pub use sessions::event_drain::EventDrain;
pub use sessions::p2p_session::P2PSession;
pub use sessions::p2p_spectator_session::SpectatorSession;
pub use sessions::replay_session::ReplaySession;
pub use sessions::session_trait::Session;
pub use sessions::sync_health::SyncHealth;
pub use sessions::sync_test_session::SyncTestSession;
// Re-export smallvec for users who need to work with SmallVec-backed types directly
pub use smallvec::SmallVec;
pub use sync_layer::{GameStateAccessor, GameStateCell};
pub use time_sync::TimeSyncConfig;

// Re-export prediction strategies
pub use crate::input_queue::{BlankPrediction, PredictionStrategy, RepeatLastConfirmed};

// Re-export checksum utilities for easy access
pub use checksum::{compute_checksum, compute_checksum_fletcher16, fletcher16, hash_bytes_fnv1a};

/// Tokio async runtime integration for Fortress Rollback.
///
/// [`TokioUdpSocket`] wraps a Tokio UDP socket and implements [`NonBlockingSocket`].
///
/// # Feature Flag
///
/// This module requires the `tokio` feature flag:
///
/// ```toml
/// [dependencies]
/// fortress-rollback = { version = "0.17", features = ["tokio"] }
/// ```
///
/// # Example
///
/// ```ignore
/// use fortress_rollback::tokio_socket::TokioUdpSocket;
/// use fortress_rollback::{SessionBuilder, PlayerType, PlayerHandle};
///
/// #[tokio::main]
/// async fn main() -> Result<(), Box<dyn std::error::Error>> {
///     // Create and bind a Tokio UDP socket adapter
///     let socket = TokioUdpSocket::bind_to_port(7000).await?;
///
///     // Use with SessionBuilder
///     let session = SessionBuilder::<MyConfig>::new()
///         .with_num_players(2)?
///         .add_player(PlayerType::Local, PlayerHandle::new(0))?
///         .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))?
///         .start_p2p_session(socket)?;
///
///     // Game loop...
///     Ok(())
/// }
/// ```
///
/// [`TokioUdpSocket`]: crate::tokio_socket::TokioUdpSocket
/// [`NonBlockingSocket`]: crate::NonBlockingSocket
#[cfg(all(feature = "tokio", not(target_family = "wasm")))]
pub mod tokio_socket {
    pub use crate::network::tokio_socket::TokioUdpSocket;
}

/// Deterministic checksums of game states, to detect desyncs between peers.
///
/// # Quick Start
///
/// ```
/// use fortress_rollback::checksum::{compute_checksum, ChecksumError};
/// use serde::Serialize;
///
/// #[derive(Serialize)]
/// struct GameState { frame: u32, x: f32, y: f32 }
///
/// let state = GameState { frame: 100, x: 1.0, y: 2.0 };
/// let checksum = compute_checksum(&state)?;
/// # Ok::<(), ChecksumError>(())
/// ```
pub mod checksum;

/// The most used items, for `use fortress_rollback::prelude::*;`.
pub mod prelude;

// Internal modules. Their public items are re-exported at the crate root or in `__internal`.
/// One protocol-clock reading per session call (#1036).
pub(crate) mod clock_lease;
pub(crate) mod error;
pub(crate) mod frame_info;
pub mod hash;
pub(crate) mod input_queue;
/// Always-on, pull-based session metrics ([`SessionMetrics`]).
pub(crate) mod metrics;
/// A `Vec` that Kani builds replace with an inline buffer, to keep CBMC tractable.
pub(crate) mod proof_vec;
/// Replay recording and playback for deterministic match replays.
pub(crate) mod replay;
/// Run-length encoding for network compression.
pub mod rle;
/// A small PCG32 random number generator.
pub mod rng;
#[cfg(test)]
#[path = "serialization_golden_bincode_2_0_1.rs"]
mod serialization_golden_bincode_2_0_1;
#[doc(hidden)]
pub mod sync;
pub(crate) mod sync_layer;
pub mod telemetry;
/// Shared proptest settings, with fewer cases under Miri.
#[cfg(test)]
pub(crate) mod test_config;
pub(crate) mod time_sync;
pub(crate) mod sessions {
    pub mod builder;
    /// Converged checksum-basis token tracker (extracted for Kani).
    pub(crate) mod checksum_basis;
    /// Configuration types for session behavior.
    pub mod config;
    /// Coordinated-drop state model and pure transitions (extracted for Kani).
    pub(crate) mod coordinated_drop;
    /// Bounded runtime events for coordinated-drop trace validation.
    #[cfg(feature = "trace-validation")]
    #[doc(hidden)]
    pub mod coordinated_drop_trace;
    pub mod event_drain;
    /// Hot-join snapshot serialization and capture/apply helpers.
    #[cfg(feature = "hot-join")]
    pub mod hot_join;
    pub mod p2p_session;
    pub mod p2p_spectator_session;
    pub mod player_registry;
    /// Provisional and locked `Ready` transcripts for coordinated drops
    /// (extracted for Kani).
    pub(crate) mod ready_transcripts;
    /// Replay playback session for deterministic match replay.
    pub mod replay_session;
    pub mod session_trait;
    pub mod sync_health;
    pub mod sync_test_session;
    /// Authority-scoped terminal-attempt epoch table for coordinated drops
    /// (extracted for Kani).
    pub(crate) mod terminal_epoch;
    pub(crate) mod window;
}
pub(crate) mod network {
    pub(crate) const MAX_RECEIVE_MESSAGES_PER_POLL: usize = 256;
    pub(crate) const WIRE_SENTINEL: [u8; 2] = [0xF5, 0x52];

    pub(crate) const fn is_valid_conn_id(conn_id: u32) -> bool {
        conn_id != 0 && conn_id & 0xFFFF != 0
    }

    #[cfg(feature = "hot-join")]
    pub(crate) const fn next_conn_id(conn_id: u32) -> u32 {
        let candidate = conn_id.wrapping_add(1);
        if candidate.trailing_zeros() >= 16 {
            candidate.wrapping_add(1)
        } else {
            candidate
        }
    }

    /// Shared fail-closed allocation for socket receive/send buffers.
    mod buffer;
    pub mod chaos_socket;
    pub mod codec;
    /// Depth-limited serde wrapper for decoding peer-controlled state and input, including what a
    /// custom input deserializer decodes and discards.
    mod codec_depth;
    pub mod compression;
    mod input_fingerprint;
    pub mod messages;
    pub mod network_stats;
    pub mod protocol;
    pub mod removal_lies;
    mod socket_receive;
    #[cfg(all(feature = "tokio", not(target_family = "wasm")))]
    pub mod tokio_socket;
    pub mod udp_socket;
}

/// Internals for fuzzing, property tests, formal verification and this workspace's integration
/// tests.
///
/// # ⚠️ No stability guarantees
///
/// **This is not part of the public API.** Anything here can change or disappear in any release. Do
/// not use it in an application.
#[doc(hidden)]
pub mod __internal {

    // Core types
    pub use crate::frame_info::{GameState, PlayerInput};
    pub use crate::input_queue::{InputQueue, INPUT_QUEUE_LENGTH, MAX_FRAME_DELAY};
    pub use crate::sync_layer::{GameStateCell, SavedStates, SyncLayer};
    pub use crate::time_sync::TimeSync;

    // Network internals
    pub use crate::network::compression::{
        decode, decode_with_max_len, delta_decode, delta_encode, encode, try_delta_encode,
        try_encode, CompressionError, MAX_DELTA_DECODED_FRAMES,
    };
    pub use crate::network::messages::ConnectionStatus;
    pub use crate::network::protocol::{
        fuzz_protocol_input_packet, Event, ProtocolState, UdpProtocol,
    };
    #[cfg(feature = "trace-validation")]
    pub use crate::network::protocol::{
        HandshakeReplyDisposition, HandshakeRequestDisposition, HandshakeRequestIdDisposition,
        HandshakeTraceAction, HandshakeTraceConfig, HandshakeTraceEvent, HandshakeTraceOverflow,
    };
    pub use crate::network::removal_lies::{
        forge_vote, is_about_a_removal, removal_lie_names, removal_lies, with_more_inputs, TwoCuts,
        TwoHistories,
    };
    #[cfg(feature = "trace-validation")]
    pub use crate::sessions::coordinated_drop_trace::{
        CoordinatedDropTraceAction, CoordinatedDropTraceEvent, CoordinatedDropTraceOperation,
        CoordinatedDropTraceOverflow, CoordinatedDropTracePhase, CoordinatedDropTraceState,
        MAX_COORDINATED_DROP_TRACE_EVENTS,
    };

    // Session internals
    pub use crate::sessions::p2p_session::HostileGossipDiagnostic;

    /// Decodes `bytes` exactly as a hot-join joiner decodes a peer's
    /// [`Config::State`](crate::Config::State) snapshot, with bounded allocation and depth. For
    /// tests of hostile snapshots.
    ///
    /// # Errors
    ///
    /// Returns the [`CodecError`](crate::codec::CodecError) that a joiner gets for malformed bytes.
    #[cfg(feature = "hot-join")]
    #[doc(hidden)]
    pub fn decode_bounded_state<T: serde::de::DeserializeOwned>(
        bytes: &[u8],
    ) -> crate::network::codec::CodecResult<T> {
        crate::network::codec::decode_bounded(bytes)
    }

    /// Returns the exact encoded length and the kind of one protocol message, for test networks.
    #[must_use]
    pub fn message_metadata(message: &crate::Message) -> (usize, crate::MessageKind) {
        (message.encoded_len(), message.kind())
    }

    /// Adds `delta` to `Input.peer_connect_status[target].last_frame`, clamped to non-negative
    /// frames. For tests of hostile messages.
    ///
    /// Returns `(before, after)`, or `None` if the message is not an `Input`, the target is absent,
    /// its frame is negative, or nothing changes.
    #[doc(hidden)]
    pub fn mutate_input_gossip_frame(
        message: &mut crate::Message,
        target: usize,
        delta: i32,
    ) -> Option<(crate::Frame, crate::Frame)> {
        let crate::network::messages::MessageBody::Input(input) = &mut message.body else {
            return None;
        };
        let status = input.peer_connect_status.get_mut(target)?;
        if !status.last_frame.is_valid() {
            return None;
        }
        let before = status.last_frame;
        let after = crate::Frame::new(before.as_i32().saturating_add(delta).max(0));
        if before == after {
            return None;
        }
        status.last_frame = after;
        Some((before, after))
    }

    /// Changes the first input byte of `frame` by `mask` in an `Input`, as a player does who sends
    /// another version of one input to one recipient. That recipient must get every packet through
    /// this function. For tests of hostile messages.
    ///
    /// Returns whether the message now decodes to another input for `frame`.
    #[doc(hidden)]
    pub fn mutate_input_frame(
        message: &mut crate::Message,
        input_len: usize,
        frame: crate::Frame,
        mask: u8,
    ) -> bool {
        let crate::network::messages::MessageBody::Input(input) = &mut message.body else {
            return false;
        };
        // Against a blank reference the decoder returns the deltas themselves.
        let mut blank = Vec::new();
        if blank.try_reserve_exact(input_len).is_err() {
            return false;
        }
        blank.resize(input_len, 0); // alloc-bound: the caller's own input size, in tests.
        let Ok(mut deltas) = decode(&blank, &input.bytes) else {
            return false;
        };
        let offset = frame.as_i32().checked_sub(input.start_frame.as_i32());
        let mut changed = false;
        for (index, delta) in deltas.iter_mut().enumerate() {
            // The recipient holds the changed input, which is the reference of the next batch.
            let from_changed = offset == Some(-1) && !input.blank_reference;
            let is_frame = offset.is_some_and(|it| usize::try_from(it) == Ok(index));
            if let Some(byte) = delta.first_mut().filter(|_| from_changed || is_frame) {
                *byte ^= mask;
            }
            changed |= is_frame;
        }
        let Ok(bytes) = try_encode(&blank, deltas.iter()) else {
            return false;
        };
        input.bytes = bytes;
        changed
    }

    /// Makes the fingerprint in an `Input` false, as a hostile peer does. For tests of hostile
    /// messages. Returns whether the message has one.
    #[doc(hidden)]
    pub fn mutate_input_fingerprint(message: &mut crate::Message) -> bool {
        let crate::network::messages::MessageBody::Input(input) = &mut message.body else {
            return false;
        };
        if let Some(fingerprint) = &mut input.fingerprint {
            fingerprint.sum = fingerprint.sum.wrapping_mul(3).wrapping_add(1);
        }
        input.fingerprint.is_some()
    }

    /// Adds `delta` to `FloorReply.floors[target]`, clamped to non-negative frames. For tests of
    /// hostile messages.
    ///
    /// Returns `(before, after, round_seq)`, or `None` if the message is not a `FloorReply`, the
    /// target is absent, its floor is negative, or nothing changes.
    #[doc(hidden)]
    pub fn mutate_floor_reply_frame(
        message: &mut crate::Message,
        target: usize,
        delta: i32,
    ) -> Option<(crate::Frame, crate::Frame, u32)> {
        let crate::network::messages::MessageBody::FloorReply(reply) = &mut message.body else {
            return None;
        };
        let floor = reply.floors.get_mut(target)?;
        if !floor.is_valid() {
            return None;
        }
        let before = *floor;
        let after = crate::Frame::new(before.as_i32().saturating_add(delta).max(0));
        if before == after {
            return None;
        }
        *floor = after;
        Some((before, after, reply.round_seq))
    }

    /// Returns `(event_queue_len, event_queue_limit, local_checksum_history_len)`, for long-running
    /// tests of the allocation bounds.
    #[must_use]
    pub fn p2p_container_lengths<T: crate::Config>(
        session: &crate::P2PSession<T>,
    ) -> (usize, usize, usize) {
        session.container_lengths_for_tests()
    }
}

/// The exact network protocol version that this crate sends and accepts.
///
/// Any change to the bytes that a message can produce or accept needs a version bump. A new tail
/// variant may reuse a version only if it is optional for correctness and is sent only when an
/// explicitly negotiated feature allows it.
///
/// Protocol v7 lets the reports of a removal show all inputs that they stand for (#1317). It is the
/// only unreleased protocol version. Peers with an older one cannot decode it and fail closed at the
/// header check.
/// `docs/migration.md` describes the versions.
pub const PROTOCOL_VERSION: u8 = 7;

/// The number of [`Frame::NULL`], which means "no frame".
///
/// `docs/specs/formal-spec.md` uses the same value. The TLA+ models use 999, because their frames
/// are natural numbers.
pub const NULL_FRAME: i32 = -1;

/// One step of the game simulation. Frames count up from 0. The special value [`NULL_FRAME`] (-1)
/// means "no frame".
///
/// The `+`, `-`, `+=` and `-=` operators saturate at the `i32` bounds. Remainder returns `0` where
/// the primitive operation is undefined (a zero divisor or `i32::MIN % -1`). Use the `checked_*` or
/// `try_*` methods to detect overflow or an invalid operand.
///
/// # Examples
///
/// ```
/// use fortress_rollback::{Frame, NULL_FRAME};
///
/// // Creating frames
/// let frame = Frame::new(0);
/// let null_frame = Frame::NULL;
///
/// // Checking validity
/// assert!(frame.is_valid());
/// assert!(null_frame.is_null());
///
/// // Frame arithmetic
/// let next_frame = frame + 1;
/// assert_eq!(next_frame.as_i32(), 1);
///
/// // Comparison
/// assert!(next_frame > frame);
/// ```
#[derive(
    Debug,
    Copy,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Frame(i32);

impl Frame {
    /// The null frame, [`NULL_FRAME`] (-1).
    pub const NULL: Self = Self(NULL_FRAME);

    /// Creates a `Frame` from any `i32`. It does not reject negative numbers; see
    /// [`Frame::is_valid()`].
    #[inline]
    #[must_use]
    pub const fn new(frame: i32) -> Self {
        Self(frame)
    }

    /// Returns the underlying `i32` value.
    #[inline]
    #[must_use]
    pub const fn as_i32(self) -> i32 {
        self.0
    }

    /// Returns `true` if this frame is the null frame (equivalent to [`NULL_FRAME`]).
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// assert!(Frame::NULL.is_null());
    /// assert!(!Frame::new(0).is_null());
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_null(self) -> bool {
        self.0 == NULL_FRAME
    }

    /// Returns `true` if this frame is valid (non-negative).
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// assert!(Frame::new(0).is_valid());
    /// assert!(Frame::new(100).is_valid());
    /// assert!(!Frame::NULL.is_valid());
    /// assert!(!Frame::new(-5).is_valid());
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.0 >= 0
    }

    /// Returns `Some(self)` if the frame is valid, or `None` if it is negative.
    #[inline]
    #[must_use]
    pub const fn to_option(self) -> Option<Self> {
        if self.is_valid() {
            Some(self)
        } else {
            None
        }
    }

    /// Returns the frame, or [`Frame::NULL`] for `None`.
    #[inline]
    #[must_use]
    pub const fn from_option(opt: Option<Self>) -> Self {
        match opt {
            Some(f) => f,
            None => Self::NULL,
        }
    }

    // === Arithmetic ===
    //
    // Prefer these methods in library code. The operators saturate, which hides an overflow.

    /// Adds a value to this frame, returning `None` if overflow occurs.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// let frame = Frame::new(100);
    /// assert_eq!(frame.checked_add(50), Some(Frame::new(150)));
    /// assert_eq!(Frame::new(i32::MAX).checked_add(1), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn checked_add(self, rhs: i32) -> Option<Self> {
        match self.0.checked_add(rhs) {
            Some(result) => Some(Self(result)),
            None => None,
        }
    }

    /// Subtracts a value from this frame, returning `None` if overflow occurs.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// let frame = Frame::new(100);
    /// assert_eq!(frame.checked_sub(50), Some(Frame::new(50)));
    /// assert_eq!(Frame::new(i32::MIN).checked_sub(1), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn checked_sub(self, rhs: i32) -> Option<Self> {
        match self.0.checked_sub(rhs) {
            Some(result) => Some(Self(result)),
            None => None,
        }
    }

    /// Adds a value to this frame, saturating at the numeric bounds.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// let frame = Frame::new(100);
    /// assert_eq!(frame.saturating_add(50), Frame::new(150));
    /// assert_eq!(Frame::new(i32::MAX).saturating_add(1), Frame::new(i32::MAX));
    /// ```
    #[inline]
    #[must_use]
    pub const fn saturating_add(self, rhs: i32) -> Self {
        Self(self.0.saturating_add(rhs))
    }

    /// Subtracts a value from this frame, saturating at the numeric bounds.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// let frame = Frame::new(100);
    /// assert_eq!(frame.saturating_sub(50), Frame::new(50));
    /// assert_eq!(Frame::new(i32::MIN).saturating_sub(1), Frame::new(i32::MIN));
    /// ```
    #[inline]
    #[must_use]
    pub const fn saturating_sub(self, rhs: i32) -> Self {
        Self(self.0.saturating_sub(rhs))
    }

    /// Returns the absolute difference between two frames, in either order.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// let a = Frame::new(100);
    /// let b = Frame::new(150);
    /// assert_eq!(a.abs_diff(b), 50);
    /// assert_eq!(b.abs_diff(a), 50);
    /// ```
    #[inline]
    #[must_use]
    pub const fn abs_diff(self, other: Self) -> u32 {
        self.0.abs_diff(other.0)
    }

    // === Ergonomic Conversion Methods ===

    /// Returns the frame as a `usize`, or `None` if the frame is negative.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// assert_eq!(Frame::new(42).as_usize(), Some(42));
    /// assert_eq!(Frame::new(0).as_usize(), Some(0));
    /// assert_eq!(Frame::NULL.as_usize(), None);
    /// assert_eq!(Frame::new(-5).as_usize(), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn as_usize(self) -> Option<usize> {
        if self.0 >= 0 {
            Some(self.0 as usize)
        } else {
            None
        }
    }

    /// Returns the frame as a `usize`, or an error if it is negative.
    ///
    /// # Errors
    ///
    /// Returns [`FortressError::InvalidFrameStructured`] with reason
    /// [`InvalidFrameReason::MustBeNonNegative`] if the frame is negative.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::{Frame, FortressError, InvalidFrameReason};
    ///
    /// // Successful conversion
    /// let value = Frame::new(42).try_as_usize()?;
    /// assert_eq!(value, 42);
    ///
    /// // Error case - negative frame
    /// let result = Frame::NULL.try_as_usize();
    /// assert!(matches!(
    ///     result,
    ///     Err(FortressError::InvalidFrameStructured {
    ///         frame,
    ///         reason: InvalidFrameReason::MustBeNonNegative,
    ///     }) if frame == Frame::NULL
    /// ));
    /// # Ok::<(), FortressError>(())
    /// ```
    ///
    /// [`InvalidFrameReason::MustBeNonNegative`]: crate::InvalidFrameReason::MustBeNonNegative
    #[inline]
    #[track_caller]
    pub fn try_as_usize(self) -> Result<usize, FortressError> {
        if self.0 >= 0 {
            Ok(self.0 as usize)
        } else {
            Err(FortressError::InvalidFrameStructured {
                frame: self,
                reason: InvalidFrameReason::MustBeNonNegative,
            })
        }
    }

    /// Returns the ring-buffer slot of this frame, `self % buffer_size`, or `None` if the frame is
    /// negative or `buffer_size` is zero.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// // Frame 7 in a buffer of size 4 -> index 3
    /// assert_eq!(Frame::new(7).buffer_index(4), Some(3));
    ///
    /// // Frame 0 in a buffer of size 4 -> index 0
    /// assert_eq!(Frame::new(0).buffer_index(4), Some(0));
    ///
    /// // Negative frame returns None
    /// assert_eq!(Frame::NULL.buffer_index(4), None);
    ///
    /// // Zero buffer size returns None
    /// assert_eq!(Frame::new(5).buffer_index(0), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn buffer_index(self, buffer_size: usize) -> Option<usize> {
        if self.0 >= 0 && buffer_size > 0 {
            Some(self.0 as usize % buffer_size)
        } else {
            None
        }
    }

    /// [`buffer_index()`][Self::buffer_index] with an error instead of `None`.
    ///
    /// # Errors
    ///
    /// Returns [`FortressError::InvalidFrameStructured`] if the frame is negative.
    /// Returns [`FortressError::InvalidRequestStructured`] with [`InvalidRequestKind::ZeroBufferSize`]
    /// if `buffer_size` is zero.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::{Frame, FortressError, InvalidRequestKind};
    ///
    /// // Valid frame and buffer size
    /// let index = Frame::new(7).try_buffer_index(4)?;
    /// assert_eq!(index, 3);
    ///
    /// // Negative frame returns error
    /// assert!(Frame::NULL.try_buffer_index(4).is_err());
    ///
    /// // Zero buffer size returns error
    /// let result = Frame::new(5).try_buffer_index(0);
    /// assert!(matches!(
    ///     result,
    ///     Err(FortressError::InvalidRequestStructured {
    ///         kind: InvalidRequestKind::ZeroBufferSize
    ///     })
    /// ));
    /// # Ok::<(), FortressError>(())
    /// ```
    ///
    /// [`InvalidRequestKind::ZeroBufferSize`]: crate::InvalidRequestKind::ZeroBufferSize
    #[inline]
    #[track_caller]
    pub fn try_buffer_index(self, buffer_size: usize) -> Result<usize, FortressError> {
        if buffer_size == 0 {
            return Err(FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::ZeroBufferSize,
            });
        }
        self.try_as_usize().map(|u| u % buffer_size)
    }

    // === Result-Returning Arithmetic ===

    /// [`checked_add`](Self::checked_add) with an error instead of `None`.
    ///
    /// # Errors
    ///
    /// Returns [`FortressError::FrameArithmeticOverflow`] if the addition would overflow.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::{Frame, FortressError};
    ///
    /// let frame = Frame::new(100);
    /// let result = frame.try_add(50)?;
    /// assert_eq!(result, Frame::new(150));
    ///
    /// // Overflow returns error
    /// let overflow_result = Frame::new(i32::MAX).try_add(1);
    /// assert!(matches!(overflow_result, Err(FortressError::FrameArithmeticOverflow { .. })));
    /// # Ok::<(), FortressError>(())
    /// ```
    #[inline]
    #[track_caller]
    pub fn try_add(self, rhs: i32) -> Result<Self, FortressError> {
        self.checked_add(rhs)
            .ok_or(FortressError::FrameArithmeticOverflow {
                frame: self,
                operand: rhs,
                operation: "add",
            })
    }

    /// [`checked_sub`](Self::checked_sub) with an error instead of `None`.
    ///
    /// # Errors
    ///
    /// Returns [`FortressError::FrameArithmeticOverflow`] if the subtraction would overflow.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::{Frame, FortressError};
    ///
    /// let frame = Frame::new(100);
    /// let result = frame.try_sub(50)?;
    /// assert_eq!(result, Frame::new(50));
    ///
    /// // Overflow returns error
    /// let overflow_result = Frame::new(i32::MIN).try_sub(1);
    /// assert!(matches!(overflow_result, Err(FortressError::FrameArithmeticOverflow { .. })));
    /// # Ok::<(), FortressError>(())
    /// ```
    #[inline]
    #[track_caller]
    pub fn try_sub(self, rhs: i32) -> Result<Self, FortressError> {
        self.checked_sub(rhs)
            .ok_or(FortressError::FrameArithmeticOverflow {
                frame: self,
                operand: rhs,
                operation: "sub",
            })
    }

    // === Convenience Increment/Decrement Methods ===

    /// Returns the next frame, or an error on overflow.
    ///
    /// # Errors
    ///
    /// Returns [`FortressError::FrameArithmeticOverflow`] if the frame is `i32::MAX`.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::{Frame, FortressError};
    ///
    /// let next_frame = Frame::new(5).next()?;
    /// assert_eq!(next_frame, Frame::new(6));
    ///
    /// // MAX returns error
    /// assert!(Frame::new(i32::MAX).next().is_err());
    /// # Ok::<(), FortressError>(())
    /// ```
    #[inline]
    #[track_caller]
    pub fn next(self) -> Result<Self, FortressError> {
        self.try_add(1)
    }

    /// Returns the previous frame, or an error on overflow.
    ///
    /// # Errors
    ///
    /// Returns [`FortressError::FrameArithmeticOverflow`] if the frame is `i32::MIN`.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::{Frame, FortressError};
    ///
    /// let prev_frame = Frame::new(5).prev()?;
    /// assert_eq!(prev_frame, Frame::new(4));
    ///
    /// // MIN returns error
    /// assert!(Frame::new(i32::MIN).prev().is_err());
    /// # Ok::<(), FortressError>(())
    /// ```
    #[inline]
    #[track_caller]
    pub fn prev(self) -> Result<Self, FortressError> {
        self.try_sub(1)
    }

    /// Returns the next frame, saturating at `i32::MAX`.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// assert_eq!(Frame::new(5).saturating_next(), Frame::new(6));
    /// assert_eq!(Frame::new(i32::MAX).saturating_next(), Frame::new(i32::MAX));
    /// ```
    #[inline]
    #[must_use]
    pub const fn saturating_next(self) -> Self {
        self.saturating_add(1)
    }

    /// Returns the previous frame, saturating at `i32::MIN`.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// assert_eq!(Frame::new(5).saturating_prev(), Frame::new(4));
    /// assert_eq!(Frame::new(i32::MIN).saturating_prev(), Frame::new(i32::MIN));
    /// ```
    #[inline]
    #[must_use]
    pub const fn saturating_prev(self) -> Self {
        self.saturating_sub(1)
    }

    // === Safe usize Construction ===

    /// Creates a `Frame` from a `usize`, returning `None` if it exceeds `i32::MAX`.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// assert_eq!(Frame::from_usize(42), Some(Frame::new(42)));
    /// assert_eq!(Frame::from_usize(0), Some(Frame::new(0)));
    ///
    /// // Values exceeding i32::MAX return None
    /// let too_large = (i32::MAX as usize) + 1;
    /// assert_eq!(Frame::from_usize(too_large), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_usize(value: usize) -> Option<Self> {
        if value <= i32::MAX as usize {
            Some(Self(value as i32))
        } else {
            None
        }
    }

    /// [`from_usize`](Self::from_usize) with an error instead of `None`.
    ///
    /// # Errors
    ///
    /// Returns [`FortressError::FrameValueTooLarge`] if the value exceeds `i32::MAX`.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::{Frame, FortressError};
    ///
    /// let frame = Frame::try_from_usize(42)?;
    /// assert_eq!(frame, Frame::new(42));
    ///
    /// // Values exceeding i32::MAX return error
    /// let too_large = (i32::MAX as usize) + 1;
    /// let result = Frame::try_from_usize(too_large);
    /// assert!(matches!(result, Err(FortressError::FrameValueTooLarge { .. })));
    /// # Ok::<(), FortressError>(())
    /// ```
    #[inline]
    #[track_caller]
    pub fn try_from_usize(value: usize) -> Result<Self, FortressError> {
        Self::from_usize(value).ok_or(FortressError::FrameValueTooLarge { value })
    }

    // === Distance and Range Methods ===

    /// Returns the signed distance from `self` to `other` (`other - self`).
    ///
    /// Returns `None` if the subtraction would overflow.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// let a = Frame::new(100);
    /// let b = Frame::new(150);
    ///
    /// assert_eq!(a.distance_to(b), Some(50));
    /// assert_eq!(b.distance_to(a), Some(-50));
    /// assert_eq!(a.distance_to(a), Some(0));
    ///
    /// // Overflow returns None
    /// assert_eq!(Frame::new(i32::MIN).distance_to(Frame::new(i32::MAX)), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn distance_to(self, other: Self) -> Option<i32> {
        other.0.checked_sub(self.0)
    }

    /// Returns `true` if `self` and `reference` are at most `window` frames apart.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::Frame;
    ///
    /// let reference = Frame::new(100);
    ///
    /// // Within window
    /// assert!(Frame::new(98).is_within(5, reference));  // diff = 2
    /// assert!(Frame::new(105).is_within(5, reference)); // diff = 5
    ///
    /// // At boundary
    /// assert!(Frame::new(95).is_within(5, reference));  // diff = 5 (exact)
    ///
    /// // Outside window
    /// assert!(!Frame::new(94).is_within(5, reference)); // diff = 6
    /// assert!(!Frame::new(106).is_within(5, reference)); // diff = 6
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_within(self, window: u32, reference: Self) -> bool {
        self.abs_diff(reference) <= window
    }
}

impl std::fmt::Display for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_null() {
            write!(f, "NULL_FRAME")
        } else {
            write!(f, "{}", self.0)
        }
    }
}

// These operators saturate. Use `try_*` or `checked_*` to detect overflow.

impl std::ops::Add<i32> for Frame {
    type Output = Self;

    #[inline]
    fn add(self, rhs: i32) -> Self::Output {
        self.saturating_add(rhs)
    }
}

impl std::ops::Add<Self> for Frame {
    type Output = Self;

    #[inline]
    fn add(self, rhs: Self) -> Self::Output {
        self.saturating_add(rhs.0)
    }
}

impl std::ops::AddAssign<i32> for Frame {
    #[inline]
    fn add_assign(&mut self, rhs: i32) {
        *self = self.saturating_add(rhs);
    }
}

impl std::ops::Sub<i32> for Frame {
    type Output = Self;

    #[inline]
    fn sub(self, rhs: i32) -> Self::Output {
        self.saturating_sub(rhs)
    }
}

impl std::ops::Sub<Self> for Frame {
    type Output = i32;

    #[inline]
    fn sub(self, rhs: Self) -> Self::Output {
        self.0.saturating_sub(rhs.0)
    }
}

impl std::ops::SubAssign<i32> for Frame {
    #[inline]
    fn sub_assign(&mut self, rhs: i32) {
        *self = self.saturating_sub(rhs);
    }
}

impl std::ops::Rem<i32> for Frame {
    type Output = i32;

    #[inline]
    fn rem(self, rhs: i32) -> Self::Output {
        // `checked_rem` rejects zero and `i32::MIN % -1`. The operator cannot return an error.
        self.0.checked_rem(rhs).unwrap_or(0)
    }
}

impl From<i32> for Frame {
    #[inline]
    fn from(value: i32) -> Self {
        Self(value)
    }
}

impl From<Frame> for i32 {
    #[inline]
    fn from(frame: Frame) -> Self {
        frame.0
    }
}

/// Converts a `usize`, saturating at `i32::MAX`. Prefer [`Frame::from_usize()`] or
/// [`Frame::try_from_usize()`], which detect a value that is too large.
impl From<usize> for Frame {
    #[inline]
    fn from(value: usize) -> Self {
        match i32::try_from(value) {
            Ok(value) => Self(value),
            Err(_) => Self(i32::MAX),
        }
    }
}

impl PartialEq<i32> for Frame {
    #[inline]
    fn eq(&self, other: &i32) -> bool {
        self.0 == *other
    }
}

impl PartialOrd<i32> for Frame {
    #[inline]
    fn partial_cmp(&self, other: &i32) -> Option<std::cmp::Ordering> {
        self.0.partial_cmp(other)
    }
}

/// Identifies a player or spectator of a session.
///
/// Players have the handles `0` to `num_players - 1`. Spectators have handles from `num_players`
/// up.
///
/// # Examples
///
/// ```
/// use fortress_rollback::PlayerHandle;
///
/// // Creating handles
/// let player = PlayerHandle::new(0);
/// let spectator = PlayerHandle::new(2); // In a 2-player game
///
/// // Checking if a handle is for a spectator
/// assert!(!player.is_spectator_for(2));
/// assert!(spectator.is_spectator_for(2));
///
/// // Getting the raw value
/// assert_eq!(player.as_usize(), 0);
/// ```
#[derive(
    Debug,
    Copy,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct PlayerHandle(usize);

impl PlayerHandle {
    /// Creates a handle. It does not check it against a session; see
    /// [`is_valid_player_for()`](Self::is_valid_player_for) and
    /// [`is_spectator_for()`](Self::is_spectator_for).
    #[inline]
    #[must_use]
    pub const fn new(handle: usize) -> Self {
        Self(handle)
    }

    /// Returns the underlying `usize` value.
    #[inline]
    #[must_use]
    pub const fn as_usize(self) -> usize {
        self.0
    }

    /// Returns `true` if this is a player's handle in a session with `num_players` players.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::PlayerHandle;
    ///
    /// let handle = PlayerHandle::new(1);
    /// assert!(handle.is_valid_player_for(2));  // Valid for 2-player session
    /// assert!(!handle.is_valid_player_for(1)); // Invalid for 1-player session
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_valid_player_for(self, num_players: usize) -> bool {
        self.0 < num_players
    }

    /// Returns `true` if this is a spectator's handle in a session with `num_players` players.
    ///
    /// # Examples
    ///
    /// ```
    /// use fortress_rollback::PlayerHandle;
    ///
    /// let handle = PlayerHandle::new(2);
    /// assert!(handle.is_spectator_for(2));  // Spectator in 2-player session
    /// assert!(!handle.is_spectator_for(3)); // Player in 3-player session
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_spectator_for(self, num_players: usize) -> bool {
        self.0 >= num_players
    }
}

impl std::fmt::Display for PlayerHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PlayerHandle({})", self.0)
    }
}

impl From<usize> for PlayerHandle {
    #[inline]
    fn from(value: usize) -> Self {
        Self(value)
    }
}

impl From<PlayerHandle> for usize {
    #[inline]
    fn from(handle: PlayerHandle) -> Self {
        handle.0
    }
}

/// Whether the peers compare checksums to detect a desync.
///
/// The default is [`DesyncDetection::On`] with an interval of 60: once per second at 60 fps. A
/// smaller interval detects a desync sooner and uses more bandwidth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DesyncDetection {
    /// The peers compare checksums every `interval` frames.
    On {
        /// The number of frames from one compared checksum to the next; 1 is every frame. A network
        /// session cannot start with 0.
        interval: u32,
    },
    /// The peers do not compare checksums, so a desync goes unnoticed.
    Off,
}

impl Default for DesyncDetection {
    /// Returns [`DesyncDetection::On`] with `interval: 60`.
    fn default() -> Self {
        Self::On { interval: 60 }
    }
}

impl std::fmt::Display for DesyncDetection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::On { interval } => write!(f, "On(interval={})", interval),
            Self::Off => write!(f, "Off"),
        }
    }
}

/// How somebody takes part in a session. `A` is the address type.
#[derive(Debug, Default, Copy, Clone, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlayerType<A>
where
    A: Clone + PartialEq + Eq + PartialOrd + Ord + Hash,
{
    /// This player plays on the local device.
    #[default]
    Local,
    /// This player plays on a remote device identified by the socket address.
    Remote(A),
    /// This participant watches from the given address and gives no input.
    Spectator(A),
}

impl<A> std::fmt::Display for PlayerType<A>
where
    A: Clone + PartialEq + Eq + PartialOrd + Ord + std::hash::Hash + std::fmt::Display,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Local => write!(f, "Local"),
            Self::Remote(addr) => write!(f, "Remote({})", addr),
            Self::Spectator(addr) => write!(f, "Spectator({})", addr),
        }
    }
}

/// The state of a session, as [`current_state`] returns it.
///
/// [`current_state`]: crate::P2PSession::current_state
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionState {
    /// The session is establishing the connection to its remote peers, or waits up to two seconds
    /// until they are connected to each other too. A session that halted after
    /// a disconnect or a failed removal also reports this state, and does not advance again.
    Synchronizing,
    /// The session is synchronized: it takes input and advances frames.
    Running,
    /// The session is a hot-joiner receiving a state snapshot from a host
    /// before it can resume normal rollback play.
    #[cfg(feature = "hot-join")]
    HotJoining,
}

impl std::fmt::Display for SessionState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Synchronizing => write!(f, "Synchronizing"),
            Self::Running => write!(f, "Running"),
            #[cfg(feature = "hot-join")]
            Self::HotJoining => write!(f, "HotJoining"),
        }
    }
}

/// Where the input of a player for a frame comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputStatus {
    /// This input is final. A replay reports every input as confirmed, also those of a player who
    /// left.
    Confirmed,
    /// The input has not arrived yet, so this is a prediction.
    Predicted,
    /// The player left before this frame, or nobody has joined its reserved slot yet. After a
    /// graceful drop the input repeats the one that the peers agreed to freeze; otherwise it is the
    /// default input.
    Disconnected,
}

impl std::fmt::Display for InputStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Confirmed => write!(f, "Confirmed"),
            Self::Predicted => write!(f, "Predicted"),
            Self::Disconnected => write!(f, "Disconnected"),
        }
    }
}

/// The inputs of one frame, one per player in handle order.
///
/// Up to 4 players need no heap allocation. It dereferences to a slice; use `.to_vec()` for a
/// `Vec`.
pub type InputVec<I> = SmallVec<[(I, InputStatus); 4]>;

/// A list of player handles, such as [`P2PSession::local_player_handles()`] returns.
///
/// Up to 8 handles need no heap allocation. It dereferences to a slice; use `.to_vec()` for a
/// `Vec`.
///
/// [`P2PSession::local_player_handles()`]: crate::P2PSession::local_player_handles
pub type HandleVec = SmallVec<[PlayerHandle; 8]>;

/// The [`FortressRequest`]s of one `advance_frame()` call, in the order to fulfill them.
///
/// Up to 4 requests need no heap allocation. That covers a frame without a rollback, which usually
/// has one save and one advance. It dereferences to a slice, and [`handle_requests!`] accepts it;
/// use `.to_vec()` for a `Vec`.
///
/// [`handle_requests!`]: crate::handle_requests
pub type RequestVec<T> = SmallVec<[FortressRequest<T>; 4]>;

/// Why a remote endpoint cannot join this session. `ours` is the value of the endpoint that reports
/// it and `theirs` the received one.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum IncompatibleSessionReason {
    /// The peer requires a different protocol compatibility floor.
    ProtocolVersion {
        /// The local protocol compatibility floor.
        ours: u8,
        /// The remote protocol compatibility floor.
        theirs: u8,
    },
    /// The peers configured different player counts.
    NumPlayers {
        /// The local player count.
        ours: u16,
        /// The remote player count.
        theirs: u16,
    },
    /// The peers serialize one player's input to different fixed widths.
    InputWidth {
        /// The local serialized input width in bytes.
        ours: u16,
        /// The remote serialized input width in bytes.
        theirs: u16,
    },
    /// The peers configured different simulation rates.
    Fps {
        /// The local simulation rate.
        ours: u32,
        /// The remote simulation rate.
        theirs: u32,
    },
    /// The peers configured different prediction windows.
    MaxPrediction {
        /// The local maximum prediction window.
        ours: u16,
        /// The remote maximum prediction window.
        theirs: u16,
    },
    /// The peers configured different checksum intervals (`0` means disabled).
    DesyncInterval {
        /// The local checksum interval, or zero when disabled.
        ours: u32,
        /// The remote checksum interval, or zero when disabled.
        theirs: u32,
    },
    /// The player peers configured different input-queue lengths
    /// ([`InputQueueConfig::queue_length`]). A peer with a longer queue could run an input delay
    /// that overflows the shorter one (#912).
    QueueLength {
        /// The local input-queue length.
        ours: u32,
        /// The remote input-queue length.
        theirs: u32,
    },
    /// The player peers configured different pending-output limits
    /// ([`ProtocolConfig::pending_output_limit`]). A receiver acknowledges a batch at once only
    /// when it shows half of the receiver's own limit unacknowledged. A sender whose limit is
    /// smaller than that half could wait for acknowledgements and disconnect sooner (#1044).
    PendingOutputLimit {
        /// The local pending-output limit.
        ours: u32,
        /// The remote pending-output limit.
        theirs: u32,
    },
    /// The player peers disagree about who plays which slot (#1195).
    ///
    /// Each peer sends the slots it plays and the slots it registered for the other. Both ends of
    /// the link refuse it if either list is wrong, because a receiver would file inputs under the
    /// wrong players.
    ///
    /// If the counts below are equal, the slots themselves differ, or the other peer registered the
    /// wrong slots for this one. Compare the players both sides added to their
    /// [`SessionBuilder`].
    PlayerSlots {
        /// How many slots this peer registered for the other one.
        ours: u16,
        /// How many slots the other peer plays.
        theirs: u16,
    },
    /// The peers support different protocol feature sets.
    Features {
        /// The local protocol feature bitset.
        ours: u32,
        /// The remote protocol feature bitset.
        theirs: u32,
    },
    /// The fields above match, but the digests of the configuration do not.
    ConfigDigest {
        /// The local canonical configuration digest.
        ours: u64,
        /// The remote canonical configuration digest.
        theirs: u64,
    },
}

impl std::fmt::Display for IncompatibleSessionReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ProtocolVersion { ours, theirs } => {
                write!(f, "protocol version (ours={ours}, theirs={theirs})")
            },
            Self::NumPlayers { ours, theirs } => {
                write!(f, "player count (ours={ours}, theirs={theirs})")
            },
            Self::InputWidth { ours, theirs } => {
                write!(f, "input width (ours={ours}, theirs={theirs})")
            },
            Self::Fps { ours, theirs } => write!(f, "fps (ours={ours}, theirs={theirs})"),
            Self::MaxPrediction { ours, theirs } => {
                write!(f, "maximum prediction (ours={ours}, theirs={theirs})")
            },
            Self::DesyncInterval { ours, theirs } => {
                write!(f, "desync interval (ours={ours}, theirs={theirs})")
            },
            Self::QueueLength { ours, theirs } => {
                write!(f, "input queue length (ours={ours}, theirs={theirs})")
            },
            Self::PendingOutputLimit { ours, theirs } => {
                write!(f, "pending output limit (ours={ours}, theirs={theirs})")
            },
            Self::PlayerSlots { ours, theirs } => {
                write!(
                    f,
                    "player slots (registered for the peer={ours}, played by the peer={theirs})"
                )
            },
            Self::Features { ours, theirs } => {
                write!(f, "features (ours=0x{ours:08x}, theirs=0x{theirs:08x})")
            },
            Self::ConfigDigest { ours, theirs } => {
                write!(
                    f,
                    "configuration digest (ours=0x{ours:016x}, theirs=0x{theirs:016x})"
                )
            },
        }
    }
}

/// Notifications from a session. Handling them is up to you.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum FortressEvent<T>
where
    T: Config,
{
    /// One roundtrip of the synchronization with this endpoint succeeded. It needs `total` of them.
    Synchronizing {
        /// The address of the endpoint.
        addr: T::Address,
        /// Total number of required successful synchronization steps.
        total: u32,
        /// Current number of successful synchronization steps.
        count: u32,
        /// How many sync requests were sent, retries included. Many more than `count` means packet
        /// loss or high latency.
        total_requests_sent: u32,
        /// Milliseconds since synchronization started.
        elapsed_ms: u128,
    },
    /// The session is now synchronized with the remote client.
    Synchronized {
        /// The address of the endpoint.
        addr: T::Address,
    },
    /// The remote client has disconnected.
    Disconnected {
        /// The address of the endpoint.
        addr: T::Address,
    },
    /// No packet has arrived from the remote client for a while. It is disconnected in
    /// `disconnect_timeout` ms if none does.
    NetworkInterrupted {
        /// The address of the endpoint.
        addr: T::Address,
        /// The client will be disconnected in this amount of ms.
        disconnect_timeout: u128,
    },
    /// Packets arrive again after a [`FortressEvent::NetworkInterrupted`].
    NetworkResumed {
        /// The address of the endpoint.
        addr: T::Address,
    },
    /// This session runs ahead. Consider skipping `skip_frames` frames, so that the others can
    /// catch up. A game that uses [`P2PSession::paced_frame_time`] ignores this.
    WaitRecommendation {
        /// The number of frames to skip.
        skip_frames: u32,
    },
    /// The local and a remote checksum of the same frame differ.
    DesyncDetected {
        /// The frame of both checksums.
        frame: Frame,
        /// The local checksum.
        local_checksum: u128,
        /// The remote checksum.
        remote_checksum: u128,
        /// The address of the endpoint.
        addr: T::Address,
    },
    /// A player sent different inputs to this session and to the peer at `addr`, or that peer says
    /// so falsely. The library cannot tell which, so it takes no action: the match goes on, and
    /// its states may differ from now on.
    ///
    /// Sessions compare inputs only with three or more machines, and not those from just before a
    /// hot-joiner's link starts. The event comes once for each peer, and
    /// [`PeerMetrics::input_mismatches`] counts further differences.
    InputMismatch {
        /// The newest frame of the compared inputs. The difference is at this frame or before it.
        frame: Frame,
        /// The peer whose received inputs differ from the local ones.
        addr: T::Address,
    },
    /// Synchronization has taken longer than [`SyncConfig::sync_timeout`], if that is set. The
    /// session keeps trying; you may end it instead.
    SyncTimeout {
        /// The address of the endpoint that timed out.
        addr: T::Address,
        /// Milliseconds elapsed since synchronization started.
        elapsed_ms: u128,
    },
    /// A replay with validation computed another checksum than the recording. The simulation is not
    /// deterministic: the same inputs gave another state.
    ReplayDesync {
        /// The frame where the checksum mismatch was detected.
        frame: Frame,
        /// The checksum from the original recording.
        expected_checksum: u128,
        /// The checksum computed during replay playback.
        actual_checksum: u128,
    },
    /// Redundant spectator hosts reported different inputs for the same player and frame.
    SpectatorDivergence {
        /// The frame where redundant hosts disagreed.
        frame: Frame,
        /// The player whose input differed between hosts.
        player: PlayerHandle,
        /// The canonical/highest-priority host address.
        primary_addr: T::Address,
        /// The lower-priority host address that supplied conflicting input.
        conflicting_addr: T::Address,
    },
    /// A peer left, and the session goes on without it (graceful drop). Either
    ///
    /// 1. it closed the connection or its disconnect timeout fired, under
    ///    [`crate::DisconnectBehavior::ContinueWithout`], or
    /// 2. a peer removed it with [`crate::P2PSession::remove_player`], whatever the configured
    ///    `DisconnectBehavior` is.
    ///
    /// The survivors first agree on the last frame of its input. If they cannot, this event is not
    /// emitted. From then on the player's input repeats the one of that frame.
    ///
    /// There is one event per player of the peer. One [`Self::Disconnected`] for the peer follows
    /// in the same batch.
    PeerDropped {
        /// Handle of the removed player.
        handle: PlayerHandle,
        /// Address of the removed player.
        addr: T::Address,
    },
    /// A peer asks to join in slot `handle`, which is reserved or was dropped. The host serves the
    /// join by itself; this event only tells you.
    #[cfg(feature = "hot-join")]
    JoinRequested {
        /// Handle of the slot the peer wants to fill.
        handle: PlayerHandle,
        /// Address of the joining peer.
        addr: T::Address,
    },
    /// A peer finished hot-joining and gives the inputs of slot `handle` from now on.
    #[cfg(feature = "hot-join")]
    PeerJoined {
        /// Handle the joined peer now occupies.
        handle: PlayerHandle,
        /// Address of the joined peer.
        addr: T::Address,
    },
    /// The remote endpoint has a session configuration that does not match this one. The endpoint
    /// never synchronizes, but still answers sync requests, so that both peers learn the reason.
    ///
    /// On a slot that is reserved for a hot-joiner, only that joiner is refused: the session plays
    /// on, and a corrected joiner can still get in.
    IncompatibleSession {
        /// The address of the incompatible endpoint.
        addr: T::Address,
        /// The first mismatching field in stable protocol order.
        reason: IncompatibleSessionReason,
    },
}

impl<T: Config> FortressEvent<T> {
    /// The category of this event, without its payload.
    #[must_use]
    pub const fn kind(&self) -> crate::metrics::EventKind {
        use crate::metrics::EventKind;
        match self {
            Self::Synchronizing { .. } => EventKind::Synchronizing,
            Self::Synchronized { .. } => EventKind::Synchronized,
            Self::Disconnected { .. } => EventKind::Disconnected,
            Self::NetworkInterrupted { .. } => EventKind::NetworkInterrupted,
            Self::NetworkResumed { .. } => EventKind::NetworkResumed,
            Self::WaitRecommendation { .. } => EventKind::WaitRecommendation,
            Self::DesyncDetected { .. } => EventKind::DesyncDetected,
            Self::InputMismatch { .. } => EventKind::InputMismatch,
            Self::SyncTimeout { .. } => EventKind::SyncTimeout,
            Self::IncompatibleSession { .. } => EventKind::IncompatibleSession,
            Self::ReplayDesync { .. } => EventKind::ReplayDesync,
            Self::SpectatorDivergence { .. } => EventKind::SpectatorDivergence,
            Self::PeerDropped { .. } => EventKind::PeerDropped,
            #[cfg(feature = "hot-join")]
            Self::JoinRequested { .. } => EventKind::JoinRequested,
            #[cfg(feature = "hot-join")]
            Self::PeerJoined { .. } => EventKind::PeerJoined,
        }
    }
}

impl<T: Config> std::fmt::Display for FortressEvent<T>
where
    T::Address: std::fmt::Display,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Synchronizing {
                addr,
                total,
                count,
                total_requests_sent,
                elapsed_ms,
            } => write!(
                f,
                "Synchronizing({}/{}, addr={}, requests_sent={}, elapsed={}ms)",
                count, total, addr, total_requests_sent, elapsed_ms
            ),
            Self::Synchronized { addr } => write!(f, "Synchronized(addr={})", addr),
            Self::Disconnected { addr } => write!(f, "Disconnected(addr={})", addr),
            Self::NetworkInterrupted {
                addr,
                disconnect_timeout,
            } => write!(
                f,
                "NetworkInterrupted(addr={}, timeout={}ms)",
                addr, disconnect_timeout
            ),
            Self::NetworkResumed { addr } => write!(f, "NetworkResumed(addr={})", addr),
            Self::WaitRecommendation { skip_frames } => {
                write!(f, "WaitRecommendation(skip_frames={})", skip_frames)
            },
            Self::DesyncDetected {
                frame,
                local_checksum,
                remote_checksum,
                addr,
            } => write!(
                f,
                "DesyncDetected(frame={}, local={:#x}, remote={:#x}, addr={})",
                frame.as_i32(),
                local_checksum,
                remote_checksum,
                addr
            ),
            Self::InputMismatch { frame, addr } => {
                write!(f, "InputMismatch(frame={}, addr={})", frame.as_i32(), addr)
            },
            Self::SyncTimeout { addr, elapsed_ms } => {
                write!(f, "SyncTimeout(addr={}, elapsed={}ms)", addr, elapsed_ms)
            },
            Self::IncompatibleSession { addr, reason } => {
                write!(f, "IncompatibleSession(addr={addr}, reason={reason})")
            },
            Self::ReplayDesync {
                frame,
                expected_checksum,
                actual_checksum,
            } => write!(
                f,
                "ReplayDesync(frame={}, expected={:#x}, actual={:#x})",
                frame.as_i32(),
                expected_checksum,
                actual_checksum
            ),
            Self::SpectatorDivergence {
                frame,
                player,
                primary_addr,
                conflicting_addr,
            } => write!(
                f,
                "SpectatorDivergence(frame={}, player={}, primary_addr={}, conflicting_addr={})",
                frame.as_i32(),
                player,
                primary_addr,
                conflicting_addr
            ),
            Self::PeerDropped { handle, addr } => {
                write!(f, "PeerDropped(handle={}, addr={})", handle, addr)
            },
            #[cfg(feature = "hot-join")]
            Self::JoinRequested { handle, addr } => {
                write!(f, "JoinRequested(handle={}, addr={})", handle, addr)
            },
            #[cfg(feature = "hot-join")]
            Self::PeerJoined { handle, addr } => {
                write!(f, "PeerJoined(handle={}, addr={})", handle, addr)
            },
        }
    }
}

/// What a session asks your game to do. You must fulfill every request.
///
/// # ⚠️ Order
///
/// **Fulfill the requests in the exact order in which they are returned.** Each one relies on the
/// state that the ones before it left:
///
/// - A frame without a rollback usually has a `SaveGameState` and then an `AdvanceFrame`.
/// - A rollback starts with a `LoadGameState`. An `AdvanceFrame` for each frame up to the present
///   follows, with saves in between.
///
/// In any other order you save or load the wrong state, and the peers desync.
///
/// # Example
///
/// ```ignore
/// let requests = session.advance_frame()?;
/// // Process in order - DO NOT reorder!
/// for request in requests {
///     match request {
///         FortressRequest::SaveGameState { cell, frame } => {
///             let checksum = compute_checksum(&game_state);
///             cell.save(frame, Some(game_state.clone()), Some(checksum));
///         }
///         FortressRequest::LoadGameState { cell, frame } => {
///             if let Some(state) = cell.load() {
///                 game_state = state;
///             }
///         }
///         FortressRequest::AdvanceFrame { inputs } => {
///             game_state.update(&inputs);
///         }
///     }
/// }
/// ```
#[derive(Debug, Clone)]
pub enum FortressRequest<T>
where
    T: Config,
{
    /// Save the current game state in `cell`.
    SaveGameState {
        /// Use `cell.save(...)` to save your state.
        cell: GameStateCell<T::State>,
        /// The frame that the state must be from, as a sanity check.
        frame: Frame,
    },
    /// Replace the game state with the one in `cell`.
    LoadGameState {
        /// Use `cell.load()` to load your state.
        cell: GameStateCell<T::State>,
        /// The frame that the state is from, as a sanity check.
        frame: Frame,
    },
    /// Advance the game state by one frame with `inputs`.
    AdvanceFrame {
        /// The input and its [`InputStatus`] for each player, in handle order.
        inputs: InputVec<T::Input>,
    },
}

impl<T: Config> std::fmt::Display for FortressRequest<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SaveGameState { frame, .. } => {
                write!(f, "SaveGameState(frame={})", frame.as_i32())
            },
            Self::LoadGameState { frame, .. } => {
                write!(f, "LoadGameState(frame={})", frame.as_i32())
            },
            Self::AdvanceFrame { inputs } => {
                write!(f, "AdvanceFrame(inputs={})", inputs.len())
            },
        }
    }
}

/// Fulfills [`FortressRequest`]s with one closure per kind.
///
/// # Usage
///
/// ```
/// # use fortress_rollback::{Config, Frame, FortressRequest, GameStateCell, InputVec, RequestVec, handle_requests};
/// # use serde::{Deserialize, Serialize};
/// # use std::net::SocketAddr;
/// #
/// # #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
/// # struct MyInput(u8);
/// #
/// # #[derive(Clone, Default, Serialize, Deserialize)]
/// # struct MyState { frame: i32, data: u64 }
/// #
/// # struct MyConfig;
/// # impl Config for MyConfig {
/// #     type Input = MyInput;
/// #     type State = MyState;
/// #     type Address = SocketAddr;
/// # }
/// #
/// # fn compute_checksum(_: &MyState) -> u128 { 0 }
/// #
/// # fn example(mut state: MyState, requests: RequestVec<MyConfig>) {
/// handle_requests!(
///     requests,
///     save: |cell: GameStateCell<MyState>, frame: Frame| {
///         let checksum = compute_checksum(&state);
///         cell.save(frame, Some(state.clone()), Some(checksum));
///     },
///     load: |cell: GameStateCell<MyState>, _frame: Frame| {
///         // LoadGameState is only requested for previously saved frames.
///         // Handle missing state appropriately for your application.
///         if let Some(loaded) = cell.load() {
///             state = loaded;
///         }
///     },
///     advance: |inputs: InputVec<MyInput>| {
///         state.frame += 1;
///         // Apply inputs...
///     }
/// );
/// # }
/// ```
///
/// # Parameters
///
/// - `requests`: An iterable of [`FortressRequest<T>`] (usually [`RequestVec<T>`])
/// - `save`: Closure taking `(cell: GameStateCell<State>, frame: Frame)` — called for [`FortressRequest::SaveGameState`]
/// - `load`: Closure taking `(cell: GameStateCell<State>, frame: Frame)` — called for [`FortressRequest::LoadGameState`]
/// - `advance`: Closure taking `(inputs: InputVec<Input>)` — called for [`FortressRequest::AdvanceFrame`]
///
/// # Order
///
/// The macro keeps the order of the requests, which matters. Do not sort or filter them.
///
/// # Lockstep Mode
///
/// In lockstep mode (prediction window = 0), you never receive `LoadGameState`.
/// With desync detection on (the default), you receive a `SaveGameState` at each
/// scheduled checksum frame so peers can compare checksums; save the state with
/// its checksum. With [`DesyncDetection::Off`] you
/// receive no save requests and can provide empty closures:
///
/// ```
/// # use fortress_rollback::{Config, Frame, FortressRequest, GameStateCell, InputVec, RequestVec, handle_requests};
/// # use serde::{Deserialize, Serialize};
/// # use std::net::SocketAddr;
/// #
/// # #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
/// # struct MyInput(u8);
/// # #[derive(Clone, Default, Serialize, Deserialize)]
/// # struct MyState { frame: i32 }
/// # struct MyConfig;
/// # impl Config for MyConfig {
/// #     type Input = MyInput;
/// #     type State = MyState;
/// #     type Address = SocketAddr;
/// # }
/// #
/// # fn example(mut state: MyState, requests: RequestVec<MyConfig>) {
/// handle_requests!(
///     requests,
///     save: |_, _| { /* Never called in lockstep with DesyncDetection::Off */ },
///     load: |_, _| { /* Never called in lockstep */ },
///     advance: |inputs: InputVec<MyInput>| {
///         state.frame += 1;
///     }
/// );
/// # }
/// ```
///
/// # Fallible Handlers
///
/// This macro discards what the closures return and cannot stop on an error. Use
/// [`try_handle_requests!`](crate::try_handle_requests) when a missing saved state or a failed
/// checksum must end the loop.
///
/// [`RequestVec<T>`]: crate::RequestVec
/// [`FortressRequest::SaveGameState`]: crate::FortressRequest::SaveGameState
/// [`FortressRequest::LoadGameState`]: crate::FortressRequest::LoadGameState
/// [`FortressRequest::AdvanceFrame`]: crate::FortressRequest::AdvanceFrame
#[macro_export]
macro_rules! handle_requests {
    (
        $requests:expr,
        save: $save:expr,
        load: $load:expr,
        advance: $advance:expr
        $(,)?
    ) => {{
        for request in $requests {
            match request {
                $crate::FortressRequest::SaveGameState { cell, frame } => {
                    #[allow(clippy::redundant_closure_call)]
                    ($save)(cell, frame);
                },
                $crate::FortressRequest::LoadGameState { cell, frame } => {
                    #[allow(clippy::redundant_closure_call)]
                    ($load)(cell, frame);
                },
                $crate::FortressRequest::AdvanceFrame { inputs } => {
                    #[allow(clippy::redundant_closure_call)]
                    ($advance)(inputs);
                },
            }
        }
    }};
}

/// [`handle_requests!`](crate::handle_requests) for closures that return a `Result`.
///
/// The first `Err` ends the loop and is the value of the macro. Use it where a missing saved state
/// or a failed checksum must not be ignored.
///
/// ```ignore
/// try_handle_requests!(
///     requests,
///     save: |cell, frame| -> Result<(), ExampleError> {
///         let checksum = compute_checksum(&state)?;
///         cell.save(frame, Some(state.clone()), Some(checksum));
///         Ok(())
///     },
///     load: |cell, frame| -> Result<(), ExampleError> {
///         state = cell.load().ok_or(ExampleError::MissingState(frame))?;
///         Ok(())
///     },
///     advance: |inputs| -> Result<(), ExampleError> {
///         state.advance(&inputs);
///         Ok(())
///     }
/// )?;
/// ```
#[macro_export]
macro_rules! try_handle_requests {
    (
        $requests:expr,
        save: $save:expr,
        load: $load:expr,
        advance: $advance:expr
        $(,)?
    ) => {{
        (|requests| {
            for request in requests {
                match request {
                    $crate::FortressRequest::SaveGameState { cell, frame } => {
                        #[allow(clippy::redundant_closure_call)]
                        ($save)(cell, frame)?;
                    },
                    $crate::FortressRequest::LoadGameState { cell, frame } => {
                        #[allow(clippy::redundant_closure_call)]
                        ($load)(cell, frame)?;
                    },
                    $crate::FortressRequest::AdvanceFrame { inputs } => {
                        #[allow(clippy::redundant_closure_call)]
                        ($advance)(inputs)?;
                    },
                }
            }
            ::core::result::Result::Ok(())
        })($requests)
    }};
}

//  special thanks to james7132 for the idea of a config trait that bundles all generics

/// Bundles the types of a session. Implement it on a marker struct.
///
/// With the `sync-send` feature, `Config` and its associated types must be `Send + Sync`.
///
/// # Example
///
/// ```
/// use fortress_rollback::Config;
/// use serde::{Deserialize, Serialize};
/// use std::net::SocketAddr;
///
/// // Your game's input type
/// #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
/// struct GameInput {
///     buttons: u8,
///     stick_x: i8,
///     stick_y: i8,
/// }
///
/// // Your game's state (for save/load)
/// #[derive(Clone)]
/// struct GameState {
///     frame: i32,
///     // ... game-specific state
/// }
///
/// // Marker struct for Config
/// struct GameConfig;
///
/// impl Config for GameConfig {
///     type Input = GameInput;
///     type State = GameState;
///     type Address = SocketAddr; // Most common choice for UDP games
/// }
/// ```
///
/// `Address` is `std::net::SocketAddr` in most UDP games. For another transport, use its address
/// type.
#[cfg(all(feature = "sync-send", not(feature = "hot-join")))]
pub trait Config: 'static + Send + Sync {
    /// The input of one player for one frame. This is the only game data that peers exchange while
    /// they play. Its [`Default`] means "no input".
    ///
    /// In a network session, every value must serialize to the same number of bytes under Fortress
    /// Rollback's codec, and to at least one. The inputs of all players on one side for one frame
    /// must fit the protocol's receive decode cap. Use structs of fixed-width numbers and booleans.
    /// Avoid strings, vectors, maps and enums, whose encoded size can change.
    type Input: Copy + Clone + PartialEq + Eq + Default + Serialize + DeserializeOwned + Send + Sync;

    /// The saved game state.
    type State: Clone + Send + Sync;

    /// The address type which identifies the remote clients
    type Address: Clone + PartialEq + Eq + PartialOrd + Ord + Hash + Send + Sync + Debug;
}

/// Bundles the types of a session. Implement it on a marker struct.
#[cfg(all(feature = "sync-send", feature = "hot-join"))]
pub trait Config: 'static + Send + Sync {
    /// The input of one player for one frame. This is the only game data that peers exchange while
    /// they play. Its [`Default`] means "no input".
    ///
    /// In a network session, every value must serialize to the same number of bytes under Fortress
    /// Rollback's codec, and to at least one. The inputs of all players on one side for one frame
    /// must fit the protocol's receive decode cap. Use structs of fixed-width numbers and booleans.
    /// Avoid strings, vectors, maps and enums, whose encoded size can change.
    type Input: Copy + Clone + PartialEq + Eq + Default + Serialize + DeserializeOwned + Send + Sync;

    /// The saved game state. A hot-join host clones it, and serializes it for the joiner (see
    /// [`SessionBuilder::start_hot_join_session`](crate::SessionBuilder::start_hot_join_session)).
    type State: Clone + Send + Sync + Serialize + DeserializeOwned;

    /// The address type which identifies the remote clients
    type Address: Clone + PartialEq + Eq + PartialOrd + Ord + Hash + Send + Sync + Debug;
}

/// Sends and receives messages. Implement it to use another transport.
///
/// Messages may arrive in any order or not at all, as with UDP. Fortress Rollback's protocol copes
/// with that.
///
/// # Sending
///
/// A [`send_to`](Self::send_to) call is best effort and must return promptly. An adapter may drop
/// or delay a message locally, for example when a QUIC stack applies congestion control, because
/// the protocol repeats inputs until they are acknowledged. Do not turn the call into a blocking
/// delivery guarantee. One session update may send several messages, so accept a bounded burst, or
/// batch and drop in a way that favors fresh messages. Do not wait for an empty outbound buffer
/// after each message. The adapter could then become slower than the session.
///
/// # Allocation contract
///
/// [`receive_all_messages`](Self::receive_all_messages) returns an owned batch, which you must keep
/// bounded. Do not size it from a length that came over the wire, and prefer fallible reservation.
/// If more packets are ready than your cap, return a part, and keep or drop the rest. The built-in
/// UDP, Tokio UDP and chaos sockets cap each receive poll at 256 raw attempts and 256 decoded
/// messages.
///
/// Decode received bytes with [`crate::codec::decode_message`]. It checks every length in a
/// [`Message`] against the rest of the packet before it allocates; generic bincode decoding does
/// not.
#[cfg(feature = "sync-send")]
pub trait NonBlockingSocket<A>: Send + Sync
where
    A: Clone + PartialEq + Eq + Hash + Send + Sync,
{
    /// Takes a [`Message`] and sends it to the given address.
    fn send_to(&mut self, msg: &Message, addr: &A);

    /// Returns the messages received since the last call, each with its sender's address. See the
    /// allocation contract above.
    fn receive_all_messages(&mut self) -> Vec<(A, Message)>;

    /// Returns this adapter's cumulative counters, which
    /// [`SessionMetrics::socket`](crate::SessionMetrics::socket) exposes. The default is all zeros.
    /// An override must not perform I/O.
    fn socket_metrics(&self) -> SocketMetrics {
        SocketMetrics::default()
    }
}

/// Bundles the types of a session. Implement it on a marker struct.
#[cfg(all(not(feature = "sync-send"), not(feature = "hot-join")))]
pub trait Config: 'static {
    /// The input of one player for one frame. This is the only game data that peers exchange while
    /// they play. Its [`Default`] means "no input".
    ///
    /// In a network session, every value must serialize to the same number of bytes under Fortress
    /// Rollback's codec, and to at least one. The inputs of all players on one side for one frame
    /// must fit the protocol's receive decode cap. Use structs of fixed-width numbers and booleans.
    /// Avoid strings, vectors, maps and enums, whose encoded size can change.
    type Input: Copy + Clone + PartialEq + Eq + Default + Serialize + DeserializeOwned;

    /// The saved game state.
    type State;

    /// The address type which identifies the remote clients
    type Address: Clone + PartialEq + Eq + PartialOrd + Ord + Hash + Debug;
}

/// Bundles the types of a session. Implement it on a marker struct.
#[cfg(all(not(feature = "sync-send"), feature = "hot-join"))]
pub trait Config: 'static {
    /// The input of one player for one frame. This is the only game data that peers exchange while
    /// they play. Its [`Default`] means "no input".
    ///
    /// In a network session, every value must serialize to the same number of bytes under Fortress
    /// Rollback's codec, and to at least one. The inputs of all players on one side for one frame
    /// must fit the protocol's receive decode cap. Use structs of fixed-width numbers and booleans.
    /// Avoid strings, vectors, maps and enums, whose encoded size can change.
    type Input: Copy + Clone + PartialEq + Eq + Default + Serialize + DeserializeOwned;

    /// The saved game state. A hot-join host clones it, and serializes it for the joiner (see
    /// [`SessionBuilder::start_hot_join_session`](crate::SessionBuilder::start_hot_join_session)).
    type State: Clone + Serialize + DeserializeOwned;

    /// The address type which identifies the remote clients
    type Address: Clone + PartialEq + Eq + PartialOrd + Ord + Hash + Debug;
}

/// Sends and receives messages. Implement it to use another transport.
///
/// Messages may arrive in any order or not at all, as with UDP. Fortress Rollback's protocol copes
/// with that.
///
/// # Sending
///
/// A [`send_to`](Self::send_to) call is best effort and must return promptly. An adapter may drop
/// or delay a message locally, for example when a QUIC stack applies congestion control, because
/// the protocol repeats inputs until they are acknowledged. Do not turn the call into a blocking
/// delivery guarantee. One session update may send several messages, so accept a bounded burst, or
/// batch and drop in a way that favors fresh messages. Do not wait for an empty outbound buffer
/// after each message. The adapter could then become slower than the session.
///
/// # Allocation contract
///
/// [`receive_all_messages`](Self::receive_all_messages) returns an owned batch, which you must keep
/// bounded. Do not size it from a length that came over the wire, and prefer fallible reservation.
/// If more packets are ready than your cap, return a part, and keep or drop the rest. The built-in
/// UDP, Tokio UDP and chaos sockets cap each receive poll at 256 raw attempts and 256 decoded
/// messages.
///
/// Decode received bytes with [`crate::codec::decode_message`]. It checks every length in a
/// [`Message`] against the rest of the packet before it allocates; generic bincode decoding does
/// not.
#[cfg(not(feature = "sync-send"))]
pub trait NonBlockingSocket<A>
where
    A: Clone + PartialEq + Eq + Hash,
{
    /// Takes a [`Message`] and sends it to the given address.
    fn send_to(&mut self, msg: &Message, addr: &A);

    /// Returns the messages received since the last call, each with its sender's address. See the
    /// allocation contract above.
    fn receive_all_messages(&mut self) -> Vec<(A, Message)>;

    /// Returns this adapter's cumulative counters, which
    /// [`SessionMetrics::socket`](crate::SessionMetrics::socket) exposes. The default is all zeros.
    /// An override must not perform I/O.
    fn socket_metrics(&self) -> SocketMetrics {
        SocketMetrics::default()
    }
}

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;

/// Kani proofs for `Frame` and `PlayerHandle`, including SAFE-6 of `docs/specs/formal-spec.md`.
#[cfg(kani)]
mod kani_proofs;
