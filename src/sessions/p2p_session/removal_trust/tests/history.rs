use super::*;
use crate::network::messages::DropOperationId;

const NOTHING: Frame = Frame::NULL;

const fn frame(number: i32) -> Frame {
    Frame::new(number)
}

/// This session has the true inputs up to the cut, and voted.
fn voted(players: u16) -> Removal {
    let mut game = Removal::at_cut(players, 0);
    game.install(3, &TRUE);
    game.count(0);
    game
}

/// Frame 3 is the first one that another survivor handed over.
fn got_from_another(game: &mut Removal, first: Frame) {
    let target = PlayerHandle::new(usize::from(game.target()));
    game.session.removal_note_handed_over(target, first);
}

impl Removal {
    /// `player` reports its inputs up to `through`, and that it confirmed those up to `confirmed`.
    fn has(&mut self, player: u16, through: i32, confirmed: i32) {
        self.claims(player, frame(through));
        self.reported(player).exposed_confirmed = frame(confirmed);
    }

    fn reported(&mut self, player: u16) -> &mut DropReport {
        self.active().reports.get_mut(&player).unwrap()
    }

    fn own_history(&self, cut: Frame) -> DropHistory {
        let active = self.session.coordinated_drop.active.as_ref().unwrap();
        self.session.removal_own_history(active, cut)
    }

    fn counts(&self, voter: u16) -> bool {
        let active = self.session.coordinated_drop.active.as_ref().unwrap();
        self.session.removal_vote_counts(active, voter)
    }

    fn shared_cut(&mut self) -> Option<Frame> {
        Session::removal_shared_cut(self.active())
    }
}

#[test]
fn a_history_digest_covers_every_input_of_every_target() {
    let mut game = Removal::at_cut(5, 0);
    game.install(3, &TRUE);
    let target = |handle| DropTarget {
        handle,
        generation: 0,
    };
    let digest = |game: &Removal, targets: &[DropTarget], start, cut| {
        game.session
            .removal_history_digest(targets, frame(start), frame(cut))
    };
    let one = [target(4)];
    for (start, cut, values) in [
        (0, 5, &[0, 1, 2, 3, 4, 5][..]),
        (3, 5, &TRUE),
        (5, 5, &[5]),
        (0, 0, &[0]),
    ] {
        let expected = game.history(frame(start), values).digest;
        assert_eq!(
            digest(&game, &one, start, cut),
            Some(expected),
            "{start}..{cut}"
        );
    }
    for (start, cut) in [(5, 4), (-1, 3), (3, 6), (6, 6)] {
        assert_eq!(digest(&game, &one, start, cut), None, "{start}..{cut}");
    }

    let two = [target(3), target(4)];
    assert_eq!(digest(&game, &two, 3, 5), None, "no input of player 3");
    let layer = &mut game.session.sync_layer;
    let inputs: Vec<_> = (0..6).map(|it| PlayerInput::new(frame(it), 9)).collect();
    layer
        .install_missing_backfill(PlayerHandle::new(3), &inputs)
        .unwrap();
    let both = digest(&game, &two, 3, 5);
    assert!(both.is_some() && both != digest(&game, &one, 3, 5));
}

