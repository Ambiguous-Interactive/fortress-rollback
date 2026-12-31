//! Coordinated-drop state model and pure transition kernels.
//!
//! A coordinated graceful drop is a barrier: one authority selects a cut,
//! survivors agree on the digest of the dropped slots' confirmed history at
//! that cut, a donor backfills any survivor that fell behind, and Ready
//! witnesses from a strict majority of the pre-removal epoch (target
//! included, #980) commit the removal. `p2p_session`
//! owns the message handling and the decision engine; this module owns the
//! state the decisions operate on and the pure transitions that do not need a
//! session.
//!
//! Every collection here is bounded by the roster or by the participant set
//! for one attempt. The bounded journals are deliberate: they keep a
//! retransmitted or replayed artifact recognizable without letting a peer grow
//! session memory, and each insertion site documents its bound. The
//! terminal-attempt epochs delegate their unbounded-safe replay guard to
//! [`TerminalEpochTable`].
//!
//! Extracted from `p2p_session` in phase 4 of #576. The module is `pub(crate)`
//! and changes no public API, wire format, or behavior.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::network::messages::{
    DropAbortReason, DropBackfill, DropCommit, DropHistory, DropOperationId, DropPrepare,
    DropReceipt, DropReport, DropReportStage, DropTarget,
};
use crate::sessions::ready_transcripts::ReadyTranscripts;
use crate::sessions::terminal_epoch::TerminalEpochTable;
use crate::Frame;
use crate::PlayerHandle;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum CoordinatedDropPhase {
    Inventory,
    Backfill,
    Ready,
    Committed,
}

/// Which donor path produced the currently locked backfill grid.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum BackfillGridSource {
    /// A start-of-attempt inventory report names a donor covering the range.
    Inventory,
    /// A participant announced its current retained range.
    Announced,
}

/// One in-flight D14 graceful-drop barrier.
///
/// All collections are bounded by `num_players`; backfill payloads retain their
/// separate wire/queue bounds. The target endpoint is not a participant, so an
/// explicit removal can complete after the departing process stops polling.
#[derive(Debug)]
pub(crate) struct CoordinatedDropAttempt<A> {
    pub(crate) operation: DropOperationId,
    pub(crate) target_addr: A,
    pub(crate) targets: Vec<DropTarget>,
    pub(crate) participants: Vec<u16>,
    /// Witnesses required for the coordinator to pick a cut and for any node
    /// to adopt a commit: a strict majority of the pre-removal epoch
    /// (`participants` plus the target), see [`removal_certificate_quorum`].
    /// Fixed at operation start.
    pub(crate) quorum: usize,
    pub(crate) local_participant: u16,
    pub(crate) held_at: Frame,
    pub(crate) phase: CoordinatedDropPhase,
    pub(crate) reports: BTreeMap<u16, DropReport>,
    /// Locked digest plus provisional and counted Ready transcripts.
    ///
    /// The typestate in [`ReadyTranscripts`] keeps a pre-digest non-authority
    /// report provisional: it never counts until an authority or independently
    /// verified local history locks the digest (#529). Bounded by the
    /// participant set.
    pub(crate) ready: ReadyTranscripts,
    pub(crate) committed_acks: BTreeSet<u16>,
    pub(crate) cut: Option<Frame>,
    pub(crate) pending_commit: Option<DropCommit>,
    pub(crate) backfill_chunks: BTreeMap<u16, DropBackfill>,
    pub(crate) relayed_backfill: BTreeMap<u16, DropBackfill>,
    pub(crate) next_backfill_chunk: u16,
    pub(crate) expected_backfill_chunks: Option<u16>,
    /// Chunk-grid start agreed by the first accepted chunk. Every later chunk
    /// must share it so chunks from donors with different ranges can never be
    /// interleaved into one operation.
    pub(crate) expected_backfill_start: Option<Frame>,
    /// Which donor path owns the locked grid. An inventory donor takes
    /// precedence over a current-history announcement, so a late inventory
    /// report can reset the announced grid and install its canonical layout.
    pub(crate) backfill_grid_source: Option<BackfillGridSource>,
    /// Participant that produced every chunk of the locked grid. Once set, a
    /// chunk naming any other donor is discarded, so two donors that happen to
    /// share a layout cannot interleave chunks into one range.
    pub(crate) backfill_donor: Option<u16>,
    /// Participants that announced their CURRENT retained history can serve a
    /// backfill range after the start-of-attempt inventory was taken. Bounded
    /// by `num_players`.
    pub(crate) donor_announcements: BTreeMap<u16, DonorAnnouncement>,
    /// Acting coordinator after the deterministic coordinator has been silent
    /// for [`COORDINATED_DROP_FALLBACK_GRACE`]. `None` means the deterministic
    /// lowest participant still owns cut selection.
    pub(crate) acting_coordinator: Option<u16>,
    /// Most recent message from the deterministic coordinator for this
    /// operation. Kept on the attempt itself so the bounded cross-operation
    /// journal cannot evict the evidence and make an alive coordinator look
    /// silent.
    pub(crate) coordinator_heard_at: Option<web_time::Instant>,
    pub(crate) started_at: web_time::Instant,
    pub(crate) trust: RemovalTrust,
}

