//! Whom a session believes during a removal. The last player is the removed one. Everybody has its
//! inputs up to [`HAVE`], and those up to [`CUT`] exist. Each row of a table breaks one condition.

use super::{CoordinatedDropAttempt, P2PSession, PlayerHandle};
use crate::__internal::PlayerInput;
use crate::hash::DeterministicHasher;
use crate::network::messages::{
    DropBackfill, DropCommit, DropHistory, DropPrepare, DropReceipt, DropReport, DropReportStage,
    DropTarget, MessageBody,
};
use crate::network::protocol::UdpProtocol;
use crate::sessions::config::{ClockFn, ProtocolConfig};
use crate::sessions::coordinated_drop::{BackfillGridSource, CoordinatedDropPhase, Shown};
use crate::sessions::ready_transcripts::ReadyTranscripts;
use crate::sessions::terminal_epoch::MAX_ADOPTED_EPOCH;
use crate::{Config, Frame, Message, NonBlockingSocket, PlayerType, SessionBuilder};
use std::hash::Hasher;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use web_time::Instant;

struct TestConfig;

impl Config for TestConfig {
    type Input = u8;
    type State = u8;
    type Address = SocketAddr;
}

type Session = P2PSession<TestConfig>;
type Sent = Arc<Mutex<Vec<(SocketAddr, MessageBody)>>>;

struct Recorder(Sent);

impl NonBlockingSocket<SocketAddr> for Recorder {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        self.0.lock().unwrap().push((*addr, msg.body.clone()));
    }
    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        Vec::new()
    }
}

const HAVE: Frame = Frame::new(2);
const CUT: Frame = Frame::new(5);
/// What everybody lacks: the inputs after `HAVE`, and a false version of them. Both end alike.
const TRUE: [u8; 3] = [3, 4, 5];
const FALSE: [u8; 3] = [7, 4, 5];

const fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

fn addr(player: u16) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, 7000 + player).into()
}

struct Removal {
    session: Session,
    millis: Arc<AtomicU64>,
    sent: Sent,
    players: u16,
    local: u16,
}

impl Removal {
    fn new(players: u16, local: u16) -> Self {
        let mut game = Self::holding(players, local, &[0, 1, 2]);
        for player in game.active().participants.clone() {
            game.claims(player, HAVE);
        }
        game.active().held_at = HAVE;
        game
    }

    /// This session removes the last player, of which it has the inputs `values`.
    fn holding(players: u16, local: u16, values: &[u8]) -> Self {
        let mut game = Self::connected(players, local);
        if !values.is_empty() {
            game.install(0, values);
        }
        let target = PlayerHandle::new(usize::from(game.target()));
        game.session.start_coordinated_drop(target, false).unwrap();
        game
    }

    /// Everybody is connected, and nobody has sent an input.
    fn connected(players: u16, local: u16) -> Self {
        Self::on_machines(players, local, |player| player)
    }

    /// `machine` has the address for each player.
    fn on_machines(players: u16, local: u16, machine: fn(u16) -> u16) -> Self {
        let millis = Arc::new(AtomicU64::new(0));
        let sent = Sent::default();
        let start = Instant::now();
        let shared = Arc::clone(&millis);
        let clock: ClockFn = Arc::new(move || start + ms(shared.load(Ordering::Relaxed)));
        let mut builder = SessionBuilder::<TestConfig>::new()
            .with_num_players(usize::from(players))
            .unwrap()
            .with_protocol_config(ProtocolConfig {
                clock: Some(clock),
                ..ProtocolConfig::default()
            });
        for player in 0..players {
            let kind = if player == local {
                PlayerType::Local
            } else {
                PlayerType::Remote(addr(machine(player)))
            };
            let handle = PlayerHandle::new(usize::from(player));
            builder = builder.add_player(kind, handle).unwrap();
        }
        let mut session = builder
            .start_p2p_session(Recorder(Arc::clone(&sent)))
            .unwrap();
        for endpoint in session.player_reg.remotes.values_mut() {
            endpoint.force_running_for_tests();
        }
        let mut game = Self {
            session,
            millis,
            sent,
            players,
            local,
        };
        game.pass(Duration::ZERO);
        game
    }

    /// The same, but the cut is known, and the inputs up to it are missing.
    fn at_cut(players: u16, local: u16) -> Self {
        let mut game = Self::new(players, local);
        game.active().cut = Some(CUT);
        game.active().phase = CoordinatedDropPhase::Backfill;
        game
    }

    fn target(&self) -> u16 {
        self.players - 1
    }

    fn install(&mut self, from: i32, values: &[u8]) {
        let frames = (from..).map(Frame::new);
        let inputs: Vec<_> = frames
            .zip(values)
            .map(|(frame, &input)| PlayerInput::new(frame, input))
            .collect();
        let target = PlayerHandle::new(usize::from(self.target()));
        let layer = &mut self.session.sync_layer;
        layer.install_missing_backfill(target, &inputs).unwrap();
    }

    fn active(&mut self) -> &mut CoordinatedDropAttempt<SocketAddr> {
        self.session.coordinated_drop.active.as_mut().unwrap()
    }

    fn endpoint(&mut self, player: u16) -> &mut UdpProtocol<TestConfig> {
        let remotes = &mut self.session.player_reg.remotes;
        remotes.get_mut(&addr(player)).unwrap()
    }

    fn now(&self) -> Instant {
        self.session.coordinated_drop_now()
    }

    fn ago(&self, time: Duration) -> Instant {
        self.now().checked_sub(time).unwrap()
    }

    fn wait(&self, time: Duration) {
        let millis = u64::try_from(time.as_millis()).unwrap();
        self.millis.fetch_add(millis, Ordering::Relaxed);
    }

    /// Time passes, and everybody except for those in `silent` is heard at its end.
    fn pass_without(&mut self, silent: &[u16], time: Duration) {
        self.wait(time);
        let silent: Vec<_> = silent.iter().map(|it| addr(*it)).collect();
        for (addr, endpoint) in &mut self.session.player_reg.remotes {
            if !silent.contains(addr) {
                endpoint.hear_for_tests();
            }
        }
    }

    fn pass(&mut self, time: Duration) {
        self.pass_without(&[], time);
    }

    /// `player` itself reports that it has the inputs up to `through`.
    fn claims(&mut self, player: u16, through: Frame) {
        let target = self.target();
        let active = self.active();
        let from = if through.is_null() {
            Frame::NULL
        } else {
            Frame::new(0)
        };
        let report = DropReport {
            operation: active.operation,
            participant: player,
            stage: DropReportStage::Inventory,
            exposed_confirmed: Frame::new(0),
            cut: Frame::NULL,
            cut_digest: 0,
            receipts: vec![DropReceipt {
                target,
                available_from: from,
                contiguous_through: through,
            }],
            history: DropHistory::NONE,
        };
        active.reports.insert(player, report);
        active.trust.own_inventory.insert(player);
    }

    fn digest(&mut self, values: &[u8]) -> u64 {
        Session::removal_digest(&self.active().targets, values, values.len()).unwrap()
    }

    fn report(&mut self, by: u16, stage: DropReportStage, cut: Frame, value: u8) -> DropReport {
        DropReport {
            operation: self.active().operation,
            participant: by,
            stage,
            exposed_confirmed: Frame::NULL,
            cut,
            cut_digest: self.digest(&[value]),
            receipts: Vec::new(),
            history: if stage == DropReportStage::Donor {
                DropHistory::NONE
            } else {
                self.history(cut, &[value])
            },
        }
    }

    /// What a vote shows of somebody that has `values` from `start` on.
    fn history(&self, start: Frame, values: &[u8]) -> DropHistory {
        let mut hasher = DeterministicHasher::new();
        for value in values {
            hasher.write(&self.target().to_le_bytes());
            hasher.write(&[*value]);
        }
        let digest = hasher.finish();
        DropHistory { start, digest }
    }

    /// `voter` shows that it has `values` from `start` on. The last one is that of the cut.
    fn shows(&mut self, voter: u16, start: Frame, values: &[u8]) {
        let shown = Shown {
            cut: start + i32::try_from(values.len()).unwrap() - 1,
            history: self.history(start, values),
            direct: true,
        };
        self.active().trust.shown.insert(voter, shown);
    }

    fn may_win(&self, voter: u16) -> bool {
        let active = self.session.coordinated_drop.active.as_ref().unwrap();
        self.session.removal_vote_may_win(active, voter)
    }

    fn proved_cut(&self) -> Frame {
        let active = self.session.coordinated_drop.active.as_ref().unwrap();
        self.session.removal_proved_cut(active)
    }

