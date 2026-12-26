//! Notices that a player sends different inputs to different players (#1260).
//!
//! Two machines share a secret key. Each input packet between them carries 4 bytes over the inputs
//! that its sender received from all *other* machines, up to the frames that its connection
//! statuses name. The receiver works out the same value from what it received itself.
//!
//! The value adds up one keyed hash for each input. So a removed player can be left out, and no
//! frame has to be agreed at which the value restarts. `docs/specs/protocol-review.md` has the
//! reasons and the limits.

use crate::network::messages::ConnectionStatus;
use crate::Frame;

/// What an input packet says about the inputs that its sender received from other machines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Claim {
    /// The sum of the hashes.
    pub sum: u32,
    /// Names the first hashed frame of each player in a reused slot, or zero if there is none. It
    /// tells the players of one slot apart: a packet can arrive after the slot has a new one.
    pub starts: u32,
}

/// SipHash-2-4, a hash whose value nobody can predict without the key
/// (<https://www.aumasson.jp/siphash/siphash.pdf>).
pub(crate) fn sip_hash(key: u128, message: &[u8]) -> u64 {
    let (k0, k1) = (key as u64, (key >> 64) as u64);
    let mut v = [
        k0 ^ 0x736f_6d65_7073_6575,
        k1 ^ 0x646f_7261_6e64_6f6d,
        k0 ^ 0x6c79_6765_6e65_7261,
        k1 ^ 0x7465_6462_7974_6573,
    ];
    let mut blocks = message.chunks_exact(8);
    for block in &mut blocks {
        absorb(&mut v, little_endian(block));
    }
    let length = (message.len() as u64) << 56; // The format keeps the length modulo 256.
    absorb(&mut v, little_endian(blocks.remainder()) | length);
    let [_, _, v2, _] = &mut v;
    *v2 ^= 0xFF;
    for _ in 0..4 {
        round(&mut v);
    }
    let [v0, v1, v2, v3] = v;
    v0 ^ v1 ^ v2 ^ v3
}

fn little_endian(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .rev()
        .fold(0, |value, &byte| value << 8 | u64::from(byte))
}

fn absorb(v: &mut [u64; 4], block: u64) {
    let [_, _, _, v3] = v;
    *v3 ^= block;
    round(v);
    round(v);
    let [v0, _, _, _] = v;
    *v0 ^= block;
}

fn round(v: &mut [u64; 4]) {
    let [v0, v1, v2, v3] = v;
    *v0 = v0.wrapping_add(*v1);
    *v1 = v1.rotate_left(13) ^ *v0;
    *v0 = v0.rotate_left(32);
    *v2 = v2.wrapping_add(*v3);
    *v3 = v3.rotate_left(16) ^ *v2;
    *v0 = v0.wrapping_add(*v3);
    *v3 = v3.rotate_left(21) ^ *v0;
    *v2 = v2.wrapping_add(*v1);
    *v1 = v1.rotate_left(17) ^ *v2;
    *v2 = v2.rotate_left(32);
}

/// The sum of the hashes of one player's inputs, for each recent frame.
struct PlayerSums {
    player: usize,
    /// The first frame since the player joined. Inputs can arrive before the key is known, and are
    /// hashed later.
    first: Frame,
    last: Frame,
    /// Whether the slot had another player before.
    reused: bool,
    /// Which frames up to `last` have a sum in `sums`.
    known: usize,
    /// The sum up to a frame, at the frame modulo the length.
    sums: Vec<u32>,
    /// The newest frame that was compared with the peer.
    compared: Frame,
    /// The frame that the waiting claim names, or `None` if it leaves this player out.
    claimed: Option<Frame>,
    /// Whether [`Learned::offset`] counts this player.
    in_offset: bool,
}

enum Sum {
    Known(u32),
    /// The input has not arrived yet.
    Later,
    /// The frame is too old, or from before the player's slot was reused.
    Gone,
}

impl PlayerSums {
    fn slot(&self, frame: Frame) -> usize {
        usize::try_from(frame.as_i32())
            .ok()
            .and_then(|frame| frame.checked_rem(self.sums.len()))
            .unwrap_or(0)
    }

    /// Whether the learned offset counts this player exactly if the waiting claim does.
    fn is_in_offset(&self) -> bool {
        self.in_offset == self.claimed.is_some()
    }

    /// This player's part of [`Claim::starts`].
    fn start_tag(&self, key: u128) -> u32 {
        if !self.reused {
            return 0;
        }
        let mut message = [0; 8];
        for (to, from) in message.iter_mut().zip(
            self.first
                .as_i32()
                .to_le_bytes()
                .into_iter()
                .chain((self.player as u32).to_le_bytes()),
        ) {
            *to = from;
        }
        sip_hash(!key, &message) as u32
    }

