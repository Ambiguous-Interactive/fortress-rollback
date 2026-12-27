//! Players pass on the inputs that another player is missing (#1256).
//!
//! A player can keep its inputs from one other player on a link that stays alive. Then nobody can
//! confirm a frame, no timeout fires, and the victim looks guilty. So a player that misses inputs
//! which others report asks them for a copy, and for the reports that came with the inputs.
//!
//! Nobody is blamed or removed. "Withheld inputs" in `docs/specs/protocol-review.md` has the rule,
//! what it cannot do, and its cost.

use super::{P2PSession, PlayerHandle, SessionState};
use crate::network::messages::{ConnectionStatus, Input, InputRequest, RelayedInput};
use crate::network::protocol::UdpProtocol;
use crate::{Config, Frame};
use smallvec::SmallVec;
use std::collections::BTreeMap;
use std::time::Duration;
use web_time::Instant;

/// How long inputs are late, on top of a round trip, before a player asks for copies. Loss alone
/// rarely takes this long, because each packet repeats what is missing.
const ASK_AFTER: Duration = Duration::from_millis(100);
/// With three machines nobody can confirm a copy, so it has to do after this time. Longer than the
/// retry interval of the author itself. With more machines, two must always agree.
const TRUST_ONE_AFTER: Duration = Duration::from_millis(250);
/// Once a copy was needed, the next one does as soon as the author itself has been silent this long.
const SILENT_AFTER: Duration = Duration::from_millis(50);
/// How long a player keeps asking at once after it last needed a copy.
const REMEMBER: Duration = Duration::from_secs(10);
/// The author answers pings itself, so its round trip may be a lie.
const LONGEST_ROUND_TRIP: Duration = Duration::from_millis(500);
/// The input bytes of one answer.
const MAX_BYTES: usize = 1024;

/// What this session misses from one other machine.
#[derive(Default)]
struct Missing {
    /// The machine's inputs, measured against what the others report.
    inputs: Late,
    /// The machine's own reports, measured against what this session holds.
    reports: Late,
    inputs_needed_at: Option<Instant>,
    reports_needed_at: Option<Instant>,
    asked_at: Option<Instant>,
    /// The newest answer of each machine, by its first player.
    offers: BTreeMap<PlayerHandle, Input>,
}

/// Since when something is late, and the frame that would end it. A few frames now and then do not end
/// it, so a player cannot hide behind them.
#[derive(Clone, Copy, Default)]
struct Late(Option<(Instant, Frame)>);

impl Late {
    /// How long the frames up to `have` lag behind those up to `want`, as of the peer's last packet.
    fn by(&mut self, heard: Instant, now: Instant, have: Frame, want: Frame) -> Duration {
        if self.0.is_none_or(|(_, until)| have >= until) {
            self.0 = (have < want).then_some((now, want));
        }
        self.0.map_or(Duration::ZERO, |(since, _)| {
            heard.saturating_duration_since(since)
        })
    }
}

/// A yes or no for the author's inputs, and one for its reports.
#[derive(Clone, Copy, Default)]
struct Trust {
    input: bool,
    reports: bool,
}

#[derive(Default)]
pub(super) struct InputRelay(BTreeMap<PlayerHandle, Missing>);

/// The copy that most machines sent, if two agree or one is enough. In a tie the first wins.
fn chosen<'a>(copies: &[&'a [u8]], one_is_enough: bool) -> Option<&'a [u8]> {
    let mut best = None;
    let mut votes = usize::from(!one_is_enough);
    for copy in copies {
        let same = copies.iter().filter(|other| *other == copy).count();
        if same > votes {
            votes = same;
            best = Some(*copy);
        }
    }
    best
}

/// The newest frame that two machines saw reported, or one if that is enough.
fn supported(mut reports: SmallVec<[Frame; 4]>, one_is_enough: bool) -> Option<Frame> {
    reports.sort_unstable_by(|a, b| b.cmp(a));
    reports.get(usize::from(!one_is_enough)).copied()
}

