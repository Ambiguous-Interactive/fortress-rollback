//! What one dishonest player can say during a removal, for tests (#1305, #1307).
//!
//! Every struct is taken apart without `..`, and every message kind has an arm, so a new field or
//! kind does not compile until somebody says how to lie about it.

use super::messages::{
    DropAbort, DropAbortReason, DropBackfill, DropCommit, DropHistory, DropOperationId,
    DropPrepare, DropReceipt, DropReport, DropReportStage, DropTarget, Message, MessageBody,
};
use crate::Frame;
use std::hash::Hasher;

/// A false version of one value, with its name.
type Lies<T> = Vec<(String, T)>;

fn named<T: PartialEq>(field: &str, truth: &T, lies: Vec<(&str, T)>) -> Lies<T> {
    lies.into_iter()
        .filter(|(_, lie)| lie != truth)
        .map(|(name, lie)| (format!("{field}={name}"), lie))
        .collect()
}

fn frame(field: &str, truth: Frame) -> Lies<Frame> {
    named(
        field,
        &truth,
        vec![
            ("null", Frame::NULL),
            ("0", Frame::new(0)),
            ("less", Frame::new(truth.as_i32().saturating_sub(3).max(0))),
            ("more", Frame::new(truth.as_i32().saturating_add(3))),
            ("huge", Frame::new(i32::MAX - 1)),
        ],
    )
}

fn player(field: &str, truth: u16) -> Lies<u16> {
    let players = ["0", "1", "2", "3", "4"];
    named(
        field,
        &truth,
        (0..).zip(players).map(|(it, name)| (name, it)).collect(),
    )
}

fn number<T: PartialEq + Copy>(field: &str, truth: T, other: T, last: T) -> Lies<T> {
    named(field, &truth, vec![("other", other), ("last", last)])
}

fn within<T: Clone, U>(truth: &T, lies: Lies<U>, set: impl Fn(&mut T, U)) -> Lies<T> {
    lies.into_iter()
        .map(|(name, lie)| {
            let mut whole = truth.clone();
            set(&mut whole, lie);
            (name, whole)
        })
        .collect()
}

fn operation(truth: DropOperationId) -> Lies<DropOperationId> {
    let DropOperationId {
        coordinator,
        coordinator_generation,
        sequence,
        target_set_digest,
        participant_set_digest,
        terminal_epoch,
    } = truth;
    let next = coordinator_generation.wrapping_add(1);
    let mut lies = within(&truth, player("coordinator", coordinator), |it, lie| {
        it.coordinator = lie;
    });
    lies.extend(within(
        &truth,
        number(
            "coordinator_generation",
            coordinator_generation,
            next,
            u16::MAX,
        ),
        |it, lie| it.coordinator_generation = lie,
    ));
    lies.extend(within(
        &truth,
        number("sequence", sequence, sequence.wrapping_add(1), u32::MAX),
        |it, lie| it.sequence = lie,
    ));
    lies.extend(within(
        &truth,
        number(
            "target_set_digest",
            target_set_digest,
            !target_set_digest,
            0,
        ),
        |it, lie| it.target_set_digest = lie,
    ));
    let digest = participant_set_digest;
    lies.extend(within(
        &truth,
        number("participant_set_digest", digest, !digest, 0),
        |it, lie| it.participant_set_digest = lie,
    ));
    let next = terminal_epoch.wrapping_add(1);
    lies.extend(within(
        &truth,
        number("terminal_epoch", terminal_epoch, next, u32::MAX),
        |it, lie| it.terminal_epoch = lie,
    ));
    lies
}

fn targets(truth: &[DropTarget]) -> Lies<Vec<DropTarget>> {
    let mut lies = vec![("targets=none".to_owned(), Vec::new())];
    let Some(&first) = truth.first() else {
        return lies;
    };
    let DropTarget { handle, generation } = first;
    let next = generation.wrapping_add(1);
    let mut changed = within(&first, player("target", handle), |it, lie| it.handle = lie);
    changed.extend(within(
        &first,
        number("target_generation", generation, next, u16::MAX),
        |it, lie| it.generation = lie,
    ));
    lies.extend(changed.into_iter().map(|(name, lie)| (name, vec![lie])));
    lies.push(("targets=twice".to_owned(), vec![first, first]));
    lies
}

