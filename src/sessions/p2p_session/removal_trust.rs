//! Whom to believe during a removal (#1305).
//!
//! One participant can say anything. So each speaks only for itself, nobody waits long for one that
//! says nothing useful, and a wrong word is ignored instead of ending the match. "A dishonest
//! survivor" in `docs/specs/coordinated-removal.md` has the rules, and why they are safe.

use super::{CoordinatedDropAttempt, P2PSession, PlayerHandle, UdpProtocol};
use crate::network::messages::{
    DropAbortReason, DropBackfill, DropCommit, DropHistory, DropOperationId, DropPrepare,
    DropReceipt, DropReport, DropReportStage, DropTarget,
};
use crate::network::protocol::DropControlMessage;
use crate::sessions::coordinated_drop::{
    fallback_coordinator, reset_backfill_grid, CoordinatedDropPhase, Vote,
    COORDINATED_DROP_FALLBACK_GRACE,
};
use crate::sessions::player_registry::PlayerRegistry;
use crate::sessions::ready_transcripts::ReadyTranscripts;
use crate::{Config, Frame, PlayerType};
use std::hash::Hasher;
use std::time::Duration;
use web_time::Instant;

/// How long a removal waits for a participant that is heard, but does not do its part. Every
/// message is sent again on every poll, so an honest one has answered by then.
pub(super) const PATIENCE: Duration = Duration::from_millis(500);
/// A later request to remove the same player is a new removal.
const FORGET_TRY_AFTER: Duration = Duration::from_secs(5);
/// Who was heard within this time speaks for itself.
const HEARD_WITHIN: Duration = Duration::from_millis(200);

impl<T: Config> P2PSession<T> {
    fn removal_endpoint(
        player_reg: &PlayerRegistry<T>,
        participant: u16,
    ) -> Option<&UdpProtocol<T>> {
        let handle = PlayerHandle::new(usize::from(participant));
        match player_reg.handles.get(&handle) {
            Some(PlayerType::Remote(addr)) => player_reg.remotes.get(addr),
            _ => None,
        }
    }

    /// Whether the packets of `participant` arrive here now.
    pub(super) fn removal_hears(
        player_reg: &PlayerRegistry<T>,
        participant: u16,
        now: Instant,
    ) -> bool {
        Self::removal_endpoint(player_reg, participant).is_some_and(|it| {
            it.is_running()
                && !it.has_reported_disconnect()
                && now.saturating_duration_since(it.last_heard()) <= HEARD_WITHIN
        })
    }

    /// After its own commit, this session waits until the others committed too, and the next removal
    /// waits for that. A relayed copy cannot change the cut any more, so it counts for one that is
    /// not heard.
    pub(super) fn removal_note_relayed_end(&mut self, report: &DropReport) {
        let now = self.coordinated_drop_now();
        if Self::removal_hears(&self.player_reg, report.participant, now) {
            return;
        }
        if let Some(active) = self.coordinated_drop.active.as_mut() {
            if active.phase == CoordinatedDropPhase::Committed && active.cut == Some(report.cut) {
                active.committed_acks.insert(report.participant);
            }
        }
    }

    /// Whether `participant` is silent for so long that waiting for its word would end the removal:
    /// its vote still has to get here before both sides give each other up.
    fn removal_almost_lost(player_reg: &PlayerRegistry<T>, participant: u16, now: Instant) -> bool {
        Self::coordinated_drop_participant_unresponsive(player_reg, participant)
            || Self::removal_endpoint(player_reg, participant).is_some_and(|it| {
                let silent = now.saturating_duration_since(it.last_heard());
                let timeout = it.disconnect_timeout();
                silent >= timeout.saturating_sub(timeout / 4)
            })
    }

