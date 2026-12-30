//! The socket of a player that lies during a removal (#1305).

use super::RemovalLieOptions;
use crate::common::sim_net::SimSocket;
use fortress_rollback::__internal::{forge_vote, message_metadata, removal_lies, TwoCuts};
use fortress_rollback::{Message, NonBlockingSocket};
use std::net::SocketAddr;

pub(super) struct RemovalLieSocket {
    inner: SimSocket<Message>,
    options: RemovalLieOptions,
    victims: Vec<SocketAddr>,
    two_cuts: TwoCuts,
    n_players: u16,
}

/// The lie that needs a memory. The first victim is the misled one.
pub const TWO_CUTS: &str = "two cuts";
/// The same, and the liar also votes in the name of each other player.
pub const TWO_CUTS_FORGED: &str = "two cuts, forged votes";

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
            n_players: u16::try_from(addrs.len()).expect("small"),
        }
    }
}

impl NonBlockingSocket<SocketAddr> for RemovalLieSocket {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        let misled = self.victims.contains(addr);
        let forges = self.options.lie == TWO_CUTS_FORGED;
        if forges || (misled && self.options.lie == TWO_CUTS) {
            let liar = u16::try_from(self.options.liar).expect("small");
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
        if !misled {
            return self.inner.send_to(msg, addr);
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
        let messages = self.inner.receive_all_messages();
        if let Some(&misled) = self.options.victims.first() {
            let misled = u16::try_from(misled).expect("small");
            for (_, message) in &messages {
                self.two_cuts.hear(message, misled);
            }
        }
        messages
    }
}
