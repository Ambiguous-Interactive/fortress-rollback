//! Whole sessions remove a player together, and one of them may be a script that lies.

use super::*;
use crate::network::messages::DropAbortReason;
use crate::network::protocol::Event;
use std::collections::BTreeMap;

pub(super) const STEP: u64 = 10;
const TIMEOUT: u64 = 2000;
/// More packets than this on their way mean that sessions answer each other without end.
const MANY_PACKETS: usize = 20_000;

pub(super) struct Player {
    pub(super) game: Removal,
    /// When it starts the removal itself.
    pub(super) begins: u64,
    pub(super) dies: u64,
    heard: BTreeMap<u16, u64>,
    /// The inputs of the removed player that it plays on with.
    pub(super) result: Option<Vec<u8>>,
}

pub(super) struct Packet {
    arrives: u64,
    from: u16,
    to: u16,
    body: MessageBody,
}

/// The honest players of one match. The last player crashed.
pub(super) struct Net {
    pub(super) games: BTreeMap<u16, Player>,
    pub(super) players: u16,
    pub(super) now: u64,
    latency: u64,
    /// Nothing gets from the first to the second one between these times.
    pub(super) blocks: Vec<(u16, u16, u64, u64)>,
    flying: Vec<Packet>,
}

impl Player {
    /// The last packets of the crashed player arrive only now.
    pub(super) fn hears_crashed(&mut self, until: u8) {
        let target = PlayerHandle::new(usize::from(self.game.target()));
        let layer = &self.game.session.sync_layer;
        let last = layer.retained_input_range(target).unwrap().unwrap().last;
        for value in 0..=until {
            let frame = Frame::new(i32::from(value));
            if frame > last && !self.stopped() && self.result.is_none() {
                let event = Event::Input {
                    input: PlayerInput::new(frame, value),
                    player: target,
                    peer_connect_status: None,
                };
                let from = addr(self.game.target());
                self.game
                    .session
                    .handle_event(event, Arc::from([target]), from);
            }
        }
    }

    pub(super) fn stopped(&self) -> bool {
        self.game.session.halt_confirmed_ceiling.is_some()
    }

    fn receive(&mut self, from: u16, body: MessageBody) -> Result<(), DropAbortReason> {
        let session = &mut self.game.session;
        match body {
            MessageBody::DropPrepare(it) => session.coordinated_drop_accept_prepare(it, Some(from)),
            MessageBody::DropReport(it) => {
                session.coordinated_drop_accept_report_from(it, Some(from))
            },
            MessageBody::DropBackfill(it) => session.coordinated_drop_accept_backfill(from, it),
            MessageBody::DropCommit(it) => session.coordinated_drop_accept_commit(it, Some(from)),
            MessageBody::DropAbort(it) => {
                session.coordinated_drop_accept_abort(it, Some(from));
                Ok(())
            },
            _ => Ok(()),
        }
    }

    /// What a session does when an endpoint reports that its player is gone.
    fn loses(&mut self, player: u16) {
        self.game.endpoint(player).report_disconnect_for_tests();
        let handle = PlayerHandle::new(usize::from(player));
        let session = &mut self.game.session;
        if session.coordinated_drop.certified_dropped.contains(&handle) {
            return;
        }
        let may_remove = player == session_target(session)
            || (session.coordinated_drop_has_independent_witness(&addr(player))
                && session.automatic_drop_survivor_quorum_met(handle));
        if may_remove {
            // It may be too late for one: then the session stops.
            let _ = session.begin_coordinated_drop_with_origin(handle, true);
        } else {
            let confirmed = session.confirmed_frame_fold();
            session.enter_fail_closed_disconnect_state_at(confirmed);
        }
    }

    fn step(&mut self, id: u16, now: u64) {
        let target = self.game.target();
        for player in 0..target {
            let gone = player != id && now - self.heard[&player] >= TIMEOUT;
            if gone && !self.stopped() && !self.game.endpoint(player).has_reported_disconnect() {
                self.loses(player);
            }
        }
        if self.begins <= now && !self.stopped() {
            self.begins = u64::MAX;
            self.loses(target);
        }
        let session = &mut self.game.session;
        session.poll_coordinated_drop();
        let handle = PlayerHandle::new(usize::from(target));
        let committed = session.coordinated_drop.committed.get(&handle);
        if let (None, Some(fence)) = (&self.result, committed) {
            let frames = (0..=fence.cut.as_i32()).map(Frame::new);
            let input = |frame| session.sync_layer.confirmed_input(handle, frame).unwrap();
            self.result = Some(frames.map(|frame| input(frame).input).collect());
        }
    }
}

fn session_target(session: &Session) -> u16 {
    u16::try_from(session.num_players - 1).unwrap()
}