    /// Whether to ignore what `source` reports in the name of `author`: the author's own copies
    /// arrive, so a relay adds nothing but a chance to lie. If its inventory does not come although
    /// the author is heard, it may keep that from this session only, and the relay helps. A vote is
    /// never taken that way, because the author may not have voted, and a certificate never comes
    /// from a relay: one liar could sign it for two.
    pub(super) fn removal_ignores_relay(
        &mut self,
        author: u16,
        stage: DropReportStage,
        source: Option<u16>,
    ) -> bool {
        let now = self.coordinated_drop_now();
        let Some(source) = source else {
            return false;
        };
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return false;
        };
        if source == author {
            active.trust.spoke.insert((author, stage));
            return false;
        }
        let late = stage == DropReportStage::Inventory
            && Self::removal_waited(Some(active.started_at), now);
        author == active.local_participant
            || stage == DropReportStage::Committed
            || active.trust.spoke.contains(&(author, stage))
            || (Self::removal_hears(&self.player_reg, author, now) && !late)
    }

    /// Whether the word of `source` alone may decide the active removal.
    pub(super) fn removal_source_may_decide(&self, source: Option<u16>) -> bool {
        let Some(source) = source else {
            return true;
        };
        let now = self.coordinated_drop_now();
        self.coordinated_drop.active.as_ref().is_some_and(|active| {
            let coordinator = active.participants.first().copied();
            coordinator == Some(source)
                || active.acting_coordinator == Some(source)
                || (fallback_coordinator(&active.participants) == Some(source)
                    && active.participants.len() > 2
                    && Self::removal_coordinator_failed(active, now))
                || coordinator.is_some_and(|it| {
                    it != active.local_participant
                        && !Self::removal_hears(&self.player_reg, it, now)
                })
        })
    }

    /// Whether another survivor may take over from a coordinator that is still heard: after the
    /// grace it has not brought this session to a commit.
    pub(super) fn removal_coordinator_failed(
        active: &CoordinatedDropAttempt<T::Address>,
        now: Instant,
    ) -> bool {
        let first_try_at = active.trust.first_try_at.unwrap_or(active.started_at);
        let since = first_try_at.min(active.started_at);
        active.trust.coordinator_gave_up
            || (now.saturating_duration_since(since) >= COORDINATED_DROP_FALLBACK_GRACE
                && (Self::coordinated_drop_silent_since(active.coordinator_heard_at, now)
                    || !active.ready.is_counted(active.local_participant)
                    || Self::removal_waited(active.trust.voted_at, now)))
    }

    /// When the first attempt at the removal of `operation` began. A coordinator must not get more
    /// time by starting again.
    pub(super) fn removal_first_try(
        &mut self,
        operation: DropOperationId,
        now: Instant,
    ) -> Instant {
        let removal = Self::coordinated_drop_operation_identity(operation);
        let earlier = self.coordinated_drop.first_try.filter(|(earlier, since)| {
            *earlier == removal && now.saturating_duration_since(*since) < FORGET_TRY_AFTER
        });
        let first = earlier.unwrap_or((removal, now));
        self.coordinated_drop.first_try = Some(first);
        first.1
    }

    /// Whether the coordinator can no longer replace this attempt by another one.
    pub(super) fn removal_is_decided(
        active: &CoordinatedDropAttempt<T::Address>,
        now: Instant,
    ) -> bool {
        active.trust.certified.is_some()
            || active.acting_coordinator.is_some()
            || Self::removal_coordinator_failed(active, now)
    }

    pub(super) fn removal_waited(since: Option<Instant>, now: Instant) -> bool {
        since.is_some_and(|since| now.saturating_duration_since(since) >= PATIENCE)
    }

    /// Whether a decision may leave out `participant`, which is `late` with its part.
    pub(super) fn removal_may_leave_out(&self, participant: u16, late: bool, now: Instant) -> bool {
        Self::coordinated_drop_participant_unresponsive(&self.player_reg, participant)
            || (late && Self::removal_hears(&self.player_reg, participant, now))
    }

    /// Votes that a cut and a certificate need. With three survivors all must vote. Two are enough
    /// if the third is heard, so that the match did not split, but does not do its part.
    pub(super) fn removal_votes_needed(active: &CoordinatedDropAttempt<T::Address>) -> usize {
        if active.participants.len() == 3 {
            2
        } else {
            active.quorum
        }
    }

    /// Notes a removal of one of the participants by the target of this one.
    pub(super) fn removal_note_rival(&mut self, prepare: &DropPrepare, source: Option<u16>) {
        if source != Some(prepare.operation.coordinator)
            || !self.coordinated_drop_validate_prepare(prepare)
        {
            return;
        }
        if let Some(active) = self.coordinated_drop.active.as_mut() {
            let mut targets = prepare.targets.iter().map(|it| it.handle);
            active.trust.rival |= targets.any(|it| active.participants.contains(&it));
        }
    }

    /// Whether this session holds back its vote until all three survivors reported here.
    ///
    /// Two survivors lost each other, and each removes the other. If the third helps the other one, it
    /// is missing here, and two votes must not be enough. A target that is gone cannot win.
    pub(super) fn removal_vote_must_wait(&self) -> bool {
        let now = self.coordinated_drop_now();
        self.coordinated_drop.active.as_ref().is_some_and(|active| {
            active.trust.rival
                && active.participants.len() == 3
                && active.reports.len() < active.participants.len()
                && active
                    .targets
                    .iter()
                    .any(|it| !Self::removal_almost_lost(&self.player_reg, it.handle, now))
        })
    }

    /// Takes over a certificate that two members hold for the same removal under another operation
    /// number: a dishonest coordinator told this session a wrong one.
    pub(super) fn removal_adopt_certificate(&mut self, commit: DropCommit) -> bool {
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return false;
        };
        if active.phase == CoordinatedDropPhase::Committed {
            return active.cut == Some(commit.cut);
        }
        if commit.cut < active.held_at
            || Self::coordinated_drop_operation_identity(active.operation)
                != Self::coordinated_drop_operation_identity(commit.operation)
        {
            return false;
        }
        active.operation = commit.operation;
        for report in active.reports.values_mut() {
            report.operation = commit.operation;
        }
        Self::removal_reset_cut(active);
        active.trust.certified = Some((commit.cut, commit.cut_digest));
        Self::coordinated_drop_stage_commit_locked(active, commit, None).is_ok()
    }

    /// Takes part in a removal that others certified while this session had no attempt at it. The
    /// certificate names its participants, so this session knows if it is one of them.
    pub(super) fn removal_join_certificate(&mut self, commit: DropCommit) -> bool {
        let mut target = None;
        for (addr, endpoint) in &self.player_reg.remotes {
            let targets: Vec<_> = endpoint
                .handles()
                .iter()
                .filter_map(|&handle| {
                    Some(DropTarget {
                        handle: u16::try_from(handle.as_usize()).ok()?,
                        generation: self.local_coordinated_drop_generation(handle)?,
                    })
                })
                .collect();
            let participants = self.coordinated_drop_participants(&targets);
            if Self::coordinated_drop_target_digest(&targets) == commit.operation.target_set_digest
                && Self::coordinated_drop_participant_digest(&participants)
                    == commit.operation.participant_set_digest
            {
                target = self.player_reg.handles_by_address_iter(addr).next();
            }
        }
        target.is_some_and(|handle| {
            self.start_coordinated_drop(handle, false).is_ok()
                && self.removal_adopt_certificate(commit)
        })
    }

    /// If the coordinator gave the survivors different operation numbers, the fallback's one counts.
    pub(super) fn removal_follow_fallback(&mut self, prepare: &DropPrepare, source: Option<u16>) {
        let now = self.coordinated_drop_now();
        let acceptable = self.coordinated_drop_validate_prepare(prepare)
            && !self.coordinated_drop_operation_is_terminal(prepare.operation, &prepare.targets);
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return;
        };
        if !acceptable
            || active.operation == prepare.operation
            || Self::coordinated_drop_operation_identity(active.operation)
                != Self::coordinated_drop_operation_identity(prepare.operation)
            || active.participants.first() == Some(&active.local_participant)
            || fallback_coordinator(&active.participants) != source
            || !Self::removal_coordinator_failed(active, now)
            || active.ready.is_counted(active.local_participant)
        {
            return;
        }
        active.operation = prepare.operation;
        for report in active.reports.values_mut() {
            report.operation = prepare.operation;
        }
        Self::removal_reset_cut(active);
    }

    /// Whether the counted votes make a certificate that no other one can contradict.
    pub(super) fn removal_votes_suffice(&self) -> bool {
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return false;
        };
        let voters = active.participants.iter();
        let count = voters
            .filter(|it| self.removal_vote_counts(active, **it))
            .count();
        // Of two that committed one is honest. A certificate names only the last input, so both must
        // show that they have the same ones as this session (#1317).
        let voted = active.ready.is_counted(active.local_participant);
        let others = active.committed_acks.iter();
        let others = others.filter(|it| **it != active.local_participant);
        let committed = others.filter(|it| self.removal_vote_counts(active, **it));
        if (voted && committed.count() > 1) || count >= active.quorum {
            return true;
        }
        if !self.removal_all_stayed(&active.targets) {
            return false;
        }
        let now = self.coordinated_drop_now();
        // Time for the third to vote, and for each to see the vote of the other.
        let seen = active.participants.iter();
        let seen = self.removal_patience(seen).saturating_sub(PATIENCE);
        let seen = seen.saturating_add(HEARD_WITHIN).min(PATIENCE);
        let voted_at = active.trust.voted_at;
        count >= Self::removal_votes_needed(active)
            && Self::removal_waited(active.trust.cut_at, now)
            && voted_at.is_some_and(|it| now.saturating_duration_since(it) >= seen)
            && active.participants.iter().all(|&participant| {
                self.removal_vote_counts(active, participant)
                    || (Self::removal_hears(&self.player_reg, participant, now)
                        && !self.removal_vote_may_win(active, participant))
            })
    }

    /// Whether all players but the removed ones have been here since the start. If one left or joined
    /// since, another session may not know it yet and count other participants. Then it overlooks the
    /// vote of this one, and two votes of three could contradict its certificate (#1317). A session
    /// that joined itself does not ask the epochs, because one player told it all of them.
    pub(super) fn removal_all_stayed(&self, removed: &[DropTarget]) -> bool {
        #[cfg(feature = "hot-join")]
        if self.hot_join.joiner.is_some() {
            return false;
        }
        let mut players = self.local_connect_status.iter().enumerate();
        players.all(|(player, status)| {
            let mut removed = removed.iter();
            (status.epoch == 0 && !status.disconnected)
                || removed.any(|it| usize::from(it.handle) == player)
        })
    }

    /// Forgets the cut, so that another one can take its place. `false` if this session voted for it
    /// or chose it itself: a second vote could make a second certificate. A certificate is final too.
    pub(super) fn removal_forget_cut(active: &mut CoordinatedDropAttempt<T::Address>) -> bool {
        if active.ready.is_counted(active.local_participant)
            || active.trust.certified.is_some()
            || active.effective_coordinator() == Some(active.local_participant)
        {
            return false;
        }
        Self::removal_reset_cut(active);
        true
    }

    pub(super) fn removal_reset_cut(active: &mut CoordinatedDropAttempt<T::Address>) {
        active.cut = None;
        active.phase = CoordinatedDropPhase::Inventory;
        active.ready = ReadyTranscripts::default();
        active.pending_commit = None;
        active.donor_announcements.clear();
        active.trust.vouchers.clear();
        active.trust.disputed.clear();
        active.trust.skipped.clear();
        active.trust.cut_at = None;
        active.trust.claims_heard_at = None;
        active.trust.all_heard_at = None;
        active.trust.voted_at = None;
        reset_backfill_grid(active);
    }

    pub(super) fn removal_note_vote(&mut self, report: &DropReport, source: Option<u16>) {
        let now = self.coordinated_drop_now();
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return;
        };
        let direct = source.is_none_or(|it| it == report.participant);
        let earlier = active.trust.votes.get(&report.participant);
        let same = |it: &Vote| (it.cut, it.digest) == (report.cut, report.cut_digest);
        if earlier.is_some_and(|it| (it.direct && !direct) || (it.direct == direct && same(it))) {
            return;
        }
        let vote = Vote {
            cut: report.cut,
            digest: report.cut_digest,
            direct,
            // Another vote gets no more time.
            since: earlier.filter(|it| it.direct).map_or(now, |it| it.since),
        };
        active.trust.proved.remove(&report.participant);
        active.trust.votes.insert(report.participant, vote);
        // One liar alone cannot make two equal votes, so these inputs exist. They were only late. A
        // relayed vote may be forged, but if nobody is believed any more, there is nothing to lose.
        let alone = active.trust.distrusted.len().saturating_add(1) >= active.participants.len();
        let equal = |it: &Vote| (it.cut, it.digest) == (vote.cut, vote.digest);
        let voters = active.trust.votes.iter();
        let voters = voters.filter(|(_, it)| equal(it) && (it.direct || alone));
        let voters: std::collections::BTreeSet<_> = voters.map(|(voter, _)| *voter).collect();
        if voters.len() > 1 {
            active.trust.distrusted.retain(|it| !voters.contains(it));
            active.trust.proved.extend(voters);
        }
    }

    /// Notes that `source` has the inputs for its vote for another cut.
    pub(super) fn removal_note_proof(&mut self, source: u16, backfill: &DropBackfill) {
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return;
        };
        let last = i32::from(backfill.frame_count)
            .checked_sub(1)
            .and_then(|it| backfill.start_frame.as_i32().checked_add(it));
        let vote = active.trust.votes.get(&source).filter(|vote| {
            vote.direct && active.cut != Some(vote.cut) && last == Some(vote.cut.as_i32())
        });
        let proved = vote.is_some_and(|vote| {
            backfill.donor == source
                && Self::removal_is_same(&active.targets, active.operation, backfill.operation)
                && Self::removal_digest(&active.targets, &backfill.bytes, 1) == Some(vote.digest)
        });
        if let (true, Some(active)) = (proved, self.coordinated_drop.active.as_mut()) {
            active.trust.proved.insert(source);
        }
    }

    /// The highest cut that somebody voted for and has the inputs for. With four participants or
    /// more, one alone cannot have committed, so what it claims alone does not count.
    pub(super) fn removal_proved_cut(&self, active: &CoordinatedDropAttempt<T::Address>) -> Frame {
        let votes = active.trust.votes.iter().filter(|(voter, _)| {
            active.trust.proved.contains(voter) && !active.trust.distrusted.contains(voter)
        });
        let votes: Vec<_> = votes.map(|(_, it)| (it.cut, it.digest)).collect();
        let counts = |it: &&(Frame, u64)| {
            let own = self.coordinated_drop_cut_digest(&active.targets, it.0);
            let same = votes.iter().filter(|other| other == it).count();
            own.map_or(same > 1 || active.participants.len() < 4, |own| own == it.1)
        };
        let cuts = votes.iter().filter(counts).map(|it| it.0);
        cuts.fold(Frame::NULL, std::cmp::max)
    }

    /// The cut that so many others voted for that only the vote of this session is missing. Nobody
    /// votes twice, so no other cut can win any more.
    pub(super) fn removal_agreed_cut(active: &CoordinatedDropAttempt<T::Address>) -> Option<Frame> {
        let proved = |it: &u16| active.trust.proved.contains(it);
        let votes = active.trust.votes.iter().filter(|(it, _)| proved(it));
        let votes: Vec<_> = votes.map(|(_, it)| (it.cut, it.digest)).collect();
        let same = |it: &(Frame, u64)| votes.iter().filter(|other| *other == it).count();
        let agreed = votes
            .iter()
            .find(|it| same(it).saturating_add(1) >= active.quorum);
        agreed.map(|it| it.0).filter(|it| *it >= active.held_at)
    }

    /// The digest of the last `frames` frames in `bytes`. For one frame it is that of a vote.
    pub(super) fn removal_digest(
        targets: &[DropTarget],
        bytes: &[u8],
        frames: usize,
    ) -> Option<u64> {
        let width = crate::network::codec::encoded_len(&T::Input::default()).ok()?;
        let length = width.checked_mul(targets.len())?.checked_mul(frames)?;
        let bytes = bytes.get(bytes.len().checked_sub(length)?..)?;
        let mut hasher = crate::hash::DeterministicHasher::new();
        for (target, input) in targets.iter().cycle().zip(bytes.chunks_exact(width.max(1))) {
            hasher.write(&target.handle.to_le_bytes());
            hasher.write(input);
        }
        Some(hasher.finish())
    }

    /// Tells each participant that lacks inputs the digest of all that it lacks. The digest of the cut
    /// covers only the last of them.
    pub(super) fn removal_vouch(&mut self) {
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return;
        };
        let Some(cut) = active.cut else {
            return;
        };
        let mut vouchers = Vec::new();
        for (&participant, report) in &active.reports {
            let voted = active.trust.votes.get(&participant);
            if participant == active.local_participant
                || voted.is_some_and(|it| it.direct && it.cut == cut)
            {
                continue;
            }
            let reports = std::iter::once(report);
            let start = Self::coordinated_drop_start_for(active, reports, cut);
            let Some(start) = start.ok().flatten() else {
                continue;
            };
            if let Some(digest) = self.removal_own_digest(&active.targets, start, cut) {
                let report = DropReport {
                    operation: active.operation,
                    participant: active.local_participant,
                    stage: DropReportStage::Donor,
                    exposed_confirmed: cut,
                    cut: start,
                    cut_digest: digest,
                    receipts: Vec::new(),
                    history: DropHistory::NONE,
                };
                vouchers.push((participant, report));
            }
        }
        for (participant, report) in vouchers {
            self.coordinated_drop_send_control_to(participant, DropControlMessage::Report(report));
        }
    }

    fn removal_own_digest(&self, targets: &[DropTarget], start: Frame, cut: Frame) -> Option<u64> {
        if !self.coordinated_drop_local_can_donate(targets, start, cut) {
            return None;
        }
        let mut hasher = crate::hash::DeterministicHasher::new();
        for frame in start.as_i32()..=cut.as_i32() {
            for target in targets {
                let handle = PlayerHandle::new(usize::from(target.handle));
                let input = self.sync_layer.confirmed_input(handle, Frame::new(frame));
                let bytes = crate::network::codec::encode(&input.ok()?.input).ok()?;
                hasher.write(&target.handle.to_le_bytes());
                hasher.write(&bytes);
            }
        }
        Some(hasher.finish())
    }

    pub(super) fn removal_note_voucher(&mut self, report: &DropReport, source: Option<u16>) {
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return;
        };
        if source == Some(report.participant) && active.cut == Some(report.exposed_confirmed) {
            let voucher = (report.cut, report.cut_digest);
            active.trust.vouchers.insert(report.participant, voucher);
        }
    }

    /// Whether to believe the chunks that are here: all are, and a second participant vouches for
    /// them, or no other one claims to have these inputs.
    pub(super) fn removal_inputs_are_vouched(&mut self) -> Result<bool, DropAbortReason> {
        let now = self.coordinated_drop_now();
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return Ok(false);
        };
        let local = active.local_participant;
        let (Some(cut), Some(donor), Some(count)) = (
            active.cut,
            active.backfill_donor,
            active.expected_backfill_chunks,
        ) else {
            return Ok(false);
        };
        if active.next_backfill_chunk != 0 || active.backfill_chunks.len() != usize::from(count) {
            return Ok(false);
        }
        let own = active.reports.get(&local).into_iter();
        let Some(start) = Self::coordinated_drop_start_for(active, own, cut)? else {
            return Ok(true);
        };
        active.trust.grid_at.get_or_insert(now);
        let waited = Self::removal_waited(active.trust.all_heard_at, now);
        let chunks = active.backfill_chunks.values();
        let size = chunks.fold(0_usize, |size, it| size.saturating_add(it.bytes.len()));
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|_error| DropAbortReason::ResourceLimit)?;
        for chunk in active.backfill_chunks.values() {
            bytes.extend_from_slice(&chunk.bytes);
        }
        let frames = usize::try_from(cut.as_i32().saturating_sub(start.as_i32()))
            .map_err(|_error| DropAbortReason::ResourceLimit)?
            .saturating_add(1);
        let Some(digest) = Self::removal_digest(&active.targets, &bytes, frames) else {
            return Ok(false);
        };
        let trust = &active.trust;
        let voucher = |it: &u16| {
            let voucher = trust.vouchers.get(it).filter(|(from, _)| *from == start);
            voucher.map(|(_, digest)| *digest)
        };
        let believed = |it: &u16| *it != local && !trust.distrusted.contains(it);
        let words: Vec<_> = active
            .participants
            .iter()
            .copied()
            .filter(believed)
            .collect();
        let against: Vec<_> = words
            .iter()
            .filter_map(voucher)
            .filter(|it| *it != digest)
            .collect();
        // Who passed them on may have changed them, so its word says nothing new.
        let relayed = trust.grid_from.iter().any(|it| *it != donor);
        let others = || words.iter().filter(|it| !trust.grid_from.contains(it));
        if others().any(|it| voucher(it) == Some(digest)) {
            return Ok(true);
        }
        let outvoted = against
            .iter()
            .any(|word| against.iter().filter(|it| *it == word).count() > 1);
        let contradicts_itself = words.len() > 1 && voucher(&donor).is_some_and(|it| it != digest);
        if outvoted || contradicts_itself {
            self.removal_reject_donor(donor);
            return Ok(false);
        }
        if relayed && !against.is_empty() {
            self.removal_reject_donor(donor);
            return Ok(false);
        }
        if words.len() > 1 && !against.is_empty() {
            // One word against another. Who says so must show its inputs too.
            let mut against = others().filter(|it| voucher(it).is_some());
            let all_showed_theirs = against.all(|it| trust.disputed.contains(it));
            active.trust.disputed.insert(donor);
            active.trust.disputed_at = Some(now);
            if all_showed_theirs {
                return Ok(false);
            }
            active.donor_announcements.remove(&donor);
            reset_backfill_grid(active);
            return Ok(false);
        }
        let has_them = |it: &&u16| {
            active.reports.get(*it).is_none_or(|report| {
                let mut receipts = report.receipts.iter();
                receipts.all(|receipt| receipt.contiguous_through >= cut)
            }) && !Self::removal_almost_lost(&self.player_reg, **it, now)
        };
        let mut witnesses = others().filter(has_them).peekable();
        if witnesses.peek().is_none() {
            return Ok(true);
        }
        if witnesses.any(|it| !Self::removal_hears(&self.player_reg, *it, now)) {
            // Its word cannot arrive now. No cut is decided without it either.
            return Ok(false);
        }
        Ok(waited)
    }

    /// Whether only participants that are not believed claim an input of `target`, and nobody else
    /// voted. At a cut of 0 the leader then writes the default input, as if nobody had claimed one,
    /// and hands it over. Without that, one false claim stops the removal.
    ///
    /// One that did not report may hold an input, unless it is gone.
    pub(super) fn removal_only_liars_hold(
        &self,
        active: &CoordinatedDropAttempt<T::Address>,
        target: &DropTarget,
    ) -> bool {
        let believed = |it: &u16| !active.trust.distrusted.contains(it);
        let may_hold = |it: &u16| {
            believed(it)
                && !active.reports.contains_key(it)
                && !Self::coordinated_drop_participant_unresponsive(&self.player_reg, *it)
        };
        if active.participants.iter().any(may_hold) {
            return false;
        }
        let holds = |report: &DropReport| {
            let mut receipts = report.receipts.iter();
            receipts.any(|it| it.target == target.handle && !it.contiguous_through.is_null())
        };
        let mut claims = active.reports.values().filter(|it| holds(it));
        !claims.any(|it| believed(&it.participant)) && !active.trust.votes.keys().any(believed)
    }

    /// Whether this session sends the missing inputs too, although it is not the chosen donor.
    pub(super) fn removal_must_help(
        &self,
        targets: &[DropTarget],
        start: Option<Frame>,
        cut: Frame,
    ) -> bool {
        let now = self.coordinated_drop_now();
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return false;
        };
        let has_voted = |it: &u16| {
            let vote = active.trust.votes.get(it);
            *it == active.local_participant || vote.is_some_and(|it| it.direct && it.cut == cut)
        };
        Self::removal_waited(active.trust.cut_at, now)
            && !active.participants.iter().all(has_voted)
            && start
                .is_some_and(|start| self.coordinated_drop_local_can_donate(targets, start, cut))
    }

    /// Sends the inputs from `start` to `cut`. `announce` it first, so that receivers can attribute
    /// the chunks; a donor from the inventory reports needs no announcement.
    pub(super) fn removal_donate(
        &mut self,
        operation: DropOperationId,
        targets: &[DropTarget],
        start: Frame,
        cut: Frame,
        announce: bool,
    ) -> Result<(), DropAbortReason> {
        let local = self.coordinated_drop.active.as_ref();
        if let (true, Some(active)) = (announce, local) {
            let report = DropReport {
                operation,
                participant: active.local_participant,
                stage: DropReportStage::Donor,
                exposed_confirmed: Frame::NULL,
                cut: start,
                cut_digest: self.coordinated_drop_cut_digest(targets, cut)?,
                receipts: Vec::new(),
                history: DropHistory::NONE,
            };
            self.coordinated_drop_broadcast(DropControlMessage::Report(report), targets);
        }
        self.coordinated_drop_send_backfill(start, cut)
    }

    /// The others may have decided without a participant that a lying donor kept waiting.
    pub(super) fn removal_help_after_commit(&mut self) {
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return;
        };
        let (operation, targets) = (active.operation, active.targets.clone());
        let Some(cut) = active.cut else {
            return;
        };
        let start = Self::coordinated_drop_required_start(active, cut);
        let start = start.ok().flatten();
        if self.removal_must_help(&targets, start, cut) {
            if let Some(start) = start {
                // This session has committed, so it needs nothing from this.
                let _ = self.removal_donate(operation, &targets, start, cut, true);
            }
        }
    }

    /// Stops waiting for a donor whose inputs do not come.
    pub(super) fn removal_drop_useless_donor(&mut self) {
        let now = self.coordinated_drop_now();
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return;
        };
        let missing = active.cut.filter(|cut| {
            active.phase == CoordinatedDropPhase::Backfill
                && !self.coordinated_drop_local_history_complete(&active.targets, *cut)
        });
        let donor = missing.and_then(|cut| {
            let start = Self::coordinated_drop_required_start(active, cut);
            let chosen = Self::coordinated_drop_selected_donor(active, start.ok()??, cut);
            active.backfill_donor.or(chosen)
        });
        // They are here, and wait for the word of somebody else.
        let donor = donor.filter(|_| active.trust.grid_at.is_none());
        let patience = donor.map_or(PATIENCE, |it| self.removal_patience(std::iter::once(&it)));
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return;
        };
        let Some(donor) = donor.filter(|it| *it != active.local_participant) else {
            active.trust.donor_since = None;
            // Who spoke against a donor does not show its own inputs.
            if active.trust.grid_at.is_none()
                && !active.trust.disputed.is_empty()
                && active.trust.disputed_at.is_some_and(|since| {
                    // Others send their inputs only once the first donor is late.
                    now.saturating_duration_since(since) >= PATIENCE.saturating_mul(3)
                })
            {
                let mut silent: Vec<_> = active.trust.vouchers.keys().copied().collect();
                silent.retain(|it| {
                    !active.trust.disputed.contains(it)
                        && Self::removal_hears(&self.player_reg, *it, now)
                });
                for it in silent {
                    Self::removal_distrust(active, it);
                }
            }
            return;
        };
        match active.trust.donor_since {
            Some((earlier, since)) if earlier == donor => {
                if now.saturating_duration_since(since) >= patience {
                    active.trust.donor_since = None;
                    if Self::removal_hears(&self.player_reg, donor, now) {
                        Self::removal_distrust(active, donor);
                    } else {
                        active.trust.skipped.insert(donor);
                    }
                    active.donor_announcements.remove(&donor);
                    reset_backfill_grid(active);
                }
            },
            _ => active.trust.donor_since = Some((donor, now)),
        }
    }

    /// How long to wait for inputs, which take a round trip. A liar can make its own look long.
    fn removal_patience<'a>(&self, from: impl Iterator<Item = &'a u16>) -> Duration {
        from.filter_map(|it| Self::removal_endpoint(&self.player_reg, *it))
            .map(|it| PATIENCE.saturating_add(it.round_trip_time()))
            .fold(PATIENCE, Duration::max)
            .min(PATIENCE.saturating_mul(2))
    }

    /// Without the word of `it`, nothing may stand against the inputs of another donor any more.
    fn removal_distrust(active: &mut CoordinatedDropAttempt<T::Address>, it: u16) {
        active.trust.distrusted.insert(it);
        active.trust.disputed.clear();
    }

    /// The inputs of `donor` contradict its own word, two others, or the removed player itself.
    pub(super) fn removal_reject_donor(&mut self, donor: u16) {
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return;
        };
        if active.trust.grid_from.iter().all(|it| *it == donor) {
            Self::removal_distrust(active, donor);
        } else {
            // The relay may have changed them.
            active.trust.skipped.insert(donor);
        }
        reset_backfill_grid(active);
    }

    /// Chooses the cut again, without the participants that claimed inputs and did not send them.
    /// They claimed more than this session holds, and its own receipts cover all that anybody can
    /// have confirmed.
    pub(super) fn removal_drop_empty_claims(&mut self) {
        let now = self.coordinated_drop_now();
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return;
        };
        let Some(cut) = active.cut else {
            return;
        };
        active.trust.cut_at.get_or_insert(now);
        active.trust.all_heard_at.get_or_insert(now);
        if active.participants.iter().any(|it| {
            *it != active.local_participant
                && !Self::removal_hears(&self.player_reg, *it, now)
                && !Self::coordinated_drop_participant_unresponsive(&self.player_reg, *it)
        }) {
            active.trust.all_heard_at = Some(now);
        }
        let since = *active.trust.claims_heard_at.get_or_insert(now);
        if active.trust.grid_at.is_some() {
            return;
        }
        if active.effective_coordinator() != Some(active.local_participant)
            || active.ready.is_counted(active.local_participant)
        {
            return;
        }
        // Not `exposed_confirmed`: it is 0 also for one that confirmed nothing and claims nothing.
        let reaches = |receipt: &DropReceipt| receipt.contiguous_through >= cut;
        let empty: Vec<_> = active
            .reports
            .values()
            .filter(|it| it.participant != active.local_participant)
            .filter(|it| it.receipts.iter().any(reaches))
            .map(|it| it.participant)
            .collect();
        // One that is not heard may have voted for this cut already.
        let silent = |it: &u16| {
            !Self::removal_hears(&self.player_reg, *it, now)
                && !Self::coordinated_drop_participant_unresponsive(&self.player_reg, *it)
        };
        if empty.iter().any(silent) {
            if let Some(active) = self.coordinated_drop.active.as_mut() {
                active.trust.claims_heard_at = Some(now);
            }
            return;
        }
        let waited = now.saturating_duration_since(since) >= self.removal_patience(empty.iter());
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return;
        };
        // Who voted for the cut has the inputs, and hands them over. One that claims them may lie,
        // but not two that vote for the same.
        let mut votes = active.trust.votes.iter();
        let proven = votes.any(|(voter, vote)| {
            let mut others = active.trust.votes.iter().filter(|(it, _)| *it != voter);
            vote.cut == cut
                && (!empty.contains(voter)
                    || others.any(|(_, it)| (it.cut, it.digest) == (cut, vote.digest)))
        });
        if waited && !proven && !empty.is_empty() {
            active.trust.distrusted.extend(empty);
            Self::removal_reset_cut(active);
        }
    }
}

#[cfg(test)]
mod tests;