impl<T: Config> P2PSession<T> {
    /// Answers the players that miss inputs, and gets the ones that this session misses. Runs after
    /// the receive and before the endpoints emit their events.
    pub(super) fn drive_input_relay(&mut self) {
        // Two machines: there is nobody else to ask.
        if self.player_reg.remotes.len() < 2 || self.state != SessionState::Running {
            return;
        }
        self.answer_input_requests();
        self.recover_withheld_inputs();
    }

    fn answer_input_requests(&mut self) {
        let mut asked = SmallVec::<[(PlayerHandle, InputRequest); 4]>::new();
        for endpoint in self.player_reg.remotes.values_mut() {
            if let Some(&peer) = endpoint.handles().first() {
                asked.extend(
                    endpoint
                        .take_input_requests()
                        .map(|request| (peer, request)),
                );
            }
        }
        for (peer, request) in asked {
            let Some(answer) = self.relayed_input(peer, request) else {
                continue;
            };
            if let Some(endpoint) = self.endpoint_of_mut(peer) {
                endpoint.send_relayed_input(answer);
            }
        }
    }

    fn endpoint_of_mut(&mut self, player: PlayerHandle) -> Option<&mut UdpProtocol<T>> {
        let mut remotes = self.player_reg.remotes.values_mut();
        remotes.find(|endpoint| endpoint.handle_slice().contains(&player))
    }

    /// What this session holds of the requested player's machine.
    fn relayed_input(&self, asker: PlayerHandle, request: InputRequest) -> Option<RelayedInput> {
        let player = PlayerHandle::new(usize::from(request.player));
        let author = self.fold_endpoints().find(|endpoint| {
            endpoint.handle_slice().contains(&player) && !endpoint.handle_slice().contains(&asker)
        })?;
        let status = self.local_connect_status.get(player.as_usize())?;
        if status.disconnected {
            return None;
        }
        // An honest player misses no more than the window, so a request cannot ask for a long search.
        let history = i32::try_from(self.rollback_window.saturating_mul(2)).unwrap_or(i32::MAX);
        let oldest = Frame::new(status.last_frame.as_i32().saturating_sub(history));
        // The asker may not know the first frame that the author sent.
        let from = if request.frame.is_null() {
            author.first_input()?
        } else {
            request.frame.max(oldest)
        };
        let mut input = Input {
            peer_connect_status: (0..self.num_players)
                .map(|slot| author.peer_connect_status(PlayerHandle::new(slot)))
                .collect(),
            start_frame: from,
            blank_reference: true,
            ..Input::default()
        };
        for frame in from.as_i32()..=status.last_frame.as_i32() {
            let before = input.bytes.len();
            let complete = author.handle_slice().iter().all(|&player| {
                let held = self.sync_layer.confirmed_input(player, Frame::new(frame));
                held.is_ok_and(|held| {
                    crate::network::codec::encode_append(&held.input, &mut input.bytes).is_ok()
                })
            });
            if !complete || (before > 0 && input.bytes.len() > MAX_BYTES) {
                input.bytes.truncate(before);
                break;
            }
        }
        Some(RelayedInput {
            player: request.player,
            input,
        })
    }

    fn recover_withheld_inputs(&mut self) {
        // A removal fills in the last inputs itself, and a join has its own rules.
        #[cfg(feature = "hot-join")]
        let busy = self.hot_join.npeer.is_some()
            || !self.hot_join.joining.is_empty()
            || self.hot_join.pending_reactivation.is_some();
        #[cfg(not(feature = "hot-join"))]
        let busy = false;
        if busy || self.coordinated_drop_is_running() {
            self.input_relay.0.clear();
            return;
        }
        let now = self.now();
        let mut relay = std::mem::take(&mut self.input_relay);
        for endpoint in self.player_reg.remotes.values_mut() {
            let Some(&from) = endpoint.handles().first() else {
                continue;
            };
            for RelayedInput { player, input } in endpoint.take_relayed_inputs() {
                let author = PlayerHandle::new(usize::from(player));
                if let Some(missing) = relay.0.get_mut(&author) {
                    if author != from && missing.asked_at.is_some() {
                        missing.offers.insert(from, input);
                    }
                }
            }
        }
        let authors: SmallVec<[PlayerHandle; 16]> = self
            .player_reg
            .remotes
            .values()
            .filter_map(|endpoint| endpoint.handle_slice().first().copied())
            .collect();
        for author in authors {
            let missing = relay.0.entry(author).or_default();
            if self.recover_from(author, missing, now).is_none() {
                *missing = Missing::default();
            }
        }
        self.input_relay = relay;
    }

