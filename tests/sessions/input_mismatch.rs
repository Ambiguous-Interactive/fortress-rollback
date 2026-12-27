//! A player sends different inputs to different players, with several players on one machine
//! (#1260). `tests/simulation/input_lie.rs` covers loss, removal and hot-join.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use crate::common::stubs::{StateStub, StubConfig, StubInput};
use crate::common::{SimNet, SimSocket, TestClock};
use fortress_rollback::{
    Config, FortressError, FortressEvent, FortressRequest, Frame, Message, NonBlockingSocket,
    P2PSession, PlayerHandle, PlayerType, ProtocolConfig, SessionBuilder, SessionState,
};
use std::net::SocketAddr;
use web_time::Duration;

const LIE_FRAME: i32 = 40;

impl From<u32> for StubInput {
    fn from(inp: u32) -> Self {
        Self { inp }
    }
}

thread_local! {
    /// The machine that [`play_with`] steps now.
    static MACHINE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Machine 0 cannot encode the first input of player 2, as if it had no memory left.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, serde::Deserialize)]
struct FragileInput(u32);

impl From<u32> for FragileInput {
    fn from(inp: u32) -> Self {
        Self(inp)
    }
}

impl serde::Serialize for FragileInput {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0 == 2 && MACHINE.get() == 0 {
            return Err(serde::ser::Error::custom("no memory"));
        }
        serializer.serialize_newtype_struct("FragileInput", &self.0)
    }
}

#[derive(Debug)]
struct FragileConfig;

impl Config for FragileConfig {
    type Input = FragileInput;
    type State = StateStub;
    type Address = SocketAddr;
}

/// Changes the first input byte of one frame in everything sent to the victim.
struct LyingSocket {
    inner: SimSocket<Message>,
    /// The victim and the frame.
    lie: Option<(SocketAddr, i32)>,
    input_len: usize,
}

impl NonBlockingSocket<SocketAddr> for LyingSocket {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        let mut message = msg.clone();
        if let Some((_, frame)) = self.lie.filter(|(victim, _)| victim == addr) {
            fortress_rollback::__internal::mutate_input_frame(
                &mut message,
                self.input_len,
                Frame::new(frame),
                1,
            );
        }
        self.inner.send_to(&message, addr);
    }

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        self.inner.receive_all_messages()
    }
}

/// Polls and advances one machine. Returns the mismatches it reports: the frame, and the machine
/// whose inputs differ.
fn step<C>(session: &mut P2PSession<C>, addrs: &[SocketAddr]) -> Vec<(i32, usize)>
where
    C: Config<State = StateStub, Address = SocketAddr> + std::fmt::Debug,
    C::Input: From<u32>,
{
    session.poll_remote_clients();
    let mut mismatches = Vec::new();
    for event in session.events() {
        match event {
            FortressEvent::InputMismatch { frame, addr } => {
                let peer = addrs.iter().position(|it| *it == addr).unwrap();
                mismatches.push((frame.as_i32(), peer));
            },
            FortressEvent::Disconnected { .. } | FortressEvent::PeerDropped { .. } => {
                panic!("{event:?}")
            },
            _ => {},
        }
    }
    if session.current_state() != SessionState::Running {
        return mismatches;
    }
    let frame = session.current_frame().as_i32() as u32;
    for slot in session.local_player_handles() {
        let inp = frame * 100 + slot.as_usize() as u32;
        session.add_local_input(slot, inp.into()).unwrap();
    }
    match session.advance_frame() {
        Ok(requests) => {
            for request in requests {
                if let FortressRequest::SaveGameState { cell, frame } = request {
                    cell.save(frame, Some(StateStub::default()), None);
                }
            }
        },
        Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {},
        Err(error) => panic!("{error}"),
    }
    mismatches
}

/// Plays one machine per entry of `layout`, which holds its number of players. The machine
/// `lie.0` lies to `lie.1`. Returns the mismatches as (who noticed, whose inputs differ), and the
/// frame that each machine reached.
fn play(layout: &[usize], lie: Option<(usize, usize)>) -> (Vec<(usize, usize)>, Vec<i32>) {
    play_with::<StubConfig>(layout, lie)
}

/// [`play`] with another input type.
fn play_with<C>(layout: &[usize], lie: Option<(usize, usize)>) -> (Vec<(usize, usize)>, Vec<i32>)
where
    C: Config<State = StateStub, Address = SocketAddr> + std::fmt::Debug,
    C::Input: From<u32>,
{
    let clock = TestClock::new();
    let net = SimNet::new(1260, clock.as_protocol_clock());
    let addrs: Vec<SocketAddr> = (0..layout.len())
        .map(|i| ([127, 0, 0, 1], 12600 + i as u16).into())
        .collect();
    let owners: Vec<usize> = layout
        .iter()
        .enumerate()
        .flat_map(|(machine, &players)| vec![machine; players])
        .collect();
    let mut sessions: Vec<P2PSession<C>> = (0..layout.len())
        .map(|machine| {
            let mut builder = SessionBuilder::<C>::new()
                .with_num_players(owners.len())
                .unwrap()
                .with_protocol_config(ProtocolConfig {
                    clock: Some(clock.as_protocol_clock()),
                    ..ProtocolConfig::default()
                });
            for (slot, &owner) in owners.iter().enumerate() {
                let player = if owner == machine {
                    PlayerType::Local
                } else {
                    PlayerType::Remote(addrs[owner])
                };
                builder = builder.add_player(player, PlayerHandle::new(slot)).unwrap();
            }
            let socket = LyingSocket {
                inner: net.attach(addrs[machine]),
                lie: lie
                    .filter(|(liar, _)| *liar == machine)
                    .map(|(_, victim)| (addrs[victim], LIE_FRAME)),
                input_len: 4 * layout[machine],
            };
            builder.start_p2p_session(socket).unwrap()
        })
        .collect();

    let mut mismatches = Vec::new();
    for _ in 0..200 {
        for (machine, session) in sessions.iter_mut().enumerate() {
            MACHINE.set(machine);
            for (frame, peer) in step(session, &addrs) {
                assert!(frame >= LIE_FRAME, "{frame}");
                mismatches.push((machine, peer));
            }
        }
        clock.advance(Duration::from_millis(16));
    }
    mismatches.sort_unstable();
    let frames = sessions
        .iter()
        .map(|it| it.current_frame().as_i32())
        .collect();
    (mismatches, frames)
}