    /// `from` says that `voter` votes for `value` as the input at `cut`.
    fn vote_from(&mut self, from: u16, voter: u16, cut: Frame, value: u8) {
        let report = self.report(voter, DropReportStage::Ready, cut, value);
        self.session.removal_note_vote(&report, Some(from));
        self.session.removal_note_history(&report, Some(from));
    }

    fn vote(&mut self, voter: u16, cut: Frame, value: u8) {
        self.vote_from(voter, voter, cut, value);
    }

    /// The vote of `voter` for the cut arrived here, and shows the true inputs.
    fn count(&mut self, voter: u16) {
        self.shows(voter, HAVE + 1, &TRUE);
        let digest = self.digest(&[5]);
        let ready = &mut self.active().ready;
        ready.admit(voter, CUT, digest, true).unwrap();
    }

    fn commit(&mut self, cut: Frame) -> DropCommit {
        DropCommit {
            operation: self.active().operation,
            cut,
            cut_digest: self.digest(&[5]),
        }
    }

    fn chunk(&mut self, donor: u16, values: &[u8]) -> DropBackfill {
        DropBackfill {
            operation: self.active().operation,
            donor,
            range_start: HAVE + 1,
            chunk_index: 0,
            chunk_count: 1,
            start_frame: HAVE + 1,
            frame_count: u16::try_from(values.len()).unwrap(),
            bytes: values.to_vec(),
        }
    }

    /// `from` passes on all the missing inputs, in the name of `donor`.
    fn receive_from(&mut self, from: u16, donor: u16, values: &[u8]) {
        let chunk = self.chunk(donor, values);
        let active = self.active();
        active.backfill_donor = Some(donor);
        active.backfill_grid_source = Some(BackfillGridSource::Inventory);
        active.expected_backfill_chunks = Some(1);
        active.expected_backfill_start = Some(HAVE + 1);
        active.backfill_chunks.insert(0, chunk);
        active.trust.grid_from.insert(from);
    }

    fn receive(&mut self, donor: u16, values: &[u8]) {
        self.receive_from(donor, donor, values);
    }

    fn vouches(&mut self, player: u16, values: &[u8]) {
        let voucher = (HAVE + 1, self.digest(values));
        self.active().trust.vouchers.insert(player, voucher);
    }

    fn believes(&mut self) -> bool {
        self.session.removal_inputs_are_vouched().unwrap()
    }

    fn distrusted(&mut self) -> Vec<u16> {
        self.active().trust.distrusted.iter().copied().collect()
    }

    fn disputed(&mut self) -> Vec<u16> {
        self.active().trust.disputed.iter().copied().collect()
    }

    fn proved(&mut self) -> Vec<u16> {
        self.active().trust.proved.iter().copied().collect()
    }

    /// The reports and inputs since the last call, and to whom they went.
    fn sent(&mut self) -> Vec<(u16, MessageBody)> {
        let mut sent = self.sent_all();
        sent.retain(|(_, body)| {
            matches!(
                body,
                MessageBody::DropReport(_) | MessageBody::DropBackfill(_)
            )
        });
        sent
    }

    fn sent_all(&mut self) -> Vec<(u16, MessageBody)> {
        for endpoint in self.session.player_reg.remotes.values_mut() {
            endpoint.send_all_messages(&mut self.session.socket);
        }
        let sent = std::mem::take(&mut *self.sent.lock().unwrap());
        sent.into_iter()
            .map(|(to, body)| (to.port() - 7000, body))
            .collect()
    }

    /// Takes one removal message, as a poll does.
    fn receive_message(&mut self, from: u16, body: MessageBody) {
        let session = &mut self.session;
        let result = match body {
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
        };
        result.unwrap();
    }
}

/// Which inputs a vote stands for, and which cut a leader chooses (#1317).
mod history;
mod liar;
/// Which messages a session takes, and what it answers (#1337).
mod messages;
mod players;

#[test]
fn a_participant_is_heard_for_200_ms_and_almost_lost_after_three_quarters_of_the_timeout() {
    let mut game = Removal::new(5, 0);
    let view = |game: &Removal, player: u16| {
        let (registry, now) = (&game.session.player_reg, game.now());
        let heard = Session::removal_hears(registry, player, now);
        (heard, Session::removal_almost_lost(registry, player, now))
    };
    for (silent, expected) in [
        (0, (true, false)),
        (200, (true, false)),
        (201, (false, false)),
        (1499, (false, false)),
        (1500, (false, true)),
    ] {
        game.endpoint(1).hear_for_tests();
        game.wait(ms(silent));
        assert_eq!(view(&game, 1), expected, "silent for {silent} ms");
    }
    game.pass(Duration::ZERO);
    assert_eq!(view(&game, 2), (true, false));
    game.endpoint(1).report_disconnect_for_tests();
    assert_eq!(view(&game, 1), (false, true), "it timed out before");
    game.endpoint(2).disconnect();
    assert_eq!(view(&game, 2), (false, true), "its link is closed");
    assert_eq!(view(&game, 0), (false, false), "this session itself");
}

#[test]
fn a_relayed_end_counts_only_after_the_own_commit_and_for_one_that_is_not_heard() {
    use CoordinatedDropPhase::{Committed, Ready};
    for (silent, phase, cut, counts) in [
        (201, Committed, CUT, true),
        (200, Committed, CUT, false),
        (201, Ready, CUT, false),
        (201, Committed, HAVE, false),
    ] {
        let mut game = Removal::at_cut(5, 0);
        game.active().phase = phase;
        game.pass_without(&[2], ms(silent));
        let report = game.report(2, DropReportStage::Committed, cut, 5);
        game.session.removal_note_relayed_end(&report);
        let counted = game.active().committed_acks.contains(&2);
        assert_eq!(counted, counts, "{silent} {phase:?} {cut:?}");
    }
}

#[test]
fn a_relayed_report_counts_only_if_its_author_does_not_speak_here() {
    use DropReportStage::{Committed, Inventory, Ready};
    for (author, stage, source, age, silent, ignored) in [
        (2, Ready, Some(1), 0, false, true),
        (2, Ready, Some(1), 500, false, true),
        (2, Ready, Some(1), 201, true, false),
        (2, Inventory, Some(1), 499, false, true),
        (2, Inventory, Some(1), 500, false, false),
        // One liar could sign a certificate for two.
        (2, Committed, Some(1), 201, true, true),
        // Nobody tells this session what it said itself.
        (0, Ready, Some(1), 201, false, true),
        (2, Ready, Some(2), 0, false, false),
        (2, Ready, None, 0, false, false),
    ] {
        let mut game = Removal::new(5, 0);
        let quiet = if silent { &[2][..] } else { &[] };
        game.pass_without(quiet, ms(age));
        assert_eq!(
            game.session.removal_ignores_relay(author, stage, source),
            ignored,
            "{author} {stage:?} from {source:?} after {age} ms, silent: {silent}"
        );
    }

    // What the author said itself stays, also when it is not heard any more.
    let mut game = Removal::new(5, 0);
    assert!(!game.session.removal_ignores_relay(2, Ready, Some(2)));
    game.pass_without(&[2], ms(201));
    assert!(game.session.removal_ignores_relay(2, Ready, Some(1)));
    assert!(!game.session.removal_ignores_relay(2, Inventory, Some(1)));
    game.session.coordinated_drop.active = None;
    assert!(!game.session.removal_ignores_relay(2, Ready, Some(1)));
}

/// Everybody else needs a second member that holds the same certificate.
#[test]
fn only_a_leader_decides_alone_unless_the_coordinator_is_silent() {
    let decides =
        |game: &Removal, source: u16| game.session.removal_source_may_decide(Some(source));
    let all = |game: &Removal| [0, 1, 3].map(|source| decides(game, source));

    let mut game = Removal::new(5, 2);
    assert_eq!(all(&game), [true, false, false]);
    assert!(game.session.removal_source_may_decide(None));
    game.active().trust.coordinator_gave_up = true;
    assert_eq!(
        all(&game),
        [true, true, false],
        "the fallback may take over"
    );

    let mut game = Removal::new(5, 2);
    game.active().acting_coordinator = Some(1);
    assert_eq!(all(&game), [true, true, false], "the fallback took over");

    let mut game = Removal::new(5, 2);
    game.pass_without(&[0], ms(200));
    assert_eq!(all(&game), [true, false, false]);
    game.pass_without(&[0], ms(1));
    assert_eq!(all(&game), [true, true, true], "the coordinator is silent");

    // This session leads.
    let mut game = Removal::new(5, 0);
    game.wait(ms(201));
    assert!(!decides(&game, 1));
    game.active().trust.coordinator_gave_up = true;
    assert!(!decides(&game, 3));

    // Of two survivors, the other one is no majority.
    let mut game = Removal::new(3, 0);
    game.active().trust.coordinator_gave_up = true;
    assert!(!decides(&game, 1));

    game.session.coordinated_drop.active = None;
    assert!(!decides(&game, 0));
}

