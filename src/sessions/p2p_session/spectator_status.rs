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
//! So the host keeps, per slot, the latest reopen its spectator stream has
//! not yet forwarded past, and sends each frame with the status that held
//! for it. The endpoint keeps each frame's status for re-sends
//! (`network::protocol::status_runs`).

use crate::network::messages::ConnectionStatus;
use crate::{Config, Frame, PlayerHandle};

use super::P2PSession;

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
    /// The status `frame` was played under, given the slot's `current` status.
    ///
    /// - Below the activation frame: the drop the reopen ended.
    /// - From the activation frame up to a later drop's freeze, when that drop
    ///   came before the stream reached the frame: connected, in the reopen's
    ///   epoch, so a spectator follows the reopen before it adopts the drop.
    /// - Otherwise: `current`.
    fn status_for_frame(&self, frame: Frame, current: ConnectionStatus) -> ConnectionStatus {
        if frame < self.activation {
            return self.frozen;
        }
        if current.disconnected && current.epoch != self.live.epoch && frame <= current.last_frame {
            return ConnectionStatus {
                disconnected: false,
                last_frame: current.last_frame,
                epoch: self.live.epoch,
            };
        }
        current
    }
}

impl<T: Config> P2PSession<T> {
    /// Reopens `handle`'s local connect status at `activation_frame`, claimed
    /// through `seeded_last_frame`, and records the reopen for the spectator
    /// stream when it ended a drop. Returns `false` if `handle` has no status.
    pub(super) fn reopen_local_connect_status(
        &mut self,
        handle: PlayerHandle,
        activation_frame: Frame,
        seeded_last_frame: Frame,
    ) -> bool {
        let Some(status) = self.local_connect_status.get_mut(handle.as_usize()) else {
            return false;
        };
        let frozen = *status;
        Self::arm_status_epoch(status, false);
        status.last_frame = seeded_last_frame;
        let live = *status;
        if frozen.disconnected {
            if let Some(slot) = self.spectator_reopens.get_mut(handle.as_usize()) {
                *slot = Some(SpectatorReopen {
                    activation: activation_frame,
                    frozen,
                    live,
                });
            }
        }
        true
    }

    /// Forgets `handle`'s recorded reopen: it was reverted, so the stream
    /// forwards the slot's frames under its restored drop.
    pub(super) fn forget_spectator_reopen(&mut self, handle: PlayerHandle) {
        if let Some(slot) = self.spectator_reopens.get_mut(handle.as_usize()) {
            *slot = None;
        }
    }

    /// Fills `spectator_frame_status` with the status each slot held for
    /// `frame`, which the spectator stream forwards next.
    pub(super) fn fill_spectator_frame_status(&mut self, frame: Frame) {
        self.spectator_frame_status
            .clone_from(&self.local_connect_status);
        for (status, reopen) in self
            .spectator_frame_status
            .iter_mut()
            .zip(&self.spectator_reopens)
        {
            if let Some(reopen) = reopen {
                *status = reopen.status_for_frame(frame, *status);
            }
        }
    }

    /// Forgets every reopen whose activation frame the stream has forwarded:
    /// later frames take the slot's current status.
    pub(super) fn forget_forwarded_spectator_reopens(&mut self, forwarded: Frame) {
        for slot in &mut self.spectator_reopens {
            if slot.is_some_and(|reopen| reopen.activation <= forwarded) {
                *slot = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(disconnected: bool, last_frame: i32, epoch: u16) -> ConnectionStatus {
        ConnectionStatus {
            disconnected,
            last_frame: Frame::new(last_frame),
            epoch,
        }
    }

    #[test]
    fn a_reopen_dates_each_frame_by_the_activation_and_a_later_drop() {
        let reopen = SpectatorReopen {
            activation: Frame::new(6),
            frozen: status(true, 2, 1),
            live: status(false, 5, 2),
        };
        let connected = status(false, 9, 2);
        assert_eq!(
            reopen.status_for_frame(Frame::new(5), connected),
            reopen.frozen
        );
        assert_eq!(reopen.status_for_frame(Frame::new(6), connected), connected);
        // The slot dropped again at 8 before the stream reached frame 6.
        let dropped = status(true, 8, 3);
        assert_eq!(
            reopen.status_for_frame(Frame::new(5), dropped),
            reopen.frozen
        );
        for frame in [6, 8] {
            assert_eq!(
                reopen.status_for_frame(Frame::new(frame), dropped),
                status(false, 8, 2),
                "frame {frame} was played live"
            );
        }
        assert_eq!(reopen.status_for_frame(Frame::new(9), dropped), dropped);
    }
}
