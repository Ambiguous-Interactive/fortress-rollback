//! Joins in a mesh of three or more machines that are all built alike, so that every one of them
//! can serve a join (#1250).
#![cfg(feature = "hot-join")]
#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use crate::common::stubs::{GameStub, StateStub, StubConfig, StubInput};
use crate::common::{LinkPolicy, SimNet, TestClock};
use fortress_rollback::{
    telemetry::{CollectingObserver, ViolationSeverity},
    DisconnectBehavior, FortressError, FortressEvent, Message, P2PSession, PlayerHandle,
    PlayerType, ProtocolConfig, SessionBuilder, SessionState,
};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use web_time::Duration;

struct Machine {
    session: P2PSession<StubConfig>,
    game: GameStub,
    states: BTreeMap<i32, StateStub>,
    /// The slots whose join this machine reported.
    joined: Vec<usize>,
    /// How many serves this machine opened.
    serves: usize,
    stalled: usize,
    observer: Arc<CollectingObserver>,
}

impl Machine {
    fn step(&mut self) {
        self.session.poll_remote_clients();
        for event in self.session.events() {
            match event {
                FortressEvent::PeerJoined { handle, .. } => self.joined.push(handle.as_usize()),
                FortressEvent::JoinRequested { .. } => self.serves += 1,
                FortressEvent::DesyncDetected { .. } => panic!("{event:?}"),
                _ => {},
            }
        }
        if self.session.current_state() != SessionState::Running {
            return;
        }
        let frame = self.session.current_frame().as_i32() as u32;
        for slot in self.session.local_player_handles() {
            // The game state depends on whether the sum of the inputs is odd.
            let inp = frame.wrapping_mul(2_654_435_761 + 2 * slot.as_usize() as u32) >> 13;
            self.session
                .add_local_input(slot, StubInput { inp })
                .unwrap();
        }
        match self.session.advance_frame() {
            Ok(requests) => {
                self.game
                    .handle_requests_recording(requests, &mut self.states);
            },
            Err(FortressError::PredictionThreshold | FortressError::NotSynchronized) => {
                self.stalled += 1;
            },
            Err(error) => panic!("{error}"),
        }
    }
}

struct Mesh {
    clock: TestClock,
    net: SimNet,
    addrs: Vec<SocketAddr>,
    /// The slots that are free at the start.
    free: Vec<usize>,
    machines: BTreeMap<usize, Machine>,
    serve_timeout_polls: usize,
}

impl Mesh {
    /// Every machine holds one slot. Those in `free` start later, with [`Self::join`].
    fn new(players: usize, free: &[usize]) -> Self {
        Self::with_serve_timeout(players, free, 600)
    }

    fn with_serve_timeout(players: usize, free: &[usize], serve_timeout_polls: usize) -> Self {
        let clock = TestClock::new();
        let net = SimNet::<Message>::new(1250, clock.as_protocol_clock());
        let mut mesh = Self {
            net,
            addrs: (0..players)
                .map(|slot| ([127, 0, 0, 1], 12500 + slot as u16).into())
                .collect(),
            free: free.to_vec(),
            machines: BTreeMap::new(),
            serve_timeout_polls,
            clock,
        };
        for slot in (0..players).filter(|slot| !free.contains(slot)) {
            mesh.start(slot, None);
        }
        mesh
    }

    fn start(&mut self, slot: usize, host: Option<usize>) {
        let observer = Arc::new(CollectingObserver::new());
        let mut builder = SessionBuilder::<StubConfig>::new()
            .with_num_players(self.addrs.len())
            .unwrap()
            .with_disconnect_behavior(DisconnectBehavior::ContinueWithout)
            .with_hot_join_serve_timeout_polls(self.serve_timeout_polls)
            .unwrap()
            .with_violation_observer(Arc::clone(&observer) as Arc<_>)
            .with_protocol_config(ProtocolConfig {
                clock: Some(self.clock.as_protocol_clock()),
                ..ProtocolConfig::default()
            });
        for (other, &addr) in self.addrs.iter().enumerate() {
            let handle = PlayerHandle::new(other);
            builder = if other == slot {
                builder.add_player(PlayerType::Local, handle)
            } else if self.free.contains(&other) {
                builder.add_reserved_player(handle, addr)
            } else {
                builder.add_player(PlayerType::Remote(addr), handle)
            }
            .unwrap();
        }
        let socket = self.net.attach(self.addrs[slot]);
        let session = match host {
            Some(host) => builder.start_hot_join_session(socket, self.addrs[host]),
            None => builder.with_hot_join(true).start_p2p_session(socket),
        }
        .unwrap();
        self.machines.insert(
            slot,
            Machine {
                session,
                game: GameStub::new(),
                states: BTreeMap::new(),
                joined: Vec::new(),
                serves: 0,
                stalled: 0,
                observer,
            },
        );
    }

    fn join(&mut self, slot: usize, host: usize) {
        self.start(slot, Some(host));
    }

