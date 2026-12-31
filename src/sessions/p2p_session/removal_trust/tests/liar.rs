//! One player follows a script that lies. The others must never play on with different inputs of the
//! crashed player (#1317).
//!
//! They play whole matches, up to hundreds in one test. Miri would need hours, so it skips them.

use super::players::{Net, STEP};
use super::*;
use crate::network::messages::{DropAbort, DropAbortReason};

const ALWAYS: u64 = u64::MAX;
/// False inputs up to an earlier cut. The last one is true.
const EARLIER: [u8; 2] = [7, 4];

/// What the liar says about itself, or in the name of another one.
#[derive(Clone, Copy, Debug)]
enum Say {
    Prepare,
    /// It confirmed frames up to the first number, and has those from the second to the third.
    Has(i32, i32, i32),
    HasOf(u16, i32, i32, i32),
    Cut,
    CutOf(u16),
    /// Announces inputs and hands them over.
    Donate,
    DonateOf(u16),
    Vouch,
    Vote,
    /// Votes for a cut that is too early for all. They forget the cut.
    VoteTooEarly,
    Commit,
    Committed,
    CommittedOf(u16),
    VoteOf(u16),
    GiveUp(DropAbortReason),
}

#[derive(Clone, Debug)]
struct Line {
    to: u16,
    from: u64,
    until: u64,
    say: Say,
}

#[derive(Clone, Debug)]
struct Plan {
    players: u16,
    liar: Option<u16>,
    held: Vec<u8>,
    confirmed: Vec<i32>,
    begins: Vec<u64>,
    /// The inputs after [`HAVE`] that each one gets from the liar. The last one is that of the cut.
    told: Vec<Vec<u8>>,
    lines: Vec<Line>,
    /// When the liar starts the removal once more, under the next number.
    again: Option<u64>,
    /// Then it also names the next generation of the crashed player.
    next_generation: bool,
    /// The first one does not count the second one ([`Net::does_not_count`]).
    narrow: Option<(u16, u16)>,
    /// When the last packets of the crashed player get to this one.
    late_packets: Option<(u16, u64)>,
    dies: Option<(u16, u64)>,
    blocks: Vec<(u16, u16, u64, u64)>,
    latency: u64,
}

impl Plan {
    fn new(players: u16) -> Self {
        let survivors = usize::from(players - 1);
        Self {
            players,
            liar: Some(0),
            held: vec![2; survivors],
            confirmed: vec![2; survivors],
            begins: vec![0; survivors],
            told: vec![TRUE.to_vec(); survivors],
            lines: Vec::new(),
            again: None,
            next_generation: false,
            narrow: None,
            late_packets: None,
            dies: None,
            blocks: Vec::new(),
            latency: STEP,
        }
    }

    fn told(mut self, to: u16, inputs: &[u8]) -> Self {
        self.told[usize::from(to)] = inputs.to_vec();
        self
    }

    /// The liar repeats this in every step.
    fn tell(mut self, to: u16, times: std::ops::Range<u64>, says: &[Say]) -> Self {
        self.lines.extend(says.iter().map(|&say| Line {
            to,
            from: times.start,
            until: times.end,
            say,
        }));
        self
    }