    fn up_to(&self, frame: Frame) -> Sum {
        if frame.is_null() {
            return Sum::Known(0);
        }
        if frame > self.last {
            return Sum::Later;
        }
        let age = self.last.as_i32().abs_diff(frame.as_i32()) as usize;
        match self.sums.get(self.slot(frame)) {
            Some(&sum) if age < self.known => Sum::Known(sum),
            _ => Sum::Gone,
        }
    }

    fn clear(&mut self) {
        self.first = Frame::NULL;
        self.last = Frame::NULL;
        self.known = 0;
        self.compared = Frame::NULL;
    }
}

/// How far the peer's sums are from ours while all inputs agree.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Offset {
    /// Zero whenever both ends began at the same frames.
    Zero,
    /// One end joined late, so the two may have begun at different frames. The first claim sets the
    /// offset, and a lie before it goes unnoticed on this link.
    Learned(Option<Learned>),
}

/// An offset, and the peer's and our starts for which it holds.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Learned {
    offset: u32,
    peer_starts: u32,
    starts: u32,
}

/// One link's side of the comparison. It only observes: nothing here may hold back or end a match.
pub(crate) struct InputFingerprint {
    /// This side's half of the key. Zero if there is none, which turns the comparison off.
    local_secret: u128,
    peer_secret: u128,
    key: Option<u128>,
    /// The players on neither end of this link.
    players: Vec<PlayerSums>,
    offset: Offset,
    /// The oldest claim that is not compared yet. A newer one covers all of its frames, but might
    /// always be ahead of the inputs that arrived here.
    waiting: Option<Claim>,
}

impl InputFingerprint {
    /// `None` if there is no third machine, or no memory for `history` frames.
    pub(crate) fn new(
        players: impl Iterator<Item = usize>,
        history: usize,
        local_secret: u128,
    ) -> Option<Self> {
        let mut tracked = Vec::new(); // alloc-bound: one entry for each player.
        for player in players {
            let mut sums = Vec::new();
            // reserve-in-loop: once per player, when the session is built.
            sums.try_reserve_exact(history).ok()?;
            sums.resize(history, 0); // alloc-bound: `history`, the input queue length.
                                     // reserve-in-loop: the number of players is not known before.
            tracked.try_reserve(1).ok()?;
            tracked.push(PlayerSums {
                player,
                first: Frame::NULL,
                last: Frame::NULL,
                reused: false,
                known: 0,
                sums,
                compared: Frame::NULL,
                claimed: None,
                in_offset: false,
            });
        }
        (!tracked.is_empty()).then_some(Self {
            local_secret,
            peer_secret: 0,
            key: None,
            players: tracked,
            offset: Offset::Zero,
            waiting: None,
        })
    }

    pub(crate) const fn local_secret(&self) -> u128 {
        self.local_secret
    }

    /// Takes the peer's half of the key. Only a reply that echoes our request may set it: another
    /// player could forge a request and make two honest ends disagree.
    pub(crate) fn set_peer_secret(&mut self, secret: u128) {
        self.peer_secret = secret;
    }

    /// Begins again for a new peer on this link, which may join late.
    #[cfg(feature = "hot-join")]
    pub(crate) fn restart(&mut self, local_secret: u128) {
        self.local_secret = local_secret;
        self.peer_secret = 0;
        self.key = None;
        self.expect_late_start();
        for player in &mut self.players {
            player.clear();
        }
    }

    /// One of the two ends may miss inputs from before a join.
    #[cfg(feature = "hot-join")]
    pub(crate) fn expect_late_start(&mut self) {
        self.offset = Offset::Learned(None);
        self.waiting = None;
    }

    /// `player`'s slot has a new occupant.
    #[cfg(feature = "hot-join")]
    pub(crate) fn restart_player(&mut self, player: usize) {
        for tracked in &mut self.players {
            if tracked.player == player {
                tracked.clear();
                tracked.reused = true;
            }
        }
    }

    /// Begins to hash once the handshake has settled the key. Returns the inputs that arrived
    /// before, as a player and its first and last frame: the caller must [`Self::record`] them now,
    /// in order, because the peer hashes them too.
    pub(crate) fn start(&mut self) -> Vec<(usize, Frame, Frame)> {
        let mut missed = Vec::new(); // alloc-bound: one entry for each player.
        self.key = (self.local_secret != 0 && self.peer_secret != 0)
            .then(|| self.local_secret.wrapping_add(self.peer_secret));
        for player in &mut self.players {
            if self.offset == Offset::Zero && !player.first.is_null() {
                missed.push((player.player, player.first, player.last));
            }
            player.clear();
        }
        missed
    }

    pub(crate) fn stop(&mut self) {
        self.key = None;
    }

    /// Whether `player`'s inputs count on this link.
    pub(crate) fn tracks(&self, player: usize) -> bool {
        self.players.iter().any(|tracked| tracked.player == player)
    }

