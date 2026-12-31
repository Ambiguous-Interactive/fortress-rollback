//! Which messages about a removal a session takes, and what it answers. Each row of a table breaks one
//! condition.

use super::*;
use crate::network::messages::{DropAbort, DropAbortReason, DropOperationId};
use crate::sessions::coordinated_drop::{ClosedCommit, DonorAnnouncement};

const LATER: Frame = Frame::new(6);

fn handle(player: u16) -> PlayerHandle {
    PlayerHandle::new(usize::from(player))
}

fn target(player: u16) -> DropTarget {
    DropTarget {
        handle: player,
        generation: 0,
    }
}

impl Removal {
    /// The prepare of the active attempt.
    fn prepare(&mut self) -> DropPrepare {
        let active = self.active();
        DropPrepare {
            operation: active.operation,
            targets: active.targets.clone(),
            participants: active.participants.clone(),
        }
    }

    /// The same, but for the removal of `player`.
    fn prepare_for(&mut self, player: u16) -> DropPrepare {
        let mut prepare = self.prepare();
        prepare.targets = vec![target(player)];
        prepare.participants = (0..self.players).filter(|it| *it != player).collect();
        let operation = &mut prepare.operation;
        operation.target_set_digest = Session::coordinated_drop_target_digest(&prepare.targets);
        operation.participant_set_digest =
            Session::coordinated_drop_participant_digest(&prepare.participants);
        prepare
    }

    fn halted(&self) -> bool {
        self.session.halt_confirmed_ceiling.is_some()
    }

    fn operation(&self) -> Option<DropOperationId> {
        let active = self.session.coordinated_drop.active.as_ref();
        active.map(|it| it.operation)
    }

    /// Who got a message for which `is` holds.
    fn receivers(&mut self, is: impl Fn(&MessageBody) -> bool) -> Vec<u16> {
        let sent = self.sent_all().into_iter();
        let mut to: Vec<_> = sent.filter(|it| is(&it.1)).map(|it| it.0).collect();
        to.sort_unstable();
        to.dedup();
        to
    }
}

#[test]
fn a_full_queue_takes_only_a_player_that_it_already_has() {
    let mut game = Removal::connected(3, 0);
    let mut queue = |player| {
        let session = &mut game.session;
        session.queue_coordinated_drop_intent(handle(player), false)
    };
    for player in 0..3 {
        assert!(queue(player).is_ok());
    }
    assert!(queue(1).is_ok());
    assert!(queue(3).is_err());
}

#[test]
fn only_the_named_operation_shows_that_its_coordinator_is_heard() {
    let mut game = Removal::new(5, 2);
    let prepare = game.prepare();
    let other = DropOperationId {
        sequence: prepare.operation.sequence + 1,
        ..prepare.operation
    };
    let now = game.now();
    game.active().coordinator_heard_at = None;
    let session = &mut game.session;
    session.coordinated_drop_record_coordinator_heard(other);
    assert_eq!(game.active().coordinator_heard_at, None);
    let session = &mut game.session;
    session.coordinated_drop_record_coordinator_heard(prepare.operation);
    assert_eq!(game.active().coordinator_heard_at, Some(now));

    // The same for a request that waits for its coordinator.
    let mut game = Removal::connected(5, 2);
    let session = &mut game.session;
    session.coordinated_drop_note_fallback_prepare(prepare.clone());
    let heard_at = |session: &Session| {
        let waiting = session.coordinated_drop.fallback_prepare.as_ref();
        waiting.unwrap().coordinator_heard_at
    };
    session.coordinated_drop_record_coordinator_heard(other);
    assert_eq!(heard_at(session), None);
    session.coordinated_drop_record_coordinator_heard(prepare.operation);
    assert!(heard_at(session).is_some());
}

#[test]
fn a_leader_has_an_epoch_only_for_a_removal_that_it_started() {
    let mut game = Removal::new(5, 0);
    let prepare = game.prepare();
    let has = |targets: &[DropTarget]| {
        let session = &game.session;
        session.coordinated_drop_epoch_has_state(
            0,
            prepare.operation.coordinator_generation,
            targets,
        )
    };
    assert!(has(&prepare.targets));
    assert!(!has(&[target(3)]));
}