    fn messages(&self, prepare: &DropPrepare, line: &Line) -> Vec<MessageBody> {
        let me = self.liar.unwrap();
        let target = self.players - 1;
        let told = &self.told[usize::from(line.to)];
        let digest = |values: &[u8]| {
            let mut hasher = DeterministicHasher::new();
            for value in values {
                hasher.write(&target.to_le_bytes());
                hasher.write(&[*value]);
            }
            hasher.finish()
        };
        let last = digest(&told[told.len() - 1..]);
        let cut = HAVE + i32::try_from(told.len()).unwrap();
        let start = HAVE + 1;
        let report = |participant, stage, cut, cut_digest| DropReport {
            operation: prepare.operation,
            participant,
            stage,
            exposed_confirmed: Frame::NULL,
            cut,
            cut_digest,
            history: DropHistory::NONE,
            receipts: Vec::new(),
        };
        let vote = |participant, stage| {
            let digest = digest(told);
            MessageBody::DropReport(DropReport {
                history: DropHistory { start, digest },
                ..report(participant, stage, cut, last)
            })
        };
        let has = |participant, confirmed, from, through| {
            MessageBody::DropReport(DropReport {
                exposed_confirmed: Frame::new(confirmed),
                receipts: vec![DropReceipt {
                    target,
                    available_from: Frame::new(from),
                    contiguous_through: Frame::new(through),
                }],
                ..report(participant, DropReportStage::Inventory, Frame::NULL, 0)
            })
        };
        let names_cut = |participant| {
            MessageBody::DropReport(report(participant, DropReportStage::Inventory, cut, 0))
        };
        let donate = |donor| {
            let announcement = report(donor, DropReportStage::Donor, start, last);
            let backfill = DropBackfill {
                operation: prepare.operation,
                donor,
                range_start: start,
                chunk_index: 0,
                chunk_count: 1,
                start_frame: start,
                frame_count: u16::try_from(told.len()).unwrap(),
                bytes: told.clone(),
            };
            vec![
                MessageBody::DropReport(announcement),
                MessageBody::DropBackfill(backfill),
            ]
        };
        let one = match line.say {
            Say::Donate => return donate(me),
            Say::DonateOf(other) => return donate(other),
            Say::Prepare => MessageBody::DropPrepare(prepare.clone()),
            Say::Has(confirmed, from, through) => has(me, confirmed, from, through),
            Say::HasOf(other, confirmed, from, through) => has(other, confirmed, from, through),
            Say::Cut => names_cut(me),
            Say::CutOf(other) => names_cut(other),
            Say::Vouch => MessageBody::DropReport(DropReport {
                exposed_confirmed: cut,
                ..report(me, DropReportStage::Donor, start, digest(told))
            }),
            Say::Vote => vote(me, DropReportStage::Ready),
            Say::VoteTooEarly => {
                MessageBody::DropReport(report(me, DropReportStage::Ready, HAVE - 1, 0))
            },
            Say::Commit => MessageBody::DropCommit(DropCommit {
                operation: prepare.operation,
                cut,
                cut_digest: last,
            }),
            Say::Committed => vote(me, DropReportStage::Committed),
            Say::CommittedOf(other) => vote(other, DropReportStage::Committed),
            Say::VoteOf(other) => vote(other, DropReportStage::Ready),
            Say::GiveUp(reason) => MessageBody::DropAbort(DropAbort {
                operation: prepare.operation,
                reason,
                terminal_epoch: prepare.operation.terminal_epoch + 1,
                targets: prepare.targets.clone(),
            }),
        };
        vec![one]
    }

    /// With the participants that this one counts.
    fn prepare_for(&self, prepare: &DropPrepare, to: u16) -> DropPrepare {
        let mut prepare = prepare.clone();
        if let Some((_, player)) = self.narrow.filter(|(id, _)| *id == to) {
            prepare.participants.retain(|it| *it != player);
            prepare.operation.participant_set_digest =
                Session::coordinated_drop_participant_digest(&prepare.participants);
        }
        prepare
    }

    fn play(&self) -> Net {
        let mut net = Net::new(self.players, self.liar, &self.held, &self.confirmed);
        net.blocks.clone_from(&self.blocks);
        net.set_latency(self.latency);
        if let Some((id, player)) = self.narrow {
            let crashed = self.dies.is_some_and(|(it, _)| it == player);
            net.does_not_count(id, player, !crashed);
        }
        for (&id, player) in &mut net.games {
            player.begins = self.begins[usize::from(id)];
        }
        if let Some((player, at)) = self.dies {
            if let Some(player) = net.games.get_mut(&player) {
                player.dies = at;
            }
        }
        let survivors = self.players - 1;
        // The request that a session in the place of the liar makes.
        let mut source = Removal::holding(self.players, self.liar.unwrap_or(0), &[0, 1, 2]);
        let prepare = source.sent_all().into_iter().find_map(|(_, body)| {
            let MessageBody::DropPrepare(prepare) = body else {
                return None;
            };
            Some(prepare)
        });
        let mut prepare = prepare.unwrap();
        while net.now < 4500 {
            if let Some((player, at)) = self.late_packets {
                if let Some(player) = net.games.get_mut(&player).filter(|_| net.now == at) {
                    player.hears_crashed(5);
                }
            }
            if let Some(liar) = self.liar {
                for to in (0..survivors).filter(|it| *it != liar) {
                    net.send(liar, to, MessageBody::KeepAlive);
                }
                let now = net.now;
                let said = |it: &&Line| it.from <= now && now < it.until;
                for line in self.lines.iter().filter(said) {
                    for body in self.messages(&self.prepare_for(&prepare, line.to), line) {
                        net.send(liar, line.to, body);
                    }
                }
                if self.again == Some(now) {
                    prepare.operation.sequence += 1;
                    prepare.operation.terminal_epoch += 1;
                    if self.next_generation {
                        prepare.targets[0].generation += 1;
                        prepare.operation.target_set_digest =
                            Session::coordinated_drop_target_digest(&prepare.targets);
                    }
                    for to in (0..survivors).filter(|it| *it != liar) {
                        let prepare = self.prepare_for(&prepare, to);
                        net.send(liar, to, MessageBody::DropPrepare(prepare));
                    }
                }
            }
            net.step();
        }
        net
    }

