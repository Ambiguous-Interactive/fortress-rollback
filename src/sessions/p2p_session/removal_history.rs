//! Which inputs a vote about a removal stands for, and which cut a leader may choose (#1317).
//!
//! Some survivors lack the last inputs of the removed player, and others hand them over. One that
//! lies can hand each of them something else. "A dishonest survivor" in
//! `docs/specs/coordinated-removal.md` has the rules, and `RemovalHistoryAgreement.tla` checks them.

use super::removal_trust::PATIENCE;
use super::{CoordinatedDropAttempt, DropControlMessage, P2PSession, PlayerHandle};
use crate::network::messages::{
    DropBackfill, DropHistory, DropOperationId, DropReport, DropReportStage, DropTarget,
};
use crate::sessions::coordinated_drop::Shown;
use crate::{Config, Frame};
use std::hash::Hasher;

impl<T: Config> P2PSession<T> {
    /// The input of `target` at `frame`. The queue holds it for longer than the session needs it: it
    /// has twice as many places as the configured length.
    fn removal_input_at(&self, target: &DropTarget, frame: Frame) -> Option<T::Input> {
        let handle = PlayerHandle::new(usize::from(target.handle));
        let input = self.sync_layer.confirmed_input(handle, frame);
        #[cfg(feature = "hot-join")]
        if input.is_err() {
            return self.sync_layer.reactivation_floor_input(handle, frame);
        }
        input.ok().map(|it| it.input)
    }

    /// The digest of all inputs from `start` to `cut`, or `None` if this session lacks one of them.
    ///
    /// `start` may come from a liar. A slot that somebody joined again has an input for every frame
    /// before that, so the length of the queue limits the range.
    pub(super) fn removal_history_digest(
        &self,
        targets: &[DropTarget],
        start: Frame,
        cut: Frame,
    ) -> Option<u64> {
        let frames = usize::try_from(cut.as_i32().checked_sub(start.as_i32())?).ok()?;
        if !start.is_valid() || frames >= self.sync_layer.input_ring_slots() {
            return None;
        }
        let mut hasher = crate::hash::DeterministicHasher::new();
        for frame in start.as_i32()..=cut.as_i32() {
            for target in targets {
                let input = self.removal_input_at(target, Frame::new(frame))?;
                let bytes = crate::network::codec::encode(&input).ok()?;
                hasher.write(&target.handle.to_le_bytes());
                hasher.write(&bytes);
            }
        }
        Some(hasher.finish())
    }

    /// What the vote of this session for `cut` shows.
    ///
    /// Nobody can lack a frame up to `held_at`: this session confirmed it, so all others had reported
    /// it as received. If all reports are here, the vote may start later, so that one that joined a
    /// moment ago can compare it, but never after the first frame that somebody lacks. A liar can
    /// report any frames, so a missing report could hide who lacks more.
    pub(super) fn removal_own_history(
        &self,
        active: &CoordinatedDropAttempt<T::Address>,
        cut: Frame,
    ) -> DropHistory {
        let mut earliest = active.held_at.max(Frame::new(0));
        if active.reports.len() == active.participants.len() {
            let receipts = || active.reports.values().flat_map(|it| &it.receipts);
            let readable = receipts().map(|it| it.available_from).max();
            let lacked = receipts().map(|it| it.contiguous_through).min();
            if let (Some(readable), Some(last)) = (readable, lacked) {
                earliest = earliest.max(readable.min(last.saturating_add(1)));
            }
        }
        let held = |frame: Frame| {
            let mut targets = active.targets.iter();
            targets.all(|it| self.removal_input_at(it, frame).is_some())
        };
        let mut start = cut;
        while start > earliest && held(start.saturating_sub(1)) {
            start = start.saturating_sub(1);
        }
        self.removal_history_digest(&active.targets, start, cut)
            .map_or(DropHistory::NONE, |digest| DropHistory { start, digest })
    }

