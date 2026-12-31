//! The socket of a player that lies during a removal (#1305).

use super::RemovalLieOptions;
use crate::common::sim_net::SimSocket;
use fortress_rollback::__internal::{
    forge_vote, is_about_a_removal, message_metadata, removal_lies, with_more_inputs, TwoCuts,
    TwoHistories,
};
use fortress_rollback::{Message, NonBlockingSocket};
use std::cell::Cell;
use std::net::SocketAddr;

pub(super) struct RemovalLieSocket {
    inner: SimSocket<Message>,
    options: RemovalLieOptions,
    victims: Vec<SocketAddr>,
    two_cuts: TwoCuts,
    two_histories: TwoHistories,
    /// How often this player polled since it first spoke of a removal.
    polls: Option<u32>,
    n_players: u16,
}

/// The lie that needs a memory. The first victim is the misled one.
pub const TWO_CUTS: &str = "two cuts";
/// The same, and the liar also votes in the name of each other player.
pub const TWO_CUTS_FORGED: &str = "two cuts, forged votes";
/// Both, and if the liar leads, it chooses a cut up to which nobody else has the inputs. An honest
/// leader does not, so without this there is only one cut.
pub const TWO_CUTS_OWN: &str = "two cuts, own cut";
pub const TWO_CUTS_FORGED_OWN: &str = "two cuts, forged votes, own cut";
/// Another history for the victim, which differs only before the last input.
pub const TWO_HISTORIES: &str = "two histories";
/// The same, and if the liar leads, it chooses a cut up to which nobody else has the inputs.
pub const OWN_CUT: &str = "two histories, own cut";
/// The same, and all but the victim hear of the removal from the liar only [`LATE`] polls later.
pub const OWN_CUT_LATE: &str = "two histories, own cut, late";
/// The victim has decided by then: it waits half a second for inputs, and a quarter for votes.
const LATE: u32 = 60;
/// The honest rule takes the last frame that two have. So the liar tells itself that one other player
/// has this many frames more. Then it chooses the last one that it has itself.
const MORE: i32 = 100;

thread_local! {
    static FALSE_INPUTS_TOLD: Cell<bool> = const { Cell::new(false) };
}

/// Whether a liar handed over false inputs since the last call.
pub fn take_false_inputs_told() -> bool {
    FALSE_INPUTS_TOLD.with(Cell::take)
}

impl RemovalLieSocket {
    pub(super) fn new(
        inner: SimSocket<Message>,
        options: RemovalLieOptions,
        addrs: &[SocketAddr],
    ) -> Self {
        let victims = options.victims.iter().map(|&it| addrs[it]).collect();
        Self {
            inner,
            options,
            victims,
            two_cuts: TwoCuts::default(),
            two_histories: TwoHistories::default(),
            polls: None,
            n_players: u16::try_from(addrs.len()).expect("small"),
        }
    }

    fn chooses_the_cut(&self) -> bool {
        self.options.lie.contains("own cut")
    }

    /// Whose inventory a liar that chooses the cut changes for itself: of the first other survivor that
    /// it does not mislead. The last player is the removed one.
    fn has_more(&self) -> u16 {
        let honest = |it: &usize| *it != self.options.liar && !self.options.victims.contains(it);
        let other = (0..usize::from(self.n_players) - 1).find(honest);
        u16::try_from(other.expect("not all are misled")).expect("small")
    }
}

impl NonBlockingSocket<SocketAddr> for RemovalLieSocket {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        let misled = self.victims.contains(addr);
        let liar = u16::try_from(self.options.liar).expect("small");
        let truth;
        let msg = if self.chooses_the_cut() {
            // It passes on what it really heard.
            truth = with_more_inputs(msg, self.has_more(), -MORE);
            &truth
        } else {
            msg
        };
        let forges = self.options.lie.starts_with(TWO_CUTS_FORGED);
        if forges || (misled && self.options.lie.starts_with(TWO_CUTS)) {
            let told = if misled {
                self.two_cuts.say(msg, liar)
            } else {
                vec![msg.clone()]
            };
            for told in told {
                self.inner.send_to(&told, addr);
                for other in (0..self.n_players).filter(|_| forges) {
                    if let Some(vote) = forge_vote(&told, liar, other) {
                        self.inner.send_to(&vote, addr);
                    }
                }
            }
            return;
        }
        if is_about_a_removal(msg) {
            let polls = *self.polls.get_or_insert(0);
            if !misled && self.options.lie == OWN_CUT_LATE && polls < LATE {
                return;
            }
        }
        if !misled {
            return self.inner.send_to(msg, addr);
        }
        if self.options.lie.starts_with(TWO_HISTORIES) {
            let told = self.two_histories.say(msg, liar);
            FALSE_INPUTS_TOLD.with(|it| it.set(it.get() || self.two_histories.told()));
            return self.inner.send_to(&told, addr);
        }
        if format!("{:?}", message_metadata(msg).1) == self.options.lie {
            return;
        }
        let lies = removal_lies(msg);
        let mut told = false;
        for (_, lie) in lies.iter().filter(|(name, _)| *name == self.options.lie) {
            self.inner.send_to(lie, addr);
            told = true;
        }
        if self.options.truth_too || !told {
            self.inner.send_to(msg, addr);
        }
    }

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        let mut messages = self.inner.receive_all_messages();
        if let Some(polls) = &mut self.polls {
            *polls += 1;
        }
        if let Some(&misled) = self.options.victims.first() {
            let misled = u16::try_from(misled).expect("small");
            for (_, message) in &messages {
                self.two_cuts.hear(message, misled);
            }
        }
        if self.chooses_the_cut() {
            let has_more = self.has_more();
            for (_, message) in &mut messages {
                *message = with_more_inputs(message, has_more, MORE);
            }
        }
        messages
    }
}