    /// Plays the match, which must not split. Returns who does not play on.
    fn stopped(&self, text: &str) -> Vec<u16> {
        let net = self.play();
        let histories = net.histories();
        assert!(histories.len() < 2, "{text}: {histories:?}\n{self:#?}");
        // Nobody takes back what it confirmed.
        for (&id, player) in &net.games {
            let confirmed = usize::try_from(self.confirmed[usize::from(id)]).unwrap();
            let kept = player.result.as_ref().is_none_or(|it| it.len() > confirmed);
            assert!(kept, "{text}, {id}: {histories:?}\n{self:#?}");
        }
        net.stopped()
    }
}

/// Who gets the true inputs and who gets false ones, and whether the liar also says that it committed.
fn pairs() -> impl Iterator<Item = (u16, u16, &'static [Say])> {
    let commits: [&[Say]; 2] = [&[], &[Say::Commit]];
    let all = commits.into_iter();
    all.flat_map(|commit| [(1, 2, commit), (2, 1, commit)])
}

/// Two others hold a certificate, but it names only the last input. Both must have the same ones.
#[test]
#[cfg_attr(miri, ignore)]
fn a_certificate_for_other_inputs_does_not_count() {
    use Say::{Commit, Cut, Donate, Prepare, Vote};
    let mut plan = Plan::new(7).told(4, &FALSE).told(5, &FALSE);
    for to in 1..6 {
        plan = plan.tell(to, 0..ALWAYS, &[Prepare, Cut, Donate, Vote, Commit]);
    }
    plan.stopped("seven players");
}

/// The first attempt hands over false inputs. In the second one, the session must not say that they
/// are its own.
#[test]
#[cfg_attr(miri, ignore)]
fn inputs_from_an_earlier_attempt_stay_those_of_another_one() {
    use Say::{Cut, Donate, Has, Prepare, Vote, VoteTooEarly};
    for (right, wrong, commit) in pairs() {
        let mut plan = Plan::new(4).told(wrong, &FALSE);
        plan.again = Some(50);
        plan.late_packets = Some((right, 50));
        for to in [1, 2] {
            plan = plan.tell(to, 0..50, &[Prepare]);
            plan = plan.tell(to, 60..ALWAYS, &[Has(0, 0, 5)]);
        }
        plan = plan.tell(wrong, 50..60, &[Cut, Donate, VoteTooEarly]);
        for (to, from) in [(wrong, 100), (right, 800)] {
            plan = plan.tell(to, from..ALWAYS, &[Cut, Vote]);
            plan = plan.tell(to, from..ALWAYS, commit);
        }
        plan.stopped(&format!("{right} {wrong} {commit:?}"));
    }

    // One of three got the true ones from the player itself. The votes start after all of them.
    let mut plan = Plan::new(5).told(2, &FALSE).told(3, &FALSE);
    plan.again = Some(50);
    plan.late_packets = Some((1, 50));
    for to in 1..4 {
        let from = if to == 2 { 0 } else { 5 };
        plan = plan.tell(to, 0..60, &[Prepare]);
        plan = plan.tell(to, 50..60, &[Cut, VoteTooEarly]);
        plan = plan.tell(to, 60..ALWAYS, &[Has(0, from, 5)]);
        plan = plan.tell(to, 100..ALWAYS, &[Cut, Vote, Say::Commit]);
    }
    for to in 2..4 {
        plan = plan.tell(to, 50..60, &[Donate]);
    }
    plan.stopped("five players");
}

