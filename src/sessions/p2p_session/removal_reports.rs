//! One player's word removes nobody (#1283).
//!
//! Every input packet says which players its sender counts as removed. A real removal needs the
//! votes of a majority, so more than one player reports it, or this session took part in it. A
//! report that comes from one player only is therefore a suspicion: it holds the confirmed frame
//! for a moment, in case the certificate is still on its way. If the named player is still heard
//! after that, the report counts for nothing. "False reports of a removal" in
//! `docs/specs/coordinated-removal.md` has the rule and why it is safe.

use super::{P2PSession, PlayerHandle};
use crate::network::protocol::UdpProtocol;
use crate::report_violation;
use crate::sessions::config::DisconnectBehavior;
use crate::telemetry::{ViolationKind, ViolationSeverity};
use crate::{Config, PlayerType};
use smallvec::SmallVec;
use std::time::Duration;

/// How long a lone report holds the confirmed frame. The certificate takes the same way as the
/// report and is sent again on every poll, so it is here by then.
const SUSPECT_FOR: Duration = Duration::from_millis(200);

impl<T: Config> P2PSession<T> {
    /// Under [`DisconnectBehavior::Halt`] every removal ends the match, so any report counts.
    pub(super) fn hold_removal_reports(&mut self) {
        let hold = self.disconnect_behavior == DisconnectBehavior::ContinueWithout;
        for endpoint in self.player_reg.remotes.values_mut() {
            endpoint.hold_removal_reports(hold);
        }
    }

    /// Accepts, holds or refutes each report of a removal that the endpoints hold.
    pub(super) fn judge_removal_reports(&mut self) {
        self.judge_held_reports();
        self.correct_removal_frames();
    }

    /// An agreed cut is final, so no peer can stand for an earlier frame. Runs again right before the
    /// session takes the frames over, because a join that is given up in between closes its slot again.
    pub(super) fn correct_removal_frames(&mut self) {
        // Not only the removals that this session took part in: a player that joined got the others
        // with the game state.
        for player in &self.coordinated_drop.certified_dropped {
            let agreed = self.local_connect_status.get(player.as_usize());
            let Some(agreed) = agreed.filter(|status| status.disconnected) else {
                continue;
            };
            for endpoint in self.player_reg.remotes.values_mut() {
                endpoint.correct_removal_frame(*player, agreed.last_frame);
            }
        }
    }

    fn judge_held_reports(&mut self) {
        // alloc-bound: at most one entry per player and remote endpoint.
        let mut players: SmallVec<[PlayerHandle; 4]> = (self.player_reg.remotes.values())
            .flat_map(|endpoint| endpoint.removal_reports().keys().copied())
            .collect();
        if players.is_empty() {
            return;
        }
        players.sort_unstable();
        players.dedup();
        let epoch = self.coordinated_drop_membership_epoch();
        for player in players {
            let reopens = self.slot_is_reserved_or_reopens(player, &epoch);
            if reopens || self.removal_is_credible(player) {
                for endpoint in self.player_reg.remotes.values_mut() {
                    endpoint.accept_removal_report(player, reopens);
                }
            } else {
                self.refute_removal(player);
            }
        }
    }

    /// Then a few members may know more than this session.
    fn slot_is_reserved_or_reopens(&self, player: PlayerHandle, epoch: &[u16]) -> bool {
        let mut remotes = self.player_reg.remotes.values();
        let endpoint = remotes.find(|endpoint| endpoint.handle_slice().contains(&player));
        endpoint.is_some_and(|endpoint| {
            let voter = endpoint.handle_slice().iter().min();
            voter
                .and_then(|voter| u16::try_from(voter.as_usize()).ok())
                .is_some_and(|voter| !epoch.contains(&voter))
        })
    }

    /// Whether the removal of `player` may be real although this session holds no certificate.
    fn removal_is_credible(&self, player: PlayerHandle) -> bool {
        if self.player_reg.is_local_player(player) {
            return false;
        }
        let removed_here = (self.local_connect_status.get(player.as_usize()))
            .is_none_or(|status| status.disconnected);
        let reports_it = |endpoint: &&UdpProtocol<T>| {
            endpoint.is_running()
                && !endpoint.handle_slice().contains(&player)
                && (endpoint.removal_reports().contains_key(&player)
                    || endpoint.peer_connect_status(player).disconnected)
        };
        let witnesses = (self.player_reg.remotes.values())
            .filter(reports_it)
            .count();
        removed_here || witnesses >= 2
    }

    /// Disbelieves the lone report about `player`, if `player` is still heard some time after it.
    fn refute_removal(&mut self, player: PlayerHandle) {
        let Some(received) = self.local_connect_status.get(player.as_usize()) else {
            return;
        };
        let received = received.last_frame;
        let heard = match self.player_reg.handles.get(&player) {
            Some(PlayerType::Local) => None,
            Some(PlayerType::Remote(addr)) => match self.player_reg.remotes.get(addr) {
                Some(it) if it.is_running() && !it.has_reported_disconnect() => {
                    Some(it.last_heard())
                },
                _ => return,
            },
            Some(PlayerType::Spectator(_)) | None => return,
        };
        for endpoint in self.player_reg.remotes.values_mut() {
            let Some(report) = endpoint.removal_reports().get(&player) else {
                continue;
            };
            let alive = heard
                .is_none_or(|heard| heard.saturating_duration_since(report.since) >= SUSPECT_FOR);
            if !report.refuted && !alive {
                continue;
            }
            if endpoint.refute_removal_report(player, received) {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Ignoring that {:?} reports player {} removed: nobody else does, and that \
                     player is still heard",
                    endpoint.peer_addr(),
                    player
                );
            }
            self.confirmed_frame_cache = None;
        }
    }
}

#[cfg(test)]
#[path = "removal_reports/tests.rs"]
mod tests;
