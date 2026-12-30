//! The socket of a player that lies during a removal (#1305).

use super::RemovalLieOptions;
use crate::common::sim_net::SimSocket;
use fortress_rollback::__internal::{message_metadata, removal_lies};
use fortress_rollback::{Message, NonBlockingSocket};
use std::net::SocketAddr;

pub(super) struct RemovalLieSocket {
    inner: SimSocket<Message>,
    options: RemovalLieOptions,
    victims: Vec<SocketAddr>,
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
        }
    }
}

impl NonBlockingSocket<SocketAddr> for RemovalLieSocket {
    fn send_to(&mut self, message: &Message, addr: &SocketAddr) {
        if !self.victims.contains(addr) {
            return self.inner.send_to(message, addr);
        }
        if format!("{:?}", message_metadata(message).1) == self.options.lie {
            return;
        }
        let lies = removal_lies(message);
        let mut told = false;
        for (_, lie) in lies.iter().filter(|(name, _)| *name == self.options.lie) {
            self.inner.send_to(lie, addr);
            told = true;
        }
        if self.options.truth_too || !told {
            self.inner.send_to(message, addr);
        }
    }

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        self.inner.receive_all_messages()
    }
}