/// What this session noticed about the other participants of one attempt (#1305). Bounded by the
/// participant set.
#[derive(Debug, Default)]
pub(crate) struct RemovalTrust {
    pub(crate) cut_at: Option<web_time::Instant>,
    pub(crate) voted_at: Option<web_time::Instant>,
    /// Since when everybody that claims inputs is heard, and could send them.
    pub(crate) claims_heard_at: Option<web_time::Instant>,
    /// Since when nobody is silent, so that each could vouch for inputs.
    pub(crate) all_heard_at: Option<web_time::Instant>,
    /// Since when this session waits for the inputs of the chosen donor.
    pub(crate) donor_since: Option<(u16, web_time::Instant)>,
    /// The coordinator ended the attempt.
    pub(crate) coordinator_gave_up: bool,
    /// When the first attempt at this removal began.
    pub(crate) first_try_at: Option<web_time::Instant>,
    /// The cut and digest of a certificate that two other members hold.
    pub(crate) certified: Option<(Frame, u64)>,
    /// Which reports each participant sent here itself.
    pub(crate) spoke: BTreeSet<(u16, DropReportStage)>,
    /// They claimed inputs that never came, or sent false ones.
    pub(crate) distrusted: BTreeSet<u16>,
    /// Somebody leads a removal of one of these participants at the same time.
    pub(crate) rival: bool,
    /// The latest vote of each participant.
    pub(crate) votes: BTreeMap<u16, Vote>,
    /// They sent inputs that fit their vote for another cut.
    pub(crate) proved: BTreeSet<u16>,
    /// For each participant that has all inputs that this session lacks: from which frame on, and
    /// their digest.
    pub(crate) vouchers: BTreeMap<u16, (Frame, u64)>,
    /// When all chunks of the chosen donor were here.
    pub(crate) grid_at: Option<web_time::Instant>,
    /// Who sent these chunks here: the donor, or somebody that passed them on.
    pub(crate) grid_from: BTreeSet<u16>,
    /// Their inputs do not come, but they are not heard, so they may be honest.
    pub(crate) skipped: BTreeSet<u16>,
    /// One other word stands against their inputs, so that one has to show its own.
    pub(crate) disputed: BTreeSet<u16>,
    pub(crate) disputed_at: Option<web_time::Instant>,
    /// All inputs that the vote or the certificate of each participant stands for.
    pub(crate) shown: BTreeMap<u16, Shown>,
    /// Whose inventory in `reports` came from itself.
    pub(crate) own_inventory: BTreeSet<u16>,
}

/// Which inputs somebody has up to a cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) cut: Frame,
    pub(crate) history: DropHistory,
    /// It came from that participant itself.
    pub(crate) direct: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Vote {
    pub(crate) cut: Frame,
    pub(crate) digest: u64,
    /// It came from the voter itself.
    pub(crate) direct: bool,
    pub(crate) since: web_time::Instant,
}

/// A non-coordinator prepare retained while the deterministic coordinator is
/// silent. After [`COORDINATED_DROP_FALLBACK_GRACE`] the lowest remaining
/// participant may admit it as acting coordinator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FallbackDropPrepare {
    pub(crate) prepare: DropPrepare,
    pub(crate) first_seen_at: web_time::Instant,
    /// Coordinator-heard evidence captured when the candidate was retained.
    /// A later coordinator message clears the candidate.
    pub(crate) coordinator_heard_at: Option<web_time::Instant>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) struct CoordinatedDropFence {
    pub(crate) operation: DropOperationId,
    pub(crate) target_generation: u16,
    pub(crate) cut: Frame,
}