#[test]
fn a_coordinator_fails_after_the_grace_if_it_is_silent_or_brings_no_decision() {
    // (age of the removal, coordinator heard, this session voted, it gave up), all in ms ago.
    for (age, heard, voted, gave_up, failed) in [
        (1000, Some(0), Some(0), false, false),
        (1000, Some(999), Some(499), false, false),
        (1000, Some(1000), Some(0), false, true),
        (1000, None, Some(0), false, true),
        (1000, Some(0), None, false, true),
        (1000, Some(0), Some(500), false, true),
        (999, None, None, false, false),
        (0, Some(0), Some(0), true, true),
    ] {
        let mut game = Removal::at_cut(5, 2);
        game.pass(ms(age));
        if voted.is_some() {
            game.count(2);
        }
        let voted_at = voted.map(|it| game.ago(ms(it)));
        let heard_at = heard.map(|it| game.ago(ms(it)));
        let now = game.now();
        let active = game.active();
        active.trust.voted_at = voted_at;
        active.coordinator_heard_at = heard_at;
        active.trust.coordinator_gave_up = gave_up;
        let text = format!("{age} {heard:?} {voted:?} {gave_up}");
        assert_eq!(
            Session::removal_coordinator_failed(active, now),
            failed,
            "{text}"
        );
        // It gets no more time by starting again.
        let began = (active.trust.first_try_at, active.started_at);
        for (first_try_at, started_at) in [(began.0, now), (Some(now), began.1), (None, began.1)] {
            active.trust.first_try_at = first_try_at;
            active.started_at = started_at;
            assert_eq!(
                Session::removal_coordinator_failed(active, now),
                failed,
                "{text}, again"
            );
        }
    }
}

#[test]
fn a_removal_keeps_the_time_of_its_first_try_for_five_seconds() {
    let mut game = Removal::new(5, 0);
    let operation = game.active().operation;
    let began = game.now();
    let again = crate::network::messages::DropOperationId {
        sequence: operation.sequence + 1,
        terminal_epoch: operation.terminal_epoch + 1,
        ..operation
    };
    let other = crate::network::messages::DropOperationId {
        target_set_digest: operation.target_set_digest ^ 1,
        ..operation
    };
    let first_try = |game: &mut Removal, operation| {
        let now = game.now();
        game.session.removal_first_try(operation, now)
    };
    game.wait(ms(4999));
    assert_eq!(first_try(&mut game, again), began);
    game.wait(ms(1));
    let now = game.now();
    assert_eq!(first_try(&mut game, again), now, "too long ago");
    game.wait(ms(100));
    let now = game.now();
    assert_eq!(first_try(&mut game, other), now, "another removal");
    game.wait(ms(100));
    assert_eq!(first_try(&mut game, other), now);
}

#[test]
fn a_removal_is_decided_by_a_certificate_a_new_leader_or_a_failed_coordinator() {
    let decided = |change: fn(&mut CoordinatedDropAttempt<SocketAddr>)| {
        let mut game = Removal::new(5, 2);
        let now = game.now();
        change(game.active());
        Session::removal_is_decided(game.active(), now)
    };
    assert!(!decided(|_| {}));
    assert!(decided(|it| it.trust.certified = Some((CUT, 1))));
    assert!(decided(|it| it.acting_coordinator = Some(1)));
    assert!(decided(|it| it.trust.coordinator_gave_up = true));
}

/// One that is not heard may be honest, and only its timeout excuses it.
#[test]
fn a_decision_leaves_out_who_is_gone_or_heard_and_late() {
    for (late, silent, left_out) in [
        (true, false, true),
        (false, false, false),
        (true, true, false),
    ] {
        let mut game = Removal::new(5, 0);
        let quiet = if silent { &[2][..] } else { &[] };
        game.pass_without(quiet, ms(201));
        let now = game.now();
        assert_eq!(
            game.session.removal_may_leave_out(2, late, now),
            left_out,
            "late: {late}, silent: {silent}"
        );
        game.endpoint(2).report_disconnect_for_tests();
        assert!(game.session.removal_may_leave_out(2, late, now));
    }
}

#[test]
fn three_survivors_need_two_votes_and_others_a_majority() {
    for (players, needed) in [(3, 2), (4, 2), (5, 3), (6, 4), (7, 4)] {
        let mut game = Removal::new(players, 0);
        let votes = Session::removal_votes_needed(game.active());
        assert_eq!(votes, needed, "{players} players");
    }
}

/// Two survivors lost each other, and each finds a helper. Both would win with two votes of three.
#[test]
fn a_vote_waits_for_the_third_survivor_only_if_a_rival_can_win() {
    for (players, rival, missing, silent, waits) in [
        (4, true, true, 1499, true),
        (4, false, true, 1499, false),
        (4, true, false, 1499, false),
        (5, true, true, 1499, false),
        (4, true, true, 1500, false),
    ] {
        let mut game = Removal::new(players, 2);
        let target = game.target();
        game.pass_without(&[target], ms(silent));
        game.active().trust.rival = rival;
        if missing {
            game.active().reports.remove(&0);
        }
        let text = format!("{players} {rival} {missing} {silent}");
        assert_eq!(game.session.removal_vote_must_wait(), waits, "{text}");
    }
}

#[test]
fn a_rival_leads_a_removal_of_one_of_these_participants() {
    type Change = fn(&mut DropPrepare, &mut u16);
    let rows: [(&str, Change, bool); 4] = [
        ("player 1 removes player 0", |_, _| {}, true),
        ("somebody else says so", |_, source| *source = 0, false),
        (
            "an impossible epoch",
            |prepare, _| prepare.operation.terminal_epoch = MAX_ADOPTED_EPOCH + 1,
            false,
        ),
        (
            "the same removal as here",
            |prepare, source| {
                prepare.targets[0].handle = 3;
                prepare.participants = vec![0, 1, 2];
                prepare.operation.coordinator = 0;
                *source = 0;
            },
            false,
        ),
    ];
    for (text, change, rival) in rows {
        let mut game = Removal::new(4, 2);
        let mut prepare = DropPrepare {
            operation: game.active().operation,
            targets: game.active().targets.clone(),
            participants: vec![1, 2, 3],
        };
        prepare.targets[0].handle = 0;
        prepare.operation.coordinator = 1;
        let mut source = 1;
        change(&mut prepare, &mut source);
        let operation = &mut prepare.operation;
        operation.target_set_digest = Session::coordinated_drop_target_digest(&prepare.targets);
        operation.participant_set_digest =
            Session::coordinated_drop_participant_digest(&prepare.participants);
        game.session.removal_note_rival(&prepare, Some(source));
        assert_eq!(game.active().trust.rival, rival, "{text}");
    }
}

/// The certificate names the removal. The number that the coordinator gave it does not matter.
#[test]
fn a_certificate_for_the_same_removal_replaces_the_attempt() {
    let mut game = Removal::at_cut(5, 2);
    game.active().cut = Some(HAVE);
    let mut commit = game.commit(CUT);
    commit.operation.sequence += 1;
    assert!(game.session.removal_adopt_certificate(commit));
    let active = game.active();
    assert_eq!(active.operation, commit.operation);
    let renamed = |it: &DropReport| it.operation == commit.operation;
    assert!(active.reports.values().all(renamed));
    assert_eq!(active.cut, Some(CUT));
    assert_eq!(active.pending_commit, Some(commit));
    assert_eq!(active.trust.certified, Some((CUT, commit.cut_digest)));

    // Already applied: only the cut can still agree or not.
    active.phase = CoordinatedDropPhase::Committed;
    assert!(game.session.removal_adopt_certificate(commit));
    let other = DropCommit {
        cut: HAVE,
        ..commit
    };
    assert!(!game.session.removal_adopt_certificate(other));
    assert_eq!(game.active().cut, Some(CUT));
    game.session.coordinated_drop.active = None;
    assert!(!game.session.removal_adopt_certificate(commit));
}

