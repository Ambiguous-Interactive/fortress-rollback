//! Peers that disagree about who plays which slot (#1195).
//!
//! An endpoint splits every `Input` packet over the slots it registered at the sender's address,
//! and the sender encodes its own local slots. Before protocol v6 nothing compared the two, so a
//! mismatch turned the sender's inputs into inputs of other players or other frames. The game
//! played them as confirmed inputs, often with no report at all.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use crate::common::stubs::{StateStub, StubConfig, StubInput};
use crate::common::{SimNet, TestClock};
use fortress_rollback::hash::fnv1a_hash;
use fortress_rollback::telemetry::CollectingObserver;
use fortress_rollback::{
    FortressError, FortressEvent, FortressRequest, InputStatus, P2PSession, PlayerHandle,
    PlayerType, ProtocolConfig, SessionBuilder, SessionState,
};
use std::net::SocketAddr;
use std::sync::Arc;
use web_time::Duration;

/// How a link treats the sender's first input packets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    /// Every packet arrives at once.
    Clean,
    /// Both directions keep every packet for this many frames, then deliver all of
    /// them in order.
    Hold(u32),
    /// Both directions lose every packet for this many frames. Each `Input` repeats
    /// the unacknowledged frames, so the first one to arrive carries several.
    Lose(u32),
    /// Only the links of peer A lose every packet, for this many frames.
    Isolate(u32),
}

struct Peer {
    index: usize,
    name: &'static str,
    session: P2PSession<StubConfig>,
    game: StateStub,
    observer: Arc<CollectingObserver>,
    /// The peer that plays each slot, as this peer sees it.
    view: Vec<usize>,
    /// Events and violations that report a problem, each with the game frame it came at.
    reports: Vec<String>,
    seen_violations: usize,
}

/// The faults every layout is played under.
const FAULTS: [Fault; 9] = [
    Fault::Clean,
    Fault::Hold(2),
    Fault::Hold(4),
    Fault::Lose(2),
    Fault::Lose(3),
    Fault::Lose(4),
    Fault::Lose(6),
    Fault::Isolate(7),
    Fault::Isolate(12),
];

fn fault_cases() -> impl Iterator<Item = (Fault, Start)> {
    FAULTS
        .into_iter()
        .flat_map(|fault| [(fault, Start::BeforeSync), (fault, Start::AfterSync)])
}

/// Enough frames for the default [`DesyncDetection`] to compare frame 60.
const ROUNDS: u32 = 120;

/// The input that `peer` gives for its local `slot` at `frame`. No two are equal, so a
/// value names its owner and frame: 21_005 is B's slot 1 at frame 5.
fn input_of(peer: usize, slot: usize, frame: i32) -> u32 {
    10_000 * (peer as u32 + 1) + 1000 * slot as u32 + frame as u32
}

impl Peer {
    fn new(
        index: usize,
        net: &SimNet,
        clock: &TestClock,
        addrs: &[SocketAddr],
        view: &[usize],
    ) -> Self {
        let observer = Arc::new(CollectingObserver::new());
        let mut builder = SessionBuilder::<StubConfig>::new()
            .with_num_players(view.len())
            .expect("num players")
            .with_violation_observer(observer.clone())
            .with_protocol_config(ProtocolConfig {
                clock: Some(clock.as_protocol_clock()),
                ..ProtocolConfig::default()
            });
        let mut slots: Vec<_> = view.iter().enumerate().collect();
        if index == 1 {
            // The order of registration must not matter to the handshake.
            slots.reverse();
        }
        for (slot, &owner) in slots {
            let player = if owner == index {
                PlayerType::Local
            } else {
                PlayerType::Remote(addrs[owner])
            };
            builder = builder
                .add_player(player, PlayerHandle::new(slot))
                .expect("player");
        }
        Self {
            index,
            name: ["A", "B", "C"][index],
            session: builder
                .start_p2p_session(net.attach(addrs[index]))
                .expect("session builds"),
            game: StateStub { frame: 0, state: 0 },
            observer,
            view: view.to_vec(),
            reports: Vec::new(),
            seen_violations: 0,
        }
    }

    fn local_slots(&self) -> Vec<usize> {
        (0..self.view.len())
            .filter(|&slot| self.view[slot] == self.index)
            .collect()
    }

