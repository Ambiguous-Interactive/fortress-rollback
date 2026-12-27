//! Which reports of a removal a session of four players believes. Player 0 is local.

use super::{DisconnectBehavior, P2PSession, PlayerHandle, SUSPECT_FOR};
use crate::sessions::config::{ClockFn, ProtocolConfig};
use crate::{Config, Frame, Message, NonBlockingSocket, PlayerType, SessionBuilder, SessionState};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use web_time::Instant;

struct TestConfig;

impl Config for TestConfig {
    type Input = u8;
    type State = u8;
    type Address = SocketAddr;
}

struct NoSocket;

impl NonBlockingSocket<SocketAddr> for NoSocket {
    fn send_to(&mut self, _: &Message, _: &SocketAddr) {}
    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        Vec::new()
    }
}

struct Match {
    session: P2PSession<TestConfig>,
    millis: Arc<AtomicU64>,
}

const RECEIVED: Frame = Frame::new(50);
const CLAIMED: Frame = Frame::new(40);

fn addr(player: usize) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, 7000 + player as u16).into()
}

impl Match {
    fn new(behavior: DisconnectBehavior) -> Self {
        let millis = Arc::new(AtomicU64::new(0));
        let start = Instant::now();
        let shared = Arc::clone(&millis);
        let clock: ClockFn =
            Arc::new(move || start + Duration::from_millis(shared.load(Ordering::Relaxed)));
        let mut builder = SessionBuilder::<TestConfig>::new()
            .with_num_players(4)
            .unwrap()
            .with_disconnect_behavior(behavior)
            .with_protocol_config(ProtocolConfig {
                clock: Some(clock),
                ..ProtocolConfig::default()
            })
            .add_player(PlayerType::Local, PlayerHandle::new(0))
            .unwrap();
        for player in 1..4 {
            let remote = PlayerType::Remote(addr(player));
            builder = builder
                .add_player(remote, PlayerHandle::new(player))
                .unwrap();
        }
        let mut session = builder.start_p2p_session(NoSocket).unwrap();
        for endpoint in session.player_reg.remotes.values_mut() {
            endpoint.force_running_for_tests();
        }
        for status in &mut session.local_connect_status {
            status.last_frame = RECEIVED;
        }
        session.hold_removal_reports();
        Self { session, millis }
    }

    fn endpoint(
        &mut self,
        player: usize,
    ) -> &mut crate::network::protocol::UdpProtocol<TestConfig> {
        self.session
            .player_reg
            .remotes
            .get_mut(&addr(player))
            .unwrap()
    }

    fn report(&mut self, by: usize, player: usize) {
        self.endpoint(by)
            .report_removal_for_tests(PlayerHandle::new(player), CLAIMED);
    }

    fn wait(&self, time: Duration) {
        let millis = u64::try_from(time.as_millis()).unwrap();
        self.millis.fetch_add(millis, Ordering::Relaxed);
    }

    /// Whether the session believes `by` that `player` was removed, and the last frame that `by`
    /// then stands for.
    fn view(&mut self, by: usize, player: usize) -> (bool, Frame) {
        self.session.judge_removal_reports();
        let status = self
            .endpoint(by)
            .peer_connect_status(PlayerHandle::new(player));
        (status.disconnected, status.last_frame)
    }
}

const DOUBTED: (bool, Frame) = (false, Frame::NULL);
const REFUTED: (bool, Frame) = (false, RECEIVED);
const BELIEVED: (bool, Frame) = (true, CLAIMED);

#[test]
fn a_lone_report_is_refuted_once_the_player_is_heard_long_enough_after_it() {
    let mut game = Match::new(DisconnectBehavior::ContinueWithout);
    game.report(1, 2);
    assert_eq!(game.view(1, 2), DOUBTED);
    game.wait(SUSPECT_FOR - Duration::from_millis(1));
    game.endpoint(2).hear_for_tests();
    assert_eq!(game.view(1, 2), DOUBTED);
    game.wait(Duration::from_millis(1));
    assert_eq!(game.view(1, 2), DOUBTED, "silent since then");
    game.endpoint(2).hear_for_tests();
    assert_eq!(game.view(1, 2), REFUTED);

    // From now on the reporter holds nothing back, whatever it repeats.
    game.report(1, 2);
    game.session.local_connect_status[2].last_frame = Frame::new(70);
    assert_eq!(game.view(1, 2), (false, Frame::new(70)));
}

#[test]
fn a_lone_report_about_a_player_that_went_silent_or_said_goodbye_stays_open() {
    let mut game = Match::new(DisconnectBehavior::ContinueWithout);
    game.report(1, 2);
    game.wait(Duration::from_secs(1));
    assert_eq!(game.view(1, 2), DOUBTED);
    game.endpoint(2).hear_for_tests();
    game.endpoint(2).report_disconnect_for_tests();
    assert_eq!(game.view(1, 2), DOUBTED);
}

#[test]
fn a_lone_report_about_a_player_whose_link_closed_stays_open() {
    let mut game = Match::new(DisconnectBehavior::ContinueWithout);
    game.report(1, 2);
    game.wait(SUSPECT_FOR);
    game.endpoint(2).hear_for_tests();
    game.endpoint(2).disconnect();
    assert_eq!(game.view(1, 2), DOUBTED);
}