#[test]
fn a_certificate_that_does_not_fit_changes_nothing() {
    let below_confirmed = |commit: &mut DropCommit| commit.cut = HAVE - 1;
    let other_removal = |commit: &mut DropCommit| commit.operation.target_set_digest ^= 1;
    let changes: [fn(&mut DropCommit); 2] = [below_confirmed, other_removal];
    for change in changes {
        let mut game = Removal::at_cut(5, 2);
        let operation = game.active().operation;
        let mut commit = game.commit(CUT);
        commit.operation.sequence += 1;
        change(&mut commit);
        assert!(
            !game.session.removal_adopt_certificate(commit),
            "{commit:?}"
        );
        assert_eq!(game.active().operation, operation);
        assert_eq!(game.active().trust.certified, None);
    }
    // What this session confirmed itself is not lost.
    let mut game = Removal::at_cut(5, 2);
    let commit = game.commit(HAVE);
    assert!(game.session.removal_adopt_certificate(commit));
}

#[test]
fn a_session_without_an_attempt_joins_only_a_removal_that_counts_it() {
    let no_change = |_: &mut DropCommit| {};
    let targets = |commit: &mut DropCommit| commit.operation.target_set_digest ^= 1;
    let participants = |commit: &mut DropCommit| commit.operation.participant_set_digest ^= 1;
    let changes: [(fn(&mut DropCommit), bool); 3] =
        [(no_change, true), (targets, false), (participants, false)];
    for (change, joins) in changes {
        let mut game = Removal::new(5, 2);
        let mut commit = game.commit(CUT);
        commit.operation.sequence += 7;
        change(&mut commit);
        game.session.coordinated_drop.active = None;
        assert_eq!(game.session.removal_join_certificate(commit), joins);
        let active = game.session.coordinated_drop.active.as_ref();
        let certified = active.map(|it| (it.operation, it.trust.certified));
        let expected = (commit.operation, Some((CUT, commit.cut_digest)));
        assert_eq!(certified, joins.then_some(expected), "{commit:?}");
    }
}

/// The coordinator told this session another operation number than the others.
#[test]
fn the_operation_number_of_the_fallback_counts_once_the_coordinator_failed() {
    type Change = fn(&mut Removal, &mut DropPrepare, &mut u16);
    let rows: [(&str, u16, Change, bool); 9] = [
        ("all fits", 2, |_, _, _| {}, true),
        (
            "an impossible epoch",
            2,
            |_, prepare, _| prepare.operation.terminal_epoch = MAX_ADOPTED_EPOCH + 1,
            false,
        ),
        (
            "an operation that ended",
            2,
            |game, prepare, _| {
                let session = &mut game.session;
                session
                    .coordinated_drop_record_terminal_targets(prepare.operation, &prepare.targets);
            },
            false,
        ),
        (
            "the number that this session has",
            2,
            |game, prepare, _| prepare.operation = game.active().operation,
            false,
        ),
        (
            "the removal of player 3",
            2,
            |_, prepare, _| {
                prepare.targets[0].handle = 3;
                prepare.participants = vec![0, 1, 2, 4];
                let operation = &mut prepare.operation;
                operation.target_set_digest =
                    Session::coordinated_drop_target_digest(&prepare.targets);
                operation.participant_set_digest =
                    Session::coordinated_drop_participant_digest(&prepare.participants);
            },
            false,
        ),
        ("this session is the coordinator", 0, |_, _, _| {}, false),
        (
            "not from the fallback",
            2,
            |_, _, source| *source = 3,
            false,
        ),
        (
            "the coordinator did not fail",
            2,
            |game, _, _| game.active().trust.coordinator_gave_up = false,
            false,
        ),
        ("this session voted", 2, |game, _, _| game.count(2), false),
    ];
    for (text, local, change, follows) in rows {
        let mut game = Removal::at_cut(5, local);
        let active = game.active();
        active.trust.coordinator_gave_up = true;
        let before = active.operation;
        let mut prepare = DropPrepare {
            operation: before,
            targets: active.targets.clone(),
            participants: active.participants.clone(),
        };
        prepare.operation.sequence += 1;
        let mut source = 1;
        change(&mut game, &mut prepare, &mut source);
        game.session.removal_follow_fallback(&prepare, Some(source));
        let active = game.active();
        let (operation, cut) = if follows {
            (prepare.operation, None)
        } else {
            (before, Some(CUT))
        };
        assert_eq!((active.operation, active.cut), (operation, cut), "{text}");
        let renamed = |it: &DropReport| it.operation == operation;
        assert!(active.reports.values().all(renamed), "{text}");
    }
}

/// Four players, one is gone: this session and player 1 voted, and player 2 does not.
fn two_votes_of_three() -> Removal {
    let mut game = Removal::at_cut(4, 0);
    game.install(3, &TRUE);
    game.active().trust.cut_at = Some(game.now());
    game.pass(ms(500));
    game.count(0);
    game.count(1);
    let voted_at = game.ago(ms(200));
    game.active().trust.voted_at = Some(voted_at);
    game
}

#[test]
fn two_votes_of_three_suffice_only_if_the_third_is_heard_and_has_no_reason() {
    type Change = fn(&mut Removal);
    let rows: [(&str, Change, bool); 9] = [
        ("all fits", |_| {}, true),
        (
            "the cut is known for 499 ms",
            |game| {
                let at = game.ago(ms(499));
                game.active().trust.cut_at = Some(at);
            },
            false,
        ),
        (
            "this session voted 199 ms ago",
            |game| {
                let at = game.ago(ms(199));
                game.active().trust.voted_at = Some(at);
            },
            false,
        ),
        (
            "it is not known when this session voted",
            |game| game.active().trust.voted_at = None,
            false,
        ),
        (
            "the match may have split",
            |game| game.pass_without(&[2], ms(201)),
            false,
        ),
        (
            "the coordinator told player 2 another cut that is possible",
            |game| game.vote(2, CUT - 1, 4),
            false,
        ),
        (
            "player 2 may have got a false input from another one",
            |game| game.vote(2, CUT - 1, 9),
            false,
        ),
        (
            "player 2 claims all inputs, and votes for false ones",
            |game| {
                game.claims(2, CUT);
                game.vote(2, CUT - 1, 9);
            },
            true,
        ),
        ("player 2 voted too", |game| game.count(2), true),
    ];
    for (text, change, suffice) in rows {
        let mut game = two_votes_of_three();
        change(&mut game);
        assert_eq!(game.session.removal_votes_suffice(), suffice, "{text}");
    }
}

#[test]
fn one_vote_of_three_never_suffices_and_a_majority_does_at_once() {
    let mut game = two_votes_of_three();
    game.active().ready = ReadyTranscripts::default();
    game.count(0);
    assert!(!game.session.removal_votes_suffice());

    let mut game = Removal::at_cut(5, 0);
    game.install(3, &TRUE);
    for (voter, suffice) in [(0, false), (1, false), (2, true)] {
        game.count(voter);
        assert_eq!(game.session.removal_votes_suffice(), suffice, "{voter}");
    }
    game.session.coordinated_drop.active = None;
    assert!(!game.session.removal_votes_suffice());
}

/// One of two others that committed is honest, and it shows the same inputs.
#[test]
fn two_others_that_committed_the_same_inputs_suffice_with_the_own_vote() {
    for (voters, committed, suffice) in [
        (&[0, 1, 2][..], &[0, 1][..], true),
        (&[0, 1, 2], &[0], false),
        (&[0, 1, 2], &[0, 2], false),
        (&[0, 1, 3], &[0, 1], false),
        (&[0, 2], &[0, 1], false),
    ] {
        // Four of six votes are needed otherwise.
        let mut game = Removal::at_cut(7, 2);
        game.install(3, &TRUE);
        for &voter in voters {
            game.count(voter);
        }
        game.active().committed_acks.extend(committed);
        let text = format!("{voters:?} {committed:?}");
        assert_eq!(game.session.removal_votes_suffice(), suffice, "{text}");
        game.shows(1, HAVE + 1, &FALSE);
        assert!(
            !game.session.removal_votes_suffice(),
            "{text}, false inputs"
        );
    }
}

#[test]
fn a_certificate_takes_no_other_way_to_commit_away() {
    let mut game = two_votes_of_three();
    let digest = game.digest(&[5]);
    game.active().trust.certified = Some((CUT, digest));
    assert!(game.session.removal_votes_suffice());
    game.vote(2, CUT - 1, 4);
    assert!(!game.session.removal_votes_suffice(), "it may win");
}

