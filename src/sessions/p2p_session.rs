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

/// Minimum frames between [`FortressEvent::WaitRecommendation`] events.
///
/// Set to 60 (1 second at 60fps) to avoid spamming the user with frequent
/// wait suggestions. This prevents the event queue from being overwhelmed
/// with wait recommendations during network instability.
const RECOMMENDATION_INTERVAL: Frame = Frame::new(60);

/// Minimum recommended frames to wait when behind.
///
/// When the session calculates that the local player should wait for
/// remote players to catch up, this ensures the recommendation is at
/// least 3 frames. This avoids micro-stuttering from very small waits
/// and provides enough time for network conditions to improve.
const MIN_RECOMMENDATION: u32 = 3;

/// Default maximum number of retained events.
///
/// This prevents unbounded memory growth if events aren't being consumed.
/// At 100 events, there's ample buffer for typical network jitter while
/// bounding memory if the application isn't processing events.
///
/// Note: This constant documents the default; the actual value is now
/// configurable via SessionBuilder::with_event_queue_size().
#[cfg(test)]
const DEFAULT_MAX_EVENT_QUEUE_SIZE: usize = 100;

/// Inline capacity of the endpoint list [`P2PSession::confirmed_frame`]
/// collects once per fold. Sixteen remote endpoints cover a 17-player mesh;
/// a larger mesh walks the endpoint map per slot instead, so the fold never
/// allocates.
const FOLD_ENDPOINTS_INLINE: usize = 16;

/// Number of mismatching confirmed-frame checksums from a single peer at which
/// the library emits a one-time advisory trust-downgrade WARNING (B3 Byzantine
/// hardening).
///
/// Checksums are compared only on *confirmed* frames, whose inputs are
/// byte-identical across honest peers, so in the default trusted-peer model a
/// mismatch is a **genuine, permanent** state divergence (not a transient — the
/// historic false-positive cases were bugs that were fixed). In an *untrusted*
/// deployment a single mismatch may instead be a malicious or buggy peer
/// emitting one bad checksum, which is the case this threshold disambiguates:
/// once a peer's per-peer mismatch count (see
/// [`UdpProtocol::checksum_mismatch_count`]) reaches it, the divergence is
/// *persistent* and the library logs a richer diagnostic so an operator /
/// application can downgrade trust. It is deliberately advisory: the library
/// never auto-ejects — with only two endpoints it cannot tell which side is
/// wrong, and ejecting may remove the honest peer. Applications wanting a
/// different policy read the raw count via
/// [`P2PSession::peer_checksum_mismatch_count`].
///
/// The count is per *confirmed frame*, so a single logical divergence at frame
/// `F` increments once for every confirmed frame `>= F` it is compared against
/// (a rollback / catch-up can confirm and compare many at once). The threshold
/// can therefore be crossed by one divergence spanning many frames, not only by
/// repeated independent episodes — which is the intent: a divergence that
/// persists across this many confirmed frames has demonstrably not self-corrected.
pub(crate) const CHECKSUM_MISMATCH_TRUST_DOWNGRADE_THRESHOLD: u32 = 10;

/// Converts the public `u32` checksum cadence into the signed delta used by
/// [`Frame`]. Cadences beyond the representable frame range mean "at the
/// terminal frame" rather than wrapping into a negative frame.
fn checksum_interval_frame_delta(interval: u32) -> i32 {
    i32::try_from(interval).unwrap_or(i32::MAX)
}

/// Whether `frame` is on the checksum schedule: a positive multiple of
/// `interval_frames`. This is the grid `check_checksum_send_interval` walks
/// and that hot-join re-roots a joiner onto.
fn is_checksum_schedule_frame(frame: Frame, interval_frames: i32) -> bool {
    interval_frames > 0
        && frame.as_i32() >= interval_frames
        && frame.as_i32().checked_rem(interval_frames) == Some(0)
}

/// The `checksum_cells` index for a scheduled frame: its position on
/// the checksum grid. `SavedStates::get_cell` reduces it modulo the ring
/// length, so consecutive scheduled frames get consecutive cells. Each cell
/// still records its real frame, which the lookup checks exactly.
fn checksum_cell_slot(frame: Frame, interval_frames: i32) -> Option<Frame> {
    if interval_frames <= 0 {
        return None;
    }
    frame.as_i32().checked_div(interval_frames).map(Frame::new)
}

/// The scheduled frame at which a stalled checksum cursor resumes (#892).
///
/// It returns the smallest positive multiple of `interval_frames` that is
/// after `missed` and at or above `current - max_prediction`, the oldest frame
/// a `max_prediction + 1` ring can still hold at the next check. All arithmetic
/// saturates, so an extreme interval or frame cannot overflow.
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

/// Returns the oldest scheduled checksum frame retained by the configured
/// history window without narrowing or multiplying in signed frame arithmetic.
fn checksum_history_oldest_frame(frame_to_send: Frame, max_history: usize, interval: u32) -> Frame {
    let non_negative_frame = frame_to_send.as_i32().max(0);
    let non_negative_frame = u32::try_from(non_negative_frame).unwrap_or_default();
    let frame = u128::from(non_negative_frame);
    let retained_intervals = u128::try_from(max_history.saturating_sub(1)).unwrap_or(u128::MAX);
    let history_span = retained_intervals.saturating_mul(u128::from(interval));
    let oldest = frame.saturating_sub(history_span);
    // `oldest <= frame <= i32::MAX`; keep the defensive fallback so a future
    // type change cannot turn retention arithmetic into a panic.
    let oldest = i32::try_from(oldest).unwrap_or(i32::MAX);
    Frame::new(oldest)
}

/// Default for the hot-join serve timeout: the maximum number of
/// [`poll_remote_clients`](P2PSession::poll_remote_clients) calls a host will
/// keep a single hot-join serve open (re-sending the cached snapshot each poll)
/// before aborting it. Override per session with
/// [`SessionBuilder::with_hot_join_serve_timeout_polls`](crate::SessionBuilder::with_hot_join_serve_timeout_polls).
///
/// While a serve is open the **solo host is paused** (see
/// [`advance_frame`](P2PSession::advance_frame)), so this bounds how long an
/// abandoned join can stall the host. A generous value (~600 polls; at 60fps
/// that is ~10 seconds of poll calls) tolerates a slow/lossy handshake yet
/// guarantees the host eventually resumes solo if the joiner never acks.
///
/// On timeout the slot stays in `reserved_slots` (frozen/disconnected) so the
/// host resumes solo. The abort also clears the joiner endpoint's accumulated
/// `pending_output` (the abandoned joiner never needs those pre-snapshot host
/// inputs — a retry loads a snapshot), which both stops a `send_encoded_input` overflow
/// `Disconnected` storm and leaves the endpoint able to re-serve. Because the
/// slot stays reserved, a still-alive joiner that keeps sending `JoinRequest`s
/// (which it does automatically while `HotJoining`) — or a brand-new joiner
/// connection — re-opens a serve and completes the join **in-session**.
///
/// The same default bounds the **N-peer joiner's buffered-attempt wait**
/// (the shared knob's joiner-side meaning — see
/// [`BufferedNPeerSnapshot::polls_buffered`] and the builder method docs).
#[cfg(feature = "hot-join")]
pub(crate) const DEFAULT_HOT_JOIN_SERVE_TIMEOUT_POLLS: usize = 600;

/// Default maximum encoded hot-join snapshot wire-message size.
#[cfg(feature = "hot-join")]
pub(crate) const DEFAULT_HOT_JOIN_MAX_SNAPSHOT_WIRE_BYTES: usize =
    crate::sessions::hot_join::DEFAULT_HOT_JOIN_MAX_SNAPSHOT_WIRE_BYTES;

/// Default for the hot-join ack-resend budget: the number of
/// [`poll_remote_clients`](P2PSession::poll_remote_clients) calls the joiner
/// keeps re-sending its `StateSnapshotAck` after applying the snapshot. Override
/// per session with
/// [`SessionBuilder::with_hot_join_ack_resends`](crate::SessionBuilder::with_hot_join_ack_resends).
///
/// The joiner cannot directly observe that the host received its ack and
/// reactivated the slot, so it re-acks for a bounded number of polls to
/// tolerate ack loss. Acking stops early once the joiner starts receiving host
/// inputs for frames `>= F` (proof the host is past the activation frame and
/// the join completed). Kept small and deterministic for tests.
#[cfg(feature = "hot-join")]
pub(crate) const DEFAULT_HOT_JOIN_ACK_RESENDS: usize = 30;

/// Number of [`poll_remote_clients`](P2PSession::poll_remote_clients) calls over
/// which an N-peer coordinator re-sends the `JoinCommitted`/`JoinAborted`
/// lifecycle message to the joiner and every survivor after a serve concludes.
///
/// The budget only paces the *proactive* fan-out; delivery to every reopened
/// participant is reliable-until-converged regardless: a reopened survivor
/// keeps re-acking `ReactivateSlotAck{h, F}` each poll until it hears the
/// outcome, and the joiner re-sends its `StateSnapshotAck` likewise — the
/// coordinator's post-serve responder answers each straggler with one more
/// lifecycle resend. Past the burst, the coordinator also re-sends to each
/// survivor every poll until its concluded `ReactivateSlotAck` arrives, for up
/// to the serve timeout (#1084). One delivery then suffices rather than a ping
/// and a resend, and it reaches a survivor that is pending but has not yet
/// reopened, which sends no pings. A survivor must never *guess* the outcome
/// (observed input progress is not proof of a commit: a live joiner legally
/// feeds a reopened queue between the reopen and an eventual abort), so the
/// explicit message is the only close. Small and deterministic for tests.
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

// Stable v1 sometimes-state registry order. Keep these masks aligned with
// `diagnostic_sometimes_state_vector` and issue #316.
// Spell the zero-index bit literally: shifting either direction by zero is
// equivalent, which creates an untestable operator mutant.
const SOMETIMES_ROLLBACK_AT_PREDICTION_LIMIT: u8 = 0b0000_0001;
const SOMETIMES_LOWER_FLOOR_CONSUMED: u8 = 1 << 1;
const SOMETIMES_CONNECT_STATUS_NUDGE_SENT: u8 = 1 << 2;
const SOMETIMES_SPARSE_EARLIER_CHECKPOINT_SELECTED: u8 = 1 << 3;
const SOMETIMES_INPUT_RING_WITHIN_ONE_SLOT: u8 = 1 << 4;
// Not in the v1 vector: reported by
// `diagnostic_input_ring_physical_capacity_seen` (#894).
const SOMETIMES_INPUT_RING_PHYSICAL_CAPACITY: u8 = 1 << 5;

const fn completed_rollback_at_prediction_limit(depth: usize, max_prediction: usize) -> bool {
    max_prediction != 0 && depth == max_prediction
}

/// Number of journal messages the unbounded relay would queue for one poll.
///
/// This is the branch boundary for [`COORDINATED_DROP_RELAY_BUDGET`]: at or below
/// it the original artifact order is preserved exactly, and above it the
/// rotating slice is used. The phase terms are the local artifacts the
/// unbounded path also queues (the coordinator's cut announcement, the local
/// `Ready`, and the commit pair). Extracted from the drive path so each term is
/// directly testable instead of only through a 16-player fixture.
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

/// Largest first epoch a fresh acting fallback may adopt from a retained
/// candidate.
///
/// A fallback that hot-joined after the coordinator's previous operations has
/// no local epoch state for that coordinator generation. Requiring equality
/// with its empty map (zero) would reject the requester's legitimate epoch and
/// the removal would time out. Adopting the candidate's epoch is safe for this
/// local admission fence, but an unbounded value from one peer could fence the
/// target set for the session. A million membership operations is far beyond
/// any session's realistic lifetime, so a value above this bound is treated as
/// a hostile future proposal and rejected.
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
    /// The number of players of the session.
    num_players: usize,
    /// The maximum number of frames Fortress Rollback will roll back. Every gamestate older than this is guaranteed to be correct.
    max_prediction: usize,
    /// The sync layer handles player input queues and provides predictions.
    sync_layer: SyncLayer<T>,
    /// Controls how game states are saved for rollback.
    save_mode: SaveMode,

    /// If we receive a disconnect from another client, we have to rollback from that frame on in order to prevent wrong predictions
    disconnect_frame: Frame,

    /// Internal State of the Session.
    state: SessionState,

    /// The [`P2PSession`] uses this socket to send and receive all messages for remote players.
    socket: Box<dyn NonBlockingSocket<T::Address>>,
    /// Handles players and their endpoints
    player_reg: PlayerRegistry<T>,
    /// This struct contains information about remote players, like connection status and the frame of last received input.
    local_connect_status: Vec<ConnectionStatus>,

    /// notes which inputs have already been sent to the spectators
    next_spectator_frame: Frame,
    /// Per player slot, the hot-join reopens whose activation frames the
    /// spectator stream has not yet forwarded, in activation order (#1097).
    /// Bounded: one entry per player, each at most
    /// `SPECTATOR_REOPEN_HISTORY` reopens, stored inline.
    #[cfg(feature = "hot-join")]
    spectator_reopens: Vec<spectator_status::SpectatorReopens>,
    /// The connect-status of the frame being forwarded to spectators, refilled
    /// per frame from `local_connect_status` and `spectator_reopens`. Bounded:
    /// one entry per player.
    #[cfg(feature = "hot-join")]
    spectator_frame_status: Vec<ConnectionStatus>,
    /// The soonest frame on which the session can send a [`FortressEvent::WaitRecommendation`] again.
    next_recommended_sleep: Frame,
    /// How many frames we estimate we are ahead of every remote client
    frames_ahead: i32,

    /// Contains all events to be forwarded to the user.
    event_queue: VecDeque<FortressEvent<T>>,
    /// Per-poll endpoint events staged before handling, retained across polls so
    /// the idle/steady network path does not allocate a fresh queue each tick.
    pending_events: VecDeque<(Event<T>, Arc<[PlayerHandle]>, T::Address)>,
    /// The most recent mesh `confirmed_frame` fold from this poll, reusable by
    /// [`advance_frame`](Self::advance_frame) when no input/status state changed
    /// between the nudge decision and the advance fold.
    ///
    /// `poll_remote_clients` already needs the fold for the gossip-liveness
    /// nudge. Endpoint events and disconnect propagation invalidate this cache,
    /// so a reused value is exactly the fold the advance would recompute.
    confirmed_frame_cache: Option<Frame>,
    /// Whether the last [`drive_floor_round`](Self::drive_floor_round) found
    /// the relay gate engaged. When it next finds the gate off, it resets
    /// every relay's floor freshness once, so a later re-engage without a
    /// prune waits for a fresh round (#995).
    floor_round_gate_engaged: bool,
    /// Test-only count of actual `confirmed_frame` mesh folds.
    #[cfg(test)]
    confirmed_frame_folds: std::sync::atomic::AtomicU64,
    /// Test-only record of the last relay-gate evaluation: 0 for none, 1 off,
    /// 2 on.
    #[cfg(test)]
    last_relay_topology: std::sync::atomic::AtomicU8,
    /// Test-only switch that makes `confirmed_frame` walk the endpoint map
    /// per slot instead of using its collected endpoint list, so a
    /// differential test can compare the two paths.
    #[cfg(test)]
    confirmed_frame_map_walk: std::sync::atomic::AtomicBool,
    /// Test-only count of `confirmed_frame` folds that read the collected
    /// endpoint list rather than walking the endpoint map per slot.
    #[cfg(test)]
    confirmed_frame_inline_folds: std::sync::atomic::AtomicU64,
    /// Test-only count of disconnect-fold entries that passed the healthy
    /// early-out.
    #[cfg(test)]
    disconnect_fold_runs: std::sync::atomic::AtomicU64,
    /// Test-only switch that makes the disconnect fold skip its settled fast
    /// path, so a differential test can compare the two (#986).
    #[cfg(test)]
    force_full_disconnect_fold: bool,
    /// Test-only count of `slot_round_incomplete` endpoint walks that passed
    /// the relay-topology gate (#986).
    #[cfg(test)]
    slot_round_walks: std::sync::atomic::AtomicU64,
    /// Contains all local inputs not yet sent into the system, indexed by player handle.
    /// This should have inputs for every local player before calling `advance_frame`.
    local_inputs: Vec<Option<PlayerInput<T::Input>>>,
    /// One frame of inputs, encoded once and shared by every endpoint that
    /// sends it (#893): each confirmed frame for the spectators, then the
    /// current frame's local inputs for the remote peers. Cleared and refilled
    /// per use, so its capacity is reused. Bounded: one frame of every
    /// player's input.
    shared_input_bytes: Vec<u8>,

    /// With desync detection, the session will compare checksums for all peers to detect discrepancies / desyncs between peers
    desync_detection: DesyncDetection,
    /// Desync detection over the network
    local_checksum_history: BTreeMap<Frame, u128>,
    /// The frames one endpoint's pass in `compare_local_checksums_against_peers`
    /// is done with, removed from that endpoint's pending reports once the pass
    /// ends. Session-owned so warmed comparisons reuse its capacity instead of
    /// allocating a list per endpoint per advance (#1095). Empty between
    /// passes. Bounded: one endpoint's pending reports, which
    /// `ProtocolConfig::max_checksum_history` caps.
    checksum_removal_scratch: Vec<Frame>,
    /// Checksum-only save cells, used when desync detection is on with
    /// `SaveMode::Sparse` (#892) or in lockstep (#905). Sparse saving keeps only
    /// its rollback anchor, and lockstep never saves at all, so in both a
    /// scheduled checksum frame would otherwise go unsaved, and two peers would
    /// never checksum the same frames. Every simulation pass through a
    /// scheduled frame writes its cell here (see `push_checksum_cell_save`), and
    /// `check_checksum_send_interval` reads checksums from here. Rollback never
    /// loads these cells, so a state saved while still predicted can never
    /// become a Sparse anchor. Cells are indexed per scheduled frame
    /// (`checksum_cell_slot`), so the ring holds only the
    /// `max_prediction / interval + 2` scheduled frames the cursor can still
    /// read, not `max_prediction + 1` full states. `None` in every other
    /// configuration.
    checksum_cells: Option<SavedStates<T::State>>,
    /// Converged checksum-basis state: per-frame tokens, per-slot freeze
    /// boundaries, and the adopted hot-join fold base/floor.
    checksum_basis: ChecksumBasisTracker,
    /// The last frame we sent a checksum for
    last_sent_checksum_frame: Frame,
    /// Optional observer for specification violations.
    violation_observer: Option<Arc<dyn ViolationObserver>>,
    /// Optional telemetry observer for session performance events.
    telemetry: Option<Arc<dyn SessionTelemetry>>,
    /// Protocol configuration for network behavior.
    protocol_config: ProtocolConfig,
    /// Hard event-queue bound; routine events are discarded first on overflow.
    max_event_queue_size: usize,
    /// Optional replay recorder for capturing confirmed inputs.
    recording: Option<ReplayRecorder<T::Input>>,
    /// The last frame recorded to the replay recorder.
    last_recorded_frame: Frame,
    /// The highest confirmed frame an advance has offered the replay recorder.
    /// An advance records only frames it has already simulated (#895), so
    /// frames up to this bound may still be pending, and the replay exports
    /// record them. Exports never record past it: a row confirmed after the
    /// last advance stays out until an advance or `recover_confirmed_inputs`
    /// finalizes it.
    replay_confirmed_bound: Frame,
    /// Lowest frame whose recorded replay checksum may have been captured
    /// before a rollback correction executed.
    ///
    /// `advance_frame` records confirmed inputs (and their saved-state
    /// checksums) before returning the correction `LoadGameState`/`SaveGameState`
    /// requests, so frames recorded in the same call as a rollback still hold
    /// their speculative checksum in the saved-state cell. The real checksum is
    /// only observable after the application executes those requests, so the
    /// affected range is re-read on the next call (and before the replay is
    /// exported) to keep recordings truthful.
    pending_replay_checksum_refresh: Option<Frame>,
    /// First frame whose replay row records no checksum, set when an advance
    /// fails closed after a completed rollback (#933): from there on, saved
    /// cells may hold states the dropped rollback would have corrected, both
    /// for rows already recorded and for rows the export appends later. The
    /// halt is terminal, so this is never cleared.
    replay_checksums_void_from: Option<Frame>,
    /// Controls how the session reacts when a peer disconnects.
    /// See [`DisconnectBehavior`] for options.
    disconnect_behavior: DisconnectBehavior,
    /// Permanent public-confirmation ceiling latched when this session fails
    /// closed: on a player disconnect, or when a frame drive fails after it
    /// completed a rollback (#918). `Halt` sacrifices availability; removing
    /// dropped slots from the ordinary confirmation fold must not turn their
    /// speculative default-input tail into newly confirmed history.
    halt_confirmed_ceiling: Option<Frame>,
    /// Greatest confirmation bound the fold behind
    /// [`confirmed_frame`](Self::confirmed_frame) has ever returned. It is
    /// recorded before the public 2-peer hot-join cap (#1046), so it is never
    /// below what the application has seen.
    ///
    /// D14's graceful-drop barrier reports this monotonic value, not the
    /// current gossip fold (which may legitimately dip). Recording internal
    /// calls too is conservative: it can only raise the eventual non-retracting
    /// cut. Atomic interior mutability preserves the session's existing
    /// `Send`/`Sync` auto-traits while the public accessor remains `&self`.
    exposed_confirmed_high_water: AtomicI32,
    /// Monotonic, observation-only bits for the stable v1 sometimes-state
    /// registry. Relaxed atomic OR preserves the session's auto-traits and is
    /// deterministic because bit order and the final value are schedule-order
    /// independent.
    sometimes_state_seen: AtomicU8,
    /// Operation-identified, non-retracting graceful-drop barrier (D14).
    coordinated_drop: CoordinatedDropState<T::Address>,
    /// Opt-in bounded recorder for coordinated-drop trace validation.
    ///
    /// Boxed so enabling the feature does not inflate every session that does
    /// not activate a recorder.
    #[cfg(feature = "trace-validation")]
    coordinated_drop_trace: Option<Box<CoordinatedDropTraceRecorder>>,
    /// Cumulative count of accepted current-history donor announcements
    /// (participants that became able to donate after their inventory report).
    /// Doc-hidden diagnostic only; saturating.
    coordinated_drop_donor_announcements: u64,
    /// Cumulative count of backfill chunks installed from a current-history
    /// donor's announced grid. Doc-hidden diagnostic only; saturating.
    coordinated_drop_announced_backfill_chunks: u64,
    /// Cumulative count of every installed backfill chunk, regardless of the
    /// donor source. Doc-hidden diagnostic only; saturating.
    coordinated_drop_backfill_chunks: u64,

    /// Cumulative, always-on session metrics (see [`P2PSession::metrics`]).
    metrics: SessionMetrics,
    /// Whether an event-queue-overflow `Warning` has already been reported since
    /// the last [`events`](P2PSession::events) drain. Rate-limits the overflow
    /// violation to one per overflow episode; the counters in `metrics` keep the
    /// full history regardless.
    event_discard_warned: bool,
    /// Whether this session has already reported a scheduled checksum frame
    /// saved without a checksum. The warning goes out once; the counter in
    /// `metrics` counts every such frame.
    checksumless_save_warned: bool,
    /// Whether this session has already reported its one unknown-source
    /// diagnostic. The cumulative metric preserves the full count.
    unknown_source_warned: bool,

    /// Hot-join state (host and joiner orchestration).
    ///
    /// Feature-gated behind `hot-join`; absent (and zero-cost) otherwise.
    #[cfg(feature = "hot-join")]
    hot_join: HotJoinState<T>,

    /// Joiner-side hot-join handshake timing (surfaced via
    /// [`hot_join_metrics`](P2PSession::hot_join_metrics)). Inert on a host or a
    /// normally-synchronized session (`join_started_at` is `None`).
    #[cfg(feature = "hot-join")]
    hot_join_timing: HotJoinTiming,
}