#[test]
fn the_lowest_frame_that_a_machine_names_counts() {
    let player = PlayerHandle::new(2);
    let mut game = Match::new(DisconnectBehavior::ContinueWithout);
    for frame in [45, 40, 47] {
        let frame = Frame::new(frame);
        game.endpoint(1).report_removal_for_tests(player, frame);
    }
    game.report(3, 2);
    assert_eq!(game.view(1, 2), BELIEVED);
}

/// Only for a removal that the peer reports, and only upwards.
#[test]
fn the_agreed_cut_corrects_an_earlier_frame() {
    let player = PlayerHandle::new(2);
    let mut game = Match::new(DisconnectBehavior::ContinueWithout);
    let endpoint = game.endpoint(1);
    endpoint.correct_removal_frame(player, RECEIVED);
    assert_eq!(endpoint.peer_connect_status(player).last_frame, Frame::NULL);
    endpoint.report_removal_for_tests(player, CLAIMED);
    endpoint.accept_removal_report(player, false);
    endpoint.correct_removal_frame(player, Frame::new(30));
    assert_eq!(endpoint.peer_connect_status(player).last_frame, CLAIMED);
    endpoint.correct_removal_frame(player, RECEIVED);
    assert_eq!(endpoint.peer_connect_status(player).last_frame, RECEIVED);
}

#[test]
fn a_report_about_this_session_is_refuted_at_once() {
    let mut game = Match::new(DisconnectBehavior::ContinueWithout);
    game.report(1, 0);
    game.report(2, 0);
    game.report(3, 0);
    assert_eq!(game.view(1, 0), REFUTED);
}

#[test]
fn the_word_of_two_machines_counts_even_after_a_refutation() {
    let mut game = Match::new(DisconnectBehavior::ContinueWithout);
    game.report(1, 2);
    game.wait(SUSPECT_FOR);
    game.endpoint(2).hear_for_tests();
    assert_eq!(game.view(1, 2), REFUTED);
    game.report(3, 2);
    // The frame that the refuted reporter stands for never falls.
    assert_eq!(game.view(1, 2), (true, RECEIVED));
    assert_eq!(game.view(3, 2), BELIEVED);

    // The game went on past the claimed frame. It took no part in this removal, so it stops, and
    // does not play on with inputs that the others do not have.
    game.session.state = SessionState::Running;
    game.session.update_player_disconnects();
    assert_eq!(game.session.current_state(), SessionState::Synchronizing);
}

#[test]
fn a_machine_whose_report_was_accepted_is_still_a_witness() {
    let mut game = Match::new(DisconnectBehavior::ContinueWithout);
    game.report(1, 2);
    game.endpoint(1)
        .accept_removal_report(PlayerHandle::new(2), false);
    game.report(3, 2);
    assert_eq!(game.view(3, 2), BELIEVED);
}

#[test]
fn a_machine_that_left_is_no_witness() {
    let mut game = Match::new(DisconnectBehavior::ContinueWithout);
    game.report(1, 2);
    game.endpoint(1).disconnect();
    game.report(3, 2);
    assert_eq!(game.view(3, 2), DOUBTED);
}

#[test]
fn a_report_about_a_player_that_this_session_removed_counts() {
    let mut game = Match::new(DisconnectBehavior::ContinueWithout);
    game.session.local_connect_status[2].disconnected = true;
    game.report(1, 2);
    assert_eq!(game.view(1, 2), BELIEVED);
}

#[test]
fn one_report_is_enough_if_every_removal_ends_the_match() {
    let mut game = Match::new(DisconnectBehavior::Halt);
    game.report(1, 2);
    assert_eq!(game.view(1, 2), BELIEVED);
}

#[test]
fn an_accepted_report_never_names_a_frame_below_an_earlier_one() {
    let mut game = Match::new(DisconnectBehavior::ContinueWithout);
    let earlier = Frame::new(45);
    let status = crate::network::messages::ConnectionStatus {
        disconnected: false,
        last_frame: earlier,
        epoch: 0,
    };
    let player = PlayerHandle::new(2);
    game.endpoint(1)
        .set_peer_connect_status_for_tests(player, status);
    game.report(1, 2);
    game.report(3, 2);
    assert_eq!(game.view(1, 2), (true, earlier));
}

/// A new player in the slot starts without the doubts about the old one.
#[cfg(feature = "hot-join")]
#[test]
fn a_reopened_slot_forgets_the_reports() {
    let mut game = Match::new(DisconnectBehavior::ContinueWithout);
    let player = PlayerHandle::new(2);
    game.report(1, 2);
    game.endpoint(1)
        .seed_peer_connect_status_for_reactivation(player, RECEIVED);
    assert!(game.endpoint(1).removal_reports().is_empty());

    game.report(1, 2);
    let status = crate::network::messages::ConnectionStatus {
        disconnected: false,
        last_frame: RECEIVED,
        epoch: 0,
    };
    game.endpoint(1)
        .seed_peer_connect_status_for_joiner_bootstrap(player, status);
    assert!(game.endpoint(1).removal_reports().is_empty());
}
