//! The socket of a player that withholds something from others, and of its helper (#1256).

use super::{BadHelper, SimInput, Withheld, WithholdOptions};
use crate::common::sim_net::SimSocket;
use crate::common::stubs::StubInput;
use fortress_rollback::{Message, NonBlockingSocket};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

pub(super) struct WithholdSocket {
    inner: SimSocket<Message>,
    options: WithholdOptions,
    /// This is the bad helper, not the liar.
    is_helper: bool,
    addrs: Vec<SocketAddr>,
    current_step: Arc<AtomicU32>,
    /// Each victim's start frame, flags and input bytes from its last honest packet.
    kept: BTreeMap<SocketAddr, InputPacket>,
    /// For [`Withheld::AllButOneStepIn`].
    next_step: u32,
}

impl WithholdSocket {
    /// The socket of `peer`, which is the liar or its bad helper.
    pub(super) fn new(
        inner: SimSocket<Message>,
        options: WithholdOptions,
        peer: usize,
        addrs: Vec<SocketAddr>,
        current_step: Arc<AtomicU32>,
    ) -> Self {
        Self {
            inner,
            is_helper: options.liar != peer,
            options,
            addrs,
            current_step,
            kept: BTreeMap::new(),
            next_step: 0,
        }
    }
}

/// An encoded `Input`, split so that its inputs can be exchanged.
#[derive(Clone)]
struct InputPacket {
    header: [u8; 9],
    start_frame: [u8; 4],
    ack_frame: [u8; 4],
    flags: u8,
    reports: Vec<u8>,
    inputs: Vec<u8>,
}

impl InputPacket {
    const INPUT: u8 = 2;
    const INPUT_REQUEST: u8 = 23;
    const RELAYED_INPUT: u8 = 24;

    fn split(message: &Message) -> Option<Self> {
        let bytes = fortress_rollback::codec::encode(message).expect("a message encodes");
        (bytes[8] == Self::INPUT).then(|| Self::parse(&bytes))
    }

    fn parse(bytes: &[u8]) -> Self {
        let flags = bytes[17];
        let mut at = 18 + if flags & 2 != 0 { 4 } else { 0 } + if flags & 4 != 0 { 4 } else { 0 };
        // Fewer than 128 players, so the count takes one byte.
        let players = bytes[at];
        at += 1;
        for _ in 0..players {
            at += if bytes[at] == 0x80 { 8 } else { 1 };
        }
        Self {
            header: bytes[..9].try_into().expect("nine bytes"),
            start_frame: bytes[9..13].try_into().expect("four bytes"),
            ack_frame: bytes[13..17].try_into().expect("four bytes"),
            flags,
            reports: bytes[18..at].to_vec(),
            inputs: bytes[at..].to_vec(),
        }
    }

    /// Clears the removed flag of every status, and the fingerprint, which covers the statuses.
    fn hide_removals(&mut self) {
        let extra = (self.flags & 2 != 0) as usize * 4 + (self.flags & 4 != 0) as usize * 4;
        self.reports.drain(..extra);
        self.flags &= 1;
        let mut at = 1;
        while at < self.reports.len() {
            if self.reports[at] == 0x80 {
                self.reports[at + 1] = 0;
                at += 8;
            } else {
                at += 1;
            }
        }
    }

    /// Sets the removed flag of one status, and clears the fingerprint, which covers the statuses.
    fn claim_removed(&mut self, slot: usize) {
        let extra = (self.flags & 2 != 0) as usize * 4 + (self.flags & 4 != 0) as usize * 4;
        self.reports.drain(..extra);
        self.flags &= 1;
        let mut at = 1;
        for _ in 0..slot {
            at += if self.reports[at] == 0x80 { 8 } else { 1 };
        }
        if self.reports[at] == 0x80 {
            self.reports[at + 1] = 1;
        } else {
            self.reports[at] |= 0x40;
        }
    }

    /// Reports that `slot` was removed at `frame`.
    fn claim_removed_at(&mut self, slot: usize, frame: i32) {
        self.claim_removed(slot);
        let width = |head: u8| if head == 0x80 { 8 } else { 1 };
        let mut at = 1;
        for _ in 0..slot {
            at += width(self.reports[at]);
        }
        let mut report = vec![0x80, 1];
        report.extend(frame.to_le_bytes());
        report.extend([0, 0]);
        let end = at + width(self.reports[at]);
        self.reports.splice(at..end, report);
    }

    /// Asks for a copy of `player`'s inputs, from `frames` before this packet on.
    fn ask_for_copy(&self, player: usize, frames: i32) -> Message {
        let mut bytes = self.header.to_vec();
        bytes[8] = Self::INPUT_REQUEST;
        bytes.extend((player as u16).to_le_bytes());
        let from = i32::from_le_bytes(self.start_frame).saturating_sub(frames);
        bytes.extend(from.max(0).to_le_bytes());
        fortress_rollback::codec::decode_message(&bytes)
            .expect("a valid message")
            .0
    }