    /// `None` if nothing can be missing from this machine, or if its removal is near.
    fn recover_from(
        &mut self,
        author: PlayerHandle,
        missing: &mut Missing,
        now: Instant,
    ) -> Option<()> {
        let endpoint = self
            .fold_endpoints()
            .find(|endpoint| endpoint.handle_slice().contains(&author))?;
        // A silent author may be gone. Its removal agrees on its last inputs.
        if !endpoint.is_heard_steadily(now) {
            return None;
        }
        let received = self.local_connect_status.get(author.as_usize())?.last_frame;
        let mut others = 0_usize;
        let mut newest = Frame::NULL;
        for other in self.fold_endpoints() {
            if other.handle_slice().contains(&author) {
                continue;
            }
            let status = other.peer_connect_status(author);
            if status.disconnected {
                return None;
            }
            others += 1;
            newest = newest.max(status.last_frame);
        }
        // A player may invent inputs that the author has not made yet. So only those count that this
        // session waits for.
        let wanted = newest.min(self.sync_layer.current_frame());
        let connected = |status: &ConnectionStatus| !status.disconnected;
        let held = (self.local_connect_status.iter())
            .filter(|status| connected(status))
            .map(|status| status.last_frame)
            .min()?;
        let reported = (self.local_connect_status.iter().enumerate())
            .filter(|(_, status)| connected(status))
            .map(|(slot, _)| endpoint.peer_connect_status(PlayerHandle::new(slot)))
            .filter(connected)
            .map(|status| status.last_frame)
            .min()?;
        // Nor does a frame get confirmed before every machine reports the same removals.
        let knows_removals = (self.local_connect_status.iter().enumerate())
            .filter(|(_, status)| status.disconnected)
            .all(|(slot, _)| {
                endpoint
                    .peer_connect_status(PlayerHandle::new(slot))
                    .disconnected
            });
        let reported = if knows_removals {
            reported
        } else {
            Frame::NULL
        };

        // A silent link holds nothing back: only packets without the inputs show that. A report
        // answers this session's input, so it takes a round trip.
        let round_trip = endpoint.round_trip_time().min(LONGEST_ROUND_TRIP);
        let heard = endpoint.last_heard();
        let inputs = missing.inputs.by(heard, now, received, wanted);
        let reports = missing.reports.by(heard, now, reported, held);
        let inputs = inputs.saturating_sub(round_trip);
        let reports = reports.saturating_sub(round_trip);
        let last_input = endpoint.last_new_input();
        let last_report = endpoint.last_new_report();
        let silent_for = |last: Option<Instant>, limit| {
            last.is_none_or(|at| now.saturating_duration_since(at) >= limit)
        };
        let again = |needed_at: Option<Instant>, last| {
            needed_at.is_some_and(|at| now.saturating_duration_since(at) < REMEMBER)
                && silent_for(last, SILENT_AFTER)
        };
        let again = Trust {
            input: again(missing.inputs_needed_at, last_input),
            reports: again(missing.reports_needed_at, last_report),
        };
        let needed = Trust {
            input: again.input || inputs >= ASK_AFTER,
            reports: again.reports || reports >= ASK_AFTER,
        };
        if !needed.input && !needed.reports {
            return Some(());
        }
        // Two machines must agree, if there are two.
        let trust = Trust {
            input: others < 2 && (again.input || inputs >= TRUST_ONE_AFTER),
            reports: others < 2 && (again.reports || reports.max(inputs) >= TRUST_ONE_AFTER),
        };
        let accepted = self.accept_offers(author, &missing.offers, wanted, needed, trust);
        // A short gap is loss. It lets a copy in, but does not renew the hurry.
        if accepted.input && silent_for(last_input, ASK_AFTER) {
            missing.inputs_needed_at = Some(now);
        }
        if accepted.reports && silent_for(last_report, ASK_AFTER) {
            missing.reports_needed_at = Some(now);
        }

        let request = InputRequest {
            player: u16::try_from(author.as_usize()).ok()?,
            frame: self
                .endpoint_of_mut(author)?
                .next_input_frame()
                .unwrap_or(Frame::NULL),
        };
        let interval = self.endpoint_of_mut(author)?.floor_request_interval();
        if missing
            .asked_at
            .is_none_or(|at| now.saturating_duration_since(at) >= interval)
        {
            missing.asked_at = Some(now);
            #[cfg(feature = "hot-join")]
            let hot_join = &self.hot_join;
            for other in self.player_reg.remotes.values_mut() {
                #[cfg(feature = "hot-join")]
                if hot_join.endpoint_is_reserved(other) {
                    continue;
                }
                if other.is_running() && !other.handle_slice().contains(&author) {
                    other.send_input_request(request);
                }
            }
        }
        Some(())
    }

