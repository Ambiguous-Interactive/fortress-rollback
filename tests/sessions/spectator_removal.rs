//! A spectator that follows every player must play on when one of them leaves (#1304).
//!
//! The survivors agree on the last input of the player that left. A host may send a frame to its
//! spectators only if no such agreement can still change it. Whether it breaks that rule depends on
//! the exact moment, so each case runs with many moments and link seeds.

#![allow(clippy::panic)]

use crate::common::sim_net::{LinkPolicy, SimNet};
use crate::common::stubs::{StateStub, StubConfig, StubInput};
use crate::common::test_clock::TestClock;
use fortress_rollback::{
    DisconnectBehavior, FortressError, FortressEvent, FortressRequest, InputStatus, InputVec,
    Message, P2PSession, PlayerHandle, PlayerType, ProtocolConfig, RequestVec, SessionBuilder,
    SessionState, SpectatorConfig, SpectatorSession,
};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::panic::AssertUnwindSafe;
use std::time::Duration;

const STEP: Duration = Duration::from_millis(16);
/// Longer than the two second disconnect timeout, and the time to catch up after it.
const STEPS_AFTER: u32 = 320;

/// The input that each player had on each frame, and whether the player was gone.
type History = BTreeMap<i32, Vec<(u32, bool)>>;

#[derive(Clone, Copy, Debug)]
enum Leaves {
    /// The last player calls `remove_player` for a player that is still connected.
    Removed,
    /// The process ends.
    Crashed,
    /// Its packets no longer reach the other players, but still reach the spectator.
    CutOff,
}

#[derive(Default)]
struct Game {
    state: StateStub,
    history: History,
}

impl Game {
    fn handle(&mut self, requests: RequestVec<StubConfig>) {
        for request in requests {
            match request {
                FortressRequest::SaveGameState { cell, frame } => {
                    cell.save(frame, Some(self.state), None);
                },
                FortressRequest::LoadGameState { cell, .. } => {
                    self.state = cell.load().expect("the frame was saved");
                },
                FortressRequest::AdvanceFrame { inputs } => self.advance(inputs),
            }
        }
    }

    fn advance(&mut self, inputs: InputVec<StubInput>) {
        let played = inputs
            .iter()
            .map(|(input, status)| (input.inp, *status == InputStatus::Disconnected))
            .collect();
        self.history.insert(self.state.frame, played);
        self.state.advance_frame_pub(inputs);
    }
}

struct Match {
    clock: TestClock,
    net: SimNet<Message>,
    addrs: Vec<SocketAddr>,
    players: Vec<(P2PSession<StubConfig>, Game)>,
    spectator: SpectatorSession<StubConfig>,
    watched: Game,
}

fn addr(index: usize) -> SocketAddr {
    SocketAddr::from((
        [127, 0, 2, u8::try_from(index + 1).expect("few players")],
        9_000,
    ))
}

impl Match {
    fn new(players: usize, delay: Duration, seed: u64) -> Result<Self, FortressError> {
        Self::with(players, delay, seed, DisconnectBehavior::ContinueWithout)
    }

    fn with(
        players: usize,
        delay: Duration,
        seed: u64,
        behavior: DisconnectBehavior,
    ) -> Result<Self, FortressError> {
        let clock = TestClock::new();
        let net = SimNet::new(seed, clock.as_protocol_clock());
        net.set_default_policy(LinkPolicy {
            drop_rate: 0.02,
            base_delay: delay,
            jitter: Duration::from_millis(8),
            ..LinkPolicy::clean()
        });
        let protocol = |peer: u64| ProtocolConfig {
            clock: Some(clock.as_protocol_clock()),
            protocol_rng_seed: Some(seed * 100 + peer),
            ..ProtocolConfig::default()
        };
        let addrs: Vec<_> = (0..players).map(addr).collect();
        let mut sessions = Vec::new();
        for local in 0..players {
            let mut builder = SessionBuilder::<StubConfig>::new()
                .with_num_players(players)?
                .with_protocol_config(protocol(local as u64))
                .with_disconnect_behavior(behavior);
            for (peer, &peer_addr) in addrs.iter().enumerate() {
                let kind = if peer == local {
                    PlayerType::Local
                } else {
                    PlayerType::Remote(peer_addr)
                };
                builder = builder.add_player(kind, PlayerHandle::new(peer))?;
            }
            let session = builder
                .add_player(
                    PlayerType::Spectator(addr(players)),
                    PlayerHandle::new(players),
                )?
                .start_p2p_session(net.attach(addrs[local]))?;
            sessions.push((session, Game::default()));
        }
        let spectator = SessionBuilder::<StubConfig>::new()
            .with_num_players(players)?
            .with_protocol_config(protocol(99))
            .with_spectator_config(SpectatorConfig {
                buffer_size: 256,
                catchup_speed: 4,
                ..SpectatorConfig::default()
            })
            .start_spectator_session_multi(&addrs, net.attach(addr(players)))
            .expect("the host list is valid");
        Ok(Self {
            clock,
            net,
            addrs,
            players: sessions,
            spectator,
            watched: Game::default(),
        })
    }