/// Joiner-side hot-join handshake timing, measured on the injectable protocol
/// clock. Populated only on a session built via
/// [`SessionBuilder::start_hot_join_session`](crate::SessionBuilder::start_hot_join_session);
/// backs [`P2PSession::hot_join_metrics`].
#[cfg(feature = "hot-join")]
#[derive(Debug, Default, Clone, Copy)]
struct HotJoinTiming {
    /// When the joiner session was constructed (entered `HotJoining`). `None` on
    /// a non-joiner, which is how [`hot_join_metrics`](P2PSession::hot_join_metrics)
    /// distinguishes "did not hot-join" from "join in progress".
    join_started_at: Option<web_time::Instant>,
    /// When the joiner first reached `Running` (snapshot applied, activated).
    /// `None` until then.
    became_running_at: Option<web_time::Instant>,
    /// `poll_remote_clients` iterations observed while still `HotJoining`.
    polls_while_joining: u64,
}

/// Reads the current instant from the injected protocol clock, falling back to
/// the platform's monotonic clock when none is configured — the same rule the protocol
/// endpoints use, so session-level and endpoint-level timings share a basis and
/// stay deterministic under the simulation harness.
#[cfg(feature = "hot-join")]
fn clock_now(clock: Option<&ClockFn>) -> web_time::Instant {
    crate::clock_lease::now(clock)
}

/// Per-session hot-join orchestration state.
///
/// A single struct keeps the (numerous) feature-gated `P2PSession` fields
/// together so the non-`hot-join` build stays byte-identical.
#[cfg(feature = "hot-join")]
struct HotJoinState<T>
where
    T: Config,
{
    /// Reserved slots not yet filled by a joiner. While a handle is in this set
    /// the host treats it as a Feature-5 frozen/disconnected slot, and
    /// [`check_initial_sync`](P2PSession::check_initial_sync) skips its endpoint
    /// so the host reaches `Running` solo.
    ///
    /// A handle stays here for its *entire* serving lifetime (it is also added
    /// to [`joining`](Self::joining) while a serve is open) and is only removed
    /// once the join completes (ack received). On a serve timeout it remains
    /// here so the host can resume solo and the joiner can retry.
    ///
    /// Populated from [`add_reserved_player`](crate::SessionBuilder::add_reserved_player)
    /// at build time on a session that is not a joiner (a joiner starts with
    /// none), **and** re-populated at runtime when a slot is cleanly
    /// gracefully dropped on a hot-join-serving host (see
    /// [`rearm_dropped_slot_for_rejoin`](P2PSession::rearm_dropped_slot_for_rejoin)),
    /// which is what makes a dropped slot re-joinable. Survivors also add a
    /// slot when they accept its reactivation, and an N-peer joiner adds the
    /// slots its applied snapshot carries dead.
    reserved_slots: std::collections::BTreeSet<PlayerHandle>,
    /// Whether this session serves hot-joins (host role).
    accept_hot_join: bool,
    /// In-flight host-side serves, keyed by the reserved handle being filled.
    ///
    /// A handle is present here only while the host is actively serving its
    /// snapshot and waiting for the joiner's ack. The slot remains
    /// FROZEN + `disconnected = true` for this entire window (it is **not**
    /// reactivated until the ack arrives — see [`JoinServe`]). While this map
    /// is non-empty the host is **paused** (see
    /// [`advance_frame`](P2PSession::advance_frame)), which bounds the whole
    /// handshake and keeps the cached snapshot frame in-window.
    joining: BTreeMap<PlayerHandle, JoinServe<T>>,
    /// Joiner-side state, present only on a session built via
    /// [`SessionBuilder::start_hot_join_session`](crate::SessionBuilder::start_hot_join_session).
    joiner: Option<JoinerState<T>>,
    /// Host-side serve timeout (in polls). Defaults to
    /// [`DEFAULT_HOT_JOIN_SERVE_TIMEOUT_POLLS`]; configurable via the builder.
    /// Always `>= 2` (validated at the builder boundary).
    serve_timeout_polls: usize,
    /// Maximum complete encoded `StateSnapshot` wire-message size the host will
    /// serve. Defaults to [`DEFAULT_HOT_JOIN_MAX_SNAPSHOT_WIRE_BYTES`].
    max_snapshot_wire_bytes: usize,
    /// Joiner-side ack-resend budget (in polls). Defaults to
    /// [`DEFAULT_HOT_JOIN_ACK_RESENDS`]; configurable via the builder. May be 0
    /// (the joiner acks exactly once, with no loss tolerance).
    ack_resends: usize,
    /// The single in-flight **N-peer** coordinator serve (one join at a time,
    /// mesh-wide). `Some` from the moment a `JoinRequest` opens an N-peer serve
    /// (survivor set non-empty) until commit or abort. While `Some` the
    /// coordinator is **paused** like the 2-peer serve, but with
    /// rollback-while-paused semantics (see
    /// [`advance_frame`](P2PSession::advance_frame)).
    npeer: Option<NPeerServe<T>>,
    /// Whether [`poll_npeer_host_serve`](P2PSession::poll_npeer_host_serve)
    /// is running. The serve is out of [`Self::npeer`] for that poll, so this
    /// keeps it visible to [`Self::reactivation_in_flight`] (#995).
    serve_polling: bool,
    /// Post-serve `JoinCommitted`/`JoinAborted` announcer + commit responder.
    /// Lives past the serve so lifecycle delivery tolerates loss; replaced when
    /// the next N-peer serve concludes, cleared when one opens.
    npeer_post: Option<NPeerPostServe<T>>,
    /// One-frame next-serve guard (R3): after an N-peer abort, a new N-peer
    /// serve may only open once the coordinator's last-saved frame has advanced
    /// PAST this value, so every attempt's `(handle, F)` pair is unique and
    /// stale lifecycle messages are discriminable. `Frame::NULL` = no guard.
    npeer_next_serve_min_frame: Frame,
    /// Survivor-side pending reactivation for the single in-flight mesh join
    /// (one join at a time, mesh-wide). Driven by
    /// [`poll_npeer_survivor`](P2PSession::poll_npeer_survivor) on every
    /// hot-join session — survivors do not opt in.
    pending_reactivation: Option<PendingReactivation<T>>,
    /// Survivor-side per-handle high-water of CLOSED reactivation attempts:
    /// the highest activation frame `F` whose attempt for the handle this
    /// session concluded (lifecycle close, implied close, or local
    /// joiner-death close). A directive with `frame <=` this value is a stale
    /// straggler of a closed attempt and is rejected: its lifecycle messages
    /// no longer exist anywhere once the coordinator's next serve supersedes
    /// the post-serve responder memo, so accepting it would wedge this
    /// survivor in a never-closeable reopened attempt (and, transitively,
    /// stall every future join of the slot mesh-wide). Sound because R3 makes
    /// activation frames strictly monotone across a coordinator's attempts,
    /// so every genuine new attempt carries a strictly higher frame.
    /// Bounded: at most one entry per player handle.
    npeer_closed_attempt_frames: BTreeMap<PlayerHandle, Frame>,
    /// Survivor-side high-water of `JoinAborted{h, F}` outcomes that matched
    /// nothing pending here, per slot and sender. A directive from that
    /// sender at or below `F` belongs to an attempt it already aborted: it
    /// arrived reordered behind the outcome, which this survivor acked as
    /// concluded, so the coordinator no longer awaits it (#1090). Keyed by
    /// sender, so a peer can only close its own attempts, never block
    /// another coordinator's. Bounded: one entry per slot and known remote.
    /// It only refuses directives and never changes connect status, so it is
    /// left out of `carries_orchestration_state`: one stray abort must not
    /// cost a plain survivor its poll-time confirmed-frame fold.
    npeer_unmatched_aborts: BTreeMap<(PlayerHandle, T::Address), Frame>,
    /// Per-handle serve-retry backoff. A serve that times out records the frame
    /// before which no new serve for that handle may open. The delay grows
    /// exponentially with consecutive timeouts, so a peer that can drive the
    /// handshake but never completes it cannot keep the host paused in a
    /// near-continuous duty cycle: each aborted window must be repaid with
    /// host progress (frames advanced solo) before the next attempt.
    ///
    /// Cleared on a successful join. Bounded: at most one entry per reserved
    /// handle.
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
            npeer_next_serve_min_frame: Frame::NULL,
            pending_reactivation: None,
            npeer_closed_attempt_frames: BTreeMap::new(),
            npeer_unmatched_aborts: BTreeMap::new(),
            serve_retry: BTreeMap::new(),
        }
    }
}

/// Host-side per-join serving state, held in
/// [`HotJoinState::joining`](HotJoinState::joining) for the duration of a single
/// ack-gated join transaction.
///
/// The cached `snapshot` is captured **once** at serve time and re-sent on every
/// poll until the joiner acks (the reliable retransmit). Because the host is
/// paused while any serve is open, `frame` stays in the prediction window and
/// the cached state never goes stale, so the ack always matches an in-window
/// frame and no re-capture is needed.
#[cfg(feature = "hot-join")]
struct JoinServe<T>
where
    T: Config,
{
    /// The joiner endpoint's address (where the snapshot is re-sent).
    addr: T::Address,
    /// The activation frame `F` the snapshot was captured at. The join
    /// completes only when the joiner acks exactly this frame.
    frame: Frame,
    /// The snapshot captured once at `frame`, re-sent each poll (reliable
    /// retransmit). Cloned per send.
    snapshot: StateSnapshot,
    /// Number of polls since the serve began; aborts at the session's configured
    /// serve timeout (default [`DEFAULT_HOT_JOIN_SERVE_TIMEOUT_POLLS`]).
    polls_since_serve: usize,
}

#[cfg(feature = "hot-join")]
impl<T: Config> HotJoinState<T> {
    /// Returns `true` if the endpoint exclusively owns reserved-but-unjoined
    /// handle(s) — such an endpoint must not gate the host's sync transition and
    /// must not be auto-disconnected by the sync-timeout path while it waits for
    /// a joiner.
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

    /// Returns `true` when any handle owned by `endpoint` is still inside a
    /// timed-out serve's retry backoff (its next serve may not open yet).
    ///
    /// Used to withhold simulation inputs from a reserved endpoint only during
    /// that bounded window: the abandoned joiner cannot consume them, and
    /// sending would fill its `pending_output` before the retry can open.
    /// Normal reserved-slot traffic outside a backoff window is unchanged.
    fn endpoint_is_in_serve_backoff(&self, endpoint: &UdpProtocol<T>, saved_frame: Frame) -> bool {
        endpoint
            .handles()
            .iter()
            .any(|handle| !self.serve_retry_allows(*handle, saved_frame))
    }

    /// Returns `true` when this session does not serve hot-joins, holds
    /// `endpoint` reserved, and has not started an input stream to it, so it
    /// withholds simulation inputs, input-delay gap-fill included (#1057).
    ///
    /// A session that does not serve holds no reserved slot live: an N-peer
    /// joiner reserves the slots its snapshot carried dead (#1049), and a
    /// survivor reserves a slot it declared with `add_reserved_player`, or
    /// one whose `ReactivateSlot` it accepted until the reopen, or again
    /// after an abort. The slot's occupant may bind to the endpoint long
    /// before the reopen, but it defers inputs while it joins and sends no
    /// acks, and the reopen starts its stream with a backfill from its own
    /// activation frame
    /// ([`plan_joiner_backfill`](P2PSession::plan_joiner_backfill)). Inputs
    /// sent earlier would only fill `pending_output`, and at its limit the
    /// overflow disconnect re-armed the endpoint under the occupant,
    /// stranding it.
    ///
    /// A started stream keeps flowing, unless the coordinator's `JoinAborted`
    /// for a reopened attempt finds it unacknowledged: that discards it, so
    /// the endpoint reads as not started again (#1074). An `Input`
    /// message encodes `pending_output` as one run of consecutive frames from
    /// its oldest, and the backfill counts a queue whose oldest frame is at
    /// or below the activation frame as already covering it, so a gap left
    /// after that frame would mislabel every later frame. A serving session
    /// keeps sending to its reserved endpoints (pre-commit bridging) outside
    /// a serve's retry backoff.
    fn withholds_inputs_from_reserved(&self, endpoint: &UdpProtocol<T>) -> bool {
        !self.accept_hot_join
            && self.endpoint_is_reserved(endpoint)
            && !endpoint.input_stream_started()
    }

    /// Whether a new serve for `handle` may open at `saved_frame`.
    ///
    /// Serves are gated only while a previous timeout's backoff refund is
    /// outstanding. A peer that completes a join clears its retry entry; a peer
    /// that never acks must let the host advance a growing number of frames
    /// between aborted windows.
    fn serve_retry_allows(&self, handle: PlayerHandle, saved_frame: Frame) -> bool {
        self.serve_retry
            .get(&handle)
            .is_none_or(|retry| saved_frame >= retry.min_saved_frame)
    }

    /// Records one timed-out serve and schedules the next eligible frame.
    ///
    /// The delay doubles per consecutive timeout (1, 2, 4, ... frames) up to a
    /// 256-frame cap, so cumulative paused time can never dominate long-run host
    /// progress while still allowing a genuinely recovered peer to retry within
    /// a bounded number of frames. The delay is expressed in frames, not polls:
    /// the host only advances while unpaused, so stalled polls do not repay it.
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

    /// Clears the retry backoff after a join completes for `handle`.
    fn clear_serve_retry(&mut self, handle: PlayerHandle) {
        self.serve_retry.remove(&handle);
    }

    /// Returns `true` while a reactivation or serve is in flight: a joiner
    /// (set for a hot-joined session's whole lifetime), a 2-peer or N-peer
    /// serve, or a pending reactivation (reopened or not).
    ///
    /// Those paths can lower, restore, or reseed a slot's freeze without a
    /// coordinated-drop certificate, and neither relay-disengage model covers
    /// them, so the relay gate stays engaged meanwhile (#995).
    pub(super) fn reactivation_in_flight(&self) -> bool {
        self.joiner.is_some()
            || !self.joining.is_empty()
            || self.npeer.is_some()
            || self.serve_polling
            || self.pending_reactivation.is_some()
    }

    /// Returns `true` when this session carries any hot-join orchestration
    /// state that can open/commit/abort a serve or mutate connect status
    /// outside the ordinary event pass.
    ///
    /// Such a mutation can invalidate the poll-time confirmed-frame fold, so
    /// [`poll_hot_join`](P2PSession::poll_hot_join) must drop the cache. A
    /// plain P2P session built with the feature compiled in has none of these
    /// fields populated and keeps the single-fold reuse.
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

/// Per-handle hot-join serve retry state (see
/// [`HotJoinState::serve_retry`](HotJoinState::serve_retry)).
#[cfg(feature = "hot-join")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ServeRetry {
    /// Consecutive timed-out serves since the last success or clean reset.
    consecutive_timeouts: u32,
    /// Earliest saved frame at which a new serve for the handle may open.
    min_saved_frame: Frame,
}

/// Coordinator-side state for a single in-flight **N-peer** join serve
/// (chunk N2 of the Session-18 design).
///
/// Unlike the 2-peer [`JoinServe`], the snapshot is **not** captured at open:
/// the activation frame must clear the survivor cap (`F = S + 1` where
/// `S = L =` the coordinator's last-sent frame, frozen by the pause), but the
/// saved state at `S` may still embed *predicted* survivor inputs when the
/// request arrives. The serve therefore pauses first (fixing `L`), then waits —
/// still paused, with rollback repair running each `advance_frame` — until the
/// coordinator's own confirmed frame reaches `S` with no misprediction pending,
/// and only then captures (wait-then-capture). `ReactivateSlot{h, F}`
/// directives broadcast to survivors from the first poll (F is fixed at open),
/// shortening the barrier.
#[cfg(feature = "hot-join")]
struct NPeerServe<T>
where
    T: Config,
{
    /// The reserved handle being filled.
    handle: PlayerHandle,
    /// The joiner endpoint's address.
    joiner_addr: T::Address,
    /// `S = L =` the coordinator's last-sent (= last-saved, gated `EveryFrame`/
    /// zero-delay) frame at open. The snapshot is captured at exactly `S`.
    snapshot_frame: Frame,
    /// `F = S + 1`, the mesh-wide activation frame carried verbatim in every
    /// `ReactivateSlot` directive and lifecycle message of this attempt.
    activation_frame: Frame,
    /// The snapshot, captured once the wait-then-capture gate passes; re-sent
    /// to the joiner each poll thereafter (reliable retransmit).
    snapshot: Option<StateSnapshot>,
    /// Whether the joiner has acked the snapshot (`StateSnapshotAck(S)`).
    joiner_acked: bool,
    /// Survivor addresses snapshotted at open: running, non-reserved remote
    /// endpoints excluding the joiner's address. Fixed for the attempt (used
    /// for lifecycle fan-out).
    survivors: std::collections::BTreeSet<T::Address>,
    /// Survivors that have not yet acked `ReactivateSlot{h, F}`. Directives are
    /// re-sent to these each poll; a survivor that drops mid-join is pruned
    /// (its slot freezes via the normal machinery; the join continues).
    pending_acks: std::collections::BTreeSet<T::Address>,
    /// Number of polls since the serve opened; aborts at the session's
    /// configured serve timeout (shared with the 2-peer path).
    polls_since_serve: usize,
}

