//! The socket of a player that lies during a removal (#1305).

use super::RemovalLieOptions;
use crate::common::sim_net::SimSocket;
use fortress_rollback::__internal::{message_metadata, removal_lies, TwoCuts};
use fortress_rollback::{Message, NonBlockingSocket};
use std::net::SocketAddr;

pub(super) struct RemovalLieSocket {
    inner: SimSocket<Message>,
    options: RemovalLieOptions,
    victims: Vec<SocketAddr>,
    two_cuts: TwoCuts,
}

/// The lie that needs a memory. The first victim is the misled one.
pub const TWO_CUTS: &str = "two cuts";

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
        }
    }
}

impl NonBlockingSocket<SocketAddr> for RemovalLieSocket {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        if !self.victims.contains(addr) {
            return self.inner.send_to(msg, addr);
        }
        if self.options.lie == TWO_CUTS {
            let liar = u16::try_from(self.options.liar).expect("small");
            for told in self.two_cuts.say(msg, liar) {
                self.inner.send_to(&told, addr);
            }
            return;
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