    /// One step of 16 ms. `gone` no longer runs.
    fn step(&mut self, step: u32, gone: Option<usize>) -> Result<(), FortressError> {
        for (local, (session, game)) in self.players.iter_mut().enumerate() {
            if gone == Some(local) {
                continue;
            }
            session.poll_remote_clients();
            session.events().for_each(drop);
            if session.current_state() != SessionState::Running {
                continue;
            }
            let inp = step.wrapping_mul(31).wrapping_add(local as u32);
            session.add_local_input(PlayerHandle::new(local), StubInput { inp })?;
            match session.advance_frame() {
                Ok(requests) => game.handle(requests),
                Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {},
                Err(error) => return Err(error),
            }
        }
        self.spectator.poll_remote_clients();
        for event in self.spectator.events() {
            assert!(
                !matches!(event, FortressEvent::SpectatorDivergence { .. }),
                "the stream ended: {event}"
            );
        }
        if self.spectator.current_state() == SessionState::Running {
            match self.spectator.advance_frame() {
                Ok(requests) => self.watched.handle(requests),
                Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {},
                Err(error) => return Err(error),
            }
        }
        self.clock.advance(STEP);
        Ok(())
    }

    fn cut_off(&self, player: usize) {
        for (other, &to) in self.addrs.iter().enumerate() {
            if other != player {
                self.net.set_blocked(self.addrs[player], to, true);
            }
        }
    }
}

/// Lets `leaver` leave `moment` steps into the match, and compares what the spectator played with the survivors.
fn check(players: usize, leaver: usize, how: Leaves, delay: u64, moment: u32) {
    let label = format!("{players} players, {leaver} {how:?} at moment {moment}, {delay} ms");
    let seed = 1_000 + u64::from(moment) * 16 + players as u64;
    let run = || -> Result<Match, FortressError> {
        let mut game = Match::new(players, Duration::from_millis(delay), seed)?;
        let mut now = 0;
        while game.watched.state.frame < 20 {
            assert!(now < 1_000, "the match must start");
            game.step(now, None)?;
            now += 1;
        }
        for _ in 0..moment {
            game.step(now, None)?;
            now += 1;
        }
        let survivor = if leaver + 1 == players {
            0
        } else {
            players - 1
        };
        match how {
            Leaves::Removed => {
                game.players[survivor]
                    .0
                    .remove_player(PlayerHandle::new(leaver))?;
            },
            Leaves::Crashed => game.net.detach(game.addrs[leaver]),
            Leaves::CutOff => game.cut_off(leaver),
        }
        let gone = matches!(how, Leaves::Crashed).then_some(leaver);
        for step in now..now + STEPS_AFTER {
            game.step(step, gone)?;
        }
        Ok(game)
    };
    let game = run()
        .map_err(|error| format!("{label}: {error}"))
        .expect("no errors");

    let survivors = (0..players).filter(|&player| player != leaver);
    for survivor in survivors {
        let (session, played) = &game.players[survivor];
        let confirmed = session.confirmed_frame().as_i32();
        let watched = game.watched.state.frame;
        assert!(
            confirmed - watched < 40,
            "{label}: the spectator stands at {watched}, player {survivor} at {confirmed}"
        );
        for (frame, inputs) in game.watched.history.range(..=confirmed) {
            assert_eq!(
                Some(inputs),
                played.history.get(frame),
                "{label}: frame {frame} differs from player {survivor}"
            );
        }
        let last = played.history.get(&(confirmed - 1)).expect("played");
        assert!(last[leaver].1, "{label}: {leaver} must be gone");
    }
}

/// Runs every moment before it fails, so the output shows how often a case goes wrong.
fn sweep(players: usize, how: Leaves) {
    let (mut failed, mut total) = (0, 0);
    for delay in [4, 40] {
        // The moments cover every phase of the messages, which repeat each step or two.
        let first = (0..12).map(|moment| (0, moment));
        let last = (12..14).map(|moment| (players - 1, moment));
        for (leaver, moment) in first.chain(last) {
            total += 1;
            let case = AssertUnwindSafe(|| check(players, leaver, how, delay, moment));
            failed += u32::from(std::panic::catch_unwind(case).is_err());
        }
    }
    assert_eq!(
        failed, 0,
        "{players} players, {how:?}: of {total} cases, these many failed"
    );
}

#[test]
fn spectator_plays_on_when_one_of_2_connected_players_is_removed() {
    sweep(2, Leaves::Removed);
}

#[test]
fn spectator_plays_on_when_one_of_3_connected_players_is_removed() {
    sweep(3, Leaves::Removed);
}