impl Net {
    /// Each honest player has the inputs of the crashed one up to `held`, and confirmed those up to
    /// `confirmed`.
    pub(super) fn new(players: u16, liar: Option<u16>, held: &[u8], confirmed: &[i32]) -> Self {
        let mut games = BTreeMap::new();
        for id in (0..players - 1).filter(|it| Some(*it) != liar) {
            let mut game = Removal::connected(players, id);
            for other in (0..players).filter(|it| *it != id) {
                game.endpoint(other).set_round_trip_time_for_tests(2 * STEP);
            }
            let last = held[usize::from(id)];
            game.install(0, &(0..=last).collect::<Vec<_>>());
            game.session.local_connect_status[usize::from(players - 1)].last_frame =
                Frame::new(i32::from(last));
            let high_water = &game.session.exposed_confirmed_high_water;
            high_water.store(confirmed[usize::from(id)], Ordering::Relaxed);
            let player = Player {
                game,
                begins: 0,
                dies: u64::MAX,
                heard: (0..players).map(|it| (it, 0)).collect(),
                result: None,
            };
            games.insert(id, player);
        }
        Self {
            games,
            players,
            now: 0,
            latency: STEP,
            blocks: Vec::new(),
            flying: Vec::new(),
        }
    }

    pub(super) fn set_latency(&mut self, latency: u64) {
        self.latency = latency;
        for (&id, player) in &mut self.games {
            for other in (0..self.players).filter(|it| *it != id) {
                let endpoint = player.game.endpoint(other);
                endpoint.set_round_trip_time_for_tests(2 * latency);
            }
        }
    }

    pub(super) fn send(&mut self, from: u16, to: u16, body: MessageBody) {
        let now = self.now;
        let blocked =
            |it: &(u16, u16, u64, u64)| (it.0, it.1) == (from, to) && (it.2..it.3).contains(&now);
        if !self.blocks.iter().any(blocked) {
            self.flying.push(Packet {
                arrives: now + self.latency,
                from,
                to,
                body,
            });
        }
    }

    pub(super) fn step(&mut self) {
        self.now += STEP;
        let now = self.now;
        for player in self.games.values_mut() {
            player.game.wait(ms(STEP));
        }
        let (here, later) = std::mem::take(&mut self.flying)
            .into_iter()
            .partition(|it| it.arrives <= now);
        self.flying = later;
        for Packet { from, to, body, .. } in here {
            let Some(player) = self.games.get_mut(&to).filter(|it| it.dies > now) else {
                continue;
            };
            player.heard.insert(from, now);
            player.game.endpoint(from).hear_for_tests();
            if !player.stopped() {
                if let Err(reason) = player.receive(from, body) {
                    let session = &mut player.game.session;
                    session.coordinated_drop_fail_closed(reason, true);
                }
            }
        }
        let mut sent = Vec::new();
        for (&id, player) in self.games.iter_mut().filter(|(_, it)| it.dies > now) {
            player.step(id, now);
            let all = player.game.sent_all().into_iter();
            let alive = (0..self.players - 1).filter(|it| *it != id);
            let all = all.chain(alive.map(|it| (it, MessageBody::KeepAlive)));
            sent.extend(all.map(|(to, body)| (id, to, body)));
        }
        for (from, to, body) in sent {
            self.send(from, to, body);
        }
        let flying = self.flying.len();
        assert!(flying < MANY_PACKETS, "{flying} packets at {now} ms");
    }

    /// This one does not count that player: it removed it, and the others know that it joined again, or
    /// have not removed it yet.
    pub(super) fn does_not_count(&mut self, id: u16, player: u16, joined: bool) {
        let handle = PlayerHandle::new(usize::from(player));
        for (&other, it) in &mut self.games {
            let session = &mut it.game.session;
            let status = &mut session.local_connect_status[handle.as_usize()];
            if other == id {
                Session::arm_status_epoch(status, true);
                session.coordinated_drop.certified_dropped.insert(handle);
            } else if joined {
                Session::arm_status_epoch(status, true);
                Session::arm_status_epoch(status, false);
            }
        }
    }

    /// The different inputs of the crashed player that somebody plays on with.
    pub(super) fn histories(&self) -> std::collections::BTreeSet<&Vec<u8>> {
        let players = self.games.values();
        players.filter_map(|it| it.result.as_ref()).collect()
    }

    /// Who is alive and does not play on.
    pub(super) fn stopped(&self) -> Vec<u16> {
        let players = self.games.iter().filter(|(_, it)| it.dies == u64::MAX);
        let stopped = players.filter(|(_, it)| it.result.is_none() || it.stopped());
        stopped.map(|(id, _)| *id).collect()
    }
}