#[test]
fn a_machine_with_two_players_that_lies_is_noticed_by_the_two_others() {
    for layout in [[1, 1, 2], [2, 1, 1], [1, 2, 3], [2, 2, 2]] {
        for (liar, victim, other) in [(0, 1, 2), (1, 2, 0), (2, 0, 1)] {
            let (mismatches, frames) = play(&layout, Some((liar, victim)));
            let mut expected = [(victim, other), (other, victim)];
            expected.sort_unstable();
            assert_eq!(mismatches, expected, "{layout:?}, {liar} lies to {victim}");
            assert!(frames.iter().all(|&frame| frame > 150), "{frames:?}");
        }
    }
}

#[test]
fn honest_machines_are_not_reported() {
    for layout in [
        vec![1, 1, 1],
        vec![2, 1, 1],
        vec![1, 2, 3],
        vec![2, 2, 2, 2],
    ] {
        let (mismatches, frames) = play(&layout, None);
        assert_eq!(mismatches, [], "{layout:?}");
        assert!(frames.iter().all(|&frame| frame > 150), "{frames:?}");
    }
}

/// Machine 0 cannot hash one input of player 2. It stops comparing with machine 1, which does hash
/// it, and blames nobody. Its link with machine 2 goes on: that one compares player 1's inputs.
#[test]
fn an_input_that_cannot_be_hashed_ends_only_the_comparison_that_needs_it() {
    for (lie, expected) in [
        (None, vec![]),
        (Some((2, 0)), vec![]),
        (Some((1, 0)), vec![(0, 2), (2, 0)]),
    ] {
        let (mismatches, frames) = play_with::<FragileConfig>(&[1, 1, 1], lie);
        assert_eq!(mismatches, expected, "{lie:?}");
        assert!(frames.iter().all(|&frame| frame > 150), "{frames:?}");
    }
}

/// With two machines nobody else could notice, and the packets hold no fingerprint.
#[test]
fn two_machines_compare_nothing() {
    for layout in [[1, 1], [2, 2]] {
        let (mismatches, frames) = play(&layout, Some((0, 1)));
        assert_eq!(mismatches, [], "{layout:?}");
        assert!(frames.iter().all(|&frame| frame > 150), "{frames:?}");
    }
}

/// Players 0 and 1 begin with a free slot, and player 2 takes it later. The joiner has none of
/// player 1's first inputs, nor player 1 any difference to report because of that.
#[cfg(feature = "hot-join")]
#[test]
fn a_join_into_a_slot_that_was_free_from_the_start_is_compared() {
    const LATE_LIE: i32 = 200;
    for (liar, victim) in [(0, 1), (0, 2), (1, 0), (1, 2)] {
        let clock = TestClock::new();
        let net = SimNet::new(1260, clock.as_protocol_clock());
        let addrs = [0, 1, 2].map(|i| SocketAddr::from(([127, 0, 0, 1], 12610 + i)));
        let build = |machine: usize| {
            let mut builder = SessionBuilder::<StubConfig>::new()
                .with_num_players(3)
                .unwrap()
                .with_protocol_config(ProtocolConfig {
                    clock: Some(clock.as_protocol_clock()),
                    ..ProtocolConfig::default()
                });
            for (slot, &addr) in addrs.iter().enumerate() {
                let handle = PlayerHandle::new(slot);
                builder = if slot == machine {
                    builder.add_player(PlayerType::Local, handle)
                } else if slot == 2 {
                    builder.add_reserved_player(handle, addr)
                } else {
                    builder.add_player(PlayerType::Remote(addr), handle)
                }
                .unwrap();
            }
            let socket = LyingSocket {
                inner: net.attach(addrs[machine]),
                lie: (machine == liar).then(|| (addrs[victim], LATE_LIE)),
                input_len: 4,
            };
            if machine == 2 {
                builder.start_hot_join_session(socket, addrs[0]).unwrap()
            } else {
                builder.start_p2p_session(socket).unwrap()
            }
        };
        let mut sessions = vec![build(0), build(1)];
        let mut mismatches = Vec::new();
        for round in 0..500 {
            if round == 60 {
                sessions.push(build(2));
            }
            for (machine, session) in sessions.iter_mut().enumerate() {
                for (frame, peer) in step(session, &addrs) {
                    assert!(frame >= LATE_LIE, "{machine} reports {peer} at {frame}");
                    mismatches.push((machine, peer));
                }
            }
            clock.advance(Duration::from_millis(16));
        }
        let frames: Vec<_> = sessions.iter().map(P2PSession::current_frame).collect();
        assert!(
            frames.iter().all(|frame| frame.as_i32() > LATE_LIE + 50),
            "{frames:?}"
        );
        let honest = 3 - liar - victim;
        let mut expected = [(victim, honest), (honest, victim)];
        expected.sort_unstable();
        mismatches.sort_unstable();
        assert_eq!(mismatches, expected, "{liar} lies to {victim}");
    }
}