/// A certificate that this session applied, and what it shows to those that missed it.
#[derive(Clone, Debug)]
pub(crate) struct ClosedCommit {
    pub(crate) commit: DropCommit,
    pub(crate) targets: Vec<DropTarget>,
    pub(crate) history: DropHistory,
    /// The input of the cut. One that lacks it cannot check the certificate (#1317).
    pub(crate) proof: Option<DropBackfill>,
    /// Who said itself that it has committed too, and needs no answer.
    pub(crate) committed: BTreeSet<u16>,
}

/// A committed drop whose target endpoint may still be running.
///
/// The survivor disconnects the target endpoint locally as soon as the
/// certificate is applied, but a live process at that address can only learn
/// its own removal by receiving the commit. Drop-control datagrams are queued
/// once and are not reliable, so the certificate is retransmitted into the
/// endpoint's bounded shutdown window until the target acknowledges it, the
/// retry window elapses, or the endpoint finishes shutting down.
#[derive(Debug)]
pub(crate) struct PendingTargetCommit<A> {
    pub(crate) commit: DropCommit,
    pub(crate) addr: A,
    /// The connection id our endpoint stamped on its messages to the target.
    /// Direct retransmissions carry it, so the live target still accepts them.
    pub(crate) conn_id: u32,
    pub(crate) deadline: web_time::Instant,
    pub(crate) acked: bool,
}

/// How long a committed certificate is retransmitted to a removed target.
///
/// Delivery stays best effort: the survivors stop after this window (or at
/// endpoint shutdown, whichever comes first) and never wait for an
/// acknowledgement to freeze their own history. A target that never
/// acknowledges is bounded by its own peer-disconnect timeout instead.
pub(crate) const COORDINATED_DROP_COMMIT_RETRY_WINDOW: web_time::Duration =
    web_time::Duration::from_secs(1);

/// How long a coordinated-drop operation may stay uncommitted before it fails
/// closed, and how long a committed operation keeps its attempt object to
/// rebroadcast its commit.
///
/// A participant that has gone silent but has not yet reached its
/// silence-timeout verdict extends this deadline up to that verdict, at most
/// `disconnect_timeout` plus [`COORDINATED_DROP_FALLBACK_GRACE`] (see
/// `P2PSession::coordinated_drop_deadline`, #984). The extension is latched per
/// operation and also keeps a late commit's attempt object alive until it
/// expires. A timeout never creates a certificate or lowers the quorum; it
/// only decides when to stop waiting.
pub(crate) const COORDINATED_DROP_OPERATION_DEADLINE: web_time::Duration =
    web_time::Duration::from_secs(2);

/// How long a non-coordinator waits after the most recent deterministic
/// coordinator message before the lowest remaining survivor may act as
/// coordinator.
///
/// The operation deadline is two seconds
/// ([`COORDINATED_DROP_OPERATION_DEADLINE`]), so this leaves one second for the
/// fallback prepare/report/cut/ready/commit exchange. A reachable coordinator's
/// prepare or report normally arrives within one RTT and refreshes the window;
/// the grace only releases a coordinator that has been silent for a full
/// second, whether it was never heard or disappeared after speaking. It never
/// bypasses quorum, and a later coordinator message still fails closed on a
/// conflicting cut.
pub(crate) const COORDINATED_DROP_FALLBACK_GRACE: web_time::Duration =
    web_time::Duration::from_secs(1);

/// Per-poll budget for journal entries learned from other participants,
/// measured in broadcast messages times the participant count. Local phase
/// artifacts are still queued on every poll; this bound prevents one session
/// from amplifying the whole journal to every endpoint each poll (issue #543).
///
/// The budget is divided by the participant count, so a small roster with a
/// short journal still relays everything while the maximum documented N=16
/// membership relays at most eight entries per poll, covering a 40-entry
/// journal about every five polls without changing small-scale liveness.
pub(crate) const COORDINATED_DROP_RELAY_BUDGET: usize = 128;

/// One participant's announcement that it can currently serve a drop backfill.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) struct DonorAnnouncement {
    pub(crate) start_frame: Frame,
    /// Digest of every target input at the operation's certified cut, computed
    /// from the donor's current retained history.
    pub(crate) cut_digest: u64,
}

