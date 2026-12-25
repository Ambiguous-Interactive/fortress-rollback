use crate::error::{allocation_failed, FortressError, InternalErrorKind, InvalidRequestKind};
use crate::frame_info::PlayerInput;
#[cfg(feature = "hot-join")]
use crate::metrics::HotJoinMetrics;
use crate::metrics::{PeerMetrics, SessionMetrics};
#[cfg(feature = "hot-join")]
use crate::network::messages::StateSnapshot;
use crate::network::messages::{
    ConnectionStatus, DropAbort, DropAbortReason, DropBackfill, DropCommit, DropOperationId,
    DropPrepare, DropReceipt, DropReport, DropReportStage, DropTarget, Message, MessageBody,
    MessageHeader,
};
use crate::network::network_stats::NetworkStats;
use crate::network::protocol::{DropControlMessage, UdpProtocol};
#[cfg(feature = "trace-validation")]
use crate::network::protocol::{HandshakeTraceEvent, HandshakeTraceOverflow};
use crate::replay::{Replay, ReplayRecorder};
use crate::safe_frame_sub;
use crate::sessions::checksum_basis::ChecksumBasisTracker;
#[cfg(feature = "hot-join")]
use crate::sessions::config::ClockFn;
use crate::sessions::config::{DisconnectBehavior, ProtocolConfig, SaveMode};
use crate::sessions::coordinated_drop::{
    backfill_plan, fallback_coordinator, removal_certificate_quorum, reset_backfill_grid,
    BackfillGridSource, CoordinatedDropAttempt, CoordinatedDropBackfillPlan, CoordinatedDropFence,
    CoordinatedDropPhase, CoordinatedDropState, DeferredDropPrepare, DonorAnnouncement,
    FallbackDropPrepare, PendingTargetCommit, RejectedDropOperation, TerminalTargetWatermark,
    UnseenCommitEvidence, COORDINATED_DROP_COMMIT_RETRY_WINDOW, COORDINATED_DROP_FALLBACK_GRACE,
    COORDINATED_DROP_OPERATION_DEADLINE, COORDINATED_DROP_RELAY_BUDGET,
};
#[cfg(feature = "trace-validation")]
use crate::sessions::coordinated_drop_trace::{
    CoordinatedDropTraceEvent, CoordinatedDropTraceOverflow, CoordinatedDropTraceRecorder,
    CoordinatedDropTraceState, MAX_COORDINATED_DROP_TRACE_EVENTS,
};
use crate::sessions::event_drain::enqueue_event_bounded;
use crate::sessions::player_registry::PlayerRegistry;
use crate::sessions::ready_transcripts::ReadyTranscripts;
use crate::sessions::session_trait::Session;
use crate::sessions::sync_health::SyncHealth;
use crate::sessions::terminal_epoch::{epoch_admission, EpochAdmission, TerminalEpochRecord};
use crate::sync_layer::{SavedStates, SyncLayer};
use crate::telemetry::{
    InvariantChecker, InvariantViolation, SessionTelemetry, ViolationKind, ViolationObserver,
    ViolationSeverity,
};
use crate::DesyncDetection;
use crate::HandleVec;
use crate::{
    network::protocol::Event, Config, EventDrain, FortressEvent, FortressRequest, FortressResult,
    Frame, InvalidFrameReason, NonBlockingSocket, PlayerHandle, PlayerType, RequestVec,
    SessionState,
};
use crate::{report_violation, safe_frame_add};
use smallvec::SmallVec;
use std::collections::BTreeMap;
use std::collections::VecDeque;
use std::convert::TryInto;
use std::fmt;
use std::hash::Hasher;
use std::sync::atomic::{AtomicI32, AtomicU8, Ordering};
use std::sync::Arc;

/// Minimum frames between [`FortressEvent::WaitRecommendation`] events, so they do not flood the
/// event queue: one second at 60 fps.
const RECOMMENDATION_INTERVAL: Frame = Frame::new(60);

/// Smallest wait worth recommending; shorter waits only cause micro-stutter.
const MIN_RECOMMENDATION: u32 = 3;

/// The builder's default event-queue size.
#[cfg(test)]
const DEFAULT_MAX_EVENT_QUEUE_SIZE: usize = 100;

/// Inline capacity of the endpoint list the confirmed-frame fold collects. A mesh with more remote
/// endpoints walks the endpoint map per slot instead, so the fold never allocates.
const FOLD_ENDPOINTS_INLINE: usize = 16;

/// Mismatching confirmed-frame checksums from one peer at which the library logs a one-time
/// trust-downgrade warning (B3 Byzantine hardening).
///
/// Honest peers have identical inputs on confirmed frames, so a mismatch is a permanent divergence.
/// In an untrusted deployment a single one may instead be a malicious or buggy peer's bad checksum;
/// a count this high shows the divergence persists. One divergence counts once per compared frame.
/// The library never ejects the peer: with two endpoints it cannot tell which side is wrong.
/// Applications read the count through [`P2PSession::peer_checksum_mismatch_count`].
pub(crate) const CHECKSUM_MISMATCH_TRUST_DOWNGRADE_THRESHOLD: u32 = 10;

/// The checksum cadence as a [`Frame`] delta. A cadence beyond the frame range means "at the
/// terminal frame" instead of wrapping negative.
fn checksum_interval_frame_delta(interval: u32) -> i32 {
    i32::try_from(interval).unwrap_or(i32::MAX)
}

/// Whether `frame` is on the checksum schedule: a positive multiple of `interval_frames`.
fn is_checksum_schedule_frame(frame: Frame, interval_frames: i32) -> bool {
    interval_frames > 0
        && frame.as_i32() >= interval_frames
        && frame.as_i32().checked_rem(interval_frames) == Some(0)
}

/// The `checksum_cells` index for a scheduled frame: its position on the checksum grid, which
/// `SavedStates::get_cell` reduces modulo the ring length.
fn checksum_cell_slot(frame: Frame, interval_frames: i32) -> Option<Frame> {
    if interval_frames <= 0 {
        return None;
    }
    frame.as_i32().checked_div(interval_frames).map(Frame::new)
}

/// The scheduled frame at which a stalled checksum cursor resumes (#892): the smallest positive
/// multiple of `interval_frames` after `missed` and at or above `current - max_prediction`, the
/// oldest frame the ring can still hold at the next check.
fn checksum_skip_resume_frame(
    missed: Frame,
    current: Frame,
    max_prediction: usize,
    interval_frames: i32,
) -> Frame {
    let interval_frames = interval_frames.max(1);
    let max_prediction = i32::try_from(max_prediction).unwrap_or(i32::MAX);
    let oldest_retained = current.as_i32().saturating_sub(max_prediction).max(0);
    let after_missed = missed.as_i32().max(0).saturating_add(interval_frames);
    let floor = oldest_retained.max(after_missed);
    let next_boundary = floor
        .saturating_add(interval_frames)
        .saturating_sub(1)
        .saturating_div(interval_frames)
        .saturating_mul(interval_frames);
    Frame::new(next_boundary.max(interval_frames))
}

/// The oldest scheduled checksum frame the configured history window retains, computed without
/// narrowing.
fn checksum_history_oldest_frame(frame_to_send: Frame, max_history: usize, interval: u32) -> Frame {
    let non_negative_frame = frame_to_send.as_i32().max(0);
    let non_negative_frame = u32::try_from(non_negative_frame).unwrap_or_default();
    let frame = u128::from(non_negative_frame);
    let retained_intervals = u128::try_from(max_history.saturating_sub(1)).unwrap_or(u128::MAX);
    let history_span = retained_intervals.saturating_mul(u128::from(interval));
    let oldest = frame.saturating_sub(history_span);
    // `oldest <= frame <= i32::MAX`; the fallback only guards a future type change.
    let oldest = i32::try_from(oldest).unwrap_or(i32::MAX);
    Frame::new(oldest)
}

/// Default number of polls a host keeps one hot-join serve open before aborting it (about 10 s at
/// 60 fps). Override with
/// [`SessionBuilder::with_hot_join_serve_timeout_polls`](crate::SessionBuilder::with_hot_join_serve_timeout_polls).
///
/// The host is paused while a serve is open, so this bounds how long an abandoned join can stall
/// it. The slot stays reserved after a timeout, so a joiner can retry in-session. The same budget
/// bounds an N-peer joiner's wait on a buffered attempt
/// ([`BufferedNPeerSnapshot::polls_buffered`]).
#[cfg(feature = "hot-join")]
pub(crate) const DEFAULT_HOT_JOIN_SERVE_TIMEOUT_POLLS: usize = 600;

/// Default maximum encoded hot-join snapshot wire-message size.
#[cfg(feature = "hot-join")]
pub(crate) const DEFAULT_HOT_JOIN_MAX_SNAPSHOT_WIRE_BYTES: usize =
    crate::sessions::hot_join::DEFAULT_HOT_JOIN_MAX_SNAPSHOT_WIRE_BYTES;

/// Default number of polls a joiner re-sends its `StateSnapshotAck` after applying the snapshot, to
/// tolerate ack loss. It stops early once host inputs for frames `>= F` arrive. Override with
/// [`SessionBuilder::with_hot_join_ack_resends`](crate::SessionBuilder::with_hot_join_ack_resends).
#[cfg(feature = "hot-join")]
pub(crate) const DEFAULT_HOT_JOIN_ACK_RESENDS: usize = 30;