#[test]
fn only_the_same_operation_for_the_same_target_is_over() {
    let mut game = Removal::new(5, 0);
    let prepare = game.prepare();
    let (over, targets) = (prepare.operation, prepare.targets);
    let session = &mut game.session;
    session.coordinated_drop_record_terminal_targets(over, &targets);
    let is_over = |operation: DropOperationId, targets: &[DropTarget]| {
        session.coordinated_drop_operation_is_terminal(operation, targets)
    };
    assert!(is_over(over, &targets));
    let mut later = targets.clone();
    later[0].generation += 1;
    assert!(!is_over(over, &later));
    assert!(!is_over(over, &[target(3)]));
    let changes: [fn(&mut DropOperationId); 5] = [
        |it| it.target_set_digest ^= 1,
        |it| it.participant_set_digest ^= 1,
        |it| it.coordinator_generation += 1,
        |it| it.sequence += 1,
        |it| it.terminal_epoch += 1,
    ];
    for (row, change) in changes.into_iter().enumerate() {
        let mut other = over;
        change(&mut other);
        assert!(!is_over(other, &targets), "row {row}");
    }
}

#[test]
fn a_witness_is_connected_and_is_not_the_lost_player() {
    // (is the other survivor connected, is the lost player connected, is there a witness)
    for (other, lost, expected) in [
        (true, false, true),
        (true, true, true),
        (false, true, false),
        (false, false, false),
    ] {
        let mut game = Removal::connected(3, 0);
        for (player, connected) in [(1, other), (2, lost)] {
            if !connected {
                game.endpoint(player).force_synchronizing_for_tests();
            }
        }
        let session = &game.session;
        let witness = session.coordinated_drop_has_independent_witness(&addr(2));
        assert_eq!(witness, expected, "{other} {lost}");
    }
}

#[test]
fn a_request_names_each_player_once_in_order_and_not_more_than_there_are() {
    let game = Removal::connected(3, 0);
    let mut prepare = Removal::new(3, 0).prepare();
    let mut canonical = |targets: &[u16], participants: &[u16]| {
        prepare.targets = targets.iter().map(|it| target(*it)).collect();
        prepare.participants = participants.to_vec();
        let operation = &mut prepare.operation;
        operation.target_set_digest = Session::coordinated_drop_target_digest(&prepare.targets);
        operation.participant_set_digest =
            Session::coordinated_drop_participant_digest(&prepare.participants);
        operation.coordinator = participants.first().copied().unwrap_or(0);
        game.session.coordinated_drop_prepare_is_canonical(&prepare)
    };
    assert!(canonical(&[2], &[0, 1]));
    assert!(canonical(&[0, 1, 2], &[0]));
    assert!(canonical(&[2], &[0, 1, 2]));
    assert!(!canonical(&[], &[0, 1]));
    assert!(!canonical(&[0, 1, 2, 3], &[0]));
    assert!(!canonical(&[2], &[]));
    assert!(!canonical(&[2], &[0, 1, 2, 3]));
    assert!(!canonical(&[2, 1], &[0]));
    assert!(!canonical(&[2, 2], &[0]));
    assert!(!canonical(&[2], &[1, 0]));
    assert!(!canonical(&[2], &[0, 0]));
}

/// The coordinator may have no link to the player that asked, and neither may the fallback.
#[test]
fn a_request_goes_on_to_the_coordinator_and_the_fallback() {
    // (this session, who asked, who gets the request)
    for (local, source, expected) in [(2, 3, vec![0, 1]), (2, 1, vec![0]), (1, 3, vec![0])] {
        let mut game = Removal::connected(5, local);
        let prepare = Removal::new(5, source).prepare();
        game.sent_all();
        game.receive_message(source, MessageBody::DropPrepare(prepare));
        assert_eq!(game.operation(), None);
        let to = game.receivers(|it| matches!(it, MessageBody::DropPrepare(_)));
        assert_eq!(to, expected, "{local} {source}");
    }
}