/// Canonical chunk layout for one coordinated-drop backfill range.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) struct CoordinatedDropBackfillPlan {
    pub(crate) input_width: usize,
    pub(crate) frame_width: usize,
    pub(crate) frames_per_chunk: usize,
    pub(crate) frame_count: usize,
    pub(crate) chunk_count: u16,
}

/// A prepare this endpoint rejected as superseded by its active operation.
///
/// The rejection is retained so retransmitted reports for the losing operation
/// are answered with a fresh `Superseded` abort. Aborts are best-effort; without
/// this journal the original rejecter stops retransmitting as soon as the losing
/// sender observes its abort, and a participant that missed it can only time out
/// and fail closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RejectedDropOperation {
    pub(crate) operation: DropOperationId,
    pub(crate) targets: Vec<DropTarget>,
}

/// A prepare held until the active committed certificate clears.
///
/// The original admission source is retained with the prepare so re-admission
/// after the deferred phase still validates the same authority. Recomputing the
/// source as the coordinator at dequeue time would let an intermediate
/// participant admit a prepare the coordinator never forwarded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DeferredDropPrepare {
    pub(crate) prepare: DropPrepare,
    pub(crate) source: Option<u16>,
}

/// One unseen committed certificate awaiting corroboration from another
/// endpoint. A certificate carries no participant set or signature, so the
/// only evidence an uninvolved receiver can check is agreement from more than
/// one endpoint; a single peer must not be able to halt a live session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UnseenCommitEvidence {
    pub(crate) commit: DropCommit,
    pub(crate) sources: BTreeSet<u16>,
}

/// One exact terminal operation identity retained for a target handle.
///
/// Sequences are generation-local per target set and a lower sequence can
/// still be a live higher-priority attempt, so only an exact identity match is
/// treated as a replay. The coordinator generation participates so a rejoined
/// coordinator is not blocked by its predecessor's terminal history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TerminalTargetWatermark {
    pub(crate) target_set_digest: u64,
    pub(crate) participant_set_digest: u64,
    pub(crate) coordinator_generation: u16,
    pub(crate) generation: u16,
    pub(crate) sequence: u32,
    pub(crate) terminal_epoch: u32,
}