/// Polls over which an N-peer coordinator re-sends a concluded serve's outcome to the joiner and
/// every survivor.
///
/// This only paces the proactive burst. Afterwards the coordinator keeps re-sending to each
/// survivor that has not acknowledged it, up to the serve timeout (#1084), and answers each
/// straggler's re-ack. See "Delivering a join's outcome" in `docs/specs/hot-join-lifecycle.md`.
#[cfg(feature = "hot-join")]
pub(crate) const NPEER_JOIN_LIFECYCLE_RESENDS: usize = 10;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum DisconnectEventPolicy {
    Suppress,
    Emit,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum GracefulDropFailurePolicy {
    Abort,
    DisconnectAndHalt,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum RemoteDisconnectNotification {
    Silent,
    UserRequested,
}

// Stable v1 sometimes-state registry order: keep aligned with `diagnostic_sometimes_state_vector`
// and #316. The zero-index bit is spelled literally because shifting by zero in either direction is
// equivalent, which leaves an untestable mutant.
const SOMETIMES_ROLLBACK_AT_PREDICTION_LIMIT: u8 = 0b0000_0001;
const SOMETIMES_LOWER_FLOOR_CONSUMED: u8 = 1 << 1;
const SOMETIMES_CONNECT_STATUS_NUDGE_SENT: u8 = 1 << 2;
const SOMETIMES_SPARSE_EARLIER_CHECKPOINT_SELECTED: u8 = 1 << 3;
const SOMETIMES_INPUT_RING_WITHIN_ONE_SLOT: u8 = 1 << 4;
// Not in the v1 vector: `diagnostic_input_ring_physical_capacity_seen` reports it (#894).
const SOMETIMES_INPUT_RING_PHYSICAL_CAPACITY: u8 = 1 << 5;

const fn completed_rollback_at_prediction_limit(depth: usize, max_prediction: usize) -> bool {
    max_prediction != 0 && depth == max_prediction
}

/// Number of journal messages the unbounded relay would queue for one poll: the branch boundary for
/// [`COORDINATED_DROP_RELAY_BUDGET`].
///
/// The phase terms are the local artifacts that path also queues: the coordinator's cut
/// announcement, the local `Ready`, and the commit pair. A separate function so each term is
/// testable without a 16-player fixture.
#[must_use]
fn coordinated_drop_full_journal_count(
    phase: CoordinatedDropPhase,
    is_coordinator: bool,
    cut_is_some: bool,
    inventory_reports: usize,
    ready_reports: usize,
    relayed_backfills: usize,
) -> usize {
    inventory_reports
        .saturating_add(ready_reports)
        .saturating_add(relayed_backfills)
        .saturating_add(usize::from(
            phase == CoordinatedDropPhase::Backfill && is_coordinator && cut_is_some,
        ))
        .saturating_add(usize::from(phase == CoordinatedDropPhase::Ready))
        .saturating_add(usize::from(phase == CoordinatedDropPhase::Committed) * 2)
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
struct RemoteSlotConfirmedBoundObservation {
    bound: Option<Frame>,
    lower_floor_consumed: bool,
}

/// Largest first epoch a fresh acting fallback may adopt from a retained candidate.
///
/// A fallback that hot-joined later has no epoch state for the coordinator, so it must adopt the
/// candidate's instead of requiring equality with its own empty map. The bound stops one hostile
/// peer from fencing the target set for the whole session.
#[cfg(test)]
const COORDINATED_DROP_MAX_ADOPTED_EPOCH: u32 = crate::sessions::terminal_epoch::MAX_ADOPTED_EPOCH;

/// Receiver-side evidence for deterministic hostile-gossip integration tests.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostileGossipDiagnostic {
    pub endpoint_running: bool,
    pub status_disconnected: bool,
    pub status_frame: Frame,
    pub relay_topology: bool,
    pub round_floor: Frame,
    pub round_fresh: bool,
    pub request_seq: u32,
    pub reply_seq: u32,
    pub prune_seq: u32,
    pub effective_reported_frame: Frame,
    pub target_confirmed_bound: Option<Frame>,
}

/// A [`P2PSession`] provides all functionality to connect to remote clients in a peer-to-peer fashion, exchange inputs and handle the gamestate by saving, loading and advancing.
///
/// This type implements the [`Session`] trait, enabling it to be used in generic
/// code that works with any session type.
///
/// [`Session`]: crate::Session
pub struct P2PSession<T>
where
    T: Config,
{
    num_players: usize,
    /// The most frames the session rolls back; every older game state is final.
    max_prediction: usize,
    sync_layer: SyncLayer<T>,
    save_mode: SaveMode,

    /// The first frame a peer's disconnect requires re-simulating, or `Frame::NULL`.
    disconnect_frame: Frame,

    state: SessionState,

    socket: Box<dyn NonBlockingSocket<T::Address>>,
    player_reg: PlayerRegistry<T>,
    /// Per player slot: connection status and the last received input frame.
    local_connect_status: Vec<ConnectionStatus>,

    /// The next confirmed frame to send to the spectators.
    next_spectator_frame: Frame,
    /// Per player slot, the hot-join reopens the spectator stream has not yet forwarded, in
    /// activation order (#1097). Each entry holds at most `SPECTATOR_REOPEN_HISTORY` reopens
    /// inline.
    #[cfg(feature = "hot-join")]
    spectator_reopens: Vec<spectator_status::SpectatorReopens>,
    /// Scratch: the connect status of the frame being forwarded to spectators, one entry per
    /// player.
    #[cfg(feature = "hot-join")]
    spectator_frame_status: Vec<ConnectionStatus>,
    /// The earliest frame at which the next [`FortressEvent::WaitRecommendation`] may be sent.
    next_recommended_sleep: Frame,
    /// Our estimated lead, in frames, over the remote clients.
    frames_ahead: i32,

    event_queue: VecDeque<FortressEvent<T>>,
    /// Endpoint events staged for one poll. Kept across polls to reuse its capacity.
    pending_events: VecDeque<(Event<T>, Arc<[PlayerHandle]>, T::Address)>,
    /// The confirmed-frame fold this poll computed for the gossip-liveness nudge, which
    /// [`advance_frame`](Self::advance_frame) reuses. Endpoint events and disconnect propagation
    /// clear it, so a cached value always equals a fresh fold.
    confirmed_frame_cache: Option<Frame>,
    /// Whether the last [`drive_floor_round`](Self::drive_floor_round) found the relay gate
    /// engaged. When it next finds the gate off, it resets every relay's floor freshness once, so a
    /// later re-engage without a prune waits for a fresh round (#995).
    floor_round_gate_engaged: bool,
    /// Counts confirmed-frame mesh folds.
    #[cfg(test)]
    confirmed_frame_folds: std::sync::atomic::AtomicU64,
    /// The last relay-gate evaluation: 0 for none, 1 off, 2 on.
    #[cfg(test)]
    last_relay_topology: std::sync::atomic::AtomicU8,
    /// Makes the fold walk the endpoint map per slot, so a test can compare the two paths.
    #[cfg(test)]
    confirmed_frame_map_walk: std::sync::atomic::AtomicBool,
    /// Counts folds that read the collected endpoint list.
    #[cfg(test)]
    confirmed_frame_inline_folds: std::sync::atomic::AtomicU64,
    /// Counts disconnect-fold entries that passed the healthy early-out.
    #[cfg(test)]
    disconnect_fold_runs: std::sync::atomic::AtomicU64,
    /// Makes the disconnect fold skip its settled fast path, for a differential test (#986).
    #[cfg(test)]
    force_full_disconnect_fold: bool,
    /// Counts `slot_round_incomplete` endpoint walks that passed the relay-topology gate (#986).
    #[cfg(test)]
    slot_round_walks: std::sync::atomic::AtomicU64,
    /// Local inputs for the next frame, indexed by player handle.
    local_inputs: Vec<Option<PlayerInput<T::Input>>>,
    /// Scratch: one frame of inputs, encoded once and shared by every endpoint that sends it
    /// (#893).
    shared_input_bytes: Vec<u8>,

    desync_detection: DesyncDetection,
    /// Our own checksums by frame, compared against each peer's reports.
    local_checksum_history: BTreeMap<Frame, u128>,
    /// Scratch: the pending reports one endpoint's checksum comparison has finished with.
    /// Session-owned to reuse its capacity (#1095). `ProtocolConfig::max_checksum_history` bounds
    /// it.
    checksum_removal_scratch: Vec<Frame>,
    /// Checksum-only save cells, present when desync detection runs with `SaveMode::Sparse` (#892)
    /// or in lockstep (#905), where a scheduled checksum frame would otherwise go unsaved.
    ///
    /// Every simulation pass through a scheduled frame writes its cell (`push_checksum_cell_save`).
    /// Rollback never loads these cells, so a state saved while still predicted cannot become a
    /// Sparse anchor. They are indexed per scheduled frame (`checksum_cell_slot`), so the ring
    /// holds only the `max_prediction / interval + 2` frames the cursor can still read.
    checksum_cells: Option<SavedStates<T::State>>,
    /// Which history each checksum describes: per-frame tokens, per-slot freeze boundaries, and the
    /// adopted hot-join base and floor.
    checksum_basis: ChecksumBasisTracker,
    last_sent_checksum_frame: Frame,
    violation_observer: Option<Arc<dyn ViolationObserver>>,
    telemetry: Option<Arc<dyn SessionTelemetry>>,
    protocol_config: ProtocolConfig,
    /// Hard event-queue bound; an overflow discards routine events first.
    max_event_queue_size: usize,
    recording: Option<ReplayRecorder<T::Input>>,
    last_recorded_frame: Frame,
    /// The highest confirmed frame an advance has offered the replay recorder.
    ///
    /// An advance records only frames it has already simulated (#895), so frames up to this bound
    /// may still be pending; the replay exports record those, and never anything past it.
    replay_confirmed_bound: Frame,
    /// Lowest frame whose recorded replay checksum may predate a rollback correction.
    ///
    /// An advance records confirmed inputs before the application executes that call's correction,
    /// so their saved-state cells still hold speculative checksums. The next call, or a replay
    /// export, re-reads the range.
    pending_replay_checksum_refresh: Option<Frame>,
    disconnect_behavior: DisconnectBehavior,
    /// Permanent confirmation ceiling, latched when the session fails closed. Dropped slots leave
    /// the ordinary fold, and without this their speculative default inputs would become confirmed
    /// history.
    halt_confirmed_ceiling: Option<Frame>,
    /// Last frame this halted session can vouch for when it lost a correction that does not show as
    /// a pending rollback (#1138): the load target of a rollback an error dropped, a dead slot's
    /// freeze below a joiner's snapshot, or a removal cut it could not apply. Read it through
    /// [`halted_final_frame`](Self::halted_final_frame). It caps only what the application is told.
    halt_final_frame: Option<Frame>,
    /// Greatest bound [`confirmed_frame_fold`](Self::confirmed_frame_fold) has ever returned,
    /// before the 2-peer hot-join cap (#1046), so never below what the application has seen.
    ///
    /// The graceful-drop barrier (D14) reports this value because the fold itself may dip.
    /// Recording internal calls too can only raise the cut. Atomic so the public accessor stays
    /// `&self` and the session keeps its `Send`/`Sync` auto-traits.
    exposed_confirmed_high_water: AtomicI32,
    /// Observation-only bits for the stable v1 sometimes-state registry. Monotonic, so the final
    /// value does not depend on the order of the relaxed ORs.
    sometimes_state_seen: AtomicU8,
    /// The graceful-drop barrier (D14).
    coordinated_drop: CoordinatedDropState<T::Address>,
    /// Opt-in coordinated-drop trace recorder. Boxed so the feature does not grow every session.
    #[cfg(feature = "trace-validation")]
    coordinated_drop_trace: Option<Box<CoordinatedDropTraceRecorder>>,
    /// Accepted donor announcements from participants that could donate only after their inventory
    /// report. Diagnostic only.
    coordinated_drop_donor_announcements: u64,
    /// Backfill chunks installed from an announced grid. Diagnostic only.
    coordinated_drop_announced_backfill_chunks: u64,
    /// All installed backfill chunks. Diagnostic only.
    coordinated_drop_backfill_chunks: u64,

    metrics: SessionMetrics,
    /// Whether the event queue has already warned about an overflow since the last
    /// [`events`](P2PSession::events) drain. `metrics` counts every discard.
    event_discard_warned: bool,
    /// Whether this session has already warned about a scheduled checksum frame saved without a
    /// checksum. `metrics` counts every such frame.
    checksumless_save_warned: bool,
    /// Whether this session has already warned about an unknown source address. `metrics` counts
    /// every such packet.
    unknown_source_warned: bool,

    #[cfg(feature = "hot-join")]
    hot_join: HotJoinState<T>,

    #[cfg(feature = "hot-join")]
    hot_join_timing: HotJoinTiming,
}

/// Joiner-side handshake timing on the injectable protocol clock, behind
/// [`P2PSession::hot_join_metrics`].
#[cfg(feature = "hot-join")]
#[derive(Debug, Default, Clone, Copy)]
struct HotJoinTiming {
    /// When the joiner session was built. `None` on a session that did not hot-join.
    join_started_at: Option<web_time::Instant>,
    /// When the joiner first reached `Running`.
    became_running_at: Option<web_time::Instant>,
    /// `poll_remote_clients` calls made while still `HotJoining`.
    polls_while_joining: u64,
}

/// The current instant on the injected protocol clock, or on the platform's monotonic clock when
/// none is configured: the same rule the protocol endpoints use.
#[cfg(feature = "hot-join")]
fn clock_now(clock: Option<&ClockFn>) -> web_time::Instant {
    crate::clock_lease::now(clock)
}

/// Per-session hot-join state, grouped so a build without the feature carries none of it.
#[cfg(feature = "hot-join")]
struct HotJoinState<T>
where
    T: Config,
{
    /// Slots waiting for a joiner. The host treats each as frozen and disconnected, and
    /// [`check_initial_sync`](P2PSession::check_initial_sync) skips its endpoint, so the host
    /// reaches `Running` without it.
    ///
    /// On the serving host a handle stays here while its serve is open and leaves only when the
    /// join completes. A survivor removes it at the reopen and restores it on an abort. Besides
    /// [`add_reserved_player`](crate::SessionBuilder::add_reserved_player), slots are added when a
    /// serving host drops a peer cleanly
    /// ([`rearm_dropped_slot_for_rejoin`](P2PSession::rearm_dropped_slot_for_rejoin)), when a
    /// survivor accepts a slot's reactivation, and when an N-peer joiner applies a snapshot
    /// carrying dead slots.
    reserved_slots: std::collections::BTreeSet<PlayerHandle>,
    /// Whether this session serves hot-joins.
    accept_hot_join: bool,
    /// Open 2-peer serves, by the handle being filled. The slot stays frozen until the joiner's ack
    /// arrives, and the host is paused while any serve is open (see
    /// [`advance_frame`](P2PSession::advance_frame)).
    joining: BTreeMap<PlayerHandle, JoinServe<T>>,
    /// Present only on a joiner
    /// ([`SessionBuilder::start_hot_join_session`](crate::SessionBuilder::start_hot_join_session)).
    joiner: Option<JoinerState<T>>,
    /// Serve timeout in polls. The builder guarantees `>= 2`.
    serve_timeout_polls: usize,
    /// Largest encoded `StateSnapshot` message the host will serve.
    max_snapshot_wire_bytes: usize,
    /// Joiner-side ack-resend budget in polls. With 0 the joiner acks exactly once.
    ack_resends: usize,
    /// The one N-peer serve this coordinator has open; a mesh runs one join at a time. The
    /// coordinator is paused while it is `Some`, but rollback repair still runs
    /// ([`advance_frame`](P2PSession::advance_frame)).
    npeer: Option<NPeerServe<T>>,
    /// Whether [`poll_npeer_host_serve`](P2PSession::poll_npeer_host_serve) is running. It takes
    /// the serve out of [`Self::npeer`], so this keeps it visible to
    /// [`Self::reactivation_in_flight`] (#995).
    serve_polling: bool,
    /// Delivers the last N-peer serve's outcome after the serve is gone, so delivery tolerates
    /// loss.
    npeer_post: Option<NPeerPostServe<T>>,
    /// The last concluded N-peer serve of each joiner address, for a joiner that still waits for
    /// its outcome after the next serve replaced [`Self::npeer_post`] (#1148).
    npeer_outcomes: BTreeMap<T::Address, NPeerOutcome>,
    /// After a commit or an abort, a new N-peer serve opens only once the last saved frame passes
    /// this value (R3). Every attempt's `(handle, F)` pair is then unique, so stale lifecycle
    /// messages are recognizable. `Frame::NULL` means no guard.
    npeer_next_serve_min_frame: Frame,
    /// Survivor side of the mesh's single in-flight join, driven by
    /// [`poll_npeer_survivor`](P2PSession::poll_npeer_survivor) on every hot-join build.
    pending_reactivation: Option<PendingReactivation<T>>,
    /// Survivor side: per handle, the highest activation frame whose attempt this session closed.
    ///
    /// A directive at or below it is a straggler of a closed attempt and is rejected. Its lifecycle
    /// messages may no longer exist anywhere, so accepting it could leave the slot reopened for
    /// good. This never rejects a genuine attempt, because activation frames strictly increase
    /// across a coordinator's attempts (R3).
    npeer_closed_attempt_frames: BTreeMap<PlayerHandle, Frame>,
    /// Survivor side: per slot and sender, the highest `JoinAborted` frame that matched nothing
    /// pending here. A directive from that sender at or below it was reordered behind its own
    /// abort, which this survivor already acked (#1090). Keyed by sender, so a peer can only close
    /// its own attempts.
    ///
    /// Left out of `carries_orchestration_state`: it never changes connect status, so one stray
    /// abort must not cost a plain survivor its poll-time confirmed-frame fold.
    npeer_unmatched_aborts: BTreeMap<(PlayerHandle, T::Address), Frame>,
    /// Per-handle serve-retry backoff, cleared by a successful join. It grows with consecutive
    /// timeouts, so a peer that never completes the handshake cannot keep the host paused most of
    /// the time.
    serve_retry: BTreeMap<PlayerHandle, ServeRetry>,
}

#[cfg(feature = "hot-join")]
impl<T: Config> Default for HotJoinState<T> {
    fn default() -> Self {
        Self {
            reserved_slots: std::collections::BTreeSet::new(),
            accept_hot_join: false,
            joining: BTreeMap::new(),
            joiner: None,
            serve_timeout_polls: DEFAULT_HOT_JOIN_SERVE_TIMEOUT_POLLS,
            max_snapshot_wire_bytes: DEFAULT_HOT_JOIN_MAX_SNAPSHOT_WIRE_BYTES,
            ack_resends: DEFAULT_HOT_JOIN_ACK_RESENDS,
            npeer: None,
            serve_polling: false,
            npeer_post: None,
            npeer_outcomes: BTreeMap::new(),
            npeer_next_serve_min_frame: Frame::NULL,
            pending_reactivation: None,
            npeer_closed_attempt_frames: BTreeMap::new(),
            npeer_unmatched_aborts: BTreeMap::new(),
            serve_retry: BTreeMap::new(),
        }
    }
}

/// One open 2-peer serve.
///
/// The snapshot is captured once and re-sent every poll until the joiner acks. The host is paused
/// meanwhile, so `frame` stays in the prediction window.
#[cfg(feature = "hot-join")]
struct JoinServe<T>
where
    T: Config,
{
    addr: T::Address,
    /// The activation frame `F`, at which the snapshot was captured. Only an ack for exactly this
    /// frame completes the join.
    frame: Frame,
    snapshot: StateSnapshot,
    polls_since_serve: usize,
}

#[cfg(feature = "hot-join")]
impl<T: Config> HotJoinState<T> {
    /// Whether every handle `endpoint` owns is reserved. Such an endpoint must neither gate the
    /// host's sync transition nor report a sync timeout while it waits for a joiner.
    fn endpoint_is_reserved(&self, endpoint: &UdpProtocol<T>) -> bool {
        if self.reserved_slots.is_empty() {
            return false;
        }
        let handles = endpoint.handles();
        !handles.is_empty()
            && handles
                .iter()
                .all(|handle| self.reserved_slots.contains(handle))
    }

    /// Whether any handle `endpoint` owns is still in a timed-out serve's retry backoff.
    ///
    /// The session withholds simulation inputs from it for that window: the abandoned joiner cannot
    /// consume them, and they would fill `pending_output` before the retry can open.
    fn endpoint_is_in_serve_backoff(&self, endpoint: &UdpProtocol<T>, saved_frame: Frame) -> bool {
        endpoint
            .handles()
            .iter()
            .any(|handle| !self.serve_retry_allows(*handle, saved_frame))
    }

    /// Whether to withhold inputs, including input-delay gap-fill, from a reserved `endpoint`
    /// (#1057): this session does not serve hot-joins, and it has not started an input stream to
    /// the endpoint.
    ///
    /// The slot's occupant may bind long before the slot reopens, but it does not ack inputs until
    /// then, and the reopen backfills it from its own activation frame. Inputs sent earlier would
    /// only fill `pending_output`, whose overflow re-arms the endpoint and strands the occupant. A
    /// started stream must keep flowing without a gap. See "Withholding inputs from a reserved
    /// endpoint" in `docs/specs/hot-join-lifecycle.md`.
    fn withholds_inputs_from_reserved(&self, endpoint: &UdpProtocol<T>) -> bool {
        !self.accept_hot_join
            && self.endpoint_is_reserved(endpoint)
            && !endpoint.input_stream_started()
    }

    /// Whether a new serve for `handle` may open at `saved_frame`.
    fn serve_retry_allows(&self, handle: PlayerHandle, saved_frame: Frame) -> bool {
        self.serve_retry
            .get(&handle)
            .is_none_or(|retry| saved_frame >= retry.min_saved_frame)
    }

    /// Records a timed-out serve and schedules the next eligible frame.
    ///
    /// The delay doubles per consecutive timeout, from 1 up to 256 frames. It counts frames, not
    /// polls, because the host advances only while unpaused: each aborted pause is repaid with solo
    /// progress.
    fn record_serve_timeout(&mut self, handle: PlayerHandle, served_frame: Frame) {
        let retry = self.serve_retry.entry(handle).or_insert(ServeRetry {
            consecutive_timeouts: 0,
            min_saved_frame: Frame::NULL,
        });
        retry.consecutive_timeouts = retry.consecutive_timeouts.saturating_add(1);
        let shift = retry.consecutive_timeouts.saturating_sub(1).min(8);
        let backoff_frames = 1_u32 << shift;
        let delta = i32::try_from(backoff_frames).unwrap_or(i32::MAX);
        retry.min_saved_frame =
            safe_frame_add!(served_frame, delta, "hot-join serve retry backoff");
    }

    fn clear_serve_retry(&mut self, handle: PlayerHandle) {
        self.serve_retry.remove(&handle);
    }

    /// Whether a serve or reactivation is in flight. A joiner counts for its session's whole
    /// lifetime.
    ///
    /// These paths can lower, restore or reseed a slot's freeze without a coordinated-drop
    /// certificate, and neither relay-disengage model covers them, so the relay gate stays engaged
    /// meanwhile (#995).
    pub(super) fn reactivation_in_flight(&self) -> bool {
        self.joiner.is_some()
            || !self.joining.is_empty()
            || self.npeer.is_some()
            || self.serve_polling
            || self.pending_reactivation.is_some()
    }

    /// R3: the next N-peer serve must pick a snapshot frame strictly later than `snapshot_frame`.
    fn require_next_npeer_serve_past(&mut self, snapshot_frame: Frame) {
        self.npeer_next_serve_min_frame =
            std::cmp::max(self.npeer_next_serve_min_frame, snapshot_frame);
    }

    /// Whether this session carries hot-join state that can change connect status outside the event
    /// pass, so [`poll_hot_join`](P2PSession::poll_hot_join) must drop the confirmed-frame cache.
    fn carries_orchestration_state(&self) -> bool {
        !self.reserved_slots.is_empty()
            || self.accept_hot_join
            || self.joiner.is_some()
            || !self.joining.is_empty()
            || self.npeer.is_some()
            || self.npeer_post.is_some()
            || self.pending_reactivation.is_some()
            || !self.npeer_closed_attempt_frames.is_empty()
            || !self.serve_retry.is_empty()
    }
}

#[cfg(feature = "hot-join")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ServeRetry {
    consecutive_timeouts: u32,
    /// Earliest saved frame at which a new serve may open.
    min_saved_frame: Frame,
}

/// The coordinator's open **N-peer** serve.
///
/// Unlike [`JoinServe`], the snapshot is not captured when the serve opens: the saved state at `S`
/// may still embed predicted survivor inputs. The coordinator pauses, which fixes `S` and `F`, and
/// captures once its confirmed frame reaches `S` with no misprediction pending. Survivors receive
/// `ReactivateSlot{h, F}` from the first poll. See "Wait-then-capture gate and its liveness limit"
/// in `docs/specs/hot-join-lifecycle.md`.
#[cfg(feature = "hot-join")]
struct NPeerServe<T>
where
    T: Config,
{
    handle: PlayerHandle,
    joiner_addr: T::Address,
    /// `S`: the coordinator's last-sent (and last-saved) frame when the serve opened.
    snapshot_frame: Frame,
    /// `F = S + 1`, the mesh-wide activation frame.
    activation_frame: Frame,
    /// `None` until the wait-then-capture gate passes; then re-sent to the joiner every poll.
    snapshot: Option<StateSnapshot>,
    joiner_acked: bool,
    /// Running, non-reserved remotes other than the joiner when the serve opened. Fixed for the
    /// attempt.
    survivors: std::collections::BTreeSet<T::Address>,
    /// Survivors that have not acked `ReactivateSlot{h, F}`. One that drops mid-join is removed,
    /// and the join continues.
    pending_acks: std::collections::BTreeSet<T::Address>,
    polls_since_serve: usize,
}

/// How the last N-peer serve for one joiner address ended.
#[cfg(feature = "hot-join")]
#[derive(Clone, Copy, Debug)]
struct NPeerOutcome {
    /// `true` = `JoinCommitted`, `false` = `JoinAborted`.
    committed: bool,
    handle: PlayerHandle,
    /// The activation frame `F` of the attempt.
    frame: Frame,
    /// `S = F - 1`, which the joiner acks.
    snapshot_frame: Frame,
}

/// Delivers the outcome of the last concluded N-peer serve.
///
/// The outcome goes to the joiner and every survivor for [`NPEER_JOIN_LIFECYCLE_RESENDS`] polls,
/// then every poll to each survivor that has not acknowledged it, up to the serve timeout (#1084).
/// A survivor that misses it stays reopened and holds the mesh's confirmed frame below `F`.
///
/// The next serve replaces this, so a joiner's repeated `StateSnapshotAck` is answered from
/// [`NPeerOutcome`] instead. See "Delivering a join's outcome" in
/// `docs/specs/hot-join-lifecycle.md`.
#[cfg(feature = "hot-join")]
struct NPeerPostServe<T>
where
    T: Config,
{
    /// `true` = `JoinCommitted`, `false` = `JoinAborted`.
    committed: bool,
    handle: PlayerHandle,
    /// The activation frame `F` of the attempt.
    frame: Frame,
    joiner_addr: T::Address,
    survivors: std::collections::BTreeSet<T::Address>,
    /// Remaining polls of the proactive burst.
    resends_left: usize,
    /// Survivors that have not acknowledged the outcome.
    awaiting_ack: std::collections::BTreeSet<T::Address>,
    /// Remaining polls of the until-acknowledged phase, counted only past the burst. Starts at the
    /// serve timeout.
    ack_wait_polls_left: usize,
    /// Remaining polls for which an unheard commit may hold back the next serve (#1148).
    hold_polls_left: usize,
}

/// Survivor side of the mesh's single in-flight join, created by a valid `ReactivateSlot{h, F}`.
///
/// Once reopened, it never ends on a timeout or on observed input progress: neither proves the
/// outcome, and guessing wrong is a permanent silent desync. The coordinator's outcome message ends
/// it. If a dead endpoint, a newer directive, a removal or a disconnect overtakes that message,
/// [`P2PSession::close_unheard_reopened_attempt`] ends it by commit evidence. See "Closing a
/// pending reactivation" in `docs/specs/hot-join-lifecycle.md`.
#[cfg(feature = "hot-join")]
struct PendingReactivation<T>
where
    T: Config,
{
    handle: PlayerHandle,
    /// The activation frame `F` from the directive.
    frame: Frame,
    /// The coordinator that issued the directive. Lifecycle messages must come from this address.
    coordinator_addr: T::Address,
    joiner_addr: T::Address,
    /// The slot's status before any mutation, restored on a matching `JoinAborted` after the
    /// reopen.
    pre_freeze_status: ConnectionStatus,
    /// The slot's frozen value before any mutation, restored likewise. The reopened queue's own
    /// value cannot serve: joiner input confirmed before the abort overwrites it (see
    /// [`InputQueue::refreeze_with_value`](crate::__internal::InputQueue::refreeze_with_value)).
    pre_freeze_input: Option<T::Input>,
    /// Whether the slot was reopened (and acked), which happens once the joiner endpoint is
    /// `Running`.
    reopened: bool,
    /// Whether this survivor refused the attempt because it cannot backfill the activation window
    /// (#953). The slot is then never reopened or acked, so the coordinator's serve times out. The
    /// latch stops the refusal from re-running every poll until then.
    backfill_refused: bool,
}

/// An activation-window backfill toward a joiner, planned before anything is mutated (#953). See
/// [`P2PSession::plan_joiner_backfill`].
#[cfg(feature = "hot-join")]
enum JoinerBackfill<I: Copy + Clone + PartialEq + Eq + Default> {
    /// Nothing to queue: the window is empty or the organic stream covers it.
    Covered,
    /// Queue `window`, one map of the local players' inputs per frame from `F`, after clearing the
    /// endpoint's pending output when `clear`.
    Queue {
        clear: bool,
        window: Vec<BTreeMap<PlayerHandle, PlayerInput<I>>>,
    },
}

/// Whether re-seeding a reactivated slot's gossip also arms its reactivation floor.
///
/// Only commit evidence may arm it: the floor filters any drop below `F - 1`, which is right only
/// if the join committed. An aborted attempt must leave no floor, or the mesh's genuine
/// `{disconnected, f0}` gossip could not re-converge the slot. See
/// [`UdpProtocol::arm_reactivation_floor`].
#[cfg(feature = "hot-join")]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum FloorArming {
    CommitEvidence,
    /// Before the commit: the pending reactivation protects the attempt window instead.
    SeedOnly,
}

/// Joiner-side hot-join state.
#[cfg(feature = "hot-join")]
struct JoinerState<T>
where
    T: Config,
{
    /// The handle this joiner fills.
    local_handle: PlayerHandle,
    /// The host, or for an N-peer mesh the coordinator that serves the snapshot.
    host_addr: T::Address,
    /// Whether this joiner rejoins a mesh with more than one remote machine, which selects the
    /// buffer-then-apply lifecycle in [`poll_hot_join_joiner`](P2PSession::poll_hot_join_joiner).
    /// Fixed at build from the registry, never inferred from traffic: a snapshot of the wrong serve
    /// shape is rejected.
    npeer: bool,
    /// The apply's requests, returned as one batch by the next `advance_frame`:
    /// `[LoadGameState(F)]` for a 2-peer join, `[LoadGameState(S), AdvanceFrame(bridge)]` for an
    /// N-peer one.
    pending_requests: Vec<FortressRequest<T>>,
    /// The frame the applied snapshot was taken at, which `StateSnapshotAck` carries: `F` for a
    /// 2-peer join, `S` for an N-peer one. Only a 2-peer joiner re-sends its ack after the apply;
    /// an N-peer apply runs on the commit, which proves the coordinator has the ack.
    applied_frame: Option<Frame>,
    /// Remaining polls for which a 2-peer joiner re-sends its ack. Resends also stop once host
    /// inputs for frames at or past the acked frame arrive.
    ack_resends_remaining: usize,
    /// N-peer only: the received snapshot, held unapplied until the coordinator's matching
    /// `JoinCommitted{handle, F}` arrives. The session stays
    /// [`HotJoining`](SessionState::HotJoining) meanwhile.
    ///
    /// A matching `JoinAborted` discards it for a retry, and a strictly newer snapshot replaces it.
    /// The coordinator's death, the buffered-attempt timeout
    /// ([`BufferedNPeerSnapshot::polls_buffered`]) or a failed apply (#965) ends the attempt.
    buffered: Option<BufferedNPeerSnapshot<T>>,
    /// The highest snapshot frame of any attempt this joiner closed, or `Frame::NULL`.
    ///
    /// Snapshots at or below it are stale retransmits and must not be buffered again: a buffered
    /// joiner stops requesting, and that attempt's outcome no longer exists anywhere. Every genuine
    /// new attempt has a strictly higher snapshot frame (R3).
    closed_attempt_snapshot_frame: Frame,
    /// N-peer only: remotes that were not `Running` at the apply.
    ///
    /// Sending input to them is a no-op, so without a backfill they would miss this joiner's inputs
    /// from `F` and drop every later one as out of sequence. Each gets `[F, last_added]` when it
    /// first reaches `Running` ([`P2PSession::backfill_joiner_pending_inputs`]). If the window
    /// cannot be queued, the joiner tears down (#953).
    pending_backfill: std::collections::BTreeSet<T::Address>,
    /// Set once by [`P2PSession::teardown_joiner_terminal`], when this session cannot recover
    /// and the application must rebuild it.
    ///
    /// It must latch: an endpoint that disconnected still counts as synchronized, so a bare
    /// `Synchronizing` state would resume on the next disconnect event. While set,
    /// [`check_initial_sync`](P2PSession::check_initial_sync) refuses `Running`, the joiner poll
    /// does nothing, and every remote endpoint stays disconnected so the survivors' timeouts can
    /// recover the slot. See "Torn-down joiner contract" in `docs/specs/hot-join-lifecycle.md`.
    torn_down: bool,
    /// N-peer only: polls left to hear a commit from a coordinator that said goodbye while an
    /// attempt was buffered. `None` until then; see [`P2PSession::end_join_on_host_goodbye`].
    commit_grace_polls: Option<usize>,
}

/// An N-peer joiner's received but unapplied snapshot (see [`JoinerState::buffered`]).
#[cfg(feature = "hot-join")]
struct BufferedNPeerSnapshot<T>
where
    T: Config,
{
    /// The snapshot as received, at frame `S`.
    snapshot: StateSnapshot,
    /// Decoded and validated when buffered, so a malformed blob is rejected before the ack.
    bridge_inputs: Vec<T::Input>,
    /// `F = S + 1`. Lifecycle messages must match it exactly.
    activation_frame: Frame,
    /// Polls spent waiting for the attempt's outcome.
    ///
    /// At `hot_join.serve_timeout_polls` the joiner tears down for good
    /// ([`P2PSession::teardown_joiner_terminal`]). It cannot retry in-session: the outcome it
    /// missed may have been the commit, and then the live but silent slot would stall the whole
    /// mesh. The budget counts this session's own polls, so a fast poller gets a shorter window;
    /// too small a budget costs a re-join, never a wedge. See "Buffered-attempt budget" in
    /// `docs/specs/hot-join-lifecycle.md`.
    polls_buffered: usize,
}

/// Hot-join configuration handed from [`crate::SessionBuilder`] to [`P2PSession::new`].
#[cfg(feature = "hot-join")]
pub(crate) struct HotJoinConfig<T>
where
    T: Config,
{
    pub(crate) reserved_slots: std::collections::BTreeSet<PlayerHandle>,
    pub(crate) accept_hot_join: bool,
    pub(crate) joiner: Option<JoinerStateInit<T>>,
    /// The builder guarantees `>= 2`.
    pub(crate) serve_timeout_polls: usize,
    pub(crate) max_snapshot_wire_bytes: usize,
    pub(crate) ack_resends: usize,
}

