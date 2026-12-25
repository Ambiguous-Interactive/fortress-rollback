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

#![forbid(unsafe_code)] // let us try
#![deny(warnings)] // Treat all warnings as errors (matches CI behavior)
#![deny(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]
#![deny(rustdoc::private_intra_doc_links)]
#![deny(rustdoc::invalid_codeblock_attributes)]
#![warn(rustdoc::invalid_html_tags)]
#![warn(rustdoc::bare_urls)]
//#![warn(clippy::all, clippy::pedantic, clippy::nursery, clippy::cargo)]
// Zero-panic policy: enforce the panic-prone-pattern lints on non-test library
// code in the *normal* `cargo clippy` gate (the same set as the dedicated
// `No Panics Check` job in ci-safety.yml). Putting them here means the standard
// `cargo clippy --all-targets` that developers and CI already run catches an
// unchecked `[index]`, `.unwrap()`, `panic!()`, etc. in `src/` — closing the
// gap where such patterns previously only surfaced in the separate library-only
// job. `not(any(test, loom, kani))` exempts the crate's own `#[cfg(test)]`
// modules plus the `#[cfg(loom)]` concurrency-model and `#[cfg(kani)]` proof
// code (all test-only configurations that legitimately index/unwrap, e.g.
// loom's `Mutex::lock().unwrap()`); under normal `cargo clippy` none of those
// cfgs are set, so the deny stays active on production `src/`. Integration tests
// and examples are separate crates and are unaffected. Use a scoped
// `#[allow(...)]` with justification for a deliberate exception.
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
    DeltaDecodeReason, FortressError, IndexOutOfBounds, InternalErrorKind, InvalidFrameReason,
    InvalidRequestKind, RleDecodeReason, SerializationErrorKind, SocketErrorKind,
};

/// A specialized `Result` type for Fortress Rollback operations.
///
/// This type alias provides a convenient way to write function signatures
/// that return [`FortressError`] as the error type. It supports an optional
/// second type parameter to override the error type if needed.
///
/// # Naming
///
/// This type is named `FortressResult` rather than `Result` to avoid
/// shadowing `std::result::Result` when using glob imports like
/// `use fortress_rollback::*;` or `use fortress_rollback::prelude::*;`.
/// This prevents subtle semver hazards where downstream code might
/// unexpectedly use this alias instead of the standard library's `Result`.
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
pub use replay::{Replay, ReplayDecodeConfig, ReplayMetadata};
use serde::{de::DeserializeOwned, Serialize};
pub use sessions::builder::SessionBuilder;
pub use sessions::config::{
    ClockFn, DisconnectBehavior, InputQueueConfig, ProtocolConfig, SaveMode, SpectatorConfig,
    SyncConfig,
};
pub use sessions::event_drain::EventDrain;
pub use sessions::p2p_session::P2PSession;
pub use sessions::p2p_spectator_session::SpectatorSession;
pub use sessions::player_registry::PlayerRegistry;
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
/// This module provides [`TokioUdpSocket`], an adapter that wraps a Tokio async UDP socket
/// and implements the [`NonBlockingSocket`] trait for use with Fortress Rollback sessions
/// in async Tokio applications.
///
/// # Feature Flag
///
/// This module requires the `tokio` feature flag:
///
/// ```toml
/// [dependencies]
/// fortress-rollback = { version = "0.16", features = ["tokio"] }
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

/// State checksum utilities for rollback networking.
///
/// Provides deterministic checksum computation for game states, essential for
/// desync detection in peer-to-peer rollback networking.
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
///
/// See module documentation for detailed usage and performance considerations.
pub mod checksum;

/// Convenient re-exports for common usage.
///
/// This module provides a "prelude" that re-exports the most commonly used types
/// from Fortress Rollback, allowing you to import them all at once with
/// `use fortress_rollback::prelude::*;`
///
/// See the [`prelude`] module documentation for the full list of included types.
pub mod prelude;

// Internal modules. Their public items are re-exported at the crate root or in `__internal`.
/// One protocol-clock reading per session call (#1036).
pub(crate) mod clock_lease;
pub(crate) mod error;
pub(crate) mod frame_info;
pub mod hash;
pub(crate) mod input_queue;
/// Always-on, pull-based session metrics ([`SessionMetrics`]).
pub mod metrics;
/// Internal `Vec` replacement that swaps to a stack-backed inline buffer under
/// Kani to keep CBMC tractable (zero effect on non-Kani builds).
pub(crate) mod proof_vec;
/// Replay recording and playback for deterministic match replays.
pub mod replay;
/// Internal run-length encoding module for network compression.
///
/// Provides RLE encoding/decoding that replaces the `bitfield-rle` crate dependency.
/// See the module documentation for usage details.
pub mod rle;
/// Internal random number generator module based on PCG32.
///
/// Provides a minimal, high-quality PRNG that replaces the `rand` crate dependency.
/// See the module documentation for usage details.
pub mod rng;
#[cfg(test)]
#[path = "serialization_golden_bincode_2_0_1.rs"]
mod serialization_golden_bincode_2_0_1;
#[doc(hidden)]
pub mod sync;
pub(crate) mod sync_layer;
pub mod telemetry;
/// Shared test configuration for property-based testing.
///
/// This module provides centralized configuration for proptest, including
/// Miri-aware case count reduction for faster testing under the interpreter.
#[cfg(test)]
pub(crate) mod test_config;
pub(crate) mod time_sync;
pub(crate) mod sessions {
    pub mod builder;
    /// Converged checksum-basis token tracker (extracted for Kani).
    pub(crate) mod checksum_basis;
    /// Configuration types for session behavior.
    pub mod config;
    /// Coordinated-drop state model and pure transition kernels (extracted for
    /// Kani).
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
    /// Recursion-depth-limited serde wrapper for peer-controlled state and
    /// input decodes, including custom input deserializers that recursively
    /// decode and discard helper values before returning a `Copy` input.
    mod codec_depth;
    pub mod compression;
    pub mod messages;
    pub mod network_stats;
    pub mod protocol;
    mod socket_receive;
    #[cfg(all(feature = "tokio", not(target_family = "wasm")))]
    pub mod tokio_socket;
    pub mod udp_socket;
}