/// One authority-generation-scoped, monotone terminal-attempt epoch for a
/// canonical target handle set.
///
/// The epoch is an unbounded-safe replay guard: `next` is the only epoch the
/// authority will accept for this handle set and generation. Admission
/// consumes it and advances it, so an operation from an older epoch can never
/// reopen an attempt even after the bounded exact-identity window has evicted
/// it (issue #516).
///
/// Epochs are scoped to the operation's named coordinator identity. A new
/// coordinator generation, or a coordinator change after a removal, starts a
/// fresh epoch space; the older generation's artifacts are rejected by the
/// per-prepare coordinator-generation fence. Target-generation changes carry
/// `next` forward for the same handle set, so a reactivated slot cannot reuse
/// an old epoch. The state machine lives in [`TerminalEpochTable`].
#[derive(Debug)]
pub(crate) struct CoordinatedDropState<A> {
    pub(crate) active: Option<CoordinatedDropAttempt<A>>,
    pub(crate) queued: std::collections::BTreeSet<PlayerHandle>,
    /// Queued handles whose request came from the automatic timeout path.
    /// Explicit `remove_player` requests in the same queue must not be gated
    /// by the automatic survivor-majority pre-check.
    pub(crate) queued_automatic: std::collections::BTreeSet<PlayerHandle>,
    /// Handles this peer itself asked to remove: through `remove_player`, its
    /// own disconnect verdict on the endpoint (a silence timeout, a send-queue
    /// overflow or a goodbye), or a queued intent it started. A superseded or
    /// rebased attempt is re-queued here only for one of these, or for a
    /// target this peer has its own evidence against (#1125). The value says
    /// whether the request is automatic, so that a re-queued one keeps its
    /// survivor-majority check (#1221). Bounded by `num_players`; a reopened
    /// or reactivated slot leaves.
    pub(crate) local_requests: BTreeMap<PlayerHandle, bool>,
    pub(crate) deferred_prepares: VecDeque<DeferredDropPrepare>,
    /// At most one non-coordinator prepare waiting for the failover grace.
    pub(crate) fallback_prepare: Option<FallbackDropPrepare>,
    /// Most recent time each deterministic-coordinator operation was heard.
    /// A coordinator report may arrive before its prepare, and a coordinator
    /// that speaks once and then disappears must still release the fallback
    /// after a full silence window. Bounded by `num_players`.
    pub(crate) coordinator_heard_operations: VecDeque<(DropOperationId, web_time::Instant)>,
    pub(crate) committed: BTreeMap<PlayerHandle, CoordinatedDropFence>,
    /// Canonical connected-era generation retained after a dropped slot
    /// successfully rejoins. Unlike spectator epochs, this advances exactly
    /// once per committed drop and once per committed reactivation.
    pub(crate) membership_generations: BTreeMap<PlayerHandle, u16>,
    /// Slots certified dropped in the current era that have not reactivated.
    /// Bounded by `num_players`. A fresh hot-join snapshot imports this set so
    /// its membership epoch matches the existing survivors' (a locally
    /// observed disconnect status is not authoritative membership).
    pub(crate) certified_dropped: std::collections::BTreeSet<PlayerHandle>,
    pub(crate) closed: VecDeque<DropOperationId>,
    /// Exact terminal operation identities per target handle.
    ///
    /// A target's history survives operations for other targets. The exact
    /// identity includes the coordinator generation and sequence, so a rejoined
    /// coordinator and a concurrent lower sequence are not blocked. Bounded by
    /// two entries per player per handle. This is a secondary fast-path guard:
    /// the authority-scoped terminal-epoch map below is the unbounded-safe
    /// replay boundary (issue #516).
    pub(crate) terminal_targets: BTreeMap<u16, VecDeque<TerminalTargetWatermark>>,
    /// Authority-scoped monotone terminal-attempt epochs, keyed by the
    /// canonical target handle set plus the coordinator generation. At most two
    /// acceptable generations per remote endpoint, so the map is bounded by
    /// twice the roster (`alloc-bound` at insertion).
    pub(crate) terminal_epochs: TerminalEpochTable,
    /// The removal of the last attempt, without its number, and when the first attempt at it began.
    pub(crate) first_try: Option<((u16, u16, u64, u64), web_time::Instant)>,
    /// Recently rejected superseded prepares, bounded to one per player.
    pub(crate) rejected: VecDeque<RejectedDropOperation>,
    /// Targets of an uncertified attempt that a failed-closed session abandoned.
    /// Their ordinary disconnect gossip stays shielded (no legacy
    /// `PeerDropped` without a certificate); bounded by `num_players`.
    pub(crate) halted_targets: std::collections::BTreeSet<PlayerHandle>,
    /// Certified removals still being delivered to their (possibly live) target
    /// endpoint. Bounded by `num_players`: only applied commits insert here and
    /// a committed target set contains at most one entry per player.
    pub(crate) retiring: BTreeMap<PlayerHandle, PendingTargetCommit<A>>,
    /// Unseen certificates seen from one endpoint and awaiting corroboration
    /// from another. Bounded by `num_players`.
    pub(crate) unseen_commits: VecDeque<UnseenCommitEvidence>,
    /// Highest cut already applied for one (coordinator, coordinator
    /// generation, target-set digest, participant-set digest) identity.
    /// Retained after the operation leaves the bounded closed journal so a
    /// delayed duplicate cannot be mistaken for a new removal certificate.
    /// Bounded by `num_players`.
    pub(crate) closed_commit_cuts: VecDeque<((u16, u16, u64, u64), Frame)>,
    /// Most recent applied certificates. A participant that missed the commit
    /// burst retries its Ready report after the active attempt is gone; a
    /// closed participant answers that retry with the stored certificate so
    /// quorum completion cannot strand the last witness. Bounded by
    /// `num_players`.
    pub(crate) closed_commits: VecDeque<ClosedCommit>,
    /// For each player: the first of its inputs that came from another survivor, not from the player
    /// itself. Bounded by the player count.
    pub(crate) handed_over: BTreeMap<PlayerHandle, Frame>,
    /// Rotating cursor for bounded relay of journal entries a peer owns.
    /// Local phase artifacts are retransmitted every poll; entries learned
    /// from other participants are relayed in bounded slices so one poll
    /// cannot amplify the whole journal to every endpoint (issue #543).
    pub(crate) journal_cursor: usize,
    /// The latest silent-participant extension granted to the active
    /// operation, as an absolute instant (see [`Self::latch_deadline`]). Keyed
    /// by operation so a later attempt starts from its own computation. One
    /// entry, so O(1).
    pub(crate) deadline_latch: Option<(DropOperationId, web_time::Instant)>,
}

