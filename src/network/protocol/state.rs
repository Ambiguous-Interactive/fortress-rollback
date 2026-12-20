//! Protocol state machine for UDP communication.
//!
//! This module contains the state machine for the UDP protocol layer.
//!
//! # State Machine Diagram
//!
//! ```text
//! ┌─────────────────────────────────────────────────────────────────────────┐
//! │                     UDP Protocol State Machine                          │
//! │                                                                         │
//! │   ┌──────────────┐     synchronize()     ┌───────────────┐              │
//! │   │ Initializing │ ─────────────────────►│ Synchronizing │              │
//! │   └──────────────┘                       └───────┬───────┘              │
//! │                                                  │                      │
//! │                                    sync complete │                      │
//! │                                  (roundtrips = 0)│                      │
//! │                                                  ▼                      │
//! │                                          ┌─────────────┐                │
//! │                                          │   Running   │◄──┐            │
//! │                                          └──────┬──────┘   │            │
//! │                                                 │          │ resume     │
//! │                               disconnect_timeout│          │            │
//! │                               or disconnect_req │   ┌──────┴──────┐     │
//! │                                                 │   │   Network   │     │
//! │                                                 │   │ Interrupted │     │
//! │                                                 │   └─────────────┘     │
//! │                                                 ▼                       │
//! │                                         ┌──────────────┐                │
//! │                                         │ Disconnected │                │
//! │                                         └───────┬──────┘                │
//! │                                                 │                       │
//! │                                   shutdown_delay│                       │
//! │                                                 ▼                       │
//! │                                          ┌──────────┐                   │
//! │                                          │ Shutdown │                   │
//! │                                          └──────────┘                   │
//! └─────────────────────────────────────────────────────────────────────────┘
//! ```
//!
//! ## State Transitions
//!
//! | From          | To            | Trigger                                    |
//! |---------------|---------------|--------------------------------------------|
//! | Initializing  | Synchronizing | `synchronize()` called                     |
//! | Synchronizing | Running       | All sync roundtrips completed              |
//! | Running       | Disconnected  | Disconnect timeout or peer disconnect req  |
//! | Disconnected  | Shutdown      | Shutdown delay elapsed                     |
//!
//! ## Events Emitted
//!
//! - **Synchronizing**: Progress during sync (total, count, elapsed_ms)
//! - **Synchronized**: Sync complete, entering Running state
//! - **NetworkInterrupted**: No packets received for `disconnect_notify_start`
//! - **NetworkResumed**: Packets received after interruption
//! - **Disconnected**: Connection lost, entering Disconnected state
//! - **SyncTimeout**: Sync took longer than `sync_timeout` (if configured)

/// Internal state machine for the UDP protocol.
///
/// # State Machine
///
/// The protocol progresses through states in a linear fashion:
///
/// ```text
/// Initializing ──► Synchronizing ──► Running ──► Disconnected ──► Shutdown
/// ```
///
/// ## State Descriptions
///
/// - **Initializing**: Protocol created but not yet started. Call `synchronize()` to begin.
/// - **Synchronizing**: Exchanging sync packets with peer to establish connection.
///   Emits `Synchronizing` events to track progress.
/// - **Running**: Normal operation. Exchanges game inputs, quality reports, and checksums.
///   Can emit `NetworkInterrupted` / `NetworkResumed` events.
/// - **Disconnected**: Peer connection lost. Waiting for shutdown delay before cleanup.
/// - **Shutdown**: Terminal state. Protocol is fully stopped, all messages dropped.
///
/// # Note
///
/// This type is re-exported in [`__internal`](crate::__internal) for testing and fuzzing.
/// It is not part of the stable public API.
///
/// # Verification Coverage
/// - Kani proofs check the five-state enum representation.
/// - The `SyncHandshakeV1` TLA+ family models bounded two-peer, two-field configuration-handshake
///   safety and fair-delivery convergence.
/// - `PeerDrop.tla` models the halt-versus-continue peer-drop policy.
///
/// These artifacts are not a runtime trace-refinement proof; protocol and session tests exercise
/// the corresponding production transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProtocolState {
    /// Initial state before any communication.
    ///
    /// In this state, the protocol is waiting for `synchronize()` to be called.
    /// No messages are sent or processed.
    ///
    /// **Transition**: `synchronize()` → `Synchronizing`
    Initializing,

    /// Currently synchronizing with the peer.
    ///
    /// The protocol exchanges `SyncRequest` / `SyncReply` packets to establish
    /// the connection. The number of required roundtrips is configured via
    /// `SyncConfig::num_sync_packets`.
    ///
    /// **Events emitted**:
    /// - `Synchronizing { total, count, elapsed_ms }` — progress updates
    /// - `SyncTimeout { elapsed_ms }` — if sync exceeds configured timeout
    ///
    /// **Transition**: All roundtrips complete → `Running`
    Synchronizing,

    /// Normal operation, exchanging game inputs.
    ///
    /// This is the main operational state where the protocol:
    /// - Sends and receives game inputs
    /// - Exchanges quality reports for frame advantage calculation
    /// - Sends checksum reports for desync detection
    /// - Monitors connection health
    ///
    /// **Events emitted**:
    /// - `NetworkInterrupted { disconnect_timeout }` — no packets for too long
    /// - `NetworkResumed` — packets received after interruption
    /// - `Disconnected` — disconnect timeout exceeded
    ///
    /// **Transition**: Disconnect timeout or peer request → `Disconnected`
    Running,

    /// Peer has disconnected.
    ///
    /// The protocol is waiting for `shutdown_delay` before transitioning to
    /// `Shutdown`. During this time, the protocol may still attempt to send
    /// final messages but will not process incoming messages normally.
    ///
    /// **Transition**: Shutdown delay elapsed → `Shutdown`
    Disconnected,

    /// Protocol has shut down.
    ///
    /// This is the terminal state. All queued messages are dropped and no
    /// further processing occurs. The protocol instance should be discarded.
    ///
    /// **Transition**: None (terminal state)
    Shutdown,
}

impl ProtocolState {
    /// Returns the state name as a static string slice.
    ///
    /// This is useful for error messages and logging.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Initializing => "Initializing",
            Self::Synchronizing => "Synchronizing",
            Self::Running => "Running",
            Self::Disconnected => "Disconnected",
            Self::Shutdown => "Shutdown",
        }
    }
}

impl std::fmt::Display for ProtocolState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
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

// =============================================================================
// Kani Formal Verification Proofs
//
// These proofs verify fundamental properties of the ProtocolState enum using
// exhaustive symbolic verification. Kani explores ALL possible values and states.
//
// ## Verified Invariants
//
// 1. **Discriminant Uniqueness**: Each variant has a distinct discriminant value
// 2. **Exhaustive Matching**: All variants can be matched exhaustively
// 3. **State Index Domain**: The five current variants map to indices 0 through 4
// 4. **Clone Correctness**: Cloning preserves equality
// 5. **PartialEq Reflexivity**: Every state equals itself
//
// ## Unwind Bounds
//
// ProtocolState is a simple unit enum (no data), so no loop unwinding is needed.
// =============================================================================
#[cfg(kani)]
// Syntax-only cargo-mutants skip marker; Kani owns this cfg-disabled proof module.
#[cfg_attr(any(), mutants::skip)]
mod kani_proofs;