/// The coordinator admits one attempt after the other, so its newer epoch ends the older attempt. Here
/// the new request always loses by its number.
#[test]
fn a_newer_epoch_wins_only_for_the_same_players() {
    let mut game = Removal::new(5, 2);
    let old = game.prepare();
    let newer = |mut prepare: DropPrepare| {
        prepare.operation.sequence += 1;
        prepare.operation.terminal_epoch += 1;
        prepare
    };
    let takes = |game: &mut Removal, prepare: &DropPrepare| {
        game.receive_message(0, MessageBody::DropPrepare(prepare.clone()));
        game.operation() == Some(prepare.operation)
    };

    let mut same_epoch = newer(old.clone());
    same_epoch.operation.terminal_epoch = old.operation.terminal_epoch;
    assert!(!takes(&mut game, &same_epoch));

    // Of two removals, the one with the higher digest loses.
    let (mut first, mut second) = (Removal::connected(5, 2), Removal::connected(5, 2));
    let digest = |player| Session::coordinated_drop_target_digest(&[target(player)]);
    let (lost, wins) = if digest(3) > digest(4) {
        (3, 4)
    } else {
        (4, 3)
    };
    for (game, active) in [(&mut first, wins), (&mut second, lost)] {
        let session = &mut game.session;
        session
            .start_coordinated_drop(handle(active), false)
            .unwrap();
    }
    assert!(!takes(&mut first, &newer(second.prepare_for(lost))));

    let mut game = Removal::new(5, 2);
    assert!(takes(&mut game, &newer(old)));
}

#[test]
fn a_closed_removal_is_proved_again_only_to_one_that_votes() {
    for (stage, answered) in [
        (DropReportStage::Ready, true),
        (DropReportStage::Inventory, false),
    ] {
        let mut game = Removal::at_cut(5, 2);
        let commit = game.commit(CUT);
        let report = if stage == DropReportStage::Inventory {
            game.claims(1, HAVE);
            game.active().reports[&1].clone()
        } else {
            game.report(1, stage, CUT, 5)
        };
        let targets = game.active().targets.clone();
        game.session.coordinated_drop.active = None;
        let closed = &mut game.session.coordinated_drop.closed_commits;
        closed.push_back(ClosedCommit {
            commit,
            targets,
            history: DropHistory::NONE,
            proof: None,
            committed: std::collections::BTreeSet::new(),
        });
        game.sent_all();
        game.receive_message(1, MessageBody::DropReport(report));
        assert_eq!(game.sent_all().is_empty(), !answered, "{stage:?}");
    }
}

/// The coordinator tells another cut than before, and tells it only once.
#[test]
fn the_latest_cut_of_the_coordinator_counts_at_once() {
    for stage in [DropReportStage::Inventory, DropReportStage::Ready] {
        let mut game = Removal::at_cut(5, 2);
        let mut report = game.report(0, stage, LATER, 5);
        if stage == DropReportStage::Inventory {
            report.cut_digest = 0;
            report.history = DropHistory::NONE;
        }
        game.receive_message(0, MessageBody::DropReport(report));
        assert_eq!(game.active().cut, Some(LATER), "{stage:?}");
    }
}

#[test]
fn a_vote_has_a_cut_and_no_receipts() {
    let receipt = DropReceipt {
        target: 4,
        available_from: Frame::new(0),
        contiguous_through: CUT,
    };
    for (cut, receipts, expected) in [
        (CUT, vec![], Some(CUT)),
        (CUT, vec![receipt], None),
        (Frame::NULL, vec![], None),
    ] {
        let mut game = Removal::new(5, 2);
        let mut report = game.report(0, DropReportStage::Ready, cut, 5);
        report.receipts = receipts;
        game.receive_message(0, MessageBody::DropReport(report));
        assert_eq!(game.active().cut, expected, "{cut}");
    }
    // It does not make this session forget a cut either.
    let mut game = Removal::at_cut(5, 2);
    let report = game.report(0, DropReportStage::Ready, Frame::NULL, 5);
    game.receive_message(0, MessageBody::DropReport(report));
    assert_eq!(game.active().cut, Some(CUT));
}