/// Internal module exposing implementation details for testing, fuzzing, and formal verification.
///
/// # ⚠️ WARNING: No Stability Guarantees
///
/// **This module is NOT part of the public API.** Everything here is:
/// - Subject to change without notice
/// - Not covered by semver compatibility guarantees
/// - Intended ONLY for:
///   - Fuzzing (cargo-fuzz, libFuzzer, AFL)
///   - Property-based testing (proptest)
///   - Formal verification (Kani, Z3)
///   - Integration testing in the same workspace
///
/// **DO NOT** depend on anything in this module for production code.
/// **DO NOT** import these types in your game/application code.
///
/// # Rationale
///
/// Rollback networking has complex invariants that benefit from direct testing
/// of internal components:
/// - **InputQueue**: Circular buffer with prediction, frame delay, rollback semantics
/// - **SyncLayer**: Frame synchronization, state management, rollback coordination
/// - **TimeSync**: Time synchronization calculations and averaging
/// - **Compression**: Delta encoding for network efficiency
/// - **Protocol**: State machine for peer connections
///
/// By exposing these internals (with clear warnings), we enable:
/// 1. Higher fuzz coverage (direct component testing vs. through session APIs)
/// 2. Better fault isolation (pinpoint which component failed)
/// 3. Direct invariant testing (test component contracts directly)
/// 4. Same code paths for testing and production (no `#[cfg(test)]` divergence)
///
/// # Example: Fuzz Target
///
/// ```ignore
/// use fortress_rollback::__internal::{InputQueue, PlayerInput};
/// use fortress_rollback::Frame;
///
/// // Direct fuzzing of InputQueue (not possible without this module)
/// fuzz_target!(|ops: Vec<QueueOp>| {
///     let mut queue = InputQueue::<TestConfig>::with_queue_length(0, 32);
///     for op in ops {
///         match op {
///             QueueOp::Add(frame, input) => queue.add_input(PlayerInput::new(frame, input)),
///             QueueOp::Get(frame) => queue.input(frame),
///             // ...
///         }
///     }
/// });
/// ```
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
    #[cfg(feature = "trace-validation")]
    pub use crate::sessions::coordinated_drop_trace::{
        CoordinatedDropTraceAction, CoordinatedDropTraceEvent, CoordinatedDropTraceOperation,
        CoordinatedDropTraceOverflow, CoordinatedDropTracePhase, CoordinatedDropTraceState,
        MAX_COORDINATED_DROP_TRACE_EVENTS,
    };

    // Session internals
    pub use crate::sessions::p2p_session::HostileGossipDiagnostic;
    pub use crate::sessions::player_registry::PlayerRegistry;

    /// Decodes `bytes` into `T` exactly as a hot-join joiner decodes a peer's
    /// [`Config::State`](crate::Config::State) snapshot: through the
    /// allocation- and depth-bounded decode.
    ///
    /// This unstable hook exists solely for allocation-contract tests of
    /// hostile snapshots; applications must not treat it as a versioned API
    /// contract.
    ///
    /// # Errors
    ///
    /// Returns the same [`CodecError`](crate::codec::CodecError) a
    /// joiner's snapshot decode returns for malformed bytes.
    #[cfg(feature = "hot-join")]
    #[doc(hidden)]
    pub fn decode_bounded_state<T: serde::de::DeserializeOwned>(
        bytes: &[u8],
    ) -> crate::network::codec::CodecResult<T> {
        crate::network::codec::decode_bounded(bytes)
    }

    /// Returns the exact encoded byte length and stable kind of one protocol
    /// message.
    ///
    /// This unstable hook exists for deterministic integration-test fabrics;
    /// applications must not treat it as a versioned API contract.
    #[must_use]
    pub fn message_metadata(message: &crate::Message) -> (usize, crate::MessageKind) {
        (message.encoded_len(), message.kind())
    }

    /// Rewrites one valid `Input.peer_connect_status[target].last_frame` by a
    /// signed delta, clamped to the public non-negative frame domain.
    ///
    /// Returns the changed `(before, after)` pair, or `None` when the message is
    /// not an `Input`, the target is absent, the source frame is `NULL`, or the
    /// clamp leaves it unchanged. This unstable hook exists solely for
    /// deterministic hostile-message integration tests.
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

    /// Rewrites one valid `FloorReply.floors[target]` entry by a signed delta,
    /// clamped to the public non-negative frame domain.
    ///
    /// Returns the changed `(before, after, round_seq)` tuple, or `None` when
    /// the message is not a `FloorReply`, the target is absent, the source floor
    /// is `NULL`, or the clamp leaves it unchanged. This unstable hook exists
    /// solely for deterministic hostile-message integration tests.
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

    /// Returns `(event_queue_len, event_queue_limit, local_checksum_history_len)`.
    ///
    /// This unstable hook exists for long-running integration tests that audit
    /// the crate's bounded-allocation contracts without exposing mutable
    /// internals to applications.
    #[must_use]
    pub fn p2p_container_lengths<T: crate::Config>(
        session: &crate::P2PSession<T>,
    ) -> (usize, usize, usize) {
        session.container_lengths_for_tests()
    }
}

// #############
// # CONSTANTS #
// #############

/// The exact network protocol version emitted and accepted by this crate.
///
/// Any change to bytes that a protocol message can produce or accept requires a
/// version bump. A new tail variant may reuse a version only when it is optional
/// for correctness and its sender is gated by an explicitly negotiated feature.
/// Protocol v1 added versioned framing and the fixed-width session
/// configuration block. Protocol v2 bound hot-join membership generations and
/// deliberately rejects both released v1 packets and legacy unversioned
/// packets. Protocol v3 is the next compatibility boundary: it adds the
/// current-history donor and target-acknowledgement drop report stages, binds
/// coordinated-drop operations to the agreed participant set, carries a
/// monotone terminal-attempt epoch on every operation and abort, and derives
/// checksum-report basis tokens from converged freeze boundaries; it shipped in
/// v0.14.0. Protocol v4 adds the player link's input-queue length to the
/// session configuration block, so peers whose input rings differ fail the
/// handshake instead of overflowing mid-session (#912); it shipped in v0.15.0.
/// Protocol v5 adds the player link's pending-output limit to the same block,
/// so peers that would spend each other's acknowledgement budget differently
/// fail the handshake (#1044); it shipped in v0.16.0. Protocol v6 adds the
/// player slots to both sync messages, so peers that disagree about who plays
/// which slot fail the handshake instead of playing wrong inputs (#1195). It is
/// the only unreleased protocol version; released v5 peers cannot decode it and
/// fail closed at the header check.
pub const PROTOCOL_VERSION: u8 = 6;

/// Internally, -1 represents no frame / invalid frame.
///
/// # Formal Specification Alignment
/// - **TLA+**: `NULL_FRAME = 999` in `specs/tla/*.cfg` (uses 999 to stay in Nat domain)
/// - **Z3**: `NULL_FRAME = -1` in `tests/test_z3_verification.rs`
/// - **formal-spec.md**: `NULL_FRAME = -1`, with `VALID_FRAME(f) ↔ f ≥ 0`
pub const NULL_FRAME: i32 = -1;

