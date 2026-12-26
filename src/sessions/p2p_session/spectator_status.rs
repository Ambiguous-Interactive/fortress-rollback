//! The connect-status a host forwards each confirmed frame to its spectators
//! with (#1097).
//!
//! A spectator labels each frame from the status of the packet that delivered
//! it, and a status names a dropped slot's freeze frame but never the frame
//! it reopened at. A host forwards a frame only once it is confirmed, so it
//! may reopen a slot before it forwards the frames below the activation
//! frame, or see the slot drop again before it forwards the first frames the
//! slot played live. Sent with the host's status at send time, the first
//! would play the forwarded value as `Confirmed`. The second would never show
//! the spectator the slot connected, so it would never follow the reopen.
//!
//! So the host keeps, per slot, the reopens its spectator stream has not yet
//! forwarded past, in activation order, and sends each frame with the status
//! that held for it. Each reopen's live era ends at the drop the next one
//! ended, or at the slot's current status. The endpoint keeps each frame's
//! status for re-sends (`network::protocol::status_runs`).

use smallvec::SmallVec;

use crate::network::messages::ConnectionStatus;
use crate::report_violation;
use crate::telemetry::{ViolationKind, ViolationSeverity};
use crate::{Config, Frame, PlayerHandle};

use super::P2PSession;

/// The most reopens of one slot the spectator stream keeps at once, stored
/// inline. A reopen needs a drop and a hot-join round trip first, and the
/// stream forwards up to the confirmed frame, which the session runs at most
/// its rollback window ahead of, so an honest mesh needs one or two.
pub(super) const SPECTATOR_REOPEN_HISTORY: usize = 4;

/// One slot's reopens, in activation order, that the spectator stream has
/// not yet forwarded past.
pub(super) type SpectatorReopens = SmallVec<[SpectatorReopen; SPECTATOR_REOPEN_HISTORY]>;

/// A hot-join reopen of one slot that the spectator stream has not yet
/// forwarded past.
#[derive(Clone, Copy, Debug)]
pub(super) struct SpectatorReopen {
    /// The first frame the reopened slot plays live.
    activation: Frame,
    /// The slot's status before the reopen: the drop it ended.
    frozen: ConnectionStatus,
    /// The slot's status right after the reopen.
    live: ConnectionStatus,
}

impl SpectatorReopen {
    /// The status `frame`, at or above the activation frame, was played
    /// under, given `end`, the status that ended this reopen's live era.
    ///
    /// - Up to a later drop's freeze: connected, in the reopen's epoch, so a
    ///   spectator follows the reopen before it adopts the drop.
    /// - Otherwise: `end`.
    fn live_status(&self, frame: Frame, end: ConnectionStatus) -> ConnectionStatus {
        // Every drop raises the epoch, so a disconnected `end` is never in the
        // live epoch; the epoch check is a defensive guard.
        if end.disconnected && end.epoch != self.live.epoch && frame <= end.last_frame {
            return ConnectionStatus {
                disconnected: false,
                last_frame: end.last_frame,
                epoch: self.live.epoch,
            };
        }
        end
    }
}

/// The status `frame` was played under, given a slot's pending `reopens` in
/// activation order and its `current` status.
///
/// Below the earliest activation frame: the drop the earliest reopen ended.
/// From a reopen's activation frame: its live status, up to the drop the next
/// reopen ended, or the current status after the latest.
fn status_for_frame(
    reopens: &[SpectatorReopen],
    frame: Frame,
    current: ConnectionStatus,
) -> ConnectionStatus {
    let mut end = current;
    for reopen in reopens.iter().rev() {
        if frame >= reopen.activation {
            return reopen.live_status(frame, end);
        }
        end = reopen.frozen;
    }
    end
}

impl<T: Config> P2PSession<T> {
    /// Reopens `handle`'s local connect status at `activation_frame`, claimed
    /// through `seeded_last_frame`, and records the reopen for the spectator
    /// stream when it ended a drop and a spectator is attached. Returns
    /// `false` if `handle` has no status.
    pub(super) fn reopen_local_connect_status(
        &mut self,
        handle: PlayerHandle,
        activation_frame: Frame,
        seeded_last_frame: Frame,
    ) -> bool {
        let Some(status) = self.local_connect_status.get_mut(handle.as_usize()) else {
            return false;
        };
        // The slot's new occupant is not the peer an earlier request here
        // named (#1125).
        self.coordinated_drop.local_requests.remove(&handle);
        #[cfg(feature = "hot-join")]
        for endpoint in self.player_reg.remotes.values_mut() {
            endpoint.restart_fingerprint_of(handle);
        }
        let frozen = *status;
        Self::arm_status_epoch(status, false);
        status.last_frame = seeded_last_frame;
        let live = *status;
        self.record_spectator_reopen(handle, activation_frame, frozen, live);
        true
    }

    /// Records for the spectator stream that `handle` went from `frozen` to
    /// `live` at `activation_frame`, when that ended a drop and a spectator
    /// is attached.
    pub(super) fn record_spectator_reopen(
        &mut self,
        handle: PlayerHandle,
        activation_frame: Frame,
        frozen: ConnectionStatus,
        live: ConnectionStatus,
    ) {
        // With no spectator the stream never runs, so nothing would forget
        // the record; spectators attach only when the session is built.
        if !frozen.disconnected || self.player_reg.spectators.is_empty() {
            return;
        }
        let Some(reopens) = self.spectator_reopens.get_mut(handle.as_usize()) else {
            return;
        };
        if reopens.len() >= SPECTATOR_REOPEN_HISTORY {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "slot {} reopened at frame {} with {} reopens still owed to the spectator stream; frames below the second of them are sent with the drop it ended",
                handle,
                activation_frame,
                reopens.len()
            );
            reopens.remove(0);
        }
        reopens.push(SpectatorReopen {
            activation: activation_frame,
            frozen,
            live,
        });
    }

    /// Forgets `handle`'s reopen at `activation_frame`: it was reverted, so
    /// the stream forwards the slot's frames under its restored drop.
    pub(super) fn forget_spectator_reopen(
        &mut self,
        handle: PlayerHandle,
        activation_frame: Frame,
    ) {
        let Some(reopens) = self.spectator_reopens.get_mut(handle.as_usize()) else {
            return;
        };
        if let Some(index) = reopens
            .iter()
            .rposition(|reopen| reopen.activation == activation_frame)
        {
            reopens.remove(index);
        }
    }

    /// Fills `spectator_frame_status` with the status each slot held for
    /// `frame`, which the spectator stream forwards next.
    pub(super) fn fill_spectator_frame_status(&mut self, frame: Frame) {
        self.spectator_frame_status
            .clone_from(&self.local_connect_status);
        for (status, reopens) in self
            .spectator_frame_status
            .iter_mut()
            .zip(&self.spectator_reopens)
        {
            if !reopens.is_empty() {
                *status = status_for_frame(reopens, frame, *status);
            }
        }
    }

    /// Forgets every reopen whose activation frame the stream has forwarded.
    /// Later frames of that era take the status that ended it: the spectator
    /// has seen the activation frame connected, or, when the era ended before
    /// it, those frames are frozen either way.
    pub(super) fn forget_forwarded_spectator_reopens(&mut self, forwarded: Frame) {
        for reopens in &mut self.spectator_reopens {
            reopens.retain(|reopen| reopen.activation > forwarded);
        }
    }
}

#[cfg(test)]
mod tests;