    fn join(&self) -> Message {
        fortress_rollback::codec::decode_message(&self.bytes())
            .expect("a valid message")
            .0
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = self.header.to_vec();
        bytes.extend(self.start_frame);
        bytes.extend(self.ack_frame);
        bytes.push(self.flags);
        bytes.extend(&self.reports);
        bytes.extend(&self.inputs);
        bytes
    }
}

impl BadHelper {
    /// `None` keeps the message back.
    fn change(self, message: &Message) -> Option<Message> {
        let bytes = fortress_rollback::codec::encode(message).expect("a message encodes");
        match self {
            _ if bytes[8] != InputPacket::RELAYED_INPUT => Some(message.clone()),
            Self::Forges => Some(Self::forge_copy(bytes)),
            Self::Refuses => None,
        }
    }

    /// Changes every input of a relayed packet.
    fn forge_copy(mut bytes: Vec<u8>) -> Message {
        const PLAYER: std::ops::Range<usize> = 9..11;
        let len = bytes.len();
        // After the player, the packet is the same as one with inputs.
        let player: Vec<u8> = bytes.drain(PLAYER).collect();
        let mut packet = InputPacket::parse(&bytes);
        // The length comes first, in one byte or two.
        let first = if packet.inputs[0] < 0x80 { 1 } else { 2 };
        for low_byte in packet.inputs[first..]
            .iter_mut()
            .step_by(StubInput::WIDTH_BYTES as usize)
        {
            *low_byte ^= 1;
        }
        let mut bytes = packet.bytes();
        bytes.splice(PLAYER.start..PLAYER.start, player);
        let (forged, _) = fortress_rollback::codec::decode_message(&bytes).expect("a valid copy");
        assert_eq!(bytes.len(), len);
        forged
    }
}

impl NonBlockingSocket<SocketAddr> for WithholdSocket {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        let to_victim = self
            .options
            .victims
            .iter()
            .any(|&it| self.addrs[it] == *addr);
        if let Some((_, helper)) = self.options.bad_helper.filter(|_| self.is_helper) {
            if !to_victim {
                self.inner.send_to(msg, addr);
            } else if let Some(changed) = helper.change(msg) {
                self.inner.send_to(&changed, addr);
            }
            return;
        }
        let step = self.current_step.load(Ordering::Relaxed);
        let active = (self.options.from_step..self.options.until_step).contains(&step);
        let packet = InputPacket::split(msg).filter(|_| to_victim);
        if let Withheld::AllButOneStepIn(steps) = self.options.what {
            let passes = packet.is_none() && step >= self.next_step;
            if !to_victim || !active || passes {
                self.inner.send_to(msg, addr);
            }
            if to_victim && active && passes {
                self.next_step = step + steps;
            }
            return;
        }
        let Some(mut packet) = packet else {
            self.inner.send_to(msg, addr);
            return;
        };
        // The statuses count from the ack frame, or without one from the start frame.
        let splits = !matches!(self.options.what, Withheld::Inputs | Withheld::Reports)
            || packet.ack_frame != [0xFF; 4];
        if !active || !splits {
            if splits {
                self.kept.insert(*addr, packet);
            }
            self.inner.send_to(msg, addr);
            return;
        }
        match self.options.what {
            Withheld::Reports => {
                let kept = self.kept.entry(*addr).or_insert_with(|| packet.clone());
                if packet.flags & 6 == kept.flags & 6 {
                    // The statuses count from the ack frame, so it stays the same too.
                    packet.ack_frame = kept.ack_frame;
                    packet.reports.clone_from(&kept.reports);
                    self.inner.send_to(&packet.join(), addr);
                }
            },
            Withheld::InputPackets | Withheld::AllButOneStepIn(_) => {},
            Withheld::NothingButAsksForCopies(frames) => {
                self.inner.send_to(msg, addr);
                for player in (0..self.addrs.len()).filter(|it| self.addrs[*it] != *addr) {
                    let ask = packet.ask_for_copy(player, frames);
                    self.inner.send_to(&ask, addr);
                }
            },
            Withheld::Removals => {
                packet.hide_removals();
                self.inner.send_to(&packet.join(), addr);
            },
            Withheld::NothingButClaimsRemoved(slot) => {
                packet.claim_removed(slot);
                self.inner.send_to(&packet.join(), addr);
            },
            Withheld::NothingButClaimsRemovedEarly(slot) => {
                packet.claim_removed_at(slot, 3);
                self.inner.send_to(&packet.join(), addr);
            },
            Withheld::NothingButClaimsAllRemoved => {
                for slot in (0..self.addrs.len()).filter(|slot| *slot != self.options.liar) {
                    packet.claim_removed(slot);
                }
                self.inner.send_to(&packet.join(), addr);
            },
            Withheld::MostInputPackets(steps) => {
                if step % steps == 0 {
                    self.inner.send_to(msg, addr);
                }
            },
            Withheld::Inputs => {
                let kept = self.kept.entry(*addr).or_insert_with(|| packet.clone());
                packet.start_frame = kept.start_frame;
                packet.flags = packet.flags & !1 | kept.flags & 1;
                packet.inputs.clone_from(&kept.inputs);
                self.inner.send_to(&packet.join(), addr);
            },
        }
    }

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        self.inner.receive_all_messages()
    }
}