/// A frame is a single step of game execution.
///
/// Frames are the fundamental unit of time in rollback networking. Each frame
/// represents one discrete step of game simulation. Frame numbers start at 0
/// and increment sequentially.
///
/// The special value [`NULL_FRAME`] (-1) represents "no frame" or "uninitialized".
///
/// # Formal Specification Alignment
/// - **TLA+**: `Frame == {NULL_FRAME} ∪ (0..MAX_FRAME)` in `specs/tla/Rollback.tla`
/// - **Z3**: Frame arithmetic proofs in `tests/test_z3_verification.rs`
/// - **formal-spec.md**: Core type definition with operations `frame_add`, `frame_sub`, `frame_valid`
/// - **Kani**: `kani_frame_*` proofs verify overflow safety and arithmetic correctness
///
/// # Type Safety
///
/// `Frame` is a newtype wrapper around `i32` that provides:
/// - Clear semantic meaning (frames vs arbitrary integers)
/// - Helper methods like [`is_null()`](Frame::is_null) and [`is_valid()`](Frame::is_valid)
/// - Arithmetic operations for frame calculations
/// - Compile-time prevention of accidentally mixing frames with other integers
///
/// The convenience `+`, `-`, `+=`, and `-=` implementations saturate at the
/// `i32` bounds. Remainder returns `0` when the primitive operation is undefined
/// (a zero divisor or `i32::MIN % -1`). Use the checked or `try_*` methods when
/// overflow or an invalid operand must be reported to the caller.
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
    /// The null frame constant, representing "no frame" or "uninitialized".
    ///
    /// This is equivalent to [`NULL_FRAME`] (-1).
    pub const NULL: Self = Self(NULL_FRAME);

    /// Creates a new `Frame` from an `i32` value.
    ///
    /// Note: This does not validate the frame number. Use [`Frame::is_valid()`]
    /// to check if the frame represents a valid (non-negative) frame number.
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

    /// Returns `Some(self)` if the frame is valid, or `None` if it's null or negative.
    ///
    /// This is useful for handling the null/valid frame pattern with Option.
    #[inline]
    #[must_use]
    pub const fn to_option(self) -> Option<Self> {
        if self.is_valid() {
            Some(self)
        } else {
            None
        }
    }

    /// Creates a Frame from an Option, using NULL for None.
    #[inline]
    #[must_use]
    pub const fn from_option(opt: Option<Self>) -> Self {
        match opt {
            Some(f) => f,
            None => Self::NULL,
        }
    }

    // === Checked Arithmetic Methods ===
    //
    // Design Philosophy: Graceful error handling over panics.
    //
    // These methods are the PREFERRED way to perform Frame arithmetic in production code.
    // They allow the library to handle edge cases gracefully rather than panicking.
    //
    // Guidelines:
    // - Use `checked_*` when you need to detect and handle overflow explicitly
    // - Use `saturating_*` when clamping to bounds is acceptable behavior
    // - Use `abs_diff` when calculating frame distances (order-independent)
    // - Avoid raw `+` and `-` operators except in tests or where overflow is impossible
    //
    // Note: While `overflow-checks = true` in release catches overflow as panics,
    // the goal is zero panics in production - use these methods proactively.

    /// Adds a value to this frame, returning `None` if overflow occurs.
    ///
    /// This is the preferred method for frame arithmetic when overflow must be handled.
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
    /// This is the preferred method for frame arithmetic when overflow must be handled.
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
    /// Use this when clamping to bounds is acceptable (e.g., frame counters that
    /// should never go negative or exceed maximum).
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
    /// Use this when clamping to bounds is acceptable (e.g., ensuring frame
    /// never goes below zero or `i32::MIN`).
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

    /// Returns the absolute difference between two frames.
    ///
    /// This is useful for calculating frame distances without worrying about
    /// the order of operands.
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
    /// This is useful for indexing into arrays or vectors where a valid
    /// (non-negative) frame is required.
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

    /// Returns the frame as a `usize`, or a `FortressError` if negative.
    ///
    /// This is the Result-returning version of [`as_usize`](Self::as_usize),
    /// useful when you want to use the `?` operator for error propagation.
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

    /// Calculates the buffer index for this frame using modular arithmetic.
    ///
    /// This is a common pattern for ring buffer indexing where you need to map
    /// a frame number to a buffer slot. Returns `None` if the frame is negative
    /// or if `buffer_size` is zero.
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

    /// Calculates the buffer index for this frame, returning an error for invalid frames.
    ///
    /// This is the Result-returning version of [`buffer_index()`][Self::buffer_index].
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

    /// Adds a value to this frame, returning an error if overflow occurs.
    ///
    /// This is the Result-returning version of [`checked_add`](Self::checked_add),
    /// useful when you want to use the `?` operator for error propagation.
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

    /// Subtracts a value from this frame, returning an error if overflow occurs.
    ///
    /// This is the Result-returning version of [`checked_sub`](Self::checked_sub),
    /// useful when you want to use the `?` operator for error propagation.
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

    /// Returns the next frame, or an error if overflow would occur.
    ///
    /// This is equivalent to `try_add(1)`.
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

    /// Returns the previous frame, or an error if overflow would occur.
    ///
    /// This is equivalent to `try_sub(1)`.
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
    /// This is equivalent to `saturating_add(1)`.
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
    /// This is equivalent to `saturating_sub(1)`.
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
    /// This is useful for converting array indices or sizes to frames safely.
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

    /// Creates a `Frame` from a `usize`, returning an error if it exceeds `i32::MAX`.
    ///
    /// This is the Result-returning version of [`from_usize`](Self::from_usize),
    /// useful when you want to use the `?` operator for error propagation.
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

    /// Returns `true` if `self` is within `window` frames of `reference`.
    ///
    /// This checks if the absolute difference between `self` and `reference`
    /// is less than or equal to `window`.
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

// Arithmetic operations. These legacy convenience operators are total: they
// saturate at the numeric bounds rather than inheriting primitive-integer
// overflow panics. Callers that need to detect overflow should use `try_add`,
// `try_sub`, or the corresponding `checked_*` methods.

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
        // `checked_rem` rejects both zero and `i32::MIN % -1`. The operator
        // cannot return an error, so use a deterministic neutral fallback.
        self.0.checked_rem(rhs).unwrap_or(0)
    }
}

// Conversion traits for backwards compatibility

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