#[test]
fn only_a_participant_commits_and_only_the_active_removal() {
    for (player, number, counts) in [(1, 0, true), (4, 0, false), (1, 1, false)] {
        let mut game = Removal::at_cut(5, 2);
        let mut report = game.report(player, DropReportStage::Committed, CUT, 5);
        report.operation.sequence += number;
        game.receive_message(player, MessageBody::DropReport(report));
        let counted = !game.active().committed_acks.is_empty();
        assert_eq!(counted, counts, "{player} {number}");
    }
}

/// With three survivors another one can finish a removal that the coordinator ends. With two, nobody
/// can.
#[test]
fn an_end_by_the_coordinator_stops_only_two_survivors() {
    for (players, decided) in [(3, false), (3, true), (4, false), (4, true)] {
        let mut game = Removal::new(players, 1);
        if decided {
            game.active().acting_coordinator = Some(1);
        }
        let prepare = game.prepare();
        let abort = DropAbort {
            operation: prepare.operation,
            reason: DropAbortReason::ParticipantLost,
            terminal_epoch: 1,
            targets: prepare.targets,
        };
        game.receive_message(0, MessageBody::DropAbort(abort));
        assert_eq!(game.halted(), players == 3, "{players} {decided}");
        if players > 3 {
            // A decided removal goes on as if nothing had come.
            let gave_up = game.active().trust.coordinator_gave_up;
            assert_eq!(gave_up, !decided, "{players} {decided}");
        }
    }
}

#[test]
fn a_vote_keeps_only_donors_with_the_same_inputs() {
    let mut game = Removal::at_cut(5, 2);
    game.install(3, &TRUE);
    let digest = game.digest(&[5]);
    for (donor, cut_digest) in [(1, digest), (3, digest ^ 1)] {
        let announcement = DonorAnnouncement {
            start_frame: HAVE + 1,
            cut_digest,
        };
        game.active()
            .donor_announcements
            .insert(donor, announcement);
    }
    game.session.coordinated_drop_mark_ready().unwrap();
    let donors: Vec<_> = game.active().donor_announcements.keys().copied().collect();
    assert_eq!(donors, [1]);
}

#[test]
fn only_the_certificate_that_was_voted_for_is_applied() {
    let mut game = Removal::at_cut(5, 0);
    game.install(3, &TRUE);
    game.session.coordinated_drop_mark_ready().unwrap();
    for player in [1, 2, 3] {
        game.count(player);
    }
    let right = game.commit(CUT);
    let mut other = right;
    other.operation.sequence += 1;
    let earlier = DropCommit {
        cut: CUT - 1,
        ..right
    };
    let false_inputs = DropCommit {
        cut_digest: right.cut_digest ^ 1,
        ..right
    };
    for wrong in [other, earlier, false_inputs] {
        let result = game.session.coordinated_drop_apply_commit(wrong);
        assert_eq!(result, Err(DropAbortReason::ConflictingHistory));
    }
    assert_eq!(game.session.coordinated_drop_apply_commit(right), Ok(()));
}

#[test]
fn the_fallback_takes_over_from_a_silent_coordinator() {
    let mut game = Removal::new(5, 1);
    game.pass_without(&[0], ms(990));
    game.session.drive_coordinator_fallback();
    assert_eq!(game.active().acting_coordinator, None);
    game.pass_without(&[0], ms(10));
    game.session.drive_coordinator_fallback();
    assert_eq!(game.active().acting_coordinator, Some(1));
}

/// The coordinator never hears itself, and must not take that for its own silence.
#[test]
fn a_request_of_the_fallback_changes_nothing_at_the_coordinator() {
    for (local, keeps) in [(0, true), (2, false)] {
        let mut game = Removal::at_cut(5, local);
        game.pass_without(&[0], ms(1_000));
        let prepare = game.prepare();
        game.receive_message(1, MessageBody::DropPrepare(prepare));
        let active = game.active();
        let expected = if keeps {
            (Some(CUT), None)
        } else {
            (None, Some(1))
        };
        assert_eq!((active.cut, active.acting_coordinator), expected, "{local}");
    }
}

