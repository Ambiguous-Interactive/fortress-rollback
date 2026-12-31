//! The rule for copies, checked over every case of one input and two versions.

use super::{
    chosen, supported, Input, InputRequest, Late, Limit, Missing, RelayedInput, Trust,
    ANSWERS_AT_ONCE, MAX_BYTES, TRUST_ONE_AFTER,
};
use crate::frame_info::PlayerInput;
use crate::network::messages::{ConnectionStatus, DropPrepare};
use crate::sessions::coordinated_drop::DeferredDropPrepare;
#[cfg(feature = "hot-join")]
use crate::{network::messages::StateSnapshot, sessions::p2p_session::NPeerServe};
use crate::{
    Config, Frame, Message, NonBlockingSocket, P2PSession, PlayerHandle, PlayerType,
    SessionBuilder, SessionState,
};
use smallvec::smallvec;
use std::collections::BTreeMap;
#[cfg(feature = "hot-join")]
use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;
use web_time::Instant;

const TRUE_INPUT: &[u8] = &[0];
const FORGED: &[u8] = &[1];

/// Every way in which `machines` can each send one of two versions, or nothing: because they have no
/// copy, crashed, or their packets are lost.
fn all_offers(machines: usize) -> impl Iterator<Item = Vec<Option<&'static [u8]>>> {
    (0..3_usize.pow(machines as u32)).map(move |case| {
        (0..machines)
            .map(|machine| match case / 3_usize.pow(machine as u32) % 3 {
                0 => None,
                1 => Some(TRUE_INPUT),
                _ => Some(FORGED),
            })
            .collect()
    })
}