    /// Notes what the vote or the certificate of `report.participant` shows.
    pub(super) fn removal_note_history(&mut self, report: &DropReport, source: Option<u16>) {
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return;
        };
        let direct = source.is_none_or(|it| it == report.participant);
        let earlier = active.trust.shown.get(&report.participant);
        if report.participant == active.local_participant
            || earlier.is_some_and(|it| it.direct && !direct)
        {
            return;
        }
        let shown = Shown {
            cut: report.cut,
            history: report.history,
            direct,
        };
        active.trust.shown.insert(report.participant, shown);
    }

    /// The vote or the certificate of `participant`, to send it (again).
    pub(super) fn removal_vote_report(
        active: &CoordinatedDropAttempt<T::Address>,
        participant: u16,
        stage: DropReportStage,
        cut: Frame,
        cut_digest: u64,
    ) -> DropReport {
        let shown = active.trust.shown.get(&participant);
        DropReport {
            operation: active.operation,
            participant,
            stage,
            exposed_confirmed: Frame::NULL,
            cut,
            cut_digest,
            history: shown
                .filter(|it| it.cut == cut)
                .map_or(DropHistory::NONE, |it| it.history),
            receipts: Vec::new(),
        }
    }

    /// Whether `other` is the same removal as `operation`, which removes `targets`. A dishonest
    /// coordinator can start it again under another number. It can also name the next generation of
    /// the players, see [`Self::coordinated_drop_target_generation_acceptable`].
    pub(super) fn removal_is_same(
        targets: &[DropTarget],
        operation: DropOperationId,
        other: DropOperationId,
    ) -> bool {
        let named = |ahead| {
            Self::coordinated_drop_target_digest_ahead(targets, ahead) == other.target_set_digest
        };
        operation.participant_set_digest == other.participant_set_digest
            && [0, 1, u16::MAX].into_iter().any(named)
    }

    /// Notes a vote for the active removal under another operation number. It does not count here, but
    /// it may win there: a dishonest coordinator can give each survivor another number.
    pub(super) fn removal_note_vote_elsewhere(&mut self, report: &DropReport, source: Option<u16>) {
        let elsewhere = self.coordinated_drop.active.as_ref().is_some_and(|active| {
            active.operation != report.operation
                && Self::removal_is_same(&active.targets, active.operation, report.operation)
                && active.participants.contains(&report.participant)
        });
        let votes = matches!(
            report.stage,
            DropReportStage::Ready | DropReportStage::Committed
        );
        if elsewhere && votes && source == Some(report.participant) {
            self.removal_note_vote(report, source);
            self.removal_note_history(report, source);
        }
    }

    /// The input of `cut`: it shows that the vote of this session for `cut` is not made up.
    pub(super) fn removal_proof(
        &self,
        active: &CoordinatedDropAttempt<T::Address>,
        cut: Frame,
    ) -> Option<DropBackfill> {
        let mut bytes = Vec::new();
        for target in &active.targets {
            let input = self.removal_input_at(target, cut)?;
            bytes.extend(crate::network::codec::encode(&input).ok()?);
        }
        Some(DropBackfill {
            operation: active.operation,
            donor: active.local_participant,
            range_start: cut,
            chunk_index: 0,
            chunk_count: 1,
            start_frame: cut,
            frame_count: 1,
            bytes,
        })
    }

    /// Answers a vote for another cut than this session voted for with [`Self::removal_proof`]. Who
    /// lacks that input cannot check the vote of this session, and would soon stop waiting for it.
    pub(super) fn removal_answer_other_vote(&mut self, report: &DropReport, source: Option<u16>) {
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return;
        };
        let answers = report.stage == DropReportStage::Ready
            && source == Some(report.participant)
            && Self::removal_is_same(&active.targets, active.operation, report.operation)
            && active.participants.contains(&report.participant)
            && active.ready.is_counted(active.local_participant);
        let cut = active.cut.filter(|it| answers && *it != report.cut);
        if let Some(proof) = cut.and_then(|cut| self.removal_proof(active, cut)) {
            self.coordinated_drop_send_control_to(
                report.participant,
                DropControlMessage::Backfill(proof),
            );
        }
    }

    /// Notes that this session got the inputs of `handle` from `frame` on from another survivor.
    pub(super) fn removal_note_handed_over(&mut self, handle: PlayerHandle, frame: Frame) {
        let handed_over = &mut self.coordinated_drop.handed_over;
        let first = handed_over.entry(handle).or_insert(frame);
        *first = (*first).min(frame);
    }

    /// The first input that this session did not get from a removed player itself.
    pub(super) fn removal_handed_over_from(&self, targets: &[DropTarget]) -> Option<Frame> {
        let frames = targets.iter().filter_map(|target| {
            let handle = PlayerHandle::new(usize::from(target.handle));
            let handed_over = *self.coordinated_drop.handed_over.get(&handle)?;
            // After a removal that failed, the player itself may have sent these and later ones.
            let received = self.local_connect_status.get(handle.as_usize())?.last_frame;
            Some(handed_over.max(received.saturating_add(1)))
        });
        frames.min()
    }

    /// Whether the vote of `participant` is for the same inputs that this session has: all from the
    /// first one on that this session did not get from the removed player itself.
    fn removal_vote_fits(
        &self,
        active: &CoordinatedDropAttempt<T::Address>,
        participant: u16,
    ) -> bool {
        if participant == active.local_participant {
            return true;
        }
        let shown = active.trust.shown.get(&participant);
        shown.is_some_and(|it| {
            let from = self.removal_handed_over_from(&active.targets);
            active.cut == Some(it.cut)
                && from.is_none_or(|from| it.history.start <= from)
                && self.removal_history_digest(&active.targets, it.history.start, it.cut)
                    == Some(it.history.digest)
        })
    }

    /// Whether `participant` voted for exactly what this session voted for.
    pub(super) fn removal_vote_counts(
        &self,
        active: &CoordinatedDropAttempt<T::Address>,
        participant: u16,
    ) -> bool {
        active.ready.is_counted(participant) && self.removal_vote_fits(active, participant)
    }

    /// Whether `participant` voted for something else, and that may win, or has won already. Only
    /// needed if two votes of three are to decide.
    pub(super) fn removal_vote_may_win(
        &self,
        active: &CoordinatedDropAttempt<T::Address>,
        participant: u16,
    ) -> bool {
        let now = self.coordinated_drop_now();
        let vote = active.trust.votes.get(&participant);
        let (Some(cut), Some(vote)) = (active.cut, vote.filter(|it| it.direct)) else {
            return false;
        };
        let targets = &active.targets;
        let Ok(digest) = self.coordinated_drop_cut_digest(targets, vote.cut) else {
            // An honest voter hands over in time what this session lacks.
            return active.trust.proved.contains(&participant)
                || now.saturating_duration_since(vote.since) < PATIENCE.saturating_mul(2);
        };
        let handed_over = self.removal_handed_over_from(targets);
        let has_true_inputs = handed_over.is_none_or(|from| from > cut.max(vote.cut));
        // This session confirmed the frames up to `held_at`, so all others had reported them.
        let inventory = active.reports.get(&participant);
        let inventory = inventory.filter(|_| active.trust.own_inventory.contains(&participant));
        let claims_them_too = vote.cut <= active.held_at
            || inventory.is_some_and(|it| Self::removal_receipt(it) >= vote.cut);
        if !has_true_inputs || !claims_them_too {
            return !self.removal_vote_fits(active, participant);
        }
        // The removed player sent the same to both. So only a vote for another cut can be honest.
        let shown = active.trust.shown.get(&participant);
        let shown = shown.filter(|it| it.cut == vote.cut).map(|it| it.history);
        let own = |it: &DropHistory| self.removal_history_digest(targets, it.start, vote.cut);
        let lies = shown.is_some_and(|it| own(&it).is_some_and(|own| own != it.digest));
        vote.cut != cut && vote.digest == digest && !lies
    }

    /// The last frame of which `report` claims the inputs of all removed players.
    fn removal_receipt(report: &DropReport) -> Frame {
        let receipts = report.receipts.iter().map(|it| it.contiguous_through);
        receipts.min().unwrap_or(Frame::NULL)
    }

    /// The cut that this session chooses as the leader: the last frame that two participants claim to
    /// have. One of them is honest, so a liar cannot make up the inputs that all others lack (#1317).
    /// Everybody confirmed only frames that all others had reported as received.
    ///
    /// A missing participant may be the second one that has the last inputs, and may have confirmed
    /// them. So without its report one claim is enough. With two participants, one that lies can
    /// always stop the match, so there one claim is enough too.
    pub(super) fn removal_shared_cut(active: &CoordinatedDropAttempt<T::Address>) -> Option<Frame> {
        let reports = active.reports.values();
        let trusted = reports.filter(|it| !active.trust.distrusted.contains(&it.participant));
        let claims = trusted.map(|report| {
            let receipts = report.receipts.iter().map(|it| it.contiguous_through);
            receipts.fold(report.exposed_confirmed, std::cmp::max)
        });
        let mut claims: Vec<_> = claims.collect();
        claims.sort_unstable_by(|a, b| b.cmp(a));
        let two_claim_it = claims.len() > 2 && claims.len() == active.participants.len();
        claims.get(usize::from(two_claim_it)).copied()
    }

    /// The first input that `backfill` brought, if `installed` of its frames were new.
    pub(super) fn removal_first_new_frame(
        backfill: &DropBackfill,
        installed: usize,
    ) -> Option<Frame> {
        let known = usize::from(backfill.frame_count).checked_sub(installed)?;
        let known = i32::try_from(known).ok()?;
        (installed > 0).then(|| backfill.start_frame.saturating_add(known))
    }
}