/// Nobody else may be left out while there is still time.
#[test]
fn the_fallback_waits_for_everybody_but_the_coordinator() {
    for (missing, decides) in [(0, true), (2, false)] {
        // Its cut.
        let mut game = Removal::new(5, 1);
        game.active().acting_coordinator = Some(1);
        game.active().reports.remove(&missing);
        game.session.drive_coordinated_drop();
        assert_eq!(
            game.active().cut.is_some(),
            decides,
            "cut without {missing}"
        );

        // Its certificate.
        let mut game = Removal::at_cut(5, 1);
        game.active().acting_coordinator = Some(1);
        game.install(3, &TRUE);
        game.session.coordinated_drop_mark_ready().unwrap();
        for player in [0, 2, 3] {
            if player != missing {
                game.count(player);
            }
        }
        game.session.drive_coordinated_drop();
        let committed = game.active().phase == CoordinatedDropPhase::Committed;
        assert_eq!(committed, decides, "certificate without {missing}");
    }
}

#[test]
fn only_the_leader_chooses_a_cut() {
    for (local, chooses) in [(0, true), (2, false)] {
        let mut game = Removal::new(5, local);
        game.session.drive_coordinated_drop();
        assert_eq!(game.active().cut.is_some(), chooses, "{local}");
    }
}

#[test]
fn a_poll_relays_less_to_each_if_there_are_more() {
    use super::super::super::coordinated_drop_relay_budget;
    for (participants, budget) in [(0, 128), (1, 128), (3, 42), (16, 8), (200, 1)] {
        assert_eq!(coordinated_drop_relay_budget(participants), budget);
    }
}

#[test]
fn inputs_come_only_from_a_participant_that_is_believed() {
    let all_out = |_: &mut CoordinatedDropAttempt<SocketAddr>| {};
    let distrust = |it: &mut CoordinatedDropAttempt<SocketAddr>| {
        it.trust.distrusted.insert(1);
    };
    let dispute = |it: &mut CoordinatedDropAttempt<SocketAddr>| {
        it.trust.disputed.insert(1);
    };
    type Doubt = fn(&mut CoordinatedDropAttempt<SocketAddr>);
    let rows: [(u16, Doubt, bool); 4] = [
        (1, all_out, true),
        (4, all_out, false),
        (1, distrust, false),
        (1, dispute, false),
    ];
    for (row, (donor, doubt, taken)) in rows.into_iter().enumerate() {
        let mut game = Removal::at_cut(5, 2);
        let announcement = DonorAnnouncement {
            start_frame: HAVE + 1,
            cut_digest: game.digest(&[5]),
        };
        game.active()
            .donor_announcements
            .insert(donor, announcement);
        doubt(game.active());
        let chunk = game.chunk(donor, &TRUE);
        game.receive_message(donor, MessageBody::DropBackfill(chunk));
        let donor = game.active().backfill_donor;
        assert_eq!(donor.is_some(), taken, "row {row}");
    }
}

/// A donor sends its inputs again on every poll. Only other ones in the same place are worth a report.
#[test]
fn a_donor_that_changes_its_inputs_is_reported() {
    let observer = Arc::new(crate::telemetry::CollectingObserver::new());
    let _scope = crate::telemetry::push_violation_observer(Arc::clone(&observer) as Arc<_>);
    let mut game = Removal::at_cut(5, 2);
    game.claims(1, CUT);
    let before = observer.violations().len();
    for (values, reports) in [(&TRUE, 0), (&TRUE, 0), (&FALSE, 1)] {
        let chunk = game.chunk(1, values);
        game.receive_message(1, MessageBody::DropBackfill(chunk));
        assert_eq!(game.active().relayed_backfill[&0].bytes, TRUE);
        assert_eq!(observer.violations().len() - before, reports);
    }
}