    fn run(&mut self, rounds: usize) {
        for _ in 0..rounds {
            for machine in self.machines.values_mut() {
                machine.step();
            }
            self.clock.advance(Duration::from_millis(16));
        }
    }

    /// All machines play on, and agree on every state that all of them confirmed.
    fn check(&mut self, context: &str) {
        let before = self.frames();
        self.run(60);
        for (slot, frame) in self.frames() {
            assert!(
                frame >= before[&slot] + 50,
                "{context}: {slot} went from {} to {frame}",
                before[&slot]
            );
        }
        let confirmed = self
            .machines
            .values()
            .map(|it| it.session.confirmed_frame().as_i32())
            .min()
            .unwrap();
        for (slot, machine) in &self.machines {
            for (frame, state) in machine.states.range(..=confirmed) {
                for (other, reference) in &self.machines {
                    if let Some(expected) = reference.states.get(frame) {
                        assert_eq!(state, expected, "{context}: {slot}, {other}, {frame}");
                    }
                }
            }
            let last = machine.states.range(..=confirmed).count();
            assert!(last > 20, "{context}: {slot} compared {last} frames");
        }
    }

    fn frames(&self) -> BTreeMap<usize, i32> {
        self.machines
            .iter()
            .map(|(&slot, it)| (slot, it.session.current_frame().as_i32()))
            .collect()
    }

    /// The slots whose join each machine reported.
    fn joined(&self, slot: usize) -> Vec<usize> {
        let mut joined = self.machines[&slot].joined.clone();
        joined.sort_unstable();
        joined
    }

    fn violations(&self) -> Vec<String> {
        self.machines
            .iter()
            .flat_map(|(slot, it)| {
                it.observer
                    .violations()
                    .into_iter()
                    .filter(|it| it.severity >= ViolationSeverity::Warning)
                    .map(move |it| format!("{slot}: {}", it.message))
            })
            .collect()
    }
}

#[test]
fn a_join_into_a_slot_that_every_machine_kept_free_completes() {
    for players in [3, 4] {
        for free in 0..players {
            for host in (0..players).filter(|&host| host != free) {
                let context = format!("{players} players, {free} joins at {host}");
                let mut mesh = Mesh::new(players, &[free]);
                mesh.run(60);
                mesh.join(free, host);
                mesh.run(60);
                assert_eq!(mesh.joined(host), [free], "{context}");
                assert_eq!(mesh.violations(), [""; 0], "{context}");
                mesh.check(&context);
            }
        }
    }
}

/// The joiner reaches the other players long before its host. They must not collect inputs for it
/// meanwhile, or their queue overflows (#1057).
#[test]
fn a_joiner_that_reaches_its_host_late_still_joins() {
    let mut mesh = Mesh::new(3, &[2]);
    mesh.run(60);
    mesh.net.partition(&[mesh.addrs[0]], &[mesh.addrs[2]]);
    mesh.join(2, 0);
    mesh.run(400);
    assert_eq!(mesh.joined(0), [0; 0]);
    mesh.net.heal_all();
    mesh.run(200);
    assert_eq!(mesh.joined(0), [2]);
    mesh.check("late host");
}

/// Two joins at two hosts at once: one host gives way.
#[test]
fn two_joins_at_two_hosts_at_once_complete() {
    for (first, second) in [(0, 1), (1, 0)] {
        for delay in 0..12 {
            let context = format!("hosts {first} and {second}, {delay} rounds apart");
            let mut mesh = Mesh::new(4, &[2, 3]);
            mesh.run(60);
            mesh.join(2, first);
            mesh.run(delay);
            mesh.join(3, second);
            mesh.run(200);
            assert_eq!(mesh.joined(first), [2], "{context}");
            assert_eq!(mesh.joined(second), [3], "{context}");
            for machine in mesh.machines.values() {
                assert!(machine.stalled < 100, "{context}: {}", machine.stalled);
            }
            mesh.check(&context);
        }
    }
}

/// A player leaves and comes back, first at one host and then at another.
#[test]
fn a_dropped_player_can_rejoin_at_any_machine() {
    let mut mesh = Mesh::new(3, &[]);
    mesh.run(60);
    for host in [0, 1, 1, 0] {
        mesh.machines.remove(&2);
        for slot in [0, 1] {
            mesh.machines
                .get_mut(&slot)
                .unwrap()
                .session
                .remove_player(PlayerHandle::new(2))
                .unwrap();
        }
        mesh.run(60);
        mesh.join(2, host);
        mesh.run(200);
        let joined = std::mem::take(&mut mesh.machines.get_mut(&host).unwrap().joined);
        assert_eq!(joined, [2], "at {host}");
        mesh.check(&format!("rejoin at {host}"));
    }
}

