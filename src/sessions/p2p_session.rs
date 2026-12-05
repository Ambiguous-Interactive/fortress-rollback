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
    backfill_plan, fallback_coordinator, reset_backfill_grid, BackfillGridSource,
    CoordinatedDropAttempt, CoordinatedDropBackfillPlan, CoordinatedDropFence,
    CoordinatedDropPhase, CoordinatedDropState, DeferredDropPrepare, DonorAnnouncement,
    FallbackDropPrepare, PendingTargetCommit, RejectedDropOperation, TerminalTargetWatermark,
    UnseenCommitEvidence, COORDINATED_DROP_COMMIT_RETRY_WINDOW, COORDINATED_DROP_FALLBACK_GRACE,
    COORDINATED_DROP_RELAY_BUDGET,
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
use crate::sync_layer::SyncLayer;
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
use std::collections::BTreeMap;
use std::collections::VecDeque;
use std::convert::TryInto;
use std::fmt;
use std::hash::Hasher;
use std::sync::atomic::{AtomicI32, AtomicU8, Ordering};
use std::sync::Arc;
use tracing::{debug, trace};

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
/// inputs — a retry loads a snapshot), which both stops a `send_input` overflow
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
/// lifecycle resend. A survivor must never *guess* the outcome (observed input
/// progress is not proof of a commit: a live joiner legally feeds a reopened
/// queue between the reopen and an eventual abort), so the explicit message is
/// the only close. Small and deterministic for tests.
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
    /// Test-only count of actual `confirmed_frame` mesh folds.
    #[cfg(test)]
    confirmed_frame_folds: std::sync::atomic::AtomicU64,
    /// Test-only count of disconnect-fold entries that passed the healthy
    /// early-out.
    #[cfg(test)]
    disconnect_fold_runs: std::sync::atomic::AtomicU64,
    /// Contains all local inputs not yet sent into the system, indexed by player handle.
    /// This should have inputs for every local player before calling `advance_frame`.
    local_inputs: Vec<Option<PlayerInput<T::Input>>>,

    /// With desync detection, the session will compare checksums for all peers to detect discrepancies / desyncs between peers
    desync_detection: DesyncDetection,
    /// Desync detection over the network
    local_checksum_history: BTreeMap<Frame, u128>,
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
    /// Controls how the session reacts when a peer disconnects.
    /// See [`DisconnectBehavior`] for options.
    disconnect_behavior: DisconnectBehavior,
    /// Permanent public-confirmation ceiling latched when this session fails
    /// closed on a player disconnect. `Halt` sacrifices availability; removing
    /// dropped slots from the ordinary confirmation fold must not turn their
    /// speculative default-input tail into newly confirmed history.
    halt_confirmed_ceiling: Option<Frame>,
    /// Greatest confirmation bound ever returned by [`confirmed_frame`](Self::confirmed_frame).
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
    match clock {
        Some(clock_fn) => clock_fn(),
        None => web_time::Instant::now(),
    }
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
    /// at build time, **and** re-populated at runtime when a slot is cleanly
    /// gracefully dropped on a hot-join-serving host (see
    /// [`rearm_dropped_slot_for_rejoin`](P2PSession::rearm_dropped_slot_for_rejoin)),
    /// which is what makes a dropped slot re-joinable.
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
            npeer_post: None,
            npeer_next_serve_min_frame: Frame::NULL,
            pending_reactivation: None,
            npeer_closed_attempt_frames: BTreeMap::new(),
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
/// rationale). The memo additionally outlives its resend budget as a
/// responder in BOTH outcomes (S34 fix round 1, CRITICAL-1): a duplicate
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
    /// endpoint's `Disconnected` event), or on the bounded buffered-attempt
    /// timeout (terminal teardown, same `Disconnected` surface — see
    /// [`BufferedNPeerSnapshot::polls_buffered`]). A snapshot at a strictly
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
    /// fix round 1, discovered finding F2): `send_input` is a no-op on a
    /// non-Running endpoint, so the joiner's own inputs from `F` onward never
    /// reach a survivor whose handshake completes after the apply — that
    /// survivor's session-level sequence check (expecting exactly `F`) then
    /// drops every later input forever. At each such endpoint's first
    /// observed `Running`, the joiner backfills its own inputs
    /// `[F, last_added]` onto the endpoint's reliable queue
    /// ([`P2PSession::backfill_joiner_pending_inputs`] — the same primitive
    /// the survivor reopen uses in the opposite direction) and removes it
    /// from this set. Always empty in the 2-peer role and before the apply.
    pending_backfill: std::collections::BTreeSet<T::Address>,
    /// Terminal-teardown latch (chunk N5 fix round 1). Set by
    /// [`P2PSession::teardown_npeer_joiner_terminal`] when this joiner
    /// concludes its session is unrecoverable: the buffered-attempt timeout
    /// fired with no lifecycle close (the attempt's outcome is unknowable —
    /// a lost-commit world has no in-session recovery at all), or the
    /// committed joiner detected a disconnect fold it structurally cannot
    /// comply with (a converged freeze below its snapshot baseline).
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