/// Player 3 says that it has the inputs too, so this session waits for its word on them. To pass on
/// those of the donor is no such word.
#[test]
fn a_repeated_input_does_not_vouch_for_itself() {
    let mut game = Removal::at_cut(5, 2);
    game.claims(1, CUT);
    game.claims(3, CUT);
    for source in [1, 3] {
        let chunk = game.chunk(1, &TRUE);
        game.receive_message(source, MessageBody::DropBackfill(chunk));
        let active = game.active();
        let first = std::collections::BTreeSet::from([1]);
        assert_eq!(active.trust.grid_from, first, "{source}");
        // Others may pass inputs on once the donor is silent.
        game.pass_without(&[1], ms(600));
        game.session.drive_coordinated_drop();
        assert_eq!(game.active().next_backfill_chunk, 0, "{source}");
    }
    game.vouches(3, &TRUE);
    game.session.drive_coordinated_drop();
    assert_eq!(game.active().next_backfill_chunk, 1);
}

/// Players 4 and 5 are lost together, and neither ever sent an input here. The leader votes for two
/// default inputs. That says nothing if a report here shows an input of one of them: the vote may be a
/// lie, and a default cannot be taken back.
#[test]
fn a_default_input_is_not_written_if_a_report_shows_one_of_any_lost_player() {
    let receipt = |target, held: bool| {
        let last = if held { Frame::new(0) } else { Frame::NULL };
        DropReceipt {
            target,
            available_from: last,
            contiguous_through: last,
        }
    };
    for (held, written) in [
        ([false, false], true),
        ([true, false], false),
        ([false, true], false),
    ] {
        let mut game = Removal::on_machines(6, 2, |player| player.min(4));
        let session = &mut game.session;
        session.start_coordinated_drop(handle(4), false).unwrap();
        game.pass(ms(10));
        let mut hasher = DeterministicHasher::new();
        for player in [4_u16, 5] {
            hasher.write(&player.to_le_bytes());
            hasher.write(&[0]);
        }
        let inventory = DropReport {
            operation: game.active().operation,
            participant: 0,
            stage: DropReportStage::Inventory,
            exposed_confirmed: Frame::new(0),
            cut: Frame::NULL,
            cut_digest: 0,
            receipts: vec![receipt(4, held[0]), receipt(5, held[1])],
            history: DropHistory::NONE,
        };
        let vote = DropReport {
            stage: DropReportStage::Ready,
            exposed_confirmed: Frame::NULL,
            cut: Frame::new(0),
            cut_digest: hasher.finish(),
            receipts: Vec::new(),
            history: DropHistory {
                start: Frame::new(0),
                digest: hasher.finish(),
            },
            ..inventory
        };
        for report in [inventory, vote] {
            game.receive_message(0, MessageBody::DropReport(report));
        }
        game.session.drive_coordinated_drop();
        for player in [4, 5] {
            let layer = &game.session.sync_layer;
            let first = layer.confirmed_input(handle(player), Frame::new(0));
            assert_eq!(first.is_ok(), written, "{held:?}, player {player}");
        }
    }
}

/// One player alone must not stop this session with a certificate, whether it knows the removal or not.
#[test]
fn a_certificate_for_a_known_removal_needs_two_who_hold_it() {
    let mut game = Removal::at_cut(5, 2);
    let commit = game.commit(CUT);
    let targets = game.active().targets.clone();
    game.session.coordinated_drop.active = None;
    let session = &mut game.session;
    session.coordinated_drop_note_rejected(commit.operation, &targets);
    game.receive_message(0, MessageBody::DropCommit(commit));
    assert!(game.operation().is_none() && !game.halted());
    game.receive_message(1, MessageBody::DropCommit(commit));
    assert!(game.operation().is_some() || game.halted());
}

/// One player alone may send a false certificate. It must not hide the real one.
#[test]
fn each_unknown_certificate_has_its_own_witnesses() {
    let mut game = Removal::at_cut(5, 2);
    let (first, second) = (game.commit(CUT), game.commit(LATER));
    let mut enough = |commit, from| {
        let session = &mut game.session;
        session.coordinated_drop_unseen_commit_corroborated(commit, Some(from))
    };
    assert!(!enough(first, 1));
    assert!(!enough(second, 1));
    assert!(enough(second, 3));
    assert!(enough(first, 0));
}