#[test]
fn a_vote_starts_at_the_first_frame_that_somebody_may_lack_or_earlier() {
    type Change = fn(&mut Removal);
    let rows: [(&str, Change, i32); 9] = [
        ("all have the frames up to 2 and can read them", |_| {}, 2),
        (
            "player 1 can only read frame 1 and later",
            |game| {
                game.active().held_at = frame(0);
                game.reported(1).receipts[0].available_from = frame(1);
            },
            1,
        ),
        (
            "player 1 can only read frame 4 and later, and player 2 lacks frame 3",
            |game| {
                game.has(1, 5, 0);
                game.reported(1).receipts[0].available_from = frame(4);
            },
            3,
        ),
        (
            "the same, but nobody lacks anything",
            |game| {
                for player in 0..4 {
                    game.has(player, 5, 0);
                }
                game.reported(1).receipts[0].available_from = frame(4);
            },
            4,
        ),
        (
            "nobody can read a frame that player 1 claims first",
            |game| {
                for player in 0..4 {
                    game.has(player, 9, 0);
                }
                game.reported(1).receipts[0].available_from = frame(9);
            },
            5,
        ),
        (
            "a report is missing, and it may show who lacks more",
            |game| {
                game.active().held_at = frame(1);
                game.reported(1).receipts[0].available_from = frame(2);
                game.active().reports.remove(&2);
            },
            1,
        ),
        (
            "nothing is confirmed, and a report is missing",
            |game| {
                game.active().held_at = NOTHING;
                game.active().reports.remove(&2);
            },
            0,
        ),
        (
            "player 1 has nothing",
            |game| {
                game.active().held_at = NOTHING;
                game.claims(1, NOTHING);
                game.reported(3).receipts[0].available_from = frame(2);
            },
            0,
        ),
        (
            "this session confirmed frame 4",
            |game| game.active().held_at = frame(4),
            4,
        ),
    ];
    for (text, change, start) in rows {
        let mut game = Removal::at_cut(5, 0);
        game.install(3, &TRUE);
        change(&mut game);
        let inputs = [0, 1, 2, 3, 4, 5];
        let first = usize::try_from(start).unwrap();
        let expected = game.history(frame(start), &inputs[first..]);
        assert_eq!(game.own_history(CUT), expected, "{text}");
        assert_eq!(game.own_history(CUT + 1), DropHistory::NONE, "{text}");
    }
}

/// A session that joined has no earlier inputs.
#[test]
fn a_vote_starts_no_earlier_than_the_own_inputs() {
    let mut game = Removal::connected(5, 0);
    let target = PlayerHandle::new(usize::from(game.target()));
    game.session.start_coordinated_drop(target, false).unwrap();
    game.active().held_at = NOTHING;
    assert_eq!(game.own_history(CUT), DropHistory::NONE);
}

#[test]
fn the_own_word_about_inputs_beats_a_relayed_one() {
    let mut game = Removal::at_cut(5, 0);
    let mut hear = |from: u16, about: u16, value: u8| {
        let report = game.report(about, DropReportStage::Ready, CUT, value);
        game.session.removal_note_history(&report, Some(from));
        let shown = game.active().trust.shown.get(&about).copied();
        let of = |value: u8, game: &Removal| game.history(CUT, &[value]);
        shown.map(|it| {
            let value = (0..9)
                .find(|&value| of(value, &game) == it.history)
                .unwrap();
            (it.cut, value, it.direct)
        })
    };
    assert_eq!(hear(1, 2, 5), Some((CUT, 5, false)));
    assert_eq!(hear(3, 2, 6), Some((CUT, 6, false)));
    assert_eq!(hear(2, 2, 7), Some((CUT, 7, true)));
    assert_eq!(hear(3, 2, 6), Some((CUT, 7, true)));
    assert_eq!(hear(2, 2, 8), Some((CUT, 8, true)));
    assert_eq!(hear(1, 0, 8), None, "nobody tells this session what it has");
}

#[test]
fn a_vote_that_is_sent_again_shows_the_same_inputs() {
    let mut game = Removal::at_cut(5, 0);
    game.count(2);
    let shown = game.history(HAVE + 1, &TRUE);
    let stage = DropReportStage::Ready;
    for (voter, cut, history) in [
        (2, CUT, shown),
        (2, CUT + 1, DropHistory::NONE),
        (1, CUT, DropHistory::NONE),
    ] {
        let expected = DropReport {
            operation: game.active().operation,
            participant: voter,
            stage,
            exposed_confirmed: NOTHING,
            cut,
            cut_digest: 7,
            history,
            receipts: Vec::new(),
        };
        let report = Session::removal_vote_report(game.active(), voter, stage, cut, 7);
        assert_eq!(report, expected);
    }
}