#[test]
#[cfg_attr(miri, ignore)]
fn a_second_attempt_with_true_inputs_stops_nobody() {
    use Say::{Cut, Donate, Has, Prepare, VoteTooEarly};
    for players in [5, 6, 8] {
        let mut plan = Plan::new(players);
        plan.again = Some(50);
        for to in 1..players - 1 {
            plan = plan.tell(to, 0..60, &[Prepare]);
            plan = plan.tell(to, 50..60, &[Cut, Donate, VoteTooEarly]);
            plan = plan.tell(to, 60..ALWAYS, &[Has(0, 5, 5)]);
            plan = plan.tell(to, 100..ALWAYS, &[Cut]);
        }
        let stopped = plan.stopped(&format!("{players} players"));
        assert!(stopped.is_empty(), "{players}: {stopped:?}");
    }
}

/// `Committed` is a vote too, also for one that started the removal later.
#[test]
#[cfg_attr(miri, ignore)]
fn one_that_starts_late_does_not_overlook_who_committed() {
    use Say::{Commit, Committed, CommittedOf, Cut, Donate, Prepare, Vote};
    for (early, late, commit) in pairs() {
        let mut plan = Plan::new(4).told(late, &FALSE);
        plan.begins[usize::from(late)] = 1000;
        plan.begins[usize::from(early)] = 5000;
        plan.blocks = vec![(early, late, 0, 1000), (late, early, 700, 1000)];
        plan = plan
            .tell(early, 0..ALWAYS, &[Prepare, Cut, Donate, Vote, Commit])
            .tell(early, 900..ALWAYS, &[Committed, CommittedOf(late)])
            .tell(late, 1000..ALWAYS, &[Prepare, Cut, Donate, Vote])
            .tell(late, 1000..ALWAYS, commit);
        plan.stopped(&format!("{early} {late} {commit:?}"));
    }
}

/// The liar says in the name of one that is not heard that it has all inputs from the player itself.
/// Then its vote for false ones would look like a lie.
#[test]
#[cfg_attr(miri, ignore)]
fn a_forged_inventory_makes_no_honest_vote_look_like_a_lie() {
    use Say::{Commit, Cut, Donate, Has, HasOf, Prepare, Vote};
    for (right, wrong, commit) in pairs() {
        let mut plan = Plan::new(4).told(wrong, &FALSE);
        plan.held[usize::from(right)] = 5;
        plan.blocks = vec![(wrong, right, 0, 300)];
        plan = plan
            .tell(wrong, 0..ALWAYS, &[Prepare, Cut, Donate, Vote, Commit])
            .tell(right, 0..ALWAYS, &[Prepare, Has(0, 0, 5)])
            .tell(right, 230..ALWAYS, &[HasOf(wrong, 2, 0, 5)])
            .tell(right, 710..ALWAYS, &[Cut, Vote])
            .tell(right, 710..ALWAYS, commit);
        plan.stopped(&format!("{right} {wrong} {commit:?}"));
    }
}

/// One does not count another player, and the rest do. Neither sees the vote of the other. The liar votes
/// for true inputs here and false ones there, so two votes of three must not be enough for either.
#[test]
#[cfg_attr(miri, ignore)]
fn two_votes_of_three_need_players_that_never_left() {
    use Say::{Committed, Cut, Donate, Prepare, Vote, VoteOf};
    // The other one joined again, or it crashed too and the liar votes in its name.
    for (players, plays) in [(4, true), (5, true), (5, false)] {
        let other = players - 2;
        for narrow in 1..other {
            for narrow_is_right in [true, false] {
                let mut plan = Plan::new(players);
                plan.narrow = Some((narrow, other));
                plan.dies = (!plays).then_some((other, 0));
                for to in 1..=other {
                    if (to == narrow) != narrow_is_right {
                        plan = plan.told(to, &FALSE);
                    }
                    plan = plan.tell(to, 0..ALWAYS, &[Prepare, Cut, Donate, Vote, Committed]);
                    if !plays && to != narrow {
                        plan = plan.tell(to, 0..ALWAYS, &[VoteOf(other)]);
                    }
                }
                plan.stopped(&format!("{players}, {plays}, {narrow}, {narrow_is_right}"));
            }
        }
    }
}