fn choose(offers: &[Option<&'static [u8]>]) -> Option<&'static [u8]> {
    let copies: Vec<_> = offers.iter().flatten().copied().collect();
    chosen(&copies, offers.len() < 2)
}

/// The author is honest, so every honest machine has the true input. One of the others lies.
#[test]
fn with_four_or_more_machines_one_liar_cannot_forge_an_input() {
    for others in 2..=6 {
        for liar in 0..others {
            for offers in all_offers(others) {
                let honest_are_true = offers
                    .iter()
                    .enumerate()
                    .all(|(machine, offer)| machine == liar || *offer != Some(FORGED));
                if honest_are_true {
                    assert_ne!(choose(&offers), Some(FORGED), "liar {liar}: {offers:?}");
                }
            }
        }
    }
}

/// The author keeps its input from the victim. Two honest copies are enough, whatever else arrives.
#[test]
fn two_honest_copies_end_the_wait_despite_a_liar_and_lost_votes() {
    for others in 2..=6 {
        for offers in all_offers(others) {
            let copies = |version| offers.iter().filter(|it| **it == Some(version)).count();
            if copies(TRUE_INPUT) >= 2 && copies(FORGED) < 2 {
                assert_eq!(choose(&offers), Some(TRUE_INPUT), "{offers:?}");
            }
            // An author that sent both versions around does not stop the match either.
            let enough = copies(TRUE_INPUT) >= 2 || copies(FORGED) >= 2;
            assert_eq!(choose(&offers).is_some(), enough, "{offers:?}");
        }
    }
}

/// With three machines no rule can do both: a victim sees the same messages if the author keeps its
/// input back, and if the author is slow and the third machine invents one. The match goes on.
#[test]
fn with_three_machines_the_only_copy_is_taken() {
    assert_eq!(choose(&[Some(TRUE_INPUT)]), Some(TRUE_INPUT));
    assert_eq!(choose(&[Some(FORGED)]), Some(FORGED));
    assert_eq!(choose(&[None]), None);
    // Not before the author had its time.
    assert_eq!(chosen(&[TRUE_INPUT], false), None);
}

#[test]
fn a_report_counts_up_to_the_frame_that_two_machines_saw() {
    let frames = |frames: [i32; 3]| frames.into_iter().map(Frame::new).collect();
    assert_eq!(supported(frames([5, 90, 7]), false), Some(Frame::new(7)));
    assert_eq!(supported(frames([5, 90, 7]), true), Some(Frame::new(90)));
    assert_eq!(supported(smallvec![Frame::new(5)], false), None);
    assert_eq!(supported(smallvec![], true), None);
}

/// Frames that trickle in do not hide that a player is behind.
#[test]
fn late_counts_until_the_first_missing_frame_arrives() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut late = Late::default();
    let mut by = |heard, now, have, want| {
        let by = late.by(at(heard), at(now), Frame::new(have), Frame::new(want));
        by.as_millis()
    };
    assert_eq!(by(0, 0, 9, 9), 0);
    assert_eq!(by(10, 10, 9, 20), 0);
    assert_eq!(by(200, 200, 19, 40), 190);
    // The peer says nothing at all, which is not the same as holding inputs back.
    assert_eq!(by(200, 900, 19, 90), 190);
    assert_eq!(by(910, 910, 20, 90), 0);
    assert_eq!(by(940, 940, 89, 95), 30);
    assert_eq!(by(950, 950, 95, 95), 0);
}

/// An honest player asks once per interval or less, and its requests can bunch up on the way.
#[test]
fn an_honest_asker_never_meets_the_limit() {
    let interval = Duration::from_micros(12_500);
    let start = Instant::now();
    for (steps, spacing) in [(1, 12_500), (1, 16_667), (ANSWERS_AT_ONCE, 16_667)] {
        let mut limit = Limit { paid_until: start };
        for request in 0..10_000_u32 {
            // Each group arrives together, at the time of its last request.
            let at = (request / steps * steps + steps - 1) * spacing;
            let at = start + Duration::from_micros(u64::from(at));
            assert!(limit.allows(at, interval), "request {request} by {steps}");
        }
    }
}

/// The loop in the user guide polls about once per millisecond, and each poll can hold a request.
#[test]
fn a_flood_of_requests_gets_one_answer_per_interval() {
    let interval = Duration::from_micros(6_250);
    let start = Instant::now();
    let mut limit = Limit { paid_until: start };
    let answers = (0..10_000)
        .filter(|&millis| limit.allows(start + Duration::from_millis(millis), interval))
        .count();
    assert_eq!(answers, 1600 + ANSWERS_AT_ONCE as usize - 1);
    // A long pause saves up no more than that.
    let later = start + Duration::from_secs(600);
    let answers = (0..100).filter(|_| limit.allows(later, interval)).count();
    assert_eq!(answers, ANSWERS_AT_ONCE as usize);
}

/// 32 bytes, so that [`MAX_BYTES`] is a whole number of frames that the input queue can hold.
struct WideConfig;

impl Config for WideConfig {
    type Input = [u64; 4];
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

const ASKER: PlayerHandle = PlayerHandle::new(1);
const AUTHOR: PlayerHandle = PlayerHandle::new(2);

/// Four machines. This one is player 0, and holds `frames` inputs of [`AUTHOR`].
fn session(frames: i32) -> P2PSession<WideConfig> {
    let mut builder = SessionBuilder::<WideConfig>::new()
        .with_num_players(4)
        .unwrap()
        .add_player(PlayerType::Local, PlayerHandle::new(0))
        .unwrap();
    for player in 1..4 {
        let addr = (Ipv4Addr::LOCALHOST, 7000 + player as u16).into();
        builder = builder
            .add_player(PlayerType::Remote(addr), PlayerHandle::new(player))
            .unwrap();
    }
    let mut session = builder.start_p2p_session(NoSocket).unwrap();
    for endpoint in session.player_reg.remotes.values_mut() {
        endpoint.force_running_for_tests();
    }
    session.state = SessionState::Running;
    for frame in 0..frames {
        let input = PlayerInput::new(Frame::new(frame), [u64::MAX; 4]);
        session.sync_layer.add_remote_input(AUTHOR, input);
    }
    session.local_connect_status[2].last_frame = Frame::new(frames - 1);
    session
}

fn ask(frame: i32) -> InputRequest {
    InputRequest {
        player: 2,
        frame: Frame::new(frame),
    }
}

#[test]
fn an_answer_holds_as_many_frames_as_fit() {
    let width = crate::network::codec::encode(&[u64::MAX; 4]).unwrap().len();
    let fit = MAX_BYTES / width;
    assert_eq!(
        fit * width,
        MAX_BYTES,
        "the limit is a whole number of frames"
    );
    for (held, sent) in [
        (3, 3),
        (fit - 1, fit - 1),
        (fit, fit),
        (fit + 1, fit),
        (fit + 9, fit),
    ] {
        let session = session(held as i32);
        let answer = session.relayed_input(ASKER, ask(0)).unwrap();
        assert_eq!(answer.input.bytes.len(), sent * width, "{held} frames held");
        assert_eq!(answer.input.start_frame, Frame::new(0));
        // Its bytes stand alone.
        assert!(answer.input.blank_reference);
    }
    let answer = session(9).relayed_input(ASKER, ask(7)).unwrap();
    assert_eq!(answer.input.bytes.len(), 2 * width);
    assert_eq!(answer.input.start_frame, Frame::new(7));
}

/// The limit counts for one asker and one author, whichever of its players the request names.
#[test]
fn a_flood_does_not_use_up_the_answers_for_others() {
    let mut session = session(8);
    let far_ahead = Instant::now() + Duration::from_secs(60);
    let used_up = Limit {
        paid_until: far_ahead,
    };
    session.input_relay.limits.insert((ASKER, AUTHOR), used_up);
    let other = PlayerHandle::new(3);
    for asker in [ASKER, other] {
        let endpoint = session.endpoint_of_mut(asker).unwrap();
        endpoint.request_input_for_tests(ask(0));
    }
    session.answer_input_requests();
    let limits = &session.input_relay.limits;
    assert_eq!(limits[&(ASKER, AUTHOR)].paid_until, far_ahead);
    assert!(limits.contains_key(&(other, AUTHOR)));
    let sent = |session: &mut P2PSession<WideConfig>, player| {
        let endpoint = session.endpoint_of_mut(player).unwrap();
        endpoint.queued_kinds_for_tests()
    };
    let relayed = crate::MessageKind::RelayedInput;
    assert!(!sent(&mut session, ASKER).contains(&relayed));
    assert!(sent(&mut session, other).contains(&relayed));
}

/// Before the author's first input there is no answer, and the request costs the asker nothing.
#[test]
fn only_answers_count_for_the_limit() {
    let mut session = session(8);
    let mut ask_for = |frame| {
        let endpoint = session.endpoint_of_mut(ASKER).unwrap();
        endpoint.request_input_for_tests(ask(frame));
        session.answer_input_requests();
        session.input_relay.limits.len()
    };
    assert_eq!(ask_for(Frame::NULL.as_i32()), 0);
    assert_eq!(ask_for(0), 1);
}

#[test]
fn a_session_that_does_not_run_answers_nobody() {
    for (state, waiting) in [(SessionState::Running, 0), (SessionState::Synchronizing, 1)] {
        let mut session = session(8);
        session.state = state;
        let endpoint = session.endpoint_of_mut(ASKER).unwrap();
        endpoint.request_input_for_tests(ask(0));
        session.drive_input_relay();
        let endpoint = session.endpoint_of_mut(ASKER).unwrap();
        assert_eq!(endpoint.take_input_requests().count(), waiting, "{state:?}");
    }
}

/// A copy that nobody asked for may be old, or part of a flood.
#[test]
fn a_copy_counts_only_after_a_request_and_not_from_its_author() {
    for (from, asked, taken) in [(ASKER, true, 1), (ASKER, false, 0), (AUTHOR, true, 0)] {
        let mut session = session(8);
        let missing = Missing {
            asked_at: asked.then(Instant::now),
            ..Missing::default()
        };
        session.input_relay.missing.insert(AUTHOR, missing);
        let copy = RelayedInput {
            player: 2,
            input: Input::default(),
        };
        let endpoint = session.endpoint_of_mut(from).unwrap();
        endpoint.relay_input_for_tests(&copy);
        session.recover_withheld_inputs();
        let offers = &session.input_relay.missing[&AUTHOR].offers;
        assert_eq!(offers.len(), taken, "from {from}, asked: {asked}");
    }
}

/// Each sign of a removal is enough.
#[test]
fn nothing_is_recovered_while_a_removal_is_near() {
    let recovers = |change: fn(&mut P2PSession<WideConfig>)| {
        let mut session = session(8);
        change(&mut session);
        session.recover_withheld_inputs();
        !session.input_relay.missing.is_empty()
    };
    assert!(recovers(|_| {}));
    assert!(!recovers(|session| {
        session.begin_coordinated_drop(AUTHOR).unwrap();
        assert!(session.coordinated_drop.active.is_some());
    }));
    assert!(!recovers(|session| {
        session.coordinated_drop.queued.insert(AUTHOR);
    }));
    assert!(!recovers(|session| {
        let prepare = DropPrepare::default();
        let source = None;
        let deferred = DeferredDropPrepare { prepare, source };
        session
            .coordinated_drop
            .deferred_prepares
            .push_back(deferred);
    }));
}

/// With four machines the removal and the last frame must both match, in two copies.
#[test]
fn only_two_copies_of_the_agreed_removal_complete_it() {
    let gone = |disconnected, last_frame| ConnectionStatus {
        disconnected,
        last_frame: Frame::new(last_frame),
        epoch: 0,
    };
    let accepted = |copies: &[ConnectionStatus]| {
        let mut session = session(8);
        session.local_connect_status[3] = gone(true, 5);
        let mut offers = BTreeMap::new();
        for (from, copy) in [1, 3].into_iter().zip(copies) {
            let mut input = Input {
                peer_connect_status: vec![ConnectionStatus::default(); 4],
                ..Input::default()
            };
            input.peer_connect_status[3] = *copy;
            offers.insert(PlayerHandle::new(from), input);
        }
        let needed = Trust {
            input: false,
            reports: true,
        };
        let accepted = session.accept_offers(AUTHOR, &offers, needed, Trust::default());
        let endpoint = session.endpoint_of_mut(AUTHOR).unwrap();
        let removed = endpoint
            .peer_connect_status(PlayerHandle::new(3))
            .disconnected;
        assert_eq!(accepted.reports, removed);
        removed
    };
    assert!(accepted(&[gone(true, 5), gone(true, 5)]));
    assert!(!accepted(&[gone(true, 5)]));
    assert!(!accepted(&[gone(true, 5), gone(false, 5)]));
    assert!(!accepted(&[gone(true, 5), gone(true, 6)]));
}

/// Two others answer, and one of them lies. Its word alone never moves a report.
#[test]
fn with_four_machines_one_copy_of_a_report_is_not_enough() {
    let mut session = session(8);
    for _ in 0..60 {
        session.sync_layer.advance_frame();
    }
    for status in &mut session.local_connect_status {
        status.last_frame = Frame::new(60);
    }
    let long_ago = Instant::now().checked_sub(TRUST_ONE_AFTER * 8).unwrap();
    let mut copy = Input {
        peer_connect_status: vec![ConnectionStatus::default(); 4],
        ..Input::default()
    };
    for status in &mut copy.peer_connect_status {
        status.last_frame = Frame::new(40);
    }
    let mut missing = Missing {
        reports: Late(Some((long_ago, Frame::new(60)))),
        offers: BTreeMap::from([(ASKER, copy.clone())]),
        ..Missing::default()
    };
    let mut reported = |missing: &mut Missing| {
        let now = Instant::now();
        session.recover_from(AUTHOR, missing, now).unwrap();
        let endpoint = session.endpoint_of_mut(AUTHOR).unwrap();
        endpoint.peer_connect_status(ASKER).last_frame
    };
    assert_eq!(reported(&mut missing), Frame::NULL);
    missing.offers.insert(PlayerHandle::new(3), copy);
    assert_eq!(reported(&mut missing), Frame::new(40));
}

/// Many requests have brought nothing, so the session asks slowly. But not in the first second after
/// the author stopped its inputs or its reports.
#[test]
fn a_player_asks_at_full_speed_when_the_author_has_just_fallen_silent() {
    let asks = |late_inputs: bool, late_reports: bool, input_ago: u64, report_ago: u64| {
        let mut session = session(8);
        for _ in 0..60 {
            session.sync_layer.advance_frame();
        }
        let now = Instant::now();
        let ago = |millis| now.checked_sub(Duration::from_millis(millis)).unwrap();
        let endpoint = session.endpoint_of_mut(AUTHOR).unwrap();
        endpoint.seed_last_news_for_tests(ago(input_ago), ago(report_ago));
        if !late_reports {
            for player in 0..4 {
                let status = ConnectionStatus {
                    last_frame: Frame::new(60),
                    ..ConnectionStatus::default()
                };
                endpoint.set_peer_connect_status_for_tests(PlayerHandle::new(player), status);
            }
        }
        let late = |is_late: bool| Late(is_late.then(|| (ago(5000), Frame::new(60))));
        let mut missing = Missing {
            inputs: late(late_inputs),
            reports: late(late_reports),
            asked_at: Some(ago(50)),
            useless_requests: 1000,
            ..Missing::default()
        };
        session.recover_from(AUTHOR, &mut missing, now).unwrap();
        missing.asked_at == Some(now)
    };
    assert!(asks(true, false, 200, 200));
    assert!(asks(true, false, 200, 0));
    assert!(!asks(true, false, 0, 200), "its inputs still arrive");
    assert!(!asks(true, false, 1500, 200), "silent for long");
    assert!(asks(false, true, 0, 200));
    assert!(!asks(false, true, 200, 0), "its reports still arrive");
    assert!(!asks(false, true, 200, 1500), "silent for long");
}

/// After ten seconds without a request, a needed copy is asked for at full speed again.
#[test]
fn a_long_pause_forgets_useless_requests() {
    let requests_left = |pause: u64| {
        let mut session = session(8);
        for _ in 0..60 {
            session.sync_layer.advance_frame();
        }
        let now = Instant::now();
        let ago = |seconds| now.checked_sub(Duration::from_secs(seconds)).unwrap();
        let mut missing = Missing {
            inputs: Late(Some((ago(20), Frame::new(60)))),
            asked_at: Some(ago(pause)),
            useless_requests: 1000,
            ..Missing::default()
        };
        session.recover_from(AUTHOR, &mut missing, now).unwrap();
        missing.useless_requests
    };
    assert_eq!(requests_left(9), 1001);
    assert_eq!(requests_left(10), 1);
}

/// A host stands still while it waits for the frame of its snapshot. So it asks for a missing input
/// up to that frame, although it is only two frames behind (#1338).
#[cfg(feature = "hot-join")]
#[test]
fn a_host_that_waits_for_its_snapshot_asks_at_once() {
    let asks = |snapshot_frame: Option<i32>, sent: bool, late_inputs: bool| {
        let mut session = session(8);
        for _ in 0..9 {
            session.sync_layer.advance_frame();
        }
        let now = Instant::now();
        let ago = |millis| now.checked_sub(Duration::from_millis(millis)).unwrap();
        let endpoint = session.endpoint_of_mut(AUTHOR).unwrap();
        for player in 0..4 {
            let status = ConnectionStatus {
                last_frame: Frame::new(7),
                ..ConnectionStatus::default()
            };
            endpoint.set_peer_connect_status_for_tests(PlayerHandle::new(player), status);
        }
        session.hot_join.npeer = snapshot_frame.map(|frame| NPeerServe {
            handle: PlayerHandle::new(3),
            joiner_addr: (Ipv4Addr::LOCALHOST, 7003).into(),
            snapshot_frame: Frame::new(frame),
            activation_frame: Frame::new(frame + 1),
            snapshot: sent.then(|| StateSnapshot {
                frame: Frame::new(frame),
                num_players: 4,
                state_bytes: Vec::new(),
                bridge_inputs: Vec::new(),
                bridge_statuses: Vec::new(),
                checksum: None,
                certified_dropped: Vec::new(),
                checksum_basis: crate::network::messages::ChecksumBasis::none(),
            }),
            joiner_acked: false,
            survivors: BTreeSet::new(),
            pending_acks: BTreeSet::new(),
            polls_since_serve: 0,
        });
        let late = |is_late: bool| Late(is_late.then(|| (ago(5000), Frame::new(8))));
        let mut missing = Missing {
            inputs: late(late_inputs),
            reports: late(!late_inputs),
            ..Missing::default()
        };
        session.recover_from(AUTHOR, &mut missing, now).unwrap();
        missing.asked_at.is_some()
    };
    for late_inputs in [true, false] {
        assert!(asks(Some(8), false, late_inputs), "it misses frame 8");
        assert!(
            !asks(Some(7), false, late_inputs),
            "it has all up to frame 7"
        );
        assert!(!asks(Some(8), true, late_inputs), "the snapshot is sent");
        assert!(!asks(None, false, late_inputs), "no join");
    }
}