    /// Takes over what the other machines agree on. Returns what was missing.
    fn accept_offers(
        &mut self,
        author: PlayerHandle,
        offers: &BTreeMap<PlayerHandle, Input>,
        wanted: Frame,
        needed: Trust,
        one_is_enough: Trust,
    ) -> Trust {
        let reports: SmallVec<[Option<Frame>; 8]> = (0..self.num_players)
            .map(|slot| {
                let of_slot = offers
                    .values()
                    .filter_map(|offer| offer.peer_connect_status.get(slot))
                    .filter(|status| !status.disconnected)
                    .map(|status| status.last_frame)
                    .collect();
                supported(of_slot, one_is_enough.reports)
            })
            .collect();
        // A copy may complete a removal that this session agreed to, but never cause one.
        let votes = if one_is_enough.reports { 1 } else { 2 };
        let removals: SmallVec<[(PlayerHandle, ConnectionStatus); 4]> =
            (self.local_connect_status.iter().enumerate())
                .filter(|(slot, agreed)| {
                    let same = |offer: &&Input| {
                        offer
                            .peer_connect_status
                            .get(*slot)
                            .is_some_and(|it| it.disconnected && it.last_frame == agreed.last_frame)
                    };
                    agreed.disconnected && offers.values().filter(same).count() >= votes
                })
                .map(|(slot, agreed)| (PlayerHandle::new(slot), *agreed))
                .collect();
        let own = self.player_reg.local_player_handles_iter().next();
        let mut accepted = Trust::default();
        let Some(endpoint) = self.endpoint_of_mut(author) else {
            return accepted;
        };
        if needed.reports {
            accepted.reports = endpoint.accept_relayed_reports(&reports);
            for (player, agreed) in removals {
                accepted.reports |= endpoint.accept_relayed_removal(player, agreed);
            }
            if let Some(Some(received)) = own.and_then(|own| reports.get(own.as_usize())) {
                endpoint.accept_relayed_ack(*received);
            }
        }
        if !needed.input {
            return accepted;
        }
        loop {
            let width = endpoint.input_frame_width();
            let next = endpoint.next_input_frame();
            let copies: SmallVec<[(Frame, &[u8]); 4]> = offers
                .values()
                .filter_map(|offer| {
                    // A machine that asks for the first input does not know its frame.
                    let next = next.unwrap_or(offer.start_frame);
                    let skip =
                        usize::try_from(next.as_i32().checked_sub(offer.start_frame.as_i32())?);
                    let from = skip.ok()?.checked_mul(width)?;
                    let copy = offer.bytes.get(from..from.checked_add(width)?)?;
                    Some((next, copy))
                })
                .collect();
            let Some(&(frame, _)) = copies.first() else {
                return accepted;
            };
            let same_frame: SmallVec<[&[u8]; 4]> = copies
                .iter()
                .filter(|(of, _)| *of == frame)
                .map(|(_, copy)| *copy)
                .collect();
            let Some(input) = chosen(&same_frame, one_is_enough.input) else {
                return accepted;
            };
            if frame > wanted || !endpoint.accept_relayed_input(frame, input) {
                return accepted;
            }
            accepted.input = true;
        }
    }
}

#[cfg(test)]
#[path = "input_relay/tests.rs"]
mod tests;