/// One stays in the first operation, the other one follows the liar to the second one. Each must know
/// what the other one voted for.
#[test]
#[cfg_attr(miri, ignore)]
fn a_vote_under_another_number_is_not_overlooked() {
    for next_generation in [false, true] {
        for (right, wrong, _) in pairs() {
            vote_under_another_number(right, wrong, next_generation);
        }
    }
}

fn vote_under_another_number(right: u16, wrong: u16, next_generation: bool) {
    use Say::{Commit, Committed, Donate, Vote, VoteTooEarly};
    for again in [100, 290, 400] {
        for false_inputs in [&FALSE[..], &EARLIER] {
            let mut plan = Plan::new(4).told(wrong, false_inputs);
            plan.again = Some(again);
            plan.next_generation = next_generation;
            plan = plan
                .tell(right, 0..ALWAYS, &[Donate, Committed])
                .tell(wrong, 0..ALWAYS, &[Donate])
                .tell(wrong, 1000..ALWAYS, &[Committed]);
            plan.stopped(&format!("{right} {wrong} {again}"));
        }
    }

    // The other one lacks the last input, so it cannot check the vote.
    let mut plan = Plan::new(4).told(wrong, &EARLIER);
    plan.again = Some(20);
    plan.next_generation = next_generation;
    plan = plan
        .tell(right, 0..ALWAYS, &[Donate, Committed])
        .tell(wrong, 0..ALWAYS, &[Donate])
        .tell(wrong, 100..ALWAYS, &[Vote]);
    plan.stopped(&format!("{right} {wrong}, an earlier cut"));

    let mut plan = Plan::new(4).told(wrong, &EARLIER);
    plan.again = Some(270);
    plan.next_generation = next_generation;
    plan.held[usize::from(right)] = 5;
    plan = plan
        .tell(right, 0..ALWAYS, &[Vote, Commit])
        .tell(wrong, 0..ALWAYS, &[Donate, Committed])
        .tell(wrong, 0..280, &[VoteTooEarly]);
    plan.stopped(&format!("{right} {wrong}, an earlier cut later"));
}

/// The same number, but the liar was silent to the second one until the first one had committed.
#[test]
#[cfg_attr(miri, ignore)]
fn a_session_that_committed_shows_the_input_of_its_cut() {
    use Say::{Commit, Committed, Donate, Vote};
    for (right, wrong, _) in pairs() {
        let mut plan = Plan::new(4).told(wrong, &EARLIER);
        plan.blocks = vec![(0, wrong, 0, 1250)];
        plan = plan
            .tell(right, 0..ALWAYS, &[Committed])
            .tell(right, 350..ALWAYS, &[Donate])
            .tell(wrong, 0..ALWAYS, &[Donate, Vote, Commit]);
        plan.stopped(&format!("{right} {wrong}"));
    }
}

/// The leader is honest, and has more than the others. The liar says the same to it, and less to the
/// others. They must still take the inputs of the leader.
#[test]
#[cfg_attr(miri, ignore)]
fn a_two_faced_inventory_stops_nobody() {
    for players in 4..9 {
        let liar = players - 2;
        let mut plan = Plan::new(players);
        plan.liar = Some(liar);
        plan.held[0] = 5;
        plan = plan.tell(0, 0..ALWAYS, &[Say::Has(2, 0, 5)]);
        for to in 1..liar {
            plan = plan.tell(to, 0..ALWAYS, &[Say::Has(2, 0, 2)]);
        }
        let stopped = plan.stopped(&format!("{players} players"));
        assert!(stopped.is_empty(), "{players}: {stopped:?}");
    }
}

/// One confirmed the last frame, but its report is late. The liar says that it has less.
#[test]
#[cfg_attr(miri, ignore)]
fn a_low_inventory_does_not_cut_what_a_late_player_confirmed() {
    for players in [5, 6] {
        let (liar, late) = (players - 2, players - 3);
        let mut plan = Plan::new(players);
        plan.liar = Some(liar);
        plan.held.fill(5);
        plan.confirmed[usize::from(late)] = 5;
        plan.begins[usize::from(late)] = 800;
        for to in 0..late {
            plan.blocks.push((to, late, 0, 800));
            plan = plan.tell(to, 0..ALWAYS, &[Say::Has(2, 0, 2)]);
        }
        let stopped = plan.stopped(&format!("{players} players"));
        assert!(stopped.is_empty(), "{players}: {stopped:?}");
    }
}