#[test]
fn a_vote_counts_only_if_it_shows_all_that_somebody_else_handed_over() {
    type Change = fn(&mut Removal);
    let rows: [(&str, Change, bool); 10] = [
        ("the same inputs", |game| game.count(1), true),
        ("no vote", |_| {}, false),
        (
            "a vote that shows nothing",
            |game| {
                game.count(1);
                game.active().trust.shown.remove(&1);
            },
            false,
        ),
        (
            "another input before the last one",
            |game| {
                game.count(1);
                game.shows(1, HAVE + 1, &FALSE);
            },
            false,
        ),
        (
            "it shows the inputs of another cut",
            |game| {
                game.count(1);
                game.shows(1, HAVE + 1, &[3, 4]);
            },
            false,
        ),
        (
            "it starts where this session cannot check it",
            |game| {
                game.count(1);
                game.shows(1, NOTHING, &[9, 0, 1, 2, 3, 4, 5]);
            },
            false,
        ),
        (
            "only the last one, and this session has all from the player itself",
            |game| {
                game.count(1);
                game.shows(1, CUT, &[5]);
            },
            true,
        ),
        (
            "only the last one, but frame 4 was handed over",
            |game| {
                got_from_another(game, CUT - 1);
                game.count(1);
                game.shows(1, CUT, &[5]);
            },
            false,
        ),
        (
            "it starts at the first one that was handed over",
            |game| {
                got_from_another(game, CUT);
                got_from_another(game, CUT - 1);
                got_from_another(game, CUT);
                game.count(1);
                game.shows(1, CUT - 1, &[4, 5]);
            },
            true,
        ),
        (
            "an earlier attempt handed over frame 3",
            |game| {
                got_from_another(game, HAVE + 1);
                game.count(1);
                game.shows(1, CUT - 1, &[4, 5]);
            },
            false,
        ),
    ];
    for (text, change, counts) in rows {
        let mut game = voted(5);
        change(&mut game);
        assert_eq!(game.counts(1), counts, "{text}");
        assert!(game.counts(0), "{text}, its own vote");
    }
    // What somebody handed over of a player that is not removed now says nothing.
    let mut game = voted(5);
    let handle = PlayerHandle::new(1);
    game.session.removal_note_handed_over(handle, HAVE);
    game.count(1);
    game.shows(1, CUT, &[5]);
    assert!(game.counts(1));
}

/// Two votes of three. Player 2 voted for something else, and player 1 like this session.
#[test]
fn a_different_vote_may_win_unless_it_contradicts_the_removed_player() {
    type Change = fn(&mut Removal);
    let rows: [(&str, Change, bool); 15] = [
        ("no vote", |_| {}, false),
        (
            "for an earlier cut, true inputs",
            |game| game.vote(2, CUT - 1, 4),
            true,
        ),
        ("relayed", |game| game.vote_from(1, 2, CUT - 1, 4), false),
        (
            "a false input, but player 2 may have got it from another one",
            |game| game.vote(2, CUT - 1, 9),
            true,
        ),
        (
            "a false input, and player 2 says it has all",
            |game| {
                game.claims(2, CUT - 1);
                game.vote(2, CUT - 1, 9);
            },
            false,
        ),
        (
            "the same, but it says that it lacks the last one",
            |game| {
                game.claims(2, CUT - 2);
                game.vote(2, CUT - 1, 9);
            },
            true,
        ),
        (
            "a false input that all had",
            |game| {
                game.active().held_at = CUT - 1;
                game.vote(2, CUT - 1, 9);
            },
            false,
        ),
        (
            "a false input after the ones that all had",
            |game| {
                game.active().held_at = CUT - 2;
                game.vote(2, CUT - 1, 9);
            },
            true,
        ),
        (
            "a false input, but this session has its own from another one",
            |game| {
                got_from_another(game, CUT);
                game.claims(2, CUT - 1);
                game.vote(2, CUT - 1, 9);
            },
            true,
        ),
        (
            "the same, and it got only a later one from there",
            |game| {
                got_from_another(game, CUT + 1);
                game.claims(2, CUT - 1);
                game.vote(2, CUT - 1, 9);
            },
            false,
        ),
        (
            "a false one before the last, and player 2 says it has all",
            |game| {
                game.claims(2, CUT);
                game.vote(2, CUT - 1, 4);
                game.shows(2, HAVE + 1, &[7, 4]);
            },
            false,
        ),
        (
            "true ones, and player 2 says it has all",
            |game| {
                game.claims(2, CUT);
                game.vote(2, CUT - 1, 4);
                game.shows(2, HAVE + 1, &[3, 4]);
            },
            true,
        ),
        (
            "it shows only something about another cut",
            |game| {
                game.claims(2, CUT);
                game.vote(2, CUT - 1, 4);
                game.shows(2, HAVE + 1, &FALSE);
            },
            true,
        ),
        (
            "the same cut, a false input, and player 2 says it has all",
            |game| {
                game.claims(2, CUT);
                game.vote(2, CUT, 9);
            },
            false,
        ),
        (
            "the same cut, and it does not show enough to count",
            |game| {
                game.claims(2, CUT);
                game.vote(2, CUT, 5);
                game.active().trust.shown.remove(&2);
            },
            false,
        ),
    ];
    for (text, change, may_win) in rows {
        let mut game = voted(4);
        change(&mut game);
        game.pass(ms(5000));
        assert_eq!(game.may_win(2), may_win, "{text}");
        assert!(!game.may_win(1), "{text}, player 1");
    }
    let mut game = voted(4);
    game.vote(2, CUT - 1, 4);
    game.active().cut = None;
    assert!(!game.may_win(2), "this session has no cut");
}

