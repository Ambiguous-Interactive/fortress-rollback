//! Whom to believe during a removal (#1305).
//!
//! One participant can say anything. So each speaks only for itself, nobody waits long for one that
//! says nothing useful, and a wrong word is ignored instead of ending the match. "A dishonest
//! survivor" in `docs/specs/coordinated-removal.md` has the rules, and why they are safe.

use super::{CoordinatedDropAttempt, P2PSession, PlayerHandle, UdpProtocol};
use crate::network::messages::{
    DropCommit, DropOperationId, DropPrepare, DropReceipt, DropReportStage, DropTarget,
};
use crate::sessions::coordinated_drop::{
    fallback_coordinator, reset_backfill_grid, CoordinatedDropPhase,
    COORDINATED_DROP_FALLBACK_GRACE,
};
use crate::sessions::player_registry::PlayerRegistry;
use crate::sessions::ready_transcripts::ReadyTranscripts;
use crate::{Config, PlayerType};
use std::time::Duration;
use web_time::Instant;

/// How long a removal waits for a participant that is heard, but does not do its part. Every
/// message is sent again on every poll, so an honest one has answered by then.
const PATIENCE: Duration = Duration::from_millis(500);
/// A later request to remove the same player is a new removal.
const FORGET_TRY_AFTER: Duration = Duration::from_secs(5);
/// Who was heard within this time speaks for itself.
const HEARD_WITHIN: Duration = Duration::from_millis(200);

impl<T: Config> P2PSession<T> {
    /// Whether the packets of `participant` arrive here now.
    pub(super) fn removal_hears(
        player_reg: &PlayerRegistry<T>,
        participant: u16,
        now: Instant,
    ) -> bool {
        let handle = PlayerHandle::new(usize::from(participant));
        let Some(PlayerType::Remote(addr)) = player_reg.handles.get(&handle) else {
            return false;
        };
        player_reg
            .remotes
            .get(addr)
            .is_some_and(|it: &UdpProtocol<T>| {
                it.is_running()
                    && !it.has_reported_disconnect()
                    && now.saturating_duration_since(it.last_heard()) <= HEARD_WITHIN
            })
    }

    /// Whether to ignore what `source` reports in the name of `author`: the author's own copies
    /// arrive, so a relay adds nothing but a chance to lie. If they do not come although the author
    /// is heard, it may keep them from this session only, and the relay helps.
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
        let expected = if stage == DropReportStage::Inventory {
            Some(active.started_at)
        } else {
            active.trust.voted_at
        };
        author == active.local_participant
            || active.trust.spoke.contains(&(author, stage))
            || (Self::removal_hears(&self.player_reg, author, now)
                && !Self::removal_waited(expected, now))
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
    ) -> Option<Instant> {
        let removal = Self::coordinated_drop_operation_identity(operation);
        let earlier = self.coordinated_drop.first_try.filter(|(earlier, since)| {
            *earlier == removal && now.saturating_duration_since(*since) < FORGET_TRY_AFTER
        });
        let first = earlier.unwrap_or((removal, now));
        self.coordinated_drop.first_try = Some(first);
        Some(first.1)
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
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return;
        };
        if active.operation == prepare.operation
            || active.targets != prepare.targets
            || Self::coordinated_drop_operation_identity(active.operation)
                != Self::coordinated_drop_operation_identity(prepare.operation)
            || active.phase == CoordinatedDropPhase::Committed
            || active.participants.len() < 3
            || active.participants.first() == Some(&active.local_participant)
            || source.is_none()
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
        let count = active.ready.count();
        let lock = active.cut.zip(active.ready.digest());
        if active.trust.certified.is_some() && active.trust.certified == lock {
            return active.ready.is_counted(active.local_participant);
        }
        if count >= active.quorum {
            return true;
        }
        let now = self.coordinated_drop_now();
        count >= Self::removal_votes_needed(active)
            && Self::removal_waited(active.trust.voted_at, now)
            && active.participants.iter().all(|&participant| {
                active.ready.is_counted(participant)
                    || (Self::removal_hears(&self.player_reg, participant, now)
                        && !self.removal_vote_could_be_honest(active, participant))
            })
    }

    /// Whether `participant` voted for another cut with the inputs that this session has there. Then
    /// the coordinator may have told each of the two something else.
    fn removal_vote_could_be_honest(
        &self,
        active: &CoordinatedDropAttempt<T::Address>,
        participant: u16,
    ) -> bool {
        active
            .trust
            .other_votes
            .get(&participant)
            .is_some_and(|&(cut, digest)| {
                active.cut != Some(cut)
                    && self.coordinated_drop_cut_digest(&active.targets, cut) == Ok(digest)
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
        active.trust.cut_at = None;
        active.trust.voted_at = None;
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
        let since = *active.trust.cut_at.get_or_insert(now);
        if active.effective_coordinator() != Some(active.local_participant)
            || active.ready.is_counted(active.local_participant)
            || !Self::removal_waited(Some(since), now)
        {
            return;
        }
        let reaches = |receipt: &DropReceipt| receipt.contiguous_through >= cut;
        let empty: Vec<_> = active
            .reports
            .values()
            .filter(|it| it.participant != active.local_participant)
            .filter(|it| it.exposed_confirmed >= cut || it.receipts.iter().any(reaches))
            .map(|it| it.participant)
            .collect();
        if !empty.is_empty() {
            active.trust.distrusted.extend(empty);
            Self::removal_reset_cut(active);
        }
    }
}