#[test]
fn a_cut_is_final_for_its_author_its_voter_and_once_it_is_certified() {
    type Change = fn(&mut Removal);
    let rows: [(&str, u16, Change, bool); 5] = [
        ("nothing binds it", 2, |_| {}, true),
        ("it voted", 2, |game| game.count(2), false),
        (
            "certified",
            2,
            |game| game.active().trust.certified = Some((CUT, 1)),
            false,
        ),
        ("it leads", 0, |_| {}, false),
        (
            "it took over",
            1,
            |game| game.active().acting_coordinator = Some(1),
            false,
        ),
    ];
    for (text, local, change, forgets) in rows {
        let mut game = Removal::at_cut(5, local);
        change(&mut game);
        let active = game.active();
        assert_eq!(Session::removal_forget_cut(active), forgets, "{text}");
        assert_eq!(active.cut, (!forgets).then_some(CUT), "{text}");
    }
}

/// What was said about the old cut must not count for the next one.
#[test]
fn nothing_about_a_forgotten_cut_stays() {
    let mut game = Removal::at_cut(5, 2);
    game.receive(1, &TRUE);
    game.vouches(3, &TRUE);
    game.count(1);
    let commit = game.commit(CUT);
    let now = Some(game.now());
    let active = game.active();
    active.pending_commit = Some(commit);
    active.trust.disputed.insert(1);
    active.trust.skipped.insert(1);
    active.trust.cut_at = now;
    active.trust.claims_heard_at = now;
    active.trust.all_heard_at = now;
    active.trust.voted_at = now;
    active.trust.distrusted.insert(3);
    Session::removal_reset_cut(active);
    assert_eq!(active.phase, CoordinatedDropPhase::Inventory);
    assert_eq!((active.cut, active.pending_commit), (None, None));
    assert_eq!((active.ready.count(), active.ready.digest()), (0, None));
    assert!(active.backfill_chunks.is_empty() && active.backfill_donor.is_none());
    let trust = &active.trust;
    assert!(trust.vouchers.is_empty() && trust.disputed.is_empty() && trust.skipped.is_empty());
    let times = [trust.cut_at, trust.claims_heard_at, trust.all_heard_at];
    assert_eq!((times, trust.voted_at), ([None; 3], None));
    assert!(trust.distrusted.contains(&3), "it still lied");
}

#[test]
fn the_latest_own_word_of_a_voter_counts_but_gets_no_more_time() {
    let mut game = Removal::at_cut(5, 0);
    let vote = |game: &mut Removal| {
        let value = |digest: u64, game: &mut Removal| {
            (0..9_u8).find(|&it| game.digest(&[it]) == digest).unwrap()
        };
        let vote = *game.active().trust.votes.get(&2).unwrap();
        (vote.cut, value(vote.digest, game), vote.direct, vote.since)
    };
    let first = game.now();
    game.vote_from(1, 2, CUT, 5);
    assert_eq!(vote(&mut game), (CUT, 5, false, first));
    game.wait(ms(100));
    game.vote_from(1, 2, CUT, 5);
    assert_eq!(vote(&mut game), (CUT, 5, false, first), "nothing new");
    let second = game.now();
    game.vote_from(1, 2, CUT, 6);
    assert_eq!(vote(&mut game), (CUT, 6, false, second));

    game.wait(ms(100));
    let own = game.now();
    game.vote(2, CUT, 6);
    assert_eq!(vote(&mut game), (CUT, 6, true, own));
    game.wait(ms(100));
    game.vote_from(1, 2, CUT, 5);
    assert_eq!(vote(&mut game), (CUT, 6, true, own), "a relay adds nothing");
    game.vote(2, CUT + 1, 6);
    assert_eq!(vote(&mut game), (CUT + 1, 6, true, own));
    game.vote(2, CUT + 1, 7);
    assert_eq!(vote(&mut game), (CUT + 1, 7, true, own));

    // Its proof was for the vote before.
    game.active().trust.proved.insert(2);
    game.vote(2, CUT + 1, 7);
    assert_eq!(game.proved(), [2], "the same vote again");
    game.vote(2, CUT + 1, 8);
    assert_eq!(game.proved(), [] as [u16; 0]);
}

#[test]
fn two_equal_votes_prove_their_inputs_if_nobody_may_have_forged_one() {
    for (from, value, distrusted, proves) in [
        (2, 5, &[1, 2][..], true),
        (2, 6, &[1, 2], false),
        // Player 1 may vote in the name of player 2.
        (1, 5, &[1, 2], false),
        // Nobody else is believed, so there is nothing to lose.
        (1, 5, &[1, 2, 3], true),
    ] {
        let mut game = Removal::at_cut(5, 0);
        game.active().trust.distrusted.extend(distrusted);
        game.vote(1, CUT, 5);
        assert_eq!(game.proved(), [] as [u16; 0]);
        game.vote_from(from, 2, CUT, value);
        let left: Vec<u16> = distrusted.iter().copied().filter(|&it| it > 2).collect();
        let (proved, left) = if proves {
            (vec![1, 2], left)
        } else {
            (Vec::new(), distrusted.to_vec())
        };
        let text = format!("{from} {value} {distrusted:?}");
        assert_eq!(game.proved(), proved, "{text}");
        assert_eq!(game.distrusted(), left, "{text}");
    }
}

#[test]
fn inputs_prove_only_the_own_vote_for_exactly_them() {
    type Change = fn(&mut Removal, &mut DropBackfill);
    let next = CUT + 1;
    let rows: [(&str, u16, Frame, Change, bool); 9] = [
        ("all fits", 2, next, |_, _| {}, true),
        (
            "somebody else says that it voted",
            1,
            next,
            |_, _| {},
            false,
        ),
        (
            "the cut of this session",
            2,
            next,
            |game, _| game.active().cut = Some(CUT + 1),
            false,
        ),
        ("a vote for a later cut", 2, next + 1, |_, _| {}, false),
        (
            "the inputs of somebody else",
            2,
            next,
            |_, chunk| chunk.donor = 1,
            false,
        ),
        (
            "the same removal under another number",
            2,
            next,
            |_, chunk| chunk.operation.sequence += 1,
            true,
        ),
        (
            "the next generation of the removed player",
            2,
            next,
            |game, chunk| {
                let targets = &game.active().targets;
                chunk.operation.target_set_digest =
                    Session::coordinated_drop_target_digest_ahead(targets, 1);
            },
            true,
        ),
        (
            "another removal",
            2,
            next,
            |_, chunk| chunk.operation.target_set_digest += 1,
            false,
        ),
        (
            "other inputs",
            2,
            next,
            |_, chunk| *chunk.bytes.last_mut().unwrap() = 9,
            false,
        ),
    ];
    for (text, from, cut, change, proves) in rows {
        let mut game = Removal::at_cut(5, 0);
        game.vote_from(from, 2, cut, 6);
        let mut chunk = game.chunk(2, &[3, 4, 5, 6]);
        change(&mut game, &mut chunk);
        game.session.removal_note_proof(2, &chunk);
        let proved = if proves { vec![2] } else { Vec::new() };
        assert_eq!(game.proved(), proved, "{text}");
    }
}

#[test]
fn a_new_leader_takes_the_highest_proved_cut_and_one_that_only_lacks_its_vote() {
    // With four players, one proof is enough. With more, this session checks it, or two agree.
    for (players, own, highest) in [
        (4, &TRUE[..], CUT + 1),
        (5, &[], Frame::NULL),
        (5, &TRUE, CUT),
        (5, &FALSE, CUT),
        (5, &[3, 4, 5, 6], CUT + 1),
        (5, &[3, 4, 5, 7], CUT),
    ] {
        let mut game = Removal::at_cut(players, 0);
        game.install(3, own);
        game.vote(1, CUT, 5);
        game.vote(2, CUT + 1, 6);
        let text = format!("{players} players, {own:?}");
        assert_eq!(game.proved_cut(), Frame::NULL, "{text}");
        game.active().trust.proved.extend([1, 2]);
        assert_eq!(game.proved_cut(), highest, "{text}");
    }

    let mut game = Removal::at_cut(6, 0);
    game.vote(1, CUT, 5);
    game.vote(2, CUT + 1, 6);
    game.vote(3, CUT + 1, 7);
    game.active().trust.proved.extend([1, 2, 3]);
    assert_eq!(game.proved_cut(), Frame::NULL, "no two agree");
    game.vote(3, CUT + 1, 6);
    assert_eq!(game.proved_cut(), CUT + 1);
    game.active().trust.distrusted.insert(2);
    assert_eq!(game.proved_cut(), Frame::NULL);
    assert_eq!(Session::removal_agreed_cut(game.active()), None);

    // Three votes are needed. The own one is missing.
    for (second, value, held_at, agreed) in [
        (CUT, 5, CUT, Some(CUT)),
        (CUT, 6, CUT, None),
        (CUT + 1, 5, CUT, None),
        (CUT, 5, CUT + 1, None),
    ] {
        let mut game = Removal::at_cut(5, 0);
        game.vote(1, CUT, 5);
        game.vote(2, second, value);
        game.active().trust.proved.extend([1, 2]);
        game.active().held_at = held_at;
        let text = format!("{second:?} {value} {held_at:?}");
        assert_eq!(Session::removal_agreed_cut(game.active()), agreed, "{text}");
        game.active().trust.proved.remove(&1);
        assert_eq!(Session::removal_agreed_cut(game.active()), None, "{text}");
    }
}