/// The parts of [`JoinerState`] known at build time.
#[cfg(feature = "hot-join")]
pub(crate) struct JoinerStateInit<T>
where
    T: Config,
{
    pub(crate) local_handle: PlayerHandle,
    pub(crate) host_addr: T::Address,
    /// See [`JoinerState::npeer`].
    pub(crate) npeer: bool,
}

#[cfg(feature = "hot-join")]
impl<T: Config> Default for HotJoinConfig<T> {
    fn default() -> Self {
        Self {
            reserved_slots: std::collections::BTreeSet::new(),
            accept_hot_join: false,
            joiner: None,
            serve_timeout_polls: DEFAULT_HOT_JOIN_SERVE_TIMEOUT_POLLS,
            max_snapshot_wire_bytes: DEFAULT_HOT_JOIN_MAX_SNAPSHOT_WIRE_BYTES,
            ack_resends: DEFAULT_HOT_JOIN_ACK_RESENDS,
        }
    }
}

/// Decodes one fixed-width input from peer-controlled coordinated-drop backfill bytes.
///
/// The caller already sliced the chunk to the input width, but the bounded codec is still needed: a
/// custom `Config::Input` deserializer can ask Serde for a length-prefixed temporary container, or
/// recurse, even though its result is `Copy`.
fn decode_coordinated_drop_backfill_input<I: serde::de::DeserializeOwned>(
    encoded: &[u8],
    expected_width: usize,
) -> Result<I, DropAbortReason> {
    if encoded.len() != expected_width {
        return Err(DropAbortReason::ConflictingHistory);
    }
    let (input, consumed) = crate::network::codec::decode_bounded_with_consumed::<I>(encoded)
        .map_err(|_error| DropAbortReason::ConflictingHistory)?;
    if consumed != expected_width {
        return Err(DropAbortReason::ConflictingHistory);
    }
    Ok(input)
}

/// Whether the shared frame driver advances the simulation or only repairs the confirmed prefix.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FrameDriveMode {
    /// Require local input, send it, and advance one frame.
    Advance,
    /// Repair and record the confirmed prefix; leave local input alone.
    Recover,
}

/// Coordinated graceful drop: state transitions and driving.
mod coordinated_drop;
/// Coordinated graceful drop: donor selection, backfill transfer, and commit certificate staging.
mod coordinated_drop_transfer;

/// Hot-join and N-peer orchestration.
#[cfg(feature = "hot-join")]
mod hot_join;

/// The connect status each frame is forwarded to spectators with around a hot-join reopen (#1097).
#[cfg(feature = "hot-join")]
mod spectator_status;

/// Connection lifecycle, sync health, and pessimistic floors.
mod lifecycle;

/// Hidden diagnostics and deterministic-simulation probes.
mod diagnostics;

/// Player-handle classification and address lookup.
mod handles;