fn prepare(truth: &DropPrepare) -> Lies<DropPrepare> {
    let DropPrepare {
        operation: id,
        targets: dropped,
        participants,
    } = truth;
    let mut lies = within(truth, operation(*id), |it, lie| it.operation = lie);
    lies.extend(within(truth, targets(dropped), |it, lie| it.targets = lie));
    let fewer = participants.iter().copied().skip(1).collect();
    lies.extend(within(
        truth,
        named(
            "participants",
            participants,
            vec![("none", Vec::new()), ("fewer", fewer)],
        ),
        |it, lie| it.participants = lie,
    ));
    lies
}

fn stage(truth: DropReportStage) -> Lies<DropReportStage> {
    // The arms only prove that the list below is complete.
    match truth {
        DropReportStage::Inventory
        | DropReportStage::Ready
        | DropReportStage::Committed
        | DropReportStage::Donor
        | DropReportStage::TargetAck => {},
    }
    let all = vec![
        ("inventory", DropReportStage::Inventory),
        ("ready", DropReportStage::Ready),
        ("committed", DropReportStage::Committed),
        ("donor", DropReportStage::Donor),
        ("target_ack", DropReportStage::TargetAck),
    ];
    named("stage", &truth, all)
}

fn receipts(truth: &[DropReceipt]) -> Lies<Vec<DropReceipt>> {
    let mut lies = vec![("receipts=none".to_owned(), Vec::new())];
    let Some(&first) = truth.first() else {
        lies.push(("receipts=some".to_owned(), vec![DropReceipt::default()]));
        return lies;
    };
    let DropReceipt {
        target,
        available_from,
        contiguous_through,
    } = first;
    let mut changed = within(&first, player("receipt_target", target), |it, lie| {
        it.target = lie;
    });
    changed.extend(within(
        &first,
        frame("available_from", available_from),
        |it, lie| it.available_from = lie,
    ));
    changed.extend(within(
        &first,
        frame("contiguous_through", contiguous_through),
        |it, lie| it.contiguous_through = lie,
    ));
    lies.extend(changed.into_iter().map(|(name, lie)| (name, vec![lie])));
    lies
}

fn report(truth: &DropReport) -> Lies<DropReport> {
    let DropReport {
        operation: id,
        participant,
        stage: at,
        exposed_confirmed,
        cut,
        cut_digest,
        history,
        receipts: held,
    } = truth;
    let mut lies = within(truth, operation(*id), |it, lie| it.operation = lie);
    lies.extend(within(
        truth,
        player("participant", *participant),
        |it, lie| {
            it.participant = lie;
        },
    ));
    lies.extend(within(truth, stage(*at), |it, lie| it.stage = lie));
    lies.extend(within(
        truth,
        frame("exposed_confirmed", *exposed_confirmed),
        |it, lie| it.exposed_confirmed = lie,
    ));
    lies.extend(within(truth, frame("cut", *cut), |it, lie| it.cut = lie));
    lies.extend(within(
        truth,
        number("cut_digest", *cut_digest, !*cut_digest, 0),
        |it, lie| it.cut_digest = lie,
    ));
    let DropHistory { start, digest } = *history;
    lies.extend(within(truth, frame("history_start", start), |it, lie| {
        it.history.start = lie;
    }));
    lies.extend(within(
        truth,
        number("history_digest", digest, !digest, 0),
        |it, lie| it.history.digest = lie,
    ));
    lies.extend(within(truth, receipts(held), |it, lie| it.receipts = lie));
    lies
}