/// Post-serve lifecycle announcer (and responder) for the most recently
/// concluded N-peer serve.
///
/// Carries `JoinCommitted`/`JoinAborted{h, F}` to the joiner and every survivor
/// for [`NPEER_JOIN_LIFECYCLE_RESENDS`] polls (best-effort; see the constant's
/// rationale), then to each survivor that has not acknowledged it, every poll
/// until it does or the serve timeout's worth of polls runs out (#1084). A
/// survivor that misses the outcome stays reopened, and its slot holds the
/// whole mesh's confirmed frame below `F`; the coordinator cannot then advance
/// the frame-based retry backoff it owes, so re-sending only on a survivor ping
/// left the mesh frozen until a ping and a resend both got through.
///
/// The memo additionally outlives its resend budget as a responder in BOTH
/// outcomes (S34 fix round 1, CRITICAL-1): a duplicate
/// `StateSnapshotAck` from the joiner (which re-acks every poll until it
/// observes the outcome) re-arms one more lifecycle send, making joiner-side
/// lifecycle delivery effectively reliable for chunk N4 — committed AND
/// aborted alike (a buffered joiner never re-requests, so a lost abort burst
/// has no other re-delivery path).
#[cfg(feature = "hot-join")]
struct NPeerPostServe<T>
where
    T: Config,
{
    /// `true` = `JoinCommitted`, `false` = `JoinAborted`.
    committed: bool,
    /// The handle of the concluded attempt.
    handle: PlayerHandle,
    /// The activation frame `F` of the concluded attempt.
    frame: Frame,
    /// The snapshot frame `S = F - 1` (committed-case responder matching for
    /// duplicate `StateSnapshotAck`s).
    snapshot_frame: Frame,
    /// The joiner's address.
    joiner_addr: T::Address,
    /// The survivor fan-out set of the concluded attempt.
    survivors: std::collections::BTreeSet<T::Address>,
    /// Remaining announcer resends.
    resends_left: usize,
    /// Survivors that have not acknowledged the outcome with a concluded
    /// `ReactivateSlotAck`. Past the burst, the outcome is re-sent to them
    /// every poll while `ack_wait_polls_left` lasts (#1084).
    awaiting_ack: std::collections::BTreeSet<T::Address>,
    /// Remaining polls of the until-acknowledged phase, counted only past
    /// the burst. Starts at the serve timeout: the coordinator waits as long
    /// on an outcome's acks as on a serve's.
    ack_wait_polls_left: usize,
}

/// Survivor-side state for the single in-flight mesh join (chunk N3).
///
/// Created when a valid `ReactivateSlot{h, F}` directive arrives; cleared ONLY
/// by a matching `JoinCommitted` or `JoinAborted` from the directive's
/// coordinator (whose delivery the re-ack convergence loop makes reliable; see
/// [`NPEER_JOIN_LIFECYCLE_RESENDS`]). After the survivor acks
/// (`reopened == true`) it never self-reverts on a timeout guess — a
/// self-revert can race a commit it has not yet heard about, and the joiner's
/// protocol-level input acks would then let it prune `pending_output` for
/// inputs a re-frozen queue silently dropped (permanent silent desync). Nor
/// does it self-CLEAR on observed input progress — a live joiner legally feeds
/// the reopened queue before an eventual abort, so progress is not proof of a
/// commit. The only re-freeze paths are an explicit matching `JoinAborted`
/// (coordinator authority) and the normal graceful-drop machinery if the
/// joiner's endpoint later dies post-reopen.
#[cfg(feature = "hot-join")]
struct PendingReactivation<T>
where
    T: Config,
{
    /// The slot to reopen.
    handle: PlayerHandle,
    /// The activation frame `F` carried verbatim from the directive.
    frame: Frame,
    /// The coordinator that issued the directive. Lifecycle messages
    /// (`JoinCommitted`/`JoinAborted`) and duplicate directives must come from
    /// this address to match the attempt.
    coordinator_addr: T::Address,
    /// The joiner's address (the registry owner of `handle`).
    joiner_addr: T::Address,
    /// The slot's connection status captured immediately before any mutation
    /// (`disconnected == true`, `last_frame ==` the pre-reopen freeze frame).
    /// Restored verbatim on a matching `JoinAborted` after reopen.
    pre_freeze_status: ConnectionStatus,
    /// The slot's frozen value (queue `last_confirmed_input`) captured
    /// immediately before any mutation. Restored on a matching `JoinAborted`
    /// after reopen: the reopened queue's own tracked value is NOT a valid
    /// restore source, because any joiner input it confirmed before the abort
    /// overwrote it (see [`InputQueue::refreeze_with_value`]).
    ///
    /// [`InputQueue::refreeze_with_value`]: crate::__internal::InputQueue::refreeze_with_value
    pre_freeze_input: Option<T::Input>,
    /// Whether the slot has been reopened (and the ack sent). Set once the
    /// joiner endpoint reaches `Running`.
    reopened: bool,
    /// Whether this survivor refused the attempt because it cannot backfill
    /// the activation window toward the joiner (#953). A refused attempt is
    /// never reopened or acknowledged: the slot stays frozen and reserved,
    /// and the coordinator's serve, which needs this survivor's ack to
    /// commit, aborts on its own timeout. The latch keeps the refusal from
    /// re-running on every poll until then.
    backfill_refused: bool,
}

/// An activation-window backfill toward a joiner, gathered before anything
/// is mutated (#953). See [`P2PSession::plan_joiner_backfill`].
#[cfg(feature = "hot-join")]
enum JoinerBackfill<I: Copy + Clone + PartialEq + Eq + Default> {
    /// Nothing to queue: the window is empty or the organic stream covers it.
    Covered,
    /// Queue `window`, one map of the local players' inputs per frame from
    /// `F`, clearing the endpoint's pending output first when `clear`.
    Queue {
        clear: bool,
        window: Vec<BTreeMap<PlayerHandle, PlayerInput<I>>>,
    },
}

/// Whether a reactivated-slot gossip re-seed also arms the per-slot merge
/// reactivation floor (session-33 round-2 review Finding 1).
///
/// The floor's `>= F - 1` re-drop theorem holds only in COMMITTED worlds, so
/// only commit-evidence callers (coordinator commit, survivor `JoinCommitted`
/// receipt, commit-evidence implied/local close) may arm it; the pre-commit
/// survivor reopen seeds only. An aborted attempt therefore never leaves a
/// floor behind, and the mesh's genuine `{disconnected, f0}` gossip
/// re-converges the slot — see [`UdpProtocol::arm_reactivation_floor`] for
/// the full argument and the stall this prevents.
#[cfg(feature = "hot-join")]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum FloorArming {
    /// Commit evidence in hand: seed the caches AND arm the floor at `F - 1`.
    CommitEvidence,
    /// Pre-commit reopen: seed the caches only (the pending-reactivation
    /// shield owns the attempt window; the floor stays unarmed so an abort
    /// converges).
    SeedOnly,
}

/// Joiner-side hot-join state machine.
#[cfg(feature = "hot-join")]
struct JoinerState<T>
where
    T: Config,
{
    /// The local handle this joiner is filling.
    local_handle: PlayerHandle,
    /// The host address this joiner connects to. For the N-peer role this is
    /// the **coordinator** (the peer that serves the snapshot and owns the
    /// join lifecycle).
    host_addr: T::Address,
    /// Whether this joiner is rejoining an **N-peer mesh** (more than one
    /// distinct remote machine registered at build time). Selects the chunk-N4
    /// buffer-then-apply lifecycle in
    /// [`poll_hot_join_joiner`](P2PSession::poll_hot_join_joiner); `false` is
    /// the unchanged 2-peer flow. Computed once at build (the mesh shape is
    /// fixed by the registry), so the discrimination is structural, not
    /// inferred from received traffic — a snapshot of the wrong serve shape is
    /// rejected fail-closed by whichever role holds it.
    npeer: bool,
    /// The requests the user must process, in order, before the next normal
    /// `advance_frame` output: 2-peer apply queues `[LoadGameState(F)]`;
    /// N-peer apply queues `[LoadGameState(S), AdvanceFrame(bridge)]` (the
    /// one-frame bridge from state@`S` to state@`F`). Drained as a single
    /// batch on the next `advance_frame` call.
    pending_requests: Vec<FortressRequest<T>>,
    /// The frame the joiner applied (and acks): the 2-peer activation frame
    /// `F`, or the N-peer **snapshot** frame `S` (`StateSnapshotAck` carries
    /// the snapshot frame in both roles — it is what the serving side keys its
    /// ack matching on). In the 2-peer role `Some` drives the bounded
    /// ack-resend below; in the N-peer role it marks the attempt applied (no
    /// post-apply resend exists there — the commit that triggered the apply
    /// proves the coordinator consumed the ack).
    applied_frame: Option<Frame>,
    /// Remaining polls for which the joiner will re-send its
    /// `StateSnapshotAck` (ack-loss tolerance). Counts down each
    /// [`poll_remote_clients`](crate::P2PSession::poll_remote_clients); resends stop
    /// when it reaches zero or the joiner starts receiving host inputs for
    /// frames `>=` the acked frame. Re-armed to the session's configured
    /// budget (default [`DEFAULT_HOT_JOIN_ACK_RESENDS`]).
    ack_resends_remaining: usize,
    /// N-peer late-apply buffer (Session-18 design §5): the received snapshot
    /// (plus its decoded bridge inputs) held **without applying** — no
    /// `LoadGameState` is emitted, the session stays
    /// [`HotJoining`](SessionState::HotJoining) — until the coordinator's
    /// matching `JoinCommitted{handle, F}` arrives. Discarded on a matching
    /// `JoinAborted` (retry from scratch; nothing user-visible was loaded),
    /// on coordinator-endpoint death (teardown; the app observes the
    /// endpoint's `Disconnected` event), on the bounded buffered-attempt
    /// timeout (terminal teardown, same `Disconnected` surface — see
    /// [`BufferedNPeerSnapshot::polls_buffered`]), or when the apply on the
    /// matching commit fails (terminal teardown, #965). A snapshot at a strictly
    /// NEWER frame than the buffered one supersedes it (R3 monotonicity
    /// proves it is a newer attempt — S34 fix round 1, CRITICAL-1(b)).
    /// Always `None` in the 2-peer role.
    buffered: Option<BufferedNPeerSnapshot<T>>,
    /// Closed-attempt tombstone (S34 fix round 1, CRITICAL-1(b)): the highest
    /// snapshot frame of any attempt this joiner has CLOSED (abort discard,
    /// matching-handle abort with no buffer, coordinator-loss teardown, or
    /// the bounded buffered-attempt timeout's terminal teardown).
    /// `buffer_npeer_snapshot` rejects snapshots at or below it — a stale
    /// retransmit of a closed attempt (the serve retransmits every poll, so
    /// copies are legitimately in flight at the close) must never be
    /// re-buffered: a buffered joiner stops requesting, and the re-buffered
    /// attempt's lifecycle no longer exists anywhere. R3 makes every genuine
    /// new attempt's snapshot frame strictly higher, so the tombstone never
    /// blocks progress. `Frame::NULL` until the first close.
    closed_attempt_snapshot_frame: Frame,
    /// Remote endpoints that were NOT yet `Running` at the N-peer apply (S34
    /// fix round 1, discovered finding F2): `send_encoded_input` is a no-op on a
    /// non-Running endpoint, so the joiner's own inputs from `F` onward never
    /// reach a survivor whose handshake completes after the apply — that
    /// survivor's session-level sequence check (expecting exactly `F`) then
    /// drops every later input forever. At each such endpoint's first
    /// observed `Running`, the joiner backfills its own inputs
    /// `[F, last_added]` onto the endpoint's reliable queue
    /// ([`P2PSession::backfill_joiner_pending_inputs`] — the same primitive
    /// the survivor reopen uses in the opposite direction) and removes it
    /// from this set. If the window cannot be queued, the joiner tears down
    /// instead (#953). Always empty in the 2-peer role and before the apply.
    pending_backfill: std::collections::BTreeSet<T::Address>,
    /// Terminal-teardown latch (chunk N5 fix round 1). Set by
    /// [`P2PSession::teardown_npeer_joiner_terminal`] when this joiner
    /// concludes its session is unrecoverable: the buffered-attempt timeout
    /// fired with no lifecycle close (the attempt's outcome is unknowable —
    /// a lost-commit world has no in-session recovery at all), the
    /// committed joiner detected a disconnect fold it structurally cannot
    /// comply with (a converged freeze below its snapshot baseline), or the
    /// apply on the matching `JoinCommitted` failed after the coordinator
    /// committed the slot (#965), or the running joiner cannot backfill its
    /// activation window to a survivor whose handshake finished late
    /// (#953). After a failed apply the session is still `HotJoining` and
    /// its sync layer may be partly reset to `S`; `advance_frame` keeps
    /// returning `NotSynchronized`, so it is never read.
    ///
    /// Durable by design (the MAJOR-2 lesson: `is_synchronized()` latches
    /// true for `Running | Disconnected | Shutdown` endpoints, so a bare
    /// `Synchronizing` fail-closed state silently resumes on the next
    /// disconnect-path event). While set:
    /// - [`check_initial_sync`](P2PSession::check_initial_sync) refuses the
    ///   `Synchronizing -> Running` flip, so `advance_frame` keeps returning
    ///   `NotSynchronized` forever;
    /// - the N-peer joiner poll arm is inert (nothing is drained, buffered,
    ///   acked, or requested — no snapshot can half-resurrect the session);
    /// - every remote endpoint has been disconnected (the session is DARK:
    ///   no keepalives reach the mesh, which is the documented
    ///   joiner-teardown contract — see
    ///   [`close_reopened_pending_on_joiner_endpoint_death`](P2PSession::close_reopened_pending_on_joiner_endpoint_death)
    ///   — that lets every survivor's ordinary disconnect timeout fire and
    ///   recover the slot boundedly even if the app keeps polling).
    ///
    /// The app observes the conventional endpoint-`Disconnected` event for
    /// the coordinator (the same surface as coordinator-loss teardown) and
    /// rebuilds with a fresh session.
    torn_down: bool,
}

/// An N-peer joiner's buffered (received-but-not-applied) snapshot — see
/// [`JoinerState::buffered`].
#[cfg(feature = "hot-join")]
struct BufferedNPeerSnapshot<T>
where
    T: Config,
{
    /// The snapshot exactly as received (frame = `S`).
    snapshot: StateSnapshot,
    /// The bridge inputs decoded (and validated: exactly `num_players`
    /// fixed-width values) at buffer time, so a malformed blob is rejected
    /// **before** the snapshot is acked.
    bridge_inputs: Vec<T::Input>,
    /// `F = S + 1`, the attempt's activation frame. Lifecycle messages
    /// (`JoinCommitted`/`JoinAborted`) must match this frame exactly —
    /// stale messages from other attempts are ignored fail-closed.
    activation_frame: Frame,
    /// Polls this attempt has spent buffered awaiting its lifecycle close
    /// (chunk N5, S34 residual 2). The per-poll re-ack + the coordinator's
    /// outcome-symmetric responder make a lost lifecycle BURST recoverable,
    /// but a permanently lossy joiner-bound path (acks flow, closes never
    /// arrive) — or a future multi-slot serve orphaning the post-serve memo —
    /// would otherwise leave the buffer waiting forever (a buffered joiner
    /// stops requesting, so nothing else can ever unstick it). Incremented
    /// once per [`P2PSession::poll_remote_clients`] while buffered; on
    /// reaching the session's `hot_join.serve_timeout_polls` budget (the
    /// serve-side symmetry partner: neither side outwaits the other's
    /// conclusion by an unbounded margin) the buffer is discarded, the
    /// attempt tombstoned, and the joiner TEARS DOWN TERMINALLY
    /// ([`P2PSession::teardown_npeer_joiner_terminal`] — fix round 1,
    /// MAJOR-1). An in-session retry is unsound here: the unheard close may
    /// have been the COMMIT (this joiner already acked, so the barrier may
    /// have fired), after which the slot is no longer reserved, a resumed
    /// `JoinRequest` is silently ignored, and the committed-but-silent slot
    /// stalls the whole mesh while the retrying joiner's own polling keeps
    /// every endpoint alive. A superseding strictly-newer snapshot rebuilds
    /// this struct, so the counter resets per attempt.
    ///
    /// Budget units (honest trade): the budget counts THIS session's own
    /// `poll_remote_clients` calls, not wall-clock time — a fast-polling
    /// joiner shrinks the real-time window (at the validated floor of 2 it
    /// is nearly immediate). With the terminal conclusion that trade is
    /// safe: a too-small budget costs a clean bounded re-join (teardown →
    /// the survivors' bounded slot recovery → fresh-session retry at a
    /// strictly later frame), never a wedge — whereas the pre-fix
    /// in-session retry turned the same underestimate into the permanent
    /// commit-flavor stall above.
    polls_buffered: usize,
}

/// Construction-time hot-join configuration handed from [`crate::SessionBuilder`] to
/// [`P2PSession::new`]. Folded into [`HotJoinState`] inside the constructor.
#[cfg(feature = "hot-join")]
pub(crate) struct HotJoinConfig<T>
where
    T: Config,
{
    /// Handles reserved for future joiners (host role).
    pub(crate) reserved_slots: std::collections::BTreeSet<PlayerHandle>,
    /// Whether this session serves hot-joins.
    pub(crate) accept_hot_join: bool,
    /// Joiner-side state, present only for sessions built via
    /// `start_hot_join_session`.
    pub(crate) joiner: Option<JoinerStateInit<T>>,
    /// Host-side serve timeout in polls (defaults to
    /// [`DEFAULT_HOT_JOIN_SERVE_TIMEOUT_POLLS`]). Guaranteed `>= 2` by the builder.
    pub(crate) serve_timeout_polls: usize,
    /// Maximum complete encoded `StateSnapshot` wire-message size the host will
    /// serve (defaults to [`DEFAULT_HOT_JOIN_MAX_SNAPSHOT_WIRE_BYTES`]).
    pub(crate) max_snapshot_wire_bytes: usize,
    /// Joiner-side ack-resend budget in polls (defaults to
    /// [`DEFAULT_HOT_JOIN_ACK_RESENDS`]).
    pub(crate) ack_resends: usize,
}

/// Construction-time joiner configuration. Mirrors [`JoinerState`] but holds
/// only the inputs known at build time.
#[cfg(feature = "hot-join")]
pub(crate) struct JoinerStateInit<T>
where
    T: Config,
{
    /// The local handle this joiner fills.
    pub(crate) local_handle: PlayerHandle,
    /// The host address this joiner connects to.
    pub(crate) host_addr: T::Address,
    /// Whether this joiner targets an N-peer mesh (more than one distinct
    /// remote machine registered) — see [`JoinerState::npeer`]. Derived in
    /// `SessionBuilder::finish_hot_join_session` as
    /// `distinct_remote_machine_count() > 1`, on the public
    /// `start_hot_join_session` path and the test bypass alike (the S20 N>=3
    /// build guards lifted in chunk N5).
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

/// Decodes one fixed-width input from peer-controlled coordinated-drop
/// backfill bytes.
///
/// The caller has already sliced the chunk to the configured input width. The
/// bounded codec must still run before exact-consumption validation: a custom
/// `Config::Input` deserializer can request a Serde-managed length-prefixed
/// temporary container or recursively decode and discard a helper even though
/// the resulting input is `Copy`. Direct allocations inside a hand-written
/// deserializer remain that implementation's responsibility.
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

/// Which effects of the shared frame driver to run.
///
/// The normal game-loop call advances the simulation and therefore requires a
/// local sample for the next frame. The recovery call services already-received
/// remote inputs at the existing boundary: it must repair and record the
/// confirmed prefix without requiring, sending, or consuming a local sample,
/// and without advancing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FrameDriveMode {
    /// Require local input, send it, and advance the simulation by one frame.
    Advance,
    /// Repair and record the confirmed prefix without local input or advance.
    Recover,
}