/// Two hold a certificate for another removal. If that one comes first, this attempt goes on after it.
#[test]
fn a_certificate_ends_only_an_attempt_that_comes_before_it() {
    for later in [false, true] {
        let mut game = Removal::at_cut(5, 2);
        let digest = |player| Session::coordinated_drop_target_digest(&[target(player)]);
        // The active removal is that of player 4.
        let mut others = [3, 1].into_iter();
        let other = others.find(|it| (digest(*it) > digest(4)) == later);
        let other = other.expect("a player whose removal comes before or after");
        let mut commit = game.commit(CUT);
        let prepare = game.prepare_for(other);
        commit.operation = prepare.operation;
        let session = &mut game.session;
        session.coordinated_drop_note_rejected(commit.operation, &prepare.targets);
        let first = session.coordinated_drop_accept_commit(commit, Some(0));
        assert_eq!(first, Ok(()));
        let source = if other == 3 { 1 } else { 3 };
        let second = session.coordinated_drop_accept_commit(commit, Some(source));
        let expected = if later {
            Err(DropAbortReason::ParticipantLost)
        } else {
            Ok(())
        };
        assert_eq!(second, expected, "{later}");
    }
}

#[test]
fn a_certificate_shows_that_the_coordinator_is_heard_and_replaces_its_cut() {
    for source in [0, 1] {
        let mut game = Removal::at_cut(5, 2);
        game.active().coordinator_heard_at = None;
        let commit = game.commit(LATER);
        game.receive_message(source, MessageBody::DropCommit(commit));
        let leads = source == 0;
        let active = game.active();
        assert_eq!(active.coordinator_heard_at.is_some(), leads, "{source}");
        assert_eq!(active.cut == Some(LATER), leads, "{source}");
        assert_eq!(active.pending_commit == Some(commit), leads, "{source}");
    }
}

/// A slot that is being given to a new player is not removed because of an earlier timeout.
#[cfg(feature = "hot-join")]
mod join {
    use super::*;
    use crate::network::messages::ConnectionStatus;
    use crate::sessions::p2p_session::PendingReactivation;

    fn reopens(game: &mut Removal, player: u16, reopened: bool) {
        game.session.hot_join.pending_reactivation = Some(PendingReactivation {
            handle: handle(player),
            frame: Frame::new(1),
            coordinator_addr: addr(0),
            joiner_addr: addr(player),
            pre_freeze_status: ConnectionStatus::default(),
            pre_freeze_input: None,
            reopened,
            backfill_refused: false,
        });
    }

    #[test]
    fn only_a_reopened_slot_is_a_generation_ahead() {
        let mut game = Removal::connected(5, 1);
        let generations = &mut game.session.coordinated_drop.membership_generations;
        generations.insert(handle(3), 6);
        let generation = |game: &Removal| game.session.local_coordinated_drop_generation(handle(3));
        let before = generation(&game);
        assert_ne!(before, Some(8));
        for (player, reopened, expected) in
            [(3, false, before), (2, true, before), (3, true, Some(8))]
        {
            reopens(&mut game, player, reopened);
            assert_eq!(generation(&game), expected, "{player} {reopened}");
        }
    }

    #[test]
    fn a_timeout_removes_nobody_whose_slot_is_given_away() {
        for (joins, reserved) in [(false, false), (true, false), (false, true)] {
            let mut game = Removal::connected(5, 0);
            if joins {
                reopens(&mut game, 4, false);
            }
            if reserved {
                game.session.hot_join.reserved_slots.insert(handle(4));
            }
            let session = &mut game.session;
            assert_eq!(
                session.coordinated_drop_slot_join_in_flight(handle(4)),
                joins
            );
            assert!(!session.coordinated_drop_slot_join_in_flight(handle(3)));
            session
                .queue_coordinated_drop_intent(handle(4), true)
                .unwrap();
            session.drive_coordinated_drop();
            let starts = game.operation().is_some();
            assert_eq!(starts, !joins && !reserved, "{joins} {reserved}");
            assert!(!game.halted(), "{joins} {reserved}");
        }
    }
}