/// Converts a `usize` to a `Frame`.
///
/// # ⚠️ Discouraged
///
/// **Soft-deprecated**: This conversion saturates values larger than
/// `i32::MAX`. For conversion with overflow detection, use
/// [`Frame::from_usize()`] or [`Frame::try_from_usize()`] instead.
///
/// This impl cannot use `#[deprecated]` because Rust doesn't support that attribute
/// on trait impl blocks — no compiler warning will be emitted. Consider using the
/// safer alternatives listed above.
impl From<usize> for Frame {
    #[inline]
    fn from(value: usize) -> Self {
        match i32::try_from(value) {
            Ok(value) => Self(value),
            Err(_) => Self(i32::MAX),
        }
    }
}

// Comparison with i32 for convenience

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

/// A unique identifier for a player or spectator in a session.
///
/// Player handles are the primary way to reference participants in a Fortress Rollback
/// session. Each player or spectator is assigned a unique handle when added to the session.
///
/// # Handle Ranges
///
/// - **Players**: Handles `0` through `num_players - 1` are reserved for active players
/// - **Spectators**: Handles `num_players` and above are used for spectators
///
/// # Type Safety
///
/// `PlayerHandle` is a newtype wrapper around `usize` that provides:
/// - Clear semantic meaning (player identifiers vs arbitrary integers)
/// - Helper methods like [`is_spectator_for()`](PlayerHandle::is_spectator_for)
/// - Compile-time prevention of accidentally mixing handles with other integers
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
    /// Creates a new `PlayerHandle` from a `usize` value.
    ///
    /// Note: This does not validate the handle against a specific session.
    /// Use [`is_valid_player_for()`](Self::is_valid_player_for) or
    /// [`is_spectator_for()`](Self::is_spectator_for) to check validity.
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

    /// Returns `true` if this handle refers to a valid player (not spectator)
    /// for a session with the given number of players.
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

    /// Returns `true` if this handle refers to a spectator
    /// for a session with the given number of players.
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

// Conversion traits for backwards compatibility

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

// #############
// #   ENUMS   #
// #############

/// Desync detection by comparing checksums between peers.
///
/// Defaults to [`DesyncDetection::On`] with an interval of 60 (once per second at 60hz).
/// This provides reasonable detection frequency while being bandwidth-friendly.
/// For faster detection, you can decrease the interval; for bandwidth-constrained
/// scenarios, you can increase the interval or disable detection entirely.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DesyncDetection {
    /// Desync detection is turned on with a specified interval rate given by the user.
    ///
    /// The interval controls how often checksums are compared. An interval of 1 means
    /// every frame, 10 means every 10th frame (6 times per second at 60hz), etc.
    On {
        /// Interval rate for checksum comparison. At 60hz, an interval of 1 means
        /// checksums are compared every frame, 10 means 6 times per second, etc.
        interval: u32,
    },
    /// Desync detection is turned off.
    ///
    /// **Warning:** Disabling desync detection means state divergence between peers
    /// will go undetected, potentially causing confusing gameplay bugs.
    Off,
}