#[test]
fn a_digest_covers_the_last_frames_of_all_targets() {
    let targets = [3, 4].map(|handle| DropTarget {
        handle,
        generation: 0,
    });
    let digest = |bytes: &[u8], frames| Session::removal_digest(&targets, bytes, frames);
    let last = digest(&[5, 6], 1);
    assert_ne!(last, None);
    assert_eq!(digest(&[1, 2, 5, 6], 1), last);
    assert_ne!(digest(&[1, 2, 5, 6], 2), last);
    assert_ne!(digest(&[1, 2, 5, 6], 2), digest(&[1, 9, 5, 6], 2));
    assert_ne!(digest(&[6, 5], 1), last, "the inputs of the two swapped");
    assert_eq!(digest(&[5, 6], 2), None, "too short");
}

/// The digest of a vote covers only the last input, so a voucher covers all that somebody lacks.
#[test]
fn everybody_that_lacks_inputs_gets_a_digest_of_all_of_them() {
    let mut game = Removal::at_cut(6, 0);
    // Player 1 has all, 2 voted for the cut itself, 3 for another one, and 4 only in a relayed copy.
    game.claims(1, CUT);
    game.vote(2, CUT, 5);
    game.vote(3, CUT + 1, 6);
    game.vote_from(1, 4, CUT, 5);
    game.sent();
    game.session.removal_vouch();
    assert_eq!(game.sent(), [], "this session lacks them too");

    game.install(3, &TRUE);
    game.session.removal_vouch();
    let voucher = MessageBody::DropReport(DropReport {
        operation: game.active().operation,
        participant: 0,
        stage: DropReportStage::Donor,
        exposed_confirmed: CUT,
        cut: HAVE + 1,
        cut_digest: game.digest(&TRUE),
        receipts: Vec::new(),
        history: DropHistory::NONE,
    });
    assert_eq!(game.sent(), [(3, voucher.clone()), (4, voucher)]);
}

#[test]
fn a_voucher_counts_from_its_author_and_for_the_cut() {
    for (source, cut, noted) in [
        (Some(2), CUT, true),
        (Some(1), CUT, false),
        (Some(2), HAVE, false),
    ] {
        let mut game = Removal::at_cut(5, 0);
        let mut report = game.report(2, DropReportStage::Donor, HAVE + 1, 5);
        report.exposed_confirmed = cut;
        game.session.removal_note_voucher(&report, source);
        let voucher = game.active().trust.vouchers.get(&2).copied();
        let expected = noted.then_some((HAVE + 1, report.cut_digest));
        assert_eq!(voucher, expected, "{source:?} {cut:?}");
    }
}

#[test]
fn inputs_that_nobody_else_claims_are_believed() {
    let mut game = Removal::at_cut(5, 0);
    assert!(!game.believes(), "nothing is here");
    game.receive(1, &FALSE);
    assert!(game.believes());

    // Not before all are here.
    game.active().expected_backfill_chunks = Some(2);
    assert!(!game.believes());
    game.active().expected_backfill_chunks = Some(1);
    game.active().next_backfill_chunk = 1;
    assert!(!game.believes(), "they are installed already");

    // Nothing is missing.
    let mut game = Removal::at_cut(5, 0);
    game.claims(0, CUT);
    game.receive(1, &FALSE);
    game.claims(2, CUT);
    assert!(game.believes());
}

#[test]
fn a_claimant_that_is_heard_has_half_a_second_to_object() {
    let mut game = Removal::at_cut(5, 0);
    game.claims(1, CUT);
    game.claims(2, CUT);
    game.receive(1, &TRUE);
    game.active().trust.all_heard_at = Some(game.now());
    game.pass(ms(499));
    assert!(!game.believes());
    game.pass(ms(1));
    assert!(game.believes());

    // Its word cannot arrive now, so wait until it is almost lost.
    game.pass_without(&[2], ms(201));
    assert!(!game.believes());
    game.pass_without(&[2], ms(1298));
    assert!(!game.believes());
    game.pass_without(&[2], ms(1));
    game.active().trust.all_heard_at = None;
    assert!(game.believes());

    // One that reported nothing may have them.
    let mut game = Removal::at_cut(5, 0);
    game.receive(1, &TRUE);
    game.active().reports.remove(&3);
    assert!(!game.believes());
    game.active().trust.distrusted.insert(3);
    assert!(game.believes(), "nobody asks a liar");
}

/// Player 3 claims the inputs too, so without a witness they are not believed at once.
#[test]
fn a_witness_is_somebody_else_that_is_believed_and_saw_all_inputs() {
    type Change = fn(&mut Removal);
    let rows: [(&str, Change, bool); 6] = [
        ("player 2 vouches", |game| game.vouches(2, &TRUE), true),
        ("the donor itself", |game| game.vouches(1, &TRUE), false),
        (
            "a known liar",
            |game| {
                game.vouches(2, &TRUE);
                game.active().trust.distrusted.insert(2);
            },
            false,
        ),
        (
            "for fewer inputs",
            |game| {
                let digest = game.digest(&TRUE);
                game.active().trust.vouchers.insert(2, (CUT, digest));
            },
            false,
        ),
        (
            "who passed them on",
            |game| {
                game.vouches(2, &TRUE);
                game.active().trust.grid_from = [2].into();
            },
            false,
        ),
        (
            "the donor, if somebody else passed them on",
            |game| {
                game.vouches(1, &TRUE);
                game.active().trust.grid_from = [2].into();
            },
            true,
        ),
    ];
    for (text, change, believed) in rows {
        let mut game = Removal::at_cut(5, 0);
        game.claims(3, CUT);
        game.receive(1, &TRUE);
        change(&mut game);
        let distrusted = game.distrusted();
        assert_eq!(game.believes(), believed, "{text}");
        assert_eq!(game.distrusted(), distrusted, "{text}");
        assert!(game.disputed().is_empty(), "{text}");
        let now = game.now();
        assert_eq!(game.active().trust.grid_at, Some(now), "{text}");
    }
}

#[test]
fn a_donor_is_not_believed_if_two_others_or_its_own_word_contradict_it() {
    let mut game = Removal::at_cut(5, 0);
    game.receive(1, &FALSE);
    game.vouches(2, &TRUE);
    game.vouches(3, &TRUE);
    assert!(!game.believes());
    assert_eq!((game.distrusted(), game.disputed()), (vec![1], Vec::new()));
    assert!(game.active().backfill_chunks.is_empty());

    let mut game = Removal::at_cut(5, 0);
    game.receive(1, &FALSE);
    game.vouches(1, &TRUE);
    assert!(!game.believes());
    assert_eq!((game.distrusted(), game.disputed()), (vec![1], Vec::new()));

    // Nobody else is left, so there is nothing to lose.
    let mut game = Removal::at_cut(5, 0);
    game.receive(1, &FALSE);
    game.vouches(1, &TRUE);
    game.active().trust.distrusted.extend([2, 3]);
    assert!(game.believes());
    assert_eq!(
        (game.distrusted(), game.disputed()),
        (vec![2, 3], Vec::new())
    );
}

/// Nobody can tell which of the two lies, so both must show their inputs.
#[test]
fn one_word_against_another_is_a_dispute() {
    let mut game = Removal::at_cut(5, 0);
    let announced = game.report(1, DropReportStage::Donor, HAVE + 1, 5);
    game.session
        .coordinated_drop_accept_report_from(announced, Some(1))
        .unwrap();
    assert!(game.active().donor_announcements.contains_key(&1));
    game.receive(1, &FALSE);
    game.vouches(2, &TRUE);
    assert!(!game.believes());
    assert_eq!((game.distrusted(), game.disputed()), (Vec::new(), vec![1]));
    let now = game.now();
    let active = game.active();
    assert_eq!(active.trust.disputed_at, Some(now));
    assert!(active.backfill_chunks.is_empty() && active.donor_announcements.is_empty());

    // The other one shows its inputs, but the first one still vouches for its own.
    game.receive(2, &TRUE);
    game.vouches(1, &FALSE);
    assert!(!game.believes());
    assert_eq!(
        (game.distrusted(), game.disputed()),
        (Vec::new(), vec![1, 2])
    );
    assert!(!game.active().backfill_chunks.is_empty(), "all are shown");
}