impl<T: Config> P2PSession<T> {
    /// Creates a session; called by [`SessionBuilder`](crate::SessionBuilder).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        num_players: usize,
        max_prediction: usize,
        socket: Box<dyn NonBlockingSocket<T::Address>>,
        players: PlayerRegistry<T>,
        save_mode: SaveMode,
        desync_detection: DesyncDetection,
        input_delay: usize,
        violation_observer: Option<Arc<dyn ViolationObserver>>,
        protocol_config: ProtocolConfig,
        queue_length: usize,
        event_queue_size: usize,
        recording: bool,
        telemetry: Option<Arc<dyn SessionTelemetry>>,
        disconnect_behavior: DisconnectBehavior,
        #[cfg(feature = "hot-join")] hot_join: HotJoinConfig<T>,
    ) -> Result<Self, FortressError> {
        // Construction-time violations go to the configured observer too.
        let _violation_scope = violation_observer
            .as_ref()
            .map(|observer| crate::telemetry::push_violation_observer(Arc::clone(observer)));
        let mut local_connect_status = Vec::new();
        local_connect_status
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("p2p.local_connect_status", num_players))?;
        for _ in 0..num_players {
            local_connect_status.push(ConnectionStatus::default());
        }
        #[cfg(feature = "hot-join")]
        let mut spectator_reopens = Vec::new();
        #[cfg(feature = "hot-join")]
        spectator_reopens
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("p2p.spectator_reopens", num_players))?;
        #[cfg(feature = "hot-join")]
        // alloc-bound: one entry per player, reserved exactly above.
        spectator_reopens.resize(num_players, spectator_status::SpectatorReopens::new());
        #[cfg(feature = "hot-join")]
        let mut spectator_frame_status = Vec::new();
        #[cfg(feature = "hot-join")]
        spectator_frame_status
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("p2p.spectator_frame_status", num_players))?;

        let mut sync_layer = SyncLayer::try_for_p2p(num_players, max_prediction, queue_length)?;
        for (player_handle, player_type) in players.handles.iter() {
            if matches!(player_type, PlayerType::Local) {
                // The builder validated the handles, so this should not fail.
                if let Err(e) = sync_layer.set_frame_delay(*player_handle, input_delay) {
                    report_violation!(
                        ViolationSeverity::Critical,
                        ViolationKind::InternalError,
                        "Failed to set frame delay for player {:?} during session construction: {}",
                        player_handle,
                        e
                    );
                }
            }
        }

        // With no endpoints there is nothing to synchronize with.
        let state = if players.remotes.is_empty() && players.spectators.is_empty() {
            SessionState::Running
        } else {
            SessionState::Synchronizing
        };

        // A hot-joiner reaches Running only after it synchronizes and applies a snapshot.
        #[cfg(feature = "hot-join")]
        let state = if hot_join.joiner.is_some() {
            SessionState::HotJoining
        } else {
            state
        };

        // `None` on a non-joiner is how `hot_join_metrics` knows it did not hot-join.
        #[cfg(feature = "hot-join")]
        let hot_join_timing = HotJoinTiming {
            join_started_at: hot_join
                .joiner
                .is_some()
                .then(|| clock_now(protocol_config.clock.as_ref())),
            became_running_at: None,
            polls_while_joining: 0,
        };

        // A reserved slot behaves like a gracefully dropped one from frame 0 until a joiner fills
        // it.
        #[cfg(feature = "hot-join")]
        for &handle in &hot_join.reserved_slots {
            // `Frame::NULL`: there is no confirmed input to roll back to, so the slot plays the
            // default input from frame 0.
            if let Err(e) = sync_layer.freeze_player(handle, Frame::NULL) {
                report_violation!(
                    ViolationSeverity::Critical,
                    ViolationKind::InternalError,
                    "Failed to freeze reserved hot-join slot {} during construction: {}",
                    handle,
                    e
                );
            }
            if let Some(status) = local_connect_status.get_mut(handle.as_usize()) {
                // This is the slot's initial state, not a drop, so it keeps epoch 0 ("no drop cycle
                // observed", the baseline an untouched connected slot also has) instead of going
                // through `arm_status_epoch`. The first reactivation arms 0 -> 1.
                status.disconnected = true;
            } else {
                report_violation!(
                    ViolationSeverity::Critical,
                    ViolationKind::InternalError,
                    "Reserved hot-join slot {} has no connection status entry during construction",
                    handle
                );
            }
        }

        let save_mode = if max_prediction == 0 && save_mode == SaveMode::Sparse {
            // Lockstep never saves for rollback, and Sparse uses the last saved frame to mark
            // frames confirmed, so it would never confirm or advance.
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::Configuration,
                "Sparse saving setting is ignored because lockstep mode is on (max_prediction set to 0), so only scheduled checksum frames are saved"
            );
            SaveMode::EveryFrame
        } else {
            save_mode
        };

        // alloc-bound: `max_prediction / interval + 2` cells, at most `max_prediction + 2`. The
        // cursor stays within `max_prediction` frames of the current frame, so it can only ever
        // read that many scheduled frames.
        let checksum_cells = match (save_mode, desync_detection) {
            (save_mode, DesyncDetection::On { interval })
                if save_mode == SaveMode::Sparse || max_prediction == 0 =>
            {
                let interval_frames =
                    usize::try_from(checksum_interval_frame_delta(interval).max(1)).unwrap_or(1);
                let slots_minus_one = max_prediction
                    .checked_div(interval_frames)
                    .unwrap_or(max_prediction)
                    .saturating_add(1);
                Some(SavedStates::try_new(slots_minus_one)?)
            },
            _ => None,
        };

        let mut event_queue = VecDeque::new();
        event_queue
            .try_reserve_exact(event_queue_size)
            .map_err(|_err| allocation_failed("p2p.event_queue", event_queue_size))?;

        let mut local_inputs = Vec::new();
        local_inputs
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("p2p.local_inputs", num_players))?;
        for _ in 0..num_players {
            local_inputs.push(None);
        }

        Ok(Self {
            state,
            num_players,
            max_prediction,
            save_mode,
            socket,
            local_connect_status,
            next_recommended_sleep: Frame::new(0),
            next_spectator_frame: Frame::new(0),
            #[cfg(feature = "hot-join")]
            spectator_reopens,
            #[cfg(feature = "hot-join")]
            spectator_frame_status,
            frames_ahead: 0,
            sync_layer,
            disconnect_frame: Frame::NULL,
            player_reg: players,
            event_queue,
            pending_events: VecDeque::new(),
            confirmed_frame_cache: None,
            floor_round_gate_engaged: false,
            #[cfg(test)]
            confirmed_frame_folds: std::sync::atomic::AtomicU64::new(0),
            #[cfg(test)]
            last_relay_topology: std::sync::atomic::AtomicU8::new(0),
            #[cfg(test)]
            confirmed_frame_map_walk: std::sync::atomic::AtomicBool::new(false),
            #[cfg(test)]
            confirmed_frame_inline_folds: std::sync::atomic::AtomicU64::new(0),
            #[cfg(test)]
            disconnect_fold_runs: std::sync::atomic::AtomicU64::new(0),
            #[cfg(test)]
            force_full_disconnect_fold: false,
            #[cfg(test)]
            slot_round_walks: std::sync::atomic::AtomicU64::new(0),
            local_inputs,
            shared_input_bytes: Vec::new(),
            desync_detection,
            local_checksum_history: BTreeMap::new(),
            checksum_removal_scratch: Vec::new(),
            checksum_cells,
            checksum_basis: ChecksumBasisTracker::default(),
            last_sent_checksum_frame: Frame::NULL,
            violation_observer,
            telemetry,
            protocol_config,
            max_event_queue_size: event_queue_size,
            recording: recording.then(|| ReplayRecorder::new(num_players)),
            last_recorded_frame: Frame::NULL,
            replay_confirmed_bound: Frame::NULL,
            pending_replay_checksum_refresh: None,
            disconnect_behavior,
            halt_confirmed_ceiling: None,
            halt_final_frame: None,
            exposed_confirmed_high_water: AtomicI32::new(Frame::NULL.as_i32()),
            sometimes_state_seen: AtomicU8::new(0),
            coordinated_drop: CoordinatedDropState::default(),
            #[cfg(feature = "trace-validation")]
            coordinated_drop_trace: None,
            coordinated_drop_donor_announcements: 0,
            coordinated_drop_announced_backfill_chunks: 0,
            coordinated_drop_backfill_chunks: 0,
            metrics: SessionMetrics::new(),
            event_discard_warned: false,
            checksumless_save_warned: false,
            unknown_source_warned: false,
            #[cfg(feature = "hot-join")]
            hot_join: HotJoinState {
                reserved_slots: hot_join.reserved_slots,
                accept_hot_join: hot_join.accept_hot_join,
                joining: BTreeMap::new(),
                joiner: hot_join.joiner.map(|init| JoinerState {
                    local_handle: init.local_handle,
                    host_addr: init.host_addr,
                    npeer: init.npeer,
                    pending_requests: Vec::new(),
                    applied_frame: None,
                    ack_resends_remaining: 0,
                    buffered: None,
                    closed_attempt_snapshot_frame: Frame::NULL,
                    pending_backfill: std::collections::BTreeSet::new(),
                    torn_down: false,
                    commit_grace_polls: None,
                }),
                serve_timeout_polls: hot_join.serve_timeout_polls,
                max_snapshot_wire_bytes: hot_join.max_snapshot_wire_bytes,
                ack_resends: hot_join.ack_resends,
                npeer: None,
                serve_polling: false,
                npeer_post: None,
                npeer_outcomes: BTreeMap::new(),
                npeer_next_serve_min_frame: Frame::NULL,
                pending_reactivation: None,
                npeer_closed_attempt_frames: BTreeMap::new(),
                npeer_unmatched_aborts: BTreeMap::new(),
                serve_retry: BTreeMap::new(),
            },
            #[cfg(feature = "hot-join")]
            hot_join_timing,
        })
    }

    /// Registers local input for a player for the current frame. Call it for every local player
    /// before [`advance_frame()`](Self::advance_frame). A second call for the same player before
    /// the advance overwrites the first.
    ///
    /// # Errors
    /// - Returns a [`FortressError`] when the given handle does not refer to a local player.
    pub fn add_local_input(
        &mut self,
        player_handle: PlayerHandle,
        input: T::Input,
    ) -> Result<(), FortressError> {
        let _violation_scope = self.scoped_violation_observer();
        if !self.player_reg.is_local_player(player_handle) {
            return Err(InvalidRequestKind::NotLocalPlayer {
                handle: player_handle,
            }
            .into());
        }
        let player_input = PlayerInput::<T::Input>::new(self.sync_layer.current_frame(), input);
        let local_inputs_len = self.local_inputs.len();
        let slot = self.local_inputs.get_mut(player_handle.as_usize()).ok_or(
            FortressError::InternalErrorStructured {
                kind: InternalErrorKind::IndexOutOfBounds(crate::error::IndexOutOfBounds {
                    name: "p2p.local_inputs",
                    index: player_handle.as_usize(),
                    length: local_inputs_len,
                }),
            },
        )?;
        *slot = Some(player_input);
        Ok(())
    }

    /// Advances the session by one frame. Call it when your game is ready to simulate the next
    /// frame.
    ///
    /// Returns an order-sensitive [`RequestVec`]. Fulfill every request in the exact order given;
    /// otherwise the game state is wrong, peers desync, or later calls return errors.
    ///
    /// # Hot-join host pause
    ///
    /// With the `hot-join` feature, a host that is serving a join pauses until the join completes
    /// or the serve times out: this method returns without advancing the simulation. A 2-peer host
    /// returns an **empty** request set. In a mesh of 3+ machines the serving host still repairs
    /// mispredictions during the pause, so the request set may carry rollback work. Keep calling
    /// `advance_frame` or [`poll_remote_clients`](Self::poll_remote_clients) to complete the
    /// handshake. A host with an unfilled reserved slot and no join in flight advances as usual.
    ///
    /// # Errors
    /// - Returns a [`FortressError`] if the provided player handle refers to a remote player.
    /// - Returns a [`FortressError`] if the session is not yet ready to accept input. In this case, you either need to start the session or wait for synchronization between clients.
    /// - Returns [`FortressError::NotSynchronized`] if the session has failed closed, for example because a correction starts before the earliest frame it can still roll back to. Rebuild the session then.
    ///
    /// [`RequestVec`]: crate::RequestVec
    #[must_use = "FortressRequests must be processed to advance the game state"]
    pub fn advance_frame(&mut self) -> FortressResult<RequestVec<T>> {
        self.drive_frame(FrameDriveMode::Advance)
    }

    /// Services already-received remote inputs at the current boundary and records
    /// the finalized confirmed prefix without adding local input or advancing.
    ///
    /// Use this when the application has stopped accepting local samples while
    /// the last remote inputs are still in flight. Once those inputs arrive,
    /// [`poll_remote_clients`](Self::poll_remote_clients) (or this call) observes
    /// them, but [`advance_frame`](Self::advance_frame) would refuse with
    /// [`InvalidRequestKind::MissingLocalInput`] because no sample exists for the
    /// next frame. This method instead derives the newly confirmed frames,
    /// returns the same ordered rollback-correction requests that an advance
    /// would produce, and records the confirmed rows in the replay recorder.
    ///
    /// The session frame does not move: a correction re-simulates through the
    /// already-reached boundary and ends there. Process the returned requests in
    /// order, then export the recording with [`take_replay`](Self::take_replay)
    /// or [`into_replay`](Self::into_replay). Calling this method again without
    /// new confirmed input is safe and does not re-apply a correction.
    ///
    /// A hot-join joiner may still receive its existing snapshot-apply batch
    /// (`LoadGameState` plus the one-frame bridge `AdvanceFrame`); that bridge
    /// applies the snapshot at the frame the joiner already reached, so the
    /// session boundary is unchanged.
    ///
    /// Local input added with [`add_local_input`](Self::add_local_input) is left
    /// pending; resume normal play with [`advance_frame`](Self::advance_frame).
    ///
    /// # Errors
    ///
    /// - Returns [`FortressError::NotSynchronized`] if the session is not running, or if it fails
    ///   closed because it can no longer correct a past frame.
    /// - Returns the same structured frame-sync, spectator-stream, save-state, or
    ///   internal errors that [`advance_frame`](Self::advance_frame) can return
    ///   while repairing a misprediction.
    ///
    /// [`InvalidRequestKind::MissingLocalInput`]: crate::InvalidRequestKind::MissingLocalInput
    ///
    /// # Example
    ///
    /// ```ignore
    /// // The game stopped producing local input while a remote row was in flight.
    /// for request in session.recover_confirmed_inputs()? {
    ///     // Handle SaveGameState, LoadGameState, and re-simulation AdvanceFrame
    ///     // requests exactly as in the normal game loop.
    /// }
    /// let replay = session.take_replay()?;
    /// ```
    #[must_use = "FortressRequests must be processed in order to repair the corrected frames"]
    pub fn recover_confirmed_inputs(&mut self) -> FortressResult<RequestVec<T>> {
        self.drive_frame(FrameDriveMode::Recover)
    }

    /// Shared frame driver for [`Self::advance_frame`] and [`Self::recover_confirmed_inputs`]. The
    /// mode only switches the local-input check and send, the frame-0 save, the advance, and the
    /// stall accounting, so recovery cannot drift from the normal path.
    fn drive_frame(&mut self, mode: FrameDriveMode) -> FortressResult<RequestVec<T>> {
        let advancing = mode == FrameDriveMode::Advance;
        let _violation_scope = self.scoped_violation_observer();
        self.poll_remote_clients();

        // Before the state gate: under Halt, a remote-reported drop must fail closed on this call
        // instead of advancing one extra frame.
        if self.update_player_disconnects() {
            self.confirmed_frame_cache = None;
        }

        // A prune can land after `drive_floor_round` sampled the endpoints: a timeout in this poll,
        // or the disconnect fold just above. Reset every relay's floor freshness before the
        // confirmation fold can use a pre-prune `round_floor`. Unconditional, because a prune that
        // ends the relay topology still changed the fold's terms.
        self.reset_floor_round_on_prune();

        if self.state != SessionState::Running {
            return Err(FortressError::NotSynchronized);
        }

        // The application has executed the previous call's requests, so corrected checksums are now
        // readable from the saved-state cells.
        self.finalize_pending_replay_checksums();

        // A joiner that just applied a snapshot must restore it before any normal AdvanceFrame, so
        // this call returns exactly the apply's batch.
        #[cfg(feature = "hot-join")]
        if let Some(joiner) = self.hot_join.joiner.as_mut() {
            if !joiner.pending_requests.is_empty() {
                let mut requests = RequestVec::<T>::new();
                for request in joiner.pending_requests.drain(..) {
                    requests.push(request);
                }
                return Ok(requests);
            }
        }

        // N-peer coordinator pause: freezing the last-sent frame caps every survivor's confirmed
        // frame there. Unlike the 2-peer pause below, rollback repair must still run, or a
        // survivor's late input would leave a misprediction pending and the capture gate would
        // never open.
        #[cfg(feature = "hot-join")]
        if self.hot_join.npeer.is_some() {
            return self.advance_frame_npeer_paused();
        }

        // 2-peer host pause: holding the frame keeps the cached snapshot in the prediction window
        // and stops the joiner endpoint's `pending_output` from growing. The slot is frozen for the
        // whole serve, so no rollback can be pending.
        #[cfg(feature = "hot-join")]
        if !self.hot_join.joining.is_empty() {
            return Ok(RequestVec::<T>::new());
        }

        if advancing {
            for handle in self.player_reg.local_player_handles_iter() {
                if self
                    .local_inputs
                    .get(handle.as_usize())
                    .and_then(Option::as_ref)
                    .is_none()
                {
                    return Err(InvalidRequestKind::MissingLocalInput.into());
                }
                // Check the status row here, before any rollback, so this error leaves the
                // session as it found it (#918).
                if self.local_connect_status.get(handle.as_usize()).is_none() {
                    return Err(FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::ConnectionStatusIndexOutOfBounds {
                            player_handle: handle,
                        },
                    });
                }
            }
        }

        /*
         *  DESYNC DETECTION
         */
        // Before the sync layer marks frames confirmed: it confirms a frame as soon as it requests
        // the frame's re-simulation, when the new checksum is not stored yet.
        if self.desync_detection != DesyncDetection::Off {
            self.check_checksum_send_interval();
            self.compare_local_checksums_against_peers();
        }

        // An `Err` below drops every request built here, saves included.
        // `fail_closed_if_rollback_dropped` restores this when no rollback ran (#933). The
        // spectator flush's `?` can drop only the frame-0 save, which every advance at frame 0
        // pushes again.
        let last_saved_at_entry = self.sync_layer.last_saved_frame();
        let mut requests = RequestVec::<T>::new();

        /*
         * ROLLBACKS AND GAME STATE MANAGEMENT
         */

        // Lockstep advances only on confirmed inputs, so it never rolls back or saves for rollback.
        let lockstep = self.in_lockstep_mode();

        if advancing && self.sync_layer.current_frame() == 0 && !lockstep {
            requests.push(self.sync_layer.save_current_state());
        }

        // The poll-time fold is reusable when nothing that feeds it changed since.
        let confirmed_frame = self
            .confirmed_frame_cache
            .take()
            .unwrap_or_else(|| self.confirmed_frame_fold());

        // Before the flush: a session that cannot correct its past halts here, and its spectators
        // must get no further frames (#1176).
        let rollback_target = if lockstep {
            None
        } else {
            self.plan_rollback(confirmed_frame)?
        };

        // Before the rollback: a flush failure must not discard rollback requests the application
        // still has to execute. The flush reads only confirmed inputs, so it can run first.
        self.send_confirmed_inputs_to_spectators(confirmed_frame)?;

        if !lockstep {
            if let Some(load_target) = rollback_target {
                self.metrics.record_prediction_misses(
                    self.sync_layer
                        .count_players_with_incorrect_predictions(self.disconnect_frame),
                );
                if let Some(telemetry) = &self.telemetry {
                    for (player, frame) in self
                        .sync_layer
                        .players_with_incorrect_predictions(self.disconnect_frame)
                    {
                        telemetry.on_prediction_miss(player, frame);
                    }
                }
                self.run_rollback(load_target, confirmed_frame, &mut requests)?;
                self.disconnect_frame = Frame::NULL;
            }

            let last_saved = self.sync_layer.last_saved_frame();
            if self.save_mode == SaveMode::Sparse {
                if let Err(error) =
                    self.check_last_saved_state(last_saved, confirmed_frame, &mut requests)
                {
                    return Err(self.fail_closed_if_rollback_dropped(
                        &requests,
                        confirmed_frame,
                        last_saved_at_entry,
                        error,
                    ));
                }
                // The current frame's state changed only if this call re-simulated; otherwise a
                // cell that already holds this frame is current.
                let resimulated = requests
                    .iter()
                    .any(|request| matches!(request, FortressRequest::LoadGameState { .. }));
                self.push_checksum_cell_save(&mut requests, resimulated);
            } else {
                // After the rollback, so the saved state is the corrected one.
                requests.push(self.sync_layer.save_current_state());
            }
        } else {
            // Lockstep simulates each frame once, with confirmed inputs, so a scheduled checksum
            // frame needs only one save.
            self.push_checksum_cell_save(&mut requests, false);
            // A drop arms `disconnect_frame` for a re-simulation lockstep never runs. Left set, the
            // checksum deferral would skip every later frame (#905). A frame that a drop's cut
            // changes after lockstep ran it is a real divergence, and comparing it reports that.
            self.disconnect_frame = Frame::NULL;
        }

        /*
         *  SEND OFF AND THROW AWAY INPUTS BEFORE THE CONFIRMED FRAME
         */

        // (The spectator flush already ran, before the rollback section.)

        // Record before `set_last_confirmed_frame` discards the inputs.
        self.record_confirmed_inputs(confirmed_frame);

        self.sync_layer
            .set_last_confirmed_frame(confirmed_frame, self.save_mode);

        /*
         *  WAIT RECOMMENDATION
         */

        self.check_wait_recommendation();

        /*
         *  INPUTS
         */

        if advancing {
            let mut local_input_error = None;
            for handle in self.player_reg.local_player_handles_iter() {
                // The check above proved these exist; an error here still fails closed if this
                // advance already completed a rollback (#918).
                let Some(player_input) = self
                    .local_inputs
                    .get_mut(handle.as_usize())
                    .and_then(Option::as_mut)
                else {
                    local_input_error = Some(FortressError::MissingInput {
                        player_handle: handle,
                        frame: self.sync_layer.current_frame(),
                    });
                    break;
                };
                let actual_frame = self.sync_layer.add_local_input(handle, *player_input);
                player_input.frame = actual_frame;
                if actual_frame != Frame::NULL {
                    let Some(status) = self.local_connect_status.get_mut(handle.as_usize()) else {
                        local_input_error = Some(FortressError::InternalErrorStructured {
                            kind: InternalErrorKind::ConnectionStatusIndexOutOfBounds {
                                player_handle: handle,
                            },
                        });
                        break;
                    };
                    status.last_frame = actual_frame;
                }
            }
            if let Some(error) = local_input_error {
                return Err(self.fail_closed_if_rollback_dropped(
                    &requests,
                    confirmed_frame,
                    last_saved_at_entry,
                    error,
                ));
            }

            // `NULL` marks an input the sync layer dropped.
            if !self
                .local_inputs
                .iter()
                .flatten()
                .any(|input| input.frame == Frame::NULL)
            {
                // Encode once, at the first endpoint ready for the inputs, and share the bytes
                // (#893). `None`: not yet encoded. `Some(None)`: the encode failed.
                let mut encoded_frame: Option<Option<Frame>> = None;
                for endpoint in self.player_reg.remotes.values_mut() {
                    // The abandoned joiner of a timed-out serve cannot consume inputs, and a
                    // session that does not serve withholds them until the reopen (#1057).
                    #[cfg(feature = "hot-join")]
                    if self
                        .hot_join
                        .endpoint_is_in_serve_backoff(endpoint, self.sync_layer.last_saved_frame())
                        || self.hot_join.withholds_inputs_from_reserved(endpoint)
                    {
                        endpoint.send_all_messages(&mut self.socket);
                        continue;
                    }
                    // Check readiness first, so a peer at its limit is disconnected even when the
                    // inputs cannot be encoded.
                    if endpoint.ready_to_send_input() {
                        let frame = *encoded_frame.get_or_insert_with(|| {
                            crate::network::protocol::encode_shared_input::<T>(
                                self.num_players,
                                self.local_inputs.as_slice(),
                                &mut self.shared_input_bytes,
                            )
                        });
                        if let Some(frame) = frame {
                            endpoint.send_encoded_input(
                                frame,
                                &self.shared_input_bytes,
                                &self.local_connect_status,
                            );
                        }
                    }
                    endpoint.send_all_messages(&mut self.socket);
                }
            }
        } else {
            // The steps above can queue messages after the poll's final flush. An advance flushes
            // them with its input send; recovery must do it here.
            for endpoint in self.player_reg.remotes.values_mut() {
                endpoint.send_all_messages(&mut self.socket);
            }
            for endpoint in self.player_reg.spectators.values_mut() {
                endpoint.send_all_messages(&mut self.socket);
            }
        }

        /*
         * ADVANCE THE STATE
         */

        let can_advance = advancing
            && if lockstep {
                self.sync_layer.last_confirmed_frame() == self.sync_layer.current_frame()
            } else {
                let frames_ahead = if self.sync_layer.last_confirmed_frame().is_null() {
                    self.sync_layer.current_frame().as_i32()
                } else {
                    self.sync_layer.current_frame() - self.sync_layer.last_confirmed_frame()
                };
                frames_ahead < self.max_prediction as i32
            };
        if can_advance {
            let inputs = match self
                .sync_layer
                .synchronized_inputs(&self.local_connect_status)
            {
                Some(inputs) => inputs,
                None => {
                    report_violation!(
                        ViolationSeverity::Critical,
                        ViolationKind::InternalError,
                        "Failed to get synchronized inputs for frame {}",
                        self.sync_layer.current_frame()
                    );
                    let error = FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::SynchronizedInputsFailed {
                            frame: self.sync_layer.current_frame(),
                        },
                    };
                    return Err(self.fail_closed_if_rollback_dropped(
                        &requests,
                        confirmed_frame,
                        last_saved_at_entry,
                        error,
                    ));
                },
            };
            self.sync_layer.advance_frame();
            self.local_inputs.fill(None);
            requests.push(FortressRequest::AdvanceFrame { inputs });

            let current = self.sync_layer.current_frame();
            let last_confirmed = self.sync_layer.last_confirmed_frame();
            let lag = if last_confirmed.is_null() {
                current.as_i32()
            } else {
                current - last_confirmed
            };
            self.metrics
                .record_forward_advance(u64::try_from(lag.max(0)).unwrap_or(0));

            if let Some(telemetry) = &self.telemetry {
                telemetry.on_frame_advance(current);
            }
        } else if advancing {
            // The prediction window is full. Lockstep waits for confirmed inputs by design, so
            // that is not a stall.
            if !lockstep {
                self.metrics.record_stall();
            }
        }

        Ok(requests)
    }

    /// Fails the session closed when an advance returns `Err` after it already completed a rollback
    /// (#918), and returns `error` either way.
    ///
    /// The `Err` drops the rollback's requests, but the sync layer already treats the replay as
    /// done, so a retry would continue from a state the application never reached. The correction
    /// is lost (#933, #1138).
    ///
    /// Without a completed rollback the session keeps running and the next advance retries. That
    /// `Err` still dropped any `SaveGameState` of this advance, so `last_saved_frame` returns to
    /// `last_saved_at_entry`; otherwise a later rollback could load a cell the application never
    /// wrote (#933).
    fn fail_closed_if_rollback_dropped(
        &mut self,
        requests: &RequestVec<T>,
        confirmed_frame: Frame,
        last_saved_at_entry: Frame,
        error: FortressError,
    ) -> FortressError {
        let load_target = requests
            .iter()
            .filter_map(|request| match request {
                FortressRequest::LoadGameState { frame, .. } => Some(*frame),
                _ => None,
            })
            .min();
        if let Some(load_target) = load_target {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::StateManagement,
                "a frame drive failed after completing a rollback ({}); the rollback's requests \
                 cannot reach the application, so the session fails closed",
                error
            );
            // A rollback never loads past the first wrong frame (#1176), so the loaded state is
            // right.
            self.cap_halted_confirmation(load_target);
            self.enter_fail_closed_disconnect_state_at(confirmed_frame);
        } else {
            self.sync_layer.forget_dropped_saves(last_saved_at_entry);
        }
        error
    }

    /// Whether a live coordinated drop may change what [`Self::confirmed_frame`] folds, so a fold
    /// cached earlier in the poll must not be reused.
    fn coordinated_drop_may_change_confirmation(&self) -> bool {
        self.coordinated_drop.active.is_some()
            || !self.coordinated_drop.queued.is_empty()
            || !self.coordinated_drop.deferred_prepares.is_empty()
            || !self.coordinated_drop.committed.is_empty()
    }

    /// Receives and sends network messages and processes the events they cause. Call it regularly,
    /// such as once per rendered frame, even while the game is not advancing.
    pub fn poll_remote_clients(&mut self) {
        let _violation_scope = self.scoped_violation_observer();
        // Only a joiner is ever `HotJoining`.
        #[cfg(feature = "hot-join")]
        if self.state == SessionState::HotJoining {
            self.hot_join_timing.polls_while_joining =
                self.hot_join_timing.polls_while_joining.saturating_add(1);
        }
        for (from_addr, msg) in &self.socket.receive_all_messages() {
            let mut known_source = false;
            if let Some(endpoint) = self.player_reg.remotes.get_mut(from_addr) {
                known_source = true;
                endpoint.handle_message(msg);
            }
            if let Some(endpoint) = self.player_reg.spectators.get_mut(from_addr) {
                known_source = true;
                endpoint.handle_message(msg);
            }
            if !known_source {
                self.metrics.record_unknown_source_packet();
                if !self.unknown_source_warned {
                    self.unknown_source_warned = true;
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::NetworkProtocol,
                        "ignoring decoded message from unknown source address {:?}; this may indicate stale traffic, spoofing, or a peer NAT rebind. Further warnings are suppressed for this session; see SessionMetrics::unknown_source_packets for the running count",
                        from_addr
                    );
                }
            }
        }

        // An all-local session has no endpoints to drive. The receive above still runs, so a
        // misrouted custom socket stays observable.
        if self.player_reg.remotes.is_empty() && self.player_reg.spectators.is_empty() {
            return;
        }

        for remote_endpoint in self.player_reg.remotes.values_mut() {
            if remote_endpoint.is_running() {
                remote_endpoint.update_local_frame_advantage(self.sync_layer.current_frame());
            }
        }

        // While a locally disconnected slot is not yet mesh-agreed, every running remote must keep
        // gossiping our view even when input-idle. Otherwise a survivor at its prediction window
        // with a fully acked queue never delivers the `disconnected` gossip that agreement waits
        // for. Set before the endpoint poll, so it applies to this poll.
        self.confirmed_frame_cache = None;
        let nudge_needed = self.connect_status_nudge_needed();
        for remote_endpoint in self.player_reg.remotes.values_mut() {
            // A reserved endpoint is outside every confirmation fold, so a nudge releases no hold,
            // and the extra `Input` would disturb the join handshake.
            #[cfg(feature = "hot-join")]
            if self.hot_join.endpoint_is_reserved(remote_endpoint) {
                remote_endpoint.set_connect_status_nudge(false);
                continue;
            }
            remote_endpoint.set_connect_status_nudge(nudge_needed);
        }

        // Detects prunes, answers `FloorRequest`s, and tells each endpoint whether to request a
        // floor. Before the endpoint poll, so a request goes out on this poll.
        self.drive_floor_round();

        self.pending_events.clear();
        let mut connect_status_nudge_sent = false;
        let mut staging_failed = false;
        'remotes: for endpoint in self.player_reg.remotes.values_mut() {
            let handles = endpoint.handles(); // Returns Arc<[PlayerHandle]>, cheap to clone
            let addr = endpoint.peer_addr();
            for event in endpoint.poll(&self.local_connect_status) {
                // reserve-in-loop: one event per endpoint message/transition; retained capacity makes the steady path allocation-free.
                if self.pending_events.try_reserve(1).is_err() {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::InternalError,
                        "failed to reserve endpoint event staging"
                    );
                    staging_failed = true;
                    break 'remotes;
                }
                self.pending_events
                    .push_back((event, handles.clone(), addr.clone()));
            }
            connect_status_nudge_sent |= endpoint.connect_status_nudge_sent_seen();
        }
        if !staging_failed {
            'spectators: for endpoint in self.player_reg.spectators.values_mut() {
                let handles = endpoint.handles(); // Returns Arc<[PlayerHandle]>, cheap to clone
                let addr = endpoint.peer_addr();
                for event in endpoint.poll(&self.local_connect_status) {
                    // reserve-in-loop: see the remote-endpoint staging guard above.
                    if self.pending_events.try_reserve(1).is_err() {
                        report_violation!(
                            ViolationSeverity::Error,
                            ViolationKind::InternalError,
                            "failed to reserve spectator event staging"
                        );
                        staging_failed = true;
                        break 'spectators;
                    }
                    self.pending_events
                        .push_back((event, handles.clone(), addr.clone()));
                }
            }
        }
        if connect_status_nudge_sent {
            self.record_sometimes_state(SOMETIMES_CONNECT_STATUS_NUDGE_SENT);
        }

        // Events staged before an allocation failure are still handled. The unstaged one is lost,
        // so the session halts below instead of continuing with a gap.
        while let Some((event, handles, addr)) = self.pending_events.pop_front() {
            // Any event may change what the fold reads.
            self.confirmed_frame_cache = None;
            self.handle_event(event, handles, addr);
        }
        if staging_failed {
            self.enter_fail_closed_disconnect_state_at(self.confirmed_frame_fold());
            return;
        }

        // After endpoint events and before the final flush, so its messages go out on this poll.
        self.poll_coordinated_drop();
        // A drop can converge or re-freeze slots without going through `handle_event`.
        if self.coordinated_drop_may_change_confirmation() {
            self.confirmed_frame_cache = None;
        }
        #[cfg(feature = "trace-validation")]
        self.record_coordinated_drop_trace();

        if let Some(telemetry) = &self.telemetry {
            for endpoint in self.player_reg.remotes.values() {
                if endpoint.is_running() {
                    if let Ok(stats) = endpoint.network_stats() {
                        for &handle in endpoint.handles().iter() {
                            telemetry.on_network_stats(handle, &stats);
                        }
                    }
                }
            }
        }

        // Before the flush below, so its messages go out on this poll.
        #[cfg(feature = "hot-join")]
        self.poll_hot_join();

        // After every step above that can arm a correction.
        self.halt_on_unreachable_correction();

        for endpoint in self.player_reg.remotes.values_mut() {
            endpoint.send_all_messages(&mut self.socket);
        }
        for endpoint in self.player_reg.spectators.values_mut() {
            endpoint.send_all_messages(&mut self.socket);
        }
    }

    /// Returns the configured [`DisconnectBehavior`] for this session.
    ///
    /// Set it with [`crate::SessionBuilder::with_disconnect_behavior`]. The default is
    /// [`DisconnectBehavior::Halt`].
    #[must_use]
    pub fn disconnect_behavior(&self) -> DisconnectBehavior {
        self.disconnect_behavior
    }

    /// Removes a remote player from the session and continues with the remaining peers (graceful
    /// drop), whatever the session's [`DisconnectBehavior`].
    ///
    /// [`DisconnectBehavior`] only governs **automatic** removal on a disconnect timeout:
    ///
    /// - `DisconnectBehavior::Halt` (default) + auto-timeout → session halts.
    /// - `DisconnectBehavior::ContinueWithout` + auto-timeout → graceful drop.
    /// - `remove_player(...)` (any `DisconnectBehavior`) → graceful drop.
    ///
    /// The call starts, or joins, an asynchronous operation: `Ok` means the intent was accepted,
    /// not that the removal committed. The survivors hold their confirmed frame, agree on the
    /// target's last input, and exchange any inputs some of them miss. The removal commits only
    /// when a strict majority of the membership before the removal, target included, reports the
    /// same history (three of four, four of six; #980), so neither half of an even split can remove
    /// the other. In a two-player session the one survivor suffices, and the removal may commit
    /// during this call.
    ///
    /// Keep calling [`Self::poll_remote_clients`] to drive the operation, and keep advancing and
    /// processing requests after the drop events: the next [`Self::advance_frame`] may return a
    /// rollback that applies the agreed input.
    ///
    /// The [coordinated removal notes] describe the protocol, including concurrent removals and an
    /// unreachable coordinator.
    ///
    /// # Outcome
    ///
    /// On commit, the session emits one [`FortressEvent::PeerDropped`] per player handle at the
    /// dropped address, then one [`FortressEvent::Disconnected`] in the same batch. An address can
    /// host several players, such as couch co-op behind one socket, and all of them are removed.
    /// Their inputs stay frozen at the agreed last value.
    ///
    /// If too few participants remain for that majority, histories conflict, a resource limit is
    /// hit, or the operation times out, the removal fails closed: the session returns to
    /// [`SessionState::Synchronizing`] and no `PeerDropped` arrives. Report or rebuild the session
    /// then, instead of waiting. The timeout is two seconds. A participant that has gone silent can
    /// extend it, but never past `disconnect_timeout` plus one second (#984).
    ///
    /// A removal accepted during initial synchronization has no `Running` state to fall back from.
    /// Allow one timeout for each operation queued ahead of it, one for its own, and one poll
    /// interval, where a timeout is at most the larger of two seconds and `disconnect_timeout` plus
    /// one second. If neither the drop events nor [`SessionState::Running`] arrive by then, rebuild
    /// the session.
    ///
    /// To order several removals yourself, wait for one removal's `PeerDropped`/`Disconnected`
    /// events before you request the next.
    ///
    /// # Hot-join
    ///
    /// With the `hot-join` feature:
    ///
    /// - On a session that serves hot-joins (`SessionBuilder::with_hot_join`), a removed slot
    ///   becomes reserved again, so a peer can refill it from the same address with
    ///   `SessionBuilder::start_hot_join_session`. Otherwise the slot stays dropped. If the address
    ///   held several players, none of their slots can be refilled: a joiner fills exactly one slot,
    ///   so the host turns it away.
    /// - If the slot is in the middle of a hot-join reactivation, the call first closes that
    ///   attempt. Without evidence that the join committed, the slot's frozen state is restored and
    ///   the call typically reports the slot as already removed. With it, the removal applies to
    ///   the live slot. See [`halt_and_disconnect`](Self::halt_and_disconnect).
    /// - A joiner that has not applied its snapshot queues the removal until it does. If the
    ///   snapshot already shows the target dropped, the removal is satisfied without a
    ///   `PeerDropped`. If the join ends first, the removal is lost with the session, so bound the
    ///   wait with the join's timeout.
    ///
    /// # Spectator endpoints at the same address
    ///
    /// Only the **Remote** endpoint at the address is removed. A `Spectator` registered at the same
    /// address keeps running until it disconnects on its own.
    ///
    /// # Difference from [`Self::halt_and_disconnect`]
    ///
    /// `halt_and_disconnect` neither freezes the input queue nor emits `PeerDropped`, and it halts
    /// this session.
    ///
    /// # Errors
    /// - Returns [`InvalidRequestKind::DisconnectInvalidHandle`] if `player_handle` is unregistered
    ///   or refers to a spectator.
    /// - Returns [`InvalidRequestKind::DisconnectLocalPlayer`] if `player_handle` refers to a local
    ///   player.
    /// - Returns [`InvalidRequestKind::PlayerAlreadyRemoved`] if `player_handle` is already marked
    ///   disconnected, whether by this method, by an automatic removal, or by
    ///   [`Self::halt_and_disconnect`].
    /// - Returns [`InvalidRequestKind::WrongProtocolState`] if the session has already failed
    ///   closed, or is a hot-join joiner that has torn down.
    /// - Returns a [`FortressError::InternalErrorStructured`] if a registered handle has no input
    ///   queue or connection status. That is a library bug; please report it.
    ///
    /// [coordinated removal notes]: https://ambiguous-interactive.github.io/fortress-rollback/specs/coordinated-removal/
    /// [`InvalidRequestKind::DisconnectInvalidHandle`]: crate::error::InvalidRequestKind::DisconnectInvalidHandle
    /// [`InvalidRequestKind::DisconnectLocalPlayer`]: crate::error::InvalidRequestKind::DisconnectLocalPlayer
    /// [`InvalidRequestKind::PlayerAlreadyRemoved`]: crate::error::InvalidRequestKind::PlayerAlreadyRemoved
    /// [`InvalidRequestKind::WrongProtocolState`]: crate::error::InvalidRequestKind::WrongProtocolState
    #[must_use = "remove_player errors should be handled"]
    pub fn remove_player(&mut self, player_handle: PlayerHandle) -> Result<(), FortressError> {
        let _violation_scope = self.scoped_violation_observer();
        // A latched ceiling is terminal. Reject before the close-first path below or an attempt can
        // change membership. Ordinary initial synchronization is not halted.
        if self.halt_confirmed_ceiling.is_some() {
            return Err(InvalidRequestKind::WrongProtocolState {
                current_state: "Halted",
                expected_state: "Running",
            }
            .into());
        }
        // A torn-down joiner can never import the snapshot epoch, so its removal could never start.
        #[cfg(feature = "hot-join")]
        if self
            .hot_join
            .joiner
            .as_ref()
            .is_some_and(|joiner| joiner.torn_down)
        {
            return Err(InvalidRequestKind::WrongProtocolState {
                current_state: "Terminated",
                expected_state: "Running",
            }
            .into());
        }
        let player_type = self.player_reg.handles.get(&player_handle).ok_or(
            InvalidRequestKind::DisconnectInvalidHandle {
                handle: player_handle,
            },
        )?;
        match player_type {
            PlayerType::Local => {
                return Err(InvalidRequestKind::DisconnectLocalPlayer {
                    handle: player_handle,
                }
                .into());
            },
            PlayerType::Spectator(_) => {
                return Err(InvalidRequestKind::DisconnectInvalidHandle {
                    handle: player_handle,
                }
                .into());
            },
            PlayerType::Remote(addr) => {
                // Close a reopened reactivation first, so the removal applies to the post-close
                // state instead of freezing the slot mid-attempt.
                #[cfg(feature = "hot-join")]
                {
                    let addr = addr.clone();
                    self.close_reopened_pending_before_user_disconnect(&addr);
                }
                #[cfg(not(feature = "hot-join"))]
                let _ = addr;
            },
        }

        let status = self
            .local_connect_status
            .get(player_handle.as_usize())
            .ok_or(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::DisconnectStatusNotFound { player_handle },
            })?;
        if status.disconnected {
            return Err(InvalidRequestKind::PlayerAlreadyRemoved {
                handle: player_handle,
            }
            .into());
        }
        self.begin_coordinated_drop(player_handle)
    }

    /// Ends this session: halts it and disconnects a remote player, with every other remote player
    /// at the same address.
    ///
    /// The session never advances again, whatever its [`DisconnectBehavior`], and emits no event for
    /// the disconnect. Peers that learn of it only from this session's connection-status gossip hold
    /// no certificate for it, so they fail closed too, whatever their own [`DisconnectBehavior`]
    /// (#1003). To drop one player and keep playing, use [`remove_player`](Self::remove_player).
    ///
    /// A spectator handle is the exception: only that spectator is disconnected, and the session
    /// keeps running.
    ///
    /// # Spectator endpoints at the same address
    ///
    /// Only the endpoint `player_handle` refers to is disconnected. A Remote and a `Spectator`
    /// registered at the same address are independent, and the other one keeps running.
    ///
    /// # In-flight hot-join reactivation (hot-join feature)
    ///
    /// If the mesh is refilling the slot and this session has reopened it, the call first closes
    /// that attempt, then applies the disconnect to the result:
    ///
    /// - Without evidence that the join committed, the slot's frozen state is restored, and the
    ///   call typically reports the slot as already disconnected.
    /// - With evidence (this session confirmed the activation frame, or a peer's gossip shows the
    ///   slot dropped at or past it), the join counts as committed and the live slot is dropped.
    ///
    /// A slot is therefore never frozen mid-attempt, which other survivors would misread as proof
    /// of a commit. [`remove_player`](Self::remove_player) follows the same rule.
    ///
    /// # Errors
    /// - Returns [`InvalidRequestKind::DisconnectInvalidHandle`] if `player_handle` is not a
    ///   registered handle.
    /// - Returns [`InvalidRequestKind::DisconnectLocalPlayer`] if `player_handle` refers to a local
    ///   player.
    /// - Returns [`InvalidRequestKind::AlreadyDisconnected`] if `player_handle` was already
    ///   disconnected.
    /// - Returns a [`FortressError::InternalErrorStructured`] if a registered remote handle has no
    ///   connection status. That is a library bug; please report it.
    ///
    /// [`InvalidRequestKind::DisconnectInvalidHandle`]: crate::error::InvalidRequestKind::DisconnectInvalidHandle
    /// [`InvalidRequestKind::DisconnectLocalPlayer`]: crate::error::InvalidRequestKind::DisconnectLocalPlayer
    /// [`InvalidRequestKind::AlreadyDisconnected`]: crate::error::InvalidRequestKind::AlreadyDisconnected
    #[must_use = "disconnect errors should be handled"]
    pub fn halt_and_disconnect(
        &mut self,
        player_handle: PlayerHandle,
    ) -> Result<(), FortressError> {
        let _violation_scope = self.scoped_violation_observer();
        match self.player_reg.handles.get(&player_handle) {
            None => Err(InvalidRequestKind::DisconnectInvalidHandle {
                handle: player_handle,
            }
            .into()),
            Some(PlayerType::Local) => Err(InvalidRequestKind::DisconnectLocalPlayer {
                handle: player_handle,
            }
            .into()),
            Some(PlayerType::Remote(addr)) => {
                // Close a reopened reactivation first, as in `remove_player`.
                #[cfg(feature = "hot-join")]
                {
                    let addr = addr.clone();
                    self.close_reopened_pending_before_user_disconnect(&addr);
                }
                #[cfg(not(feature = "hot-join"))]
                let _ = addr;
                let status = self
                    .local_connect_status
                    .get(player_handle.as_usize())
                    .ok_or(FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::DisconnectStatusNotFound { player_handle },
                    })?;
                if !status.disconnected {
                    let result = self.disconnect_player_with_policy(
                        player_handle,
                        None,
                        DisconnectBehavior::Halt,
                        DisconnectEventPolicy::Suppress,
                        GracefulDropFailurePolicy::DisconnectAndHalt,
                        RemoteDisconnectNotification::UserRequested,
                    );
                    return result;
                }
                Err(InvalidRequestKind::AlreadyDisconnected {
                    handle: player_handle,
                }
                .into())
            },
            Some(PlayerType::Spectator(addr)) => {
                let endpoint = self.player_reg.spectators.get_mut(addr).ok_or(
                    FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::EndpointNotFoundForSpectator { player_handle },
                    },
                )?;
                endpoint.disconnect();
                self.disconnect_player_at_frame(player_handle, Frame::NULL);
                Ok(())
            },
        }
    }

    /// Returns a [`NetworkStats`] struct that gives information about the quality of the network connection.
    ///
    /// The returned struct includes:
    /// - Network quality metrics (ping, send queue length, and UDP-equivalent
    ///   offered demand)
    /// - Frame advantage/disadvantage relative to the peer
    /// - **Checksum comparison data** for desync detection
    ///
    /// # Checksum Fields
    ///
    /// The checksum fields (`last_compared_frame`, `local_checksum`, `remote_checksum`,
    /// `checksums_match`) are populated when desync detection is enabled and at least
    /// one checksum comparison has occurred. Use these to detect game state divergence.
    ///
    /// # Errors
    /// - Returns a [`FortressError`] if the handle does not refer to a remote player or spectator.
    /// - Returns a [`FortressError`] if the session is not connected to other clients yet.
    pub fn network_stats(
        &self,
        player_handle: PlayerHandle,
    ) -> Result<NetworkStats, FortressError> {
        let mut stats = match self.player_reg.handles.get(&player_handle) {
            Some(PlayerType::Remote(addr)) => match self.player_reg.remotes.get(addr) {
                Some(endpoint) => endpoint.network_stats()?,
                None => {
                    return Err(FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::EndpointNotFoundForRemote { player_handle },
                    });
                },
            },
            Some(PlayerType::Spectator(addr)) => match self.player_reg.spectators.get(addr) {
                Some(endpoint) => endpoint.network_stats()?,
                None => {
                    return Err(FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::EndpointNotFoundForSpectator { player_handle },
                    });
                },
            },
            _ => {
                return Err(InvalidRequestKind::NotRemotePlayerOrSpectator {
                    handle: player_handle,
                }
                .into());
            },
        };

        self.populate_checksum_stats(&mut stats, player_handle);

        Ok(stats)
    }

    /// Returns a [`PeerMetrics`] snapshot of protocol-level traffic and
    /// connection metrics for one remote peer or spectator.
    ///
    /// This complements [`network_stats`](Self::network_stats) with always-on
    /// per-peer counters: exact encoded bytes and protocol messages enqueued for
    /// socket submission or delivered from the endpoint, a
    /// per-[`MessageKind`](crate::metrics::MessageKind) breakdown in each
    /// direction, input pre/post-compression totals, plus a few instantaneous
    /// connection gauges. Sent counters are offered demand, not downstream
    /// adapter or network acceptance. Unlike `network_stats`, this method does
    /// not require the peer to be synchronized — the counters are valid from
    /// endpoint construction.
    ///
    /// # Errors
    /// - Returns a [`FortressError`] if the handle does not refer to a remote
    ///   player or spectator.
    pub fn peer_metrics(&self, player_handle: PlayerHandle) -> Result<PeerMetrics, FortressError> {
        match self.player_reg.handles.get(&player_handle) {
            Some(PlayerType::Remote(addr)) => match self.player_reg.remotes.get(addr) {
                Some(endpoint) => Ok(endpoint.peer_metrics()),
                None => Err(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::EndpointNotFoundForRemote { player_handle },
                }),
            },
            Some(PlayerType::Spectator(addr)) => match self.player_reg.spectators.get(addr) {
                Some(endpoint) => Ok(endpoint.peer_metrics()),
                None => Err(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::EndpointNotFoundForSpectator { player_handle },
                }),
            },
            _ => Err(InvalidRequestKind::NotRemotePlayerOrSpectator {
                handle: player_handle,
            }
            .into()),
        }
    }

    /// Returns the unstable raw handshake refinement trace for one endpoint.
    ///
    /// The outer option is `None` when the builder did not enable tracing. The inner result reports
    /// a capacity overflow instead of returning a partial trace as if it were complete.
    ///
    /// # Errors
    ///
    /// Returns a structured endpoint lookup error when `player_handle` does not identify a
    /// registered remote player or spectator endpoint.
    #[cfg(feature = "trace-validation")]
    #[doc(hidden)]
    pub fn handshake_trace(
        &self,
        player_handle: PlayerHandle,
    ) -> Result<Option<Result<&[HandshakeTraceEvent], HandshakeTraceOverflow>>, FortressError> {
        match self.player_reg.handles.get(&player_handle) {
            Some(PlayerType::Remote(addr)) => self
                .player_reg
                .remotes
                .get(addr)
                .map(UdpProtocol::handshake_trace)
                .ok_or(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::EndpointNotFoundForRemote { player_handle },
                }),
            Some(PlayerType::Spectator(addr)) => self
                .player_reg
                .spectators
                .get(addr)
                .map(UdpProtocol::handshake_trace)
                .ok_or(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::EndpointNotFoundForSpectator { player_handle },
                }),
            Some(PlayerType::Local) | None => Err(InvalidRequestKind::NotRemotePlayerOrSpectator {
                handle: player_handle,
            }
            .into()),
        }
    }

    /// Activates the opt-in coordinated-drop trace recorder. It reserves its whole capacity here,
    /// so it never allocates while the session runs.
    #[cfg(feature = "trace-validation")]
    pub(crate) fn activate_coordinated_drop_trace(
        &mut self,
        capacity: usize,
    ) -> Result<(), FortressError> {
        if !(1..=MAX_COORDINATED_DROP_TRACE_EVENTS).contains(&capacity) {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "coordinated_drop_trace_capacity",
                min: 1,
                max: MAX_COORDINATED_DROP_TRACE_EVENTS as u64,
                actual: u64::try_from(capacity).unwrap_or(u64::MAX),
            }
            .into());
        }
        let recorder = CoordinatedDropTraceRecorder::try_new(capacity)?;
        self.coordinated_drop_trace = Some(Box::new(recorder));
        Ok(())
    }

    /// Returns the unstable bounded coordinated-drop refinement trace.
    ///
    /// The outer option is `None` when the builder did not enable tracing. The inner result reports
    /// a capacity overflow instead of returning a partial trace as if it were complete.
    #[cfg(feature = "trace-validation")]
    #[doc(hidden)]
    pub fn coordinated_drop_trace(
        &self,
    ) -> Option<Result<&[CoordinatedDropTraceEvent], CoordinatedDropTraceOverflow>> {
        self.coordinated_drop_trace
            .as_ref()
            .map(|recorder| recorder.result())
    }

    #[cfg(feature = "trace-validation")]
    fn coordinated_drop_trace_state(&self) -> CoordinatedDropTraceState {
        let mut state = CoordinatedDropTraceState::empty();
        if let Some(active) = self.coordinated_drop.active.as_ref() {
            state.active = true;
            state.operation = Some(active.operation.into());
            state.phase = Some(active.phase.into());
            state.local_participant = active.local_participant;
            state.authority = active
                .effective_coordinator()
                .unwrap_or(active.local_participant);
            state.quorum = u16::try_from(active.quorum).unwrap_or(u16::MAX);
            state.participant_count = u16::try_from(active.participants.len()).unwrap_or(u16::MAX);
            state.target_count = u16::try_from(active.targets.len()).unwrap_or(u16::MAX);
            state.cut = active.cut;
            state.digest = active.ready.digest();
            state.backfill_installed = active.next_backfill_chunk;
            state.committed = active.phase == CoordinatedDropPhase::Committed;
            for (participant, cut, digest) in active.ready.locked_transcripts() {
                let index = usize::from(participant);
                if let Some(slot) = state.counted.get_mut(index) {
                    *slot = true;
                    if let Some(value) = state.counted_cut.get_mut(index) {
                        *value = cut.as_i32();
                    }
                    if let Some(value) = state.counted_digest.get_mut(index) {
                        *value = digest;
                    }
                }
            }
            for (participant, cut, digest) in active.ready.provisional_transcripts() {
                let index = usize::from(participant);
                if let Some(slot) = state.provisional.get_mut(index) {
                    *slot = true;
                    if let Some(value) = state.provisional_cut.get_mut(index) {
                        *value = cut.as_i32();
                    }
                    if let Some(value) = state.provisional_digest.get_mut(index) {
                        *value = digest;
                    }
                }
            }
        }
        for (&handle, fence) in &self.coordinated_drop.committed {
            let index = handle.as_usize();
            if let Some(slot) = state.frozen.get_mut(index) {
                *slot = true;
                if let Some(value) = state.frozen_cut.get_mut(index) {
                    *value = fence.cut.as_i32();
                }
            }
        }
        state
    }

    /// Records one post-poll coordinated-drop snapshot.
    #[cfg(feature = "trace-validation")]
    fn record_coordinated_drop_trace(&mut self) {
        if self.coordinated_drop_trace.is_none() {
            return;
        }
        let observed = self.coordinated_drop_trace_state();
        if let Some(recorder) = self.coordinated_drop_trace.as_mut() {
            recorder.observe(&observed);
        }
    }

    /// See [`clock_now`].
    #[cfg(feature = "hot-join")]
    fn now(&self) -> web_time::Instant {
        clock_now(self.protocol_config.clock.as_ref())
    }

    /// Stamps when a joiner first reached `Running`. Does nothing on later calls or on a session
    /// that did not hot-join, so every joiner-activation site can call it.
    #[cfg(feature = "hot-join")]
    fn record_hot_join_activation(&mut self) {
        if self.hot_join_timing.join_started_at.is_some()
            && self.hot_join_timing.became_running_at.is_none()
        {
            self.hot_join_timing.became_running_at = Some(self.now());
        }
    }

    /// Returns hot-join handshake timing for a session that joined an
    /// in-progress game, or `None` for any session that did not hot-join (a
    /// host, or a peer that synchronized normally).
    ///
    /// The timings are measured on the injectable protocol clock (the
    /// `clock` field of [`ProtocolConfig`]), so they are deterministic under the
    /// simulation harness. Available only with the `hot-join` feature.
    #[cfg(feature = "hot-join")]
    #[must_use]
    pub fn hot_join_metrics(&self) -> Option<HotJoinMetrics> {
        let started = self.hot_join_timing.join_started_at?;
        let (completed, millis_to_running) = match self.hot_join_timing.became_running_at {
            Some(end) => (
                true,
                u64::try_from(end.saturating_duration_since(started).as_millis())
                    .unwrap_or(u64::MAX),
            ),
            None => (false, 0),
        };
        Some(HotJoinMetrics {
            completed,
            polls_to_running: self.hot_join_timing.polls_while_joining,
            millis_to_running,
        })
    }

    /// Fills the checksum fields from the newest frame both sides have a comparable checksum for.
    fn populate_checksum_stats(&self, stats: &mut NetworkStats, player_handle: PlayerHandle) {
        let Some(player_type) = self.player_reg.handles.get(&player_handle) else {
            return;
        };
        let addr = match player_type {
            PlayerType::Remote(addr) => addr,
            _ => return,
        };
        let Some(remote) = self.player_reg.remotes.get(addr) else {
            return;
        };

        let mut latest_compared_frame: Option<Frame> = None;
        let mut latest_local: Option<u128> = None;
        let mut latest_remote: Option<u128> = None;

        for (&frame, &local_cs) in &self.local_checksum_history {
            if let Some(&remote_cs) = remote.pending_checksums.get(&frame) {
                let Some(local_token) = self.checksum_basis.history_token_for(frame) else {
                    continue;
                };
                if local_token != remote.pending_checksum_basis_token(frame) {
                    continue;
                }
                if latest_compared_frame.is_none_or(|f| frame > f) {
                    latest_compared_frame = Some(frame);
                    latest_local = Some(local_cs);
                    latest_remote = Some(remote_cs);
                }
            }
        }

        stats.last_compared_frame = latest_compared_frame;
        stats.local_checksum = latest_local;
        stats.remote_checksum = latest_remote;
        stats.checksums_match = match (latest_local, latest_remote) {
            (Some(local), Some(remote)) => Some(local == remote),
            _ => None,
        };
    }

    /// Returns the highest confirmed frame where all inputs have been received.
    ///
    /// A "confirmed frame" means all players' inputs for that frame have been received
    /// and will not be rolled back. The game state at this frame is **locally correct**
    /// based on the inputs received.
    ///
    /// # Important: This Does NOT Guarantee Synchronization
    ///
    /// **Do NOT use this method alone to determine when to terminate a session.**
    ///
    /// This method tells you "inputs are confirmed locally" but does **not** mean:
    /// - Both peers have simulated to the same frame
    /// - Game state matches between peers
    /// - The session is safe to terminate
    ///
    /// Peers run asynchronously. When peer A's `confirmed_frame()` returns 100, peer B
    /// might still be at frame 80. If peer A terminates, peer B will continue processing
    /// more frames, leading to different final states.
    ///
    /// # Correct Termination Pattern
    ///
    /// Use [`sync_health`](Self::sync_health) in addition to `confirmed_frame()`:
    ///
    /// ```ignore
    /// // WRONG: Terminating based on confirmed_frame alone
    /// if session.confirmed_frame() >= target_frames {
    ///     break; // Dangerous! Peers may be at different frames!
    /// }
    ///
    /// // CORRECT: Use sync_health to verify peer synchronization
    /// if session.confirmed_frame() >= target_frames {
    ///     match session.sync_health(peer_handle) {
    ///         Some(SyncHealth::InSync) => break, // Safe to exit
    ///         Some(SyncHealth::DesyncDetected { .. }) => panic!("Desync!"),
    ///         _ => continue, // Keep polling until sync status is known
    ///     }
    /// }
    /// ```
    ///
    /// # Valid Uses
    ///
    /// - Knowing which frames are safe to discard from rollback history
    /// - Computing checksums over confirmed game state
    /// - Delta compression (older confirmed state won't change)
    /// - Progress reporting to users
    ///
    /// # With three or more players
    ///
    /// Each connected remote slot counts as the minimum of what this session received and what
    /// every running remote peer reports having received, so the value trails local receipt by
    /// about one gossip delivery, and by more under asymmetric loss. This keeps the confirmed frame
    /// from passing a frame at which the mesh may later agree to freeze a dropping peer. With two
    /// players a remote slot normally counts as the local receipt; just after a hot-join the value
    /// can briefly be [`Frame::NULL`].
    ///
    /// Once this session marks a slot disconnected, only the peers' reports count for it, until the
    /// whole mesh agrees and the slot no longer counts. The [confirmed-frame fold notes] explain
    /// the design.
    ///
    /// [confirmed-frame fold notes]: https://ambiguous-interactive.github.io/fortress-rollback/specs/confirmed-frame-fold/
    ///
    /// # Non-monotonicity
    ///
    /// The reported value is no longer guaranteed monotonic across calls: a
    /// gossiped adopt/min can lower a folded term, and fold membership changes
    /// (an endpoint starting, stopping, or a slot re-entering the minimum on
    /// hot-join reactivation) can transiently lower the result relative to an
    /// earlier call. Callers must not assume `confirmed_frame()` never
    /// decreases. After any fail-closed transition, the value is permanently
    /// capped at the pre-transition bound, and at the first frame a rollback
    /// still pending at the transition would have re-simulated: the session
    /// never runs that rollback, so the states after that frame stay
    /// speculative. Rebuilding the session is the recovery boundary.
    /// Fail-closed transitions include a removed peer observing its own
    /// removal, an explicit [`DisconnectBehavior::Halt`] drop, an error while
    /// applying disconnect knowledge, a hot-join disconnect fold below the
    /// snapshot baseline, a correction that starts before the earliest frame
    /// this session can still roll back to, and an error after an advance already completed a
    /// rollback. In that last case, for a hot-join disconnect fold below the
    /// baseline, and for a removal the other peers applied at a frame this
    /// session had already confirmed past, the application never receives the
    /// correction. The value then stops at the last frame whose state and inputs
    /// match the other peers. A disconnect the session learns of after the
    /// transition can lower the cap further.
    ///
    /// # 2-peer hot-join hosts
    ///
    /// While a 2-peer session holds a reserved slot it can serve, the value
    /// stays below the earliest frame a serve could activate the slot at: the
    /// last saved frame, or just past the departed player's last frame after
    /// a graceful drop. A join re-simulates from that frame with the joiner's
    /// inputs, so frames past it are not final yet even though every input the
    /// session waits for has arrived. The value therefore trails the current
    /// frame, typically by two frames and by up to `max_prediction + 1` under
    /// [`SaveMode::Sparse`]. It advances only as the session saves, so
    /// an application that stops calling [`advance_frame`](Self::advance_frame)
    /// does not see its last simulated frames confirm until it resumes or the
    /// slot is filled. N-peer sessions are unaffected (#1046).
    #[must_use]
    pub fn confirmed_frame(&self) -> Frame {
        let fold = self.confirmed_frame_fold();
        self.below_two_peer_activation(
            self.halted_final_frame()
                .map_or(fold, |frame| std::cmp::min(fold, frame)),
        )
    }

    /// The fold behind [`confirmed_frame`](Self::confirmed_frame), without its caps: the 2-peer
    /// hot-join one and [`Self::halted_final_frame`]. The session's own machinery runs on
    /// this value. The hot-join cap applies to what is reported as final to the application, the
    /// spectators or the replay (#1037, #1046); the other applies to the application only (#1138).
    fn confirmed_frame_fold(&self) -> Frame {
        // The public accessor reaches this directly, and the all-disconnected fallback below can
        // report a violation. A nested scope joins the open clock lease (#1036).
        let _violation_scope = self.scoped_violation_observer();
        #[cfg(test)]
        self.confirmed_frame_folds
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // The relay gate and the fold endpoints do not depend on the slot, so one walk finds both
        // (#896). Past the inline capacity the slots walk the endpoint map instead, so the list
        // never allocates.
        //
        // `slot_round_incomplete` needs an unfresh endpoint, so when every floor round is fresh no
        // slot can be held and the per-slot walk is skipped (#986).
        let mut collected: SmallVec<[&UdpProtocol<T>; FOLD_ENDPOINTS_INLINE]> = SmallVec::new();
        let mut collected_all = true;
        let mut any_round_unfresh = false;
        let relay_topology = self.relay_topology_visiting_fold_endpoints(|endpoint| {
            any_round_unfresh |= !endpoint.floor_round_is_fresh();
            if collected.len() < FOLD_ENDPOINTS_INLINE {
                collected.push(endpoint);
            } else {
                collected_all = false;
            }
        });
        let round_hold_possible = relay_topology && any_round_unfresh;
        #[cfg(test)]
        let collected_all = collected_all
            && !self
                .confirmed_frame_map_walk
                .load(std::sync::atomic::Ordering::Relaxed);
        let inline_endpoints = collected_all.then_some(collected);
        #[cfg(test)]
        if inline_endpoints.is_some() {
            self.confirmed_frame_inline_folds
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let mut confirmed_frame = Frame::new(i32::MAX);

        for (idx, con_stat) in self.local_connect_status.iter().enumerate() {
            let handle = PlayerHandle::new(idx);
            if self.player_reg.is_local_player(handle) {
                // Local players can never be disconnected, so this slot always counts.
                confirmed_frame = std::cmp::min(confirmed_frame, con_stat.last_frame);
            } else if let Some(bound) = match &inline_endpoints {
                Some(endpoints) => self.remote_slot_confirmed_bound_with_topology(
                    handle,
                    con_stat,
                    relay_topology,
                    endpoints.iter().copied(),
                ),
                None => self.remote_slot_confirmed_bound_with_topology(
                    handle,
                    con_stat,
                    relay_topology,
                    self.fold_endpoints(),
                ),
            } {
                // Post-prune hold: a relay that has not answered the current floor round reports
                // its own receipt, which may hide a departed origin's lower one. Confirming past
                // that could discard the contested window, so hold at the current confirmed frame.
                // `min` still lets a real lowering through. See "Post-prune hold" in
                // `docs/specs/confirmed-frame-fold.md`.
                let round_incomplete = self.slot_round_incomplete(handle, round_hold_possible);
                #[cfg(any(debug_assertions, feature = "paranoid"))]
                if round_incomplete != (relay_topology && self.slot_round_walk(handle)) {
                    report_violation!(
                        ViolationSeverity::Critical,
                        ViolationKind::Invariant,
                        "floor-round hold shortcut disagrees with the full walk for slot {}",
                        handle
                    );
                }
                let capped = if round_incomplete {
                    std::cmp::min(bound, self.sync_layer.last_confirmed_frame())
                } else {
                    bound
                };
                confirmed_frame = std::cmp::min(confirmed_frame, capped);
            }
            // `None`: the disconnect is mesh-agreed, and the frozen input carries the slot.
        }

        // Every slot is disconnected, which a running session should never reach.
        if confirmed_frame.as_i32() == i32::MAX {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::FrameSync,
                "No connected players found when computing confirmed_frame - returning 0 as fallback"
            );
            confirmed_frame = Frame::new(0);
        }
        let reported = self
            .halt_confirmed_ceiling
            .into_iter()
            .chain(
                self.coordinated_drop
                    .active
                    .as_ref()
                    .filter(|attempt| attempt.phase != CoordinatedDropPhase::Committed)
                    .map(|attempt| attempt.held_at),
            )
            .fold(confirmed_frame, std::cmp::min);
        self.exposed_confirmed_high_water
            .fetch_max(reported.as_i32(), Ordering::Relaxed);
        reported
    }

    /// Returns the current frame of a session.
    #[must_use]
    pub fn current_frame(&self) -> Frame {
        self.sync_layer.current_frame()
    }

    /// Returns the maximum prediction window of a session.
    #[must_use]
    pub fn max_prediction(&self) -> usize {
        self.max_prediction
    }

    /// Returns true if the session is running in lockstep mode.
    ///
    /// In lockstep mode, a session will only advance if the current frame has inputs confirmed from
    /// all other players.
    #[must_use]
    pub fn in_lockstep_mode(&mut self) -> bool {
        self.max_prediction == 0
    }

    /// Returns the current [`SessionState`] of a session.
    #[must_use]
    pub fn current_state(&self) -> SessionState {
        self.state
    }

    /// Returns all events that happened since last queried for events. When an
    /// event arrives at capacity, the oldest queued routine progress/advisory
    /// event is discarded first. If only durable events are queued, an incoming
    /// routine is discarded; an incoming durable replaces the oldest durable.
    #[must_use = "events should be handled to react to session state changes"]
    pub fn events(&mut self) -> EventDrain<'_, T> {
        // Draining starts a new overflow episode: re-arm its warning.
        self.event_discard_warned = false;
        EventDrain::from_drain(self.event_queue.drain(..))
    }

    /// Returns a snapshot of this session's cumulative [`SessionMetrics`].
    ///
    /// Cumulative counters and high-water marks are always-on and monotonic for
    /// the life of the session; current-value gauges may move in either
    /// direction. The returned snapshot is cheap to read (`Copy`). The first surface is event-queue
    /// overflow accounting: a non-zero
    /// [`events_discarded_total`](SessionMetrics::events_discarded_total) means
    /// the application is draining [`events`](Self::events) slower than they
    /// arrive and has lost notifications — see
    /// [`events_discarded_by_kind`](SessionMetrics::events_discarded_by_kind)
    /// for the per-category breakdown.
    /// [`unknown_source_packets`](SessionMetrics::unknown_source_packets)
    /// counts decoded messages ignored because their source address is not a
    /// configured remote or spectator endpoint.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let metrics = session.metrics();
    /// if metrics.events_discarded_total > 0 {
    ///     // The app is not draining events fast enough; some were lost.
    /// }
    /// ```
    pub fn metrics(&self) -> SessionMetrics {
        let mut metrics = self.metrics;
        metrics.socket = self.socket.socket_metrics();
        metrics
    }

    /// Returns current bounded-container lengths for integration diagnostics.
    pub(crate) fn container_lengths_for_tests(&self) -> (usize, usize, usize) {
        (
            self.event_queue.len(),
            self.max_event_queue_size,
            self.local_checksum_history.len(),
        )
    }

    /// Returns the confirmed inputs for all players at a specific frame.
    ///
    /// This is useful for computing deterministic checksums over confirmed game state.
    /// The returned inputs are guaranteed to be the same across all peers for the same frame,
    /// making them suitable for desync detection and verification.
    ///
    /// # Arguments
    ///
    /// * `frame` - The frame to get confirmed inputs for. Must be <= `confirmed_frame()`.
    ///
    /// # Returns
    ///
    /// A vector of inputs for each player, in player handle order (0, 1, 2, ...).
    /// Returns an error if the frame is not confirmed yet or has been discarded.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let confirmed = session.confirmed_frame();
    /// if confirmed.as_i32() >= 100 {
    ///     let inputs = session.confirmed_inputs_for_frame(Frame::new(100))?;
    ///     // These inputs are deterministic across all peers
    ///     let checksum = compute_checksum(&inputs);
    /// }
    /// ```
    #[must_use = "confirmed inputs should be used for game state computation"]
    pub fn confirmed_inputs_for_frame(&self, frame: Frame) -> Result<Vec<T::Input>, FortressError> {
        let confirmed_frame = self.confirmed_frame();
        if frame > confirmed_frame {
            return Err(FortressError::InvalidFrameStructured {
                frame,
                reason: InvalidFrameReason::NotConfirmed { confirmed_frame },
            });
        }
        self.sync_layer
            .confirmed_inputs(frame, &self.local_connect_status)
            .map(|inputs| inputs.into_iter().map(|pi| pi.input).collect())
    }

    /// Returns the number of players added to this session
    #[must_use]
    pub fn num_players(&self) -> usize {
        self.player_reg.num_players()
    }

    /// Return the number of spectators currently registered
    #[must_use]
    pub fn num_spectators(&self) -> usize {
        self.player_reg.num_spectators()
    }

    /// Returns `true` if replay recording is enabled for this session.
    ///
    /// Recording is enabled via [`SessionBuilder::with_recording`].
    ///
    /// # Example
    ///
    /// ```ignore
    /// if session.is_recording() {
    ///     println!("Recording inputs for replay");
    /// }
    /// ```
    ///
    /// [`SessionBuilder::with_recording`]: crate::SessionBuilder::with_recording
    #[must_use]
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Consumes this session and returns the recorded [`Replay`], if recording
    /// was enabled.
    ///
    /// Returns `Ok(Replay)` if recording was enabled via
    /// [`SessionBuilder::with_recording`], or an error if recording was not
    /// enabled.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRequestKind::NotSupported`] if recording was not enabled.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let replay = session.into_replay()?;
    /// let bytes = replay.to_bytes()?;
    /// std::fs::write("match.replay", bytes)?;
    /// ```
    ///
    /// [`SessionBuilder::with_recording`]: crate::SessionBuilder::with_recording
    pub fn into_replay(mut self) -> FortressResult<Replay<T::Input>> {
        let _violation_scope = self.scoped_violation_observer();
        // The session ends here, so no later serve can re-simulate a frame.
        self.record_deferred_replay_frames(false);
        self.finalize_pending_replay_checksums();
        self.void_halted_replay_checksums();
        self.recording
            .map(ReplayRecorder::into_replay)
            .ok_or_else(|| {
                InvalidRequestKind::NotSupported {
                    operation: "into_replay (recording not enabled)",
                }
                .into()
            })
    }

    /// Extracts the recorded [`Replay`] without consuming the session.
    ///
    /// After calling this, the session continues but recording is disabled
    /// (the recorder has been taken).
    ///
    /// With the `hot-join` feature, on a 2-peer host with a reserved slot, the
    /// replay ends before the frame a join could still activate at: a join
    /// would re-simulate the frames after it. That cap is the one
    /// [`confirmed_frame`](Self::confirmed_frame) applies, but a frame drive that fails
    /// after recording keeps what it recorded, and a later serve activates
    /// past it. [`into_replay`](Self::into_replay)
    /// ends the session, so it records everything the confirmation fold
    /// holds, which can reach past `confirmed_frame()`.
    ///
    /// After a fail-closed transition the replay can reach past
    /// `confirmed_frame()`. Rows from the last frame the session
    /// can vouch for onward carry no checksum. Frames recorded before the
    /// transition keep the inputs they were recorded with, even if a
    /// disconnect learned of later would have changed them.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRequestKind::NotSupported`] if recording was not enabled
    /// or has already been taken.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let replay = session.take_replay()?;
    /// let bytes = replay.to_bytes()?;
    /// // Session continues without recording
    /// ```
    pub fn take_replay(&mut self) -> FortressResult<Replay<T::Input>> {
        let _violation_scope = self.scoped_violation_observer();
        self.record_deferred_replay_frames(true);
        self.finalize_pending_replay_checksums();
        self.void_halted_replay_checksums();
        self.recording
            .take()
            .map(ReplayRecorder::into_replay)
            .ok_or_else(|| {
                InvalidRequestKind::NotSupported {
                    operation: "take_replay (recording not enabled or already taken)",
                }
                .into()
            })
    }

    /// The lowest frame a rollback can have re-simulated: only cells still in the saved-state ring
    /// can hold a correction.
    fn replay_refresh_window_floor(&self) -> Frame {
        Frame::new(
            self.sync_layer
                .current_frame()
                .as_i32()
                .saturating_sub(i32::try_from(self.max_prediction).unwrap_or(i32::MAX))
                .max(0),
        )
    }

    /// Clears the recorded checksums a halted session cannot vouch for: those from
    /// [`Self::halted_final_frame`] on (#933, #1138).
    ///
    /// Those cells hold states that do not match the final inputs. Playback does not validate a
    /// frame without a checksum. The final frame's own cell was genuine; dropping it too is conservative.
    /// Runs on export, after every row and refresh is in.
    fn void_halted_replay_checksums(&mut self) {
        let (Some(mut frame), Some(recorder)) =
            (self.halted_final_frame(), self.recording.as_mut())
        else {
            return;
        };
        while frame <= self.last_recorded_frame {
            if let Ok(index) = frame.try_as_usize() {
                recorder.set_checksum(index, None);
            }
            let next = frame.saturating_next();
            if next == frame {
                break;
            }
            frame = next;
        }
    }

    /// Re-reads the saved-state checksums of frames recorded before a rollback correction executed.
    ///
    /// Call it after the application has executed the correction's requests and before newer frames
    /// overwrite the cells. A frame whose cell is gone records no checksum rather than the
    /// speculative one, so playback never fails against a checksum the session has since replaced.
    fn finalize_pending_replay_checksums(&mut self) {
        let Some(lowest_dirty_frame) = self.pending_replay_checksum_refresh.take() else {
            return;
        };
        if self.recording.is_none() {
            return;
        }

        // The ring bounds this walk however far down the rollback target was gossiped. An export
        // may also cover confirmed frames this peer has not simulated; they have no cell and stay
        // `None`.
        let mut frame = lowest_dirty_frame.max(self.replay_refresh_window_floor());
        let end = self.last_recorded_frame;
        while frame <= end {
            let checksum = self
                .sync_layer
                .saved_state_by_frame(frame)
                .and_then(|cell| cell.checksum());
            if let (Ok(index), Some(recorder)) = (frame.try_as_usize(), self.recording.as_mut()) {
                recorder.set_checksum(index, checksum);
            }
            let next = frame.saturating_next();
            if next == frame {
                break;
            }
            frame = next;
        }
    }

    /// Records confirmed inputs up to the given frame, but only for frames already simulated.
    ///
    /// A frame's checksum exists only after the application handled its `SaveGameState`. With input
    /// delay the confirmed frame runs ahead of the current one, and recording those frames early
    /// stored `None` checksums that nothing refreshed (#895). Their inputs stay queued, because
    /// discarding never passes the last requested frame, so a later advance or the replay export
    /// records them.
    fn record_confirmed_inputs(&mut self, confirmed_frame: Frame) {
        self.replay_confirmed_bound = self.replay_confirmed_bound.max(confirmed_frame);
        // Lockstep never fills the saved-state ring, so deferring gains nothing there and narrows
        // the margin before a deferred frame's input slot is overwritten.
        let last_frame = if self.max_prediction == 0 {
            confirmed_frame
        } else {
            confirmed_frame.min(self.sync_layer.current_frame().saturating_prev())
        };
        self.record_confirmed_inputs_through(self.below_two_peer_activation(last_frame));
    }

    /// Caps a frame about to become final for spectators, the replay or the public accessors below
    /// the earliest frame a 2-peer hot-join serve could still activate a reserved slot at (#1037,
    /// #1046). The players would re-simulate from there with the joiner's inputs.
    ///
    /// A serve activates at `last_saved_frame`, and never at or below the slot's own freeze, so the
    /// cap is the lowest `max(last_saved_frame - 1, freeze)` over the reserved slots. An N-peer
    /// serve activates differently and is not capped. See "Frames a 2-peer serve can still
    /// re-simulate" in `docs/specs/hot-join-lifecycle.md`.
    #[cfg_attr(not(feature = "hot-join"), allow(clippy::unused_self))]
    pub(super) fn below_two_peer_activation(&self, frame: Frame) -> Frame {
        #[cfg(feature = "hot-join")]
        if !self.hot_join.reserved_slots.is_empty() && self.player_reg.remotes.len() <= 1 {
            let before_last_save = self.sync_layer.last_saved_frame().saturating_prev();
            let earliest_activation_floor = self
                .hot_join
                .reserved_slots
                .iter()
                .map(|handle| {
                    let freeze = self
                        .local_connect_status
                        .get(handle.as_usize())
                        .map_or(Frame::NULL, |status| status.last_frame);
                    std::cmp::max(before_last_save, freeze)
                })
                .min()
                .unwrap_or(before_last_save);
            return std::cmp::max(frame.min(earliest_activation_floor), Frame::NULL);
        }
        frame
    }

    /// The last frame a halted session can vouch for, if it is missing a correction (#1138). The
    /// states after it stay speculative, and so may the inputs.
    ///
    /// For a pending rollback that is its first frame: the state there is right, and
    /// `confirmed_inputs` already returns what the rollback would re-simulate with, for a legacy
    /// `Halt` drop too (blank in both). It is read live, because gossip can lower a freeze after
    /// the halt.
    fn halted_final_frame(&self) -> Option<Frame> {
        self.halt_confirmed_ceiling?;
        let pending_rollback = self
            .sync_layer
            .check_simulation_consistency(self.disconnect_frame);
        self.halt_final_frame
            .into_iter()
            .chain((!pending_rollback.is_null()).then_some(pending_rollback))
            .min()
    }

    /// Records that a halting session can vouch for no frame after `frame` (#1138).
    pub(super) fn cap_halted_confirmation(&mut self, frame: Frame) {
        self.halt_final_frame = Some(
            self.halt_final_frame
                .map_or(frame, |existing| std::cmp::min(existing, frame)),
        );
    }

    /// Records the confirmed frames an advance deferred because it had not simulated them (#895).
    /// Frames still not simulated record no checksum. The current fold bounds this, so a frame
    /// whose confirmation was rolled back is left out. If the session continues, so are frames a
    /// 2-peer hot-join serve could still re-simulate (#1037).
    fn record_deferred_replay_frames(&mut self, session_continues: bool) {
        let mut bound = self.replay_confirmed_bound.min(self.confirmed_frame_fold());
        if session_continues {
            bound = self.below_two_peer_activation(bound);
        }
        self.record_confirmed_inputs_through(bound);
    }

    /// Records every frame after the last recorded one through `last_frame`, with its saved-state
    /// checksum if the cell is still buffered. A frame whose inputs are gone records a skipped
    /// placeholder, so frame indices stay aligned.
    ///
    /// Every caller already bounds `last_frame` by the confirmation fold, so this reads the sync
    /// layer directly instead of re-running the fold per frame (#937).
    fn record_confirmed_inputs_through(&mut self, last_frame: Frame) {
        let Some(recorder) = self.recording.as_mut() else {
            return;
        };
        let mut frame = self.last_recorded_frame.saturating_next();
        while frame <= last_frame {
            match self
                .sync_layer
                .confirmed_inputs(frame, &self.local_connect_status)
            {
                Ok(inputs) => {
                    let checksum = self
                        .sync_layer
                        .saved_state_by_frame(frame)
                        .and_then(|cell| cell.checksum());
                    recorder.record_frame(
                        inputs.into_iter().map(|input| input.input).collect(),
                        checksum,
                    );
                },
                Err(err) => {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::InputQueue,
                        "record_confirmed_inputs: failed to get inputs for frame {} (skipping): {}",
                        frame,
                        err
                    );
                    if let Err(error) = recorder.record_skipped_frame() {
                        report_violation!(
                            ViolationSeverity::Error,
                            ViolationKind::InternalError,
                            "Failed to record skipped replay frame {}: {}",
                            frame,
                            error
                        );
                    }
                },
            }
            self.last_recorded_frame = frame;
            frame = frame.saturating_next();
        }
    }

    /// Returns the estimated local frame advantage used for pacing.
    ///
    /// A positive value means the local session is ahead and should slow or skip
    /// bounded simulation opportunities. A negative value means the local
    /// session is behind. Zero means no nonzero signed aggregate is currently
    /// visible at integer-frame precision; zero does not prove peer alignment.
    /// In a mesh this is the maximum across connected remote endpoints, not an
    /// authoritative peer-frame difference.
    ///
    /// Each endpoint ages its last received remote frame using `RTT/2`, which
    /// assumes symmetric one-way delay. Asymmetric paths can therefore bias this
    /// advisory estimate; measure and bound pacing behavior rather than treating
    /// a negative value as an instruction for unbounded catch-up.
    #[must_use]
    pub fn frames_ahead(&self) -> i32 {
        self.frames_ahead
    }

    /// Adjusts the input delay for a local player at runtime.
    ///
    /// A small fixed delay (1-3 frames) reduces how often inputs are mispredicted. Call this in
    /// response to [`FortressEvent::InputDelayRecommendation`] events or your own heuristics.
    ///
    /// # Mid-session behavior
    ///
    /// - You can **increase** the delay. The player's most recent input is repeated across the new
    ///   gap, both locally and toward every remote peer, so the input sequence has no holes.
    /// - You **cannot decrease** it once inputs have been added, because that would drop inputs
    ///   that may already have been sent.
    /// - An increase needs **exactly one local player on this peer**. With more, set the delay
    ///   before adding any input (typically with [`SessionBuilder::with_input_delay`]): all local
    ///   players share one packet per frame, and the others have not produced their inputs for the
    ///   gap yet.
    ///
    /// # Hot-join interaction (`hot-join` feature)
    ///
    /// - A host that serves hot-joins in a mesh of 3 or more machines needs delay 0 to serve. While
    ///   the delay is higher it refuses each join request with a Warning violation. Running peers
    ///   are unaffected, but once inputs have been added the delay cannot go back down, so joins do
    ///   not resume. A 2-machine host is unaffected.
    /// - A session built with `start_hot_join_session` rejects a non-zero delay while it is
    ///   `HotJoining`, because applying the snapshot needs delay 0 (#953, #963). Once it is
    ///   `Running`, increases work as usual.
    ///
    /// # Errors
    /// - Returns [`FortressError`] if `player_handle` is not a registered local player.
    /// - Returns [`FortressError`] (`NotSupported`) if `delay` is non-zero while the session is
    ///   `HotJoining` (`hot-join` feature).
    /// - Returns [`FortressError`] (`FrameDelayTooLarge`) if `delay` exceeds `queue_length - 1`.
    /// - Returns [`FortressError`] (`ConfigValueOutOfRange`) if `max_prediction + delay` exceeds
    ///   `queue_length - 1`.
    /// - Returns [`FortressError`] (`InputDelayDecreaseUnsupported`) if `delay` is less than the
    ///   current delay and inputs have already been added.
    /// - Returns [`FortressError`] (`InputDelayMidSessionMultiLocalUnsupported`) for a mid-session
    ///   increase with more than one local player.
    /// - Returns [`FortressError`] (`InputDelayMidSessionPendingOutputFull`) if a remote's
    ///   pending-output buffer has no room for the gap frames under `pending_output_limit`.
    /// - Any other error means a broken internal invariant. That is a library bug; please report
    ///   it.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use fortress_rollback::{
    ///     Config, FortressError, FortressEvent, P2PSession, PlayerHandle,
    /// };
    ///
    /// fn apply_recommendations<C: Config>(
    ///     session: &mut P2PSession<C>,
    /// ) -> Result<(), FortressError> {
    ///     // Collect recommendations first to avoid simultaneous mutable borrows
    ///     // of the session via events() and set_input_delay().
    ///     let recommendations: Vec<(PlayerHandle, usize)> = session
    ///         .events()
    ///         .filter_map(|event| match event {
    ///             FortressEvent::InputDelayRecommendation {
    ///                 player_handle,
    ///                 suggested_delay,
    ///                 ..
    ///             } => Some((player_handle, suggested_delay)),
    ///             _ => None,
    ///         })
    ///         .collect();
    ///     for (handle, delay) in recommendations {
    ///         session.set_input_delay(handle, delay)?;
    ///     }
    ///     Ok(())
    /// }
    /// ```
    ///
    /// [`FortressEvent::InputDelayRecommendation`]: crate::FortressEvent::InputDelayRecommendation
    /// [`SessionBuilder::with_input_delay`]: crate::SessionBuilder::with_input_delay
    pub fn set_input_delay(
        &mut self,
        player_handle: PlayerHandle,
        delay: usize,
    ) -> Result<(), FortressError> {
        let _violation_scope = self.scoped_violation_observer();
        if !self.player_reg.is_local_player(player_handle) {
            return Err(InvalidRequestKind::NotLocalPlayer {
                handle: player_handle,
            }
            .into());
        }
        // Applying the snapshot positions every queue for delay 0 (#953).
        #[cfg(feature = "hot-join")]
        if self.state == SessionState::HotJoining && delay != 0 {
            return Err(InvalidRequestKind::NotSupported {
                operation: "set_input_delay with a non-zero delay while HotJoining (hot-join requires input delay 0 until the joiner runs)",
            }
            .into());
        }

        let queue_length = self.sync_layer.max_frame_delay().saturating_add(1);
        let storage_span = self.max_prediction.saturating_add(delay);
        let max_storage_span = queue_length.saturating_sub(1);
        if delay > max_storage_span {
            return Err(InvalidRequestKind::FrameDelayTooLarge {
                delay,
                max_delay: max_storage_span,
            }
            .into());
        }
        if storage_span > max_storage_span {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "max_prediction + input_delay",
                min: 0,
                max: u64::try_from(max_storage_span).unwrap_or(u64::MAX),
                actual: u64::try_from(storage_span).unwrap_or(u64::MAX),
            }
            .into());
        }

        let current_delay = self.sync_layer.frame_delay(player_handle)?;
        let prev_last_added = self.sync_layer.last_added_frame(player_handle)?;

        // Only a mid-session increase needs gap-fill on the protocol layer; the input queue handles
        // the other cases alone.
        let mid_session_increase = !prev_last_added.is_null()
            && delay > current_delay
            && delay <= self.sync_layer.max_frame_delay();

        if mid_session_increase {
            // See the rustdoc.
            let local_players = self.player_reg.num_local_players();
            if local_players > 1 {
                return Err(
                    InvalidRequestKind::InputDelayMidSessionMultiLocalUnsupported { local_players }
                        .into(),
                );
            }
            // Check that every remote has room before mutating the input queue. Spectators get
            // confirmed inputs through a separate stream.
            let delta = delay - current_delay;
            let mut min_capacity = usize::MAX;
            for endpoint in self.player_reg.remotes.values() {
                // One gap-fill entry would start a withheld stream (#1057). The reopen backfills
                // these frames from the input queue.
                #[cfg(feature = "hot-join")]
                if self.hot_join.withholds_inputs_from_reserved(endpoint) {
                    continue;
                }
                min_capacity =
                    std::cmp::min(min_capacity, endpoint.pending_output_capacity_remaining());
            }
            if delta > min_capacity {
                return Err(InvalidRequestKind::InputDelayMidSessionPendingOutputFull {
                    delta,
                    capacity: min_capacity,
                }
                .into());
            }
        }

        self.sync_layer.set_frame_delay(player_handle, delay)?;

        if !mid_session_increase {
            return Ok(());
        }

        let new_last_added = self.sync_layer.last_added_frame(player_handle)?;
        let mut frame = safe_frame_add!(prev_last_added, 1, "P2PSession::set_input_delay gap fill");
        while frame <= new_last_added {
            let player_input = self.sync_layer.confirmed_input(player_handle, frame)?;
            let mut inputs = std::collections::BTreeMap::new();
            inputs.insert(player_handle, player_input);
            for endpoint in self.player_reg.remotes.values_mut() {
                #[cfg(feature = "hot-join")]
                if self.hot_join.withholds_inputs_from_reserved(endpoint) {
                    continue;
                }
                endpoint.enqueue_replicated_input(&inputs);
            }
            frame = safe_frame_add!(frame, 1, "P2PSession::set_input_delay gap fill loop");
        }

        // Before the flush, so each Input message stamps a `last_frame` that matches its payload.
        let status = self
            .local_connect_status
            .get_mut(player_handle.as_usize())
            .ok_or(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::ConnectionStatusIndexOutOfBounds { player_handle },
            })?;
        status.last_frame = new_last_added;

        // Send the gap frames now, as an advance would.
        for endpoint in self.player_reg.remotes.values_mut() {
            endpoint.flush_pending_output(&self.local_connect_status);
            endpoint.send_all_messages(&mut self.socket);
        }

        Ok(())
    }

    /// Returns the current input delay (in frames) for a local player.
    ///
    /// # Errors
    /// - Returns [`FortressError`] if `player_handle` is not a registered local player.
    ///
    /// # Example
    ///
    /// Inspect the current delay before applying a recommendation, so that
    /// only strict increases are forwarded to [`set_input_delay`]:
    ///
    /// ```no_run
    /// use fortress_rollback::{Config, FortressError, P2PSession, PlayerHandle};
    ///
    /// fn maybe_apply_recommendation<C: Config>(
    ///     session: &mut P2PSession<C>,
    ///     local_handle: PlayerHandle,
    ///     recommended_delay: usize,
    /// ) -> Result<(), FortressError> {
    ///     let current = session.input_delay(local_handle)?;
    ///     if recommended_delay > current {
    ///         session.set_input_delay(local_handle, recommended_delay)?;
    ///     }
    ///     Ok(())
    /// }
    /// ```
    ///
    /// [`set_input_delay`]: Self::set_input_delay
    pub fn input_delay(&self, player_handle: PlayerHandle) -> Result<usize, FortressError> {
        if !self.player_reg.is_local_player(player_handle) {
            return Err(InvalidRequestKind::NotLocalPlayer {
                handle: player_handle,
            }
            .into());
        }
        self.sync_layer.frame_delay(player_handle)
    }

    /// Returns the [`DesyncDetection`] mode set for this session at creation time.
    #[must_use]
    pub fn desync_detection(&self) -> DesyncDetection {
        self.desync_detection
    }

    /// Returns a reference to the violation observer, if one was configured.
    ///
    /// While a public method that drives this session runs, every violation raised beneath it,
    /// including from low-level components, goes to this observer instead of the default
    /// `tracing`-backed one (see [`push_violation_observer`]). A [`CollectingObserver`] attached
    /// here therefore captures the violations of session operations.
    ///
    /// [`CollectingObserver`]: crate::telemetry::CollectingObserver
    /// [`push_violation_observer`]: crate::telemetry::push_violation_observer
    #[must_use]
    pub fn violation_observer(&self) -> Option<&Arc<dyn ViolationObserver>> {
        self.violation_observer.as_ref()
    }

    /// Opens a public entry point's scope; hold the guard for the whole method body.
    ///
    /// It routes every `report_violation!` beneath the call to the session's observer, if any, and
    /// opens the thread's clock lease, so the whole call shares one protocol-clock reading (#1036).
    /// Nested entry points may open it again: they share the outer reading.
    #[inline]
    fn scoped_violation_observer(&self) -> crate::clock_lease::CallScope {
        crate::clock_lease::CallScope::open(
            self.violation_observer
                .as_ref()
                .map(|observer| crate::telemetry::push_violation_observer(Arc::clone(observer))),
            self.protocol_config.clock.as_ref(),
        )
    }

    /// Returns a reference to the telemetry observer, if one is attached.
    ///
    /// In tests, the typical pattern is to keep a separate
    /// <code>Arc<[CollectingTelemetry]></code> clone and call methods on it directly,
    /// rather than going through this accessor. This method is primarily useful
    /// when you need to confirm that a telemetry observer is attached or to pass
    /// the trait object to other code.
    ///
    /// [CollectingTelemetry]: crate::telemetry::CollectingTelemetry
    #[must_use]
    pub fn telemetry(&self) -> Option<&Arc<dyn SessionTelemetry>> {
        self.telemetry.as_ref()
    }

    /// Returns the synchronization health status for a specific remote peer.
    ///
    /// This is the **primary API for checking if a session is synchronized** before
    /// termination or for ongoing desync detection. Unlike [`confirmed_frame`], which
    /// only indicates input confirmation, this method verifies that game state checksums
    /// match between peers.
    ///
    /// # Arguments
    ///
    /// * `player_handle` - The handle of the remote player to check.
    ///
    /// # Returns
    ///
    /// * `Some(SyncHealth::InSync)` - Every checksum compared so far has matched.
    /// * `Some(SyncHealth::Pending)` - No checksum comparison available yet.
    /// * `Some(SyncHealth::DesyncDetected { .. })` - Checksums differ, indicating desync.
    ///   A confirmed-frame mismatch is latched: it keeps being reported even
    ///   after the report is consumed from the pending set.
    /// * `None` - The handle doesn't refer to a remote player.
    ///
    /// # Important Anti-Pattern Warning
    ///
    /// **Do NOT use [`confirmed_frame`](Self::confirmed_frame) alone to determine
    /// when to terminate a session.** That method only indicates when rollbacks won't affect
    /// a frame - it does NOT mean both peers have simulated to the same frame.
    ///
    /// # Example
    ///
    /// ```ignore
    /// // WRONG: Using confirmed_frame for termination
    /// if session.confirmed_frame() >= target_frames {
    ///     break; // Dangerous! Peers may be at different frames!
    /// }
    ///
    /// // CORRECT: Use sync_health for safe termination
    /// if session.confirmed_frame() >= target_frames {
    ///     match session.sync_health(peer_handle) {
    ///         Some(SyncHealth::InSync) => break, // Safe to exit
    ///         Some(SyncHealth::DesyncDetected { .. }) => panic!("Desync!"),
    ///         _ => continue, // Keep polling
    ///     }
    /// }
    /// ```
    ///
    /// [`confirmed_frame`]: Self::confirmed_frame
    #[must_use]
    pub fn sync_health(&self, player_handle: PlayerHandle) -> Option<SyncHealth> {
        let player_type = self.player_reg.handles.get(&player_handle)?;
        let addr = match player_type {
            PlayerType::Remote(addr) => addr,
            _ => return None,
        };

        let remote = self.player_reg.remotes.get(addr)?;

        // A confirmed mismatch is permanent, but `compare_local_checksums_against_peers` consumes
        // its report. Without this latch an older `last_verified_frame` would make the peer look
        // `InSync`. Checked first, so no branch below can hide it.
        if let Some((frame, local_checksum, remote_checksum)) = remote.checksum_mismatch_frame {
            return Some(SyncHealth::DesyncDetected {
                frame,
                local_checksum,
                remote_checksum,
            });
        }

        if self.desync_detection == DesyncDetection::Off {
            return Some(SyncHealth::Pending);
        }

        // Catch mismatches before `compare_local_checksums_against_peers` processes them.
        for (&remote_frame, &remote_checksum) in &remote.pending_checksums {
            if remote_frame >= self.sync_layer.last_confirmed_frame() {
                continue;
            }
            if let Some(&local_checksum) = self.local_checksum_history.get(&remote_frame) {
                let Some(local_token) = self.checksum_basis.history_token_for(remote_frame) else {
                    continue;
                };
                if local_token != remote.pending_checksum_basis_token(remote_frame) {
                    continue;
                }
                if local_checksum != remote_checksum {
                    return Some(SyncHealth::DesyncDetected {
                        frame: remote_frame,
                        local_checksum,
                        remote_checksum,
                    });
                }
            }
        }

        // Per peer: a match with one remote must not vouch for another.
        if remote.last_verified_frame.is_some() {
            return Some(SyncHealth::InSync);
        }

        Some(SyncHealth::Pending)
    }

    /// Returns how many confirmed-frame checksums received from `player_handle` have **failed** to
    /// match our local checksum history.
    ///
    /// Returns `None` for a local player, a spectator, an invalid handle, or a remote whose
    /// endpoint is gone, and `Some(0)` for a connected remote that has never mismatched. The count
    /// is per peer and counts each mismatching frame, so one divergence spanning many frames counts
    /// many times. It resets only when the peer's slot is re-armed for a hot-join.
    ///
    /// # When to use it
    ///
    /// Handle a [`SyncHealth::DesyncDetected`] without crashing the process. On a *confirmed* frame
    /// it is a permanent state divergence if you trust the peers: end the session cleanly and
    /// surface diagnostics.
    ///
    /// If you do not trust the peers, a *single* mismatch may be a malicious or buggy peer sending
    /// one bad checksum. A count that **climbs** marks a peer that persistently disagrees. The
    /// library logs one advisory warning when the count crosses an internal threshold but **never
    /// ejects** the peer: with two endpoints it cannot tell which side is wrong. Use the count for
    /// your own trust policy, and quarantine a peer only if you can corroborate who is wrong.
    ///
    /// # Example
    ///
    /// ```ignore
    /// // Persistent mismatches from one peer: downgrade trust, do not crash.
    /// if let Some(n) = session.peer_checksum_mismatch_count(handle) {
    ///     if n >= 10 {
    ///         log::warn!("peer {handle:?} has {n} checksum mismatches");
    ///     }
    /// }
    /// ```
    #[must_use]
    pub fn peer_checksum_mismatch_count(&self, player_handle: PlayerHandle) -> Option<u32> {
        let PlayerType::Remote(addr) = self.player_reg.handles.get(&player_handle)? else {
            return None;
        };
        let remote = self.player_reg.remotes.get(addr)?;
        Some(remote.checksum_mismatch_count)
    }

    /// Returns `true` if every currently-**connected** remote peer shows
    /// [`SyncHealth::InSync`].
    ///
    /// This is a convenience method that checks all connected remote peers at
    /// once. Returns `false` if any connected peer is pending or has detected a
    /// desync. Returns `true` if there are no remote peers, or if every remote
    /// peer is disconnected.
    ///
    /// A gracefully dropped remote and a reserved hot-join slot without a joiner do **not** count,
    /// as in [`last_verified_frame`]. A peer that is connected but not yet verified keeps this
    /// `false`.
    ///
    /// [`last_verified_frame`]: Self::last_verified_frame
    ///
    /// # Example
    ///
    /// ```ignore
    /// // Wait until all peers are synchronized before exiting
    /// if session.confirmed_frame() >= target_frames && session.is_synchronized() {
    ///     break;
    /// }
    /// ```
    #[must_use]
    pub fn is_synchronized(&self) -> bool {
        self.player_reg
            .remote_player_handles_iter()
            .filter(|&handle| {
                self.player_reg
                    .handles
                    .get(&handle)
                    .and_then(|player_type| match player_type {
                        PlayerType::Remote(addr) => self.player_reg.remotes.get(addr),
                        _ => None,
                    })
                    .is_some_and(|remote| self.remote_is_connected(remote))
            })
            .all(|handle| matches!(self.sync_health(handle), Some(SyncHealth::InSync)))
    }

    /// Returns the highest frame for which checksums have been verified to match.
    ///
    /// This is useful for ensuring synchronization has been verified up to a
    /// specific point before terminating a session.
    ///
    /// # Returns
    ///
    /// * `Some(frame)` - The highest frame where checksums matched with **every**
    ///   currently-connected remote peer (the `min` of each connected peer's
    ///   individually-verified frame).
    /// * `None` - No checksum comparison has successfully completed with every
    ///   connected peer yet, or there are no connected remote peers.
    ///
    /// Disconnected slots and reserved-but-unjoined hot-join endpoints are
    /// excluded from the aggregation: a frozen slot that will never send a
    /// matching checksum must not force this to `None`.
    ///
    /// # Example
    ///
    /// ```ignore
    /// // Ensure we've verified sync up to the target before exiting
    /// let target = Frame::new(100);
    /// if let Some(verified) = session.last_verified_frame() {
    ///     if verified >= target {
    ///         // Safe to terminate - verified sync at target frame
    ///     }
    /// }
    /// ```
    #[must_use]
    pub fn last_verified_frame(&self) -> Option<Frame> {
        let mut min_verified: Option<Frame> = None;
        let mut any_connected = false;
        for remote in self.player_reg.remotes.values() {
            if !self.remote_is_connected(remote) {
                continue;
            }
            any_connected = true;
            let frame = remote.last_verified_frame?;
            min_verified = Some(match min_verified {
                Some(current) => std::cmp::min(current, frame),
                None => frame,
            });
        }
        if any_connected {
            min_verified
        } else {
            None
        }
    }

    /// The activation frame `F` of this session's own applied hot-join, or `None`. A 2-peer joiner
    /// loads at `F`; an N-peer joiner loads at `S` and bridges to `F = S + 1`.
    #[cfg(feature = "hot-join")]
    fn hot_join_joiner_activation_frame(&self) -> Option<Frame> {
        let joiner = self.hot_join.joiner.as_ref()?;
        let applied = joiner.applied_frame?;
        if joiner.npeer {
            Some(safe_frame_add!(
                applied,
                1,
                "P2PSession::hot_join_joiner_activation_frame"
            ))
        } else {
            Some(applied)
        }
    }

    /// Whether a `JoinCommitted`/`JoinAborted` is a straggler of this session's own applied join:
    /// it names this joiner's slot at or below its activation frame. No later attempt for the slot
    /// can exist while this session holds it live. Such messages are counted in
    /// [`SessionMetrics::hot_join_lifecycle_messages_ignored`] instead of each raising a Warning.
    #[cfg(feature = "hot-join")]
    fn is_own_concluded_attempt_straggler(&self, handle: usize, frame: Frame) -> bool {
        let Some(activation) = self.hot_join_joiner_activation_frame() else {
            return false;
        };
        self.hot_join
            .joiner
            .as_ref()
            .is_some_and(|joiner| joiner.local_handle.as_usize() == handle)
            && frame <= activation
    }

    /// Whether an out-of-sequence remote input is **strictly below** a hot-join activation frame
    /// that applies to it, and so repeats history this session already owns:
    ///
    /// - On a joiner, for any slot: the loaded snapshot (plus the N-peer bridge) covers every frame
    ///   below `F`, and the coordinator's stream legitimately starts earlier.
    /// - For a reactivated slot, on any session: frames below the armed
    ///   [`reactivation floor`](SyncLayer::reactivation_floor_activation) belong to the frozen era.
    ///
    /// Such an input is counted and dropped without a violation. At or above the floor a gap is
    /// real evidence of misbehavior: correct peers always re-send their whole unacked window.
    #[cfg(feature = "hot-join")]
    fn input_below_hot_join_activation_floor(&self, player: PlayerHandle, frame: Frame) -> bool {
        if let Some(activation) = self.hot_join_joiner_activation_frame() {
            if frame < activation {
                return true;
            }
        }
        if let Some(activation) = self.sync_layer.reactivation_floor_activation(player) {
            if frame < activation {
                return true;
            }
        }
        false
    }

    /// Handles one protocol event.
    fn handle_event_inner(
        &mut self,
        event: Event<T>,
        player_handles: Arc<[PlayerHandle]>,
        addr: T::Address,
    ) {
        let peer_sent_goodbye = matches!(event, Event::Goodbye);
        match event {
            Event::Synchronizing {
                total,
                count,
                total_requests_sent,
                elapsed_ms,
            } => {
                self.enqueue_event(FortressEvent::Synchronizing {
                    addr,
                    total,
                    count,
                    total_requests_sent,
                    elapsed_ms,
                });
            },
            Event::NetworkInterrupted { disconnect_timeout } => {
                self.enqueue_event(FortressEvent::NetworkInterrupted {
                    addr,
                    disconnect_timeout,
                });
            },
            Event::NetworkResumed => {
                self.enqueue_event(FortressEvent::NetworkResumed { addr });
            },
            Event::Synchronized => {
                self.check_initial_sync();
                self.enqueue_event(FortressEvent::Synchronized { addr });
            },
            Event::Disconnected | Event::Goodbye => {
                // Read before the paths below change endpoint, status or freeze state.
                let confirmed_before_disconnect = self.confirmed_frame_fold();
                // Only its host can complete a join, so a joiner that the host turned away is over
                // (#1175). A coordinated drop of the host could not start before the snapshot.
                #[cfg(feature = "hot-join")]
                if peer_sent_goodbye && self.end_join_on_host_goodbye(&addr) {
                    return;
                }
                // If this endpoint is the joiner of a reopened reactivation, close the attempt
                // first. An abort re-reserves the slot, so the branch below swallows the event; a
                // commit falls through to an ordinary drop of the live slot.
                #[cfg(feature = "hot-join")]
                self.close_reopened_pending_on_joiner_endpoint_death(&addr);
                // A reserved slot's endpoint is expected to drop when a joiner is absent or gives
                // up. The slot is already frozen, so only abort its serve: do not halt the session
                // or tell the application. The slot stays reserved for a retry.
                #[cfg(feature = "hot-join")]
                if !player_handles.is_empty()
                    && player_handles
                        .iter()
                        .all(|handle| self.hot_join.reserved_slots.contains(handle))
                {
                    // Each abort also clears state a retry must not inherit, such as the endpoint's
                    // `pending_output`. A survivor's not-yet-reopened reactivation stays pending:
                    // the coordinator's abort ends it.
                    for handle in player_handles.iter() {
                        self.abort_hot_join_serve(*handle);
                        self.abort_npeer_serve_for_handle(*handle);
                        // The next attempt comes from a fresh session, so it owes no backoff.
                        self.hot_join.clear_serve_retry(*handle);
                    }
                    // Re-arm the endpoint. It is locked to the silent joiner's connection ID and
                    // would otherwise filter every fresh session's handshake forever. A joiner that
                    // only stalled must now rebuild too, which is bounded. `is_running()` holds
                    // only for an endpoint not yet rebuilt, so this cannot loop. See "Re-arming a
                    // reserved endpoint whose peer went silent" in
                    // `docs/specs/hot-join-lifecycle.md`.
                    if let Some(endpoint) = self.player_reg.remotes.get_mut(&addr) {
                        if endpoint.is_running() {
                            if let Err(e) = endpoint.rearm_for_rejoin() {
                                report_violation!(
                                    ViolationSeverity::Error,
                                    ViolationKind::InternalError,
                                    "Failed to re-arm reserved-slot endpoint at {:?} after its peer died; the slot stays reserved but cannot serve a fresh session until re-armed: {}",
                                    addr,
                                    e
                                );
                            }
                        }
                    }
                    return;
                }
                let Some(target_handle) = self.resolve_disconnect_handle(&player_handles, &addr)
                else {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::NetworkProtocol,
                        "Received disconnect event for endpoint {:?} with no resolvable handles (handles={:?})",
                        addr,
                        player_handles
                    );
                    self.enqueue_event(FortressEvent::Disconnected { addr });
                    return;
                };
                // `resolve_disconnect_handle` returns only Remote or Spectator handles, so the last
                // arm is an invariant guard.
                match self.player_reg.handles.get(&target_handle) {
                    Some(PlayerType::Remote(_)) => {
                        if self.disconnect_behavior == DisconnectBehavior::ContinueWithout {
                            if !peer_sent_goodbye
                                && (!self.coordinated_drop_has_independent_witness(&addr)
                                    || !self.automatic_drop_survivor_quorum_met(target_handle))
                            {
                                self.enter_fail_closed_disconnect_state_at(
                                    confirmed_before_disconnect,
                                );
                                return;
                            }
                            // A terminal session cannot start more work.
                            if self.halt_confirmed_ceiling.is_some() {
                                return;
                            }
                            if let Err(error) = self.begin_coordinated_drop_with_origin(
                                target_handle,
                                Self::timeout_drop_is_automatic(peer_sent_goodbye),
                            ) {
                                report_violation!(
                                    ViolationSeverity::Error,
                                    ViolationKind::InternalError,
                                    "Failed to initiate coordinated graceful drop for timed-out endpoint at {:?} (target={}, handles={:?}): {}",
                                    addr,
                                    target_handle,
                                    player_handles,
                                    error
                                );
                                self.enter_fail_closed_disconnect_state_at(
                                    confirmed_before_disconnect,
                                );
                            }
                            return;
                        }
                        let (result, disconnected_emitted) = self
                            .disconnect_player_with_policy_tracked(
                                target_handle,
                                None,
                                self.disconnect_behavior,
                                DisconnectEventPolicy::Emit,
                                GracefulDropFailurePolicy::DisconnectAndHalt,
                                RemoteDisconnectNotification::Silent,
                            );
                        if let Err(e) = result {
                            report_violation!(
                                ViolationSeverity::Error,
                                ViolationKind::InternalError,
                                "Failed to apply remote disconnect event for endpoint at {:?} (target={}, handles={:?}): {}",
                                addr,
                                target_handle,
                                player_handles,
                                e
                            );
                            if !disconnected_emitted {
                                self.enqueue_event(FortressEvent::Disconnected { addr });
                            }
                            // Fail closed: Running with a half-applied disconnect would simulate on
                            // stale connection state.
                            self.enter_fail_closed_disconnect_state_at(confirmed_before_disconnect);
                        }
                    },
                    Some(PlayerType::Spectator(_)) => {
                        self.disconnect_player_at_frame(target_handle, Frame::NULL);
                        self.enqueue_event(FortressEvent::Disconnected { addr });
                    },
                    Some(PlayerType::Local) | None => {
                        // Unreachable by construction: `resolve_disconnect_handle` returns only
                        // `Remote`/`Spectator` handles or `None`. Retained as fail-closed defense.
                        report_violation!(
                            ViolationSeverity::Error,
                            ViolationKind::InternalError,
                            "resolve_disconnect_handle returned non-disconnectable target={} for endpoint {:?} (handles={:?}); registry state may be corrupt",
                            target_handle,
                            addr,
                            player_handles
                        );
                        self.enqueue_event(FortressEvent::Disconnected { addr });
                        // The registry may be corrupt, so do not keep advancing.
                        self.enter_fail_closed_disconnect_state_at(confirmed_before_disconnect);
                    },
                }
            },
            Event::SyncTimeout { elapsed_ms } => {
                // A reserved slot stays Synchronizing until a peer hot-joins, so its timeout is not
                // actionable.
                #[cfg(feature = "hot-join")]
                if !player_handles.is_empty()
                    && player_handles
                        .iter()
                        .all(|handle| self.hot_join.reserved_slots.contains(handle))
                {
                    return;
                }
                self.enqueue_event(FortressEvent::SyncTimeout { addr, elapsed_ms });
            },
            Event::Incompatible { reason } => {
                self.enqueue_event(FortressEvent::IncompatibleSession { addr, reason });
            },
            Event::Input { input, player, .. } => {
                // Spectators never send input.
                if !player.is_valid_player_for(self.num_players) {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::NetworkProtocol,
                        "Received input from invalid player handle {} (max={})",
                        player,
                        self.num_players.saturating_sub(1)
                    );
                    return;
                }
                let Some(status) = self.local_connect_status.get(player.as_usize()) else {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::InternalError,
                        "Invalid player handle {} when handling input event - ignoring",
                        player
                    );
                    return;
                };
                let disconnected = status.disconnected;
                let current_remote_frame = status.last_frame;
                if !disconnected {
                    let expected_frame = safe_frame_add!(
                        current_remote_frame,
                        1,
                        "P2PSession::handle_event input sequence"
                    );
                    if current_remote_frame != Frame::NULL && expected_frame != input.frame {
                        // Strictly below a hot-join activation frame this is a legitimate replay of
                        // frames the session already owns, so count it instead of reporting it.
                        #[cfg(feature = "hot-join")]
                        if self.input_below_hot_join_activation_floor(player, input.frame) {
                            self.metrics.record_remote_input_below_activation_floor();
                            return;
                        }
                        // A frame at or below our receipt is a duplicate or late retransmission,
                        // which loss and reordering cause. A live drop target also keeps re-sending
                        // frames that a backfill already installed here. The queue has the
                        // authoritative value, so dropping the packet is harmless.
                        if input.frame <= current_remote_frame {
                            // But a replay that contradicts the retained value is peer
                            // equivocation: never apply it, and report it. Evicted history cannot
                            // be compared.
                            if let Ok(retained) =
                                self.sync_layer.confirmed_input(player, input.frame)
                            {
                                if retained.input != input.input {
                                    report_violation!(
                                        ViolationSeverity::Error,
                                        ViolationKind::NetworkProtocol,
                                        "Conflicting duplicate remote input for player {} at frame {} (receipt high-water {})",
                                        player,
                                        input.frame,
                                        current_remote_frame
                                    );
                                    return;
                                }
                            }
                            return;
                        }
                        report_violation!(
                            ViolationSeverity::Error,
                            ViolationKind::NetworkProtocol,
                            "Input sequence violation: expected frame {}, got {}",
                            expected_frame,
                            input.frame
                        );
                        return;
                    }
                    // Store the input before advancing the receipt. If the queue refuses it, fail
                    // closed rather than acknowledge a frame this session does not hold.
                    if !self.sync_layer.add_remote_input(player, input) {
                        // A drop's backfill may already have installed this frame, and the live
                        // target still sends it. It passes the sequence check as `receipt + 1`, but
                        // the queue rejects the duplicate. If the values match, just advance the
                        // receipt; a real gap still fails closed below.
                        let retained_matches = self
                            .sync_layer
                            .confirmed_input(player, input.frame)
                            .is_ok_and(|retained| retained.input == input.input);
                        if retained_matches {
                            if let Some(status) =
                                self.local_connect_status.get_mut(player.as_usize())
                            {
                                status.last_frame = input.frame;
                            }
                            return;
                        }
                        let confirmed_before_failure = self.confirmed_frame_fold();
                        self.enter_fail_closed_disconnect_state_at(confirmed_before_failure);
                        return;
                    }
                    if let Some(status) = self.local_connect_status.get_mut(player.as_usize()) {
                        status.last_frame = input.frame;
                    }
                }
            },
        }
    }

    /// Handles one protocol event; see [`handle_event_inner`](Self::handle_event_inner).
    fn handle_event(
        &mut self,
        event: Event<T>,
        player_handles: Arc<[PlayerHandle]>,
        addr: T::Address,
    ) {
        self.handle_event_inner(event, player_handles, addr);
    }

    /// Enqueues within the hard cap, evicting the oldest routine event first. Without one, an
    /// incoming routine event is discarded, and an incoming durable one replaces the oldest
    /// durable.
    fn enqueue_event(&mut self, event: FortressEvent<T>) {
        Self::enqueue_event_fields(
            &mut self.event_queue,
            self.max_event_queue_size,
            &mut self.metrics,
            &mut self.event_discard_warned,
            event,
        );
    }

    /// [`enqueue_event`](Self::enqueue_event) for callers that already borrow another session
    /// field.
    fn enqueue_event_fields(
        event_queue: &mut VecDeque<FortressEvent<T>>,
        max_event_queue_size: usize,
        metrics: &mut SessionMetrics,
        event_discard_warned: &mut bool,
        event: FortressEvent<T>,
    ) {
        if let Some(dropped) = enqueue_event_bounded(event_queue, max_event_queue_size, event) {
            metrics.record_event_discard(dropped.kind());
            if !*event_discard_warned {
                *event_discard_warned = true;
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "event queue overflow at capacity: evicting the oldest queued routine first; \
                     otherwise discarding an incoming routine or replacing the oldest durable with \
                     an incoming durable (queue cap {}); \
                     drain events every poll or raise the event-queue size to avoid losing \
                     notifications. See SessionMetrics::events_discarded_total for the running count",
                    max_event_queue_size
                );
            }
        }
        metrics.observe_event_queue_len(event_queue.len());
    }

    /// Drops every peer's checksum comparison state at or above `first_invalid`, after a rewrite of
    /// confirmed history: it describes the old trajectory.
    ///
    /// `ChecksumBasisTracker::record_freeze` records the lasting basis change separately, so
    /// survivors that converge to the same frozen history derive one token. Evicting old checksums
    /// is not a rewrite and must not call this.
    fn invalidate_checksum_mismatch_from(&mut self, first_invalid: Frame) {
        self.checksum_basis.invalidate_from(first_invalid);
        for remote in self.player_reg.remotes.values_mut() {
            if remote
                .checksum_mismatch_frame
                .is_some_and(|(frame, _local, _remote)| frame >= first_invalid)
            {
                remote.checksum_mismatch_frame = None;
            }
            remote
                .pending_checksums
                .retain(|&frame, _checksum| frame < first_invalid);
            remote
                .pending_checksum_basis_tokens
                .retain(|&frame, _token| frame < first_invalid);
        }
    }

    fn compare_local_checksums_against_peers(&mut self) {
        match self.desync_detection {
            DesyncDetection::On { .. } => {
                // Every pass ends by draining this, so each starts empty.
                let checked_frames = &mut self.checksum_removal_scratch;
                for remote in self.player_reg.remotes.values_mut() {
                    for (&remote_frame, &remote_checksum) in &remote.pending_checksums {
                        if remote_frame >= self.sync_layer.last_confirmed_frame() {
                            // This frame still waits for inputs.
                            continue;
                        }
                        if let Some(&local_checksum) =
                            self.local_checksum_history.get(&remote_frame)
                        {
                            // The peer computed this checksum over a different history, so
                            // comparing would latch a false mismatch. A later report with the same
                            // basis is comparable.
                            let local_token = self
                                .checksum_basis
                                .history_tokens
                                .get(&remote_frame)
                                .copied()
                                .unwrap_or(Some(0));
                            let Some(local_token) = local_token else {
                                checked_frames.push(remote_frame);
                                continue;
                            };
                            if local_token != remote.pending_checksum_basis_token(remote_frame) {
                                checked_frames.push(remote_frame);
                                continue;
                            }
                            self.metrics
                                .record_checksum_comparison(local_checksum == remote_checksum);
                            if local_checksum != remote_checksum {
                                // Latch the earliest mismatch, so `sync_health` reports the first
                                // divergence and never falls back to an older match. A late report
                                // may arrive out of order.
                                let replace = remote
                                    .checksum_mismatch_frame
                                    .is_none_or(|(latched, _, _)| remote_frame < latched);
                                if replace {
                                    remote.checksum_mismatch_frame =
                                        Some((remote_frame, local_checksum, remote_checksum));
                                }
                                let event = FortressEvent::DesyncDetected {
                                    frame: remote_frame,
                                    local_checksum,
                                    remote_checksum,
                                    addr: remote.peer_addr(),
                                };
                                Self::enqueue_event_fields(
                                    &mut self.event_queue,
                                    self.max_event_queue_size,
                                    &mut self.metrics,
                                    &mut self.event_discard_warned,
                                    event,
                                );
                                // See `CHECKSUM_MISMATCH_TRUST_DOWNGRADE_THRESHOLD` for why a
                                // climbing count matters and why the peer is never ejected. A
                                // saturated count still means "persistent".
                                remote.checksum_mismatch_count =
                                    remote.checksum_mismatch_count.saturating_add(1);
                                // `==` warns exactly once: the count steps through every integer,
                                // even when one pass compares many frames.
                                if remote.checksum_mismatch_count
                                    == CHECKSUM_MISMATCH_TRUST_DOWNGRADE_THRESHOLD
                                {
                                    report_violation!(
                                        ViolationSeverity::Warning,
                                        ViolationKind::ChecksumMismatch,
                                        "Peer {:?} produced {} mismatching checksums (>= \
                                         trust-downgrade threshold {}): persistent state \
                                         divergence. Downgrade trust / surface to the \
                                         application; the library does not auto-eject (it \
                                         cannot tell which endpoint is wrong).",
                                        remote.peer_addr(),
                                        remote.checksum_mismatch_count,
                                        CHECKSUM_MISMATCH_TRUST_DOWNGRADE_THRESHOLD
                                    );
                                }
                            } else {
                                // Per peer: a match with one remote must not vouch for another.
                                remote.last_verified_frame = match remote.last_verified_frame {
                                    Some(current) if current >= remote_frame => Some(current),
                                    _ => Some(remote_frame),
                                };
                            }
                            checked_frames.push(remote_frame);
                        }
                    }

                    for frame in checked_frames.drain(..) {
                        remote.pending_checksums.remove_entry(&frame);
                        remote.pending_checksum_basis_tokens.remove(&frame);
                    }
                }
            },
            DesyncDetection::Off => (),
        }
    }

    fn check_checksum_send_interval(&mut self) {
        match self.desync_detection {
            DesyncDetection::On { interval } => {
                let interval_frames = checksum_interval_frame_delta(interval);
                let frame_to_send = if self.last_sent_checksum_frame.is_null() {
                    Frame::new(interval_frames)
                } else {
                    safe_frame_add!(
                        self.last_sent_checksum_frame,
                        interval_frames,
                        "P2PSession::check_checksum_send_interval"
                    )
                };

                if !self.checksum_basis.release_floor.is_null()
                    && frame_to_send < self.checksum_basis.release_floor
                {
                    // A reactivated slot's freeze term was released at the activation frame. A peer
                    // that sent this older frame before the release labeled it with the term, so
                    // our report would carry a different token for the same frame. Skip it.
                    self.last_sent_checksum_frame = frame_to_send;
                    return;
                }

                // Lockstep never saves into the sync layer, so `last_saved_frame` stays null. It
                // simulates each frame once, with confirmed inputs, and requests the checksum cell
                // before advancing, so every scheduled frame below the current one is final (#905).
                let saved = if self.max_prediction == 0 {
                    frame_to_send < self.sync_layer.current_frame()
                } else {
                    frame_to_send <= self.sync_layer.last_saved_frame()
                };
                if frame_to_send <= self.sync_layer.last_confirmed_frame() && saved {
                    // A pending disconnect rollback runs after this function, so the cells from
                    // `disconnect_frame` on still hold the dropped peer's predicted input. A
                    // checksum from one would reach peers and our own history, and cause a false
                    // desync report. Return without advancing the cursor, so the next call retries
                    // this frame. The same drive clears `disconnect_frame`, so this never stalls
                    // for good.
                    if !self.disconnect_frame.is_null() && frame_to_send >= self.disconnect_frame {
                        return;
                    }

                    let cell = match self.checksum_cells.as_ref() {
                        Some(cells) => checksum_cell_slot(frame_to_send, interval_frames)
                            .and_then(|slot| cells.get_cell(slot).ok())
                            .filter(|cell| cell.frame() == frame_to_send && cell.has_data()),
                        None => self.sync_layer.saved_state_by_frame(frame_to_send),
                    };
                    let Some(cell) = cell else {
                        // The cursor fell more than `max_prediction` frames behind, and a newer
                        // frame overwrote the cell. No later save brings it back, so waiting would
                        // stall desync detection for good (#892). Resume at the oldest scheduled
                        // frame the ring can still hold. Peers may skip different frames but share
                        // later ones.
                        let resume = checksum_skip_resume_frame(
                            frame_to_send,
                            self.sync_layer.current_frame(),
                            self.max_prediction,
                            interval_frames,
                        );
                        if self.max_prediction == 0 {
                            // Lockstep reads each cell on the next drive, so a missing one almost
                            // always means the application ignored the checksum save (#905).
                            report_violation!(
                                ViolationSeverity::Warning,
                                ViolationKind::StateManagement,
                                "Cell not found for lockstep checksum frame {}: handle SaveGameState with a checksum, or set DesyncDetection::Off - resuming the checksum schedule at frame {}",
                                frame_to_send,
                                resume
                            );
                        } else {
                            report_violation!(
                                ViolationSeverity::Warning,
                                ViolationKind::StateManagement,
                                "Cell not found for frame {} in check_checksum_send_interval (confirmed={}, saved={}) - resuming the checksum schedule at frame {}",
                                frame_to_send,
                                self.sync_layer.last_confirmed_frame(),
                                self.sync_layer.last_saved_frame(),
                                resume
                            );
                        }
                        self.last_sent_checksum_frame =
                            Frame::new(resume.as_i32().saturating_sub(interval_frames));
                        return;
                    };

                    // Prune by schedule, not by the peers' `last_verified_frame`: that advances
                    // only on a match, so a mismatching or silent peer could keep history without
                    // bound. Prune before the checksum check below too, because the schedule
                    // advances either way.
                    let max_history = self.protocol_config.max_checksum_history;
                    if self.local_checksum_history.len() >= max_history {
                        let oldest_frame_to_keep =
                            checksum_history_oldest_frame(frame_to_send, max_history, interval);
                        self.local_checksum_history
                            .retain(|&frame, _| frame >= oldest_frame_to_keep);
                        self.checksum_basis
                            .history_tokens
                            .retain(|&frame, _token| frame >= oldest_frame_to_keep);
                    }

                    let Some(checksum) = cell.checksum() else {
                        // The application saved this frame without a checksum, and no later save
                        // will bring one: a rollback never re-saves the frame it loads and replays
                        // only frames above the confirmed one, a coordinated drop never cuts below
                        // it, and the deferral above catches a hot-join re-simulation. Waiting
                        // would hold the cursor here, forever while `recover_confirmed_inputs`
                        // keeps the session still (#1069).
                        self.metrics.record_checksum_frame_saved_without_checksum();
                        if !self.checksumless_save_warned {
                            self.checksumless_save_warned = true;
                            report_violation!(
                                ViolationSeverity::Warning,
                                ViolationKind::StateManagement,
                                "Checksum frame {} was saved without a checksum: include one in SaveGameState, or set DesyncDetection::Off - skipping it (SessionMetrics::checksum_frames_saved_without_checksum counts every such frame)",
                                frame_to_send
                            );
                        }
                        self.last_sent_checksum_frame = frame_to_send;
                        return;
                    };
                    let Some(basis_token) = self.checksum_basis.token_at(frame_to_send) else {
                        // Unreachable in a correct session: live checksum frames are above every
                        // folded floor. Skip the frame rather than send an unverifiable basis.
                        self.last_sent_checksum_frame = frame_to_send;
                        return;
                    };
                    for remote in self.player_reg.remotes.values_mut() {
                        remote.send_checksum_report(frame_to_send, checksum, basis_token);
                    }
                    self.last_sent_checksum_frame = frame_to_send;
                    // The prune above makes the configured cap a hard allocation bound.
                    self.local_checksum_history.insert(frame_to_send, checksum);
                    self.checksum_basis
                        .history_tokens
                        .insert(frame_to_send, Some(basis_token));
                    self.metrics
                        .observe_checksum_history_len(self.local_checksum_history.len());
                }
            },
            DesyncDetection::Off => (),
        }
    }
}

