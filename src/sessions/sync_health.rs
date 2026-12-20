//! Synchronization health status for peer-to-peer sessions.
//!
//! This module provides the [`SyncHealth`] enum for tracking synchronization
//! status between peers in a P2P rollback networking session.

use crate::Frame;

/// Health status of synchronization with a remote peer.
///
/// This enum represents the current synchronization status between the local
/// session and a remote peer, based on checksum comparison.
///
/// # Important
///
/// This should be the primary API for checking session synchronization status
/// before termination. Using [`P2PSession::confirmed_frame`](crate::P2PSession::confirmed_frame) alone is
/// **not sufficient** to determine safe session termination.
///
/// # Example
///
/// ```ignore
/// // Check sync status before terminating
/// match session.sync_health(peer_handle) {
///     Some(SyncHealth::InSync) => {
///         // Safe to proceed - checksums match
///     }
///     Some(SyncHealth::DesyncDetected { frame, .. }) => {
///         // Desync occurred - game state has diverged
///         panic!("Desync at frame {}", frame);
///     }
///     Some(SyncHealth::Pending) | None => {
///         // Still waiting for checksum data
///     }
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SyncHealth {
    /// All compared checksums have matched so far.
    ///
    /// This indicates that every checksum compared so far matched, so both
    /// peers had identical game state at the last comparison. A confirmed-frame
    /// mismatch is latched and keeps this peer reporting
    /// [`SyncHealth::DesyncDetected`] instead. A confirmed-history rewrite at or
    /// above the mismatched frame clears that latch, so the peer can report
    /// `InSync` again for the recomputed history. Note that this does not
    /// guarantee synchronization at the current frame - only at the last
    /// compared frame.
    InSync,

    /// Waiting for checksum data from peer (no comparison possible yet).
    ///
    /// This typically occurs:
    /// - Early in the session before enough frames have been confirmed
    /// - When desync detection is disabled
    /// - When the peer hasn't sent checksum data yet
    Pending,

    /// Checksums differ at the compared frame — the peers' game state for that
    /// frame does not match.
    ///
    /// Treat this as a **signal to handle gracefully, not a reason to
    /// hard-panic.** `DesyncDetected` is a normal, recoverable library event;
    /// crashing the process on a single one is fragile. In the default
    /// trusted-peer model a mismatch indicates genuine non-determinism — end
    /// the affected session and surface diagnostics. In an untrusted deployment
    /// a *single* mismatch may instead be a malicious or buggy peer emitting one
    /// bad checksum, so weight a *persistent* mismatch with the same peer (see
    /// [`P2PSession::peer_checksum_mismatch_count`]) more heavily than a one-off,
    /// and prefer downgrading trust over auto-ejecting — with only two endpoints
    /// you cannot tell which side is wrong, so ejecting may remove the honest
    /// peer.
    ///
    /// [`P2PSession::peer_checksum_mismatch_count`]: crate::P2PSession::peer_checksum_mismatch_count
    DesyncDetected {
        /// The frame at which the desync was detected.
        frame: Frame,
        /// The checksum computed locally for this frame.
        local_checksum: u128,
        /// The checksum received from the remote peer for this frame.
        remote_checksum: u128,
    },
}

impl std::fmt::Display for SyncHealth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InSync => write!(f, "InSync"),
            Self::Pending => write!(f, "Pending"),
            Self::DesyncDetected {
                frame,
                local_checksum,
                remote_checksum,
            } => write!(
                f,
                "DesyncDetected(frame={}, local={:#x}, remote={:#x})",
                frame.as_i32(),
                local_checksum,
                remote_checksum
            ),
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
mod tests;