fn backfill(truth: &DropBackfill) -> Lies<DropBackfill> {
    let DropBackfill {
        operation: id,
        donor,
        range_start,
        chunk_index,
        chunk_count,
        start_frame,
        frame_count,
        bytes,
    } = truth;
    let mut lies = within(truth, operation(*id), |it, lie| it.operation = lie);
    lies.extend(within(truth, player("donor", *donor), |it, lie| {
        it.donor = lie
    }));
    lies.extend(within(
        truth,
        frame("range_start", *range_start),
        |it, lie| {
            it.range_start = lie;
        },
    ));
    let next = chunk_index.wrapping_add(1);
    lies.extend(within(
        truth,
        number("chunk_index", *chunk_index, next, u16::MAX),
        |it, lie| it.chunk_index = lie,
    ));
    let next = chunk_count.wrapping_add(1);
    lies.extend(within(
        truth,
        number("chunk_count", *chunk_count, next, u16::MAX),
        |it, lie| it.chunk_count = lie,
    ));
    lies.extend(within(
        truth,
        frame("start_frame", *start_frame),
        |it, lie| {
            it.start_frame = lie;
        },
    ));
    let next = frame_count.wrapping_add(1);
    lies.extend(within(
        truth,
        number("frame_count", *frame_count, next, u16::MAX),
        |it, lie| it.frame_count = lie,
    ));
    let flipped = bytes.iter().map(|byte| byte ^ 1).collect();
    // The digest of a vote covers only the last input.
    let mut first = bytes.clone();
    if let (Some(byte), true) = (first.first_mut(), *frame_count != 1) {
        *byte ^= 1;
    }
    lies.extend(within(
        truth,
        named(
            "bytes",
            bytes,
            vec![("none", Vec::new()), ("flipped", flipped), ("first", first)],
        ),
        |it, lie| it.bytes = lie,
    ));
    lies
}

fn commit(truth: DropCommit) -> Lies<DropCommit> {
    let DropCommit {
        operation: id,
        cut,
        cut_digest,
    } = truth;
    let mut lies = within(&truth, operation(id), |it, lie| it.operation = lie);
    lies.extend(within(&truth, frame("cut", cut), |it, lie| it.cut = lie));
    lies.extend(within(
        &truth,
        number("cut_digest", cut_digest, !cut_digest, 0),
        |it, lie| it.cut_digest = lie,
    ));
    lies
}

fn reason(truth: DropAbortReason) -> Lies<DropAbortReason> {
    // The arms only prove that the list below is complete.
    match truth {
        DropAbortReason::Superseded
        | DropAbortReason::MissingHistory
        | DropAbortReason::ConflictingHistory
        | DropAbortReason::ParticipantLost
        | DropAbortReason::Timeout
        | DropAbortReason::GenerationChanged
        | DropAbortReason::ResourceLimit => {},
    }
    let all = vec![
        ("superseded", DropAbortReason::Superseded),
        ("missing_history", DropAbortReason::MissingHistory),
        ("conflicting_history", DropAbortReason::ConflictingHistory),
        ("participant_lost", DropAbortReason::ParticipantLost),
        ("timeout", DropAbortReason::Timeout),
        ("generation_changed", DropAbortReason::GenerationChanged),
        ("resource_limit", DropAbortReason::ResourceLimit),
    ];
    named("reason", &truth, all)
}

fn abort(truth: &DropAbort) -> Lies<DropAbort> {
    let DropAbort {
        operation: id,
        reason: why,
        terminal_epoch,
        targets: dropped,
    } = truth;
    let mut lies = within(truth, operation(*id), |it, lie| it.operation = lie);
    lies.extend(within(truth, reason(*why), |it, lie| it.reason = lie));
    let next = terminal_epoch.wrapping_add(1);
    lies.extend(within(
        truth,
        number("abort_epoch", *terminal_epoch, next, u32::MAX),
        |it, lie| it.terminal_epoch = lie,
    ));
    lies.extend(within(truth, targets(dropped), |it, lie| it.targets = lie));
    lies
}