/// All are honest. The first leader lacks the report of the last one, and the second one does not hear
/// the first one.
#[test]
#[cfg_attr(miri, ignore)]
fn a_second_honest_leader_stops_nobody() {
    for players in [4, 5, 6] {
        for reports in [0, 550, 700, 900] {
            for hears_leader in [0, 900, 1300, 1700] {
                let last = players - 2;
                let mut plan = Plan::new(players);
                plan.liar = None;
                plan.held.fill(5);
                plan.held[usize::from(last)] = 2;
                for other in 0..last {
                    plan.blocks.push((last, other, 0, reports));
                    plan.blocks.push((other, last, 0, reports));
                    plan.blocks.push((0, other, 100, hears_leader));
                }
                plan.blocks.push((0, last, 0, hears_leader));
                let text = format!("{players} players, {reports}, {hears_leader}");
                let stopped = plan.stopped(&text);
                assert!(stopped.is_empty(), "{text}: {stopped:?}");
            }
        }
    }
}

/// If all reports are here, the removal ends with the last frame that two have. If one is late, the
/// leader does not know who has it, and takes the last frame of all.
#[test]
#[cfg_attr(miri, ignore)]
fn honest_players_leave_out_the_inputs_that_only_one_has() {
    for players in [4, 5, 6, 8] {
        for alone in 0..players - 2 {
            for (late, last) in [(0, 3), (900, 5)] {
                let slow = players - 2;
                let mut plan = Plan::new(players);
                plan.liar = None;
                plan.held.fill(3);
                plan.held[usize::from(alone)] = 5;
                plan.begins[usize::from(slow)] = late;
                for other in 0..slow {
                    plan.blocks.push((other, slow, 0, late));
                }
                let text = format!("{players} players, {alone} has more, {late}");
                assert_eq!(plan.stopped(&text), [0; 0], "{text}");
                let net = plan.play();
                let inputs: Vec<u8> = (0..=last).collect();
                assert_eq!(net.histories(), [&inputs].into(), "{text}");
            }
        }
    }
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (mixed ^ (mixed >> 31)) % limit
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn one<V: Copy>(&mut self, of: &[V]) -> V {
        of[usize::try_from(self.below(of.len() as u64)).unwrap()]
    }

    fn player(&mut self, below: u16) -> u16 {
        u16::try_from(self.below(below.into())).unwrap()
    }

    /// A moment at which something may change, in whole steps.
    fn moment(&mut self) -> u64 {
        let moment = self.one(&[0, 0, 0, 50, 100, 250, 550, 700, 1000, 1100]);
        let more = if self.chance(30) { self.below(20) } else { 0 };
        moment + more * STEP
    }

    /// The liar says each thing with some probability, for some time.
    fn plan(&mut self, players: u16) -> Plan {
        let survivors = players - 1;
        let mut plan = Plan::new(players);
        let liar = if self.chance(60) {
            0
        } else {
            self.player(survivors)
        };
        plan.liar = Some(liar);
        plan.latency = self.one(&[1, 2, 3]) * STEP;
        let one_cut = self.chance(80);
        for player in 0..usize::from(survivors) {
            if self.chance(20) {
                plan.held[player] = self.one(&[3, 4, 5]);
            }
            if self.chance(30) {
                plan.begins[player] = self.moment();
            }
            let told = if self.chance(50) { TRUE } else { FALSE };
            let frames = if one_cut || self.chance(50) { 3 } else { 2 };
            plan.told[player] = told[..frames].to_vec();
        }
        if self.chance(40) {
            for _ in 0..=self.below(2) {
                let (from, to) = (self.player(survivors), self.player(survivors));
                let since = self.moment();
                let until = since + 50 + self.below(1200);
                plan.blocks.push((from, to, since, until));
            }
        }
        let together = self.chance(50);
        for to in (0..survivors).filter(|it| *it != liar) {
            let delay = if self.chance(50) { 0 } else { self.moment() };
            let (from, through) = (self.one(&[0, 2, 5]), self.one(&[2, 5, 5, 8]));
            let confirmed = if self.chance(80) { 0 } else { through.min(2) };
            let (other, leader) = (self.player(survivors), self.player(2));
            for (percent, say) in [
                (80, Say::Prepare),
                (70, Say::Has(confirmed, from.min(through), through)),
                (90, Say::Cut),
                (90, Say::Donate),
                (30, Say::Vouch),
                (90, Say::Vote),
                (70, Say::Commit),
                (40, Say::Committed),
                (25, Say::HasOf(other, 2, from.min(through), through)),
                (10, Say::CutOf(leader)),
                (10, Say::DonateOf(other)),
                (25, Say::CommittedOf(other)),
            ] {
                let since = delay + if together { 0 } else { self.moment() };
                let ends = self.chance(30).then(|| since + 10 + self.below(800));
                if self.chance(percent) {
                    plan = plan.tell(to, since..ends.unwrap_or(ALWAYS), &[say]);
                }
            }
        }
        if liar == 0 && self.chance(35) {
            let at = 20 + self.moment();
            plan.again = Some(at);
            plan.next_generation = self.chance(40);
            for to in 1..survivors {
                if self.chance(80) {
                    plan = plan.tell(to, at..at + STEP, &[Say::VoteTooEarly]);
                }
                if self.chance(20) {
                    let reasons = [DropAbortReason::Superseded, DropAbortReason::Timeout];
                    plan = plan.tell(to, at..at + STEP, &[Say::GiveUp(self.one(&reasons))]);
                }
            }
        }
        plan.late_packets = self
            .chance(30)
            .then(|| (self.player(survivors), self.moment()));
        plan.dies = self
            .chance(8)
            .then(|| (self.player(survivors), self.moment()));
        if self.chance(20) {
            let (one, other) = (self.player(survivors), self.player(survivors));
            if one != other && one != liar && other != liar {
                plan.narrow = Some((one, other));
            }
        }
        plan
    }
}