/// Coordinated graceful-drop state, transitions, and drive/poll logic.
///
/// This responsibility was extracted from `p2p_session.rs` as a
/// behavior-preserving module split (#593). The methods remain inherent
/// methods on [`P2PSession`] and use the parent module's private state.
mod coordinated_drop;
/// Donor selection, backfill transfer, and commit certificate staging for
/// coordinated graceful drops.
///
/// Extracted from `coordinated_drop.rs` as a behavior-preserving module split
/// (#593/#830). The methods remain inherent methods on [`P2PSession`].
mod coordinated_drop_transfer;

/// Hot-join and N-peer orchestration for [`P2PSession`].
///
/// Extracted from `p2p_session.rs` as a behavior-preserving module split
/// (#593). The whole module is gated on the `hot-join` feature, matching the
/// moved methods and their parent callers.
#[cfg(feature = "hot-join")]
mod hot_join;

/// The connect-status each confirmed frame is forwarded to spectators with
/// around a hot-join reopen (#1097).
#[cfg(feature = "hot-join")]
mod spectator_status;

/// Connection lifecycle, sync-health, and pessimistic-floor logic.
///
/// Extracted from `p2p_session.rs` as a behavior-preserving module split
/// (#593). These remain inherent methods on [`P2PSession`].
mod lifecycle;

/// Hidden diagnostics and deterministic-simulation probes for [`P2PSession`].
///
/// Extracted from `p2p_session.rs` as a behavior-preserving module split
/// (#593). These remain inherent methods on [`P2PSession`].
mod diagnostics;

/// Player-handle classification and address lookup for [`P2PSession`].
///
/// Extracted from `p2p_session.rs` as a behavior-preserving module split
/// (#593/#830). These remain inherent methods on [`P2PSession`].
mod handles;

impl<T: Config> P2PSession<T> {
    /// Creates a new [`P2PSession`] for players who participate on the game input. After creating the session, add local and remote players,
    /// set input delay for local players and then start the session. The session will use the provided socket.
    ///
    /// Note: This is an internal constructor called via SessionBuilder. The many parameters are
    /// acceptable here because users interact through the builder pattern, not this method directly.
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
        // Route construction-time violations (e.g. a failed frame-delay setup or
        // reserved-slot freeze) to the configured observer, the same as runtime
        // entry points do.
        let _violation_scope = violation_observer
            .as_ref()
            .map(|observer| crate::telemetry::push_violation_observer(Arc::clone(observer)));
        // local connection status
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