/// Messages that nobody honest would send now, made from an honest prepare: decisions that nobody
/// took, and reports in the name of every player.
fn invented(truth: &DropPrepare) -> Lies<MessageBody> {
    let id = truth.operation;
    let mut lies: Lies<MessageBody> = Vec::new();
    for (name, cut) in [("0", 0), ("40", 40), ("1000000", 1_000_000)] {
        let cut = Frame::new(cut);
        let decision = DropCommit {
            operation: id,
            cut,
            cut_digest: 42,
        };
        lies.push((format!("commit@{name}"), MessageBody::DropCommit(decision)));
        for participant in 0..5 {
            for (stage_name, stage) in [
                ("announced", DropReportStage::Inventory),
                ("ready", DropReportStage::Ready),
                ("committed", DropReportStage::Committed),
                ("donor", DropReportStage::Donor),
            ] {
                let announces = stage == DropReportStage::Inventory;
                let claim = DropReport {
                    operation: id,
                    participant,
                    stage,
                    exposed_confirmed: Frame::NULL,
                    cut,
                    cut_digest: if announces { 0 } else { 42 },
                    receipts: Vec::new(),
                    history: DropHistory::NONE,
                };
                // The same name for several messages: they are sent together.
                let everybody = format!("{stage_name}@{name} by everybody");
                lies.push((everybody, MessageBody::DropReport(claim.clone())));
                let name = format!("{stage_name}@{name} by {participant}");
                lies.push((name, MessageBody::DropReport(claim)));
            }
            let claim = DropReport {
                operation: id,
                participant,
                stage: DropReportStage::Inventory,
                exposed_confirmed: cut,
                cut: Frame::NULL,
                cut_digest: 0,
                receipts: truth
                    .targets
                    .iter()
                    .map(|target| DropReceipt {
                        target: target.handle,
                        available_from: Frame::new(0),
                        contiguous_through: cut,
                    })
                    .collect(),
                history: DropHistory::NONE,
            };
            let name = format!("holds@{name} by {participant}");
            lies.push((name, MessageBody::DropReport(claim)));
        }
    }
    for (name, reason) in reason(DropAbortReason::Superseded) {
        let decision = DropAbort {
            operation: id,
            reason,
            terminal_epoch: id.terminal_epoch.wrapping_add(1),
            targets: truth.targets.clone(),
        };
        lies.push((format!("abort {name}"), MessageBody::DropAbort(decision)));
    }
    lies
}

fn labelled<T>(kind: &str, lies: Lies<T>, body: impl Fn(T) -> MessageBody) -> Lies<MessageBody> {
    lies.into_iter()
        .map(|(name, lie)| (format!("{kind}.{name}"), body(lie)))
        .collect()
}

/// Every lie about one message of a removal, each with a name that is the same for every message of
/// that kind. Empty for the other messages.
#[must_use]
pub fn removal_lies(message: &Message) -> Vec<(String, Message)> {
    let bodies = match &message.body {
        MessageBody::DropPrepare(truth) => {
            let mut lies = labelled("DropPrepare", prepare(truth), MessageBody::DropPrepare);
            lies.extend(labelled("invented", invented(truth), |body| body));
            lies
        },
        MessageBody::DropReport(truth) => {
            let kind = format!("DropReport({:?})", truth.stage);
            labelled(&kind, report(truth), MessageBody::DropReport)
        },
        MessageBody::DropBackfill(truth) => {
            labelled("DropBackfill", backfill(truth), MessageBody::DropBackfill)
        },
        MessageBody::DropCommit(truth) => {
            labelled("DropCommit", commit(*truth), MessageBody::DropCommit)
        },
        MessageBody::DropAbort(truth) => {
            labelled("DropAbort", abort(truth), MessageBody::DropAbort)
        },
        // Not part of a removal. #1307 asks for these too.
        MessageBody::SyncRequest(_)
        | MessageBody::SyncReply(_)
        | MessageBody::Input(_)
        | MessageBody::InputAck(_)
        | MessageBody::QualityReport(_)
        | MessageBody::QualityReply(_)
        | MessageBody::ChecksumReport(_)
        | MessageBody::KeepAlive
        | MessageBody::FloorRequest(_)
        | MessageBody::FloorReply(_)
        | MessageBody::JoinRequest(_)
        | MessageBody::StateSnapshot(_)
        | MessageBody::StateSnapshotAck(_)
        | MessageBody::ReactivateSlot(_)
        | MessageBody::ReactivateSlotAck(_)
        | MessageBody::JoinCommitted(_)
        | MessageBody::JoinAborted(_)
        | MessageBody::Goodbye(_)
        | MessageBody::InputRequest(_)
        | MessageBody::RelayedInput(_)
        | MessageBody::Ready(_) => Vec::new(),
    };
    bodies
        .into_iter()
        .map(|(name, body)| {
            let header = message.header;
            (name, Message { header, body })
        })
        .collect()
}

