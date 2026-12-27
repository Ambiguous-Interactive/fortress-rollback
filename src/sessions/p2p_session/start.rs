//! All players start together (#1252).
//!
//! A session is connected before the others are. If it started then, it would play up to its window and
//! freeze until the last player starts. So it says that it is ready, and starts once everybody is.
//!
//! The wait ends after [`LONGEST_WAIT`] whatever the others do. But a player that never connects to
//! this one still prevents the start.
//! "Handshake and start" in `docs/specs/protocol-review.md` has the measurements.

use super::P2PSession;
use crate::network::protocol::UdpProtocol;
use crate::Config;
use std::time::Duration;
use web_time::Instant;

/// After this time the session starts alone, and freezes at its window if somebody is missing.
const LONGEST_WAIT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default)]
pub(super) enum Start {
    #[default]
    Connecting,
    /// Connected to everybody.
    Ready {
        since: Instant,
        not_before: Instant,
    },
    Done,
}

impl<T: Config> P2PSession<T> {
    /// Called once this session is connected to everybody. Whether the game can start.
    pub(super) fn everybody_is_ready(&mut self) -> bool {
        // A joiner enters a match that has started.
        #[cfg(feature = "hot-join")]
        if self.hot_join.joiner.is_some() {
            self.start = Start::Done;
        }
        if matches!(self.start, Start::Done) {
            return true;
        }
        let now = self.coordinated_drop_now();
        let all = self.all_are_ready(now);
        let (since, not_before) = match self.start {
            Start::Ready { since, not_before } => (since, not_before),
            _ => {
                // The last one to be ready knows it first. The others hear it one trip later.
                let round_trips = self.player_reg.remotes.values();
                let longest = round_trips.map(UdpProtocol::handshake_round_trip).max();
                let trip = longest.unwrap_or_default() / 2;
                let not_before = if all {
                    now.checked_add(trip).unwrap_or(now)
                } else {
                    now
                };
                self.start = Start::Ready {
                    since: now,
                    not_before,
                };
                (now, not_before)
            },
        };
        let mut remotes = self.player_reg.remotes.values();
        let started = remotes.any(UdpProtocol::has_started);
        let waited = now.saturating_duration_since(since) >= LONGEST_WAIT;
        if started || waited || (all && now >= not_before) {
            self.start = Start::Done;
        }
        matches!(self.start, Start::Done)
    }

    /// Nobody waits for a player that fell silent.
    fn all_are_ready(&self, now: Instant) -> bool {
        self.fold_endpoints()
            .all(|endpoint| endpoint.is_ready() || !endpoint.is_heard_steadily(now))
    }

    pub(super) fn drive_start(&mut self) {
        if matches!(self.start, Start::Ready { .. }) {
            self.check_initial_sync();
        }
        let all = match self.start {
            Start::Connecting => return,
            Start::Ready { .. } => self.all_are_ready(self.coordinated_drop_now()),
            Start::Done => true,
        };
        let waits = matches!(self.start, Start::Ready { .. });
        for endpoint in self.player_reg.remotes.values_mut() {
            if endpoint.is_running() && (waits || endpoint.owes_ready_answer()) {
                endpoint.send_ready(all);
            }
        }
    }
}