/// This session lacks the inputs for it, so it cannot check. An honest voter hands them over.
#[test]
fn a_vote_that_cannot_be_checked_may_win_for_a_second() {
    let mut game = Removal::at_cut(4, 0);
    game.vote(2, CUT + 1, 6);
    game.wait(ms(999));
    assert!(game.may_win(2));
    game.wait(ms(1));
    assert!(!game.may_win(2));
    game.active().trust.proved.insert(2);
    assert!(game.may_win(2));
}

#[test]
fn only_the_new_frames_of_a_chunk_count_as_handed_over() {
    let mut game = Removal::at_cut(5, 0);
    let chunk = game.chunk(1, &TRUE);
    for (installed, first) in [
        (3, Some(3)),
        (2, Some(4)),
        (1, Some(5)),
        (0, None),
        (4, None),
    ] {
        let expected = first.map(frame);
        assert_eq!(
            Session::removal_first_new_frame(&chunk, installed),
            expected
        );
    }
}

#[test]
fn installed_inputs_of_another_survivor_count_as_handed_over() {
    let mut game = Removal::at_cut(5, 2);
    game.receive(1, &TRUE);
    game.vouches(3, &TRUE);
    game.session.coordinated_drop_install_backfill().unwrap();
    let handed_over = &game.session.coordinated_drop.handed_over;
    assert_eq!(handed_over.get(&PlayerHandle::new(4)), Some(&(HAVE + 1)));
}

/// One that votes late has to see who has the same inputs, or it never commits.
#[test]
fn a_session_that_committed_still_shows_its_inputs() {
    let mut game = voted(5);
    got_from_another(&mut game, HAVE + 1);
    game.count(1);
    game.count(2);
    game.active().phase = CoordinatedDropPhase::Ready;
    let commit = game.commit(CUT);
    game.session.coordinated_drop_apply_commit(commit).unwrap();
    assert!(game.session.coordinated_drop.handed_over.is_empty());
    game.session.coordinated_drop.active = None;
    game.sent();

    let committed = |history| DropReport {
        operation: commit.operation,
        participant: 0,
        stage: DropReportStage::Committed,
        exposed_confirmed: NOTHING,
        cut: CUT,
        cut_digest: commit.cut_digest,
        history,
        receipts: Vec::new(),
    };
    let vote = DropReport {
        participant: 3,
        stage: DropReportStage::Ready,
        ..committed(DropHistory::NONE)
    };
    game.receive_message(3, MessageBody::DropReport(vote));
    let expected = committed(game.history(HAVE + 1, &TRUE));
    let sent = game.sent();
    assert!(
        sent.contains(&(3, MessageBody::DropReport(expected))),
        "{sent:?}"
    );
}

/// With many players, votes of others go out in slices.
#[test]
fn every_vote_and_certificate_that_is_passed_on_shows_its_inputs() {
    use CoordinatedDropPhase::{Committed, Ready};
    for (players, phase) in [(5, Ready), (15, Ready), (5, Committed), (15, Committed)] {
        let text = format!("{players} players, {phase:?}");
        let mut game = voted(players);
        game.count(1);
        game.active().phase = phase;
        let shown = game.history(HAVE + 1, &TRUE);
        let mut told = std::collections::BTreeSet::new();
        game.sent();
        for _ in 0..20 {
            game.pass(ms(16));
            game.session.poll_coordinated_drop();
            let mut own = 0;
            for (to, body) in game.sent() {
                let MessageBody::DropReport(report) = body else {
                    continue;
                };
                let certificate = report.stage == DropReportStage::Committed;
                if certificate || report.stage == DropReportStage::Ready {
                    assert_eq!(report.history, shown, "{text}, {report:?}");
                    told.insert((report.participant, certificate));
                    own += usize::from(to == 1 && report.participant == 0 && !certificate);
                }
            }
            assert!(own > 0, "{text}: the own vote goes out every time");
        }
        let mut expected = vec![(0, false), (1, false)];
        if phase == Committed {
            expected.push((0, true));
        }
        assert_eq!(told, expected.into_iter().collect(), "{text}");
    }
}