/// The relay may have changed them, so the donor may be honest.
#[test]
fn relayed_inputs_that_somebody_contradicts_are_skipped() {
    let mut game = Removal::at_cut(5, 0);
    game.receive_from(2, 1, &FALSE);
    game.vouches(3, &TRUE);
    assert!(!game.believes());
    assert_eq!(
        (game.distrusted(), game.disputed()),
        (Vec::new(), Vec::new())
    );
    let active = game.active();
    assert_eq!(
        active.trust.skipped.iter().copied().collect::<Vec<_>>(),
        [1]
    );
    assert!(active.backfill_chunks.is_empty());
}

#[test]
fn everybody_with_the_inputs_helps_after_half_a_second_until_all_voted() {
    type Change = fn(&mut Removal);
    let rows: [(&str, Change, bool); 5] = [
        ("player 3 did not vote", |_| {}, true),
        ("all voted", |game| game.vote(3, CUT, 5), false),
        (
            "somebody else says that player 3 voted",
            |game| game.vote_from(1, 3, CUT, 5),
            true,
        ),
        (
            "player 3 voted for another cut",
            |game| game.vote(3, CUT + 1, 6),
            true,
        ),
        (
            "the cut is known for 499 ms",
            |game| {
                let at = game.ago(ms(499));
                game.active().trust.cut_at = Some(at);
            },
            false,
        ),
    ];
    for (text, change, helps) in rows {
        let mut game = Removal::at_cut(5, 0);
        game.install(3, &TRUE);
        game.active().trust.cut_at = Some(game.now());
        game.vote(1, CUT, 5);
        game.vote(2, CUT, 5);
        game.pass(ms(500));
        change(&mut game);
        let targets = game.active().targets.clone();
        let must_help = |start| game.session.removal_must_help(&targets, start, CUT);
        assert_eq!(must_help(Some(HAVE + 1)), helps, "{text}");
        assert!(!must_help(None), "{text}: nobody lacks anything");
        let next = CUT + 1;
        let session = &game.session;
        assert!(!session.removal_must_help(&targets, Some(next), next));

        // The same after the commit: the inputs, and first whose they are.
        game.sent();
        game.session.removal_help_after_commit();
        let sent = game.sent();
        let to: Vec<u16> = sent.iter().map(|(to, _)| *to).collect();
        let expected = if helps {
            vec![1, 1, 2, 2, 3, 3]
        } else {
            vec![]
        };
        assert_eq!(to, expected, "{text}");
        if let [(_, announced), (_, inputs), ..] = &sent[..] {
            let announcement = game.report(0, DropReportStage::Donor, HAVE + 1, 5);
            assert_eq!(*announced, MessageBody::DropReport(announcement));
            let chunk = game.chunk(0, &TRUE);
            assert_eq!(*inputs, MessageBody::DropBackfill(chunk));
        }
    }
}

#[test]
fn a_donor_from_the_inventory_needs_no_announcement() {
    let mut game = Removal::at_cut(5, 0);
    game.install(3, &TRUE);
    let operation = game.active().operation;
    let targets = game.active().targets.clone();
    game.sent();
    let result = game
        .session
        .removal_donate(operation, &targets, HAVE + 1, CUT, false);
    result.unwrap();
    let chunk = MessageBody::DropBackfill(game.chunk(0, &TRUE));
    assert_eq!(game.sent(), [1, 2, 3].map(|to| (to, chunk.clone())));
}

/// Player 1 claims the missing inputs, and does not send them.
fn waits_for_player_1() -> Removal {
    let mut game = Removal::at_cut(5, 0);
    game.claims(1, CUT);
    let announced = game.report(1, DropReportStage::Donor, HAVE + 1, 5);
    game.session
        .coordinated_drop_accept_report_from(announced, Some(1))
        .unwrap();
    game.active().trust.disputed.insert(3);
    game.session.removal_drop_useless_donor();
    let now = game.now();
    assert_eq!(game.active().trust.donor_since, Some((1, now)));
    game
}

#[test]
fn a_donor_that_sends_nothing_for_half_a_second_is_replaced() {
    for (silent, distrusted, skipped) in [(&[][..], vec![1], vec![]), (&[1], vec![], vec![1])] {
        let mut game = waits_for_player_1();
        let since = game.active().trust.donor_since;
        game.pass_without(silent, ms(499));
        game.session.removal_drop_useless_donor();
        assert_eq!(game.active().trust.donor_since, since);
        assert_eq!(game.active().donor_announcements.len(), 1);
        // A part of them is not enough.
        game.receive(1, &TRUE);
        game.active().expected_backfill_chunks = Some(2);
        game.pass_without(silent, ms(1));
        game.session.removal_drop_useless_donor();
        assert_eq!(game.distrusted(), distrusted);
        let active = game.active();
        let skips: Vec<u16> = active.trust.skipped.iter().copied().collect();
        assert_eq!(skips, skipped);
        assert_eq!(active.trust.donor_since, None);
        assert!(active.donor_announcements.is_empty() && active.backfill_chunks.is_empty());
        // Without its word nothing stands against somebody else.
        assert_eq!(active.trust.disputed.is_empty(), !distrusted.is_empty());
    }
}

#[test]
fn the_next_donor_gets_its_own_half_second() {
    let mut game = waits_for_player_1();
    game.pass(ms(400));
    game.active().trust.skipped.insert(1);
    game.claims(2, CUT);
    game.session.removal_drop_useless_donor();
    let now = game.now();
    assert_eq!(game.active().trust.donor_since, Some((2, now)));
    game.pass(ms(499));
    game.session.removal_drop_useless_donor();
    assert_eq!(game.distrusted(), [] as [u16; 0]);
}

#[test]
fn nobody_waits_for_a_donor_that_is_not_needed() {
    type Change = fn(&mut Removal);
    let rows: [(&str, Change); 4] = [
        ("this session has the inputs", |game| game.install(3, &TRUE)),
        ("this session voted already", |game| {
            game.active().phase = CoordinatedDropPhase::Ready
        }),
        ("all are here and wait for a witness", |game| {
            game.active().trust.grid_at = Some(game.now())
        }),
        ("no cut is known", |game| game.active().cut = None),
    ];
    for (text, change) in rows {
        let mut game = waits_for_player_1();
        change(&mut game);
        game.pass(ms(500));
        game.session.removal_drop_useless_donor();
        assert_eq!(game.active().trust.donor_since, None, "{text}");
        assert!(game.distrusted().is_empty(), "{text}");
    }
}

/// Players 1 and 2 contradict each other. Player 1 showed its inputs, and player 2 does not.
#[test]
fn who_speaks_against_a_donor_and_shows_nothing_is_not_believed_after_1500_ms() {
    type Change = fn(&mut Removal);
    let rows: [(&str, u64, Change, &[u16]); 5] = [
        ("too early", 1499, |_| {}, &[]),
        ("late", 1500, |_| {}, &[2]),
        (
            "its inputs are here",
            1500,
            |game| game.active().trust.grid_at = Some(game.now()),
            &[],
        ),
        (
            "nobody is disputed any more",
            1500,
            |game| game.active().trust.disputed.clear(),
            &[],
        ),
        (
            "not heard",
            1500,
            |game| game.pass_without(&[2], ms(201)),
            &[],
        ),
    ];
    for (text, wait, change, distrusted) in rows {
        let mut game = Removal::at_cut(5, 0);
        game.receive(1, &FALSE);
        game.vouches(2, &TRUE);
        assert!(!game.believes());
        game.vouches(1, &FALSE);
        game.pass(ms(wait));
        change(&mut game);
        game.session.removal_drop_useless_donor();
        assert_eq!(game.distrusted(), distrusted, "{text}");
    }
}

#[test]
fn a_dishonest_donor_loses_its_word_and_a_relayed_one_only_its_turn() {
    for (from, distrusted, skipped) in [(1, vec![1], false), (2, vec![], true)] {
        let mut game = Removal::at_cut(5, 0);
        game.receive_from(from, 1, &FALSE);
        game.active().trust.disputed.insert(3);
        game.session.removal_reject_donor(1);
        assert_eq!(game.distrusted(), distrusted, "from {from}");
        let active = game.active();
        assert_eq!(active.trust.skipped.contains(&1), skipped, "from {from}");
        assert_eq!(active.trust.disputed.contains(&3), skipped, "from {from}");
        assert!(active.backfill_chunks.is_empty(), "from {from}");
    }
}