/// The host raises its input delay while it serves the join. The joiner needs the inputs that fill
/// the gap.
#[test]
fn a_host_that_raises_its_input_delay_while_it_serves_keeps_the_joiner() {
    let mut joined = 0;
    for delay in 0..16 {
        let context = format!("raised {delay} rounds after the start of the join");
        let mut mesh = Mesh::new(3, &[2]);
        mesh.run(60);
        mesh.join(2, 0);
        mesh.run(delay);
        if mesh.joined(0) == [2] {
            break;
        }
        let host = &mut mesh.machines.get_mut(&0).unwrap().session;
        host.set_input_delay(2).unwrap();
        mesh.run(200);
        if mesh.joined(0) == [2] {
            joined += 1;
        } else {
            // A host with an input delay serves no join.
            mesh.machines.remove(&2);
            mesh.run(700);
        }
        mesh.check(&context);
    }
    assert!(joined > 0);
}

/// Three joins at three hosts at once, over links that lose and delay packets.
#[test]
fn joins_at_several_hosts_complete_over_bad_links() {
    for seed in 0..12 {
        let mut mesh = Mesh::new(6, &[3, 4, 5]);
        mesh.net.set_default_policy(LinkPolicy {
            drop_rate: 0.1,
            base_delay: Duration::from_millis(20 + 5 * seed),
            jitter: Duration::from_millis(15),
            ..LinkPolicy::clean()
        });
        mesh.run(60 + seed as usize);
        for (slot, host) in [(3, 2), (4, 0), (5, 1)] {
            mesh.join(slot, host);
        }
        mesh.run(500);
        let context = format!("seed {seed}, {:?}", mesh.violations());
        for (slot, host) in [(3, 2), (4, 0), (5, 1)] {
            assert_eq!(mesh.joined(host), [slot], "{context}");
        }
        for (at, &from) in mesh.addrs.iter().enumerate() {
            for &to in mesh.addrs.iter().skip(at + 1) {
                mesh.net.set_link_symmetric(from, to, LinkPolicy::clean());
            }
        }
        mesh.run(60);
        mesh.check(&context);
    }
}

/// A join at host 0 ends before the machine `deaf` opens the slot, and `deaf` does not hear of it:
/// the host died, or the link was down. Machine 1 can still serve a join for another slot.
#[test]
fn a_join_whose_end_was_lost_does_not_block_the_next_host() {
    for (deaf, host_dies) in [(1, true), (1, false), (2, true), (2, false)] {
        let mut mesh = Mesh::with_serve_timeout(5, &[3, 4], 20);
        mesh.run(60);
        mesh.net.set_blocked(mesh.addrs[3], mesh.addrs[deaf], true);
        mesh.join(3, 0);
        for _ in 0..200 {
            if mesh.machines[&0].serves > 0 {
                break;
            }
            mesh.run(1);
        }
        assert_eq!(mesh.machines[&0].serves, 1, "no join started");
        mesh.run(3);
        assert_eq!(mesh.joined(0), [0; 0]);
        mesh.net.partition(&[mesh.addrs[0]], &[mesh.addrs[deaf]]);
        mesh.machines.remove(&3);
        if host_dies {
            mesh.machines.remove(&0);
            mesh.run(400);
        } else {
            mesh.run(80);
        }
        mesh.net.heal_all();
        mesh.run(60);
        mesh.join(4, 1);
        mesh.run(100);
        let context = format!("{deaf} is deaf, host dies: {host_dies}");
        assert_eq!(mesh.joined(1), [4], "{context}: {:?}", mesh.violations());
        mesh.check(&context);
    }
}

/// A joiner gives up at one host and joins at another that is some frames behind. The survivors
/// must not take the second host's lower activation frame for an old one.
#[test]
fn a_joiner_can_change_to_a_host_that_is_behind() {
    for wait in 1..6 {
        let mut mesh = Mesh::new(4, &[3]);
        mesh.run(60);
        mesh.join(3, 1);
        let step = |mesh: &mut Mesh| {
            for (slot, machine) in &mut mesh.machines {
                if *slot == 0 {
                    machine.session.poll_remote_clients();
                } else {
                    machine.step();
                }
            }
            mesh.clock.advance(Duration::from_millis(16));
        };
        for _ in 0..200 {
            if mesh.machines[&1].serves > 0 {
                break;
            }
            step(&mut mesh);
        }
        assert_eq!(mesh.machines[&1].serves, 1, "no join started");
        for _ in 0..wait {
            step(&mut mesh);
        }
        if mesh.joined(1) == [3] {
            assert!(wait > 1);
            break;
        }
        let joiner = &mut mesh.machines.get_mut(&3).unwrap().session;
        for slot in 0..3 {
            joiner.halt_and_disconnect(PlayerHandle::new(slot)).ok();
        }
        joiner.poll_remote_clients();
        mesh.join(3, 0);
        mesh.run(100);
        assert_eq!(mesh.joined(0), [3], "after {wait} rounds");
        mesh.check(&format!("after {wait} rounds"));
    }
}