#[test]
fn a_leader_chooses_the_last_frame_that_two_claim() {
    type Change = fn(&mut Removal);
    // The four survivors have the inputs up to frames 8, 6, 5 and 7.
    let rows: [(&str, Change, i32); 9] = [
        ("all reports are here", |_| {}, 7),
        (
            "player 0 lacks inputs of a second player on that machine",
            |game| {
                let report = game.active().reports.get_mut(&0).unwrap();
                let mut second = report.receipts[0];
                second.target += 1;
                second.contiguous_through = frame(4);
                report.receipts.push(second);
            },
            6,
        ),
        ("player 1 has as many", |game| game.has(1, 8, 0), 8),
        ("player 1 alone claims more", |game| game.has(1, 20, 20), 8),
        ("player 3 says less", |game| game.has(3, 1, 0), 6),
        (
            "player 3 confirmed more than it has",
            |game| game.has(3, 7, 8),
            8,
        ),
        (
            "a report is missing",
            |game| {
                game.active().reports.remove(&2);
            },
            8,
        ),
        (
            "player 0 is not believed",
            |game| {
                game.active().trust.distrusted.insert(0);
            },
            7,
        ),
        (
            "player 1 is not believed",
            |game| {
                game.active().trust.distrusted.insert(1);
            },
            8,
        ),
    ];
    for (text, change, cut) in rows {
        let mut game = Removal::new(5, 0);
        for (player, through) in [(0, 8), (1, 6), (2, 5), (3, 7)] {
            game.has(player, through, 0);
        }
        change(&mut game);
        assert_eq!(game.shared_cut(), Some(frame(cut)), "{text}");
        // A second leader with the same reports chooses the same.
        game.active().local_participant = 2;
        assert_eq!(game.shared_cut(), Some(frame(cut)), "{text}, led by 2");
        let participants = game.active().participants.clone();
        game.active().trust.distrusted.extend(participants);
        assert_eq!(game.shared_cut(), None, "{text}, but nobody is believed");
    }
}

#[test]
fn with_two_survivors_one_claim_is_enough() {
    for (players, cut) in [(3, 8), (4, 6)] {
        let mut game = Removal::new(players, 0);
        for (player, through) in (0..players - 1).zip([8, 6, 5]) {
            game.has(player, through, 0);
        }
        assert_eq!(game.shared_cut(), Some(frame(cut)), "{players} players");
    }
}

/// The inputs from another survivor may be false, so a second attempt must not claim them. Otherwise
/// a vote would not have to show them.
#[test]
fn an_inventory_ends_before_the_first_frame_that_another_survivor_handed_over() {
    // The first frame that was handed over, the last one that the removed player sent itself after
    // that, and what the inventory claims.
    for (handed_over, received, expected) in [
        (None, 2, (0, 5)),
        (Some(3), 2, (0, 2)),
        (Some(3), 3, (0, 3)),
        (Some(3), 5, (0, 5)),
        (Some(1), 0, (0, 0)),
        (Some(0), -1, (-1, -1)),
    ] {
        let mut game = Removal::connected(5, 0);
        game.install(0, &[0, 1, 2, 3, 4, 5]);
        game.session.local_connect_status[4].last_frame = frame(received);
        if let Some(first) = handed_over {
            got_from_another(&mut game, frame(first));
        }
        let target = PlayerHandle::new(4);
        game.session.start_coordinated_drop(target, false).unwrap();
        let receipt = game.reported(0).receipts[0];
        let actual = (receipt.available_from, receipt.contiguous_through);
        let expected = (frame(expected.0), frame(expected.1));
        assert_eq!(actual, expected, "{handed_over:?}, {received}");
    }
}