impl<A> Default for CoordinatedDropState<A> {
    fn default() -> Self {
        Self {
            active: None,
            queued: std::collections::BTreeSet::new(),
            queued_automatic: std::collections::BTreeSet::new(),
            local_requests: BTreeMap::new(),
            deferred_prepares: VecDeque::new(),
            fallback_prepare: None,
            coordinator_heard_operations: VecDeque::new(),
            committed: BTreeMap::new(),
            membership_generations: BTreeMap::new(),
            certified_dropped: std::collections::BTreeSet::new(),
            closed: VecDeque::new(),
            terminal_targets: BTreeMap::new(),
            terminal_epochs: TerminalEpochTable::default(),
            first_try: None,
            rejected: VecDeque::new(),
            halted_targets: std::collections::BTreeSet::new(),
            retiring: BTreeMap::new(),
            unseen_commits: VecDeque::new(),
            closed_commit_cuts: VecDeque::new(),
            closed_commits: VecDeque::new(),
            handed_over: BTreeMap::new(),
            journal_cursor: 0,
            deadline_latch: None,
        }
    }
}

impl<A> CoordinatedDropState<A> {
    /// The receipts that this session reported for the removal in progress. The cut comes from the
    /// receipts that the survivors reported.
    pub(crate) fn promised_receipts(&self) -> &[DropReceipt] {
        self.active
            .as_ref()
            .filter(|attempt| attempt.phase != CoordinatedDropPhase::Committed)
            .and_then(|attempt| attempt.reports.get(&attempt.local_participant))
            .map_or(&[], |report| report.receipts.as_slice())
    }

    /// Returns `operation`'s deadline, measured from `started_at`: `computed`,
    /// raised to the latest silent-participant extension already granted.
    ///
    /// The extension (#984) is recomputed every poll and shrinks when the
    /// participant is heard again, reaches its verdict, or another quorum
    /// member hiccups. Without the latch the deadline could fall below the
    /// elapsed time mid-wait and fail the majority closed at once.
    ///
    /// Only an extension beyond [`COORDINATED_DROP_OPERATION_DEADLINE`] is
    /// latched, and as an absolute instant. A fallback admission that moves
    /// `started_at` earlier therefore still pulls the base two-second deadline
    /// back to the first copy of the prepare, as before, but cannot shorten an
    /// extension that was already granted. The latched instant is bounded by
    /// the extension's cap from the start it was computed against.
    pub(crate) fn latch_deadline(
        &mut self,
        operation: DropOperationId,
        started_at: web_time::Instant,
        computed: web_time::Duration,
    ) -> web_time::Duration {
        if computed > COORDINATED_DROP_OPERATION_DEADLINE {
            if let Some(granted) = started_at.checked_add(computed) {
                let latest = match self.deadline_latch {
                    Some((latched_operation, latched)) if latched_operation == operation => {
                        latched.max(granted)
                    },
                    _ => granted,
                };
                self.deadline_latch = Some((operation, latest));
            }
        }
        match self.deadline_latch {
            Some((latched_operation, latched)) if latched_operation == operation => {
                computed.max(latched.saturating_duration_since(started_at))
            },
            _ => computed,
        }
    }
}
impl<A> CoordinatedDropAttempt<A> {
    /// The participant that owns cut selection for this attempt.
    ///
    /// An adopted acting coordinator replaces the deterministic coordinator
    /// only after its failover grace; otherwise the lowest participant (the
    /// first entry in the canonical participant list) owns the cut.
    pub(crate) fn effective_coordinator(&self) -> Option<u16> {
        effective_coordinator(self.acting_coordinator, self.participants.first().copied())
    }
}

/// Witnesses a removal certificate needs (#980): a strict majority of the
/// PRE-removal membership epoch, the removed voter included.
///
/// An operation removes exactly one voter endpoint (the target set is every
/// handle of one remote endpoint, and the epoch holds one voter per endpoint),
/// so the pre-removal epoch has `participants + 1` voters. Counting the target
/// keeps any two certificates minted from the same epoch intersecting: two
/// disjoint halves of an even split can each hold a majority of the
/// *survivors* (2 of 3 at four players) but never of the epoch (2 of 4), so at
/// most one half can remove the other. A two-member epoch (`participants ==
/// 1`) keeps the documented one-survivor certificate: a strict majority of two
/// would need the departing peer itself.
///
/// The result never exceeds `participants`, so a removal with every survivor
/// reachable can always complete.
pub(crate) const fn removal_certificate_quorum(participants: usize) -> usize {
    if participants <= 1 {
        1
    } else {
        participants.saturating_add(1) / 2 + 1
    }
}