/// Tells one player about an earlier cut than the others, and votes for both. Only the liar has the
/// inputs between the two.
#[derive(Debug, Default)]
pub struct TwoCuts {
    low: Option<Frame>,
    misled_vote: Option<DropReport>,
}

/// The vote in `message`, if `from` cast it, as if `other` had.
#[must_use]
pub fn forge_vote(message: &Message, from: u16, other: u16) -> Option<Message> {
    let mut forged = message.clone();
    match &mut forged.body {
        MessageBody::DropReport(it)
            if it.stage == DropReportStage::Ready && it.participant == from =>
        {
            it.participant = other;
            Some(forged)
        },
        _ => None,
    }
}

impl TwoCuts {
    /// Learns from what the liar receives.
    pub fn hear(&mut self, message: &Message, misled: u16) {
        let MessageBody::DropReport(report) = &message.body else {
            return;
        };
        if report.stage == DropReportStage::Inventory && report.cut.is_null() {
            let held = report.receipts.iter().map(|it| it.contiguous_through);
            self.low = self.low.max(held.max());
        }
        if report.stage == DropReportStage::Ready && report.participant == misled {
            self.misled_vote = Some(report.clone());
        }
    }

    /// What the misled player gets instead of `message`.
    #[must_use]
    pub fn say(&self, message: &Message, liar: u16) -> Vec<Message> {
        let Some(low) = self.low else {
            return vec![message.clone()];
        };
        let mut told = message.clone();
        let hidden = match &mut told.body {
            MessageBody::DropCommit(_) | MessageBody::DropBackfill(_) => true,
            MessageBody::DropReport(report) => {
                for receipt in &mut report.receipts {
                    receipt.contiguous_through = receipt.contiguous_through.min(low);
                }
                let voucher = report.stage == DropReportStage::Donor;
                let late = report.cut > low || report.stage == DropReportStage::Committed;
                report.exposed_confirmed = report.exposed_confirmed.min(low);
                voucher || late
            },
            _ => false,
        };
        let vote = self.misled_vote.clone().filter(|it| it.cut <= low);
        let vote = vote.map(|mut it| {
            it.participant = liar;
            Message {
                header: message.header,
                body: MessageBody::DropReport(it),
            }
        });
        let truth = (!hidden).then_some(told);
        truth.into_iter().chain(vote).collect()
    }
}

/// Hands over a false input to one player, and the true ones to the others.
///
/// The false one is the first of several, so the last input is the same for all. Whatever the liar
/// says to that player about its inputs fits the false ones.
#[derive(Debug, Default)]
pub struct TwoHistories {
    /// The first frame that was handed over, and all inputs from there on.
    told: Option<(Frame, usize, Vec<u8>)>,
    targets: Vec<DropTarget>,
}

impl TwoHistories {
    /// What the misled player gets instead of `message`.
    #[must_use]
    pub fn say(&mut self, message: &Message, liar: u16) -> Message {
        let mut told = message.clone();
        match &mut told.body {
            MessageBody::DropPrepare(it) => self.targets.clone_from(&it.targets),
            MessageBody::DropBackfill(it) if it.donor == liar && it.frame_count > 1 => {
                if let Some(first) = it.bytes.first_mut() {
                    *first ^= 1;
                }
                let frames = usize::from(it.frame_count);
                self.told = Some((it.start_frame, frames, it.bytes.clone()));
            },
            MessageBody::DropReport(it) if it.participant == liar => match it.stage {
                DropReportStage::Donor if it.exposed_confirmed.is_valid() => {
                    if let Some(digest) = self.digest_from(it.cut) {
                        it.cut_digest = digest;
                    }
                },
                DropReportStage::Ready | DropReportStage::Committed => {
                    let start = self.told.as_ref().map(|(start, ..)| *start);
                    let digest = start.and_then(|start| self.digest_from(start));
                    if let (Some(start), Some(digest)) = (start, digest) {
                        it.history = DropHistory { start, digest };
                    }
                },
                _ => {},
            },
            _ => {},
        }
        told
    }