    fn collect_reports(&mut self) {
        let at = format!("{} at frame {}", self.name, self.game.frame);
        for event in self.session.events() {
            if matches!(
                event,
                FortressEvent::DesyncDetected { .. }
                    | FortressEvent::InputMismatch { .. }
                    | FortressEvent::IncompatibleSession { .. }
                    | FortressEvent::Disconnected { .. }
            ) {
                self.reports.push(format!("{at}: event {event:?}"));
            }
        }
        let violations = self.observer.violations();
        for violation in &violations[self.seen_violations..] {
            self.reports.push(format!(
                "{at}: {:?} {}",
                violation.severity, violation.message
            ));
        }
        self.seen_violations = violations.len();
    }

    fn poll(&mut self) {
        self.session.poll_remote_clients();
        self.collect_reports();
    }

    /// Advances one frame. Returns the confirmed remote inputs that the owner of the
    /// slot never gave for that frame, as `(frame, slot, value)`.
    fn advance(&mut self, views: &[&[usize]]) -> Vec<(i32, usize, u32)> {
        if self.session.current_state() != SessionState::Running {
            return Vec::new();
        }
        let frame = self.session.current_frame().as_i32();
        for slot in self.local_slots() {
            self.session
                .add_local_input(
                    PlayerHandle::new(slot),
                    StubInput {
                        inp: input_of(self.index, slot, frame),
                    },
                )
                .expect("local input");
        }
        let requests = match self.session.advance_frame() {
            Ok(requests) => requests,
            Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {
                self.collect_reports();
                return Vec::new();
            },
            Err(error) => panic!("{} cannot advance: {error}", self.name),
        };
        self.collect_reports();
        let mut wrong = Vec::new();
        for request in requests {
            match request {
                FortressRequest::LoadGameState { cell, .. } => {
                    self.game = cell.load().expect("saved state");
                },
                FortressRequest::SaveGameState { cell, frame } => {
                    let checksum = u128::from(fnv1a_hash(&self.game));
                    cell.save(frame, Some(self.game), Some(checksum));
                },
                FortressRequest::AdvanceFrame { inputs } => {
                    let frame = self.game.frame;
                    for (slot, (input, status)) in inputs.iter().enumerate() {
                        let owner = self.view[slot];
                        let played = views[owner].get(slot) == Some(&owner);
                        if *status == InputStatus::Confirmed
                            && owner != self.index
                            && !(played && input.inp == input_of(owner, slot, frame))
                        {
                            wrong.push((frame, slot, input.inp));
                        }
                        // Every input changes the state, so different inputs give
                        // different checksums.
                        self.game.state = self
                            .game
                            .state
                            .wrapping_mul(31)
                            .wrapping_add(input.inp as i32);
                    }
                    self.game.frame += 1;
                },
            }
        }
        wrong
    }
}

/// What a mesh did, per peer.
struct Outcome {
    /// Confirmed inputs a game simulated that no player gave.
    wrong: Vec<Vec<(i32, usize, u32)>>,
    reports: Vec<Vec<String>>,
    frames: Vec<i32>,
    running: Vec<bool>,
}

/// When the fault of a run begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    /// With the first packet of the handshake.
    BeforeSync,
    /// After every peer had time to synchronize on a clean network.
    AfterSync,
}

/// Runs one peer per entry of `views`, which names the peer that plays each slot.
fn run(views: &[&[usize]], fault: Fault, start: Start, rounds: u32) -> Outcome {
    let clock = TestClock::new();
    let net = SimNet::new(1195, clock.as_protocol_clock());
    let addrs: Vec<SocketAddr> = (0..views.len())
        .map(|i| ([127, 0, 0, 1], 11951 + i as u16).into())
        .collect();
    let mut peers: Vec<Peer> = (0..views.len())
        .map(|i| Peer::new(i, &net, &clock, &addrs, views[i]))
        .collect();
    let clean_rounds = if start == Start::AfterSync { 200 } else { 0 };
    for _ in 0..clean_rounds {
        for peer in &mut peers {
            peer.poll();
        }
        clock.advance(Duration::from_millis(16));
        if peers
            .iter()
            .all(|peer| peer.session.current_state() == SessionState::Running)
        {
            break;
        }
    }

    let set_fault = |on: bool| {
        for &from in &addrs {
            for &to in &addrs {
                match fault {
                    Fault::Clean => {},
                    Fault::Hold(_) => net.set_holding(from, to, on),
                    Fault::Lose(_) => net.set_blocked(from, to, on),
                    Fault::Isolate(_) => {
                        if from == addrs[0] || to == addrs[0] {
                            net.set_blocked(from, to, on);
                        }
                    },
                }
            }
        }
    };
    let faulty_rounds = match fault {
        Fault::Clean => 0,
        Fault::Hold(rounds) | Fault::Lose(rounds) | Fault::Isolate(rounds) => rounds,
    };
    set_fault(faulty_rounds > 0);
    let mut outcome = Outcome {
        wrong: vec![Vec::new(); views.len()],
        reports: Vec::new(),
        frames: Vec::new(),
        running: Vec::new(),
    };
    for round in 0..rounds {
        // The packets of the last faulty round are the first to arrive.
        if round + 1 == faulty_rounds {
            if start == Start::BeforeSync {
                // Peer A is behind every fault.
                assert!(peers[0].reports.is_empty(), "the handshake meets the fault");
            }
            set_fault(false);
        }
        for (i, peer) in peers.iter_mut().enumerate() {
            peer.poll();
            outcome.wrong[i].extend(peer.advance(views));
        }
        clock.advance(Duration::from_millis(16));
    }
    for peer in peers {
        outcome.frames.push(peer.game.frame);
        outcome
            .running
            .push(peer.session.current_state() == SessionState::Running);
        outcome.reports.push(peer.reports);
    }
    outcome
}