/// A relay may have made up the first one (#1317).
#[test]
fn the_first_own_inventory_replaces_a_relayed_one() {
    for (relayed, own) in [(9, 4), (4, 9), (4, 4)] {
        let text = format!("{relayed}, {own}");
        let mut game = Removal::holding(5, 0, &[0, 1, 2]);
        let says = |game: &mut Removal, from: u16, last: i32| {
            let mut report = game.reported(0).clone();
            report.participant = 1;
            report.receipts[0].contiguous_through = frame(last);
            game.receive_message(from, MessageBody::DropReport(report));
            game.reported(1).receipts[0].contiguous_through
        };
        let passed_on = |game: &mut Removal| {
            let mut sent = game.sent().into_iter();
            sent.any(|(_, it)| matches!(it, MessageBody::DropReport(it) if it.participant == 1))
        };
        game.pass(ms(500));
        assert_eq!(says(&mut game, 2, relayed), frame(relayed), "{text}");
        assert!(passed_on(&mut game), "{text}");
        assert_eq!(says(&mut game, 1, own), frame(own), "{text}");
        assert_eq!(passed_on(&mut game), own != relayed, "{text}");
        // Nobody can change its word, neither the author nor a relay.
        assert_eq!(says(&mut game, 1, 5), frame(own), "{text}");
        assert_eq!(says(&mut game, 2, relayed), frame(own), "{text}");
        assert!(!passed_on(&mut game), "{text}");
    }
}

/// The vote of `voter` for the inputs up to [`CUT`], under another number of the same removal.
fn vote_elsewhere(game: &mut Removal, voter: u16, stage: DropReportStage) -> DropReport {
    let mut vote = game.report(voter, stage, CUT, 5);
    vote.history = game.history(HAVE + 1, &TRUE);
    vote.operation.sequence += 1;
    vote
}

#[test]
fn a_vote_under_another_number_is_noted_but_does_not_count() {
    use DropReportStage::{Donor, Inventory, Ready};
    type Change = fn(&mut DropReport);
    let rows: [(&str, DropReportStage, u16, Change, bool); 8] = [
        ("a vote", Ready, 2, |_| {}, true),
        ("a certificate", DropReportStage::Committed, 2, |_| {}, true),
        ("an inventory", Inventory, 2, |_| {}, false),
        ("a voucher", Donor, 2, |_| {}, false),
        ("somebody else says it", Ready, 1, |_| {}, false),
        (
            "the removal of another player",
            Ready,
            2,
            |it| it.operation.target_set_digest += 1,
            false,
        ),
        (
            "with other participants",
            Ready,
            2,
            |it| it.operation.participant_set_digest += 1,
            false,
        ),
        ("no participant", Ready, 7, |it| it.participant = 7, false),
    ];
    for (text, stage, from, change, noted) in rows {
        let mut game = Removal::at_cut(5, 0);
        let mut vote = vote_elsewhere(&mut game, 2, stage);
        change(&mut vote);
        game.session.removal_note_vote_elsewhere(&vote, Some(from));
        let active = game.active();
        let votes: Vec<_> = active.trust.votes.keys().copied().collect();
        let expected = if noted { vec![2] } else { Vec::new() };
        assert_eq!(votes, expected, "{text}");
        assert_eq!(active.trust.shown.contains_key(&2), noted, "{text}");
        assert!(!active.ready.is_counted(2), "{text}");
    }
}

/// The input of a cut, as the one that voted for it sends it.
fn proof(game: &mut Removal, donor: u16) -> DropBackfill {
    DropBackfill {
        range_start: CUT,
        start_frame: CUT,
        ..game.chunk(donor, &[5])
    }
}

#[test]
fn who_voted_shows_its_input_to_one_that_votes_for_another_cut() {
    type Change = fn(&mut Removal, &mut DropReport);
    let other_cut: Change = |_, it| it.cut = CUT - 1;
    let rows: [(&str, u16, Change, bool); 8] = [
        ("another cut", 1, other_cut, true),
        (
            "another cut under another number",
            1,
            |_, it| {
                it.cut = CUT - 1;
                it.operation.sequence += 1;
            },
            true,
        ),
        ("the same cut", 1, |_, _| {}, false),
        ("a relayed vote", 2, other_cut, false),
        (
            "another removal",
            1,
            |_, it| {
                it.cut = CUT - 1;
                it.operation.target_set_digest += 1;
            },
            false,
        ),
        (
            "a certificate",
            1,
            |_, it| {
                it.cut = CUT - 1;
                it.stage = DropReportStage::Committed;
            },
            false,
        ),
        (
            "this session has not voted",
            1,
            |game, it| {
                it.cut = CUT - 1;
                game.active().ready = ReadyTranscripts::default();
            },
            false,
        ),
        (
            "this session knows no cut",
            1,
            |game, it| {
                it.cut = CUT - 1;
                game.active().cut = None;
            },
            false,
        ),
    ];
    for (text, from, change, answers) in rows {
        let mut game = voted(5);
        let mut vote = game.report(1, DropReportStage::Ready, CUT, 5);
        change(&mut game, &mut vote);
        let shown = proof(&mut game, 0);
        game.sent();
        game.session.removal_answer_other_vote(&vote, Some(from));
        let expected = answers.then_some((1, MessageBody::DropBackfill(shown)));
        assert_eq!(game.sent(), Vec::from_iter(expected), "{text}");
    }
}