impl<T: Config> fmt::Debug for P2PSession<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("P2PSession")
            .field("num_players", &self.num_players)
            .field("max_prediction", &self.max_prediction)
            .field("state", &self.state)
            .field("disconnect_frame", &self.disconnect_frame)
            .field("disconnect_behavior", &self.disconnect_behavior)
            .field("halt_confirmed_ceiling", &self.halt_confirmed_ceiling)
            .field("current_frame", &self.sync_layer.current_frame())
            .field("frames_ahead", &self.frames_ahead)
            .field("desync_detection", &self.desync_detection)
            .field("is_recording", &self.recording.is_some())
            .field("has_telemetry", &self.telemetry.is_some())
            .finish_non_exhaustive()
    }
}

impl<T: Config> InvariantChecker for P2PSession<T> {
    /// Checks that no desync has been detected with any remote peer.
    fn check_invariants(&self) -> Result<(), InvariantViolation> {
        for (handle, health) in self.all_sync_health() {
            if let SyncHealth::DesyncDetected {
                frame,
                local_checksum,
                remote_checksum,
            } = health
            {
                return Err(InvariantViolation::new(
                    "P2PSession",
                    "checksum mismatch detected with remote peer",
                )
                .with_checksum_mismatch(
                    frame,
                    handle,
                    local_checksum,
                    remote_checksum,
                ));
            }
        }

        Ok(())
    }
}

impl<T: Config> Session<T> for P2PSession<T> {
    fn advance_frame(&mut self) -> FortressResult<RequestVec<T>> {
        Self::advance_frame(self)
    }

    fn local_player_handle_required(&self) -> FortressResult<PlayerHandle> {
        Self::local_player_handle_required(self)
    }

    fn add_local_input(
        &mut self,
        player_handle: PlayerHandle,
        input: T::Input,
    ) -> FortressResult<()> {
        Self::add_local_input(self, player_handle, input)
    }

    fn events(&mut self) -> EventDrain<'_, T> {
        Self::events(self)
    }

    fn current_state(&self) -> SessionState {
        Self::current_state(self)
    }

    fn poll_remote_clients(&mut self) {
        Self::poll_remote_clients(self)
    }
}

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::needless_collect
)]
mod tests;