    /// Whether it handed over false inputs.
    #[must_use]
    pub fn told(&self) -> bool {
        self.told.is_some()
    }

    /// The digest of the false inputs from `start` on.
    fn digest_from(&self, start: Frame) -> Option<u64> {
        let (first, frames, bytes) = self.told.as_ref()?;
        let skipped = usize::try_from(first.distance_to(start)?).ok()?;
        let width = bytes
            .len()
            .checked_div(frames * self.targets.len().max(1))?;
        let bytes = bytes.get(skipped * width * self.targets.len()..)?;
        let mut hasher = crate::hash::DeterministicHasher::new();
        for (target, input) in self.targets.iter().cycle().zip(bytes.chunks(width.max(1))) {
            hasher.write(&target.handle.to_le_bytes());
            hasher.write(input);
        }
        Some(hasher.finish())
    }
}

/// Whether `message` is about a removal.
#[must_use]
pub fn is_about_a_removal(message: &Message) -> bool {
    matches!(
        message.body,
        MessageBody::DropPrepare(_)
            | MessageBody::DropReport(_)
            | MessageBody::DropBackfill(_)
            | MessageBody::DropCommit(_)
            | MessageBody::DropAbort(_)
    )
}

/// The same message, but if `player` tells which inputs it has, it has `more`, and confirmed them.
#[must_use]
pub fn with_more_inputs(message: &Message, player: u16, more: i32) -> Message {
    let mut changed = message.clone();
    if let MessageBody::DropReport(it) = &mut changed.body {
        if it.stage == DropReportStage::Inventory && it.participant == player {
            it.exposed_confirmed = it.exposed_confirmed.saturating_add(more);
            for receipt in &mut it.receipts {
                let through = &mut receipt.contiguous_through;
                *through = through.saturating_add(more);
            }
        }
    }
    changed
}

/// The name of every lie. A lie that is the truth at some moment is not told at that moment.
#[must_use]
pub fn removal_lie_names() -> std::collections::BTreeSet<String> {
    // No such player or frame, so none of the lies is the truth.
    let handle = u16::MAX;
    let odd = Frame::new(50);
    let id = DropOperationId {
        coordinator: handle,
        sequence: 1,
        target_set_digest: 1,
        participant_set_digest: 1,
        ..DropOperationId::default()
    };
    let targets = vec![DropTarget {
        handle,
        generation: 0,
    }];
    let report = |stage, receipts| DropReport {
        operation: id,
        participant: handle,
        stage,
        exposed_confirmed: odd,
        cut: odd,
        cut_digest: 1,
        receipts,
        history: DropHistory::NONE,
    };
    let held = DropReceipt {
        target: handle,
        available_from: odd,
        contiguous_through: odd,
    };
    let mut bodies = vec![
        MessageBody::DropPrepare(DropPrepare {
            operation: id,
            targets: targets.clone(),
            participants: vec![0, 1],
        }),
        MessageBody::DropBackfill(DropBackfill {
            operation: id,
            donor: handle,
            range_start: odd,
            chunk_index: 0,
            chunk_count: 1,
            start_frame: odd,
            frame_count: 2,
            bytes: vec![1, 1],
        }),
        MessageBody::DropCommit(DropCommit {
            operation: id,
            cut: odd,
            cut_digest: 1,
        }),
        MessageBody::DropAbort(DropAbort {
            operation: id,
            reason: DropAbortReason::Superseded,
            terminal_epoch: 0,
            targets,
        }),
        MessageBody::DropReport(report(DropReportStage::Inventory, vec![held])),
    ];
    for (_, stage) in stage(DropReportStage::Inventory) {
        bodies.push(MessageBody::DropReport(report(stage, Vec::new())));
    }
    let header = super::messages::MessageHeader::default();
    let messages = bodies.into_iter().map(|body| Message { header, body });
    messages
        .flat_map(|message| removal_lies(&message))
        .map(|(name, _)| name)
        .collect()
}