/// The cut is there only because player 1 claims inputs that nobody else has.
fn led_by_an_empty_claim(players: u16, local: u16) -> Removal {
    let mut game = Removal::at_cut(players, local);
    game.claims(1, CUT);
    game.session.removal_drop_empty_claims();
    game
}

#[test]
fn the_leader_chooses_again_without_a_claimant_that_sends_nothing_for_half_a_second() {
    type Change = fn(&mut Removal);
    let rows: [(&str, u16, u64, Change, &[u16]); 11] = [
        ("late", 0, 500, |_| {}, &[1]),
        ("too early", 0, 499, |_| {}, &[]),
        ("this session does not lead", 2, 500, |_| {}, &[]),
        ("this session voted", 0, 500, |game| game.count(0), &[]),
        (
            "its inputs are here",
            0,
            500,
            |game| game.active().trust.grid_at = Some(game.now()),
            &[],
        ),
        (
            "nobody claims anything",
            0,
            500,
            |game| game.claims(1, CUT - 1),
            &[],
        ),
        (
            "player 2 claims nothing, so it has them from somewhere",
            0,
            500,
            |game| game.vote(2, CUT, 5),
            &[],
        ),
        ("its own vote", 0, 500, |game| game.vote(1, CUT, 5), &[1]),
        ("another cut", 0, 500, |game| game.vote(2, CUT - 1, 4), &[1]),
        (
            "two claimants vote for the same",
            0,
            500,
            |game| {
                game.claims(2, CUT);
                game.vote(1, CUT, 5);
                game.vote(2, CUT, 5);
            },
            &[],
        ),
        (
            "two claimants vote for different inputs",
            0,
            500,
            |game| {
                game.claims(2, CUT);
                game.vote(1, CUT, 5);
                game.vote(2, CUT, 6);
            },
            &[1, 2],
        ),
    ];
    for (text, local, wait, change, distrusted) in rows {
        let mut game = led_by_an_empty_claim(5, local);
        let began = Some(game.now());
        game.pass(ms(wait));
        change(&mut game);
        game.session.removal_drop_empty_claims();
        let again = !distrusted.is_empty();
        assert_eq!(game.distrusted(), distrusted, "{text}");
        let trust = &game.active().trust;
        let times = (trust.cut_at, trust.all_heard_at, trust.claims_heard_at);
        let expected = if again { None } else { began };
        assert_eq!(times, (expected, expected, expected), "{text}");
        assert_eq!(game.active().cut, (!again).then_some(CUT), "{text}");
    }
}

/// It may have voted for the cut already, and its vote is only late.
#[test]
fn the_time_of_a_claimant_runs_only_while_it_is_heard() {
    let mut game = led_by_an_empty_claim(5, 0);
    game.pass_without(&[1], ms(600));
    game.session.removal_drop_empty_claims();
    assert_eq!(game.distrusted(), [] as [u16; 0]);
    let now = Some(game.now());
    assert_eq!(game.active().trust.claims_heard_at, now);

    // One that timed out does not come back.
    game.endpoint(1).report_disconnect_for_tests();
    game.pass(ms(500));
    game.session.removal_drop_empty_claims();
    assert_eq!(game.distrusted(), [1]);
}

#[test]
fn the_time_for_objections_runs_only_while_all_are_heard() {
    let began = |game: &mut Removal| {
        game.session.removal_drop_empty_claims();
        game.active().trust.all_heard_at.unwrap()
    };
    let mut game = Removal::at_cut(5, 0);
    let start = began(&mut game);
    game.pass(ms(100));
    assert_eq!(began(&mut game), start);
    game.pass_without(&[3], ms(201));
    assert_eq!(began(&mut game), game.now(), "player 3 is silent");
    let start = game.now();
    game.endpoint(3).report_disconnect_for_tests();
    game.pass(ms(100));
    assert_eq!(began(&mut game), start, "nobody waits for one that is gone");
}

/// The removed player may have sent nothing at all, and who confirmed nothing reports frame 0. One
/// false claim must not cost the honest ones their word: without them no cut can be chosen again.
#[test]
fn who_holds_no_input_claims_none_at_a_cut_of_0() {
    let mut game = Removal::holding(5, 0, &[]);
    let nothing = game.active().reports.get(&0).unwrap().clone();
    assert_eq!(nothing.exposed_confirmed, Frame::new(0));
    assert!(nothing
        .receipts
        .iter()
        .all(|it| it.contiguous_through.is_null()));
    for honest in [2, 3] {
        game.claims(honest, Frame::NULL);
    }
    game.claims(1, Frame::new(0));
    game.session.drive_coordinated_drop();
    assert_eq!(game.active().cut, Some(Frame::new(0)));
    assert!(!game.active().ready.is_counted(0), "it waits for player 1");
    game.pass(ms(1));
    game.session.drive_coordinated_drop();
    game.pass(ms(500));
    game.session.drive_coordinated_drop();
    assert_eq!(game.distrusted(), [1]);
    assert_eq!(game.active().cut, Some(Frame::new(0)), "chosen again");
    assert!(game.active().ready.is_counted(0));
}

/// The default frame 0 cannot be taken back, so the leader writes it only if nobody has the inputs.
#[test]
fn only_a_leader_that_believes_no_claim_writes_the_default_input() {
    type Change = fn(&mut Removal);
    let rows: [(&str, u16, Change, bool); 9] = [
        ("player 1 lied", 0, |_| {}, true),
        (
            "player 2 did not report yet",
            0,
            |game| drop(game.active().reports.remove(&2)),
            false,
        ),
        (
            "player 2 is gone",
            0,
            |game| {
                game.active().reports.remove(&2);
                game.endpoint(2).report_disconnect_for_tests();
            },
            true,
        ),
        (
            "player 2 is not believed either",
            0,
            |game| {
                game.active().reports.remove(&2);
                game.active().trust.distrusted.insert(2);
            },
            true,
        ),
        (
            "it is believed",
            0,
            |game| game.active().trust.distrusted.clear(),
            false,
        ),
        (
            "player 2 claims it too",
            0,
            |game| game.claims(2, Frame::new(0)),
            false,
        ),
        (
            "player 2 voted, so it hands them over",
            0,
            |game| game.vote(2, Frame::new(0), 7),
            false,
        ),
        (
            "only the liar voted",
            0,
            |game| game.vote(1, Frame::new(0), 7),
            true,
        ),
        ("this session does not lead", 2, |_| {}, false),
    ];
    for (text, local, change, writes) in rows {
        let mut game = Removal::holding(5, local, &[]);
        for player in [0, 2, 3] {
            game.claims(player, Frame::NULL);
        }
        game.claims(1, Frame::new(0));
        game.active().trust.distrusted.insert(1);
        change(&mut game);
        let targets = game.active().targets.clone();
        let session = &mut game.session;
        session
            .coordinated_drop_install_pristine_stand_ins(&targets)
            .unwrap();
        let written = session.coordinated_drop_local_history_complete(&targets, Frame::new(0));
        assert_eq!(written, writes, "{text}");
    }
}

/// Nobody has an input of player 4, but player 1 claims frame 0 and sends nothing.
#[test]
fn a_false_claim_at_the_start_of_a_match_does_not_stop_the_removal() {
    let mut games = [0, 2, 3].map(|local| Removal::connected(5, local));
    let target = PlayerHandle::new(4);
    games[0]
        .session
        .start_coordinated_drop(target, false)
        .unwrap();
    games[0].claims(1, Frame::new(0));
    let lie = games[0].active().reports.get(&1).unwrap().clone();
    let cut = |game: &Removal| {
        let fence = game.session.coordinated_drop.committed.get(&target);
        fence.map(|it| it.cut)
    };
    for _ in 0..30 {
        let mut messages = Vec::new();
        for game in &mut games {
            game.session.drive_coordinated_drop();
            let from = game.local;
            let sent = game.sent_all().into_iter();
            messages.extend(sent.map(|(to, body)| (from, to, body)));
        }
        for game in &mut games {
            game.pass(ms(50));
            for (from, to, body) in &messages {
                if *to == game.local {
                    game.receive_message(*from, body.clone());
                }
            }
            game.receive_message(1, MessageBody::DropReport(lie.clone()));
        }
    }
    for game in &games {
        assert_eq!(game.session.halt_confirmed_ceiling, None, "{}", game.local);
        assert_eq!(cut(game), Some(Frame::new(0)), "{}", game.local);
    }
}