/// The deterministic acting coordinator after the coordinator's failover
/// grace: the lowest remaining participant.
///
/// `participants` is the canonical ascending list agreed for the operation, so
/// entry one is the first survivor after the coordinator. The fallback is
/// deliberately distinct from the deterministic coordinator: an alive
/// coordinator keeps priority until it has been silent for the whole grace.
pub(crate) fn fallback_coordinator(participants: &[u16]) -> Option<u16> {
    participants.get(1).copied()
}

/// Which participant owns cut selection, given the adopted acting coordinator
/// (if any) and the deterministic coordinator (if any).
///
/// The acting fallback wins because its adoption already required the
/// deterministic coordinator to be silent for the full grace. Keeping this a
/// pure two-option kernel lets the precedence be machine-checked.
pub(crate) const fn effective_coordinator(
    acting: Option<u16>,
    deterministic: Option<u16>,
) -> Option<u16> {
    match acting {
        Some(coordinator) => Some(coordinator),
        None => deterministic,
    }
}

/// Adds `entry`, and forgets the oldest one if there are more than `most`.
pub(crate) fn remember<E>(journal: &mut VecDeque<E>, entry: E, most: usize) {
    // alloc-bound: `most` + 1, because every entry comes through here.
    journal.push_back(entry);
    if journal.len() > most {
        journal.pop_front();
    }
}

/// Drops the buffered chunks and grid locks for an attempt so a new (or
/// lower-handle) donor's grid can be accepted.
///
/// Installed values remain and are still subject to the normal overlap
/// validation; only the uninstalled grid identity is cleared.
pub(crate) fn reset_backfill_grid<A>(active: &mut CoordinatedDropAttempt<A>) {
    active.backfill_chunks.clear();
    active.relayed_backfill.clear();
    active.next_backfill_chunk = 0;
    active.expected_backfill_chunks = None;
    active.expected_backfill_start = None;
    active.backfill_grid_source = None;
    active.backfill_donor = None;
    active.trust.grid_at = None;
    active.trust.grid_from.clear();
}

/// Computes the canonical chunk layout for `[start, cut]` across a backfill
/// range of `target_count` fixed-width target inputs.
///
/// Shared by the donor announcement and the chunk sender so both sides agree
/// on the exact chunk count a chunk set must have. `input_width` is the
/// encoded width of one target input; the caller derives it from `Config`.
///
/// Chunks target 1 KiB; a single frame wider than that becomes its own chunk.
/// Every multiplication and addition is checked, and a layout that cannot be
/// represented by the `u16` chunk index fails closed with
/// [`DropAbortReason::ResourceLimit`].
pub(crate) fn backfill_plan(
    input_width: usize,
    target_count: usize,
    start: Frame,
    cut: Frame,
) -> Result<CoordinatedDropBackfillPlan, DropAbortReason> {
    let frame_width = input_width
        .checked_mul(target_count)
        .filter(|width| *width > 0)
        .ok_or(DropAbortReason::ResourceLimit)?;
    const BACKFILL_BYTES_PER_CHUNK: usize = 1_024;
    let frames_per_chunk = (BACKFILL_BYTES_PER_CHUNK / frame_width).max(1);
    let frame_count = usize::try_from(
        start
            .distance_to(cut)
            .ok_or(DropAbortReason::MissingHistory)?,
    )
    .ok()
    .and_then(|distance| distance.checked_add(1))
    .ok_or(DropAbortReason::ResourceLimit)?;
    let chunk_count_usize = frame_count
        .checked_add(frames_per_chunk.saturating_sub(1))
        .map(|value| value / frames_per_chunk)
        .ok_or(DropAbortReason::ResourceLimit)?;
    let chunk_count =
        u16::try_from(chunk_count_usize).map_err(|_error| DropAbortReason::ResourceLimit)?;
    Ok(CoordinatedDropBackfillPlan {
        input_width,
        frame_width,
        frames_per_chunk,
        frame_count,
        chunk_count,
    })
}

#[cfg(test)]
mod tests;

#[cfg(kani)]
mod kani_proofs;