/// This session committed with 1 and 2, and closed the removal. 2 said so itself, and somebody else
/// said it in the name of 3.
fn closed() -> (Removal, DropReport, DropBackfill) {
    let mut game = voted(5);
    got_from_another(&mut game, HAVE + 1);
    game.count(1);
    game.count(2);
    game.active().phase = CoordinatedDropPhase::Ready;
    let mut vote = game.report(3, DropReportStage::Ready, CUT, 5);
    vote.history = game.history(HAVE + 1, &TRUE);
    let shown = proof(&mut game, 0);
    let commit = game.commit(CUT);
    game.session.coordinated_drop_apply_commit(commit).unwrap();
    let active = game.active();
    active.trust.spoke.insert((2, DropReportStage::Committed));
    active.committed_acks.extend([1, 2, 3]);
    game.pass(ms(1));
    game.session.drive_coordinated_drop();
    assert!(game.session.coordinated_drop.active.is_none());
    game.sent_all();
    (game, vote, shown)
}

#[test]
fn a_closed_session_answers_any_vote_for_the_removal() {
    type Change = fn(&mut DropReport);
    // Whether it sends its certificate, and whether also the input of its cut.
    let rows: [(&str, u16, u16, Change, [bool; 2]); 9] = [
        ("the same vote", 3, 3, |_| {}, [true, false]),
        ("another cut", 3, 3, |it| it.cut = CUT - 1, [true, true]),
        ("a relayed one", 1, 3, |it| it.cut = CUT - 1, [true, false]),
        ("other inputs", 3, 3, |it| it.cut_digest += 1, [true, false]),
        (
            "another number",
            3,
            3,
            |it| it.operation.sequence += 1,
            [true, false],
        ),
        (
            "another cut and number",
            3,
            3,
            |it| {
                it.cut = CUT - 1;
                it.operation.sequence += 1;
            },
            [true, true],
        ),
        (
            "one that did not say that it committed",
            1,
            1,
            |_| {},
            [true, false],
        ),
        (
            "one that committed itself",
            2,
            2,
            |it| it.cut = CUT - 1,
            [false; 2],
        ),
        (
            "another removal",
            3,
            3,
            |it| it.operation.target_set_digest += 1,
            [false; 2],
        ),
    ];
    for (text, from, voter, change, expected) in rows {
        let (mut game, mut vote, shown) = closed();
        vote.participant = voter;
        change(&mut vote);
        game.receive_message(from, MessageBody::DropReport(vote));
        let sent = game.sent_all();
        let certificate = sent
            .iter()
            .any(|(to, it)| *to == from && matches!(it, MessageBody::DropCommit(_)));
        let input = sent.contains(&(from, MessageBody::DropBackfill(shown)));
        assert_eq!([certificate, input], expected, "{text}: {sent:?}");
    }
}

/// A peer can name any first frame, and a slot that somebody joined again shows its last input for
/// every frame before that. Then only this limit ends the digest.
#[cfg(feature = "hot-join")]
#[test]
fn a_digest_covers_no_more_frames_than_a_session_can_hold() {
    let mut game = Removal::connected(4, 0);
    let slots = i32::try_from(game.session.sync_layer.input_ring_slots()).unwrap();
    let layer = &mut game.session.sync_layer;
    let rejoined = PlayerHandle::new(3);
    layer
        .set_reactivation_floor(rejoined, frame(i32::MAX), frame(0))
        .unwrap();
    let targets = [DropTarget {
        handle: 3,
        generation: 0,
    }];
    let digest = |start: i32, cut: i32| {
        game.session
            .removal_history_digest(&targets, frame(start), frame(cut))
    };
    for cut in [slots, 1_000_000, i32::MAX - 1] {
        assert!(digest(cut + 1 - slots, cut).is_some(), "{cut}");
        assert_eq!(digest(cut - slots, cut), None, "{cut}");
        assert_eq!(digest(1, cut).is_some(), cut == slots, "{cut}");
    }
}