/// Asserts that every peer refuses the session as a slot mismatch, and that no game plays a frame.
fn assert_every_peer_refuses(views: &[&[usize]]) {
    for (fault, start) in fault_cases() {
        let outcome = run(views, fault, start, ROUNDS);
        let case = format!(
            "views {views:?}, {fault:?} {start:?}: {:?}",
            outcome.reports
        );
        assert!(outcome.frames.iter().all(|&frame| frame == 0), "{case}");
        assert!(outcome.wrong.iter().all(Vec::is_empty), "{case}");
        for (peer, reports) in outcome.reports.iter().enumerate() {
            assert!(
                reports.iter().any(|report| {
                    report.contains("IncompatibleSession") && report.contains("PlayerSlots")
                }),
                "peer {peer} must refuse. {case}"
            );
        }
    }
}

/// Control: peers that agree play true inputs and report nothing.
#[test]
fn peers_that_agree_report_nothing_and_play_true_inputs() {
    let layouts: [&[&[usize]]; 2] = [
        &[&[0, 1, 1], &[0, 1, 1]],
        &[&[0, 1, 2], &[0, 1, 2], &[0, 1, 2]],
    ];
    for views in layouts {
        for (fault, start) in fault_cases() {
            let outcome = run(views, fault, start, ROUNDS);
            let case = format!("views {views:?}, {fault:?} {start:?}");
            assert!(
                outcome.reports.iter().all(Vec::is_empty),
                "{case}: {:?}",
                outcome.reports
            );
            assert!(outcome.wrong.iter().all(Vec::is_empty), "{case}");
            assert!(outcome.running.iter().all(|&running| running), "{case}");
            assert!(
                outcome.frames.iter().all(|&frame| frame > 60),
                "{case}: {:?}",
                outcome.frames
            );
        }
    }
}

/// Control: the handshake compares the total player count, so this mismatch never plays.
#[test]
fn a_different_total_player_count_is_refused_at_the_handshake() {
    let outcome = run(
        &[&[0, 1, 1], &[0, 1]],
        Fault::Clean,
        Start::BeforeSync,
        ROUNDS,
    );
    assert_eq!(outcome.frames, [0, 0]);
    for reports in &outcome.reports {
        assert!(
            reports.iter().any(|report| {
                report.contains("IncompatibleSession") && report.contains("NumPlayers")
            }),
            "{reports:?}"
        );
    }
}

/// #1195: A expects slots 1 and 2 at B, and B plays only slot 1.
#[test]
fn expecting_more_slots_than_the_peer_plays_is_refused() {
    assert_every_peer_refuses(&[&[0, 1, 1], &[0, 1, 0]]);
}

/// #1195, reversed: A expects only slot 1 at B, and B plays slots 1 and 2.
#[test]
fn expecting_fewer_slots_than_the_peer_plays_is_refused() {
    assert_every_peer_refuses(&[&[0, 1, 0], &[0, 1, 1]]);
}

/// The counts agree, but both peers play slot 0 and expect the other at slot 1.
#[test]
fn expecting_the_peer_at_another_slot_is_refused() {
    assert_every_peer_refuses(&[&[0, 1], &[1, 0]]);
}

/// Three machines: B and C agree with each other, and A swaps their slots. Both must learn it,
/// although only A holds a wrong view.
#[test]
fn swapping_the_slots_of_two_peers_is_refused() {
    assert_every_peer_refuses(&[&[0, 2, 1], &[0, 1, 2], &[0, 1, 2]]);
}