#[test]
fn spectator_plays_on_when_one_of_4_connected_players_is_removed() {
    sweep(4, Leaves::Removed);
}

#[test]
fn spectator_plays_on_when_one_of_5_connected_players_is_removed() {
    sweep(5, Leaves::Removed);
}

/// Not with two players: such a match ends when one of them times out.
#[test]
fn spectator_plays_on_when_one_of_3_or_4_players_crashes() {
    (3..=4).for_each(|players| sweep(players, Leaves::Crashed));
}

#[test]
fn spectator_plays_on_when_one_of_5_players_crashes() {
    sweep(5, Leaves::Crashed);
}

/// Two players are not covered: each side then goes on alone, so there is no one match to follow.
#[test]
fn spectator_plays_on_when_one_of_3_or_4_players_is_cut_off() {
    (3..=4).for_each(|players| sweep(players, Leaves::CutOff));
}

#[test]
fn spectator_plays_on_when_one_of_5_players_is_cut_off() {
    sweep(5, Leaves::CutOff);
}

/// The removed player never hears of it. It times out and halts, and cannot tell that the others
/// play on, so it must not send its last inputs. `Halt` allows `remove_player` too.
fn removed_host_hears_nothing(players: usize) {
    for behavior in [
        DisconnectBehavior::Halt,
        DisconnectBehavior::ContinueWithout,
    ] {
        for case in 0..12 {
            let delay = Duration::from_millis([4, 40, 90][case as usize % 3]);
            let mut game = Match::with(players, delay, case + 1, behavior).expect("valid");
            let leaves = 250 + u32::try_from(case).expect("small");
            for now in 0..leaves + STEPS_AFTER {
                if now == leaves {
                    let last = players - 1;
                    let removed = game.players[last].0.remove_player(PlayerHandle::new(0));
                    assert_eq!(removed, Ok(()));
                    for player in 1..players {
                        let (from, to) = (game.addrs[player], game.addrs[0]);
                        game.net.set_blocked(from, to, true);
                    }
                }
                let step = game.step(now, None);
                assert!(
                    step.is_ok(),
                    "{behavior:?}, {players} players, {case}: {step:?}"
                );
            }
            let removed_at = game.players[0].0.confirmed_frame().as_i32();
            let live = game.players[1].0.confirmed_frame().as_i32();
            let watched = game.watched.state.frame;
            assert!(live > removed_at + 100, "{behavior:?}: the others play on");
            assert!(live - watched < 30, "{behavior:?}: {watched} trails {live}");
            let survivor = &game.players[1].1.history;
            for (frame, inputs) in &game.watched.history {
                let expected = survivor.get(frame);
                assert_eq!(
                    expected,
                    Some(inputs),
                    "{behavior:?}, {players} players, {case}"
                );
            }
        }
    }
}

#[test]
fn removed_host_that_hears_nothing_sends_no_wrong_frame_with_3_players() {
    removed_host_hears_nothing(3);
}

#[test]
fn removed_host_that_hears_nothing_sends_no_wrong_frame_with_4_players() {
    removed_host_hears_nothing(4);
}

#[test]
fn removed_host_that_hears_nothing_sends_no_wrong_frame_with_5_players() {
    removed_host_hears_nothing(5);
}

/// A host that halts leaves its spectators, but only after they have every frame that it sent.
#[test]
fn halted_host_delivers_its_final_frames_before_it_leaves() {
    // The last frame that the spectator plays, if the link to it loses packets around the halt.
    let last_frame = |seed: u64, drop_rate: f64| {
        let halt_at = 240;
        let link = |drop_rate| LinkPolicy {
            base_delay: Duration::from_millis(4),
            drop_rate,
            ..LinkPolicy::clean()
        };
        let mut game = Match::new(2, Duration::from_millis(4), seed).expect("valid");
        // The players lose nothing, so every run with this seed has the same frames.
        game.net.set_default_policy(link(0.0));
        for now in 0..500 {
            if now == 40 {
                // The other host drops out early, or it would supply what this one loses.
                game.net.set_blocked(game.addrs[0], addr(2), true);
            }
            if now == halt_at {
                let halted = game.players[1].0.halt_and_disconnect(PlayerHandle::new(0));
                assert_eq!(halted, Ok(()));
                game.net.detach(game.addrs[0]);
                (game.net).set_link(game.addrs[1], addr(2), link(drop_rate));
            }
            match game.step(now, (now >= halt_at).then_some(0)) {
                Ok(()) => {},
                Err(FortressError::SpectatorStreamEnded { .. }) => {
                    assert!(now > halt_at, "the other host left too early");
                    return game.watched.state.frame;
                },
                Err(error) => assert_eq!(error.to_string(), ""),
            }
        }
        panic!("the spectator must learn that the match is over");
    };
    let everything = last_frame(0, 0.0);
    for seed in 0..16 {
        assert_eq!(last_frame(seed, 0.5), everything, "seed {seed}");
    }
}