/// After a removal that failed, the player itself may have sent the inputs once more.
#[test]
fn a_hand_over_ends_where_the_player_itself_sent_more() {
    for (received, expected) in [(-1, 3), (2, 3), (3, 4), (5, 6)] {
        let mut game = Removal::connected(4, 0);
        got_from_another(&mut game, HAVE + 1);
        game.session.local_connect_status[3].last_frame = frame(received);
        let targets = [DropTarget {
            handle: 3,
            generation: 0,
        }];
        let from = game.session.removal_handed_over_from(&targets);
        assert_eq!(from, Some(frame(expected)), "{received}");
        assert_eq!(game.session.removal_handed_over_from(&[]), None);
    }
}

#[test]
fn a_removal_stays_the_same_under_another_number_or_the_next_generation() {
    let target = |handle, generation| DropTarget { handle, generation };
    let operation = |targets: &[DropTarget], participants: &[u16]| DropOperationId {
        coordinator: 0,
        coordinator_generation: 0,
        sequence: 1,
        target_set_digest: Session::coordinated_drop_target_digest(targets),
        participant_set_digest: Session::coordinated_drop_participant_digest(participants),
        terminal_epoch: 1,
    };
    let targets = [target(3, 4), target(4, 0)];
    let first = operation(&targets, &[0, 1, 2]);
    for (text, other, same) in [
        ("the same", first, true),
        (
            "everything else differs",
            DropOperationId {
                coordinator: 1,
                coordinator_generation: 1,
                sequence: 2,
                terminal_epoch: 2,
                ..first
            },
            true,
        ),
        (
            "the next generation",
            operation(&[target(3, 5), target(4, 1)], &[0, 1, 2]),
            true,
        ),
        (
            "the one before",
            operation(&[target(3, 3), target(4, u16::MAX)], &[0, 1, 2]),
            true,
        ),
        (
            "after it joined again",
            operation(&[target(3, 6), target(4, 2)], &[0, 1, 2]),
            false,
        ),
        (
            "another player",
            operation(&[target(3, 4)], &[0, 1, 2]),
            false,
        ),
        ("other participants", operation(&targets, &[0, 1]), false),
    ] {
        assert_eq!(
            Session::removal_is_same(&targets, first, other),
            same,
            "{text}"
        );
    }
}

/// Two players on one machine leave together. A request that names the next generation of only one
/// of them would look like another removal (#1317).
#[test]
fn a_request_with_mixed_generations_is_refused() {
    let shared = PlayerType::Remote(addr(3));
    let mut session = SessionBuilder::<TestConfig>::new()
        .with_num_players(5)
        .unwrap()
        .add_player(PlayerType::Local, PlayerHandle::new(0))
        .unwrap()
        .add_player(PlayerType::Remote(addr(1)), PlayerHandle::new(1))
        .unwrap()
        .add_player(PlayerType::Remote(addr(2)), PlayerHandle::new(2))
        .unwrap()
        .add_player(shared, PlayerHandle::new(3))
        .unwrap()
        .add_player(shared, PlayerHandle::new(4))
        .unwrap()
        .start_p2p_session(Recorder(Sent::default()))
        .unwrap();
    session
        .start_coordinated_drop(PlayerHandle::new(3), false)
        .unwrap();
    let active = session.coordinated_drop.active.take().unwrap();
    for (generations, accepted) in [
        ([0, 0], true),
        ([1, 1], true),
        ([0, 1], false),
        ([1, 0], false),
    ] {
        let mut targets = active.targets.clone();
        for (target, generation) in targets.iter_mut().zip(generations) {
            target.generation = generation;
        }
        let prepare = DropPrepare {
            operation: DropOperationId {
                target_set_digest: Session::coordinated_drop_target_digest(&targets),
                ..active.operation
            },
            targets,
            participants: active.participants.clone(),
        };
        let actual = session.coordinated_drop_validate_prepare(&prepare);
        assert_eq!(actual, accepted, "{generations:?}");
    }
}