    /// Adds `player`'s input for `frame`. `message` names the player, the frame and the input.
    pub(crate) fn record(&mut self, player: usize, frame: Frame, message: &[u8]) {
        let key = self.key;
        let Some(tracked) = self
            .players
            .iter_mut()
            .find(|tracked| tracked.player == player)
        else {
            return;
        };
        if !tracked.last.is_null() && tracked.last.checked_add(1) != Some(frame) {
            // Not expected. The peer has the inputs that are missing here, so a comparison could
            // blame an honest player.
            self.stop();
            return;
        }
        if tracked.first.is_null() {
            tracked.first = frame;
        }
        let before = match tracked.up_to(tracked.last) {
            Sum::Known(sum) => sum,
            Sum::Later | Sum::Gone => 0,
        };
        tracked.last = frame;
        let Some(key) = key else {
            return;
        };
        let slot = tracked.slot(frame);
        if let Some(sum) = tracked.sums.get_mut(slot) {
            // Four bytes are enough: without the key a liar can only guess.
            *sum = before.wrapping_add(sip_hash(key, message) as u32);
            tracked.known = tracked.known.saturating_add(1).min(tracked.sums.len());
        }
    }

    /// The value for a packet with these statuses. `None` leaves it out: nobody else plays, or an
    /// input that a status names was not hashed here.
    pub(crate) fn claim(&self, statuses: &[ConnectionStatus]) -> Option<Claim> {
        let key = self.key?;
        let mut claim = Claim { sum: 0, starts: 0 };
        let mut any = false;
        for player in &self.players {
            let status = statuses.get(player.player)?;
            if status.disconnected {
                continue;
            }
            let Sum::Known(sum) = player.up_to(status.last_frame) else {
                return None;
            };
            any |= !status.last_frame.is_null();
            claim.sum = claim.sum.wrapping_add(sum);
            claim.starts = claim.starts.wrapping_add(player.start_tag(key));
        }
        any.then_some(claim)
    }

    /// Keeps the peer's claim until [`Self::compare`] can check it.
    pub(crate) fn receive(&mut self, claim: Claim, statuses: &[ConnectionStatus]) {
        let frame = |player: &PlayerSums| {
            statuses
                .get(player.player)
                .filter(|status| !status.disconnected)
                .map(|status| status.last_frame)
        };
        let newer = |player: &PlayerSums| frame(player).is_some_and(|it| it > player.compared);
        if !self.players.iter().any(newer) {
            return;
        }
        // A claim about other players replaces the old one, which may never be checkable: a
        // removed player's last inputs reach only some.
        let same_players =
            |player: &PlayerSums| frame(player).is_some() == player.claimed.is_some();
        if self.waiting.is_some() && self.players.iter().all(same_players) {
            return;
        }
        for player in &mut self.players {
            player.claimed = frame(player);
        }
        self.waiting = Some(claim);
    }

    /// Checks the waiting claim, if all its inputs have arrived. Returns its newest frame if the
    /// inputs differ. A lasting difference is returned once, and a further one again.
    pub(crate) fn compare(&mut self) -> Option<Frame> {
        let claim = self.waiting?;
        let key = self.key?;
        let (mut total, mut starts) = (0_u32, 0_u32);
        for player in &self.players {
            let Some(frame) = player.claimed else {
                continue;
            };
            match player.up_to(frame) {
                Sum::Known(sum) => {
                    total = total.wrapping_add(sum);
                    starts = starts.wrapping_add(player.start_tag(key));
                },
                Sum::Later => return None,
                Sum::Gone => {
                    self.waiting = None;
                    return None;
                },
            }
        }
        self.waiting = None;
        if self.offset == Offset::Zero && claim.starts != starts {
            // One end has a new player in a slot, and the other does not know it yet.
            return None;
        }
        let mut newest = Frame::NULL;
        for player in &mut self.players {
            if let Some(frame) = player.claimed {
                player.compared = player.compared.max(frame);
                newest = newest.max(frame);
            }
        }
        let now = Learned {
            offset: claim.sum.wrapping_sub(total),
            peer_starts: claim.starts,
            starts,
        };
        let same = match self.offset {
            Offset::Zero => now.offset == 0,
            Offset::Learned(Some(before))
                if (before.peer_starts, before.starts) == (now.peer_starts, now.starts)
                    && self.players.iter().all(PlayerSums::is_in_offset) =>
            {
                before.offset == now.offset
            },
            Offset::Learned(_) => true,
        };
        for player in &mut self.players {
            player.in_offset = player.claimed.is_some();
        }
        if !same || self.offset != Offset::Zero {
            // The difference lasts, so from now on it is the expected one.
            self.offset = Offset::Learned(Some(now));
        }
        (!same).then_some(newest)
    }
}

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;