        // sync layer & set input delay
        let mut sync_layer = SyncLayer::try_for_p2p(num_players, max_prediction, queue_length)?;
        for (player_handle, player_type) in players.handles.iter() {
            if matches!(player_type, PlayerType::Local) {
                // This should never fail during construction as player handles are validated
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

        // initial session state - if there are no endpoints, we don't need a synchronization phase
        let state = if players.remotes.is_empty() && players.spectators.is_empty() {
            SessionState::Running
        } else {
            SessionState::Synchronizing
        };

        // A hot-joiner starts in HotJoining and only transitions to Running once
        // it has synchronized with the host AND applied a state snapshot.
        #[cfg(feature = "hot-join")]
        let state = if hot_join.joiner.is_some() {
            SessionState::HotJoining
        } else {
            state
        };

        // Stamp the join-start time for a joiner (read the injected clock before
        // `protocol_config` is moved into the session below). `None` on any
        // non-joiner marks "did not hot-join" for `hot_join_metrics`.
        #[cfg(feature = "hot-join")]
        let hot_join_timing = HotJoinTiming {
            join_started_at: hot_join
                .joiner
                .is_some()
                .then(|| clock_now(protocol_config.clock.as_ref())),
            became_running_at: None,
            polls_while_joining: 0,
        };

        // For each reserved (but not-yet-joined) slot, freeze its input queue and
        // mark it disconnected so it behaves exactly like a Feature-5 dropped slot
        // from frame 0: frozen default input, ignored by `confirmed_frame`. The
        // host then runs solo until a joiner fills the slot.
        #[cfg(feature = "hot-join")]
        for &handle in &hot_join.reserved_slots {
            // Reserved slots have no confirmed inputs yet (frozen from frame 0),
            // so there is no agreed freeze frame to roll back to. Passing
            // `Frame::NULL` leaves `last_confirmed_input` untouched (`None`),
            // preserving the existing default-input-from-frame-0 behavior.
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
                // A reserved hot-join slot is born disconnected: this is its
                // INITIAL state, not a `connected -> disconnected` runtime
                // transition, so it deliberately keeps the epoch-0 baseline
                // (NOT routed through `arm_status_epoch`). Its first reactivation
                // arms 0 -> 1; epoch 0 = "no drop cycle observed yet", which is
                // exactly the legacy uniform-epoch baseline a never-touched
                // connected slot also carries.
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
            // in lockstep mode, rollback saving never happens (desync detection saves scheduled
            // frames into `checksum_cells` instead), but we use the last saved frame to control
            // marking frames confirmed, so we need to turn off sparse saving to ensure that frames
            // are marked as confirmed - otherwise we will never advance the game state.
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::Configuration,
                "Sparse saving setting is ignored because lockstep mode is on (max_prediction set to 0), so only scheduled checksum frames are saved"
            );
            SaveMode::EveryFrame
        } else {
            save_mode
        };

        // alloc-bound: `max_prediction / interval + 2` cells, at most
        // `max_prediction + 2` (2 in lockstep); allocated only when desync
        // detection is on with Sparse saving or in lockstep. The cursor stays
        // within `max_prediction` frames of the current frame, so it can only
        // ever read that many scheduled frames.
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
            replay_checksums_void_from: None,
            disconnect_behavior,
            halt_confirmed_ceiling: None,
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
                }),
                serve_timeout_polls: hot_join.serve_timeout_polls,
                max_snapshot_wire_bytes: hot_join.max_snapshot_wire_bytes,
                ack_resends: hot_join.ack_resends,
                npeer: None,
                serve_polling: false,
                npeer_post: None,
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

    /// Registers local input for a player for the current frame. This should be successfully called for every local player before calling [`advance_frame()`](Self::advance_frame).
    /// If this is called multiple times for the same player before advancing the frame, older given inputs will be overwritten.
    ///
    /// # Errors
    /// - Returns a [`FortressError`] when the given handle does not refer to a local player.
    ///
    pub fn add_local_input(
        &mut self,
        player_handle: PlayerHandle,
        input: T::Input,
    ) -> Result<(), FortressError> {
        let _violation_scope = self.scoped_violation_observer();
        // make sure the input is for a registered local player (zero-allocation check)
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

    /// You should call this to notify Fortress Rollback that you are ready to advance your gamestate by a single frame.
    /// Returns an order-sensitive [`RequestVec`]. You should fulfill all requests in the exact order they are provided.
    /// Failure to do so will result in incorrect game state, potential desync, or errors returned from subsequent API calls.
    ///
    /// # Hot-join host pause
    ///
    /// With the `hot-join` feature, while a host is actively serving a join
    /// (from the moment it captures the snapshot until the joiner acks or the
    /// serve times out), this method returns an **empty** request set without
    /// advancing the simulation. In the 2-peer reserved-slot shape a serving
    /// host has no other active player, so pausing for the ~1–2 RTT handshake is
    /// safe and bounds the whole transaction: `current_frame` stays fixed (so
    /// the cached snapshot frame remains in the prediction window and the ack
    /// always matches an in-window frame) and the joiner-endpoint send queue
    /// cannot grow. In an N-peer mesh (3+ machines) the serving coordinator
    /// pauses the same way — the frozen last-sent frame is what caps every
    /// survivor's confirmed frame at the snapshot frame — except that
    /// rollback **repair** still runs during the pause (a misprediction
    /// discovered mid-serve must be repaired before the snapshot can be
    /// captured), so the request set may carry repair work. The pause
    /// triggers **only** while a join is in flight; a normal session (or an
    /// idle host with an unfilled reserved slot) advances exactly as usual.
    /// Keep calling `advance_frame` (and/or
    /// [`poll_remote_clients`](Self::poll_remote_clients)) during the pause to
    /// drive the handshake to completion.
    ///
    /// # Errors
    /// - Returns a [`FortressError`] if the provided player handle refers to a remote player.
    /// - Returns a [`FortressError`] if the session is not yet ready to accept input. In this case, you either need to start the session or wait for synchronization between clients.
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
    /// - Returns [`FortressError::NotSynchronized`] if the session is not running.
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

    /// Shared frame driver for [`Self::advance_frame`] and
    /// [`Self::recover_confirmed_inputs`].
    ///
    /// Every network, confirmation, rollback, and recording effect is shared;
    /// the mode flips the local-input proof/send, the frame-0 save, the
    /// simulation advance, and the prediction-stall accounting, so recovery
    /// cannot drift from the normal path.
    fn drive_frame(&mut self, mode: FrameDriveMode) -> FortressResult<RequestVec<T>> {
        let advancing = mode == FrameDriveMode::Advance;
        let _violation_scope = self.scoped_violation_observer();
        // receive info from remote players, trigger events and send messages
        self.poll_remote_clients();

        // Apply propagated disconnect knowledge before the state gate. Under
        // Halt, a remote-reported drop must fail closed on the detecting call
        // itself instead of advancing one extra frame.
        if self.update_player_disconnects() {
            self.confirmed_frame_cache = None;
        }

        // A prune can land AFTER `drive_floor_round` sampled the endpoints: an
        // in-poll silence-timeout `Event::Disconnected`, or the propagated
        // disconnect fold just above. Re-detect so a same-advance prune resets
        // every relay's floor-round freshness before the confirmation fold
        // below can consume a pre-prune `round_floor`. The call is
        // unconditional: a prune that drops the session out of the relay
        // topology still mutated the fold's terms, so a post-prune topology
        // check could miss it. The scan is O(remotes) and only resets state
        // when a transition is actually latched.
        self.reset_floor_round_on_prune();

        // session is not running and synchronized
        if self.state != SessionState::Running {
            return Err(FortressError::NotSynchronized);
        }

        // The application has executed the previous call's requests, so any
        // rollback correction whose speculative checksums were recorded is now
        // observable in the saved-state cells.
        self.finalize_pending_replay_checksums();

        // Hot-join: if a snapshot was just applied, the joiner must restore the
        // received state BEFORE any normal-path AdvanceFrame. Return exactly
        // the apply's queued batch for this call (2-peer: the sole
        // LoadGameState(F); N-peer: LoadGameState(S) followed by the one
        // bridge AdvanceFrame reaching state@F); subsequent calls run the
        // normal path from the activation frame.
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

        // N-peer hot-join coordinator PAUSE (chunk N2): like the 2-peer pause
        // below, the simulation must not advance to a new frame while an N-peer
        // serve is open — the pause is what freezes the coordinator's last-sent
        // frame `L` and thereby caps every survivor's confirmed frame at `L`.
        // UNLIKE the 2-peer pause, rollback repair MUST still run: the serve's
        // wait-then-capture gate holds the snapshot until the coordinator's own
        // confirmed frame reaches `S = L` with no misprediction pending, and a
        // misprediction discovered DURING the wait (a survivor's late input for
        // a frame <= L differing from the prediction baked into saved state)
        // would otherwise never be repaired — the wait would deadlock into the
        // Phase-4 abort or, worse, a gate without the misprediction check would
        // serve a speculative state. The 2-peer arm below keeps its exact empty
        // return: its sole remote slot is frozen for the entire serve (no
        // prediction episodes), so no rollback can pend there.
        #[cfg(feature = "hot-join")]
        if self.hot_join.npeer.is_some() {
            return self.advance_frame_npeer_paused();
        }

        // Hot-join host PAUSE: while a join is being served (ack-gated), the solo
        // host must NOT advance the simulation. `poll_remote_clients` above
        // already drove the handshake this call; returning an empty request set
        // here holds `current_frame`/`last_saved_frame` stable so (a) the cached
        // serve snapshot frame stays in the prediction window and the ack always
        // matches an in-window frame, and (b) the joiner-endpoint `pending_output`
        // cannot grow (no `send_encoded_input` happens), structurally preventing the
        // pending-output overflow disconnect. Strictly gated on a non-empty
        // `joining` map, so a normal (non-hot-join, or idle-host) session is never
        // paused. Resumes automatically once the join completes or times out.
        #[cfg(feature = "hot-join")]
        if !self.hot_join.joining.is_empty() {
            return Ok(RequestVec::<T>::new());
        }

        // check if input for all local players is queued (zero-allocation via iterator)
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
                // The input step below records each local input in its status
                // row. Check the row exists now, before the rollback, so this
                // error leaves the session as it found it (#918).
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
        // Collect, send, compare and check the last checksums against the other peers. The timing
        // of this is important: since the checksum comparison looks at the current confirmed frame,
        // (and the sync layer will happily mark a frame as confirmed after requesting rollback and
        // resimulation of it, at which point that frame's new checksum will not be stored yet), we
        // must examine our checksum state *before* the sync layer is able to mark any frames as
        // confirmed.
        if self.desync_detection != DesyncDetection::Off {
            self.check_checksum_send_interval();
            self.compare_local_checksums_against_peers();
        }

        // This list of requests will be returned to the user.
        // SmallVec inline capacity of 4 covers the typical case (save + advance)
        // without heap allocation. During rollback, it spills to the heap as needed.
        // An `Err` below drops every request built here, saves included, so
        // each one routed through `fail_closed_if_rollback_dropped` without a
        // rollback restores this (#933). The spectator flush's `?` can drop
        // only the frame-0 save, which every advance at frame 0 pushes again.
        let last_saved_at_entry = self.sync_layer.last_saved_frame();
        let mut requests = RequestVec::<T>::new();

        /*
         * ROLLBACKS AND GAME STATE MANAGEMENT
         */

        // if in lockstep mode, we will only ever request to advance the frame when all inputs for
        // the current frame have been confirmed; therefore there's no need to roll back, and hence
        // no need to ever save the game state either.
        let lockstep = self.in_lockstep_mode();

        // if we are in the first frame, we have to save the state
        if advancing && self.sync_layer.current_frame() == 0 && !lockstep {
            requests.push(self.sync_layer.save_current_state());
        }

        // find the confirmed frame for which we received all inputs. Reuse the
        // poll-time mesh fold when no endpoint event or disconnect propagation
        // mutated a folding input since it was computed.
        let confirmed_frame = self
            .confirmed_frame_cache
            .take()
            .unwrap_or_else(|| self.confirmed_frame_fold());

        // send confirmed inputs to spectators BEFORE any rollback mutates the
        // sync layer. The flush consumes only already-confirmed inputs, so it
        // can run first, and ordering it first means a spectator-flush failure
        // can never discard the rollback requests built below (the
        // already-applied correction the application still has to execute).
        self.send_confirmed_inputs_to_spectators(confirmed_frame)?;

        // check game consistency and roll back, if necessary
        if !lockstep {
            // the disconnect frame indicates if a rollback is necessary due to a previously
            // disconnected player (whose input would have been incorrectly predicted).
            let first_incorrect = self
                .sync_layer
                .check_simulation_consistency(self.disconnect_frame);
            // if we have an incorrect frame, then we need to rollback
            if first_incorrect != Frame::NULL {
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
                self.adjust_gamestate(first_incorrect, confirmed_frame, &mut requests)?;
                self.disconnect_frame = Frame::NULL;
            }

            // request gamestate save of current frame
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
                // The current frame's state changes only when this call
                // re-simulated. Otherwise a cell that already holds this frame
                // is current, so stalled and non-advancing calls do not re-save.
                let resimulated = requests
                    .iter()
                    .any(|request| matches!(request, FortressRequest::LoadGameState { .. }));
                self.push_checksum_cell_save(&mut requests, resimulated);
            } else {
                // without sparse saving, always save the current frame after correcting and rollbacking
                requests.push(self.sync_layer.save_current_state());
            }
        } else {
            // Lockstep simulates each frame once, with confirmed inputs, so a
            // scheduled checksum frame needs only one save; with desync
            // detection off there are no checksum cells and nothing is saved.
            self.push_checksum_cell_save(&mut requests, false);
            // A drop arms `disconnect_frame` for a re-simulation that lockstep
            // never runs: every frame it simulated used confirmed inputs. Clear
            // it here as the rollback path does after `adjust_gamestate`, or the
            // checksum deferral would skip every later frame for the rest of the
            // session (#905). A frame that a drop's cut changes after lockstep
            // ran it is a real divergence, and comparing it reports that.
            self.disconnect_frame = Frame::NULL;
        }

        /*
         *  SEND OFF AND THROW AWAY INPUTS BEFORE THE CONFIRMED FRAME
         */

        // The spectator flush ran before the rollback section above (so a
        // flush failure cannot discard the rollback requests).

        // record confirmed inputs to the replay recorder before they are discarded
        self.record_confirmed_inputs(confirmed_frame);

        // set the last confirmed frame and discard all saved inputs before that frame
        self.sync_layer
            .set_last_confirmed_frame(confirmed_frame, self.save_mode);

        /*
         *  WAIT RECOMMENDATION
         */

        // check time sync between clients and send wait recommendation, if appropriate
        self.check_wait_recommendation();

        /*
         *  INPUTS
         */

        // Only a normal advance proves, registers, and sends a local sample. The
        // recovery mode deliberately leaves any pending local input untouched
        // and services the remote rows that are already present.
        if advancing {
            // register local inputs in the system and send them (zero-allocation via iterator)
            let mut local_input_error = None;
            for handle in self.player_reg.local_player_handles_iter() {
                // The check above proved these exist; an error here still fails
                // closed if this advance already completed a rollback (#918).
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
                // send the input into the sync layer
                let actual_frame = self.sync_layer.add_local_input(handle, *player_input);
                player_input.frame = actual_frame;
                // if the input has not been dropped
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

            // if the local inputs have not been dropped by the sync layer, send to all remote clients
            if !self
                .local_inputs
                .iter()
                .flatten()
                .any(|input| input.frame == Frame::NULL)
            {
                // Encode the local inputs once, at the first endpoint ready for
                // them, and share the bytes with the rest (#893). `None` means
                // not yet encoded; `Some(None)` means the encode failed.
                let mut encoded_frame: Option<Option<Frame>> = None;
                for endpoint in self.player_reg.remotes.values_mut() {
                    // A timed-out serve's retry backoff is a bounded no-serve window:
                    // the abandoned joiner cannot consume simulation inputs, and
                    // sending them would fill `pending_output` before the retry opens.
                    // A session that does not serve withholds inputs from a reserved
                    // endpoint until the reopen starts its stream (#1057). Otherwise
                    // reserved-slot input traffic is unchanged (the joiner's handshake,
                    // any pre-commit bridging and a started stream still work).
                    #[cfg(feature = "hot-join")]
                    if self
                        .hot_join
                        .endpoint_is_in_serve_backoff(endpoint, self.sync_layer.last_saved_frame())
                        || self.hot_join.withholds_inputs_from_reserved(endpoint)
                    {
                        endpoint.send_all_messages(&mut self.socket);
                        continue;
                    }
                    // The endpoint's Running and pending-output checks come
                    // first, so a peer at its limit is disconnected even when
                    // the inputs cannot be encoded.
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
            // Recovery has no input send to piggyback the flush on, but the
            // checksum pass, wait recommendation, and spectator stream above
            // can queue messages after the poll's own final flush. Send them on
            // this call so recovery leaves the transport in the same state as
            // an advance.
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
                // lockstep mode: only advance if the current frame has inputs confirmed from all other
                // players.
                self.sync_layer.last_confirmed_frame() == self.sync_layer.current_frame()
            } else {
                // rollback mode: advance as long as we aren't past our prediction window
                let frames_ahead = if self.sync_layer.last_confirmed_frame().is_null() {
                    // we haven't had any frames confirmed, so all frames we've advanced are "ahead"
                    self.sync_layer.current_frame().as_i32()
                } else {
                    // we're not at the first frame, so we have to subtract the last confirmed frame
                    self.sync_layer.current_frame() - self.sync_layer.last_confirmed_frame()
                };
                frames_ahead < self.max_prediction as i32
            };
        if can_advance {
            // get correct inputs for the current frame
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
            // advance the frame count
            self.sync_layer.advance_frame();
            // clear the local inputs after advancing the frame to allow new inputs to be ingested
            self.local_inputs.fill(None);
            requests.push(FortressRequest::AdvanceFrame { inputs });

            // Record the forward (visual) advance and sample confirmation lag:
            // how many frames ahead of the last confirmed frame we now are.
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
            // A prediction-window stall: the window is full, so the network is
            // throttling the local simulation (waiting on a peer to confirm).
            // Lockstep mode waits for confirmed inputs by design — that is the
            // mode's normal cadence, not a stall — so it is excluded to keep the
            // counter's documented "prediction window was full" meaning exact.
            if !lockstep {
                self.metrics.record_stall();
            }
        }

        Ok(requests)
    }

    /// Fails the session closed when an advance returns `Err` after it already
    /// completed a rollback (#918), and returns `error` either way.
    ///
    /// The `Err` drops the rollback's `LoadGameState`, `AdvanceFrame`, and
    /// `SaveGameState` requests, but the sync layer already treats the replay
    /// as done: predictions are reset and `disconnect_frame` is cleared. The
    /// application never loads the corrected state, so a retry would continue
    /// from a state the application never reached. Halting is the explicit
    /// fail-closed outcome; rebuilding the session is the recovery boundary.
    /// The recording drops the checksums from the rollback's load target
    /// onward, whose cells may still hold mispredicted states (#933).
    /// An `Err` with no completed rollback leaves the session running, as
    /// before #918, and the next advance retries. The `Err` still drops any
    /// `SaveGameState` this advance pushed, so `last_saved_frame` is restored
    /// to `last_saved_at_entry`: otherwise a Sparse retry would never request
    /// the dropped save again, and a later rollback to it would load a cell
    /// the application never wrote (#933).
    fn fail_closed_if_rollback_dropped(
        &mut self,
        requests: &RequestVec<T>,
        confirmed_frame: Frame,
        last_saved_at_entry: Frame,
        error: FortressError,
    ) -> FortressError {
        let rolled_back = requests
            .iter()
            .any(|request| matches!(request, FortressRequest::LoadGameState { .. }));
        if rolled_back {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::StateManagement,
                "a frame drive failed after completing a rollback ({}); the rollback's requests \
                 cannot reach the application, so the session fails closed",
                error
            );
            self.discard_pending_replay_checksums();
            self.enter_fail_closed_disconnect_state_at(confirmed_frame);
        } else {
            self.sync_layer.forget_dropped_saves(last_saved_at_entry);
        }
        error
    }

    /// Whether live coordinated-drop orchestration may change input or status
    /// state that [`Self::confirmed_frame`] folds. When true, a fold cached
    /// earlier in a poll must not be reused by the advance.
    fn coordinated_drop_may_change_confirmation(&self) -> bool {
        self.coordinated_drop.active.is_some()
            || !self.coordinated_drop.queued.is_empty()
            || !self.coordinated_drop.deferred_prepares.is_empty()
            || !self.coordinated_drop.committed.is_empty()
    }

    /// Should be called periodically by your application to give Fortress Rollback a chance to do internal work.
    /// Fortress Rollback will receive packets, distribute them to corresponding endpoints, handle all occurring events and send all outgoing packets.
    pub fn poll_remote_clients(&mut self) {
        let _violation_scope = self.scoped_violation_observer();
        // Hot-join joiner latency: count every poll spent still `HotJoining`.
        // Only a joiner is ever `HotJoining` (a host never is), so this needs no
        // further guard. Placed before the body so early returns cannot skip it.
        #[cfg(feature = "hot-join")]
        if self.state == SessionState::HotJoining {
            self.hot_join_timing.polls_while_joining =
                self.hot_join_timing.polls_while_joining.saturating_add(1);
        }
        // Get all packets and distribute them to associated endpoints.
        // The endpoints will handle their packets, which will trigger both events and UDP replies.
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

        // An all-local session has no protocol endpoints to update, poll, or
        // flush. Keep socket receive/unknown-source accounting above so a
        // misrouted custom adapter remains observable, then skip the otherwise
        // inert floor, drop, event-staging, and telemetry passes below.
        if self.player_reg.remotes.is_empty() && self.player_reg.spectators.is_empty() {
            return;
        }

        // update frame information between remote players
        for remote_endpoint in self.player_reg.remotes.values_mut() {
            if remote_endpoint.is_running() {
                remote_endpoint.update_local_frame_advantage(self.sync_layer.current_frame());
            }
        }

        // Connect-status nudge: while any remote slot is locally disconnected
        // but its drop is not yet mesh-agreed, every running remote endpoint
        // must keep gossiping our view even when input-idle — otherwise a
        // survivor capped at its prediction window with a fully-acked send
        // queue can never deliver the `disconnected` gossip and mesh agreement
        // (the release condition in `remote_slot_confirmed_bound_with_topology`) becomes
        // unreachable. Computed before the endpoint poll below so the flag is
        // live on the poll that follows a detection; cleared the poll after
        // Allocation-free.
        self.confirmed_frame_cache = None;
        let nudge_needed = self.connect_status_nudge_needed();
        for remote_endpoint in self.player_reg.remotes.values_mut() {
            // A reserved hot-join endpoint (the host↔joiner channel) is
            // excluded from every confirmation fold, so nudging it cannot
            // release any hold — and a duplicate `Input` injected into the
            // join handshake (the endpoint is `Running` mid-dance) interferes
            // with the joiner's deferred input processing. Never nudge it.
            #[cfg(feature = "hot-join")]
            if self.hot_join.endpoint_is_reserved(remote_endpoint) {
                remote_endpoint.set_connect_status_nudge(false);
                continue;
            }
            remote_endpoint.set_connect_status_nudge(nudge_needed);
        }

        // Floor-round driving (double-failure-relay connected-relay reorder
        // fix): detect prunes (bump the generation), answer received
        // `FloorRequest`s with our current pessimistic floors, and push each
        // endpoint the generation + whether it must (re)issue a `FloorRequest`.
        // Runs before the endpoint poll below so a just-set request flag is
        // honored on this same poll.
        self.drive_floor_round();

        // run endpoint poll and get events from players and spectators. This will trigger additional packets to be sent.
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

        // handle all events locally. Events already staged before an allocation
        // failure must still reach `handle_event`; the unstaged event cannot be
        // preserved, so halt the session instead of continuing with a gap.
        while let Some((event, handles, addr)) = self.pending_events.pop_front() {
            // Any event may mutate a fold input (inputs advance a slot's
            // receipt, disconnects change connectivity); the cached poll fold
            // is only reusable when this pass handled nothing.
            self.confirmed_frame_cache = None;
            self.handle_event(event, handles, addr);
        }
        if staging_failed {
            self.enter_fail_closed_disconnect_state_at(self.confirmed_frame_fold());
            return;
        }

        // D14 graceful-drop orchestration runs after endpoint messages/events
        // are staged and before the final send flush below. Thus a prepare,
        // report, backfill, ready, or commit produced here is transmitted on
        // this same application poll.
        self.poll_coordinated_drop();
        // Coordinated-drop processing can converge/re-freeze slots without
        // going through `handle_event`; only reuse the poll fold when no drop
        // state exists at all.
        if self.coordinated_drop_may_change_confirmation() {
            self.confirmed_frame_cache = None;
        }
        #[cfg(feature = "trace-validation")]
        self.record_coordinated_drop_trace();

        // emit network stats telemetry for each running remote endpoint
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

        // drive hot-join orchestration (host serve + joiner request/apply) so any
        // resulting JoinRequest/StateSnapshot/StateSnapshotAck is flushed below.
        #[cfg(feature = "hot-join")]
        self.poll_hot_join();

        // send all queued packets
        for endpoint in self.player_reg.remotes.values_mut() {
            endpoint.send_all_messages(&mut self.socket);
        }
        for endpoint in self.player_reg.spectators.values_mut() {
            endpoint.send_all_messages(&mut self.socket);
        }
    }

    /// Returns the configured [`DisconnectBehavior`] for this session.
    ///
    /// Set at construction time via
    /// [`crate::SessionBuilder::with_disconnect_behavior`]. Defaults to
    /// [`DisconnectBehavior::Halt`] for back-compat with the legacy
    /// GGRS-style "session halts on any peer drop" behavior.
    #[must_use]
    pub fn disconnect_behavior(&self) -> DisconnectBehavior {
        self.disconnect_behavior
    }

    /// Removes a remote player from the session and continues with the
    /// remaining peers (graceful drop), regardless of the session's
    /// configured [`DisconnectBehavior`].
    ///
    /// This is the **explicit** form of graceful drop. The configured
    /// [`DisconnectBehavior`] only governs **automatic** removal on the
    /// disconnect-timeout path; calling this method always opts in to the
    /// graceful-drop flow regardless of that setting. The mental model is:
    ///
    /// - `DisconnectBehavior::Halt` (default) + auto-timeout → session halts.
    /// - `DisconnectBehavior::ContinueWithout` + auto-timeout → graceful drop.
    /// - `remove_player(...)` (any `DisconnectBehavior`) → graceful drop.
    ///
    /// The call starts (or joins) an asynchronous coordinated-drop operation;
    /// success means the intent was accepted, not that removal has committed.
    /// Every reachable survivor holds its confirmed frontier, inventories the
    /// target's retained input history, and agrees on a non-retracting cut.
    /// Missing suffixes are backfilled before every survivor reports ready. A
    /// donor is either a participant whose start-of-attempt inventory already
    /// covers the whole range, or a participant that became able afterwards and
    /// announces its **current** retained range (the announcement carries the
    /// operation, the earliest servable frame, and the digest it computes for
    /// the certified cut). Receivers re-derive the canonical chunk count for
    /// that range, require one agreed chunk grid for the operation, and reject
    /// conflicting announcements or chunks without mixing donors. Announcements
    /// and chunks are retransmitted every poll, and a no-donor attempt waits
    /// until the operation timeout for a late announcement before failing
    /// closed. Every
    /// installed value is still verified against the certified cut digest
    /// before any participant reports ready. A Ready report observed before
    /// that digest is established is provisional: it does not count toward the
    /// quorum until the operation authority or the receiver's independently
    /// verified local history locks the digest, after which only matching
    /// transcripts count.
    /// The operation commits only on matching Ready transcripts from a strict
    /// majority of the pre-removal membership, target included (three of
    /// four, four of six; #980), so neither half of an even split can remove
    /// the other. A two-player session keeps its one-survivor certificate.
    /// Participant loss, missing/conflicting history, resource refusal, or the
    /// operation timeout fails closed by returning the session to
    /// [`SessionState::Synchronizing`] without emitting a drop event. The
    /// timeout is two seconds. While the participants still heard from form
    /// the quorum and include the coordinator or its fallback, a participant
    /// that has gone silent extends it to that participant's
    /// `disconnect_timeout` verdict plus one second (never past
    /// `disconnect_timeout` plus one second after the operation started), and
    /// the verdict excuses it (#984). Call [`Self::poll_remote_clients`]
    /// regularly to drive the operation.
    ///
    /// At commit, the input queue is atomically frozen at the certified cut for
    /// **every** non-spectator player handle owned by the dropped endpoint — not
    /// just the targeted handle. A single remote address can host more than one
    /// player handle (e.g. couch co-op behind one socket); the graceful-drop
    /// contract applies to all of them. Each affected handle is marked
    /// disconnected, the corresponding endpoint is disconnected, and one
    /// [`FortressEvent::PeerDropped`] event per non-spectator handle is queued,
    /// followed by exactly one address-level [`FortressEvent::Disconnected`]
    /// event in the same batch. A one-survivor certificate may commit during
    /// this call because it needs no network round trip.
    ///
    /// The certified cut is the maximum target receipt across participants, so
    /// a survivor whose own receipt trailed the cut may already have simulated
    /// that frame from a prediction. The commit therefore arms a rollback of the
    /// cut frame itself; the next [`Self::advance_frame`] returns the
    /// load/re-simulation requests that apply the certified value. Callers must
    /// keep advancing and processing requests after draining the drop events.
    ///
    /// # Concurrent removals
    ///
    /// Each operation has its own coordinator: the lowest participant handle
    /// among that operation's participants, which exclude its targets. A
    /// non-coordinator requester broadcasts its `Prepare` to the other
    /// participants; a non-coordinator participant forwards it to the
    /// coordinator without admitting it, and relays that operation's
    /// inventory/ready/committed reports to the coordinator as well. Only the
    /// coordinator's admission opens an attempt. That keeps reachability
    /// through a relay when the requester's direct link to the coordinator is
    /// lost while preventing a second, conflicting attempt from opening.
    ///
    /// If the deterministic coordinator is partitioned away from a reachable
    /// strict majority, the fixed fallback candidate (the deterministic
    /// second-lowest participant, which is the lowest participant after the
    /// coordinator) takes over as acting coordinator after a one-second grace
    /// (half the two-second operation deadline). It admits the retained prepare
    /// and drives the same quorum, cut, ready, backfill, and commit path. The
    /// grace is a silence window: any message from the real coordinator about
    /// the operation restarts it, while a coordinator that speaks once and then
    /// disappears releases the fallback after a full silent second. The real
    /// coordinator never yields, a later conflicting cut still fails closed,
    /// and the takeover never lowers the quorum or commits without a
    /// strict-majority ready transcript. Candidate selection does not consider
    /// reachability: if the fallback candidate is also unreachable, no takeover
    /// occurs and the operation fails closed at the two-second deadline. A
    /// takeover can complete only from five players up: at four, the quorum is
    /// every survivor (#980), so a removal whose coordinator is unreachable
    /// fails closed at the deadline.
    ///
    /// Operations that share a coordinator are serialized there; operations
    /// with different coordinators are ordered by operation identity at each
    /// participant.
    ///
    /// An incoming prepare that sorts **after** the coordinator's active
    /// attempt loses: the coordinator broadcasts a `Superseded` abort and keeps
    /// its active attempt. It does not queue the arriving target; a sender that
    /// had opened its own attempt queues the target locally when it receives
    /// the matching abort, so the losing operation retries after the winner
    /// clears. An incoming prepare that sorts **before** an active `Inventory`
    /// attempt wins: the coordinator aborts the previous attempt with
    /// `Superseded` and queues that attempt's target. An incoming prepare that
    /// sorts **before** an active `Ready` attempt instead fails the affected
    /// session closed (`Synchronizing`) rather than continuing on a conflicting
    /// history. While an attempt is `Committed`, an incoming prepare is held
    /// and re-evaluated after the committed certificate clears.
    ///
    /// Rejected and superseded operations are retained in a bounded journal.
    /// While an entry is retained, any retransmitted prepare or report for it
    /// is answered with another `Superseded` abort, so a participant that
    /// missed the first abort under lossy delivery can still close the losing
    /// attempt before its bounded `Inventory` timeout. A losing-certificate
    /// participant that misses even the repeated abort fails closed at that
    /// timeout unless a lower-sorting winning prepare reaches it while the
    /// losing attempt is still in `Inventory`; it then abandons the losing
    /// attempt and accepts the winner. Once the abort arrives, the removed
    /// target keeps polling and authoring inputs until it observes its own
    /// commit. Certificate delivery is best effort but retransmitted: every
    /// survivor keeps re-sending the commit to the removed endpoint's bounded
    /// shutdown window for one second after it applies the certificate, or
    /// until the target acknowledges it, whichever comes first. A target that
    /// receives the commit acknowledges it (a `TargetAck` report from its own
    /// local handle) and fails closed; an acknowledgement is advisory, ends
    /// only the retransmission, and never extends any survivor's confirmed
    /// frontier. Retransmission stops as soon as the endpoint leaves its
    /// `Disconnected` shutdown window: a hot-join serving host re-arms the slot
    /// immediately, and that address now belongs to the next generation, which
    /// must never receive the departed generation's certificate. If every copy
    /// is lost — or the target never polls — it stops when its peer links time
    /// out, and it cannot contribute to the survivors' post-certificate history
    /// either way.
    ///
    /// Applications that need a strict local ordering can serialize their own
    /// calls: issue one removal, wait for its `PeerDropped`/`Disconnected`
    /// events, then issue the next. If [`Self::current_state`] changes from
    /// [`SessionState::Running`] to [`SessionState::Synchronizing`] and no
    /// `PeerDropped` event arrives, the removal failed closed; report or
    /// rebuild the session instead of waiting indefinitely. A removal accepted
    /// while the session is still in initial synchronization has no `Running`
    /// baseline for that transition. Bound its wait from acceptance: allow up
    /// to the operation timeout for each earlier operation queued ahead of it,
    /// plus its own, plus one poll interval, where each timeout is at most the
    /// larger of two seconds and `disconnect_timeout` plus one second; then report
    /// or rebuild the session if neither the drop events nor
    /// [`SessionState::Running`] arrive.
    ///
    /// A hot-join joiner that has not yet applied its initial state snapshot
    /// cannot derive the survivors' epoch: the snapshot's certified-dropped
    /// list is imported with that apply. A removal requested in that window is
    /// accepted and queued, then starts once the import makes the epoch
    /// canonical, so its participant set matches the survivors instead of
    /// being discarded until the operation deadline. No `PeerDropped` is
    /// emitted before the import. The import is the only release: if the join
    /// terminates or is abandoned first, the intent is dropped with the
    /// session, so bound the wait with the join's own timeout and rebuild. If
    /// the imported snapshot already certifies the target dropped, the intent
    /// is satisfied by the snapshot's authority without a new operation or
    /// `PeerDropped`; the target's disconnected status is visible in the
    /// joiner's connection status.
    ///
    /// For automatic graceful drop on disconnect timeout, configure
    /// [`crate::SessionBuilder::with_disconnect_behavior`] with
    /// [`DisconnectBehavior::ContinueWithout`].
    ///
    /// # Re-joining the dropped slot (hot-join)
    ///
    /// With the `hot-join` feature enabled and serving turned on (via
    /// `SessionBuilder::with_hot_join`), a cleanly removed slot is automatically
    /// returned to the reserved/frozen state, so a peer can re-fill it later via
    /// `SessionBuilder::start_hot_join_session` from the same address. Without
    /// hot-join serving the slot stays dropped for the remainder of the session.
    /// (The method names are unlinked here because they only exist under the
    /// `hot-join` feature, which the default doc build does not enable.)
    ///
    /// # In-flight hot-join reactivation: close-first (hot-join feature)
    ///
    /// Calling this on a slot held by an **in-flight hot-join reactivation
    /// attempt** first **closes the attempt fail-closed**: with no commit
    /// evidence the close takes the abort arm (the slot's pre-reopen frozen
    /// state is restored verbatim, the slot stays re-joinable), and the call
    /// then typically reports the slot as already removed. The removal never
    /// freezes a slot at a mid-attempt receipt. Same rule as
    /// [`disconnect_player`](Self::disconnect_player) — see its close-first
    /// section.
    ///
    /// # Spectator endpoints at the same address
    ///
    /// `remove_player` operates on the **Remote** endpoint at the address
    /// only. A `Spectator` endpoint registered at the same `T::Address` is
    /// an independent endpoint and is **not** affected — it remains running
    /// and continues receiving forwarded inputs until it disconnects on its
    /// own. Co-locating a `Remote` and a `Spectator` at the same address is
    /// unusual; this note documents the behavior for that edge case.
    ///
    /// # Difference from [`Self::disconnect_player`]
    ///
    /// `disconnect_player` performs the legacy GGRS-style disconnect:
    /// it marks the player disconnected and disconnects the endpoint, but
    /// does *not* freeze the input queue or emit `PeerDropped`. With the
    /// default [`DisconnectBehavior::Halt`], that is enough to halt
    /// further frame advance because `confirmed_frame` stops progressing.
    ///
    /// `remove_player` extends that with the freeze + `PeerDropped` event
    /// emission required for graceful peer drop.
    ///
    /// # Errors
    /// - Returns [`InvalidRequestKind::DisconnectInvalidHandle`] if
    ///   `player_handle` is unregistered, or refers to a spectator (graceful
    ///   removal applies to remote player handles only — spectator endpoints
    ///   disconnect via their own lifecycle).
    /// - Returns [`InvalidRequestKind::DisconnectLocalPlayer`] if
    ///   `player_handle` refers to a local player.
    /// - Returns [`InvalidRequestKind::PlayerAlreadyRemoved`] if `player_handle`
    ///   is already marked disconnected — either by a previous `remove_player`
    ///   call, by auto-removal under [`DisconnectBehavior::ContinueWithout`],
    ///   or by a previous explicit [`Self::disconnect_player`] call.
    /// - Returns [`InvalidRequestKind::WrongProtocolState`] if the session has
    ///   already failed closed with a latched confirmed ceiling, or if this is
    ///   a hot-join joiner that has terminally torn down (it can never import
    ///   the snapshot epoch, so the intent could never start). A terminal
    ///   session rejects a new local removal before it can mutate membership or
    ///   create an attempt; an acknowledgement for a certificate that was
    ///   already issued still follows its normal path.
    /// - Returns a [`FortressError::InternalErrorStructured`] (e.g.
    ///   [`InternalErrorKind::DisconnectStatusNotFound`] or
    ///   [`InternalErrorKind::IndexOutOfBounds`]) if an internal invariant is
    ///   violated (a registered handle has no corresponding input queue or
    ///   connection-status entry). These should not occur in correct code;
    ///   treat them as a library bug and report.
    ///
    /// [`InvalidRequestKind::DisconnectInvalidHandle`]: crate::error::InvalidRequestKind::DisconnectInvalidHandle
    /// [`InvalidRequestKind::DisconnectLocalPlayer`]: crate::error::InvalidRequestKind::DisconnectLocalPlayer
    /// [`InvalidRequestKind::PlayerAlreadyRemoved`]: crate::error::InvalidRequestKind::PlayerAlreadyRemoved
    /// [`InvalidRequestKind::WrongProtocolState`]: crate::error::InvalidRequestKind::WrongProtocolState
    /// [`InternalErrorKind::DisconnectStatusNotFound`]: crate::error::InternalErrorKind::DisconnectStatusNotFound
    /// [`InternalErrorKind::IndexOutOfBounds`]: crate::error::InternalErrorKind::IndexOutOfBounds
    #[must_use = "remove_player errors should be handled"]
    pub fn remove_player(&mut self, player_handle: PlayerHandle) -> Result<(), FortressError> {
        let _violation_scope = self.scoped_violation_observer();
        // A latched confirmed ceiling is terminal. Reject the intent before the
        // hot-join close-first path or an attempt can mutate membership state.
        // Ordinary initial synchronization is not halted and remains admitted.
        if self.halt_confirmed_ceiling.is_some() {
            return Err(InvalidRequestKind::WrongProtocolState {
                current_state: "Halted",
                expected_state: "Running",
            }
            .into());
        }
        // A terminally torn-down hot-join joiner can never import the snapshot
        // epoch, so it can never start a removal. Report the not-ready state
        // instead of accepting an intent that would only be discarded (PR #783
        // review).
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
                // N-peer survivor: a REOPENED pending reactivation for this
                // endpoint is closed FIRST, so the removal applies to the
                // post-close state instead of freezing the slot mid-attempt
                // (session-33 round-3 review Finding 2; see the method docs).
                #[cfg(feature = "hot-join")]
                {
                    let addr = addr.clone();
                    self.close_reopened_pending_before_user_disconnect(&addr);
                }
                #[cfg(not(feature = "hot-join"))]
                let _ = addr;
            },
        }

        // Verify the player isn't already removed/disconnected. Using
        // PlayerAlreadyRemoved (not AlreadyDisconnected) so applications can
        // distinguish "double remove_player call" from the legacy double
        // disconnect_player error.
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

    /// Disconnects a remote player and all other remote players with the same address from the session.
    ///
    /// For a remote player this halts this session. Peers that learn of the
    /// disconnect only from this session's connection-status gossip hold no
    /// certificate for it, so they fail closed too, whatever their
    /// [`DisconnectBehavior`] (#1003). To drop a peer and keep the rest of the
    /// mesh running, use [`remove_player`](Self::remove_player).
    ///
    /// # Spectator endpoints at the same address
    ///
    /// When `player_handle` refers to a **Remote** player, `disconnect_player`
    /// disconnects the Remote endpoint at the address only. A `Spectator`
    /// endpoint registered at the same `T::Address` is an independent
    /// endpoint and is **not** affected — it remains running and continues
    /// receiving forwarded inputs until it disconnects on its own. When
    /// `player_handle` refers to a **Spectator**, only that specific
    /// spectator endpoint is disconnected; any Remote endpoint at the same
    /// address is left running. Co-locating a `Remote` and a `Spectator` at
    /// the same address is unusual; this note documents the behavior for
    /// that edge case.
    ///
    /// # In-flight hot-join reactivation: close-first (hot-join feature)
    ///
    /// Calling this on a slot held by an **in-flight hot-join reactivation
    /// attempt** (this session, as a survivor, has accepted a reopen for the
    /// slot but the mesh-wide join has not concluded) first **closes the
    /// attempt fail-closed**, then applies the disconnect to the post-close
    /// state. With no commit evidence the close takes the abort arm — the
    /// slot's pre-reopen frozen state is restored verbatim — and the call
    /// then typically reports the slot as already disconnected. With commit
    /// evidence (this session's confirmed history crossed the activation
    /// frame, or a peer's gossip already shows the slot dropped at/past it)
    /// the close commits the join and the disconnect proceeds as the
    /// committed era's ordinary user-driven drop against the now-live slot.
    /// Either way a slot is never frozen at a mid-attempt
    /// receipt: such a freeze would fabricate the exact
    /// `{disconnected, >= activation}` claim other survivors read as commit
    /// evidence. The same close-first rule applies to
    /// [`remove_player`](Self::remove_player).
    ///
    /// # Errors
    /// - Returns [`InvalidRequestKind::DisconnectInvalidHandle`] if
    ///   `player_handle` is not a registered handle.
    /// - Returns [`InvalidRequestKind::DisconnectLocalPlayer`] if
    ///   `player_handle` refers to a local player.
    /// - Returns [`InvalidRequestKind::AlreadyDisconnected`] if
    ///   `player_handle` was already disconnected.
    /// - Returns a [`FortressError::InternalErrorStructured`] (e.g.
    ///   [`InternalErrorKind::DisconnectStatusNotFound`]) if an internal
    ///   invariant is violated (a registered remote handle has no
    ///   corresponding connection-status entry). This should not occur in
    ///   correct code; treat it as a library bug and report.
    ///
    /// [`InvalidRequestKind::DisconnectInvalidHandle`]: crate::error::InvalidRequestKind::DisconnectInvalidHandle
    /// [`InvalidRequestKind::DisconnectLocalPlayer`]: crate::error::InvalidRequestKind::DisconnectLocalPlayer
    /// [`InvalidRequestKind::AlreadyDisconnected`]: crate::error::InvalidRequestKind::AlreadyDisconnected
    /// [`InternalErrorKind::DisconnectStatusNotFound`]: crate::error::InternalErrorKind::DisconnectStatusNotFound
    #[must_use = "disconnect errors should be handled"]
    pub fn disconnect_player(&mut self, player_handle: PlayerHandle) -> Result<(), FortressError> {
        let _violation_scope = self.scoped_violation_observer();
        match self.player_reg.handles.get(&player_handle) {
            // the local player cannot be disconnected
            None => Err(InvalidRequestKind::DisconnectInvalidHandle {
                handle: player_handle,
            }
            .into()),
            Some(PlayerType::Local) => Err(InvalidRequestKind::DisconnectLocalPlayer {
                handle: player_handle,
            }
            .into()),
            // a remote player can only be disconnected if not already disconnected, since there is some additional logic attached
            Some(PlayerType::Remote(addr)) => {
                // N-peer survivor: a REOPENED pending reactivation for this
                // endpoint is closed FIRST, so the kick applies to the
                // post-close state instead of freezing the slot mid-attempt
                // (session-33 round-3 review Finding 2; see the method docs).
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
            // disconnecting spectators is simpler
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

        // Populate checksum fields from local history and remote pending checksums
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
    /// The outer option is `None` when the builder did not enable tracing. The
    /// inner result reports terminal fixed-capacity overflow without returning a
    /// partial trace as if it were complete. This verification-only surface is
    /// compiled out unless `trace-validation` is enabled.
    ///
    /// # Errors
    ///
    /// Returns a structured endpoint lookup error when `player_handle` does not
    /// identify a registered remote player or spectator endpoint.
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

    /// Activates the opt-in coordinated-drop trace recorder.
    ///
    /// The recorder reserves its complete capacity before the session starts
    /// polling and never allocates while the session is running.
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
    /// The outer option is `None` when the builder did not enable tracing. The
    /// inner result reports terminal fixed-capacity overflow without returning
    /// a partial trace as if it were complete. This verification-only surface
    /// is compiled out unless `trace-validation` is enabled.
    #[cfg(feature = "trace-validation")]
    #[doc(hidden)]
    pub fn coordinated_drop_trace(
        &self,
    ) -> Option<Result<&[CoordinatedDropTraceEvent], CoordinatedDropTraceOverflow>> {
        self.coordinated_drop_trace
            .as_ref()
            .map(|recorder| recorder.result())
    }

    /// Projects the current coordinated-drop state into the trace projection.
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

    /// Publishes one post-poll coordinated-drop snapshot to the recorder.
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

    /// The current instant on this session's injectable protocol clock (or the
    /// platform's monotonic clock if none was configured). Deterministic under the DST harness.
    #[cfg(feature = "hot-join")]
    fn now(&self) -> web_time::Instant {
        clock_now(self.protocol_config.clock.as_ref())
    }

    /// Records that a hot-join joiner has reached `Running`, stamping the
    /// activation time on the first call. Idempotent, and a no-op on any session
    /// that did not hot-join (`join_started_at` is `None`), so it is safe to call
    /// from every joiner-activation site.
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

    /// Populates the checksum-related fields in NetworkStats.
    fn populate_checksum_stats(&self, stats: &mut NetworkStats, player_handle: PlayerHandle) {
        // Get the remote endpoint's pending checksums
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

        // Find the most recent frame where we have both local and remote checksums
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
    /// # Mesh-gossip bound at `N >= 3` (the "freeze barrier")
    ///
    /// Mirroring upstream GGPO's N-player confirmed frame (`PollNPlayers`),
    /// each **remote** slot contributes not its locally-received frame alone,
    /// but a fold over every running remote endpoint's **gossiped** view of
    /// that slot (the internal `remote_slot_confirmed_bound_with_topology`): while the slot
    /// is connected, the minimum of the local receipt and the gossiped views;
    /// once the slot is **locally disconnected** but its drop is not yet
    /// mesh-agreed, the gossiped views ONLY (the local detection value is
    /// dropped from the fold, exactly as GGPO skips
    /// `local_connect_status[i]` when disconnected — required for liveness,
    /// see the [confirmed-frame fold notes]). At `N == 2` this collapses to
    /// the local receipt (a peer's self-claim always covers the inputs it
    /// sent), so the value is unchanged in normal operation (the conservative
    /// transient window is documented in the same note); at `N >= 3` the bound IS the
    /// mesh-gossip minimum at all times — even a healthy steady state
    /// permanently paces roughly one gossip delivery behind the local
    /// receipt (GGPO `PollNPlayers` parity), and asymmetric loss widens that
    /// gap until gossip catches up. At `N == 3` this guarantees the
    /// confirmed frame can never
    /// run past a freeze frame the mesh may later agree on for a dropping
    /// peer — so the dropped slot's input at the agreed frame is never lost
    /// and the post-agreement rollback target always stays inside the
    /// prediction window. At `N >= 4` the same bound originally left one
    /// residual (the **double-failure relay** — confirmation outruns a freeze
    /// only when the low value's origin survivor dies and is pruned from the
    /// fold before its relayed value lands; the sibling "stale-echo" framing
    /// was arbitrated NOTABUG in Session 41). The residual is closed by the
    /// sequence-numbered floor round (`pessimistic_floor_relay_topology`,
    /// `slot_round_incomplete`, `pessimistic_floors`); see the
    /// "`N >= 4` corners and their closure" section of the
    /// [confirmed-frame fold notes].
    ///
    /// [confirmed-frame fold notes]: https://ambiguous-interactive.github.io/fortress-rollback/specs/confirmed-frame-fold/
    ///
    /// A slot whose disconnect is **mesh-agreed** (locally disconnected and no
    /// running endpoint still reports it connected) is excluded from the
    /// minimum entirely — its frozen input value carries it from then on.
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
    /// snapshot baseline, and an error after an advance already completed a
    /// rollback. In that last case the rollback is no longer pending, so the
    /// value can still pass the frame it reloaded (#1138).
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
        self.below_two_peer_activation(self.confirmed_frame_fold())
    }

    /// The confirmation fold behind [`confirmed_frame`](Self::confirmed_frame),
    /// without its 2-peer hot-join cap. The session's own machinery (input
    /// discard, disconnect and drop barriers, fail-closed ceilings, hot-join
    /// serving) runs on this value; only what is reported as final to the
    /// application, the spectators or the replay is capped (#1037, #1046).
    fn confirmed_frame_fold(&self) -> Frame {
        // The public accessor reaches this fold directly and it can itself emit
        // a violation (the all-disconnected fallback below), not only via the
        // already-scoped `advance_frame`/`poll_remote_clients`, so it installs
        // the per-session observer scope too. When no observer is configured this
        // is a cheap `Option` check (no push) plus a thread-local clock-lease
        // check (#1036); nested under a driver method's scope it is a harmless
        // re-push that joins the open lease.
        let _violation_scope = self.scoped_violation_observer();
        #[cfg(test)]
        self.confirmed_frame_folds
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // The double-failure-relay fold-membership-asymmetry gate is
        // slot-independent — compute it once and reuse it for the per-slot
        // bounds (`remote_slot_confirmed_bound_with_topology`) and the
        // floor-round hold check (`slot_round_incomplete`) below.
        //
        // The fold endpoints do not depend on the slot either, so the same walk
        // collects them once instead of every slot re-walking the endpoint map
        // (#896). Past the inline capacity, slots walk the map instead, so the
        // list never spills to the heap.
        //
        // The same walk also notes whether any fold endpoint's floor round is
        // still unfresh. `slot_round_incomplete` asks, per slot, whether some
        // fold endpoint is unfresh AND reports the slot connected, so with
        // every fold endpoint fresh it is false for every slot. While a drop
        // is unsettled the relay topology stays engaged and every round is
        // fresh between prunes, so skipping the per-slot walk there removes
        // an O(N * R) pass from each fold (#986).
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
                // Local players can never be disconnected (`remove_player` and
                // `disconnect_player` both reject local handles), so the local
                // slot always contributes its own last added frame.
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
                // Post-prune fresh-ack HOLD (the double-failure-relay floor round,
                // `AsyncAckSoundRoundSeq`, S55 — closing the connected-relay
                // reorder facet and subsuming the S49 cold-cache facet). When a
                // folded relay reports this slot CONNECTED but has not yet
                // delivered a `FloorReply` for the current prune generation
                // (`slot_round_incomplete`), its connect-status `last_frame` is its
                // own (possibly high) receipt — NOT a freeze — so it may hide a
                // departed origin's low the relay still folds, so confirming past
                // it could discard the contested window irreversibly. HOLD at the
                // current confirmed frame — the
                // value held while the origin was still in our fold (the model's
                // `CurBound`) — until every folded connected relay has answered the
                // round (`remote_slot_confirmed_bound_with_topology` then folds the reorder-immune
                // `round_floor`) or the slot mesh-agrees (excluded). Capping with
                // `min` PRESERVES a genuine lowering (a fresh relay's relayed
                // converge-down below the current confirmed flows through, so freeze
                // convergence still follows down); it only blocks an ADVANCE past
                // the held frame. Zero cost outside the relay topology —
                // `slot_round_incomplete` cannot fire there ("Post-prune hold" in
                // `docs/specs/confirmed-frame-fold.md` explains why).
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
            // `None`: the slot's disconnect is mesh-agreed — excluded from the
            // minimum; the frozen input value carries the slot from here on.
        }

        // If all players are disconnected, this should not happen in a running session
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
        // Draining starts a new overflow episode: re-arm the warning emitted by
        // `record_event_discard` when a bounded enqueue discards an event.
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
    /// would re-simulate the frames after it. It is capped like
    /// [`confirmed_frame`](Self::confirmed_frame), but a frame drive that fails
    /// after recording keeps what it recorded, and a later serve activates
    /// past it. [`into_replay`](Self::into_replay)
    /// ends the session, so it records everything the confirmation fold
    /// holds, which can reach past `confirmed_frame()`.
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

    /// The lowest frame a rollback can have re-simulated: only cells still
    /// buffered by the saved-state ring can hold a correction.
    fn replay_refresh_window_floor(&self) -> Frame {
        Frame::new(
            self.sync_layer
                .current_frame()
                .as_i32()
                .saturating_sub(i32::try_from(self.max_prediction).unwrap_or(i32::MAX))
                .max(0),
        )
    }

    /// Clears the recorded checksums from a dropped rollback's load target
    /// onward, and voids those of rows recorded later (#933).
    ///
    /// When an advance fails closed after completing a rollback, the
    /// rollback's saves never reach the application, so the cells of the
    /// frames it re-simulated still hold the speculative states. Re-reading
    /// them could pair the corrected inputs with mispredicted checksums, so
    /// the recording keeps no checksum for them instead; playback does not
    /// validate a frame without one. This covers the same range the refresh
    /// would re-read, so it is conservative: the load target's own cell, and
    /// any frame before the first misprediction, were genuine. Frames below
    /// the window were not re-simulated and keep theirs.
    fn discard_pending_replay_checksums(&mut self) {
        let Some(lowest_dirty_frame) = self.pending_replay_checksum_refresh.take() else {
            return;
        };
        let mut frame = lowest_dirty_frame.max(self.replay_refresh_window_floor());
        // Rows the export appends later read the same cells, so they record no
        // checksum from here on either.
        self.replay_checksums_void_from = Some(frame);
        let end = self.last_recorded_frame;
        let Some(recorder) = self.recording.as_mut() else {
            return;
        };
        while frame <= end {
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

    /// Re-reads the saved-state checksums of frames recorded before a rollback
    /// correction executed.
    ///
    /// Must run after the correction's `LoadGameState`/`SaveGameState` requests
    /// have been executed by the application and before those saved cells are
    /// overwritten by newer frames; `advance_frame` and the replay export paths
    /// both call it at those points. Frames whose cell is no longer buffered
    /// record no checksum rather than the speculative value, so decoded playback
    /// can never fail against a checksum the session itself has since replaced.
    fn finalize_pending_replay_checksums(&mut self) {
        let Some(lowest_dirty_frame) = self.pending_replay_checksum_refresh.take() else {
            return;
        };
        if self.recording.is_none() {
            return;
        }

        // Only cells still buffered by the saved-state ring can have been
        // resimulated, so this window bounds the walk independently of how far
        // the rollback target was gossiped down. `advance_frame` records only
        // frames below the current frame; an export may also record confirmed
        // frames this peer has not simulated yet, which have no saved cell and
        // stay `None`.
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

    /// Records confirmed inputs into the replay recorder, up to the given frame
    /// but only for frames this session has already simulated.
    ///
    /// When a frame's inputs cannot be retrieved (e.g., because the frame was
    /// already discarded from the input queue), default placeholder inputs are
    /// recorded to maintain frame index alignment, and the recorder's
    /// `skipped_frames` counter is incremented. Recording continues with
    /// subsequent frames rather than stopping at the first failure.
    ///
    /// Only frames this session has already simulated are recorded: a frame's
    /// saved-state checksum exists once the application has handled that
    /// frame's `SaveGameState`, which happens after the `advance_frame` call
    /// that requested it. With input delay the confirmed frame runs ahead of
    /// the current frame, and recording those frames early stored `None`
    /// checksums that nothing refreshed (#895). Their inputs stay queued,
    /// because discarding never passes the last requested frame, so a later
    /// advance (or the replay export) records them.
    fn record_confirmed_inputs(&mut self, confirmed_frame: Frame) {
        self.replay_confirmed_bound = self.replay_confirmed_bound.max(confirmed_frame);
        // Lockstep never fills the saved-state ring that replay checksums read,
        // so deferring gains nothing there, and it would only narrow the margin
        // before a deferred frame's input slot is overwritten.
        let last_frame = if self.max_prediction == 0 {
            confirmed_frame
        } else {
            confirmed_frame.min(self.sync_layer.current_frame().saturating_prev())
        };
        self.record_confirmed_inputs_through(self.below_two_peer_activation(last_frame));
    }

    /// Caps a frame about to become final for spectators, the replay or the
    /// public confirmed accessors below the earliest frame a 2-peer hot-join
    /// serve could still activate a reserved slot at (#1037, #1046).
    ///
    /// Such a serve activates at `F = last_saved_frame` and the players then
    /// re-simulate `[F, ..)` with the joiner's inputs. The confirmation fold
    /// excludes the reserved slot, so it runs to the local slot's last frame:
    /// past `F` by the input delay, and past it by more under sparse saving,
    /// where `last_saved_frame` trails the current frame. Streaming or
    /// recording those frames with the slot's frozen value would disagree with
    /// the players. While the host runs solo, `last_saved_frame` falls only
    /// when an advance fails after saving and its save is dropped (#933); the
    /// serve gate then also refuses to activate at or below a recorded frame,
    /// so every later serve activates past every frame this made final. An
    /// N-peer serve
    /// (more than one remote endpoint) activates differently and flushes before
    /// its commit, so it is left alone.
    ///
    /// The serve also never activates at or below a slot's last frame, the
    /// departed player's freeze after a graceful drop (`poll_hot_join_host`),
    /// so frames through that freeze are already final. The cap is therefore
    /// the lowest, over reserved slots, of `max(last_saved_frame - 1, freeze)`;
    /// a never-occupied slot's freeze is NULL. The gate can only be stricter
    /// than this (it also defers at or below a recorded frame), so the cap
    /// never reaches a frame a serve could still re-simulate. The result is
    /// never below `Frame::NULL`.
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

    /// Records the frames an advance deferred because it had not simulated
    /// them yet, so an exported replay covers the same confirmed frames as
    /// before #895. Frames this peer has not simulated record no checksum. The
    /// bound is capped at the current confirmed frame, so a frame whose
    /// confirmation was rolled back is left out rather than recorded as a
    /// placeholder.
    /// While the session continues, frames a 2-peer hot-join serve could
    /// still re-simulate stay out (#1037).
    fn record_deferred_replay_frames(&mut self, session_continues: bool) {
        let mut bound = self.replay_confirmed_bound.min(self.confirmed_frame_fold());
        if session_continues {
            bound = self.below_two_peer_activation(bound);
        }
        self.record_confirmed_inputs_through(bound);
    }

    /// Records confirmed inputs for every frame after the last recorded one,
    /// through `last_frame`, with each frame's saved-state checksum if its cell
    /// is still buffered and saved.
    ///
    /// Every caller bounds `last_frame` by the confirmation fold
    /// (`drive_frame`'s fold, the paused hot-join path's fresh fold, or
    /// `min(replay_confirmed_bound, confirmed_frame_fold())`), so this reads the sync
    /// layer's confirmed inputs directly instead of re-running the O(N·R) fold
    /// for every recorded frame (#937).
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
                    let voided = self
                        .replay_checksums_void_from
                        .is_some_and(|void_from| frame >= void_from);
                    let checksum = if voided {
                        None
                    } else {
                        self.sync_layer
                            .saved_state_by_frame(frame)
                            .and_then(|cell| cell.checksum())
                    };
                    recorder.record_frame(
                        inputs.into_iter().map(|input| input.input).collect(),
                        checksum,
                    );
                },
                Err(err) => {
                    // The frame was confirmed but its inputs are no longer
                    // retrievable (for example, discarded from the queue).
                    // Record a skipped placeholder so frame indices stay
                    // aligned with the simulation.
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
    /// This enables hybrid delay+rollback: a small fixed delay (1-3 frames)
    /// reduces misprediction frequency. Call this in response to
    /// [`FortressEvent::InputDelayRecommendation`] events or your own
    /// heuristics.
    ///
    /// # Mid-session behavior
    ///
    /// - **Increasing** the delay mid-session is supported. The input queue
    ///   replicates the most recently added input across the new gap so
    ///   subsequent sequential inputs continue to be accepted, and the same
    ///   replicated frames are pushed onto every remote endpoint's
    ///   pending-output buffer so the remote peer's input sequence remains
    ///   strictly monotonic.
    /// - **Decreasing** the delay mid-session is **not** supported; doing so
    ///   would require dropping inputs that may already have been sent to
    ///   remote peers. An error is returned in that case.
    /// - Mid-session increases require **exactly one local player on this
    ///   peer**. The protocol bundles all local players' inputs into a single
    ///   packet per frame; with multiple local players, synthesizing
    ///   replicated bytes for the unaffected players' gap frames would
    ///   require knowing inputs they have not yet produced. Set the delay
    ///   before adding any inputs (typically via
    ///   [`SessionBuilder::with_input_delay`]) when running with multiple
    ///   local players.
    ///
    /// # Hot-join interaction (`hot-join` feature)
    ///
    /// The hot-join build-time guards check input delay at build only; this
    /// method can change it afterwards. (Method/builder names below are
    /// unlinked because they only exist under the `hot-join` feature, which
    /// the default doc build does not enable.)
    ///
    /// - On a hot-join **serving** host in an N>=3 mesh (3 or more distinct
    ///   machines), the builder's zero-delay requirement is mirrored by a
    ///   runtime serve gate that re-checks every join request: raising the
    ///   delay here pauses join serving — each join request is refused with
    ///   a Warning-severity violation while the delay is non-zero. Running
    ///   peers are unaffected (bounded, no desync), but joins resume only at
    ///   delay 0, and a mid-session increase cannot be decreased back (see
    ///   above). 2-machine serving hosts are unaffected.
    /// - On a session built with `start_hot_join_session` (either joiner
    ///   role), a non-zero delay is rejected while the session is
    ///   `HotJoining`, matching the builder's zero-delay requirement. The
    ///   snapshot apply positions every input queue for delay 0; a raised
    ///   delay broke the 2-peer joiner's first advance after the load, and
    ///   failed an N-peer joiner's apply after the coordinator had already
    ///   committed the slot (#953, #963). Delay 0 stays a no-op. Once the
    ///   joiner is `Running`, increases take the ordinary gap-fill path
    ///   above like any other session.
    ///
    /// # Errors
    /// - Returns [`FortressError`] if `player_handle` is not a registered
    ///   local player.
    /// - Returns [`FortressError`] (`NotSupported`) if `delay` is non-zero
    ///   while the session is `HotJoining` (`hot-join` feature).
    /// - Returns [`FortressError`] (`FrameDelayTooLarge`) if `delay` exceeds
    ///   `queue_length - 1`.
    /// - Returns [`FortressError`] (`InputDelayDecreaseUnsupported`) if
    ///   `delay` is less than the current delay and inputs have already been
    ///   added.
    /// - Returns [`FortressError`]
    ///   (`InputDelayMidSessionMultiLocalUnsupported`) if attempting to
    ///   increase delay mid-session with more than one local player.
    /// - Returns [`FortressError`]
    ///   (`InputDelayMidSessionPendingOutputFull`) if the requested increase
    ///   would push more gap-fill frames into a remote's pending-output
    ///   buffer than the configured `pending_output_limit` allows.
    /// - Returns [`FortressError::InternalErrorStructured`] with
    ///   [`InternalErrorKind::ConnectionStatusIndexOutOfBounds`] if the
    ///   local connect-status entry for `player_handle` is missing during
    ///   the mid-session gap-fill mirror step. This indicates an internal
    ///   library bug; reaching this branch should not occur in correct code.
    /// - Returns [`FortressError::InternalErrorStructured`] with
    ///   [`InternalErrorKind::IndexOutOfBounds`] (name `"input_queues"`) if
    ///   any sync-layer input-queue lookup performed while reading the
    ///   current/last-added/confirmed-input state, or while applying the
    ///   new frame delay, fails to resolve `player_handle`. Reaching this
    ///   branch indicates an internal-invariant violation and should not
    ///   occur in correct code.
    /// - Internal errors from the input queue or sync layer are surfaced
    ///   unchanged. In particular, the bubbled-up
    ///   [`SyncLayer::set_frame_delay`](crate::__internal::SyncLayer::set_frame_delay)
    ///   call may surface
    ///   [`InvalidRequestKind::FrameDelayTooLarge`],
    ///   [`InvalidRequestKind::InputDelayDecreaseUnsupported`],
    ///   [`InternalErrorKind::IndexOutOfBounds`] (name `"inputs"`), or
    ///   [`InternalErrorKind::InputQueueGapFillFailed`] from the underlying
    ///   input queue.
    /// - Returns [`FortressError::InvalidPlayerHandle`] if any of the
    ///   bubbled-up sync-layer calls
    ///   ([`SyncLayer::frame_delay`](crate::__internal::SyncLayer::frame_delay),
    ///   `SyncLayer::last_added_frame`, `SyncLayer::confirmed_input`, or
    ///   [`SyncLayer::set_frame_delay`](crate::__internal::SyncLayer::set_frame_delay))
    ///   reject `player_handle`. This is unreachable in practice because the
    ///   `is_local_player(player_handle)` guard above pre-validates the
    ///   handle, but is documented for completeness so callers can match it
    ///   without surprise on a coding-error path.
    /// - Returns [`InvalidRequestKind::NoConfirmedInput`] (surfaced through
    ///   `SyncLayer::confirmed_input` from the underlying
    ///   [`InputQueue::confirmed_input`](crate::__internal::InputQueue::confirmed_input))
    ///   if the gap-fill loop requests a frame for which the input queue has
    ///   no confirmed input. This is internally unreachable because the loop
    ///   only iterates over frames `prev_last_added + 1 ..= new_last_added`,
    ///   which the input queue has just produced as part of the same
    ///   `set_frame_delay` call; documented for completeness.
    ///
    /// [`InvalidRequestKind::FrameDelayTooLarge`]: crate::error::InvalidRequestKind::FrameDelayTooLarge
    /// [`InvalidRequestKind::InputDelayDecreaseUnsupported`]: crate::error::InvalidRequestKind::InputDelayDecreaseUnsupported
    /// [`InvalidRequestKind::NoConfirmedInput`]: crate::error::InvalidRequestKind::NoConfirmedInput
    /// [`InternalErrorKind::InputQueueGapFillFailed`]: crate::error::InternalErrorKind::InputQueueGapFillFailed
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
        // The snapshot apply positions every queue for delay 0, as the
        // builder requires; a delay raised before it breaks the join (#953).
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

        // Detect mid-session increase: there are inputs in the queue and the
        // requested delay is strictly greater than the current delay. Only in
        // this case do we need to coordinate gap-fill on the protocol layer;
        // the no-op, initial-setup, and decrease cases are handled entirely
        // by the input queue.
        let mid_session_increase = !prev_last_added.is_null()
            && delay > current_delay
            && delay <= self.sync_layer.max_frame_delay();

        if mid_session_increase {
            // Multi-local + mid-session increase is unsupported: see rustdoc.
            let local_players = self.player_reg.num_local_players();
            if local_players > 1 {
                return Err(
                    InvalidRequestKind::InputDelayMidSessionMultiLocalUnsupported { local_players }
                        .into(),
                );
            }
            // Verify every running remote endpoint has enough room for the
            // gap-fill entries up front, before we mutate the input queue.
            // Spectators receive *confirmed* inputs via a separate stream
            // (`send_confirmed_inputs`) and are therefore unaffected by this
            // gap-fill.
            let delta = delay - current_delay;
            let mut min_capacity = usize::MAX;
            for endpoint in self.player_reg.remotes.values() {
                // A reserved endpoint that withholds inputs takes no gap-fill
                // either: one entry would start its stream (#1057). The reopen
                // backfills the frames from the input queue.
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

        // Mutate the input queue. After this returns Ok, last_added_frame has
        // advanced by `delta` if a mid-session gap-fill happened.
        self.sync_layer.set_frame_delay(player_handle, delay)?;

        if !mid_session_increase {
            return Ok(());
        }

        let new_last_added = self.sync_layer.last_added_frame(player_handle)?;
        let mut frame = safe_frame_add!(prev_last_added, 1, "P2PSession::set_input_delay gap fill");
        // Push one InputBytes per replicated gap frame onto every remote
        // endpoint's pending_output. We pre-validated capacity above.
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

        // Mirror the queue's advanced last_added_frame on the connect-status
        // record before flushing, so each Input message stamps the remote's
        // `peer_connect_status[player_handle].last_frame` to match the
        // gap-fill bytes payload. The `?` on the lookup surfaces an
        // internal-invariant break rather than silently skipping (see the
        // `ConnectionStatusIndexOutOfBounds` case in this method's
        // rustdoc).
        let status = self
            .local_connect_status
            .get_mut(player_handle.as_usize())
            .ok_or(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::ConnectionStatusIndexOutOfBounds { player_handle },
            })?;
        status.last_frame = new_last_added;

        // Flush each remote's pending output now so the gap-fill frames travel
        // on the wire promptly, just as they would have if produced by a
        // regular advance_frame.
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
    /// While any public, state-driving method of this session is executing
    /// (e.g. [`advance_frame`](Self::advance_frame),
    /// [`poll_remote_clients`](Self::poll_remote_clients),
    /// [`add_local_input`](Self::add_local_input)), every `report_violation!`
    /// emitted beneath it — including from the low-level `input_queue`,
    /// `sync_layer`, and `protocol` components — is routed to this observer
    /// instead of the default `tracing`-backed observer, via a thread-local
    /// scope installed for the duration of the call (see
    /// [`push_violation_observer`]). A [`CollectingObserver`] attached here
    /// therefore captures violations raised during session operations.
    ///
    /// [`CollectingObserver`]: crate::telemetry::CollectingObserver
    /// [`push_violation_observer`]: crate::telemetry::push_violation_observer
    /// [`SessionBuilder::with_violation_observer`]: crate::SessionBuilder::with_violation_observer
    #[must_use]
    pub fn violation_observer(&self) -> Option<&Arc<dyn ViolationObserver>> {
        self.violation_observer.as_ref()
    }

    /// Opens a public entry point's scope. It installs the session's configured
    /// violation observer (if any) as the current thread's scoped observer, so
    /// every `report_violation!` emitted beneath it routes to the per-session
    /// observer; without one, violations fall back to the default
    /// `TracingObserver`. It also opens the thread's clock lease, so the whole
    /// call shares one protocol-clock reading however many endpoints it drives
    /// (#1036).
    ///
    /// Hold the returned guard in a local (`let _scope = …;`) for the whole
    /// method body. Nested entry points (e.g. `advance_frame` calling
    /// `poll_remote_clients`) push the same observer twice and pop in LIFO
    /// order, which is harmless, and share the outer call's clock reading.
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
        // Only remote players have sync health
        let player_type = self.player_reg.handles.get(&player_handle)?;
        let addr = match player_type {
            PlayerType::Remote(addr) => addr,
            _ => return None,
        };

        // Get the remote endpoint
        let remote = self.player_reg.remotes.get(addr)?;

        // A confirmed-frame mismatch is a permanent divergence in the trusted
        // model. `compare_local_checksums_against_peers` consumes the pending
        // entry after reporting it, so without this latch the stale earlier
        // `last_verified_frame` would otherwise make this peer look `InSync`.
        // Checked before every fallible/empty branch so no path can mask an
        // already-observed confirmed divergence.
        if let Some((frame, local_checksum, remote_checksum)) = remote.checksum_mismatch_frame {
            return Some(SyncHealth::DesyncDetected {
                frame,
                local_checksum,
                remote_checksum,
            });
        }

        // If desync detection is off, we can't determine sync health
        if self.desync_detection == DesyncDetection::Off {
            return Some(SyncHealth::Pending);
        }

        // Check for any pending checksums that don't match our local history
        // This catches desyncs before they're processed by compare_local_checksums_against_peers
        for (&remote_frame, &remote_checksum) in &remote.pending_checksums {
            // Only compare frames that have been confirmed locally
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

        // If THIS peer has a verified frame (a checksum it sent matched our local
        // history), we're in sync with it. Per-peer so verification against another
        // remote does not leak into this peer's verdict (an N>=3 logical error).
        if remote.last_verified_frame.is_some() {
            return Some(SyncHealth::InSync);
        }

        // No successful comparison yet - still pending
        Some(SyncHealth::Pending)
    }

    /// Returns how many confirmed-frame checksums received from `player_handle`
    /// have **failed** to match our local checksum history — the per-peer
    /// persistence signal behind the library's B3 trust-downgrade hardening.
    ///
    /// Returns `None` for a local player, a spectator, an invalid handle, or a
    /// remote whose endpoint is gone; `Some(0)` for a connected remote that has
    /// never mismatched. The count is per-peer (verification or mismatch against
    /// one remote never leaks into another's) and monotonic for the life of the
    /// endpoint. It is counted per confirmed frame, so one logical divergence
    /// spanning many frames increments it many times.
    ///
    /// # Why this exists (and what it is *not*)
    ///
    /// A [`SyncHealth::DesyncDetected`] should be handled gracefully, not by
    /// crashing the process: it is a recoverable library event. On a *confirmed*
    /// frame in the default trusted-peer model it is a genuine, permanent state
    /// divergence — end the affected session cleanly and surface diagnostics, do
    /// not `panic!`. In an *untrusted* deployment a *single* mismatch may instead
    /// be a malicious or buggy peer emitting one bad checksum, and a count that
    /// **climbs** is what marks a peer whose state *persistently* disagrees with
    /// ours. The library logs one advisory WARNING when the count crosses an
    /// internal threshold but **never auto-ejects**: with only two endpoints it
    /// cannot tell which side is wrong, so dropping a peer risks removing the
    /// honest one. Use this to apply your own trust policy (e.g. surface a richer
    /// diagnostic, or — only in a deployment with independent
    /// identity/corroboration — quarantine a peer that mismatches far past the
    /// honest-desync range).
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
    /// A gracefully-dropped remote (its slot frozen under
    /// [`DisconnectBehavior::ContinueWithout`]) and a reserved-but-unjoined
    /// hot-join endpoint do **not** block synchronization: they are excluded
    /// using the same connection predicate as [`last_verified_frame`]
    /// (the private `remote_is_connected` helper). A peer that is still
    /// connected but not yet verified keeps this `false` until it verifies.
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
        // Only currently-connected remotes gate synchronization. A
        // gracefully-dropped or reserved hot-join endpoint must not block this
        // forever, mirroring `last_verified_frame()`'s connection-aware filter.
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
            // An unverified connected peer makes the whole-mesh verified
            // frame undefined.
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

    /// Returns the activation frame `F` of this session's own **concluded**
    /// (applied) hot-join attempt, or `None` when this session is not a
    /// joiner or has not applied yet. Role-aware: the 2-peer joiner loads at
    /// `F` (`applied_frame == F`), the N-peer joiner loads at `S` and bridges
    /// to `F = S + 1`.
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

    /// Chunk-N5 noise downgrade (S34 residual 5): `true` when a lifecycle
    /// message (`JoinCommitted`/`JoinAborted`) is a straggler of THIS
    /// session's own concluded join attempt — the session was the joiner,
    /// its attempt applied, the message names its own slot, and the frame is
    /// at or below its own activation frame (the only frames its own attempt
    /// era could ever have produced; while this session holds the slot live,
    /// no later own-slot attempt can exist). Such stragglers are structural
    /// mismatches against any pending reactivation (a pending can never
    /// reference the local slot) and are counted in
    /// [`SessionMetrics::hot_join_lifecycle_messages_ignored`] instead of
    /// one Warning per straggler.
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

    /// Chunk-N5 noise downgrade (S34 residual 5): `true` when an
    /// out-of-sequence remote input is for a frame **strictly below** a
    /// hot-join activation floor that applies to it — the legitimate
    /// pre-activation replay window, where the input duplicates history this
    /// session already owns and dropping it silently is provably harmless:
    ///
    /// - **Joiner role** (any slot): every frame `< F` is baked into the
    ///   loaded snapshot (and, for the N-peer role, the bridge), and the
    ///   coordinator's pending stream legitimately starts below `F` (its
    ///   pre-pause sends were never acked while the joiner deferred input
    ///   processing) — the post-apply un-defer then replays that window into
    ///   the session-level sequence check on every join.
    /// - **Reactivated slot** (any role): the sync layer's armed
    ///   [`reactivation floor`](SyncLayer::reactivation_floor_activation)
    ///   marks frames `< F` as the pre-activation era served by the
    ///   freeze/bridge machinery; a stale retransmit below it is a duplicate
    ///   of that era.
    ///
    /// Anything at or above the floor keeps full severity — a genuinely
    /// out-of-sequence input above `F` is real evidence (only a misbehaving
    /// peer can produce one: correct peers' retransmits always re-send the
    /// full un-acked window, so a gap can never arrive from one).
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

    /// Handle events received from the UDP endpoints. Most events are being forwarded to the user for notification, but some require action.
    /// Handles a single protocol event. Wrapped by
    /// [`handle_event`](Self::handle_event), which enforces the event-queue cap
    /// after this method returns through *any* path (including its several early
    /// returns), so no emitted event escapes the cap or the D9 discard
    /// telemetry.
    fn handle_event_inner(
        &mut self,
        event: Event<T>,
        player_handles: Arc<[PlayerHandle]>,
        addr: T::Address,
    ) {
        let peer_sent_goodbye = matches!(event, Event::Goodbye);
        match event {
            // forward to user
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
            // forward to user
            Event::NetworkInterrupted { disconnect_timeout } => {
                self.enqueue_event(FortressEvent::NetworkInterrupted {
                    addr,
                    disconnect_timeout,
                });
            },
            // forward to user
            Event::NetworkResumed => {
                self.enqueue_event(FortressEvent::NetworkResumed { addr });
            },
            // check if all remotes are synced, then forward to user
            Event::Synchronized => {
                self.check_initial_sync();
                self.enqueue_event(FortressEvent::Synchronized { addr });
            },
            // disconnect the player, then forward to user
            Event::Disconnected | Event::Goodbye => {
                // Capture before the hot-join pending-close path or ordinary
                // disconnect machinery mutates endpoint/status/freeze state.
                let confirmed_before_disconnect = self.confirmed_frame_fold();
                // N-peer survivor: a REOPENED pending reactivation whose JOINER
                // endpoint died is closed locally FIRST — the abort-evidence
                // arm re-freezes + re-reserves the slot (the reserved-slot
                // branch below then swallows the event), while the
                // commit-evidence arm clears the pending and falls through to
                // the ordinary drop of the live slot. See the method docs.
                #[cfg(feature = "hot-join")]
                self.close_reopened_pending_on_joiner_endpoint_death(&addr);
                // Hot-join: a reserved-but-unfilled slot's endpoint dropping is
                // EXPECTED (the joiner is absent or abandoned the join). The slot
                // is already frozen/disconnected, so treat this as a no-op: abort
                // any in-flight serve for those handles (host resumes solo) and
                // do NOT halt the session or emit a user-facing disconnect. This
                // is what keeps an abandoned join from killing the host (the slot
                // stays reserved so a peer can still retry).
                #[cfg(feature = "hot-join")]
                if !player_handles.is_empty()
                    && player_handles
                        .iter()
                        .all(|handle| self.hot_join.reserved_slots.contains(handle))
                {
                    // Abort any in-flight serve for these handles via the single
                    // teardown path, which also clears the endpoint's accumulated
                    // `pending_output`. Without that clear, a host that resumes
                    // serving this slot would see a full `pending_output` on every
                    // `send_encoded_input` and raise an internal disconnect on every frame
                    // (the same storm the Phase-4 timeout guards against). See
                    // `abort_hot_join_serve`. The N-peer counterpart additionally
                    // fans `JoinAborted` out to survivors that may already have
                    // reopened. On a survivor, a pre-reopen pending reactivation
                    // for these handles stays pending: the slot is already
                    // frozen/reserved and the coordinator's abort timeline owns
                    // the attempt.
                    for handle in player_handles.iter() {
                        self.abort_hot_join_serve(*handle);
                        self.abort_npeer_serve_for_handle(*handle);
                        // A dead endpoint's next attempt is a fresh session; do
                        // not make it inherit the timed-out attempt's backoff.
                        self.hot_join.clear_serve_retry(*handle);
                    }
                    // Re-arm the dead endpoint back to the pristine reserved
                    // shape (chunk N5 fix round 1). The endpoint synchronized
                    // with the now-silent joiner and has its `remote_conn_id`
                    // locked to that era; left `Running`-but-mute it would
                    // silently filter every FRESH session's handshake forever
                    // — the slot would stay reserved yet never again be
                    // joinable by a rebuilt peer (the documented teardown
                    // recovery: a joiner that times out / loses its
                    // coordinator rebuilds with a fresh session). The rebuild
                    // is the same era-fenced primitive the graceful-drop path
                    // uses ([`UdpProtocol::rearm_for_rejoin`]) and the mirror
                    // of the survivor's directive-time terminal re-arm; a
                    // resurrected previous-era peer cannot wedge the rebuilt
                    // endpoint (fresh connection ID, and its own gameplay traffic is
                    // dropped while the rebuilt endpoint synchronizes). Gated
                    // on `is_running()`: only a synchronized endpoint can
                    // have fired `Event::Disconnected`, and a rebuilt one is
                    // `Synchronizing` (so this can never loop).
                    //
                    // Liveness trade (fix round 2 disclosure): the protocol's
                    // `Event::Disconnected` is a silence-timeout verdict, not
                    // proof of death. A joiner that merely stalled past
                    // `disconnect_timeout` and then recovers could previously
                    // resume IN-SESSION (the endpoint kept its old connection ID, so
                    // the recovered joiner's next `JoinRequest` reopened a
                    // serve); post-rearm that still-alive joiner's packets
                    // are connection ID-filtered and it must instead complete its own
                    // bounded coordinator-loss teardown and rebuild with a
                    // fresh session. The trade is deliberate and bounded in
                    // BOTH directions: a transiently-stalled-but-alive joiner
                    // now costs a bounded fresh-session re-join (was: free
                    // in-session resume), while a genuinely dead joiner goes
                    // from a PERMANENT wedge (`Running`-but-mute endpoint
                    // filtering every fresh handshake forever) to the same
                    // bounded re-join.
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
                // `resolve_disconnect_handle` only returns Remote or Spectator handles, never
                // Local; the registry-missing case is also filtered upstream. The catch-all
                // arm is therefore an invariant guard rather than a regular branch.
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
                            // A terminal session already has a latched ceiling;
                            // further timeout observations cannot start work.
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
                            // Fail closed: a remote endpoint reported a
                            // disconnect that we could not fully apply.
                            // Leaving the session Running would let the
                            // simulation advance with stale connection state.
                            self.enter_fail_closed_disconnect_state_at(confirmed_before_disconnect);
                        }
                    },
                    Some(PlayerType::Spectator(_)) => {
                        self.disconnect_player_at_frame(target_handle, Frame::NULL);
                        self.enqueue_event(FortressEvent::Disconnected { addr });
                    },
                    Some(PlayerType::Local) | None => {
                        // Unreachable by construction: `resolve_disconnect_handle`
                        // returns only `Remote`/`Spectator` handles or `None`, and
                        // the registry-missing case is filtered upstream. Retained
                        // as fail-closed defense.
                        report_violation!(
                            ViolationSeverity::Error,
                            ViolationKind::InternalError,
                            "resolve_disconnect_handle returned non-disconnectable target={} for endpoint {:?} (handles={:?}); registry state may be corrupt",
                            target_handle,
                            addr,
                            player_handles
                        );
                        self.enqueue_event(FortressEvent::Disconnected { addr });
                        // Registry state is reported as potentially corrupt;
                        // fail closed rather than continue advancing on a
                        // disconnect observation we could not apply.
                        self.enter_fail_closed_disconnect_state_at(confirmed_before_disconnect);
                    },
                }
            },
            // forward sync timeout to user
            Event::SyncTimeout { elapsed_ms } => {
                // Suppress sync-timeout for a reserved-but-unjoined slot: it is
                // expected to stay Synchronizing until a peer hot-joins, so a
                // timeout there is not actionable. (The protocol never
                // auto-disconnects a Synchronizing endpoint regardless; this only
                // avoids a misleading user-facing event.)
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
            // add the input and all associated information
            Event::Input { input, player, .. } => {
                // input only comes from remote players, not spectators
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
                    // check if the input comes in the correct sequence
                    let expected_frame = safe_frame_add!(
                        current_remote_frame,
                        1,
                        "P2PSession::handle_event input sequence"
                    );
                    if current_remote_frame != Frame::NULL && expected_frame != input.frame {
                        // Chunk-N5 noise downgrade: a frame strictly below a
                        // hot-join activation floor is the legitimate
                        // pre-activation replay window (the coordinator's
                        // sub-F pending stream on a fresh joiner; stale
                        // retransmits below a reactivated slot's floor) —
                        // counted and dropped. Everything else keeps
                        // Error severity (see
                        // `input_below_hot_join_activation_floor`).
                        #[cfg(feature = "hot-join")]
                        if self.input_below_hot_join_activation_floor(player, input.frame) {
                            self.metrics.record_remote_input_below_activation_floor();
                            return;
                        }
                        // A frame at or below the local receipt high-water is a
                        // duplicate or a late retransmission. That is routine
                        // under loss/reordering, and it is guaranteed for a live
                        // target after a coordinated-drop backfill installs its
                        // frames locally (the target keeps retransmitting until
                        // its own commit). The queue already retains the
                        // authoritative value, so ignoring the packet cannot
                        // change history; reporting it as a protocol violation
                        // would turn benign redundancy into a hard failure.
                        if input.frame <= current_remote_frame {
                            // A replayed frame that no longer matches the
                            // retained authoritative value is peer equivocation:
                            // never apply it, but do not hide it as benign
                            // redundancy. Evicted history cannot be compared and
                            // is a plain stale duplicate.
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
                    // Retain the input before advancing receipt state. A
                    // capacity refusal means the protocol has already handed
                    // us a frame we cannot safely represent; fail closed
                    // rather than acknowledge/advertise an unretained frame
                    // and continue toward divergence.
                    if !self.sync_layer.add_remote_input(player, input) {
                        // A live target keeps retransmitting a frame that a
                        // coordinated-drop backfill already installed locally.
                        // The session-level sequence check accepts it (it is
                        // exactly `receipt + 1`), but the queue rejects the
                        // non-sequential duplicate. Adopting the matching
                        // retained value advances the receipt high-water
                        // without touching the ring; a genuine gap still fails
                        // closed below.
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

    /// Handles a protocol event. Every emission is bounded and accounted inline,
    /// including emissions immediately before an early return.
    fn handle_event(
        &mut self,
        event: Event<T>,
        player_handles: Arc<[PlayerHandle]>,
        addr: T::Address,
    ) {
        self.handle_event_inner(event, player_handles, addr);
    }

    /// Enqueues within the fallibly reserved hard cap: evict the oldest queued
    /// routine first; otherwise discard an incoming routine or replace the oldest
    /// durable with an incoming durable.
    fn enqueue_event(&mut self, event: FortressEvent<T>) {
        Self::enqueue_event_fields(
            &mut self.event_queue,
            self.max_event_queue_size,
            &mut self.metrics,
            &mut self.event_discard_warned,
            event,
        );
    }

    /// Field-level enqueue used when another field of the session is already
    /// mutably borrowed (notably a remote endpoint during checksum comparison).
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

    /// Invalidates a peer's checksum comparison state for frames at or above
    /// `first_invalid` after a confirmed-history rewrite.
    ///
    /// Retained per-frame basis tokens and every remote's latched mismatch and
    /// pending reports at or above the floor are dropped: they describe the
    /// pre-rewrite trajectory and cannot be compared with the recomputed local
    /// checksum. The persistent basis change is recorded separately by the
    /// `ChecksumBasisTracker::record_freeze` path, keyed by slot, so survivors
    /// that converge to the same frozen history derive one token. Eviction of
    /// old checksums is not a rewrite and must not call this helper.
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
                // Every pass ends by draining it, so each starts empty.
                let checked_frames = &mut self.checksum_removal_scratch;
                for remote in self.player_reg.remotes.values_mut() {
                    for (&remote_frame, &remote_checksum) in &remote.pending_checksums {
                        if remote_frame >= self.sync_layer.last_confirmed_frame() {
                            // we're still waiting for inputs for this frame
                            continue;
                        }
                        if let Some(&local_checksum) =
                            self.local_checksum_history.get(&remote_frame)
                        {
                            // A checksum from a different rewrite floor
                            // describes a different history basis. Ignore it
                            // rather than latching a false mismatch; the next
                            // same-floor report is the comparable one.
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
                                // Latch the earliest confirmed mismatch so
                                // `sync_health` reports the first divergence and
                                // can never fall back to `InSync` from an older
                                // match after this frame's pending entry is
                                // consumed below. Frames are normally compared in
                                // ascending order, but a retried/late report may
                                // arrive out of order.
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
                                // B3 (Byzantine hardening): track per-peer
                                // mismatch persistence. On a confirmed frame a
                                // mismatch is a genuine divergence in the
                                // trusted model; in an untrusted deployment a
                                // lone one may be an adversarial checksum, so a
                                // count that climbs is what marks a peer that
                                // persistently disagrees with us. We surface it
                                // (one advisory WARNING at the threshold) but
                                // never auto-eject — with two endpoints we
                                // cannot tell which side is wrong, and a
                                // persistent honest desync should be ended
                                // gracefully, not by silently dropping a peer.
                                // `saturating_add` is deliberate: a count pegged
                                // at u32::MAX still means "persistent" (the
                                // threshold was crossed long before), and it
                                // keeps the counter overflow-safe.
                                remote.checksum_mismatch_count =
                                    remote.checksum_mismatch_count.saturating_add(1);
                                // The `== THRESHOLD` equality fires the WARNING
                                // exactly once: the count passes through every
                                // integer (this `+1` is in the same loop body as
                                // the check, no early exit between), so even a
                                // catch-up batch that drives it from below to
                                // above the threshold still hits the `==` frame.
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
                                // Checksums match - update this peer's verified frame.
                                // Per-peer (not session-global) so verification against one
                                // remote never leaks into another remote's sync verdict.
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
                    // A reactivated slot's freeze term was released at the
                    // activation frame. Sending this older schedule slot now
                    // would label it without the term while a peer that sent it
                    // before the release labeled it with the term, so the same
                    // retained frame would have two tokens. Skip it; every
                    // post-release report is at or above the activation frame.
                    self.last_sent_checksum_frame = frame_to_send;
                    return;
                }

                // Lockstep never saves into the sync layer, so its
                // `last_saved_frame` stays null. Each lockstep frame is
                // simulated once, with confirmed inputs, and its checksum cell
                // is requested before it advances, so every scheduled frame
                // below the current one already holds its final state (#905).
                let saved = if self.max_prediction == 0 {
                    frame_to_send < self.sync_layer.current_frame()
                } else {
                    frame_to_send <= self.sync_layer.last_saved_frame()
                };
                if frame_to_send <= self.sync_layer.last_confirmed_frame() && saved {
                    // M1: A disconnect-induced rollback is armed for this
                    // `advance_frame` (set in `update_player_disconnects`, cleared
                    // only after `adjust_gamestate`, which runs AFTER this
                    // function). Its re-simulation has not happened yet, so the
                    // saved cell at `frame_to_send >= disconnect_frame` still holds
                    // the dropped peer's PREDICTED input. Sending or storing a
                    // checksum from that stale cell would (a) re-pollute
                    // `local_checksum_history` right after the F11 retain cleared it
                    // — causing a false DesyncDetected when a survivor's correct
                    // post-convergence checksum arrives — and (b) gossip a stale
                    // checksum to peers. Defer: `last_sent_checksum_frame` is not
                    // advanced (this return precedes every advance below), so the
                    // same frame is re-attempted next `advance_frame` once the cell has been
                    // re-simulated with the dropped slot frozen at the agreed frame.
                    // Bounded: `disconnect_frame` is non-null only on a frame
                    // actively processing a drop (F8's clamp makes `adjust_gamestate`
                    // infallible, so the clear at the end of `advance_frame` is
                    // reliable, and lockstep clears it on every drive), so this
                    // never permanently stalls checksum sending.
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
                        // The cell for this scheduled frame is gone: its ring
                        // slot already holds a newer frame because the cursor
                        // fell more than `max_prediction` frames behind. No
                        // later save can bring it back, so waiting would stall
                        // desync detection for the rest of the session (#892).
                        // Resume at the oldest scheduled frame the ring can
                        // still hold. Peers may skip different frames, but
                        // they keep sharing every later scheduled frame.
                        let resume = checksum_skip_resume_frame(
                            frame_to_send,
                            self.sync_layer.current_frame(),
                            self.max_prediction,
                            interval_frames,
                        );
                        if self.max_prediction == 0 {
                            // Lockstep reads each scheduled cell on the next drive,
                            // so a missing cell almost always means the application
                            // ignored the checksum save (#905).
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

                    // Retention is deliberately governed by the configured
                    // scheduled-frame window, not peer `last_verified_frame`
                    // cursors. Those cursors advance only on a match, so using
                    // their minimum as a prune floor would let a mismatching or
                    // silent peer retain history without a deterministic bound.
                    // Run this even when the exact saved cell has no checksum:
                    // the schedule still advanced and older evidence must remain
                    // bounded, though the history may contain fewer than the cap.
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
                        // The application saved this scheduled frame without a
                        // checksum, and waiting will not bring one. Only the
                        // application writes cells. A rollback never re-saves
                        // the frame it loads, and replays only frames above the
                        // confirmed one; a coordinated drop never cuts below
                        // it; a hot-join re-simulation arms `disconnect_frame`,
                        // which the deferral above catches. Any later save of
                        // this frame would come from the same application under
                        // the same checksum policy. Skip the measurement:
                        // waiting held the cursor here until the cell was
                        // overwritten, and forever while
                        // `recover_confirmed_inputs` kept the session still, so
                        // no later frame was reported (#1069).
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
                        // Defensive: live checksum frames are above every
                        // folded floor, so this is unreachable in a correct
                        // session. Advance the schedule without storing an
                        // unverifiable comparison basis.
                        self.last_sent_checksum_frame = frame_to_send;
                        return;
                    };
                    for remote in self.player_reg.remotes.values_mut() {
                        remote.send_checksum_report(frame_to_send, checksum, basis_token);
                    }
                    self.last_sent_checksum_frame = frame_to_send;
                    // Pre-pruning above keeps the configured cap as a hard
                    // allocation bound, including the insertion high-water.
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
    /// Checks that the session's invariants are satisfied.
    ///
    /// This method verifies:
    /// 1. No desync has been detected with any remote peer
    /// 2. The session state is consistent
    ///
    /// # Returns
    ///
    /// * `Ok(())` - All invariants hold
    /// * `Err(InvariantViolation)` - A desync or other invariant violation was detected
    ///
    /// # Example
    ///
    /// ```ignore
    /// use fortress_rollback::telemetry::InvariantChecker;
    ///
    /// // In tests, assert invariants after operations
    /// session.advance_frame()?;
    /// assert!(session.check_invariants().is_ok(), "Session invariants violated");
    ///
    /// // Or use the macro for debug-only checks
    /// fortress_rollback::debug_check_invariants!(session);
    /// ```
    fn check_invariants(&self) -> Result<(), InvariantViolation> {
        // Check for any desync with remote peers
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