/// `LIAR_SEEDS=0..5000` plays more of them. Each of the `parts` tests plays every `parts`th match, because
/// all of them together take minutes on an emulated CPU.
fn random_liars_split_nobody(players: u16, part: u64, parts: u64) {
    let seeds = std::env::var("LIAR_SEEDS").unwrap_or_else(|_| "0..100".to_owned());
    let (first, end) = seeds.split_once("..").unwrap();
    for seed in first.parse::<u64>().unwrap()..end.parse().unwrap() {
        if seed % parts != part {
            continue;
        }
        let plan = Random(seed.wrapping_mul(104_729)).plan(players);
        plan.stopped(&format!("{players} players, seed {seed}"));
    }
}

#[test]
#[cfg_attr(miri, ignore)]
fn random_liars_split_no_match_of_four_part_1() {
    random_liars_split_nobody(4, 0, 2);
}

#[test]
#[cfg_attr(miri, ignore)]
fn random_liars_split_no_match_of_four_part_2() {
    random_liars_split_nobody(4, 1, 2);
}

#[test]
#[cfg_attr(miri, ignore)]
fn random_liars_split_no_match_of_five_part_1() {
    random_liars_split_nobody(5, 0, 3);
}

#[test]
#[cfg_attr(miri, ignore)]
fn random_liars_split_no_match_of_five_part_2() {
    random_liars_split_nobody(5, 1, 3);
}

#[test]
#[cfg_attr(miri, ignore)]
fn random_liars_split_no_match_of_five_part_3() {
    random_liars_split_nobody(5, 2, 3);
}

#[test]
#[cfg_attr(miri, ignore)]
fn random_liars_split_no_match_of_seven_part_1() {
    random_liars_split_nobody(7, 0, 6);
}

#[test]
#[cfg_attr(miri, ignore)]
fn random_liars_split_no_match_of_seven_part_2() {
    random_liars_split_nobody(7, 1, 6);
}

#[test]
#[cfg_attr(miri, ignore)]
fn random_liars_split_no_match_of_seven_part_3() {
    random_liars_split_nobody(7, 2, 6);
}

#[test]
#[cfg_attr(miri, ignore)]
fn random_liars_split_no_match_of_seven_part_4() {
    random_liars_split_nobody(7, 3, 6);
}

#[test]
#[cfg_attr(miri, ignore)]
fn random_liars_split_no_match_of_seven_part_5() {
    random_liars_split_nobody(7, 4, 6);
}

#[test]
#[cfg_attr(miri, ignore)]
fn random_liars_split_no_match_of_seven_part_6() {
    random_liars_split_nobody(7, 5, 6);
}