impl Default for DesyncDetection {
    /// Returns [`DesyncDetection::On`] with `interval: 60` (once per second at 60hz).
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

/// Defines the three types of players that Fortress Rollback considers:
/// - local players, who play on the local device,
/// - remote players, who play on other devices and
/// - spectators, who are remote players that do not contribute to the game input.
///
/// Both [`PlayerType::Remote`] and [`PlayerType::Spectator`] have a socket address associated with them.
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
    /// This player spectates on a remote device identified by the socket address. They do not contribute to the game input.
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

/// A session is always in one of these states. You can query the current state of a session via [`current_state`].
///
/// [`current_state`]: crate::P2PSession::current_state
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionState {
    /// When synchronizing, the session attempts to establish a connection to the remote clients.
    Synchronizing,
    /// When running, the session has synchronized and is ready to take and transmit player input.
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

/// [`InputStatus`] will always be given together with player inputs when requested to advance the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputStatus {
    /// The input of this player for this frame is an actual received input.
    Confirmed,
    /// The input of this player for this frame is predicted.
    Predicted,
    /// The player has disconnected at or prior to this frame, so this input is a dummy.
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

/// Stack-allocated vector type for player inputs.
///
/// This type uses [`SmallVec`] to avoid heap allocations for the common case of
/// 2-4 players. Games with more than 4 players will spill to the heap automatically.
///
/// # Performance
///
/// For games with 1-4 players, input vectors are stack-allocated, avoiding the
/// overhead of heap allocation and deallocation on every frame. This provides
/// measurable performance improvements in the hot path of `advance_frame()`.
///
/// # Usage
///
/// `InputVec` is used in [`FortressRequest::AdvanceFrame`] and can be iterated
/// like a regular slice:
///
/// ```ignore
/// let FortressRequest::AdvanceFrame { inputs } = request else { return };
/// for (input, status) in inputs.iter() {
///     // Process each player's input
/// }
/// ```
///
/// # Migration from `Vec`
///
/// `InputVec` implements `Deref<Target = [(T::Input, InputStatus)]>`, so most code
/// using `.iter()`, `.len()`, indexing, or other slice methods will work unchanged.
/// If you need a `Vec`, use `.to_vec()`.
pub type InputVec<I> = SmallVec<[(I, InputStatus); 4]>;

/// Stack-allocated vector for player handles.
///
/// This type uses [`SmallVec`] to avoid heap allocations for the common case of
/// up to 8 players. Games with more than 8 players will "spill" to the heap automatically,
/// meaning the data moves from the stack to a heap allocation. This spilling is transparent
/// and the API remains the same — it just incurs the performance cost of heap allocation.
///
/// # Performance
///
/// For games with 1-8 players, handle vectors are stack-allocated, avoiding the
/// overhead of heap allocation and deallocation. This provides measurable performance
/// improvements when querying player handles frequently.
///
/// # Usage
///
/// `HandleVec` is returned by methods like [`P2PSession::local_player_handles()`]:
///
/// ```ignore
/// let handles = session.local_player_handles();
/// for handle in handles {
///     // Process each player handle
/// }
/// ```
///
/// # Migration from `Vec`
///
/// `HandleVec` implements `Deref<Target = [PlayerHandle]>`, so most code
/// using `.iter()`, `.len()`, indexing, or other slice methods will work unchanged.
/// If you need a `Vec`, use `.to_vec()`.
///
/// [`P2PSession::local_player_handles()`]: crate::P2PSession::local_player_handles
pub type HandleVec = SmallVec<[PlayerHandle; 8]>;

/// Stack-allocated vector for frame advance [`FortressRequest`]s.
///
/// Uses [`SmallVec`] with inline capacity of 4 to avoid heap allocations for
/// the common case (1 save + 1 advance = 2 requests per frame). During
/// rollbacks, the count can grow to `2 * max_prediction + 2` (typically ~18),
/// at which point it spills to the heap automatically.
///
/// # Performance
///
/// For the overwhelmingly common non-rollback path, request vectors are
/// fully stack-allocated. Rollback is already an expensive operation
/// (loading state + resimulating N frames), so the marginal cost of a
/// heap allocation during rollback is negligible.
///
/// # Usage
///
/// `RequestVec` is returned by session `advance_frame()` methods and can be
/// iterated like a regular slice:
///
/// ```ignore
/// let requests: RequestVec<MyConfig> = session.advance_frame()?;
/// for request in requests {
///     // Handle each request (save, load, advance)
/// }
/// ```
///
/// # Migration from `Vec`
///
/// `RequestVec` implements `Deref<Target = [FortressRequest<T>]>`, so most
/// code using `.iter()`, `.len()`, indexing, or other slice methods will work
/// unchanged. If you need a `Vec`, use `.to_vec()`. The [`handle_requests!`]
/// macro works unchanged because it uses `for request in $requests`, and
/// `SmallVec` implements `IntoIterator`.
///
/// [`handle_requests!`]: crate::handle_requests
pub type RequestVec<T> = SmallVec<[FortressRequest<T>; 4]>;

/// Why a remote endpoint cannot join this deterministic session.
///
/// Values are oriented from the endpoint that emits the event: `ours` is the
/// local configuration and `theirs` is the received configuration.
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
    /// ([`InputQueueConfig::queue_length`]). Input rings are sized from the
    /// local length, so a peer with a longer queue could legally run a delay
    /// that overflows them (#912).
    QueueLength {
        /// The local input-queue length.
        ours: u32,
        /// The remote input-queue length.
        theirs: u32,
    },
    /// The player peers configured different pending-output limits
    /// ([`ProtocolConfig::pending_output_limit`]). A receiver acknowledges an
    /// input batch at once only when it shows half of the receiver's own limit
    /// unacknowledged, so a sender whose limit is under half its peer's could
    /// lose round-trip budget to a deferred acknowledgement and disconnect
    /// sooner (#1044).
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
    /// The explicit fields matched but their canonical configuration digests did not.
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

/// Notifications that you can receive from the session. Handling them is up to the user.
///
/// # Handling Events
///
/// Events inform you about session state changes. Match on all variants to handle each case:
///
/// ```ignore
/// match event {
///     FortressEvent::Synchronized { addr } => { /* handle */ }
///     FortressEvent::Disconnected { addr } => { /* handle */ }
///     // ... handle all other variants
/// }
/// ```
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum FortressEvent<T>
where
    T: Config,
{
    /// The session made progress in synchronizing. After `total` roundtrips, the session are synchronized.
    Synchronizing {
        /// The address of the endpoint.
        addr: T::Address,
        /// Total number of required successful synchronization steps.
        total: u32,
        /// Current number of successful synchronization steps.
        count: u32,
        /// Total sync requests sent (includes retries due to packet loss).
        /// Higher values indicate network issues during synchronization.
        total_requests_sent: u32,
        /// Milliseconds elapsed since synchronization started.
        /// Useful for detecting slow sync due to high latency or packet loss.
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
    /// The session has not received packets from the remote client for some time and will disconnect the remote in `disconnect_timeout` ms.
    NetworkInterrupted {
        /// The address of the endpoint.
        addr: T::Address,
        /// The client will be disconnected in this amount of ms.
        disconnect_timeout: u128,
    },
    /// Sent only after a [`FortressEvent::NetworkInterrupted`] event, if communication with that player has resumed.
    NetworkResumed {
        /// The address of the endpoint.
        addr: T::Address,
    },
    /// Sent out if Fortress Rollback recommends skipping a few frames to let clients catch up. If you receive this, consider waiting `skip_frames` number of frames.
    WaitRecommendation {
        /// Amount of frames recommended to be skipped in order to let other clients catch up.
        skip_frames: u32,
    },
    /// Sent whenever Fortress Rollback locally detected a discrepancy between local and remote checksums
    DesyncDetected {
        /// Frame of the checksums
        frame: Frame,
        /// local checksum for the given frame
        local_checksum: u128,
        /// remote checksum for the given frame
        remote_checksum: u128,
        /// remote address of the endpoint.
        addr: T::Address,
    },
    /// Synchronization has timed out. This is only emitted if a sync timeout was configured
    /// via [`SyncConfig`]. The session will continue trying to sync, but the user may choose
    /// to abort and disconnect.
    SyncTimeout {
        /// The address of the endpoint that timed out.
        addr: T::Address,
        /// Milliseconds elapsed since synchronization started.
        elapsed_ms: u128,
    },
    /// A replay checksum mismatch was detected during validation playback.
    /// This indicates a non-determinism bug: the same inputs produced different
    /// game states between the original recording and the current replay.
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
    /// Recommends adjusting the input delay based on observed network
    /// conditions. A session has one delay for all its local players.
    ///
    /// **No built-in emitter currently produces this event.** The variant
    /// exists so that applications and future library features (such as a
    /// frame-advantage heuristic) may construct and dispatch recommendations
    /// through the standard event channel. Application code may consume this
    /// event by calling [`P2PSession::set_input_delay`] in response.
    ///
    /// [`P2PSession::set_input_delay`]: crate::P2PSession::set_input_delay
    InputDelayRecommendation {
        /// The local player whose inputs prompted the recommendation.
        player_handle: PlayerHandle,
        /// The current input delay (in frames) at the time of emission.
        current_delay: usize,
        /// The suggested input delay (in frames).
        suggested_delay: usize,
    },
    /// A peer was removed from the session and the session continues with the
    /// remaining peers (graceful drop). Emitted in two situations:
    ///
    /// 1. Auto-removed because the disconnect timeout fired AND
    ///    [`crate::DisconnectBehavior::ContinueWithout`] was configured.
    /// 2. Removed explicitly via [`crate::P2PSession::remove_player`]. The
    ///    explicit form opts in to graceful-drop semantics regardless of the
    ///    configured `DisconnectBehavior`.
    ///
    /// In both cases this event is emitted only after the coordinated survivor
    /// certificate commits. The dropped peer's input queue is then frozen at
    /// the certified cut and repeats that input forever for remaining peers'
    /// simulation. A failed or timed-out certificate emits no `PeerDropped`.
    ///
    /// # Coexistence with [`Self::Disconnected`]
    ///
    /// `FortressEvent::Disconnected` is **also** emitted for the same peer in
    /// the same `events()` batch, immediately after `PeerDropped`. Legacy
    /// applications that consume `Disconnected` continue to work unchanged;
    /// graceful-drop-aware applications should match on `PeerDropped` (or on
    /// both) to take graceful-drop-specific actions such as marking the
    /// player as AI-controlled or showing a "left the game" UI.
    PeerDropped {
        /// Handle of the removed player.
        handle: PlayerHandle,
        /// Address of the removed player.
        addr: T::Address,
    },
    /// A peer is requesting to hot-join the session by filling a reserved or
    /// previously-dropped player slot `handle`. Informational: the host serves
    /// a state snapshot automatically; applications may observe this to log or
    /// gate joins.
    #[cfg(feature = "hot-join")]
    JoinRequested {
        /// Handle of the slot the peer wants to fill.
        handle: PlayerHandle,
        /// Address of the joining peer.
        addr: T::Address,
    },
    /// A peer finished hot-joining: it loaded the snapshot and resumed
    /// contributing inputs for slot `handle`. The session is `Running` again.
    #[cfg(feature = "hot-join")]
    PeerJoined {
        /// Handle the joined peer now occupies.
        handle: PlayerHandle,
        /// Address of the joined peer.
        addr: T::Address,
    },
    /// The remote endpoint advertised a session configuration that cannot
    /// participate in this deterministic session. The endpoint stops
    /// synchronization permanently but continues answering sync requests so
    /// both peers can diagnose the mismatch.
    ///
    /// On a slot that is reserved for a hot-joiner, only that joiner is
    /// refused: the session plays on, and a corrected joiner can still get in.
    IncompatibleSession {
        /// The address of the incompatible endpoint.
        addr: T::Address,
        /// The first mismatching field in stable protocol order.
        reason: IncompatibleSessionReason,
    },
}

impl<T: Config> FortressEvent<T> {
    /// The [`EventKind`] category of this event, independent of its payload.
    ///
    /// Useful for counting, filtering, or labeling events without matching on
    /// every variant's payload fields.
    ///
    /// [`EventKind`]: crate::metrics::EventKind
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
            Self::SyncTimeout { .. } => EventKind::SyncTimeout,
            Self::IncompatibleSession { .. } => EventKind::IncompatibleSession,
            Self::ReplayDesync { .. } => EventKind::ReplayDesync,
            Self::SpectatorDivergence { .. } => EventKind::SpectatorDivergence,
            Self::InputDelayRecommendation { .. } => EventKind::InputDelayRecommendation,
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
            Self::InputDelayRecommendation {
                player_handle,
                current_delay,
                suggested_delay,
            } => write!(
                f,
                "InputDelayRecommendation(player={}, current={}, suggested={})",
                player_handle, current_delay, suggested_delay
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

/// Requests that you can receive from the session. Handling them is mandatory.
///
/// # ⚠️ CRITICAL: Request Ordering
///
/// **Requests MUST be fulfilled in the exact order they are returned.** The session
/// returns requests in a specific sequence that ensures correct simulation:
///
/// ```text
/// ┌──────────────────────────────────────────────────────────────┐
/// │                    Request Flow                               │
/// ├──────────────────────────────────────────────────────────────┤
/// │ 1. SaveGameState  ─► Save current state before advancing     │
/// │         ↓                                                     │
/// │ 2. LoadGameState  ─► (During rollback) Load earlier state    │
/// │         ↓                                                     │
/// │ 3. AdvanceFrame   ─► Apply inputs and advance simulation     │
/// └──────────────────────────────────────────────────────────────┘
/// ```
///
/// # Why Order Matters
///
/// - **`SaveGameState` before `AdvanceFrame`**: Ensures the state can be rolled
///   back if a misprediction is detected later.
/// - **`LoadGameState` resets simulation**: When rollback occurs, loading
///   restores an earlier known-correct state.
/// - **`AdvanceFrame` uses loaded state**: After a load, advance applies
///   corrected inputs to the restored state.
///
/// # Consequences of Wrong Ordering
///
/// Processing requests out of order will cause:
/// - **Desyncs**: Wrong state saved/loaded, causing peers to diverge
/// - **Incorrect simulation**: Inputs applied to wrong state
/// - **Assertion failures**: Internal invariants violated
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
    /// You should save the current gamestate in the `cell` provided to you. The given `frame` is a sanity check: The gamestate you save should be from that frame.
    SaveGameState {
        /// Use `cell.save(...)` to save your state.
        cell: GameStateCell<T::State>,
        /// The given `frame` is a sanity check: The gamestate you save should be from that frame.
        frame: Frame,
    },
    /// You should load the gamestate in the `cell` provided to you. The given `frame` is a sanity check: The gamestate you load should be from that frame.
    LoadGameState {
        /// Use `cell.load()` to load your state.
        cell: GameStateCell<T::State>,
        /// The given `frame` is a sanity check: The gamestate you load is from that frame.
        frame: Frame,
    },
    /// You should advance the gamestate with the `inputs` provided to you.
    /// Disconnected players are indicated by having [`NULL_FRAME`] instead of the correct current frame in their input.
    AdvanceFrame {
        /// Contains inputs and input status for each player.
        ///
        /// This uses [`InputVec`] (a [`SmallVec`]) instead of [`Vec`] for better performance.
        /// For 1-4 players, inputs are stack-allocated (no heap allocation).
        /// The collection implements `Deref<Target = [T]>`, so `.iter()` and indexing work normally.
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

/// Macro to simplify handling [`FortressRequest`] variants in a game loop.
///
/// This macro eliminates the boilerplate of matching on request variants, providing
/// a concise way to handle save, load, and advance operations.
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
/// # Order Preservation
///
/// Requests are processed in iteration order, which matches the order returned by
/// [`P2PSession::advance_frame`]. This order is critical for correctness — do not
/// sort, filter, or reorder the requests.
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
/// # Exhaustive Matching
///
/// `FortressRequest` is exhaustively matchable (not `#[non_exhaustive]`), so this
/// macro handles all variants. If a new variant is added in a future version,
/// the compiler will notify you at compile time.
///
/// # Fallible Handlers
///
/// This macro discards closure return values and cannot stop on an error. Use
/// [`try_handle_requests!`](crate::try_handle_requests) when a missing saved
/// state or checksum failure must abort the request loop.
///
/// [`P2PSession::advance_frame`]: crate::P2PSession::advance_frame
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

/// Fallible variant of [`handle_requests!`](crate::handle_requests).
///
/// Each closure returns a `Result`; the first `Err` aborts the request loop and
/// returns from the enclosing function via `?`. Use this for canonical game
/// loops where a missing `LoadGameState` save or a checksum serialization
/// failure must never be silently ignored.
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

// #############
// #  TRAITS   #
// #############

//  special thanks to james7132 for the idea of a config trait that bundles all generics

/// Compile time parameterization for sessions.
///
/// This trait bundles the generic types needed for a session. Implement this on
/// a marker struct to configure your session types.
///
/// # Thread Safety
///
/// When the `sync-send` feature is enabled, `Config` requires `Send + Sync`
/// and its associated types gain additional `Send + Sync` bounds. Without the
/// feature, these bounds are absent, allowing single-threaded or `!Send` usage
/// (e.g., WASM).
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
/// # Common Patterns
///
/// - **UDP Games**: Use `std::net::SocketAddr` for `Address`
/// - **WebRTC/Browser**: Use a custom address type from your WebRTC library
/// - **Local Testing**: Any `Clone + PartialEq + Eq + Ord + Hash + Debug` type works
#[cfg(all(feature = "sync-send", not(feature = "hot-join")))]
pub trait Config: 'static + Send + Sync {
    /// The input type for a session. This is the only game-related data
    /// transmitted over the network.
    ///
    /// The implementation of [Default] is used for representing "no input" for
    /// a player, including when a player is disconnected.
    ///
    /// Network sessions require this type to serialize to at least one byte,
    /// every value must serialize to the same byte length under Fortress
    /// Rollback's codec, and each local or remote aggregate input frame must
    /// fit the protocol receive decode cap. Prefer structs of fixed-width
    /// numeric and boolean fields; avoid variable-length enums, strings,
    /// vectors, maps, or other payloads whose encoded size can change from
    /// frame to frame.
    type Input: Copy + Clone + PartialEq + Eq + Default + Serialize + DeserializeOwned + Send + Sync;

    /// The save state type for the session.
    type State: Clone + Send + Sync;

    /// The address type which identifies the remote clients
    type Address: Clone + PartialEq + Eq + PartialOrd + Ord + Hash + Send + Sync + Debug;
}

/// Compile time parameterization for sessions.
#[cfg(all(feature = "sync-send", feature = "hot-join"))]
pub trait Config: 'static + Send + Sync {
    /// The input type for a session. This is the only game-related data
    /// transmitted over the network.
    ///
    /// The implementation of [Default] is used for representing "no input" for
    /// a player, including when a player is disconnected.
    ///
    /// Network sessions require this type to serialize to at least one byte,
    /// every value must serialize to the same byte length under Fortress
    /// Rollback's codec, and each local or remote aggregate input frame must
    /// fit the protocol receive decode cap. Prefer structs of fixed-width
    /// numeric and boolean fields; avoid variable-length enums, strings,
    /// vectors, maps, or other payloads whose encoded size can change from
    /// frame to frame.
    type Input: Copy + Clone + PartialEq + Eq + Default + Serialize + DeserializeOwned + Send + Sync;

    /// The save state type for the session.
    ///
    /// `Clone` is required so a hot-join host can capture a snapshot of its
    /// saved state to serve to a joiner, and `Serialize + DeserializeOwned` so
    /// that snapshot can be sent to and reconstructed by the joiner (see
    /// [`SessionBuilder::start_hot_join_session`](crate::SessionBuilder::start_hot_join_session)).
    type State: Clone + Send + Sync + Serialize + DeserializeOwned;

    /// The address type which identifies the remote clients
    type Address: Clone + PartialEq + Eq + PartialOrd + Ord + Hash + Send + Sync + Debug;
}

/// Custom socket trait for Fortress Rollback.
///
/// However you wish to send and receive messages, it should be implemented through these two methods.
/// Messages should be sent in an UDP-like fashion, unordered and unreliable.
/// Fortress Rollback has an internal protocol on top of this to make sure all important information is sent and received.
/// A successful [`send_to`](Self::send_to) call is best effort: an adapter may
/// drop or delay a message locally, including when a QUIC sender stack applies
/// congestion control. The protocol's redundant unacknowledged-input window is
/// designed to tolerate those omissions; adapters must not turn this method
/// into a blocking delivery guarantee.
///
/// One session update may call [`send_to`](Self::send_to) several times for
/// input, acknowledgement, and control traffic. An asynchronous adapter must
/// return promptly and either admit a bounded burst or apply an explicit
/// freshness-preserving batch/drop policy. Waiting for a socket-wide outbound
/// buffer to become empty after every message creates stop-and-wait behavior
/// and can make the adapter's service rate lower than Fortress's offered rate.
///
/// # Allocation contract
///
/// [`NonBlockingSocket::receive_all_messages`] returns an owned batch, so custom
/// socket implementations must keep that batch bounded. Do not grow the returned
/// [`Vec`] from untrusted wire lengths without a protocol-level cap, and prefer
/// fallible reservation when buffering packets internally. If an implementation
/// has more packets ready than its configured cap, it should return a bounded
/// prefix and keep or drop the remainder according to that transport's normal
/// backpressure policy rather than risking allocator abort. Built-in UDP,
/// Tokio UDP, and chaos sockets cap each receive poll at 256 raw attempts
/// and 256 decoded messages.
///
/// When converting received peer bytes into [`Message`], use
/// [`crate::codec::decode_message`]. It validates every `Message`
/// length prefix against the remaining packet before allocating; generic
/// bincode decoding does not.
#[cfg(feature = "sync-send")]
pub trait NonBlockingSocket<A>: Send + Sync
where
    A: Clone + PartialEq + Eq + Hash + Send + Sync,
{
    /// Takes a [`Message`] and sends it to the given address.
    fn send_to(&mut self, msg: &Message, addr: &A);

    /// This method should return all messages received since the last time this method was called.
    /// The pairs `(A, Message)` indicate from which address each packet was received.
    ///
    /// Allocation contract: this existing trait shape drains into a `Vec`. Current
    /// session code treats that as the socket-adapter boundary and performs
    /// additional internal staging fallibly where practical. A future trait
    /// redesign should add bounded draining so socket adapters can stream packets
    /// without building an unbounded collection first.
    fn receive_all_messages(&mut self) -> Vec<(A, Message)>;

    /// Returns this adapter's cumulative transport counters.
    ///
    /// The default implementation reports all zeros so existing adapters keep
    /// compiling. Built-in adapters override it and expose actual accepted
    /// sends, send failures, raw receives, decode rejections, and receive-cap
    /// saturation through [`SessionMetrics::socket`](crate::SessionMetrics::socket).
    /// Overriding this method is advisory: counters must remain bounded and must
    /// not perform I/O.
    fn socket_metrics(&self) -> SocketMetrics {
        SocketMetrics::default()
    }
}

/// Compile time parameterization for sessions.
#[cfg(all(not(feature = "sync-send"), not(feature = "hot-join")))]
pub trait Config: 'static {
    /// The input type for a session. This is the only game-related data
    /// transmitted over the network.
    ///
    /// The implementation of [Default] is used for representing "no input" for
    /// a player, including when a player is disconnected.
    ///
    /// Network sessions require this type to serialize to at least one byte,
    /// every value must serialize to the same byte length under Fortress
    /// Rollback's codec, and each local or remote aggregate input frame must
    /// fit the protocol receive decode cap. Prefer structs of fixed-width
    /// numeric and boolean fields; avoid variable-length enums, strings,
    /// vectors, maps, or other payloads whose encoded size can change from
    /// frame to frame.
    type Input: Copy + Clone + PartialEq + Eq + Default + Serialize + DeserializeOwned;

    /// The save state type for the session.
    type State;

    /// The address type which identifies the remote clients
    type Address: Clone + PartialEq + Eq + PartialOrd + Ord + Hash + Debug;
}

/// Compile time parameterization for sessions.
#[cfg(all(not(feature = "sync-send"), feature = "hot-join"))]
pub trait Config: 'static {
    /// The input type for a session. This is the only game-related data
    /// transmitted over the network.
    ///
    /// The implementation of [Default] is used for representing "no input" for
    /// a player, including when a player is disconnected.
    ///
    /// Network sessions require this type to serialize to at least one byte,
    /// every value must serialize to the same byte length under Fortress
    /// Rollback's codec, and each local or remote aggregate input frame must
    /// fit the protocol receive decode cap. Prefer structs of fixed-width
    /// numeric and boolean fields; avoid variable-length enums, strings,
    /// vectors, maps, or other payloads whose encoded size can change from
    /// frame to frame.
    type Input: Copy + Clone + PartialEq + Eq + Default + Serialize + DeserializeOwned;

    /// The save state type for the session.
    ///
    /// `Clone` is required so a hot-join host can capture a snapshot of its
    /// saved state to serve to a joiner, and `Serialize + DeserializeOwned` so
    /// that snapshot can be sent to and reconstructed by the joiner (see
    /// [`SessionBuilder::start_hot_join_session`](crate::SessionBuilder::start_hot_join_session)).
    type State: Clone + Serialize + DeserializeOwned;

    /// The address type which identifies the remote clients
    type Address: Clone + PartialEq + Eq + PartialOrd + Ord + Hash + Debug;
}

/// A trait for integrating custom socket implementations with Fortress Rollback.
///
/// However you wish to send and receive messages, it should be implemented through these two methods.
/// Messages should be sent in an UDP-like fashion, unordered and unreliable.
/// Fortress Rollback has an internal protocol on top of this to make sure all important information is sent and received.
/// A completed [`send_to`](Self::send_to) call is best effort: an adapter may
/// drop or delay a message locally, including when a QUIC sender stack applies
/// congestion control. The protocol's redundant unacknowledged-input window is
/// designed to tolerate those omissions; adapters must not turn this method
/// into a blocking delivery guarantee.
///
/// One session update may call [`send_to`](Self::send_to) several times for
/// input, acknowledgement, and control traffic. An asynchronous adapter must
/// return promptly and either admit a bounded burst or apply an explicit
/// freshness-preserving batch/drop policy. Waiting for a socket-wide outbound
/// buffer to become empty after every message creates stop-and-wait behavior
/// and can make the adapter's service rate lower than Fortress's offered rate.
///
/// # Allocation contract
///
/// [`NonBlockingSocket::receive_all_messages`] returns an owned batch, so custom
/// socket implementations must keep that batch bounded. Do not grow the returned
/// [`Vec`] from untrusted wire lengths without a protocol-level cap, and prefer
/// fallible reservation when buffering packets internally. If an implementation
/// has more packets ready than its configured cap, it should return a bounded
/// prefix and keep or drop the remainder according to that transport's normal
/// backpressure policy rather than risking allocator abort. Built-in UDP,
/// Tokio UDP, and chaos sockets cap each receive poll at 256 raw attempts
/// and 256 decoded messages.
///
/// When converting received peer bytes into [`Message`], use
/// [`crate::codec::decode_message`]. It validates every `Message`
/// length prefix against the remaining packet before allocating; generic
/// bincode decoding does not.
#[cfg(not(feature = "sync-send"))]
pub trait NonBlockingSocket<A>
where
    A: Clone + PartialEq + Eq + Hash,
{
    /// Takes a [`Message`] and sends it to the given address.
    fn send_to(&mut self, msg: &Message, addr: &A);

    /// This method should return all messages received since the last time this method was called.
    /// The pairs `(A, Message)` indicate from which address each packet was received.
    ///
    /// Allocation contract: this existing trait shape drains into a `Vec`. Current
    /// session code treats that as the socket-adapter boundary and performs
    /// additional internal staging fallibly where practical. A future trait
    /// redesign should add bounded draining so socket adapters can stream packets
    /// without building an unbounded collection first.
    fn receive_all_messages(&mut self) -> Vec<(A, Message)>;

    /// Returns this adapter's cumulative transport counters.
    ///
    /// The default implementation reports all zeros so existing adapters keep
    /// compiling. Built-in adapters override it and expose actual accepted
    /// sends, send failures, raw receives, decode rejections, and receive-cap
    /// saturation through [`SessionMetrics::socket`](crate::SessionMetrics::socket).
    /// Overriding this method is advisory: counters must remain bounded and must
    /// not perform I/O.
    fn socket_metrics(&self) -> SocketMetrics {
        SocketMetrics::default()
    }
}

// ###################
// # UNIT TESTS      #
// ###################

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;

// ###################
// # KANI PROOFS     #
// ###################

/// Kani proofs for Frame arithmetic safety (SAFE-6 from formal-spec.md).
///
/// These proofs verify:
/// - Frame addition does not overflow in typical usage
/// - Frame subtraction produces correct results
/// - Frame comparisons are consistent
/// - NULL_FRAME (-1) is handled correctly
///
/// Note: Requires Kani verifier. Install with:
///   cargo install --locked kani-verifier
///   cargo kani setup
///
/// Run proofs with:
///   cargo kani --tests
#[cfg(kani)]
// cargo-mutants parses cfg-disabled code. The always-false cfg_attr is a
// syntax-only skip marker so Nextest mutation runs do not claim Kani proofs as
// missed; Kani remains their executable verification owner.
#[cfg_attr(any(), mutants::skip)]
mod kani_proofs;