/// Hot-join and N-peer orchestration for [`P2PSession`].
///
/// Extracted from `p2p_session.rs` as a behavior-preserving module split
/// (#593). The whole module is gated on the `hot-join` feature, matching the
/// moved methods and their parent callers.
#[cfg(feature = "hot-join")]
mod hot_join;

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

        // sync layer & set input delay
        let mut sync_layer =
            SyncLayer::try_with_queue_length(num_players, max_prediction, queue_length)?;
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
            // in lockstep mode, saving will never happen, but we use the last saved frame to mark
            // control marking frames confirmed, so we need to turn off sparse saving to ensure that
            // frames are marked as confirmed - otherwise we will never advance the game state.
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::Configuration,
                "Sparse saving setting is ignored because lockstep mode is on (max_prediction set to 0), so no saving will take place"
            );
            SaveMode::EveryFrame
        } else {
            save_mode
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
            frames_ahead: 0,
            sync_layer,
            disconnect_frame: Frame::NULL,
            player_reg: players,
            event_queue,
            pending_events: VecDeque::new(),
            confirmed_frame_cache: None,
            #[cfg(test)]
            confirmed_frame_folds: std::sync::atomic::AtomicU64::new(0),
            #[cfg(test)]
            disconnect_fold_runs: std::sync::atomic::AtomicU64::new(0),
            local_inputs,
            desync_detection,
            local_checksum_history: BTreeMap::new(),
            checksum_basis: ChecksumBasisTracker::default(),
            last_sent_checksum_frame: Frame::NULL,
            violation_observer,
            telemetry,
            protocol_config,
            max_event_queue_size: event_queue_size,
            recording: recording.then(|| ReplayRecorder::new(num_players)),
            last_recorded_frame: Frame::NULL,
            pending_replay_checksum_refresh: None,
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
                npeer_post: None,
                npeer_next_serve_min_frame: Frame::NULL,
                pending_reactivation: None,
                npeer_closed_attempt_frames: BTreeMap::new(),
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
            trace!("Session not synchronized; returning error");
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
        // cannot grow (no `send_input` happens), structurally preventing the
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
            trace!("Saving state of first frame");
            requests.push(self.sync_layer.save_current_state());
        }

        // find the confirmed frame for which we received all inputs. Reuse the
        // poll-time mesh fold when no endpoint event or disconnect propagation
        // mutated a folding input since it was computed.
        let confirmed_frame = self
            .confirmed_frame_cache
            .take()
            .unwrap_or_else(|| self.confirmed_frame());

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
                self.check_last_saved_state(last_saved, confirmed_frame, &mut requests)?;
            } else {
                // without sparse saving, always save the current frame after correcting and rollbacking
                requests.push(self.sync_layer.save_current_state());
            }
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
            for handle in self.player_reg.local_player_handles_iter() {
                // we have checked that these all exist above, but return error for safety
                let player_input = self
                    .local_inputs
                    .get_mut(handle.as_usize())
                    .and_then(Option::as_mut)
                    .ok_or_else(|| FortressError::MissingInput {
                        player_handle: handle,
                        frame: self.sync_layer.current_frame(),
                    })?;
                // send the input into the sync layer
                let actual_frame = self.sync_layer.add_local_input(handle, *player_input);
                player_input.frame = actual_frame;
                // if the input has not been dropped
                if actual_frame != Frame::NULL {
                    self.local_connect_status
                        .get_mut(handle.as_usize())
                        .ok_or(FortressError::InternalErrorStructured {
                            kind: InternalErrorKind::ConnectionStatusIndexOutOfBounds {
                                player_handle: handle,
                            },
                        })?
                        .last_frame = actual_frame;
                }
            }

            // if the local inputs have not been dropped by the sync layer, send to all remote clients
            if !self
                .local_inputs
                .iter()
                .flatten()
                .any(|input| input.frame == Frame::NULL)
            {
                for endpoint in self.player_reg.remotes.values_mut() {
                    // A timed-out serve's retry backoff is a bounded no-serve window:
                    // the abandoned joiner cannot consume simulation inputs, and
                    // sending them would fill `pending_output` before the retry opens.
                    // Outside that window, reserved-slot input traffic is unchanged
                    // (the joiner's handshake and any pre-commit bridging still work).
                    #[cfg(feature = "hot-join")]
                    if self
                        .hot_join
                        .endpoint_is_in_serve_backoff(endpoint, self.sync_layer.last_saved_frame())
                    {
                        endpoint.send_all_messages(&mut self.socket);
                        continue;
                    }
                    endpoint.send_input(self.local_inputs.as_slice(), &self.local_connect_status);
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
                    return Err(FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::SynchronizedInputsFailed {
                            frame: self.sync_layer.current_frame(),
                        },
                    });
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
            debug!(
                "Prediction Threshold reached. Skipping on frame {}",
                self.sync_layer.current_frame()
            );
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
        // (the release condition in `remote_slot_confirmed_bound`) becomes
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
            self.enter_fail_closed_disconnect_state_at(self.confirmed_frame());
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
    /// until the two-second operation deadline for a late announcement before
    /// failing closed. Every
    /// installed value is still verified against the certified cut digest
    /// before any participant reports ready. A Ready report observed before
    /// that digest is established is provisional: it does not count toward the
    /// quorum until the operation authority or the receiver's independently
    /// verified local history locks the digest, after which only matching
    /// transcripts count.
    /// Only the resulting all-survivor certificate commits the operation.
    /// Participant loss, missing/conflicting history, resource refusal, or a
    /// two-second operation timeout fails closed by returning the session to
    /// [`SessionState::Synchronizing`] without emitting a drop event. Call
    /// [`Self::poll_remote_clients`] regularly to drive the operation.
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
    /// occurs and the operation fails closed at the two-second deadline.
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
    /// to two seconds for each earlier operation queued ahead of it, plus its
    /// own two-second operation deadline, plus one poll interval; then report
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
    /// that slot (the internal `remote_slot_confirmed_bound`): while the slot
    /// is connected, the minimum of the local receipt and the gossiped views;
    /// once the slot is **locally disconnected** but its drop is not yet
    /// mesh-agreed, the gossiped views ONLY (the local detection value is
    /// dropped from the fold, exactly as GGPO skips
    /// `local_connect_status[i]` when disconnected — required for liveness,
    /// see `remote_slot_confirmed_bound`). At `N == 2` this collapses to
    /// the local receipt (a peer's self-claim always covers the inputs it
    /// sent), so the value is unchanged in normal operation (two named
    /// conservative transient windows are documented in
    /// `remote_slot_confirmed_bound`); at `N >= 3` the bound IS the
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
    /// "`N >= 4` corners and their closure" section of
    /// `remote_slot_confirmed_bound`.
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
    /// capped at the pre-transition bound; rebuilding the session is the
    /// recovery boundary. Fail-closed transitions include an explicit
    /// [`DisconnectBehavior::Halt`] drop, an error while applying disconnect
    /// knowledge, and a hot-join disconnect fold below the snapshot baseline.
    #[must_use]
    pub fn confirmed_frame(&self) -> Frame {
        // This public accessor can itself emit a violation (the all-disconnected
        // fallback below), and it is also reachable directly (not only via the
        // already-scoped `advance_frame`/`poll_remote_clients`), so it installs
        // the per-session observer scope too. When no observer is configured this
        // is a cheap `Option` check (no push), so it adds no cost to the common
        // path; nested under a driver method's scope it is a harmless re-push.
        let _violation_scope = self.scoped_violation_observer();
        #[cfg(test)]
        self.confirmed_frame_folds
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut confirmed_frame = Frame::new(i32::MAX);

        // The double-failure-relay fold-membership-asymmetry gate is
        // slot-independent — compute it once and reuse it for the per-slot
        // bounds (`remote_slot_confirmed_bound_with_topology`) and the
        // floor-round hold check (`slot_round_incomplete`) below.
        let relay_topology = self.pessimistic_floor_relay_topology();

        for (idx, con_stat) in self.local_connect_status.iter().enumerate() {
            let handle = PlayerHandle::new(idx);
            if self.player_reg.is_local_player(handle) {
                // Local players can never be disconnected (`remove_player` and
                // `disconnect_player` both reject local handles), so the local
                // slot always contributes its own last added frame.
                confirmed_frame = std::cmp::min(confirmed_frame, con_stat.last_frame);
            } else if let Some(bound) =
                self.remote_slot_confirmed_bound_with_topology(handle, con_stat, relay_topology)
            {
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
                // round (`remote_slot_confirmed_bound` then folds the reorder-immune
                // `round_floor`) or the slot mesh-agrees (excluded). Capping with
                // `min` PRESERVES a genuine lowering (a fresh relay's relayed
                // converge-down below the current confirmed flows through, so freeze
                // convergence still follows down); it only blocks an ADVANCE past
                // the held frame. Zero cost outside the relay topology —
                // `slot_round_incomplete` cannot fire there (its rustdoc explains
                // why).
                let capped = if self.slot_round_incomplete(handle, relay_topology) {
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

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API, like [`__internal`](crate::__internal)): renders this session's
    /// per-slot local connect status and every remote endpoint's gossiped view
    /// of every slot — each view labeled with the endpoint's `running` state
    /// (non-running endpoints are included deliberately, since a stalled or
    /// not-yet-synchronized peer's stale view is exactly what explains a
    /// confirmed-frame hold). These are the inputs to the
    /// [`confirmed_frame`](Self::confirmed_frame) mesh fold. Used by the
    /// deterministic simulation harness to explain confirmed-frame holds.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_connect_status(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        let _ = write!(out, "local=[");
        for (idx, status) in self.local_connect_status.iter().enumerate() {
            let _ = write!(
                out,
                "{}{}:{}{}@e{}",
                if idx == 0 { "" } else { ", " },
                idx,
                if status.disconnected { "D" } else { "C" },
                status.last_frame.as_i32(),
                status.epoch
            );
        }
        let _ = write!(out, "]");
        for (addr, endpoint) in &self.player_reg.remotes {
            let _ = write!(out, " view[{:?} running={}]=[", addr, endpoint.is_running());
            for idx in 0..self.num_players {
                let status = endpoint.peer_connect_status(PlayerHandle::new(idx));
                let _ = write!(
                    out,
                    "{}{}:{}{}",
                    if idx == 0 { "" } else { ", " },
                    idx,
                    if status.disconnected { "D" } else { "C" },
                    status.last_frame.as_i32()
                );
            }
            let _ = write!(out, "]");
        }
        out
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): reports whether this session's local connection-status gate admits
    /// `handle`. This is the exact per-handle gate used by the production
    /// frame-advantage controller.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_player_connected(&self, handle: PlayerHandle) -> Option<bool> {
        self.local_connect_status
            .get(handle.as_usize())
            .map(|status| !status.disconnected)
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): returns this session's authoritative direct receipt/freeze frame
    /// for a remote `handle`. Local and unregistered handles return `None`.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_player_receipt_frame(&self, handle: PlayerHandle) -> Option<Frame> {
        if self.player_reg.is_local_player(handle) {
            return None;
        }
        self.local_connect_status
            .get(handle.as_usize())
            .map(|status| status.last_frame)
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): returns each remote endpoint's newest acknowledged local input
    /// frame. Used by the deterministic #388 ack-exposure experiment.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_ack_exposure(&self) -> Vec<(PlayerHandle, Frame)> {
        let mut exposure: Vec<(PlayerHandle, Frame)> = Vec::new();
        for endpoint in self.player_reg.remotes.values() {
            let last_acked = endpoint.last_acked_input_frame();
            let handles = endpoint.handles();
            for &handle in handles.iter() {
                exposure.push((handle, last_acked));
            }
        }
        exposure.sort_by_key(|(handle, _)| handle.as_usize());
        exposure
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): returns the exact receiver-side cache and fold contribution for
    /// one remote endpoint's report about a third-party slot.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_hostile_gossip(
        &self,
        endpoint_handle: PlayerHandle,
        target: PlayerHandle,
    ) -> Option<HostileGossipDiagnostic> {
        let PlayerType::Remote(addr) = self.player_reg.handles.get(&endpoint_handle)? else {
            return None;
        };
        let endpoint = self.player_reg.remotes.get(addr)?;
        let status = endpoint.peer_connect_status(target);
        let relay_topology = self.pessimistic_floor_relay_topology();
        let round_floor = endpoint.round_floor(target);
        let round_fresh = endpoint.floor_round_is_fresh();
        let reported = if relay_topology
            && !status.disconnected
            && round_fresh
            && round_floor != Frame::NULL
        {
            std::cmp::min(status.last_frame, round_floor)
        } else {
            status.last_frame
        };
        #[cfg(feature = "hot-join")]
        let effective_reported_frame = if status.disconnected {
            self.hot_join
                .pending_reactivation
                .as_ref()
                .filter(|pending| pending.reopened && pending.handle == target)
                .map_or(reported, |pending| {
                    safe_frame_sub!(
                        pending.frame,
                        1,
                        "P2PSession::diagnostic_hostile_gossip pending clamp"
                    )
                })
        } else {
            reported
        };
        #[cfg(not(feature = "hot-join"))]
        let effective_reported_frame = reported;
        let (request_seq, reply_seq, prune_seq) = endpoint.floor_round_diagnostic();
        let target_confirmed_bound =
            self.local_connect_status
                .get(target.as_usize())
                .and_then(|local| {
                    self.remote_slot_confirmed_bound_observation(target, local, relay_topology)
                        .bound
                });
        Some(HostileGossipDiagnostic {
            endpoint_running: endpoint.is_running(),
            status_disconnected: status.disconnected,
            status_frame: status.last_frame,
            relay_topology,
            round_floor,
            round_fresh,
            request_seq,
            reply_seq,
            prune_seq,
            effective_reported_frame,
            target_confirmed_bound,
        })
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): returns the inclusive input-history interval physically retained
    /// for a remote `handle`. Local and unregistered handles return `None`.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_player_retained_input_range(
        &self,
        handle: PlayerHandle,
    ) -> Option<(Frame, Frame)> {
        if self.player_reg.is_local_player(handle) {
            return None;
        }
        self.sync_layer
            .retained_input_range(handle)
            .ok()
            .flatten()
            .map(|range| (range.first, range.last))
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): cumulative count of accepted current-history donor announcements.
    ///
    /// This counts announcement acceptance, not completed backfills: a nonzero
    /// value proves the reordered/split-report announcement path was exercised,
    /// not that any certificate committed through it.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_donor_announcements_accepted(&self) -> u64 {
        self.coordinated_drop_donor_announcements
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): cumulative count of backfill chunks installed from a
    /// current-history donor's announced grid.
    ///
    /// A nonzero value proves the announced donor's chunks were used by an
    /// installation, not merely that an announcement was accepted.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_announced_backfill_chunks_installed(&self) -> u64 {
        self.coordinated_drop_announced_backfill_chunks
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): cumulative count of every installed backfill chunk, whether it
    /// came from an inventory-selected donor or a current-history
    /// announcement.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_backfill_chunks_installed(&self) -> u64 {
        self.coordinated_drop_backfill_chunks
    }

    /// Doc-hidden diagnostic compatibility surface: returns the monotonic v1
    /// sometimes-state vector in this exact order:
    /// rollback at prediction limit, lower floor consumed, connect-status nudge
    /// sent, sparse earlier checkpoint selected, input ring within one slot of
    /// capacity.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_sometimes_state_vector(&self) -> [bool; 5] {
        if self
            .sync_layer
            .input_ring_within_one_slot_of_capacity_seen()
        {
            self.record_sometimes_state(SOMETIMES_INPUT_RING_WITHIN_ONE_SLOT);
        }
        let bits = self.sometimes_state_seen.load(Ordering::Relaxed);
        [
            bits & SOMETIMES_ROLLBACK_AT_PREDICTION_LIMIT != 0,
            bits & SOMETIMES_LOWER_FLOOR_CONSUMED != 0,
            bits & SOMETIMES_CONNECT_STATUS_NUDGE_SENT != 0,
            bits & SOMETIMES_SPARSE_EARLIER_CHECKPOINT_SELECTED != 0,
            bits & SOMETIMES_INPUT_RING_WITHIN_ONE_SLOT != 0,
        ]
    }

    fn record_sometimes_state(&self, mask: u8) {
        self.sometimes_state_seen.fetch_or(mask, Ordering::Relaxed);
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): returns the agreed coordinated-drop participant epoch derived
    /// from the configured roster and the certified-dropped slots.
    ///
    /// A hot-join joiner exposes the snapshot's certified exclusions here
    /// **after** the initial snapshot has been applied and its
    /// `StateSnapshot::certified_dropped` list imported; before that apply the
    /// epoch is the configured roster. A runtime probe can therefore compare
    /// the pre-snapshot and post-snapshot epochs to prove the import happened.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_coordinated_drop_membership_epoch(&self) -> Vec<PlayerHandle> {
        self.coordinated_drop_membership_epoch()
            .into_iter()
            .map(|handle| PlayerHandle::new(usize::from(handle)))
            .collect()
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): encodes a coordinated-drop `Prepare` for `target_handle` using the
    /// current membership, target generations, and a fresh operation sequence,
    /// but the caller-supplied `terminal_epoch`.
    ///
    /// Runtime probes use this after a hot-join reactivation to replay an
    /// operation from an evicted terminal epoch. The encoded datagram can be
    /// injected through the probe's real wire codec; a live epoch fence must
    /// discard it without reopening an attempt or changing membership.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_terminal_replay_prepare_bytes(
        &self,
        target_handle: PlayerHandle,
        terminal_epoch: u32,
    ) -> Option<Vec<u8>> {
        let target_addr = match self.player_reg.handles.get(&target_handle)? {
            PlayerType::Remote(addr) => addr.clone(),
            _ => return None,
        };
        // alloc-bound: at most one target per roster slot.
        let mut targets = Vec::new();
        targets.try_reserve_exact(self.num_players).ok()?;
        for handle in self.player_reg.handles_by_address_iter(&target_addr) {
            if !matches!(
                self.player_reg.handles.get(&handle),
                Some(PlayerType::Remote(_))
            ) {
                continue;
            }
            let raw = u16::try_from(handle.as_usize()).ok()?;
            let generation = self.local_coordinated_drop_generation(handle)?;
            targets.push(DropTarget {
                handle: raw,
                generation,
            });
        }
        targets.sort_unstable_by_key(|target| target.handle);
        if targets.is_empty() {
            return None;
        }
        let participants = self.coordinated_drop_participants(&targets);
        let coordinator = *participants.first()?;
        let coordinator_generation = self
            .local_coordinated_drop_generation(PlayerHandle::new(usize::from(coordinator)))
            .unwrap_or(0);
        let target_set_digest = Self::coordinated_drop_target_digest(&targets);
        let participant_set_digest = Self::coordinated_drop_participant_digest(&participants);
        // A fixed high sequence keeps this diagnostic-builder allocation-free
        // and avoids collision with the bounded closed/terminal journals a real
        // session can still contain. It is never used to admit real work.
        let operation = DropOperationId {
            coordinator,
            coordinator_generation,
            sequence: u32::MAX - 1,
            target_set_digest,
            participant_set_digest,
            terminal_epoch,
        };
        let prepare = DropPrepare {
            operation,
            targets,
            participants,
        };
        // Stamp the datagram with the connection id this endpoint learned for
        // the target, so a real receive path accepts it instead of filtering it
        // as a wrong-era packet.
        let conn_id = self
            .player_reg
            .remotes
            .get(&target_addr)
            .map_or(0, UdpProtocol::remote_conn_id);
        let message = Message {
            header: MessageHeader::new(conn_id),
            body: MessageBody::DropPrepare(prepare),
        };
        crate::network::codec::encode(&message).ok()
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): sequence of the active coordinated-drop operation, or `None` when
    /// no attempt is open. Probes use it to prove a stale replay did not reopen
    /// an attempt.
    #[doc(hidden)]
    #[must_use]
    pub fn diagnostic_coordinated_drop_active_sequence(&self) -> Option<u32> {
        self.coordinated_drop
            .active
            .as_ref()
            .map(|attempt| attempt.operation.sequence)
    }

    /// Diagnostics/testing surface (hidden; **not** part of the stable public
    /// API): decodes one encoded coordinated-drop control datagram and delivers
    /// it through the normal drop-control path as if it arrived from `source`.
    ///
    /// Runtime probes use this narrow raw-packet replay hook when the original
    /// transport endpoint has already been disconnected by the committed
    /// removal. Malformed bytes are rejected; a valid but stale artifact follows
    /// the same peer-artifact rules as a socket-delivered message.
    #[cfg(any(test, feature = "test-probes"))]
    #[doc(hidden)]
    pub fn diagnostic_replay_drop_control_bytes(
        &mut self,
        source: PlayerHandle,
        bytes: &[u8],
    ) -> Result<(), FortressError> {
        let source = u16::try_from(source.as_usize()).map_err(|_error| {
            InvalidRequestKind::Custom("diagnostic drop replay source exceeds protocol width")
        })?;
        let (message, consumed) =
            crate::network::codec::decode_message(bytes).map_err(|_error| {
                InvalidRequestKind::Custom("diagnostic drop replay bytes are malformed")
            })?;
        if consumed != bytes.len() {
            return Err(InvalidRequestKind::Custom(
                "diagnostic drop replay bytes contain trailing data",
            )
            .into());
        }
        let MessageBody::DropPrepare(prepare) = message.body else {
            return Err(InvalidRequestKind::Custom(
                "diagnostic drop replay only accepts a Prepare body",
            )
            .into());
        };
        self.coordinated_drop_accept_prepare(prepare, Some(source))
            .map_err(|_reason| InvalidRequestKind::Custom("diagnostic drop replay was rejected"))?;
        Ok(())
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
        if frame > self.confirmed_frame() {
            return Err(FortressError::InvalidFrameStructured {
                frame,
                reason: InvalidFrameReason::NotConfirmed {
                    confirmed_frame: self.confirmed_frame(),
                },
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
        // resimulated, and `last_recorded_frame` never exceeds the current
        // frame, so this window bounds the walk independently of how far the
        // rollback target was gossiped down.
        let window_floor = Frame::new(
            self.sync_layer
                .current_frame()
                .as_i32()
                .saturating_sub(i32::try_from(self.max_prediction).unwrap_or(i32::MAX))
                .max(0),
        );
        let mut frame = lowest_dirty_frame.max(window_floor);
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

    /// Records confirmed inputs up to the given frame into the replay recorder.
    ///
    /// When a frame's inputs cannot be retrieved (e.g., because the frame was
    /// already discarded from the input queue), default placeholder inputs are
    /// recorded to maintain frame index alignment, and the recorder's
    /// `skipped_frames` counter is incremented. Recording continues with
    /// subsequent frames rather than stopping at the first failure.
    fn record_confirmed_inputs(&mut self, confirmed_frame: Frame) {
        if self.recording.is_none() {
            return;
        }

        // Collect inputs first, then record them, to avoid overlapping borrows.
        // Entries are tagged as either real inputs or skipped placeholders.
        let mut frames_to_record: Vec<(Frame, Option<Vec<T::Input>>)> = Vec::new();
        let mut frame_to_record = self.last_recorded_frame.saturating_next();
        while frame_to_record <= confirmed_frame {
            match self.confirmed_inputs_for_frame(frame_to_record) {
                Ok(inputs) => {
                    frames_to_record.push((frame_to_record, Some(inputs)));
                },
                Err(err) => {
                    // If we can't get inputs for this frame, record a placeholder
                    // and continue collecting subsequent frames. This maintains
                    // frame index alignment in the replay.
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::InputQueue,
                        "record_confirmed_inputs: failed to get inputs for frame {} (skipping): {}",
                        frame_to_record,
                        err
                    );
                    frames_to_record.push((frame_to_record, None));
                },
            }
            frame_to_record = frame_to_record.saturating_next();
        }

        // Now record all collected frames
        if let Some(recorder) = self.recording.as_mut() {
            for (frame, maybe_inputs) in frames_to_record {
                match maybe_inputs {
                    Some(inputs) => {
                        let checksum = self
                            .sync_layer
                            .saved_state_by_frame(frame)
                            .and_then(|cell| cell.checksum());
                        recorder.record_frame(inputs, checksum);
                    },
                    None => {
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
            }
        }
    }

    /// Returns an iterator over local player handles.
    ///
    /// This is a zero-allocation alternative to [`local_player_handles`].
    /// Use this when you only need to iterate once or want to avoid allocation.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.local_player_handles_iter() {
    ///     session.add_local_input(handle, get_local_input())?;
    /// }
    /// ```
    ///
    /// [`local_player_handles`]: Self::local_player_handles
    #[must_use = "iterators are lazy and do nothing unless consumed"]
    pub fn local_player_handles_iter(&self) -> impl Iterator<Item = PlayerHandle> + '_ {
        self.player_reg.local_player_handles_iter()
    }

    /// Returns the handles of local players that have been added.
    ///
    /// For a zero-allocation alternative, see [`local_player_handles_iter`].
    ///
    /// [`local_player_handles_iter`]: Self::local_player_handles_iter
    #[must_use]
    pub fn local_player_handles(&self) -> HandleVec {
        self.player_reg.local_player_handles()
    }

    /// Returns the handle for the first local player, if any.
    ///
    /// This is a zero-allocation convenience method for games with a single local player.
    /// For games with multiple local players, use [`Self::local_player_handles`].
    ///
    /// # Returns
    ///
    /// The first local player's handle, or `None` if there are no local players.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// // Typical usage: get the local player's handle for input submission
    /// if let Some(handle) = session.local_player_handle() {
    ///     session.add_local_input(handle, local_input)?;
    /// }
    /// ```
    #[must_use]
    pub fn local_player_handle(&self) -> Option<PlayerHandle> {
        self.player_reg.local_player_handles_iter().next()
    }

    /// Returns the single local player's handle, or an error if there isn't exactly one.
    ///
    /// This is a zero-allocation convenience method for the common case of games with exactly one
    /// local player (typical client in a networked game). It returns an error if:
    /// - No local players are registered (`NoLocalPlayers`)
    /// - More than one local player is registered (`MultipleLocalPlayers`)
    ///
    /// For games with multiple local players (e.g., local co-op), use
    /// [`Self::local_player_handles`] instead.
    ///
    /// # Errors
    ///
    /// - [`InvalidRequestKind::NoLocalPlayers`] if no local players are registered.
    /// - [`InvalidRequestKind::MultipleLocalPlayers`] if more than one local player is registered.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// // Typical usage for single-local-player games
    /// let handle = session.local_player_handle_required()?;
    /// session.add_local_input(handle, local_input)?;
    /// ```
    ///
    /// [`InvalidRequestKind::NoLocalPlayers`]: crate::InvalidRequestKind::NoLocalPlayers
    /// [`InvalidRequestKind::MultipleLocalPlayers`]: crate::InvalidRequestKind::MultipleLocalPlayers
    #[must_use = "returns the local player handle which should be used"]
    pub fn local_player_handle_required(&self) -> Result<PlayerHandle, FortressError> {
        self.player_reg.local_player_handle_required()
    }

    /// Returns an iterator over remote player handles.
    ///
    /// This is a zero-allocation alternative to [`remote_player_handles`].
    /// Use this when you only need to iterate once or want to avoid allocation.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.remote_player_handles_iter() {
    ///     let stats = session.network_stats(handle)?;
    ///     println!("Remote player {:?}: ping={}ms", handle, stats.ping);
    /// }
    /// ```
    ///
    /// [`remote_player_handles`]: Self::remote_player_handles
    #[must_use = "iterators are lazy and do nothing unless consumed"]
    pub fn remote_player_handles_iter(&self) -> impl Iterator<Item = PlayerHandle> + '_ {
        self.player_reg.remote_player_handles_iter()
    }

    /// Returns the first remote player's handle, if any.
    ///
    /// This is a zero-allocation convenience method for games with a single remote player
    /// (typical 1v1 networked game). For games with multiple remote players,
    /// use [`Self::remote_player_handles`].
    ///
    /// # Examples
    ///
    /// ```ignore
    /// if let Some(remote) = session.remote_player_handle() {
    ///     println!("Connected to remote player: {:?}", remote);
    /// }
    /// ```
    #[must_use]
    pub fn remote_player_handle(&self) -> Option<PlayerHandle> {
        self.player_reg.remote_player_handles_iter().next()
    }

    /// Returns the single remote player's handle, or an error if there isn't exactly one.
    ///
    /// This is the preferred zero-allocation method for 1v1 games where you expect exactly one
    /// remote opponent. For games with multiple remote players, use [`Self::remote_player_handles`] instead.
    ///
    /// # Errors
    ///
    /// * [`FortressError::InvalidRequestStructured`] with [`InvalidRequestKind::NoRemotePlayers`]
    ///   if no remote players are registered.
    /// * [`FortressError::InvalidRequestStructured`] with [`InvalidRequestKind::MultipleRemotePlayers`]
    ///   if more than one remote player is registered.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// // Typical 1v1 game: get the opponent's handle
    /// let opponent = session.remote_player_handle_required()?;
    /// let stats = session.network_stats(opponent)?;
    /// println!("Ping to opponent: {}ms", stats.ping);
    /// ```
    ///
    /// [`FortressError::InvalidRequestStructured`]: crate::FortressError::InvalidRequestStructured
    /// [`InvalidRequestKind::NoRemotePlayers`]: crate::InvalidRequestKind::NoRemotePlayers
    /// [`InvalidRequestKind::MultipleRemotePlayers`]: crate::InvalidRequestKind::MultipleRemotePlayers
    #[must_use = "returns the remote player handle which should be used"]
    pub fn remote_player_handle_required(&self) -> Result<PlayerHandle, FortressError> {
        self.player_reg.remote_player_handle_required()
    }

    /// Returns `true` if the given handle refers to a local player.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.all_player_handles() {
    ///     if session.is_local_player(handle) {
    ///         session.add_local_input(handle, get_local_input())?;
    ///     }
    /// }
    /// ```
    #[must_use]
    pub fn is_local_player(&self, handle: PlayerHandle) -> bool {
        self.player_reg.is_local_player(handle)
    }

    /// Returns `true` if the given handle refers to a remote player.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.all_player_handles() {
    ///     if session.is_remote_player(handle) {
    ///         println!("Remote player: {:?}", handle);
    ///     }
    /// }
    /// ```
    #[must_use]
    pub fn is_remote_player(&self, handle: PlayerHandle) -> bool {
        self.player_reg.is_remote_player(handle)
    }

    /// Returns `true` if the given handle refers to a spectator.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.spectator_handles() {
    ///     assert!(session.is_spectator_handle(handle));
    /// }
    /// ```
    #[must_use]
    pub fn is_spectator_handle(&self, handle: PlayerHandle) -> bool {
        self.player_reg.is_spectator_handle(handle)
    }

    /// Returns the player type for the given handle, if registered.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// match session.player_type(handle) {
    ///     Some(PlayerType::Local) => println!("Local player"),
    ///     Some(PlayerType::Remote(addr)) => println!("Remote at {}", addr),
    ///     Some(PlayerType::Spectator(addr)) => println!("Spectator at {}", addr),
    ///     None => println!("Unknown handle"),
    /// }
    /// ```
    #[must_use]
    pub fn player_type(&self, handle: PlayerHandle) -> Option<PlayerType<T::Address>> {
        self.player_reg.player_type(handle)
    }

    /// Returns the number of local players in the session.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// if session.num_local_players() > 1 {
    ///     println!("This is a local co-op session");
    /// }
    /// ```
    #[must_use]
    pub fn num_local_players(&self) -> usize {
        self.player_reg.num_local_players()
    }

    /// Returns the number of remote players in the session (excluding spectators).
    ///
    /// # Examples
    ///
    /// ```ignore
    /// let remote_count = session.num_remote_players();
    /// println!("Connected to {} remote players", remote_count);
    /// ```
    #[must_use]
    pub fn num_remote_players(&self) -> usize {
        self.player_reg.num_remote_players()
    }

    /// Returns an iterator over all registered player handles.
    ///
    /// This is a zero-allocation alternative to [`all_player_handles`].
    /// Handles are returned in sorted order (BTreeMap iteration order).
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.all_player_handles_iter() {
    ///     println!("Player handle: {:?}", handle);
    /// }
    /// ```
    ///
    /// [`all_player_handles`]: Self::all_player_handles
    #[must_use = "iterators are lazy and do nothing unless consumed"]
    pub fn all_player_handles_iter(&self) -> impl Iterator<Item = PlayerHandle> + '_ {
        self.player_reg.all_player_handles_iter()
    }

    /// Returns all registered player handles in sorted order.
    ///
    /// This includes local players, remote players, and spectators.
    /// For a zero-allocation alternative, see [`all_player_handles_iter`].
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.all_player_handles() {
    ///     println!("Player handle: {:?}", handle);
    /// }
    /// ```
    ///
    /// [`all_player_handles_iter`]: Self::all_player_handles_iter
    #[must_use]
    pub fn all_player_handles(&self) -> HandleVec {
        self.player_reg.all_player_handles()
    }

    /// Returns the handles of remote players that have been added.
    ///
    /// For a zero-allocation alternative, see [`remote_player_handles_iter`].
    ///
    /// [`remote_player_handles_iter`]: Self::remote_player_handles_iter
    #[must_use]
    pub fn remote_player_handles(&self) -> HandleVec {
        self.player_reg.remote_player_handles()
    }

    /// Returns an iterator over spectator handles.
    ///
    /// This is a zero-allocation alternative to [`spectator_handles`].
    /// Use this when you only need to iterate once or want to avoid allocation.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.spectator_handles_iter() {
    ///     println!("Spectator: {:?}", handle);
    /// }
    /// ```
    ///
    /// [`spectator_handles`]: Self::spectator_handles
    #[must_use = "iterators are lazy and do nothing unless consumed"]
    pub fn spectator_handles_iter(&self) -> impl Iterator<Item = PlayerHandle> + '_ {
        self.player_reg.spectator_handles_iter()
    }

    /// Returns the handles of spectators that have been added.
    ///
    /// For a zero-allocation alternative, see [`spectator_handles_iter`].
    ///
    /// [`spectator_handles_iter`]: Self::spectator_handles_iter
    #[must_use]
    pub fn spectator_handles(&self) -> HandleVec {
        self.player_reg.spectator_handles()
    }

    /// Returns an iterator over handles associated with a given address.
    ///
    /// This is a zero-allocation alternative to [`handles_by_address`].
    /// Use this when you only need to iterate once or want to avoid allocation.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.handles_by_address_iter(&peer_addr) {
    ///     println!("Handle at {}: {:?}", peer_addr, handle);
    /// }
    /// ```
    ///
    /// [`handles_by_address`]: Self::handles_by_address
    #[must_use = "iterators are lazy and do nothing unless consumed"]
    pub fn handles_by_address_iter<'a>(
        &'a self,
        addr: &'a T::Address,
    ) -> impl Iterator<Item = PlayerHandle> + 'a {
        self.player_reg.handles_by_address_iter(addr)
    }

    /// Returns all handles associated to a certain address.
    ///
    /// For a zero-allocation alternative, see [`handles_by_address_iter`].
    ///
    /// [`handles_by_address_iter`]: Self::handles_by_address_iter
    #[must_use]
    pub fn handles_by_address(&self, addr: &T::Address) -> HandleVec {
        self.player_reg.handles_by_address(addr)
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
    ///   role), raising the delay after the build but before the joining
    ///   slot's first input defeats the builder's zero-delay requirement:
    ///   the joiner's first inputs are stamped above its activation frame,
    ///   the other peers reject them as out-of-sequence at Error severity,
    ///   and the mesh stalls on the slot until the regular disconnect/kick
    ///   machinery removes it — loud and recoverable, but never what you
    ///   want. (Once the slot's real inputs flow, later increases take the
    ///   ordinary gap-fill path above like any other session.) Do not raise
    ///   the delay on a session whose join is still in flight.
    ///
    /// # Errors
    /// - Returns [`FortressError`] if `player_handle` is not a registered
    ///   local player.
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

    /// Installs the session's configured violation observer (if any) as the
    /// current thread's scoped observer for the duration of a public entry
    /// point, so every `report_violation!` emitted beneath it routes to the
    /// per-session observer. Returns `None` (a no-op — violations fall back to
    /// the default `TracingObserver`) when no observer was configured.
    ///
    /// Hold the returned guard in a local (`let _scope = …;`) for the whole
    /// method body. Nested entry points (e.g. `advance_frame` calling
    /// `poll_remote_clients`) push the same observer twice and pop in LIFO
    /// order, which is harmless.
    #[inline]
    #[must_use]
    fn scoped_violation_observer(&self) -> Option<crate::telemetry::ScopedObserverGuard> {
        self.violation_observer
            .as_ref()
            .map(|observer| crate::telemetry::push_violation_observer(Arc::clone(observer)))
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

    /// Returns `true` if a remote endpoint counts toward mesh-wide verification.
    ///
    /// A remote is connected for this purpose when it is not a reserved
    /// (hot-join) endpoint and at least one handle it owns is still marked
    /// connected in `local_connect_status`. This matches the notion of
    /// "connected" used by the session's disconnect/sync machinery.
    fn remote_is_connected(&self, remote: &UdpProtocol<T>) -> bool {
        #[cfg(feature = "hot-join")]
        if self.hot_join.endpoint_is_reserved(remote) {
            return false;
        }
        remote.handles().iter().any(|handle| {
            self.local_connect_status
                .get(handle.as_usize())
                .is_none_or(|status| !status.disconnected)
        })
    }

    /// Returns detailed synchronization information for all remote peers.
    ///
    /// This method provides a comprehensive view of the synchronization status
    /// with all connected remote players. Useful for debugging and diagnostics.
    ///
    /// # Returns
    ///
    /// A vector of tuples containing `(PlayerHandle, SyncHealth)` for each
    /// remote player. The vector is empty if there are no remote players.
    #[must_use]
    pub fn all_sync_health(&self) -> Vec<(PlayerHandle, SyncHealth)> {
        self.player_reg
            .remote_player_handles()
            .into_iter()
            .filter_map(|handle| self.sync_health(handle).map(|health| (handle, health)))
            .collect()
    }

    /// Apply graceful-drop event emission to every non-spectator handle in
    /// `handles` belonging to the endpoint at `addr`: freeze each handle's
    /// input queue and enqueue a [`FortressEvent::PeerDropped`] for it.
    ///
    /// Returns `Err` on the first [`SyncLayer::freeze_player`] failure (an
    /// internal-invariant violation, since handles in an endpoint are
    /// validated at session creation). On error, any handles successfully
    /// frozen up to that point remain frozen and their `PeerDropped` events
    /// remain enqueued — this keeps back-compat with the legacy event stream,
    /// but callers should surface the error so applications know the
    /// graceful-drop contract was partially broken.
    ///
    /// The address-level [`FortressEvent::Disconnected`] is **not** emitted by
    /// this helper; the caller is responsible for emitting it. This lets
    /// callers always emit `Disconnected` for legacy back-compat even when
    /// graceful-drop emission errors.
    ///
    /// Spectator handles in `handles` are skipped (they have no input queue
    /// to freeze and never receive `PeerDropped`).
    ///
    /// `freeze_frames` maps each dropped handle to its **agreed freeze frame**
    /// `F` — the global minimum across all peers of that slot's received frame.
    /// The caller must capture these frames *before* `disconnect_player_at_frames`
    /// overwrites `local_connect_status[handle].last_frame`. Each frame is passed
    /// through to [`SyncLayer::freeze_player`], which rolls the dropped slot's
    /// `last_confirmed_input` back to the value at `F`. Because every survivor
    /// computes the same global-min `F`, all survivors freeze the slot at the
    /// identical value — closing (for the common case) the under-loss desync where
    /// survivors otherwise freeze at their own (differing) last-received value. The
    /// frozen value is kept converged as `F` is mined down by the re-roll in
    /// `disconnect_player_at_frames`; a staggered-detection discard-before-convergence
    /// residual remains (see `CHANGELOG.md` / the N0 design notes). A handle
    /// missing from the map (or mapped to [`Frame::NULL`]) freezes without rolling
    /// back (fail-safe — the `freeze_at` rollback on [`InputQueue`] is a no-op).
    ///
    /// [`InputQueue`]: crate::__internal::InputQueue
    fn emit_peer_dropped_for_endpoint(
        &mut self,
        addr: &T::Address,
        handles: &[PlayerHandle],
        freeze_frames: &BTreeMap<PlayerHandle, Frame>,
    ) -> Result<(), FortressError> {
        for &handle in handles {
            if !handle.is_valid_player_for(self.num_players) {
                // Spectator handle (or otherwise out-of-range): no input queue
                // to freeze and no PeerDropped event for this handle.
                continue;
            }
            let freeze_frame = freeze_frames.get(&handle).copied().unwrap_or(Frame::NULL);
            self.sync_layer.freeze_player(handle, freeze_frame)?;
            self.enqueue_event(FortressEvent::PeerDropped {
                handle,
                addr: addr.clone(),
            });
        }
        Ok(())
    }

    /// Computes the per-handle **agreed freeze frame** `F` for each handle being
    /// dropped, used to roll each dropped slot's frozen value back to a value
    /// every survivor shares.
    ///
    /// For each handle the frame is
    /// `last_frame_overrides.get(handle).unwrap_or(local_connect_status[handle].last_frame)`
    /// — the same global-minimum frame `remote_disconnect_snapshot` mins into the
    /// session-wide `earliest_last_frame`. This MUST be read before
    /// `disconnect_player_at_frames` overwrites
    /// `local_connect_status[handle].last_frame`.
    fn agreed_freeze_frames(
        &self,
        handles: &[PlayerHandle],
        last_frame_overrides: Option<&BTreeMap<PlayerHandle, Frame>>,
    ) -> BTreeMap<PlayerHandle, Frame> {
        let mut frames = BTreeMap::new();
        for &handle in handles {
            if !handle.is_valid_player_for(self.num_players) {
                continue;
            }
            let local_last_frame = self
                .local_connect_status
                .get(handle.as_usize())
                .map_or(Frame::NULL, |status| status.last_frame);
            let freeze_frame = last_frame_overrides
                .and_then(|overrides| overrides.get(&handle).copied())
                .unwrap_or(local_last_frame);
            frames.insert(handle, freeze_frame);
        }
        frames
    }

    fn remote_disconnect_snapshot(
        &self,
        player_handle: PlayerHandle,
        last_frame_overrides: Option<&BTreeMap<PlayerHandle, Frame>>,
    ) -> Result<(T::Address, Vec<PlayerHandle>, Frame), FortressError> {
        let addr = match self.player_reg.handles.get(&player_handle) {
            Some(PlayerType::Remote(addr)) => addr.clone(),
            Some(PlayerType::Local) => {
                return Err(InvalidRequestKind::DisconnectLocalPlayer {
                    handle: player_handle,
                }
                .into());
            },
            Some(PlayerType::Spectator(_)) | None => {
                return Err(InvalidRequestKind::DisconnectInvalidHandle {
                    handle: player_handle,
                }
                .into());
            },
        };
        let endpoint =
            self.player_reg
                .remotes
                .get(&addr)
                .ok_or(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::EndpointNotFoundForRemote { player_handle },
                })?;
        let mut handles: Vec<PlayerHandle> = endpoint.handles().iter().copied().collect();
        if handles.is_empty() {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "Remote endpoint at {:?} had no handles during disconnect; using requested handle {}",
                addr,
                player_handle
            );
            handles.push(player_handle);
        }

        let mut earliest_last_frame = Frame::new(i32::MAX);
        for &handle in &handles {
            let status = self.local_connect_status.get(handle.as_usize()).ok_or(
                FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::DisconnectStatusNotFound {
                        player_handle: handle,
                    },
                },
            )?;
            let last_frame = last_frame_overrides
                .and_then(|overrides| overrides.get(&handle).copied())
                .unwrap_or(status.last_frame);
            earliest_last_frame = std::cmp::min(earliest_last_frame, last_frame);
        }

        if earliest_last_frame.as_i32() == i32::MAX {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "Remote endpoint at {:?} had no valid handle statuses during disconnect; using NULL frame",
                addr
            );
            earliest_last_frame = Frame::NULL;
        }

        Ok((addr, handles, earliest_last_frame))
    }

    fn validate_graceful_drop_handles(
        &self,
        handles: &[PlayerHandle],
    ) -> Result<(), FortressError> {
        for &handle in handles {
            if !handle.is_valid_player_for(self.num_players) {
                continue;
            }
            self.sync_layer.validate_freeze_player(handle)?;
        }
        Ok(())
    }

    /// Force the session into a non-advancing state after an internal error
    /// prevented a disconnect observation from being applied.
    ///
    /// When the network layer reports a remote peer drop (either via a direct
    /// `Event::Disconnected` from the endpoint or via cross-peer propagation in
    /// [`Self::update_player_disconnects`]) and the bookkeeping needed to apply
    /// it fails partway, leaving the session in `SessionState::Running` would
    /// allow `advance_frame()` to continue producing inputs as if every peer
    /// were still healthy. That is the worst possible outcome: the simulation
    /// silently desyncs without surfacing the disconnect to the caller.
    ///
    /// Fail-closed semantics are durable: transition to
    /// `SessionState::Synchronizing`, latch the earliest safe public
    /// confirmation ceiling, and make `check_initial_sync` refuse to resurrect
    /// the session from endpoints' latched synchronization state. Recovery
    /// requires rebuilding the session. Repeated calls only tighten the
    /// ceiling.
    ///
    /// Callers are responsible for emitting their own `report_violation!` with
    /// the contextual details that triggered the fail-closed; this helper only
    /// mutates state so it can be called from any error branch without forcing
    /// each call site to construct a synthetic `FortressError`.
    fn enter_fail_closed_disconnect_state_at(&mut self, confirmed_ceiling: Frame) {
        self.halt_confirmed_ceiling = Some(
            self.halt_confirmed_ceiling
                .map_or(confirmed_ceiling, |existing| {
                    std::cmp::min(existing, confirmed_ceiling)
                }),
        );
        if self.state != SessionState::Synchronizing {
            self.state = SessionState::Synchronizing;
        }
    }

    fn disconnect_player_with_policy(
        &mut self,
        player_handle: PlayerHandle,
        last_frame_overrides: Option<&BTreeMap<PlayerHandle, Frame>>,
        behavior: DisconnectBehavior,
        event_policy: DisconnectEventPolicy,
        graceful_failure_policy: GracefulDropFailurePolicy,
        notification: RemoteDisconnectNotification,
    ) -> Result<(), FortressError> {
        self.disconnect_player_with_policy_tracked(
            player_handle,
            last_frame_overrides,
            behavior,
            event_policy,
            graceful_failure_policy,
            notification,
        )
        .0
    }

    /// Applies a disconnect and reports whether this call emitted its terminal
    /// `Disconnected` event, even when graceful-drop cleanup returns an error.
    fn disconnect_player_with_policy_tracked(
        &mut self,
        player_handle: PlayerHandle,
        last_frame_overrides: Option<&BTreeMap<PlayerHandle, Frame>>,
        behavior: DisconnectBehavior,
        event_policy: DisconnectEventPolicy,
        graceful_failure_policy: GracefulDropFailurePolicy,
        notification: RemoteDisconnectNotification,
    ) -> (Result<(), FortressError>, bool) {
        let (addr, handles, earliest_last_frame) =
            match self.remote_disconnect_snapshot(player_handle, last_frame_overrides) {
                Ok(snapshot) => snapshot,
                Err(error) => return (Err(error), false),
            };
        let confirmed_before_disconnect = self.confirmed_frame();

        let mut graceful_drop_error = None;
        if behavior == DisconnectBehavior::ContinueWithout
            && event_policy == DisconnectEventPolicy::Emit
        {
            // Capture the per-handle agreed freeze frame BEFORE
            // `disconnect_player_at_frames` overwrites
            // `local_connect_status[handle].last_frame`. The agreed frame is the
            // same global-min value `update_player_disconnects` passes in via
            // `last_frame_overrides` (falling back to the locally received
            // `last_frame`). Threading these into the freeze makes every survivor
            // roll the dropped slot back to the identical value at `F`.
            let freeze_frames = self.agreed_freeze_frames(&handles, last_frame_overrides);
            match self.validate_graceful_drop_handles(&handles) {
                Ok(()) => {
                    if let Err(e) =
                        self.emit_peer_dropped_for_endpoint(&addr, &handles, &freeze_frames)
                    {
                        graceful_drop_error = Some(e);
                    }
                },
                Err(e) => graceful_drop_error = Some(e),
            }
        }

        if graceful_drop_error.is_some()
            && graceful_failure_policy == GracefulDropFailurePolicy::Abort
        {
            if let Some(e) = graceful_drop_error {
                return (Err(e), false);
            }
        }

        // Only an explicit public API request tells the live remote that this
        // endpoint is closing. Timeout, propagated-gossip, and re-adjust paths
        // are local verdicts about the remote and must stay silent: reflecting a
        // Goodbye there would cause reciprocal/cascaded drops in an N-peer mesh.
        // Reason 0 is the v1 "user requested" reason; receivers intentionally
        // treat unknown future reason values as the same idempotent closure.
        if notification == RemoteDisconnectNotification::UserRequested {
            let Some(endpoint) = self.player_reg.remotes.get_mut(&addr) else {
                let error = FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::EndpointNotFoundForRemote { player_handle },
                };
                return (Err(error), false);
            };
            endpoint.send_goodbye_now(&mut self.socket, 0);
        }

        self.disconnect_player_at_frames(player_handle, earliest_last_frame, last_frame_overrides);

        // Hot-join: a *cleanly* gracefully-dropped slot is documented to be
        // re-joinable (see `SessionBuilder::with_hot_join`). The steps above left
        // the slot in a dropped state — queue frozen, status disconnected, and its
        // endpoint `Disconnected` (a terminal protocol state with no reconnect
        // edge). Re-arm the endpoint and re-reserve its handle(s) so the slot
        // returns to the exact shape a build-time `add_reserved_player` slot has,
        // and the existing reserved-slot serve machinery handles a returning
        // joiner with no new netcode. Strictly gated to the clean graceful path so
        // a `Halt` disconnect, a suppressed legacy `disconnect_player`, a failed
        // graceful drop, or a session that does not serve hot-joins is untouched.
        #[cfg(feature = "hot-join")]
        if behavior == DisconnectBehavior::ContinueWithout
            && event_policy == DisconnectEventPolicy::Emit
            && graceful_drop_error.is_none()
            && self.hot_join.accept_hot_join
        {
            self.rearm_dropped_slot_for_rejoin(&addr, &handles);
        }

        if behavior == DisconnectBehavior::Halt || graceful_drop_error.is_some() {
            self.enter_fail_closed_disconnect_state_at(confirmed_before_disconnect);
        }

        let disconnected_emitted = event_policy == DisconnectEventPolicy::Emit;
        if disconnected_emitted {
            self.enqueue_event(FortressEvent::Disconnected { addr });
        }

        if let Some(e) = graceful_drop_error {
            return (Err(e), disconnected_emitted);
        }

        (Ok(()), disconnected_emitted)
    }

    /// Re-arms a cleanly gracefully-dropped slot so a returning peer can hot-join
    /// it, restoring the exact state a build-time reserved slot has.
    ///
    /// The caller ([`disconnect_player_with_policy`](Self::disconnect_player_with_policy))
    /// has already frozen the input queue and marked the connection status
    /// disconnected — the two invariants a reserved slot shares with a dropped one.
    /// This restores the remaining two: a re-synchronizable endpoint (the protocol
    /// has no reconnect edge, so the endpoint is rebuilt via
    /// [`UdpProtocol::rearm_for_rejoin`]) and `reserved_slots` membership for every
    /// non-spectator handle the endpoint owns. After this the slot is
    /// indistinguishable from one created by
    /// [`add_reserved_player`](crate::SessionBuilder::add_reserved_player), so the
    /// existing host serve path ([`poll_hot_join_host`](Self::poll_hot_join_host))
    /// fills it on rejoin with no special-casing.
    ///
    /// If the endpoint cannot be re-armed (a should-never-happen reconstruction
    /// failure) the slot is left dropped and **not** re-reserved: a reserved handle
    /// backed by a dead endpoint could never be served yet would wrongly suppress
    /// its disconnect/sync-timeout events.
    #[cfg(feature = "hot-join")]
    fn rearm_dropped_slot_for_rejoin(&mut self, addr: &T::Address, handles: &[PlayerHandle]) {
        let Some(endpoint) = self.player_reg.remotes.get_mut(addr) else {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "Cannot re-arm dropped slot for rejoin: no remote endpoint at {:?}",
                addr
            );
            return;
        };
        if let Err(e) = endpoint.rearm_for_rejoin() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "Failed to re-arm dropped slot endpoint at {:?} for rejoin; leaving slot dropped (not re-reserved): {}",
                addr,
                e
            );
            return;
        }
        // Re-reserve every non-spectator handle the endpoint owns. `endpoint_is_reserved`
        // requires ALL of an endpoint's handles to be reserved, so a multi-handle
        // (couch co-op) endpoint must have each handle re-added or it would not be
        // treated as reserved. Spectator/out-of-range handles carry no reserved-slot
        // semantics and are skipped.
        for &handle in handles {
            if handle.is_valid_player_for(self.num_players) {
                self.hot_join.reserved_slots.insert(handle);
                // A re-armed endpoint implies the peer's protocol era is gone and
                // the next attempt comes from a fresh session, so it starts with a
                // clean retry budget rather than inheriting timed-out-attempt
                // backoff.
                self.hot_join.clear_serve_retry(handle);
            }
        }
    }

    fn disconnect_player_at_frame(&mut self, player_handle: PlayerHandle, last_frame: Frame) {
        self.disconnect_player_at_frames(player_handle, last_frame, None);
    }

    /// Sets a `local_connect_status` slot's disconnect flag, bumping its
    /// [`ConnectionStatus::epoch`] generation on a `connected <-> disconnected`
    /// TRANSITION (a drop or a reactivation). A same-state update — e.g.
    /// converging a freeze frame DOWN while the slot is already disconnected, or
    /// re-asserting a connected slot — leaves the epoch untouched.
    ///
    /// The generation is the per-slot drop/reactivation counter the spectator
    /// session orders this host's forwarded connect-status reports by, to
    /// discriminate drop cycles (closing the host->spectator reactivation
    /// fail-open corners). The player-mesh confirmed/freeze folds ignore the
    /// epoch entirely, so arming it is behavior-neutral for player sessions —
    /// only the spectator consumes it. Wraps at [`u16::MAX`] (a single slot
    /// toggling 65535 times in one session is unreachable in practice).
    ///
    /// Associated (not a `&mut self` method) so callers may invoke it on a
    /// `status` reborrowed from `self.local_connect_status` without a second
    /// `self` borrow.
    fn arm_status_epoch(status: &mut ConnectionStatus, disconnected: bool) {
        if status.disconnected != disconnected {
            status.epoch = status.epoch.wrapping_add(1);
        }
        status.disconnected = disconnected;
    }

    fn disconnect_player_at_frames(
        &mut self,
        player_handle: PlayerHandle,
        earliest_last_frame: Frame,
        last_frame_overrides: Option<&BTreeMap<PlayerHandle, Frame>>,
    ) {
        // Capture before endpoint/status/frozen-input mutation. Disconnect
        // folds can remove or lower terms in confirmed_frame(), so recomputing
        // the ceiling in a later fail-closed branch can expose speculative
        // post-mutation history as confirmed.
        #[cfg(feature = "hot-join")]
        let confirmed_before_disconnect = self.confirmed_frame();
        // N-peer joiner snapshot baseline (chunk N5, S34 R2 MINOR-B): a
        // committed N-peer joiner's entire history starts at the applied
        // snapshot frame `S` — the snapshot bytes are its oldest state, its
        // rings hold nothing below `S`, and frames `<= S` were never
        // simulated locally. A disconnect fold converging a slot's freeze
        // STRICTLY below `S` is therefore structurally impossible to comply
        // with: the frozen-value re-roll (`set_frozen_value_at`) has no ring
        // entry to re-roll to (survivors re-roll to the slot's real input at
        // the converged frame — a value the joiner cannot produce), and the
        // forced re-simulation from `converged + 1 <= S` targets frames with
        // no saved state (observed pre-fix: a permanent
        // `WrongSavedFrame { saved_frame: NULL }` error loop from every
        // subsequent `advance_frame`, session stuck `Running`). A baseline
        // CLAMP was rejected: a genuine below-`S` lowering (the N>=5
        // fold-pruning relay; the S32 stale-echo class) rewrites the
        // survivors' confirmed streams for `(converged, S]` with the
        // re-rolled value, so the joiner's baked state@`S` is invalidated
        // either way and a clamp would diverge silently — strictly worse.
        // The sound outcome is the conventional fail-closed disconnect
        // surface (the same one every unappliable disconnect observation
        // uses): leave `Running`, surface `NotSynchronized`, let the app
        // tear down and rejoin with a fresh session.
        #[cfg(feature = "hot-join")]
        let npeer_joiner_baseline: Frame = self
            .hot_join
            .joiner
            .as_ref()
            .filter(|joiner| joiner.npeer)
            .and_then(|joiner| joiner.applied_frame)
            .unwrap_or(Frame::NULL);
        #[cfg(feature = "hot-join")]
        let mut npeer_baseline_violation: Option<(PlayerHandle, Frame)> = None;

        // disconnect the remote player
        let Some(player_type) = self.player_reg.handles.get(&player_handle) else {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "Invalid player handle {} in disconnect_player_at_frame - ignoring",
                player_handle
            );
            return;
        };

        match player_type {
            PlayerType::Remote(addr) => {
                let Some(endpoint) = self.player_reg.remotes.get_mut(addr) else {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::InternalError,
                        "No endpoint found for remote address in disconnect_player_at_frame - ignoring"
                    );
                    return;
                };

                // Collect the affected handles first so the per-handle status
                // mutation below does not hold a borrow of `endpoint` across the
                // `self.sync_layer` borrow needed for the frozen-value re-roll.
                let affected_handles: Vec<PlayerHandle> =
                    endpoint.handles().iter().copied().collect();
                endpoint.disconnect_remote();

                // mark the affected players as disconnected
                for &handle in &affected_handles {
                    // Set/lower the agreed frame, then capture the resulting
                    // `status.last_frame` and END the `&mut status` borrow before
                    // touching `self.sync_layer`.
                    let converged_last_frame = {
                        let Some(status) = self.local_connect_status.get_mut(handle.as_usize())
                        else {
                            report_violation!(
                                ViolationSeverity::Warning,
                                ViolationKind::InternalError,
                                "Invalid player handle {} when marking as disconnected - skipping",
                                handle
                            );
                            continue;
                        };
                        let existing_last_frame = status.last_frame;
                        let handle_last_frame = last_frame_overrides
                            .and_then(|overrides| overrides.get(&handle).copied())
                            .unwrap_or(existing_last_frame);
                        if status.disconnected {
                            status.last_frame = std::cmp::min(status.last_frame, handle_last_frame);
                        } else {
                            status.last_frame = handle_last_frame;
                        }
                        Self::arm_status_epoch(status, true);
                        status.last_frame
                    };

                    // Convergence chokepoint. `status.last_frame` has just been
                    // set (initial drop) or mined DOWN (re-adjust) to the
                    // global-min agreed freeze frame `F`. Re-roll the dropped
                    // slot's frozen value to the dropped peer's input confirmed
                    // at this `F`. This runs on EVERY path — Emit first-freeze,
                    // Suppress re-adjust, and `remove_player` — so a survivor
                    // that initially froze "high" (at its own locally-received
                    // frame on the direct-detection path) is corrected down to
                    // the same value every survivor shares once `F` converges.
                    // `set_frozen_value_at` is a no-op if the queue is not frozen
                    // and fail-safe if `F` is NULL or evicted, so calling it
                    // unconditionally here is safe.
                    self.sync_layer
                        .set_frozen_value_at(handle, converged_last_frame);

                    // Record the slot's converged freeze boundary for the
                    // checksum basis. `last_frame + 1` is the first frame whose
                    // confirmed input repeats the frozen value; a later lower
                    // convergence replaces this slot's term instead of adding a
                    // second one (#562).
                    let freeze_floor = safe_frame_add!(
                        converged_last_frame,
                        1,
                        "P2PSession::disconnect_player_at_frames checksum basis"
                    );
                    self.checksum_basis.record_freeze(handle, freeze_floor);

                    // N-peer joiner baseline guard (see the function-top
                    // comment): a converged freeze strictly below the
                    // applied snapshot frame is impossible to comply with —
                    // record it (the fail-closed transition happens at the
                    // end of this method, after `check_initial_sync`, so the
                    // sync check cannot immediately flip the state back).
                    #[cfg(feature = "hot-join")]
                    if !npeer_joiner_baseline.is_null()
                        && converged_last_frame < npeer_joiner_baseline
                        && npeer_baseline_violation.is_none()
                    {
                        npeer_baseline_violation = Some((handle, converged_last_frame));
                    }
                }

                // The baseline-violation arm (N-peer joiner; see above) must
                // NOT arm the re-simulation: its target is below the only
                // saved history and would otherwise poison every later
                // rollback attempt. The fail-closed transition below owns
                // the outcome instead.
                #[cfg(feature = "hot-join")]
                let arm_resimulation = npeer_baseline_violation.is_none();
                #[cfg(not(feature = "hot-join"))]
                let arm_resimulation = true;
                if arm_resimulation && self.sync_layer.current_frame() > earliest_last_frame {
                    // remember to adjust simulation to account for the fact that the player disconnected a few frames ago,
                    // resimulating with correct disconnect flags (to account for user having some AI kick in).
                    let disconnect_frame = safe_frame_add!(
                        earliest_last_frame,
                        1,
                        "P2PSession::disconnect_player_at_frame"
                    );
                    self.disconnect_frame = if self.disconnect_frame.is_null() {
                        disconnect_frame
                    } else {
                        std::cmp::min(self.disconnect_frame, disconnect_frame)
                    };

                    // F11: the freeze re-roll above (`set_frozen_value_at`)
                    // retroactively changed the dropped slot's confirmed input at
                    // every frame >= disconnect_frame (= F+1), so any checksum we
                    // already stored — and may already have sent — for those frames
                    // is now stale. Drop the stale local entries so a survivor's
                    // correct post-convergence checksum is not compared against our
                    // pre-convergence value, which would fire a false-positive
                    // DesyncDetected even though both peers' converged state is
                    // byte-identical. The entry at F itself is unchanged (the slot
                    // is frozen AT F, equal to its real input at F) and is
                    // intentionally kept (F < F+1). Uses the LOCAL `disconnect_frame`
                    // (= earliest_last_frame + 1) for THIS drop, not the
                    // min-across-drops `self.disconnect_frame`, to avoid
                    // over-removing on a later, lower-framed drop. With
                    // DesyncDetection::Off the map is empty, so this is a no-op.
                    self.local_checksum_history
                        .retain(|&frame, _| frame < disconnect_frame);
                    self.invalidate_checksum_mismatch_from(disconnect_frame);

                    // Round-5 Finding 1 (coordinator sibling) backstop: this
                    // rewrite invalidates an already-captured N-peer snapshot
                    // at or above `disconnect_frame` — abort that serve
                    // fail-closed (see the helper for the discrimination
                    // argument and why the serve-poll's owed check dominates
                    // this in every derived ordering).
                    #[cfg(feature = "hot-join")]
                    self.abort_npeer_serve_if_snapshot_invalidated(disconnect_frame);
                }
            },
            PlayerType::Spectator(addr) => {
                let Some(endpoint) = self.player_reg.spectators.get_mut(addr) else {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::InternalError,
                        "No endpoint found for spectator address in disconnect_player_at_frame - ignoring"
                    );
                    return;
                };
                endpoint.disconnect_remote();
            },
            PlayerType::Local => (),
        }

        // check if all remotes are synchronized now
        self.check_initial_sync();

        // N-peer joiner baseline violation (see the function-top comment):
        // fail closed AND tear down terminally (fix round 1, MAJOR-2). The
        // bare `Synchronizing` transition is NOT durable on its own:
        // `is_synchronized()` latches true for every endpoint that ever
        // completed its handshake (`Running | Disconnected | Shutdown`), so
        // the next disconnect-path event's `check_initial_sync` would
        // silently flip the poisoned session straight back to `Running` —
        // and the half-applied fold (status table lowered below `S`,
        // re-roll no-op'd, re-simulation never armed) would advance as the
        // exact silent divergence this guard exists to stop. The teardown's
        // `torn_down` latch is what makes the fail-closed durable
        // (`check_initial_sync` refuses the flip while latched), the
        // endpoints go dark so the mesh's death machinery recovers this
        // slot boundedly, and the app observes the conventional
        // endpoint-`Disconnected` cue to rebuild with a fresh session.
        #[cfg(feature = "hot-join")]
        if let Some((violating_handle, converged)) = npeer_baseline_violation {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "N-peer hot-join joiner cannot comply with the mesh's disconnect fold for slot {}: the converged freeze frame {} sits strictly below the joiner's snapshot baseline {} (no history below the baseline exists to re-roll or re-simulate); failing closed and tearing down — rejoin with a fresh session",
                violating_handle,
                converged,
                npeer_joiner_baseline
            );
            self.enter_fail_closed_disconnect_state_at(confirmed_before_disconnect);
            self.teardown_npeer_joiner_terminal();
        }
    }

    /// Change the session state to [`SessionState::Running`] if all UDP endpoints are synchronized.
    ///
    /// `is_synchronized()` is LATCHED (an endpoint that ever completed its
    /// handshake keeps reporting `true` through `Disconnected`/`Shutdown`),
    /// so on an established session this flips `Synchronizing -> Running`
    /// right back on the next call — callers for whom resuming is UNSOUND
    /// rather than merely premature must latch separately (the N-peer
    /// joiner terminal teardown below).
    fn check_initial_sync(&mut self) {
        // if we are not synchronizing, we don't need to do anything
        if self.state != SessionState::Synchronizing {
            return;
        }

        // Endpoint synchronization is latched through Disconnected/Shutdown.
        // A player-disconnect Halt is terminal for this session, so it cannot
        // use that stale handshake fact to resurrect the frozen timeline.
        if self.halt_confirmed_ceiling.is_some() {
            return;
        }

        // Terminal joiner teardown latch (chunk N5 fix round 1, MAJOR-2): a
        // torn-down N-peer joiner must never resume `Running`. Every
        // endpoint of a committed joiner reports `is_synchronized()`
        // forever (latched — Disconnected/Shutdown included), so without
        // this check the next disconnect-path event (every such path calls
        // back into here) would silently resume the poisoned timeline the
        // baseline-violation guard just halted.
        #[cfg(feature = "hot-join")]
        if self
            .hot_join
            .joiner
            .as_ref()
            .is_some_and(|joiner| joiner.torn_down)
        {
            return;
        }

        // if any endpoint is not synchronized, we continue synchronizing
        for endpoint in self.player_reg.remotes.values_mut() {
            // A reserved-but-not-yet-joined endpoint must not block the host's
            // transition to Running: the slot is frozen/disconnected and the
            // host runs solo until a peer hot-joins. Skip such endpoints here.
            #[cfg(feature = "hot-join")]
            if self.hot_join.endpoint_is_reserved(endpoint) {
                continue;
            }
            if !endpoint.is_synchronized() {
                return;
            }
        }
        for endpoint in self.player_reg.spectators.values_mut() {
            if !endpoint.is_synchronized() {
                return;
            }
        }

        // everyone is synchronized, so we can change state and accept input
        self.state = SessionState::Running;
        // Defensive hot-join metrics coverage. Durable fail-closed joiners are
        // rejected above and the reachable joiner transitions record at their
        // snapshot-apply sites. Keep this idempotent call so a future valid
        // synchronization path cannot leave a Running joiner's metrics partial;
        // it remains a no-op for ordinary sessions.
        #[cfg(feature = "hot-join")]
        self.record_hot_join_activation();
    }

    /// Roll back to `min_confirmed` frame and resimulate the game with most up-to-date input data.
    ///
    /// # Errors
    /// Returns `FortressError::InvalidFrame` if the frame to load is invalid.
    fn adjust_gamestate(
        &mut self,
        first_incorrect: Frame,
        min_confirmed: Frame,
        requests: &mut RequestVec<T>,
    ) -> Result<(), FortressError> {
        let current_frame = self.sync_layer.current_frame();
        // Floor of the live prediction window; computed up front because the
        // sparse earlier-checkpoint search below is bounded by it.
        let window_floor = safe_frame_sub!(
            current_frame,
            self.max_prediction as i32,
            "adjust_gamestate"
        )
        .max(Frame::new(0));

        // determine the frame to load
        let frame_to_load = if self.save_mode == SaveMode::Sparse {
            // With sparse saving we normally roll back to the sole tracked saved
            // state. But when a gossip-lowered disconnect frame drives
            // `first_incorrect` BELOW `last_saved_frame`, that single saved state
            // is CONTAMINATED: it embeds the dropped peer's pre-convergence
            // (predicted/high-frame) inputs for the `[first_incorrect,
            // last_saved_frame)` window, so re-simulating forward from it would
            // keep this survivor's confirmed history out of sync with peers that
            // re-simulated those frames with the dropped slot frozen at the
            // agreed frame `F` (audit finding F7). Loading the contaminated state
            // cannot fix its own embedded history. The circular buffer, however,
            // usually still holds an EARLIER sparse checkpoint taken at or below
            // `first_incorrect` (sparse saves at confirmed frames roughly every
            // `max_prediction` frames, and the previous one commonly lands at the
            // freeze frame, where the dropped slot's value is identical on every
            // survivor). Prefer that earlier checkpoint so re-simulation restarts
            // from an uncontaminated base and converges. If no such state is
            // buffered, fall back to `last_saved_frame` (the gap is then a genuine
            // unrecoverable residual, still flagged below).
            let last_saved = self.sync_layer.last_saved_frame();
            if last_saved > first_incorrect {
                let earlier = self
                    .sync_layer
                    .newest_saved_frame_in_range(window_floor, first_incorrect);
                if earlier.is_null() {
                    last_saved
                } else {
                    self.record_sometimes_state(SOMETIMES_SPARSE_EARLIER_CHECKPOINT_SELECTED);
                    earlier
                }
            } else {
                last_saved
            }
        } else {
            // otherwise, we will rollback to first_incorrect
            first_incorrect
        };

        // we should always load a frame that is before or exactly the first incorrect frame.
        // This check runs on the UN-clamped `frame_to_load` (sparse mode's resolved load frame,
        // or `first_incorrect` otherwise) so it still catches the genuine sparse-mode case where
        // no buffered saved state at or below the first incorrect frame remains, leaving the gap
        // unrecoverable.
        if frame_to_load > first_incorrect {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "frame_to_load {} > first_incorrect {} - this indicates a bug",
                frame_to_load,
                first_incorrect
            );
        }

        // Clamp the rollback target UP to the prediction-window floor `current_frame -
        // max_prediction` (floored at 0). In `EveryFrame` save mode this equals the oldest saved
        // frame, because saves are contiguous, so `load_frame` is guaranteed to find a valid saved
        // state at this frame. `load_frame` rejects anything older than this floor with
        // `OutsidePredictionWindow`, so without this clamp a disconnect frame gossiped DOWN below
        // the live window (a survivor that advanced far ahead while a peer's drop converged to a
        // much older global-min `F`) would make `load_frame` error every frame and, because
        // `disconnect_frame` is cleared only AFTER a successful `adjust_gamestate`, permanently
        // stall `advance_frame`. Clamping keeps the session live and re-simulates as many in-window
        // frames as possible with the corrected disconnect flags; frames below the floor are
        // unrecoverable (the documented discard-before-convergence residual). For any in-window
        // target this `.max(..)` is a no-op, so the normal prediction-miss rollback path is
        // unchanged. (`window_floor` is computed once at the top of this function.) At or below the
        // floor the target may also be older than the oldest frame every live input queue still
        // retains, because confirmation discards through `confirmed - 1`; see below.
        let retained_floor = self
            .sync_layer
            .oldest_servable_input_frame(&self.local_connect_status);
        let mut load_target = frame_to_load.max(window_floor);
        // Normal confirmation discards through `confirmed - 1`, which can sit
        // above `window_floor`. Starting a re-simulation below the oldest frame
        // every live input queue still retains would fail
        // `SynchronizedInputsFailed`, leave `disconnect_frame` armed, and wedge
        // every later advance. Raise the target whenever it is below that
        // retained floor — not only when the prediction-window clamp fired: a
        // gossip-lowered disconnect target can be strictly inside the window
        // and still below the discard edge. `Frame::NULL` is below every
        // non-negative target, so the `max` also encodes the "no retained
        // input" no-op without a separate null check.
        let raised_to_retained_floor = load_target < retained_floor;
        load_target = load_target.max(retained_floor);
        if frame_to_load <= window_floor || raised_to_retained_floor {
            // Sparse save mode may not have a checkpoint at that exact frame;
            // advance to the first loadable one so the rollback still completes.
            // With no state at the raised floor the intervening frames cannot be
            // corrected from any available checkpoint (the same bounded residual
            // the below-window clamp reports). If no in-window checkpoint exists,
            // leave the original target so `load_frame` fails closed instead of
            // silently skipping the rollback and clearing `disconnect_frame`.
            let loadable = (load_target.as_i32()..current_frame.as_i32())
                .find(|&frame| {
                    self.sync_layer
                        .saved_state_by_frame(Frame::new(frame))
                        .is_some()
                })
                .map(Frame::new);
            if let Some(frame) = loadable {
                load_target = frame;
            }
        }
        if load_target > first_incorrect {
            // Legitimate: re-simulation starts later than the requested correction
            // frame because that frame (or its inputs) is no longer available. This
            // is the discard-before-convergence residual, NOT the genuine sparse bug
            // the Error above guards — log at Warning so it is not mistaken for a real
            // defect. Fires once per lowering event, not per frame: the disconnect
            // frame is cleared after this adjust (and `reset_prediction` runs below),
            // so we are not re-entered for the same lowered target.
            if frame_to_load <= window_floor {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::FrameSync,
                    "rollback target {} is below the prediction-window floor {} (current {}, \
                     max_prediction {}); re-simulating from {}. Frames below {} cannot be \
                     corrected for the gossip-lowered disconnect frame.",
                    frame_to_load,
                    window_floor,
                    current_frame,
                    self.max_prediction,
                    load_target,
                    load_target
                );
            } else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::FrameSync,
                    "rollback target {} is below the oldest servable input frame {} \
                     (current {}, max_prediction {}); re-simulating from {}. Frames below {} \
                     cannot be corrected.",
                    frame_to_load,
                    retained_floor,
                    current_frame,
                    self.max_prediction,
                    load_target,
                    load_target
                );
            }
        }

        // If load_target >= current_frame, there's nothing to roll back to.
        // This can happen when a misprediction is detected at the current frame
        // (e.g., at frame 0 when we haven't advanced yet). In this case, we just
        // need to reset predictions - the next frame advance will use the correct inputs.
        if load_target >= current_frame {
            debug!(
                "Skipping rollback: load_target {} >= current_frame {} - resetting predictions only",
                load_target, current_frame
            );
            self.sync_layer.reset_prediction();
            return Ok(());
        }

        let count = current_frame - load_target;

        if let Ok(depth) = usize::try_from(count) {
            if let Some(telemetry) = &self.telemetry {
                telemetry.on_rollback(depth, load_target);
            }
        }

        // The frames recorded so far (or later in this call) may carry the
        // speculative checksums of the states this rollback is about to
        // replace; see `pending_replay_checksum_refresh`.
        if self.recording.is_some() {
            let lowest = self
                .pending_replay_checksum_refresh
                .map_or(load_target, |pending| pending.min(load_target));
            self.pending_replay_checksum_refresh = Some(lowest);
        }

        // request to load that frame
        debug!(
            "Pushing request to load frame {} (current frame {})",
            load_target, current_frame
        );
        requests.push(self.sync_layer.load_frame(load_target)?);

        // we are now at the desired frame
        let actual_frame = self.sync_layer.current_frame();
        if actual_frame != load_target {
            // Unreachable by construction: `load_frame` sets `current_frame` to
            // the requested frame on its only success path. Retained as
            // fail-closed defense.
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "current frame mismatch after load: expected={}, actual={}",
                load_target,
                actual_frame
            );
        }
        self.sync_layer.reset_prediction();

        // step forward to the previous current state, but with updated inputs
        for i in 0..count {
            let inputs = match self
                .sync_layer
                .synchronized_inputs(&self.local_connect_status)
            {
                Some(inputs) => inputs,
                None => {
                    report_violation!(
                        ViolationSeverity::Critical,
                        ViolationKind::InternalError,
                        "Failed to get synchronized inputs during resimulation at frame {}",
                        self.sync_layer.current_frame()
                    );
                    return Err(FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::SynchronizedInputsFailed {
                            frame: self.sync_layer.current_frame(),
                        },
                    });
                },
            };

            // decide whether to request a state save
            if self.save_mode == SaveMode::Sparse {
                // with sparse saving, we only save exactly the min_confirmed frame
                if self.sync_layer.current_frame() == min_confirmed {
                    requests.push(self.sync_layer.save_current_state());
                }
            } else {
                // without sparse saving, we save every state except the very first (just loaded that))
                if i > 0 {
                    requests.push(self.sync_layer.save_current_state());
                }
            }

            // advance the frame
            self.sync_layer.advance_frame();
            requests.push(FortressRequest::AdvanceFrame { inputs });
        }
        // Record the rollback only after every re-simulated frame was actually
        // advanced. A mid-loop internal error returns above without recording,
        // so `resimulated_frames`/`frames_advanced` can never over-count the
        // frames the application actually stepped.
        if let Ok(depth) = usize::try_from(count) {
            self.metrics.record_rollback(depth);
            if completed_rollback_at_prediction_limit(depth, self.max_prediction) {
                self.record_sometimes_state(SOMETIMES_ROLLBACK_AT_PREDICTION_LIMIT);
            }
        }
        // after all this, we should have arrived at the same frame where we started
        let final_frame = self.sync_layer.current_frame();
        if final_frame != current_frame {
            // Unreachable by construction: the loop above advances exactly
            // `count = current_frame - load_target` frames after `load_frame`
            // pinned `load_target`. Retained as fail-closed defense.
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "current frame mismatch after resimulation: expected={}, actual={}",
                current_frame,
                final_frame
            );
        }
        Ok(())
    }

    /// For each spectator, send all confirmed input up until the minimum confirmed frame.
    fn send_confirmed_inputs_to_spectators(
        &mut self,
        confirmed_frame: Frame,
    ) -> Result<(), FortressError> {
        // `spectators` is a dedicated map, so emptiness is O(1); walking the
        // handle registry to count spectators charged an O(players) scan to
        // every frame of every game that has none.
        if self.player_reg.spectators.is_empty() {
            return Ok(());
        }

        while self.next_spectator_frame <= confirmed_frame {
            let frame = self.next_spectator_frame;
            let inputs = match self
                .sync_layer
                .confirmed_inputs(frame, &self.local_connect_status)
            {
                Ok(inputs) => inputs,
                // A frame this layer can no longer serve — a reopened slot's
                // live-era ring below its reactivation floor, or a ring entry
                // evicted while the cursor lagged — is permanently unservable:
                // the canonical values are gone from this host, so retrying can
                // never succeed and would wedge every later advance (and drop
                // the rollback batch that advance already built). Skip the owed
                // gap with a diagnostic and resume at the oldest servable frame.
                Err(FortressError::InvalidRequestStructured {
                    kind: InvalidRequestKind::NoConfirmedInput { .. },
                }) => {
                    let servable = self
                        .sync_layer
                        .oldest_servable_input_frame(&self.local_connect_status);
                    let next = if servable.is_null() {
                        frame.try_add(1)?
                    } else {
                        std::cmp::max(frame.try_add(1)?, servable)
                    };
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::FrameSync,
                        "spectator stream cannot serve confirmed frame {} (evicted or pre-reactivation history); skipping owed frames {}..={}",
                        frame,
                        frame,
                        next.saturating_sub(1)
                    );
                    self.next_spectator_frame = next;
                    continue;
                },
                Err(error) => return Err(error),
            };

            // Validate input count matches num_players - this should always hold due to construction
            // but we recover gracefully rather than panic if somehow violated
            if inputs.len() != self.num_players {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "confirmed_inputs returned {} inputs but expected {} - skipping spectator send for frame {}",
                    inputs.len(),
                    self.num_players,
                    self.next_spectator_frame
                );
                self.next_spectator_frame = self.next_spectator_frame.try_add(1)?;
                continue;
            }

            // Validate the frame stamps before the ordered slice is serialized
            // directly (no per-frame handle map). Ascending handle order and
            // completeness are construction invariants of `confirmed_inputs`.
            for (handle, input) in inputs.iter().enumerate() {
                // Validate frame consistency - should be NULL or match expected frame
                if input.frame != Frame::NULL && input.frame != self.next_spectator_frame {
                    // Unreachable by construction: `confirmed_inputs` stamps
                    // every non-NULL returned entry with the requested frame
                    // (disconnected/frozen slots return NULL, which the guard
                    // tolerates). Retained as fail-closed defense.
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::FrameSync,
                        "Input frame {} doesn't match expected spectator frame {} for handle {}",
                        input.frame,
                        self.next_spectator_frame,
                        handle
                    );
                }
            }

            // send it to all spectators.
            for endpoint in self.player_reg.spectators.values_mut() {
                if endpoint.is_running() {
                    endpoint.send_input(inputs.as_slice(), &self.local_connect_status);
                }
            }

            // onto the next frame
            self.next_spectator_frame = self.next_spectator_frame.try_add(1)?;
        }

        Ok(())
    }

    /// Returns the [`Self::confirmed_frame`] contribution for a **remote** slot,
    /// or `None` when the slot's disconnect is mesh-agreed (the slot is then
    /// excluded from the confirmed-frame minimum; its frozen input value
    /// carries it).
    ///
    /// # Why (GGPO `PollNPlayers` gossip-min semantics — the N0 freeze barrier)
    ///
    /// Upstream GGPO's N-player confirmed frame (`PollNPlayers`) folds, for
    /// every slot, the minimum over every endpoint's gossiped
    /// `peer_connect_status[slot].last_frame`, **including the local view only
    /// while `local_connect_status[slot]` is not disconnected** — once the
    /// slot is locally disconnected the local term is skipped and only the
    /// gossip terms remain. This helper mirrors that exactly:
    ///
    /// - **Connected slot:** `min(local receipt, gossiped views)`. With no
    ///   contributing endpoints the local receipt alone (pre-barrier value).
    /// - **Locally disconnected, NOT yet mesh-agreed** (some running endpoint
    ///   still reports the slot connected): the gossiped views ONLY — the
    ///   local detection/freeze value is dropped from the fold.
    /// - **Mesh-agreed** (locally disconnected and no running endpoint still
    ///   reports it connected): `None`, the slot leaves the minimum.
    ///
    /// Using local receipt alone (the pre-barrier behavior) lets a survivor's
    /// confirmed frame race past the mesh-agreed freeze frame `F` of a
    /// dropping peer under asymmetric loss, with two damage mechanisms:
    ///
    /// - **Window floor (the mechanism the red repros actually hit):** the
    ///   race lets `current_frame` run so far that the `F + 1` rollback
    ///   target falls below the prediction-window floor; the S20 clamp then
    ///   re-simulates only from the floor, leaving every frame in
    ///   `(F, floor)` permanently uncorrected (the constant post-floor offset
    ///   in the red-test output shows the frozen-value re-roll itself had
    ///   SUCCEEDED — only the resimulation was clamped short).
    /// - **Ring eviction (extreme stagger only):** the dropped slot's input
    ///   at `F` is genuinely lost only once the input ring wraps over it
    ///   (receipt stagger >= the queue capacity, `INPUT_QUEUE_LENGTH`), at
    ///   which point the convergence re-roll `set_frozen_value_at(F)` /
    ///   first-freeze `freeze_at(F)` fail-safes into a stale value. Note that
    ///   `set_last_confirmed_frame`'s logical discard alone does NOT defeat
    ///   the re-roll: `discard_confirmed_frames` only moves the ring's
    ///   tail/length, and `confirmed_input` indexes the ring modulo its
    ///   capacity without a tail check, so a "discarded" frame's bytes remain
    ///   readable until physically overwritten.
    ///
    /// Folding the gossiped views caps the confirmed frame itself, which
    /// closes both mechanisms at `N == 3`; at `N >= 4` it strictly narrows
    /// them (see the documented residuals below).
    ///
    /// # Soundness of dropping the local term once locally disconnected
    ///
    /// The bound may then EXCEED the local freeze value `L_local` — that is
    /// safe:
    ///
    /// - Frames above `L_local` are confirmed via the frozen-value branch (the
    ///   sync layer serves the frozen `last_confirmed_input` for a
    ///   disconnected slot past its `last_frame`), which is self-consistent
    ///   regardless of confirmation pacing — no real input above `L_local` is
    ///   ever needed for them.
    /// - Any future converged freeze `F'` is the min over the convergence
    ///   fold's terms ({the possibly mined-down local view} ∪ {running
    ///   endpoints' reported values}; see
    ///   [`Self::update_player_disconnects`]). Case 1: `F'` equals the local
    ///   term. The mining-down of that term only ever comes from
    ///   endpoint-term overrides (`update_player_disconnects` passes a
    ///   `queue_min_confirmed` folded over endpoint terms into
    ///   [`Self::disconnect_player_at_frames`]), and the gossip-only bound is
    ///   <= every endpoint term, hence <= any such override — so
    ///   `confirmed <= override`, the re-roll input at the override frame is
    ///   retained (discard runs through `confirmed - 1`), and the
    ///   `override + 1` rollback target stays inside the prediction window
    ///   (the throttle caps `current <= confirmed + max_prediction`). If `F'`
    ///   is the ORIGINAL local detection value (never mined), no re-roll below
    ///   it is ever needed — the frozen value was captured at detection time,
    ///   when the pre-detection bound (which still folded the local term) had
    ///   held `confirmed <= L_local`. Case 2: `F'` equals some endpoint `j`'s
    ///   term: the gossip-only bound <= our cache of `j`'s term <= `F'`
    ///   directly. Either way confirmation never outruns data needed for any
    ///   future convergence.
    /// - **Liveness (why the local term is dropped):** connect-status
    ///   gossip travels only in Input messages, a session capped at
    ///   `confirmed + max_prediction` with a fully-acked send queue sends no
    ///   Input messages, and `update_player_disconnects` runs in
    ///   `advance_frame` BEFORE the throttle. Under asymmetric loss both
    ///   survivors can burn their entire window against the lagging receipt
    ///   `F` before either detects the drop; folding the local detection value
    ///   would then keep BOTH bounds at `F` — both capped, both gossip-mute
    ///   (KeepAlives carry no connect status). Before the connect-status
    ///   nudge existed this was a permanent, silent deadlock; with the nudge
    ///   it would still hold every staggered release hostage to the nudge
    ///   cadence. Gossip-only folding (GGPO parity) instead lifts the low
    ///   survivor's bound to its peer's stale-HIGHER gossiped view
    ///   immediately, restoring headroom so its ordinary Input packets deliver
    ///   the `disconnected@F` gossip and the mesh converges without waiting on
    ///   any timer.
    ///
    /// # Liveness closure: the connect-status nudge
    ///
    /// Gossip-only folding alone is NOT enough for liveness. The common clean
    /// drop (zero stagger: every survivor's receipt of the dying peer is
    /// EXACTLY equal, e.g. a process kill on a quiet link) leaves every
    /// post-detection gossip-only bound equal to the other survivors' stale
    /// `connected@F` caches = `F`; with every survivor capped and fully
    /// acked, no Input message ever carries the disconnected gossip and mesh
    /// agreement is unreachable — a permanent pin. At `N >= 4` the staggered
    /// variant deadlocks too: only the min-receipt survivor regains headroom,
    /// while the others each wait forever for another MUTE peer's gossip.
    /// Both pins are closed at the protocol level: while
    /// [`Self::connect_status_nudge_needed`] reports a locally-disconnected,
    /// not-yet-mesh-agreed slot, every running remote endpoint that is
    /// **input-idle** (no real Input message sent for a keepalive interval
    /// and an empty send queue — active input traffic already carries the
    /// status, so the nudge never alters an advancing session's packet
    /// stream) re-sends a status-bearing duplicate Input message built from
    /// its retained `last_acked_input` on the keepalive cadence
    /// (`UdpProtocol::send_connect_status_nudge`) — so a drop's hold is now
    /// bounded by ~`disconnect_timeout` + the nudge cadence + delivery,
    /// even when every survivor is gossip-mute. Regression-pinned by the
    /// clean-drop and N=4 mutual-mute repros in `tests/sessions/peer_drop.rs`.
    ///
    /// **Asymmetric cutoff (the nudge stops before everyone has agreed):**
    /// [`Self::connect_status_nudge_needed`] clears on LOCAL mesh agreement,
    /// but release is a GLOBAL condition — a peer that has not yet agreed
    /// still needs this session's view. From the cutoff on, that view rides
    /// only this session's real Input traffic: its next fresh send and the
    /// `running_retry_interval` retransmission of any still-unacked pending
    /// Input. The retransmission timer is therefore load-bearing for global
    /// release, which is why `on_input` refreshes its pacer
    /// (`running_last_input_recv`) only for packets that stage at least one
    /// NEW frame — a progress-free packet stream (e.g. a still-nudging peer
    /// on the keepalive cadence) must never suppress it (see the gate in
    /// `UdpProtocol::on_input` and the blackout regression in
    /// `tests/sessions/peer_drop.rs`).
    ///
    /// # `N >= 4` corners and their closure
    ///
    /// The barrier closes the desync at `N == 3` and strictly narrows it at
    /// `N >= 4`. Two `N >= 4` corners were originally documented here as open;
    /// **Session 41 arbitrated both red-test-first** and found they collapse to
    /// ONE genuine residual. The unifying invariant: confirmation can outrun a
    /// freeze frame ONLY when the low value's source endpoint LEAVES this
    /// session's fold (fold-membership asymmetry). Both folds —
    /// [`Self::remote_slot_confirmed_bound`] (the confirmed bound) and
    /// [`Self::update_player_disconnects`] (the freeze override) — iterate the
    /// identical `is_running()` / non-reserved endpoint set, so a term in one
    /// fold is in the other (the membership is identical unconditionally).
    /// Within any snapshot the bound equals the applied freeze in the
    /// general-drop case both corners live in; an active reopened hot-join
    /// reactivation instead clamps the bound conservatively ABOVE the raw terms
    /// (`attempt_clamp`) while the override skips that handle — `bound >=
    /// override`, never an overrun. Neither corner is a regression (the
    /// pre-barrier code had no bound at all). Both require at least three
    /// survivors.
    ///
    /// - **Stale-echo freeze — NOTABUG (arbitrated S41).** A stale-low term
    ///   held by a STILL-RUNNING endpoint is folded into the confirmed bound
    ///   AND the override identically, so confirmation is pinned AT the freeze
    ///   value and never overruns it (proven by the `stale_echo_*` unit probes
    ///   and `p2p_n4_stale_echo_freeze_*` in `tests/sessions/peer_drop.rs`,
    ///   where the victim is pinned low with byte-identical confirmed state).
    ///   The only cross-call escape — a still-running endpoint adopting a lower
    ///   freeze on its disconnect-flip (`merge_peer_connect_status`'s
    ///   first-disconnect `last_frame = remote.last_frame`) below an
    ///   already-confirmed frame — is UNREACHABLE in a full mesh: for any
    ///   endpoint to gossip a low `{disconnected, F}` we would adopt, some
    ///   running endpoint must have gossiped that low `F`, and broadcast gossip
    ///   (every input packet carries the full connect-status vector; the merge
    ///   runs even for undecodable packets) delivers the same low `F` to US,
    ///   pinning our own bound at `F` before we can confirm past it. The escape
    ///   requires that source endpoint to be absent from our fold — i.e. the
    ///   double-failure relay below. (`N == 3` is doubly safe: a survivor has
    ///   one other survivor endpoint, so the flipping packet IS the term it
    ///   would min.)
    /// - **Double-failure relay — CLOSED (arbitrated S41, fixed S55).** The one
    ///   genuine residual. When the global-min origin survivor DIES (its
    ///   endpoint goes non-running and is pruned from BOTH folds) AFTER
    ///   relaying its low freeze `F` to a third survivor but BEFORE delivering
    ///   it to us, and the relay is loss-delayed, our bound (no longer folding
    ///   the dead origin) could otherwise confirm and DISCARD the dropped
    ///   slot's real inputs in `(F, window_floor]`; the relayed
    ///   `{disconnected, F}` then lands, the rollback target `F + 1` is below
    ///   the prediction-window floor, the S20 clamp keeps us live, and the
    ///   discarded frames keep our real-input state while the relaying survivor
    ///   froze at `F` — a permanent cross-survivor confirmed-STATE divergence
    ///   whose CONVERGED confirmed inputs still match (frozen at `F` on both),
    ///   so no input comparison can reveal it; only an application-supplied
    ///   state checksum covering the affected frames would. This is the
    ///   `N >= 4` instance of the discard-before-convergence residual the
    ///   barrier closed at `N == 3`; it needs TWO simultaneous failures (origin
    ///   death + relay delay).
    ///
    ///   The sequence-numbered floor round closes it: while the relay topology
    ///   is engaged ([`Self::pessimistic_floor_relay_topology`]), every poll
    ///   solicits each folded relay's CURRENT pessimistic queue-min floor over
    ///   the dedicated `FloorRequest`/`FloorReply` channel
    ///   ([`Self::pessimistic_floors`]), which surfaces a departed origin's low
    ///   even after its endpoint leaves this fold. Until a reply for the current
    ///   prune generation is fresh, [`Self::slot_round_incomplete`] holds the
    ///   slot's contribution at the current confirmed frame, so the contested
    ///   window is never confirmed and discarded; once the reply lands, the fold
    ///   consumes the reorder-immune `min(last_frame, round_floor)` and
    ///   convergence follows down. The policy is machine-verified
    ///   (`AsyncAckSoundRoundSeq` in `specs/tla/DoubleFailureRelay.tla`, S55).
    ///   The hold and release are pinned by
    ///   `confirmed_frame_post_prune_unreplied_relay_holds_at_last_confirmed`
    ///   and `remote_slot_confirmed_bound_consumes_relay_floor_round_after_prune`;
    ///   the end-to-end partitioned-certificate choreography
    ///   `p2p_n4_double_failure_certificate_partition_fails_closed` /
    ///   `p2p_n5_double_failure_certificate_partition_fails_closed` in
    ///   `tests/sessions/peer_drop.rs` guards the held frontier.
    ///
    /// The S41/S42/S44 arbitration still explains why the wire round (rather
    /// than a cheaper alternative) is required: a dead-survivor TOMBSTONE fold
    /// regresses liveness (a dead laggard's retained low term pins a still-live
    /// slot forever — `Tombstone` cfg, conflicting with the S25
    /// `is_running()`-filter arbitration), and the NO-WIRE / cache-only
    /// "inherited floor" is UNSOUND via the *corroborate-then-drop race* — a
    /// peer corroborates connected-above-floor and then drops the slot low with
    /// its disconnect gossip still in flight, so we confirm+lock real inputs
    /// above the freeze (`InheritedFloor` cfg). A cache lags the corroborator's
    /// own in-flight drop, so PASSIVE gossip alone cannot be the commitment —
    /// the fresh-ack *round* (not just a wire field) is necessary. Byzantine
    /// peers are out of scope entirely.
    ///
    /// # `N == 2` identity (normal operation)
    ///
    /// The only remote slot's gossip term is that peer's SELF-claim, which is
    /// always >= the direct receipt term (a packet carrying inputs through
    /// frame `k` carries a self-claim `>= k`), so the connected-slot min
    /// collapses to the local receipt. After the `N == 2` remote drops, its
    /// endpoint is disconnected (not running), the fold is empty and the slot
    /// is excluded exactly as before. One named transient window falls
    /// outside this identity, in the strictly CONSERVATIVE direction
    /// (the bound dips below the pure local receipt; nothing is confirmed
    /// early):
    ///
    /// - **Hot-join activation:** the host reopens the joined slot with a
    ///   synthetic `last_frame = F - 1` while the rebuilt endpoint's status
    ///   cache is still the default `{connected, NULL}`, so
    ///   [`Self::confirmed_frame`] reports `Frame::NULL` (not `F - 1`) until
    ///   the joiner's first input packet delivers real gossip.
    ///
    /// # Release/liveness of the connected-slot hold
    ///
    /// The bound rises as gossip lands (every input packet carries
    /// connect-status; the merge runs even for undecodable packets), a
    /// never-detecting survivor follows via the propagated disconnect path in
    /// [`Self::update_player_disconnects`], and a dead survivor's endpoint
    /// times out (not running) and leaves the fold — so a hold is bounded by
    /// ~`disconnect_timeout` plus gossip delivery (plus the nudge cadence
    /// when survivors are input-idle, see above). One bounded delay worth
    /// naming: a `DisconnectBehavior::Halt` peer inside an otherwise
    /// `ContinueWithout` mesh stops advancing (and therefore stops gossiping
    /// fresh views) the moment it halts, so it holds the other survivors'
    /// bounds until ITS endpoints time out and leave their folds — bounded by
    /// the same `disconnect_timeout`, but a real added delay. While held,
    /// `advance_frame` returns `Ok` with no `AdvanceFrame` request (the
    /// normal prediction-window throttle), never an error.
    ///
    /// # Hot-join reserved endpoints
    ///
    /// Reserved/rearmed hot-join endpoints can sit `Running` with a freshly
    /// reset default `{connected, NULL}` status cache before their joiner
    /// activates; folding them would pin the bound to `Frame::NULL` forever
    /// (e.g. a host whose joiner abandons the join mid-handshake), so they are
    /// skipped — matching how `remote_is_connected` and `check_initial_sync`
    /// gate them out. **Fold alignment (cross-reference):**
    /// [`Self::update_player_disconnects`]' endpoint fold carries the same
    /// reserved-endpoint guard (aligned when the N-peer survivor machinery made
    /// reserved endpoints coexist with multi-survivor folds): without it, a
    /// reserved endpoint's default `{connected, NULL}` cache would both block
    /// mesh agreement and mine convergence overrides down to `NULL` there.
    /// The **fold-membership-asymmetry gate** (Session 41's unifying invariant)
    /// for the double-failure-relay fix — slot-independent, so it is computed
    /// once and shared by [`Self::remote_slot_confirmed_bound`] (which consumes a
    /// relay's fresh round floor) and [`Self::slot_round_incomplete`] (which arms
    /// the post-prune fresh-ack hold).
    ///
    /// The residual — and hence any need to consume a relay's PESSIMISTIC floor
    /// instead of its own `last_frame` — can arise ONLY when a low-value origin
    /// has LEFT this session's fold, i.e. this session has PRUNED a remote
    /// endpoint (an explicit `remove_player` or a disconnect timeout drove it
    /// non-running) AND a separate RELAY peer is still running to surface that
    /// pruned origin's low. Two conditions, both required:
    ///
    ///  1. `observer_pruned_a_peer`: at least one non-running, non-reserved
    ///     remote — the origin that left the fold. With every remote still
    ///     running, the one-hop fold folds each live peer's view directly (a
    ///     still-running endpoint's stale-low is the S41 *stale-echo* NOTABUG,
    ///     caught unconditionally).
    ///  2. `>= 2` running, non-reserved remotes — the residual is an N>=4
    ///     phenomenon (observer + pruned origin + a distinct RELAY + the dropped
    ///     slot). A 2-survivor mesh (one running remote after a drop) has no
    ///     relay, so the S32 barrier already converges it; consuming the
    ///     pessimistic floor there only adds a two-hop circular lag that
    ///     needlessly pins confirmation.
    ///
    /// Gating on both keeps steady-state AND N<=3 post-drop pacing at the one-hop
    /// minimum (ZERO added cost / no liveness pin) while still closing the
    /// residual the instant the N>=4 relay topology forms. **Soundness:**
    /// `specs/tla/DoubleFailureRelay.tla`'s `Baseline` (no pessimistic floor)
    /// violates `NoConfirmedDivergence` ONLY when an origin is pruned
    /// (`gone`/per-observer `pruned`) in the relay topology; outside it the
    /// one-hop fold is sound, so restricting the floor's consumption to that
    /// window is a sound strict subset of the model-verified unconditional
    /// `AsyncSoundTarget`. Reserved hot-join endpoints (a slot awaiting its
    /// joiner) are neither a prune nor a relay, so they are excluded from both.
    fn pessimistic_floor_relay_topology(&self) -> bool {
        let mut observer_pruned_a_peer = false;
        let mut running_remote_count = 0_usize;
        for endpoint in self.player_reg.remotes.values() {
            #[cfg(feature = "hot-join")]
            if self.hot_join.endpoint_is_reserved(endpoint) {
                continue;
            }
            if endpoint.is_running() {
                running_remote_count += 1;
            } else {
                observer_pruned_a_peer = true;
            }
        }
        observer_pruned_a_peer && running_remote_count >= 2
    }

    /// Detects running→pruned endpoint transitions and, when any occurred,
    /// resets EVERY endpoint's floor freshness (the spec's whole-row `ackFresh`
    /// reset) so the observer re-completes a post-prune round before trusting
    /// any relay's floor again.
    ///
    /// Returns `true` when at least one endpoint pruned. Callers must run this
    /// after every pass that can prune an endpoint (`drive_floor_round` before
    /// the endpoint poll, `advance_frame` again after the
    /// propagated-disconnect fold) so a prune applied later in the same
    /// advance cannot leave a stale fresh generation behind.
    fn reset_floor_round_on_prune(&mut self) -> bool {
        let mut pruned_any = false;
        for endpoint in self.player_reg.remotes.values_mut() {
            if endpoint.detect_prune_transition() {
                pruned_any = true;
            }
        }
        if !pruned_any {
            return false;
        }
        for endpoint in self.player_reg.remotes.values_mut() {
            endpoint.reset_floor_freshness();
        }
        // A prune invalidates any cached fold. When the relay topology was
        // active before the prune, the fold may have consumed a relay's
        // pre-prune `round_floor`; and the prune itself can drop the topology
        // below the gate, so testing only the post-prune topology is not
        // enough. Clearing outside the relay topology costs one recompute on a
        // prune, which is strictly cheaper than risking an over-confirmed fold.
        self.confirmed_frame_cache = None;
        true
    }

    /// Drives the floor-round protocol every
    /// [`poll_remote_clients`](Self::poll_remote_clients) (the
    /// double-failure-relay connected-relay reorder fix; verified-sound mode
    /// `AsyncAckSoundRoundSeq` in `specs/tla/DoubleFailureRelay.tla`, S55).
    ///
    /// Three steps, in order:
    /// 1. **Detect prunes → reset freshness.** Every running→pruned
    ///    remote-endpoint transition resets EVERY endpoint's floor freshness
    ///    ([`UdpProtocol::reset_floor_freshness`]), so a fresh prune invalidates
    ///    every prior round reply and forces the observer to re-complete the round
    ///    before trusting a connected relay's floor (the
    ///    spec's `Prune` resetting the whole `ackFresh` row, so the observer must
    ///    complete a fresh POST-prune round before it again trusts any relay's
    ///    floor).
    /// 2. **Answer received requests.** Any endpoint holding a `FloorRequest`
    ///    (we are a relay for that peer) is answered with this session's CURRENT
    ///    [`Self::pessimistic_floors`] (computed once), echoing the request's
    ///    `round_seq` (the spec's `SendAck` depositing the source's CURRENT
    ///    floor). Drained AFTER the prune handling so the reply is freshest.
    /// 3. **Push the request-needed flag.** Each folded (running, non-reserved)
    ///    relay in the relay topology is flagged so its `poll` keeps re-issuing
    ///    `FloorRequest`s on the keepalive cadence — issued CONTINUOUSLY (not
    ///    stopped once a reply lands) so the cached floor tracks the relay's
    ///    advancing pessimistic floor for live slots.
    fn drive_floor_round(&mut self) {
        // 1. Prune detection (see `reset_floor_round_on_prune`).
        self.reset_floor_round_on_prune();

        // 2. Answer pending FloorRequests with our current pessimistic floors.
        if self
            .player_reg
            .remotes
            .values()
            .any(UdpProtocol::has_pending_floor_request)
        {
            let floors = self.pessimistic_floors();
            for endpoint in self.player_reg.remotes.values_mut() {
                if let Some(round_seq) = endpoint.take_pending_floor_request() {
                    // A request is only recorded while Running (state-gated in
                    // `handle_message`); guard the reply on `is_running` anyway so
                    // a since-disconnected endpoint does not emit a stale reply.
                    if endpoint.is_running() {
                        endpoint.send_floor_reply(round_seq, &floors);
                    }
                }
            }
        }

        // 3. Flag each folded relay so it keeps re-issuing FloorRequests.
        let relay_topology = self.pessimistic_floor_relay_topology();
        for endpoint in self.player_reg.remotes.values_mut() {
            #[cfg(feature = "hot-join")]
            let reserved = self.hot_join.endpoint_is_reserved(endpoint);
            #[cfg(not(feature = "hot-join"))]
            let reserved = false;
            let request_needed = relay_topology && endpoint.is_running() && !reserved;
            endpoint.set_floor_request_needed(request_needed);
        }
    }

    /// Returns `true` when slot `handle` must take the **post-prune fresh-ack
    /// HOLD** of the double-failure-relay floor round (the verified-sound mode
    /// `AsyncAckSoundRoundSeq` in `specs/tla/DoubleFailureRelay.tla`, S55 — the
    /// connected-relay reorder facet; this subsumes the S49 cold-cache facet
    /// `AsyncAckSoundFresh`): the relay-topology gate
    /// ([`Self::pessimistic_floor_relay_topology`]) is engaged AND some folded
    /// running, non-reserved remote reports `handle` **connected** but has NOT
    /// yet delivered a `FloorReply` for the current prune generation
    /// ([`UdpProtocol::floor_round_is_fresh`] is `false`).
    ///
    /// Such a connected relay's connect-status `last_frame` cannot be trusted as
    /// its floor: it is its own (possibly high) receipt, NOT a freeze, so it can
    /// hide a departed origin's low the relay still folds. We must complete a
    /// fresh post-prune **round** — issue a `FloorRequest`, await the relay's
    /// reorder-immune `FloorReply` — before trusting its floor. While the round
    /// is incomplete,
    /// [`Self::confirmed_frame`] caps such a slot's contribution at the current
    /// confirmed frame (the spec's `CurBound` hold), holding until every folded
    /// connected relay replies at the current generation or the slot mesh-agrees.
    /// (A relay reporting `handle` **disconnected** is excluded: its `last_frame`
    /// IS its authoritative queue-min freeze — merged reorder-safely by
    /// `merge_peer_connect_status` — so [`Self::remote_slot_confirmed_bound`]
    /// folds it directly with no round, the S53 disconnected-relay closure.)
    ///
    /// This is the **observer-side fresh-ack ROUND**: a `Prune` resets freshness
    /// for every relay ([`UdpProtocol::reset_floor_freshness`]), so a fresh prune
    /// re-arms the hold until the round completes again — exactly the
    /// spec's "complete a post-prune round before trusting any relay's floor."
    /// It defeats the **stale-first race** the passive `ConnectionStatus.epoch`
    /// gate could not (`AsyncAckSoundEpoch`, machine-DISPROVEN in S52): a
    /// reordered stale-HIGH gossip floor never lands in the round's dedicated
    /// reply cache ([`UdpProtocol::round_floor`]) and never marks the round fresh.
    ///
    /// **ZERO COST OUTSIDE THE RELAY TOPOLOGY:** `relay_topology` requires this
    /// session to have pruned a remote AND ≥2 remotes still running (the N≥4
    /// double-failure shape), so in 2-/3-peer sessions and the steady state this
    /// always returns `false` and confirmation paces at the one-hop minimum.
    fn slot_round_incomplete(&self, handle: PlayerHandle, relay_topology: bool) -> bool {
        if !relay_topology {
            return false;
        }
        self.player_reg.remotes.values().any(|endpoint| {
            if !endpoint.is_running() {
                return false;
            }
            #[cfg(feature = "hot-join")]
            if self.hot_join.endpoint_is_reserved(endpoint) {
                return false;
            }
            let status = endpoint.peer_connect_status(handle);
            !status.disconnected && !endpoint.floor_round_is_fresh()
        })
    }

    fn remote_slot_confirmed_bound(
        &self,
        handle: PlayerHandle,
        local_status: &ConnectionStatus,
    ) -> Option<Frame> {
        self.remote_slot_confirmed_bound_with_topology(
            handle,
            local_status,
            self.pessimistic_floor_relay_topology(),
        )
    }

    /// [`Self::remote_slot_confirmed_bound`] with the slot-independent
    /// relay-topology gate supplied by the caller.
    ///
    /// [`Self::confirmed_frame`] folds every slot and already computes the gate
    /// once; without this entry point each per-slot fold would rescan every
    /// remote endpoint to recompute the same predicate, making the steady-mesh
    /// fold pay an extra O(N²) pass.
    fn remote_slot_confirmed_bound_with_topology(
        &self,
        handle: PlayerHandle,
        local_status: &ConnectionStatus,
        relay_topology: bool,
    ) -> Option<Frame> {
        let observation =
            self.remote_slot_confirmed_bound_observation(handle, local_status, relay_topology);
        if observation.lower_floor_consumed {
            self.record_sometimes_state(SOMETIMES_LOWER_FLOOR_CONSUMED);
        }
        observation.bound
    }

    /// Computes the production fold and its exact lower-floor predicate without
    /// mutating the observation census. Hidden diagnostics use this pure path so
    /// reading diagnostic state can never manufacture coverage.
    ///
    /// `relay_topology` is the slot-independent
    /// [`Self::pessimistic_floor_relay_topology`] result; folds that call this
    /// once per slot pass the shared value so the predicate is not rescanned.
    fn remote_slot_confirmed_bound_observation(
        &self,
        handle: PlayerHandle,
        local_status: &ConnectionStatus,
        relay_topology: bool,
    ) -> RemoteSlotConfirmedBoundObservation {
        // N-peer pending-reactivation shield, bound leg (companion to the
        // fold shield in `update_player_disconnects`): while this survivor
        // holds the REOPENED attempt `(handle, F)`, the attempt owns the
        // slot's status, but the paused coordinator (and any not-yet-reopened
        // survivor) keeps gossiping the pre-attempt `{disconnected, f0}`
        // truth, re-sticking this session's caches (the merge floor is
        // deliberately NOT armed pre-commit — see
        // `UdpProtocol::arm_reactivation_floor`). Folding those claims raw
        // would dip this survivor's confirmed bound to `f0` for the whole
        // attempt, freezing its own advance and stalling spectator/replay
        // flushes mid-join. They are therefore folded CLAMPED to the seeded
        // `F - 1` — the value the reopen seed stamped and the commit-receipt
        // re-seed would restore — never skipped (session-33 round-3 review
        // Finding 1: a skip removes the cap with the dip, and a post-reopen
        // ABORTED world then lets a leaked survivor confirm past `F`).
        //
        // Soundness, quantified over BOTH worlds:
        // - **Aborted (or still-open) world:** the clamp guarantees
        //   `confirmed < F` while the pending is held, so the eventual
        //   restore (`disconnect_frame = min(.., F)`) never re-simulates a
        //   frame this session already confirmed. The cap is engaged before
        //   `confirmed` could cross `F`: crossing requires every live peer's
        //   slot bound `>= F`, hence receiving each live peer's inputs at
        //   `>= F` — and every validated `Input` packet merges that peer's
        //   full connect-status vector first (`UdpProtocol::on_input` hoists
        //   the merge), delivering its `{disconnected, f0}` claim for
        //   `handle` (every participant that has CONCLUDED the attempt holds
        //   `{disconnected, f0}` in an aborted world: never-reopened peers
        //   kept it, reopened peers restore it once the abort reaches them,
        //   the coordinator never left it pre-commit — but a STILL-PENDING
        //   reopened peer that has not heard the abort keeps gossiping a
        //   CONNECTED claim the legal leak may have raised past `F`, which
        //   folds raw; see the residual below). Input gossip now always merges;
        //   graceful disconnect uses a separate Goodbye body. Frames
        //   in `(f0, F)` confirmed under the clamp are frozen-served
        //   byte-identically on every peer (the sync-layer reactivation
        //   floor serves `(v0, Disconnected)` there), so nothing leaks —
        //   `(f0, v0)` is mesh-uniform here as a real precondition, not an
        //   assumption: directive acceptance and the serve open both
        //   fail-closed-defer until the slot's freeze convergence has landed
        //   (session-33 round-5 review Finding 1), with the N>=4
        //   fold-pruning relay lowering the documented residual.
        //   Residual (the true boundary): the cap requires at least one
        //   folded DISCONNECTED claim — or a folded STALE connected claim
        //   `<= F - 1` (a starved still-pending survivor's reopen seed, or
        //   a contract-honoring joiner's self-claim), which pins the min
        //   raw. A still-pending reopened survivor folds a CONNECTED claim
        //   the legal leak may have raised past `F`, and connected claims
        //   never clamp — so the uncapped region is: coordinator dead (or
        //   pruned from this fold) AND every folded live peer itself a
        //   still-pending reopened leak-fed survivor; only-the-joiner-left
        //   (everyone-else-dead) is its degenerate sub-shape, not the whole
        //   region. Consequence: in the coordinator-DEAD shape every
        //   survivor that crosses `F` holds the same leg-1 evidence and the
        //   eventual closes COMMIT-ARM CONSISTENTLY with each other (if any
        //   folded peer were starved/restored, its claim would instead
        //   pin/clamp everyone below `F` and all closes abort-arm) — no
        //   disagreeing live counterpart. The asymmetric coordinator-PRUNED
        //   variant (alive and folded in another survivor's fold, link-dead
        //   toward this one) does have a living divergence counterpart, but
        //   additionally requires a full disconnect-timeout link death plus
        //   sustained suppression of the per-poll re-ack-driven abort
        //   re-delivery. All variants are bounded by the chunk-N4 joiner
        //   contract (no self-claim past `F - 1` pre-commit; teardown on
        //   coordinator loss), and resolution defers to the
        //   joiner-endpoint-death close.
        // - **Committed world:** the clamp is transiently conservative — the
        //   bound holds at `F - 1` until the `JoinCommitted` receipt clears
        //   the pending (~1 RTT, the same conservative-lag class as the rest
        //   of the design), after which the re-seed + armed floor take over
        //   and the bound follows the normal rules. A committed-era re-drop
        //   claim `{disconnected, >= F}` arriving early is also clamped —
        //   conservative, and the evidence read
        //   (`npeer_attempt_commit_evidence`) reads the raw caches, so close
        //   discrimination is unaffected.
        // - **Mid-attempt (the dip the shield was built for):** the clamp is
        //   `F - 1`, not `f0`, so the spectator/replay flush keeps draining
        //   through `F - 1` (pinned by the spectator-flush test).
        #[cfg(feature = "hot-join")]
        let attempt_clamp = self
            .hot_join
            .pending_reactivation
            .as_ref()
            .filter(|pending| pending.reopened && pending.handle == handle)
            .map(|pending| {
                safe_frame_sub!(
                    pending.frame,
                    1,
                    "P2PSession::remote_slot_confirmed_bound pending clamp"
                )
            });
        // Fold-membership-asymmetry gate (Session 41's unifying invariant) — see
        // [`Self::pessimistic_floor_relay_topology`] for the full rationale. The
        // double-failure-relay residual (and hence any need to consume a relay's
        // PESSIMISTIC floor instead of its own `last_frame`) can arise ONLY in the
        // N>=4 relay topology: this session has PRUNED a remote AND >= 2 remotes
        // still run. Outside it, the one-hop fold below is sound (S41 *stale-echo*
        // NOTABUG), and consuming the floor only adds needless pacing lag.
        let consume_round_floor = relay_topology;
        let mut any_reports_connected = false;
        let mut gossip_min: Option<Frame> = None;
        let mut lower_floor_consumed = false;
        for endpoint in self.player_reg.remotes.values() {
            if !endpoint.is_running() {
                continue;
            }
            #[cfg(feature = "hot-join")]
            if self.hot_join.endpoint_is_reserved(endpoint) {
                continue;
            }
            let status = endpoint.peer_connect_status(handle);
            // Double-failure-relay fix (audit follow-up; verified-sound mode
            // `AsyncAckSoundRoundSeq` in `specs/tla/DoubleFailureRelay.tla`, S55):
            // for a CONNECTED relay in the N>=4 relay topology, fold its
            // PESSIMISTIC confirmed floor — the `min` over its own receipt/freeze
            // AND every source IT folds — surfacing a departed global-min origin's
            // low that THIS session has already pruned from its own fold, so we
            // hold confirmation at the mesh minimum instead of confirming +
            // discarding the dropped slot's real inputs above a freeze the
            // relaying survivor will agree to (the N>=4 discard-before-convergence
            // residual). The pessimistic floor is always `<= last_frame`, so this
            // never confirms HIGHER than the legacy fold (no safety regression).
            //
            // The floor is read from the **reorder-immune round-reply cache**
            // ([`UdpProtocol::round_floor`]): `round_floor` is written ONLY by a
            // `FloorReply` whose `round_seq` is strictly newer than the latest
            // accepted, does not exceed any request actually issued, and reports
            // every slot — so a reordered stale, unsolicited, or incomplete reply
            // is rejected (the connected-relay reorder hazard a plain
            // `Input`-gossip floor cache could not survive). We fold
            // it ONLY when the round is FRESH for
            // this generation (`floor_round_is_fresh`); while it is not fresh the
            // relay contributes its (high) `last_frame` here and
            // [`Self::confirmed_frame`]'s `slot_round_incomplete` HOLD caps the
            // slot at the current confirmed frame — never advancing on an
            // unconfirmed connected-relay floor. A relay that has replied but with
            // `Frame::NULL` for this slot (it reports no floor) folds `last_frame`
            // alone. This is the spec's `min(PessimisticFloor, roundFloor)` with
            // the post-prune `ackFresh` hold; it closes the connected-relay reorder
            // sub-shape (the last open player-vs-player desync) and subsumes the
            // S50 warm gossip-floor consume and the S49/S51 cold-cache hold.
            //
            // **Fold the MIN of `last_frame` AND the round floor** (not the round
            // floor alone): `PessimisticFloor` in the spec already folds every
            // folded peer's reorder-safe `last_frame`, and a relay's round reply
            // can go STALE if the relay lowers its OWN view of the slot AFTER
            // replying but BEFORE the observer's next prune re-issues the round
            // (the relay does not re-reply unsolicited). `last_frame`, merged
            // REORDER-SAFELY by `merge_peer_connect_status` (it converges a
            // disconnect down and never resurrects), then carries the relay's
            // freshly-lowered view; the round floor adds the departed origin's low
            // the observer can no longer see directly. The min folds both.
            //
            // **Mid-game-drop reorder facet, DISCONNECTED-relay sub-shape (S53).**
            // A relay reporting the slot **disconnected** folds its connect-status
            // `last_frame` — that term IS its authoritative queue-min freeze
            // (equal to the true floor for a disconnected slot), reorder-safe, so
            // confirmation can never outrun the freeze via a disconnected relay.
            //
            // **Poll-only disconnected relay (#444).** The freeze term is only
            // authoritative once the relay has MINED its status. A relay that is
            // being polled without advancing (application pause, `AppModel::Obey`
            // wait pause, CPU stall) can answer a FRESH floor round with a floor
            // below its un-mined `status.last_frame`: the round's pessimistic
            // fold already includes a lower disconnected peer view the status
            // merge has not applied yet. Ignoring that fresh floor lets the
            // observer confirm past the true freeze before the relay advances
            // and mines down. Folding the `min` of both terms is safe in every
            // ordering: the round reply is generation-fresh and reorder-immune,
            // and it can only lower the bound (never raise it), exactly like the
            // connected-relay path. A stale-HIGH round reply stays ignored by
            // the `min` (the status freeze wins), preserving the S53 reorder
            // guarantee.
            let round_floor = endpoint.round_floor(handle);
            let reported = if consume_round_floor
                && endpoint.floor_round_is_fresh()
                && round_floor != Frame::NULL
            {
                if round_floor < status.last_frame {
                    lower_floor_consumed = true;
                }
                std::cmp::min(status.last_frame, round_floor)
            } else {
                status.last_frame
            };
            #[cfg(not(feature = "hot-join"))]
            let folded_frame = reported;
            #[cfg(feature = "hot-join")]
            let folded_frame = if status.disconnected {
                attempt_clamp.unwrap_or(reported)
            } else {
                reported
            };
            if !status.disconnected {
                any_reports_connected = true;
            }
            gossip_min = Some(match gossip_min {
                Some(gossip) => std::cmp::min(gossip, folded_frame),
                None => folded_frame,
            });
        }
        let bound = match (local_status.disconnected, any_reports_connected, gossip_min) {
            // Connected slot, no contributing endpoints: the local receipt
            // alone (pre-barrier behavior).
            (false, _, None) => Some(local_status.last_frame),
            // Connected slot: barrier bound = min(local receipt, gossip).
            (false, _, Some(gossip)) => Some(std::cmp::min(local_status.last_frame, gossip)),
            // Locally disconnected but NOT yet mesh-agreed: gossip terms ONLY
            // (GGPO `PollNPlayers` parity — the liveness-critical arm; folding
            // the local term here pins capped survivors against their own
            // detection value, see the rustdoc).
            (true, true, Some(gossip)) => Some(gossip),
            // Unreachable: `any_reports_connected` implies at least one folded
            // endpoint, so `gossip_min` is `Some`. Handle the impossible
            // combination conservatively as mesh-agreed (exclude the slot)
            // rather than panicking or inventing a value.
            (true, true, None) => None,
            // Mesh-agreed disconnect (no running endpoint still reports the
            // slot connected; also covers the empty-fold `N == 2` post-drop
            // case): exclude the slot — the frozen value carries it.
            (true, false, _) => None,
        };
        RemoteSlotConfirmedBoundObservation {
            bound,
            lower_floor_consumed,
        }
    }

    /// Computes this peer's per-slot **pessimistic confirmed floor** vector — the
    /// double-failure-relay fix's pessimistic queue-min report, delivered in a
    /// [`FloorReply`](crate::network::messages::FloorReply) when this peer is a
    /// relay answering an observer's floor-round request (verified-sound mode
    /// `AsyncAckSoundRoundSeq` in
    /// [`specs/tla/DoubleFailureRelay.tla`](https://github.com/wallstop/fortress-rollback)).
    ///
    /// This is the **canonical** definition of the floor's fold; the observer's
    /// reply cache ([`UdpProtocol::round_floor`]) and the consumer
    /// ([`Self::remote_slot_confirmed_bound`]) both describe themselves by
    /// deferring here, so the one fact lives in one place.
    ///
    /// [`UdpProtocol::round_floor`]: crate::network::protocol::UdpProtocol
    ///
    /// For each slot, the value is `min` over (a) this peer's own
    /// `local_connect_status[slot].last_frame` (its own receipt/freeze) and (b)
    /// every running, non-reserved remote endpoint that reports the slot
    /// **DISCONNECTED** — its `peer_connect_status(slot).last_frame`, a committed
    /// FREEZE. A remote that reports the slot **connected** (a live RECEIPT) is
    /// NOT folded, and a `Frame::NULL` disconnected view (no info) is skipped.
    ///
    /// **Why only disconnected views?** The residual's low is always a departed
    /// origin's *committed freeze* — a slot the origin reports DISCONNECTED at
    /// frame `F`. Surfacing that is the round's whole purpose: an observer that
    /// has pruned the origin from its own fold can still hold its confirmation at
    /// `F` (the observer consumes a relay's reply in
    /// [`Self::remote_slot_confirmed_bound`]), instead of confirming + discarding
    /// the dropped slot's real inputs above the freeze the mesh will later agree
    /// to. A *connected* receipt, by contrast, is a live value the observer
    /// already folds directly one-hop; folding a relay's (possibly stale, lagging,
    /// or dropping-but-not-yet-pruned) connected receipt of a LIVE slot as a
    /// two-hop low would circularly pin live-slot confirmation in a capped mesh.
    ///
    /// **Deviation from the spec, and why it stays sound.** The verified
    /// `AsyncAckSoundRoundSeq` mode's `PessimisticFloor` folds EVERY non-pruned
    /// folded source's `cacheLast` regardless of its connected/disconnected state;
    /// this `src/` fold is a STRICT SUBSET (disconnected sources only). It is sound
    /// because the residual's binding safety low — a frame the observer would
    /// wrongly confirm + discard above — is always a committed FREEZE (a
    /// disconnected term, `>=` the mesh global-min). The omitted *connected*
    /// `cacheLast` terms are real RECEIPTS (`>=` the sender's own receipt `>=` the
    /// global-min), never a freeze below it, so dropping them cannot raise the
    /// floor above any freeze the mesh will agree to. The spec keeps those
    /// connected terms only as conservative liveness lag (the same term the
    /// *unsound* `Tombstone` candidate over-retained); the subset removes that lag
    /// — required here because the `src/` model, unlike the one-slot spec, has LIVE
    /// slots whose connected receipts would otherwise circularly pin.
    ///
    /// The endpoint-set membership mirrors [`Self::remote_slot_confirmed_bound`]
    /// (skip non-running and reserved hot-join endpoints). The consumer applies
    /// the mirror-image fallback (a reported `Frame::NULL` is read as "use
    /// `last_frame`").
    ///
    /// Because remote connected/no-info views are not folded, this yields
    /// `Frame::NULL` for a slot ONLY when this peer's OWN receipt
    /// (`local_connect_status[slot].last_frame`) is `Frame::NULL` and no remote
    /// reports a lower freeze — i.e. this peer is itself cold for the slot. A
    /// receiver reads that `Frame::NULL` as "fall back to `last_frame`" — see
    /// [`Self::remote_slot_confirmed_bound`], which folds `last_frame` whenever
    /// the reported floor is `Frame::NULL`.
    fn pessimistic_floors(&self) -> Vec<Frame> {
        // alloc-bound: `num_players` is validated at session construction (mirrors `local_connect_status`).
        let mut floors = Vec::with_capacity(self.num_players);
        for idx in 0..self.num_players {
            let handle = PlayerHandle::new(idx);
            let mut floor = self
                .local_connect_status
                .get(idx)
                .map_or(Frame::NULL, |status| status.last_frame);
            for endpoint in self.player_reg.remotes.values() {
                if !endpoint.is_running() {
                    continue;
                }
                #[cfg(feature = "hot-join")]
                if self.hot_join.endpoint_is_reserved(endpoint) {
                    continue;
                }
                // Fold a remote source's view of this slot ONLY when that source
                // reports the slot **DISCONNECTED** — i.e. a committed FREEZE. The
                // residual's low is always a departed origin's committed freeze (a
                // disconnected view at frame `F`); surfacing it is the round's whole
                // purpose. A CONNECTED view is a live RECEIPT — a value the observer
                // already folds directly one-hop — and folding it here would surface
                // a stale/lagging (or dropping-but-not-yet-pruned) peer's receipt of
                // a LIVE slot as a two-hop low, circularly pinning live-slot
                // confirmation in a capped mesh. (A `Frame::NULL` disconnected view
                // is no-info and skipped, matching the original no-info skip.)
                let cached = endpoint.peer_connect_status(handle);
                if cached.disconnected && cached.last_frame != Frame::NULL {
                    floor = std::cmp::min(floor, cached.last_frame);
                }
            }
            floors.push(floor);
        }
        floors
    }

    /// Returns `true` while any remote slot is **locally disconnected but not
    /// yet mesh-agreed** — exactly the window in which
    /// [`Self::remote_slot_confirmed_bound`] still returns `Some` for a
    /// disconnected slot. While true, every running remote endpoint must keep
    /// gossiping our connect status even when input-idle (the protocol-level
    /// connect-status nudge, `UdpProtocol::set_connect_status_nudge`):
    /// otherwise capped, fully-acked survivors are gossip-mute and mesh
    /// agreement can never be reached. Allocation-free; called once per
    /// [`Self::poll_remote_clients`].
    fn connect_status_nudge_needed(&mut self) -> bool {
        let drop_awaiting_agreement =
            self.local_connect_status
                .iter()
                .enumerate()
                .any(|(idx, status)| {
                    let handle = PlayerHandle::new(idx);
                    // Local players can never be disconnected; the guard keeps the
                    // helper's contract honest if that ever changes.
                    status.disconnected
                        && !self.player_reg.is_local_player(handle)
                        && self.remote_slot_confirmed_bound(handle, status).is_some()
                });
        if drop_awaiting_agreement {
            return true;
        }
        let nudge = self.gossip_holds_confirmation_below_receipts();
        // `gossip_holds_confirmation_below_receipts` stores the fold it
        // computed; `poll_remote_clients` clears it when an event mutates a
        // folding input.
        nudge
    }

    /// Cold-start / catch-up gossip hold (the no-drop sibling of the
    /// drop-awaiting-agreement nudge arm): `true` when the mesh-gossip fold
    /// pins [`confirmed_frame`](Self::confirmed_frame) **strictly below** the
    /// local-receipt-only fold — i.e. every input needed to confirm further
    /// has already been received locally, and only some running remote
    /// endpoint's stale cached view of a slot (possibly its initial
    /// `Frame::NULL`, never updated by any `Input` packet) holds confirmation
    /// back.
    ///
    /// Why this needs a dedicated liveness carrier: connect-status gossip
    /// rides only `Input` messages. At `N >= 3`, if a peer sends its entire
    /// initial prediction window's inputs before hearing a third peer's first
    /// input (transient startup loss/jitter/reorder is enough), its last
    /// gossip leaves that slot's view at `Frame::NULL` in every receiver's
    /// cache. Once **every** peer exhausts its prediction window
    /// (`current - confirmed >= max_prediction`) with fully-acked send
    /// queues, no peer ever sends another `Input` — `KeepAlive`,
    /// `QualityReport`, and `InputAck` carry no connect status — so the stale
    /// caches never refresh and the whole mesh deadlocks permanently at
    /// `confirmed == NULL` on a perfectly healed network, every session
    /// `Running`. (Found by the deterministic simulation fleet; the 0.9.0
    /// nudge closed exactly this gossip-mute mechanism, but only while a
    /// local drop awaited mesh agreement.)
    ///
    /// While this condition holds, each input-idle endpoint re-sends one
    /// status-bearing duplicate input per keepalive interval (the existing
    /// nudge wire shape — receivers treat it as a stale retransmission), so
    /// every peer's contribution to the others' folds catches up to its real
    /// receipts and the fold releases.
    ///
    /// The condition deliberately requires BOTH legs of the deadlock
    /// signature:
    ///
    /// 1. **The prediction window is exhausted**
    ///    (`current - confirmed >= max_prediction`): a healthy `N >= 3` mesh
    ///    *permanently* paces `confirmed` roughly one gossip delivery behind
    ///    the local receipts (GGPO `PollNPlayers` parity — see
    ///    [`confirmed_frame`](Self::confirmed_frame)), so "gossip binds" alone
    ///    is the ordinary steady state, not a stall; while the window has
    ///    room, real input traffic flows and carries gossip organically.
    ///    Only a session that can no longer advance has lost its carrier.
    /// 2. **Gossip, not receipts, is what binds**
    ///    (`confirmed < receipt_fold`): when confirmation is receipt-bound (a
    ///    peer's inputs are genuinely missing locally) no nudge fires —
    ///    pending-output retransmission owns that recovery path.
    ///
    /// At `N == 2` the fold never binds below the receipt (the peer's
    /// gossiped self-claim always covers the inputs it sent), so this arm is
    /// inert there. In lockstep (`max_prediction == 0`) leg 1 is satisfied
    /// whenever confirmation stalls at all, which is exactly the intended
    /// carrier semantics there.
    fn gossip_holds_confirmation_below_receipts(&mut self) -> bool {
        let confirmed = self.confirmed_frame();
        // Reuse this exact fold in `advance_frame` when no polling event
        // mutated a folding input in between.
        self.confirmed_frame_cache = Some(confirmed);
        let gap = self
            .sync_layer
            .current_frame()
            .as_i32()
            .saturating_sub(confirmed.as_i32());
        let window = i32::try_from(self.max_prediction).unwrap_or(i32::MAX);
        if gap < window {
            return false;
        }

        let mut receipt_fold = Frame::new(i32::MAX);
        for (idx, status) in self.local_connect_status.iter().enumerate() {
            let handle = PlayerHandle::new(idx);
            // Disconnected remote slots are the drop arm's business (their
            // liveness carrier is the drop-awaiting-agreement nudge and the
            // mesh-agreed exclusion); fold only connected slots plus local
            // slots, mirroring the connected arms of `confirmed_frame`.
            if status.disconnected && !self.player_reg.is_local_player(handle) {
                continue;
            }
            receipt_fold = std::cmp::min(receipt_fold, status.last_frame);
        }
        if receipt_fold.as_i32() == i32::MAX {
            return false;
        }
        confirmed < receipt_fold
    }

    /// Applies a freeze-frame convergence re-adjust to a RESERVED (or
    /// pre-reopen-pending) hot-join slot WITHOUT the generic disconnect
    /// path's endpoint teardown (session-33 round-5 review Finding 1).
    ///
    /// The generic re-adjust route (`disconnect_player_with_policy` ->
    /// `disconnect_player_at_frames`) calls `endpoint.disconnect_remote()` on the
    /// slot's registry endpoint — for a reserved/rearmed slot that endpoint
    /// is the (re-)armed JOINER channel, and `Disconnected` is a terminal
    /// protocol state with no reconnect edge, so the teardown silently bricks
    /// the slot's rejoinability (the `Suppress` re-adjust path never re-arms)
    /// and kills any in-flight attempt handshake. The convergence itself is
    /// exactly four effects, applied here verbatim from the generic path:
    ///
    /// 1. mine `local_connect_status[handle].last_frame` DOWN to the folded
    ///    global-minimum freeze frame;
    /// 2. re-roll the frozen value to the dropped peer's input confirmed at
    ///    that frame (`SyncLayer::set_frozen_value_at` — fail-safe when the
    ///    target was already discarded, identical to the generic path);
    /// 3. arm `disconnect_frame` so the gap re-simulates with the agreed
    ///    value (and prune the now-stale local checksum history — F11);
    /// 4. abort an open N-peer serve whose CAPTURED snapshot the rewrite
    ///    invalidates (see
    ///    [`abort_npeer_serve_if_snapshot_invalidated`](Self::abort_npeer_serve_if_snapshot_invalidated)).
    ///
    /// If the slot is held by a PRE-reopen pending reactivation, the
    /// pending's captured `pre_freeze_status`/`pre_freeze_input` are
    /// REFRESHED to the converged values: the reopen's floor arming, the
    /// reopen-time F re-checks, and (decisively) the post-reopen abort
    /// RESTORE all read the capture, and restoring a stale-high freeze would
    /// resurrect exactly the divergence the convergence just healed.
    ///
    /// The defensive `!disconnected` arm is unreachable by construction
    /// (reserved and pre-reopen-pending slots are frozen + disconnected); it
    /// fails closed with no state change, and the recompute-per-call fold
    /// retries on the next advance.
    #[cfg(feature = "hot-join")]
    fn converge_reserved_slot_freeze(&mut self, handle: PlayerHandle, agreed_last_frame: Frame) {
        let converged_status = {
            let Some(status) = self.local_connect_status.get_mut(handle.as_usize()) else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::InternalError,
                    "Invalid player handle {} in converge_reserved_slot_freeze - ignoring",
                    handle
                );
                return;
            };
            if !status.disconnected {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Reserved/pending hot-join slot {} is unexpectedly connected during freeze convergence; skipping the re-adjust",
                    handle
                );
                return;
            }
            status.last_frame = std::cmp::min(status.last_frame, agreed_last_frame);
            *status
        };
        let converged_last_frame = converged_status.last_frame;
        self.sync_layer
            .set_frozen_value_at(handle, converged_last_frame);
        // The frozen-value re-roll changes this slot's confirmed input at every
        // frame >= the new boundary, even when the local simulation has not
        // reached that frame yet. The persistent basis must therefore record the
        // converged boundary unconditionally: a survivor that learns the fold
        // ahead of its simulation would otherwise keep an older (or no) term and
        // stay permanently incomparable with peers that recorded the same final
        // frozen history (#562). Only the stale-checksum pruning and
        // resimulation are gated on the simulation having reached the boundary.
        let disconnect_frame = safe_frame_add!(
            converged_last_frame,
            1,
            "P2PSession::converge_reserved_slot_freeze"
        );
        self.checksum_basis.record_freeze(handle, disconnect_frame);
        if self.sync_layer.current_frame() > converged_last_frame {
            self.disconnect_frame = if self.disconnect_frame.is_null() {
                disconnect_frame
            } else {
                std::cmp::min(self.disconnect_frame, disconnect_frame)
            };
            // F11 (mirrors `disconnect_player_at_frames`): the frozen-value
            // re-roll retroactively changed the slot's confirmed input at
            // every frame >= disconnect_frame, so locally stored checksums
            // for those frames are stale.
            self.local_checksum_history
                .retain(|&frame, _| frame < disconnect_frame);
            self.invalidate_checksum_mismatch_from(disconnect_frame);
            self.abort_npeer_serve_if_snapshot_invalidated(disconnect_frame);
        }
        let refreshed_input = self.sync_layer.player_last_confirmed_input(handle);
        if let Some(pending) = self
            .hot_join
            .pending_reactivation
            .as_mut()
            .filter(|pending| !pending.reopened && pending.handle == handle)
        {
            pending.pre_freeze_status = converged_status;
            pending.pre_freeze_input = refreshed_input;
        }
    }

    /// Aborts the open N-peer serve if a confirmed-history rewrite at
    /// `disconnect_frame` invalidates its already-CAPTURED snapshot
    /// (session-33 round-5 review Finding 1, coordinator sibling).
    ///
    /// A re-adjust (or propagated freeze) whose forced re-simulation starts
    /// at or below the snapshot frame `S` rewrites state the captured bytes
    /// embed. Re-capturing at the same `S` is NOT discriminable: the joiner
    /// applies the FIRST snapshot it receives (duplicates are idempotent) and
    /// acks by FRAME, so once the stale bytes may be in flight, a fresh ack
    /// can vouch for either byte stream. The only sound move is the
    /// fail-closed ABORT — the joiner retries, and the R3 next-serve guard
    /// forces the retry onto a strictly later `(handle, F)`.
    ///
    /// Pre-capture rewrites need no abort: the wait-then-capture gate's
    /// misprediction term (`check_simulation_consistency(disconnect_frame)`)
    /// holds the capture until the paused-arm repair has re-simulated the
    /// gap, and the owed-re-adjust deferral in
    /// [`poll_npeer_host_serve`](Self::poll_npeer_host_serve) keeps the gate
    /// from passing in the merge-to-apply window. This hook is the backstop
    /// for rewrites applied AFTER a capture — every ordering derived so far
    /// is caught earlier by the serve-poll's owed check (claims merge before
    /// the serve poll, which runs before `update_player_disconnects`), so
    /// this is defense-in-depth at the single chokepoint every
    /// `disconnect_frame` arming passes through.
    #[cfg(feature = "hot-join")]
    fn abort_npeer_serve_if_snapshot_invalidated(&mut self, disconnect_frame: Frame) {
        let invalidated = self.hot_join.npeer.as_ref().is_some_and(|serve| {
            serve.snapshot.is_some() && disconnect_frame <= serve.snapshot_frame
        });
        if !invalidated {
            return;
        }
        if let Some(serve) = self.hot_join.npeer.take() {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::FrameSync,
                "N-peer hot-join serve for slot {} aborted: a freeze convergence re-adjust rewrote confirmed history from frame {} <= the captured snapshot frame {} (a same-frame recapture would be indistinguishable from the stale bytes already in flight)",
                serve.handle,
                disconnect_frame,
                serve.snapshot_frame
            );
            self.abort_npeer_serve(serve);
        }
    }

    /// Check if players are registered as disconnected for earlier frames on other remote players in comparison to our local assumption.
    /// Disconnect players that are disconnected for other players and update the frame they disconnected
    /// Applies mesh-propagated disconnect knowledge.
    ///
    /// Returns `true` when any status/endpoint state relevant to
    /// `confirmed_frame` was mutated, so the caller can invalidate a cached
    /// poll-time confirmation fold.
    fn update_player_disconnects(&mut self) -> bool {
        // Healthy-path early-out. The fold can only mutate state when at least
        // one slot is locally disconnected or a peer view has latched a
        // disconnect, or while a hot-join reactivation can still converge a
        // reserved slot. Every endpoint carries that observation as a monotone
        // bit (`peer_connect_status_has_disconnect`), so a healthy N-peer mesh
        // avoids the O(N^2) status read on every advance (issue #507). Any live
        // coordinated-drop state still runs the fold.
        let healthy_mesh_view = {
            // A truncated status table must still run the fold so its
            // invariant guards report the corruption.
            let local_clean = Self::status_table_is_clean(
                self.local_connect_status.len() == self.num_players,
                self.local_connect_status
                    .iter()
                    .all(|status| !status.disconnected),
            );
            let gossiped_disconnect = self.player_reg.remotes.values().any(|endpoint| {
                #[cfg(feature = "hot-join")]
                if self.hot_join.endpoint_is_reserved(endpoint) {
                    return false;
                }
                // A stopped endpoint may not have latched a gossip disconnect
                // yet; run the fold until it either restarts or its handles
                // are locally disconnected.
                Self::endpoint_requires_disconnect_fold(
                    endpoint.is_running(),
                    endpoint.peer_connect_status_has_disconnect(),
                )
            });
            #[cfg(feature = "hot-join")]
            let no_join_in_flight = Self::no_hot_join_in_flight(
                self.hot_join.pending_reactivation.is_none(),
                self.hot_join.joining.is_empty(),
                self.hot_join.npeer.is_none(),
            );
            #[cfg(not(feature = "hot-join"))]
            let no_join_in_flight = true;
            local_clean && !gossiped_disconnect && no_join_in_flight
        };
        if healthy_mesh_view
            && self.coordinated_drop.active.is_none()
            && self.coordinated_drop.deferred_prepares.is_empty()
            && self.coordinated_drop.queued.is_empty()
            && self.coordinated_drop.committed.is_empty()
            && self.coordinated_drop.halted_targets.is_empty()
        {
            return false;
        }
        #[cfg(test)]
        {
            self.disconnect_fold_runs
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let mut changed = false;

        // Lazily captured immediately before the first mutation. One update
        // can apply several endpoint folds, so every later failure must retain
        // the prefix safe before the first fold. Keeping this lazy avoids a
        // second full confirmed-frame mesh fold on every healthy advance.
        let mut confirmed_before_disconnects = None;
        let mut propagated_by_addr: BTreeMap<T::Address, BTreeMap<PlayerHandle, Frame>> =
            BTreeMap::new();
        let mut representative_by_addr: BTreeMap<T::Address, PlayerHandle> = BTreeMap::new();
        let mut newly_disconnected_by_addr: BTreeMap<T::Address, bool> = BTreeMap::new();

        for handle_idx in 0..self.num_players {
            let handle = PlayerHandle::new(handle_idx);

            // D14 ownership shield. While a coordinated removal is preparing,
            // raw disconnected gossip is evidence for the transaction, never
            // permission to run the legacy immediate/mining path. After commit,
            // the certificate's non-retracting cut is immutable for that target
            // generation: stale lower gossip cannot re-roll the frozen value or
            // rewrite already exposed history.
            if self
                .coordinated_drop
                .active
                .as_ref()
                .is_some_and(|attempt| {
                    attempt
                        .targets
                        .iter()
                        .any(|target| usize::from(target.handle) == handle_idx)
                })
            {
                continue;
            }
            if self
                .coordinated_drop
                .deferred_prepares
                .iter()
                .any(|deferred| {
                    deferred
                        .prepare
                        .targets
                        .iter()
                        .any(|target| usize::from(target.handle) == handle_idx)
                })
            {
                continue;
            }
            if self.coordinated_drop.queued.contains(&handle) {
                continue;
            }
            if self.coordinated_drop.halted_targets.contains(&handle) {
                continue;
            }
            if let Some(fence) = self.coordinated_drop.committed.get(&handle) {
                if let Some(status) = self.local_connect_status.get_mut(handle_idx) {
                    if status.disconnected {
                        if status.last_frame != fence.cut {
                            status.last_frame = fence.cut;
                            changed = true;
                        }
                        continue;
                    }
                }
            }

            // N-peer reactivation shield — REOPENED attempts only (session-33
            // round-5 review Finding 1). While this survivor holds the
            // REOPENED attempt for `handle`, the attempt owns the slot's
            // status: the paused coordinator (and any not-yet-reopened
            // survivor) keeps gossiping the slot's pre-attempt `disconnected`
            // state until the attempt concludes, and folding that stale
            // gossip here would re-apply the drop and re-freeze the
            // just-reopened LIVE slot, wedging the attempt.
            //
            // Both windows, both worlds:
            // - PRE-reopen (NOT skipped): the slot is still frozen +
            //   disconnected, and the freeze-frame convergence re-adjust IS
            //   the correctness mechanism — survivors freeze a dying peer's
            //   slot at different frames, and the global-min mine-down +
            //   frozen-value re-roll + gap re-simulation are what make the
            //   mesh's `(f0, v0)` uniform. Skipping it here (the pre-round-5
            //   filter) deferred the re-adjust while the slot's
            //   confirmed-fold exclusion stood, letting this survivor confirm
            //   the un-converged gap with receipts no other peer serves
            //   (silent confirmed divergence in committed worlds) and arming
            //   the deferred mine-down against already-confirmed history (the
            //   `WrongSavedFrame` wedge in aborted ones). The acceptance-time
            //   convergence gate (`handle_reactivate_directive`) makes a
            //   pending-held re-adjust unreachable on a full mesh; if one
            //   lands anyway (the documented N>=4 fold-pruning relay class —
            //   a lowering relayed through a peer this session cannot fold),
            //   the dedicated arm below applies the convergence WITHOUT the
            //   generic endpoint teardown and refreshes the pending's
            //   captured pre-freeze snapshot, so a later abort restores the
            //   CONVERGED freeze (`converge_reserved_slot_freeze`).
            // - REOPENED (skipped): in a committed world the commit re-seeds
            //   `{connected, F - 1}` mesh-wide and the freeze era is over; in
            //   an aborted world the restore re-asserts the (refreshed)
            //   captured freeze and the next pending-free call of this fold
            //   re-derives any convergence the reopened window deferred —
            //   recompute-per-call, nothing latched. Residual (documented): a
            //   lowering that first arrives DURING the reopened window
            //   requires the same N>=4 relay double-failure (acceptance was
            //   convergence-gated and full-mesh claims are monotone-down),
            //   and its post-restore re-adjust then targets confirmed history
            //   — the identical wedge the relay residual produces through the
            //   generic disconnect path with no attempt involved.
            #[cfg(feature = "hot-join")]
            if self
                .hot_join
                .pending_reactivation
                .as_ref()
                .is_some_and(|pending| pending.reopened && pending.handle == handle)
            {
                continue;
            }

            let mut queue_connected = true;
            let mut queue_min_confirmed = Frame::new(i32::MAX);

            // check all player connection status for every remote player
            //
            // Fold alignment (N-peer hot-join): like
            // `remote_slot_confirmed_bound`, this fold skips reserved hot-join
            // endpoints. A reserved (or N-peer rearmed) endpoint that reaches
            // `Running` before its joiner activates holds a freshly reset
            // `{connected, NULL}` status cache for EVERY slot; folding it would
            // block `queue_connected` from ever flipping (vetoing mesh
            // disconnect agreement) AND mine `queue_min_confirmed` down to
            // `NULL` (corrupting the converged freeze frame). For 2-peer
            // topologies the skip is outcome-identical: the only remote
            // endpoint being reserved leaves the fold empty, so
            // `queue_connected` keeps its `true` initializer — exactly what
            // folding the reserved endpoint's all-connected default produced.
            for endpoint in self.player_reg.remotes.values() {
                if !endpoint.is_running() {
                    continue;
                }
                #[cfg(feature = "hot-join")]
                if self.hot_join.endpoint_is_reserved(endpoint) {
                    continue;
                }
                let con_status = endpoint.peer_connect_status(handle);
                let connected = !con_status.disconnected;
                let min_confirmed = con_status.last_frame;

                queue_connected = queue_connected && connected;
                queue_min_confirmed = std::cmp::min(queue_min_confirmed, min_confirmed);
            }

            // check our local info for that player
            let Some(status) = self.local_connect_status.get(handle_idx) else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::InternalError,
                    "Invalid player index {} when checking connection status - skipping",
                    handle_idx
                );
                continue;
            };
            let local_connected = !status.disconnected;
            let local_min_confirmed = status.last_frame;

            if local_connected {
                queue_min_confirmed = std::cmp::min(queue_min_confirmed, local_min_confirmed);
            }

            if !queue_connected {
                // check to see if the remote disconnect is further back than we have disconnected that player.
                // If so, we need to re-adjust. This can happen when we e.g. detect our own disconnect at frame n
                // and later receive a disconnect notification for frame n-1.
                if local_connected || local_min_confirmed > queue_min_confirmed {
                    // A reserved hot-join slot (the coordinator's rearmed
                    // slot, a survivor's accepted-or-cancelled attempt slot)
                    // converges WITHOUT the generic endpoint teardown: the
                    // slot's registry endpoint is the (re-)armed JOINER
                    // channel, and `disconnect()`ing it would brick the
                    // slot's rejoinability (terminal state, and the Suppress
                    // re-adjust path never re-arms). The pre-reopen-pending
                    // case is the same route (acceptance reserves the slot).
                    // See `converge_reserved_slot_freeze`.
                    #[cfg(feature = "hot-join")]
                    if self.hot_join.reserved_slots.contains(&handle)
                        || self
                            .hot_join
                            .pending_reactivation
                            .as_ref()
                            .is_some_and(|pending| !pending.reopened && pending.handle == handle)
                    {
                        if confirmed_before_disconnects.is_none() {
                            confirmed_before_disconnects = Some(self.confirmed_frame());
                        }
                        self.converge_reserved_slot_freeze(handle, queue_min_confirmed);
                        changed = true;
                        continue;
                    }
                    let Some(PlayerType::Remote(addr)) = self.player_reg.handles.get(&handle)
                    else {
                        continue;
                    };
                    propagated_by_addr
                        .entry(addr.clone())
                        .or_default()
                        .insert(handle, queue_min_confirmed);
                    representative_by_addr.entry(addr.clone()).or_insert(handle);
                    newly_disconnected_by_addr
                        .entry(addr.clone())
                        .and_modify(|newly_disconnected| {
                            *newly_disconnected = *newly_disconnected || local_connected;
                        })
                        .or_insert(local_connected);
                }
            }
        }

        for (addr, overrides) in &propagated_by_addr {
            let Some(&representative) = representative_by_addr.get(addr) else {
                // The two maps are populated together earlier in this function.
                // Unreachable by construction: `propagated_by_addr` and
                // `representative_by_addr` are filled in the same iteration.
                // Reaching here therefore means private registry state was
                // corrupted; fail closed rather than silently dropping the
                // disconnect.
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Missing representative handle for propagated disconnect at {:?}",
                    addr
                );
                let confirmed_ceiling =
                    *confirmed_before_disconnects.get_or_insert_with(|| self.confirmed_frame());
                self.enter_fail_closed_disconnect_state_at(confirmed_ceiling);
                continue;
            };
            let event_policy = if newly_disconnected_by_addr
                .get(addr)
                .copied()
                .unwrap_or(false)
            {
                DisconnectEventPolicy::Emit
            } else {
                DisconnectEventPolicy::Suppress
            };
            let confirmed_ceiling =
                *confirmed_before_disconnects.get_or_insert_with(|| self.confirmed_frame());
            changed = true;
            if let Err(e) = self.disconnect_player_with_policy(
                representative,
                Some(overrides),
                self.disconnect_behavior,
                event_policy,
                GracefulDropFailurePolicy::DisconnectAndHalt,
                RemoteDisconnectNotification::Silent,
            ) {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Failed to apply propagated disconnect for endpoint at {:?}: {}",
                    addr,
                    e
                );
                // Fail closed: disconnect knowledge has been observed but could
                // not be fully applied. Returning to Synchronizing prevents
                // subsequent `advance_frame()` calls from continuing the
                // simulation as if every peer were still healthy.
                self.enter_fail_closed_disconnect_state_at(confirmed_ceiling);
            }
        }
        changed
    }

    /// Gather average frame advantage from each remote player endpoint and return the maximum.
    fn max_frame_advantage(&self) -> i32 {
        let mut interval = i32::MIN;
        for endpoint in self.player_reg.remotes.values() {
            for &handle in endpoint.handles().iter() {
                let Some(status) = self.local_connect_status.get(handle.as_usize()) else {
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::InternalError,
                        "Invalid player handle {} when checking frame advantage - skipping",
                        handle
                    );
                    continue;
                };
                if !status.disconnected {
                    interval = std::cmp::max(interval, endpoint.average_frame_advantage());
                }
            }
        }

        // if no remote player is connected
        if interval == i32::MIN {
            interval = 0;
        }

        interval
    }

    fn check_wait_recommendation(&mut self) {
        self.frames_ahead = self.max_frame_advantage();
        if self.sync_layer.current_frame() > self.next_recommended_sleep
            && self.frames_ahead >= MIN_RECOMMENDATION as i32
        {
            self.next_recommended_sleep = self.sync_layer.current_frame() + RECOMMENDATION_INTERVAL;
            // frames_ahead is guaranteed to be >= MIN_RECOMMENDATION (positive), so try_into should succeed.
            // Using unwrap_or(0) as defense-in-depth; 0 effectively skips the recommendation.
            let skip_frames = self.frames_ahead.try_into().unwrap_or(0);
            self.enqueue_event(FortressEvent::WaitRecommendation { skip_frames });
            self.metrics.record_wait_recommendation();
        }
    }

    fn check_last_saved_state(
        &mut self,
        last_saved: Frame,
        confirmed_frame: Frame,
        requests: &mut RequestVec<T>,
    ) -> Result<(), FortressError> {
        // in sparse saving mode, we need to make sure not to lose the last saved frame
        if self.sync_layer.current_frame() - last_saved >= self.max_prediction as i32 {
            // check if the current frame is confirmed, otherwise we need to roll back
            if confirmed_frame >= self.sync_layer.current_frame() {
                // the current frame is confirmed, save it
                requests.push(self.sync_layer.save_current_state());
            } else {
                // roll back to the last saved state, resimulate and save on the way
                self.adjust_gamestate(last_saved, confirmed_frame, requests)?;
            }

            // after all this, we should have saved the confirmed state
            let expected_saved_frame =
                std::cmp::min(confirmed_frame, self.sync_layer.current_frame());
            if confirmed_frame != Frame::NULL
                && self.sync_layer.last_saved_frame() != expected_saved_frame
            {
                // Reachable residual (sparse save mode only): when a
                // gossip-lowered confirmed frame sits below the resolved
                // rollback target (itself clamped up to the prediction-window
                // floor), the re-simulation loop never reaches
                // `expected_saved_frame`, so no save lands and the invariant
                // reports. Frames below the floor are the documented
                // discard-before-convergence residual; the session stays live.
                // The suite does not construct this sequence (see
                // `scripts/simulation/violation_census.py`).
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::StateManagement,
                    "last_saved_frame mismatch after check_last_saved_state: expected={}, actual={}",
                    expected_saved_frame,
                    self.sync_layer.last_saved_frame()
                );
            }
        }
        Ok(())
    }

    fn resolve_disconnect_handle(
        &self,
        player_handles: &[PlayerHandle],
        addr: &T::Address,
    ) -> Option<PlayerHandle> {
        // Prefer explicit remote handles from the event payload to preserve
        // rollback semantics for remote disconnects.
        player_handles
            .iter()
            .copied()
            .rfind(|handle| {
                matches!(
                    self.player_reg.handles.get(handle),
                    Some(PlayerType::Remote(_))
                )
            })
            // Then accept any non-local handle carried by the event payload.
            .or_else(|| {
                player_handles.iter().rev().copied().find(|handle| {
                    matches!(
                        self.player_reg.handles.get(handle),
                        Some(PlayerType::Remote(_) | PlayerType::Spectator(_))
                    )
                })
            })
            // Finally, fall back to registry lookup by endpoint address.
            // If both a remote and spectator share the same address, avoid
            // guessing the target when payload handles are missing.
            .or_else(|| {
                let mut first_remote = None;
                let mut first_spectator = None;

                for handle in self.player_reg.handles_by_address_iter(addr) {
                    match self.player_reg.handles.get(&handle) {
                        Some(PlayerType::Remote(_)) if first_remote.is_none() => {
                            first_remote = Some(handle);
                        },
                        Some(PlayerType::Spectator(_)) if first_spectator.is_none() => {
                            first_spectator = Some(handle);
                        },
                        _ => {},
                    }
                }

                match (first_remote, first_spectator) {
                    (Some(remote), None) => Some(remote),
                    (None, Some(spectator)) => Some(spectator),
                    (Some(_), Some(_)) | (None, None) => None,
                }
            })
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
    /// reference the local slot) and are dropped at trace level instead of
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
                let confirmed_before_disconnect = self.confirmed_frame();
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
                    // `send_input` and raise an internal disconnect on every frame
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
                        // dropped at trace level. Everything else keeps
                        // Error severity (see
                        // `input_below_hot_join_activation_floor`).
                        #[cfg(feature = "hot-join")]
                        if self.input_below_hot_join_activation_floor(player, input.frame) {
                            trace!(
                                "Ignoring remote input for player {} at frame {} (expected {}): below the hot-join activation floor (the pre-activation window legitimately replays frames the snapshot/freeze machinery already covers)",
                                player,
                                input.frame,
                                expected_frame
                            );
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
                            trace!(
                                "Ignoring duplicate remote input for player {} at frame {} (receipt high-water {})",
                                player,
                                input.frame,
                                current_remote_frame
                            );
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
                        let confirmed_before_failure = self.confirmed_frame();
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
                for remote in self.player_reg.remotes.values_mut() {
                    let mut checked_frames = Vec::new();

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

                    for frame in checked_frames {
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

                if frame_to_send <= self.sync_layer.last_confirmed_frame()
                    && frame_to_send <= self.sync_layer.last_saved_frame()
                {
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
                    // advanced (the advance happens only inside the
                    // `if let Some(checksum)` block below), so the same frame is
                    // re-attempted next `advance_frame` once the cell has been
                    // re-simulated with the dropped slot frozen at the agreed frame.
                    // Bounded: `disconnect_frame` is non-null only on a frame
                    // actively processing a drop (F8's clamp makes `adjust_gamestate`
                    // infallible, so the clear at the end of `advance_frame` is
                    // reliable), so this never permanently stalls checksum sending.
                    if !self.disconnect_frame.is_null() && frame_to_send >= self.disconnect_frame {
                        return;
                    }

                    let Some(cell) = self.sync_layer.saved_state_by_frame(frame_to_send) else {
                        // This shouldn't happen if frame is within confirmed and saved range
                        report_violation!(
                            ViolationSeverity::Warning,
                            ViolationKind::StateManagement,
                            "Cell not found for frame {} in check_checksum_send_interval (confirmed={}, saved={}) - skipping checksum",
                            frame_to_send,
                            self.sync_layer.last_confirmed_frame(),
                            self.sync_layer.last_saved_frame()
                        );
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

                    if let Some(checksum) = cell.checksum() {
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
