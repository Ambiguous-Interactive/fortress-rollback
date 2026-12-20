//! UDP protocol implementation for peer-to-peer communication.
//!
//! This module contains the UDP protocol handler for managing network communication
//! between peers in a rollback networking session.

mod event;
#[cfg(feature = "trace-validation")]
mod handshake_trace;
mod input_bytes;
mod state;
mod status_runs;

pub use event::Event;
#[cfg(feature = "trace-validation")]
use handshake_trace::HandshakeTraceRecorder;
#[cfg(feature = "trace-validation")]
pub use handshake_trace::{
    HandshakeReplyDisposition, HandshakeRequestDisposition, HandshakeRequestIdDisposition,
    HandshakeTraceAction, HandshakeTraceConfig, HandshakeTraceEvent, HandshakeTraceOverflow,
};
use input_bytes::{log_input_decode_error, InputBytes, InputSource};
pub use state::ProtocolState;
use status_runs::StatusRuns;

use crate::error::{allocation_failed, SerializationErrorKind};
use crate::frame_info::PlayerInput;
use crate::hash::DeterministicHasher;
use crate::metrics::{MessageKindCounts, PeerMetrics};
use crate::network::codec;
#[cfg(test)]
use crate::network::compression::try_encode;
use crate::network::compression::{decode_with_max_len_from, try_encode_with_scratch};
use crate::network::messages::{
    ChecksumReport, ConnectionStatus, DropAbort, DropBackfill, DropCommit, DropPrepare, DropReport,
    DropReportStage, FloorReply, FloorRequest, Goodbye, Input, InputAck, Message, MessageBody,
    MessageHeader, QualityReply, QualityReport, SessionConfigBlock, SyncReply, SyncRequest,
};
#[cfg(feature = "hot-join")]
use crate::network::messages::{
    JoinAborted, JoinCommitted, JoinRequest, ReactivateSlot, ReactivateSlotAck, StateSnapshot,
    StateSnapshotAck,
};
use crate::rle;
use crate::rng::{random, Pcg32, Rng, SeedableRng};
use crate::sessions::config::{validate_disconnect_timing, ProtocolConfig, SyncConfig};
use crate::telemetry::{ViolationKind, ViolationSeverity};
use crate::time_sync::{TimeSync, TimeSyncConfig};
use crate::{report_violation, safe_frame_add, safe_frame_sub};

/// Encodes one frame of inputs into `bytes`, replacing its contents and reusing
/// its capacity, and returns the frame, or `None` after reporting a violation
/// if the inputs cannot be encoded. A session encodes a frame once with this
/// and hands the bytes to every endpoint's [`UdpProtocol::send_encoded_input`],
/// instead of each endpoint encoding the same inputs again (#893). The bytes
/// are exactly those `InputBytes::try_from_inputs` produces. Callers encode
/// only once an endpoint is ready ([`UdpProtocol::ready_to_send_input`]), so a
/// failed encode never skips an endpoint's pending-output disconnect.
pub(crate) fn encode_shared_input<T: Config>(
    num_players: usize,
    inputs: &(impl InputSource<T> + ?Sized),
    bytes: &mut Vec<u8>,
) -> Option<Frame> {
    match InputBytes::encode_inputs_into::<T>(num_players, inputs, bytes) {
        Ok(frame) => Some(frame),
        Err(err) => {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "send_input failed to serialize input bytes: {:?}",
                err
            );
            None
        },
    }
}
use crate::{
    Config, DesyncDetection, FortressError, Frame, IncompatibleSessionReason, InvalidRequestKind,
    NonBlockingSocket, PlayerHandle,
};

use smallvec::SmallVec;
use std::collections::vec_deque::Drain;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::convert::TryFrom;
use std::hash::Hasher;
use std::sync::Arc;
use web_time::{Duration, Instant};

const FLOOR_ROUND_SERIAL_HALF_RANGE: u32 = 1 << 31;

/// Returns whether `candidate` is newer than `baseline` in the wrapping
/// floor-round serial space. Zero is reserved for "no round yet" and is never
/// emitted. Comparisons are unambiguous while fewer than half the serial space
/// is outstanding, which the single-pending-request protocol guarantees.
fn floor_round_seq_is_newer(candidate: u32, baseline: u32) -> bool {
    if candidate == 0 {
        return false;
    }
    if baseline == 0 {
        return true;
    }
    let distance = candidate.wrapping_sub(baseline);
    distance != 0 && distance < FLOOR_ROUND_SERIAL_HALF_RANGE
}

/// Lower bound on [`UdpProtocol::floor_request_interval`]: at most 1,000
/// `FloorRequest`s per second per relay, whatever the configured `fps` (#979).
const MIN_FLOOR_REQUEST_INTERVAL: Duration = Duration::from_millis(1);
/// Consecutive endpoint polls at one instant after which an owed [`InputAck`]
/// goes out anyway (#1035). A poll and the next advance's own poll make two,
/// so a steady loop still carries the ack on its Input; an injected clock that
/// stops, wherever it stops, or a coarse one cannot hold the ack past a third.
const INPUT_ACK_STOPPED_CLOCK_POLLS: u8 = 3;

fn next_floor_round_seq(current: u32) -> u32 {
    let next = current.wrapping_add(1);
    if next == 0 {
        1
    } else {
        next
    }
}

use super::network_stats::NetworkStats;

const UDP_HEADER_SIZE: usize = 28; // Size of IP + UDP headers
/// Conservative payload budget shared by common datagram transports.
const PORTABLE_DATAGRAM_PAYLOAD_THRESHOLD: usize = 1200;
/// Common IPv4/UDP payload ceiling under a 1500-byte path MTU.
const IPV4_UDP_PAYLOAD_FRAGMENTATION_THRESHOLD: usize = 1472;
const CONFIG_DIGEST_DOMAIN: &[u8; 8] = b"FRv1-cfg";
const HOT_JOIN_FEATURE: u32 = 1 << 0;
/// Per-endpoint D14 carrier mailbox bound, aligned with the raw receive-poll cap.
const MAX_RECEIVED_DROP_MESSAGES: usize = crate::network::MAX_RECEIVE_MESSAGES_PER_POLL;
/// Bound on outstanding sync-request IDs retained while `Synchronizing`.
///
/// A peer that never returns a matching `SyncReply` would otherwise grow this
/// set forever at one entry per retry (`sync_retry_interval`, default 200 ms).
/// Sixty-four outstanding IDs is far above the in-flight window for any
/// supported latency while keeping a stalled handshake's memory bounded.
/// Pruning the lowest ID only discards a stale request: retries continue and a
/// live reply for any retained ID still advances the handshake.
const MAX_OUTSTANDING_SYNC_REQUESTS: usize = 64;

/// One coordinated graceful-drop control message carried by a running endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DropControlMessage {
    Prepare(DropPrepare),
    Report(DropReport),
    Backfill(DropBackfill),
    Commit(DropCommit),
    Abort(DropAbort),
}

impl DropControlMessage {
    #[allow(dead_code)] // consumed by session orchestration in the next D14 layer
    fn into_body(self) -> MessageBody {
        match self {
            Self::Prepare(body) => MessageBody::DropPrepare(body),
            Self::Report(body) => MessageBody::DropReport(body),
            Self::Backfill(body) => MessageBody::DropBackfill(body),
            Self::Commit(body) => MessageBody::DropCommit(body),
            Self::Abort(body) => MessageBody::DropAbort(body),
        }
    }
}

/// The compatibility block exchanged by `SyncRequest` and `SyncReply`.
///
/// `min_compat_version` is always [`crate::PROTOCOL_VERSION`] for a locally
/// constructed block: the wire prelude rejects any other protocol version, and
/// the handshake comparison requires an exact floor match. The field is a
/// reserve for a future speak-down policy; range negotiation is not
/// implemented, so a received floor other than the active version is a
/// terminal [`IncompatibleSessionReason::ProtocolVersion`] rather than a
/// compatible downgrade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HandshakeConfig {
    min_compat_version: u8,
    features: u32,
    config: SessionConfigBlock,
    config_digest: u64,
}

impl HandshakeConfig {
    fn new(config: SessionConfigBlock) -> Self {
        let features = if cfg!(feature = "hot-join") {
            HOT_JOIN_FEATURE
        } else {
            0
        };
        let config_digest = config_digest(config, features);
        Self {
            min_compat_version: crate::PROTOCOL_VERSION,
            features,
            config,
            config_digest,
        }
    }

    const fn from_request(request: SyncRequest) -> Self {
        Self {
            min_compat_version: request.min_compat_version,
            features: request.features,
            config: request.config,
            config_digest: request.config_digest,
        }
    }

    const fn from_reply(reply: SyncReply) -> Self {
        Self {
            min_compat_version: reply.min_compat_version,
            features: reply.features,
            config: reply.config,
            config_digest: reply.config_digest,
        }
    }

    const fn request(self, random_request: u32) -> SyncRequest {
        SyncRequest {
            random_request,
            min_compat_version: self.min_compat_version,
            features: self.features,
            config: self.config,
            config_digest: self.config_digest,
        }
    }

    const fn reply(self, random_reply: u32) -> SyncReply {
        SyncReply {
            random_reply,
            min_compat_version: self.min_compat_version,
            features: self.features,
            config: self.config,
            config_digest: self.config_digest,
        }
    }

    const fn first_mismatch(self, theirs: Self) -> Option<IncompatibleSessionReason> {
        if self.min_compat_version != theirs.min_compat_version {
            return Some(IncompatibleSessionReason::ProtocolVersion {
                ours: self.min_compat_version,
                theirs: theirs.min_compat_version,
            });
        }
        if self.config.num_players != theirs.config.num_players {
            return Some(IncompatibleSessionReason::NumPlayers {
                ours: self.config.num_players,
                theirs: theirs.config.num_players,
            });
        }
        if self.config.input_bytes_per_player != theirs.config.input_bytes_per_player {
            return Some(IncompatibleSessionReason::InputWidth {
                ours: self.config.input_bytes_per_player,
                theirs: theirs.config.input_bytes_per_player,
            });
        }
        if self.config.fps != theirs.config.fps {
            return Some(IncompatibleSessionReason::Fps {
                ours: self.config.fps,
                theirs: theirs.config.fps,
            });
        }
        if self.config.max_prediction != theirs.config.max_prediction {
            return Some(IncompatibleSessionReason::MaxPrediction {
                ours: self.config.max_prediction,
                theirs: theirs.config.max_prediction,
            });
        }
        if self.config.desync_interval != theirs.config.desync_interval {
            return Some(IncompatibleSessionReason::DesyncInterval {
                ours: self.config.desync_interval,
                theirs: theirs.config.desync_interval,
            });
        }
        if self.config.queue_length != theirs.config.queue_length {
            return Some(IncompatibleSessionReason::QueueLength {
                ours: self.config.queue_length,
                theirs: theirs.config.queue_length,
            });
        }
        if self.config.pending_output_limit != theirs.config.pending_output_limit {
            return Some(IncompatibleSessionReason::PendingOutputLimit {
                ours: self.config.pending_output_limit,
                theirs: theirs.config.pending_output_limit,
            });
        }
        if self.features != theirs.features {
            return Some(IncompatibleSessionReason::Features {
                ours: self.features,
                theirs: theirs.features,
            });
        }
        if self.config_digest != theirs.config_digest {
            return Some(IncompatibleSessionReason::ConfigDigest {
                ours: self.config_digest,
                theirs: theirs.config_digest,
            });
        }
        None
    }
}

fn config_digest(config: SessionConfigBlock, features: u32) -> u64 {
    let mut hasher = DeterministicHasher::new();
    hasher.write(CONFIG_DIGEST_DOMAIN);
    hasher.write(&config.num_players.to_le_bytes());
    hasher.write(&config.input_bytes_per_player.to_le_bytes());
    hasher.write(&config.fps.to_le_bytes());
    hasher.write(&config.max_prediction.to_le_bytes());
    hasher.write(&config.desync_interval.to_le_bytes());
    hasher.write(&config.queue_length.to_le_bytes());
    hasher.write(&config.pending_output_limit.to_le_bytes());
    hasher.write(&features.to_le_bytes());
    hasher.finish()
}

fn narrow_u16(field: &'static str, value: usize) -> Result<u16, FortressError> {
    u16::try_from(value).map_err(|_err| {
        InvalidRequestKind::ConfigValueOutOfRange {
            field,
            min: 0,
            max: u64::from(u16::MAX),
            actual: u64::try_from(value).unwrap_or(u64::MAX),
        }
        .into()
    })
}

fn narrow_u32(field: &'static str, value: usize) -> Result<u32, FortressError> {
    u32::try_from(value).map_err(|_err| {
        InvalidRequestKind::ConfigValueOutOfRange {
            field,
            min: 0,
            max: u64::from(u32::MAX),
            actual: u64::try_from(value).unwrap_or(u64::MAX),
        }
        .into()
    })
}

/// UDP protocol handler for peer-to-peer communication.
///
/// # Note
///
/// This type is re-exported in [`__internal`](crate::__internal) for testing and fuzzing.
/// It is not part of the stable public API.
pub struct UdpProtocol<T>
where
    T: Config,
{
    num_players: usize,
    /// Number of local players this endpoint serializes inputs for (the width of
    /// [`last_acked_input`](Self::last_acked_input)). Retained so the endpoint can
    /// rebuild itself for a hot-join rejoin via [`rearm_for_rejoin`](Self::rearm_for_rejoin);
    /// only read under that feature, so it is gated to keep the default build's
    /// dead-code lint clean.
    #[cfg(feature = "hot-join")]
    local_players: usize,
    handles: Arc<[PlayerHandle]>,
    send_queue: VecDeque<Message>,
    event_queue: VecDeque<Event<T>>,
    /// Bounded running-state mailbox drained by session-level D14 orchestration.
    received_drop_messages: VecDeque<DropControlMessage>,
    /// Rate-limits a full-mailbox diagnostic to once per endpoint era.
    drop_mailbox_warning_sent: bool,
    /// Opt-in bounded runtime-refinement trace. Absent from normal builds.
    #[cfg(feature = "trace-validation")]
    handshake_trace: Option<HandshakeTraceRecorder>,

    // state
    state: ProtocolState,
    sync_remaining_roundtrips: u32,
    sync_random_requests: BTreeSet<u32>,
    /// Total sync requests sent (tracks retries for telemetry).
    sync_requests_sent: u32,
    /// Whether we've emitted a sync retry warning (emit only once).
    sync_retry_warning_sent: bool,
    /// Whether we've emitted a sync duration warning (emit only once).
    sync_duration_warning_sent: bool,
    /// Whether we've emitted a sync timeout event (emit only once per timeout period).
    sync_timeout_event_sent: bool,
    running_last_quality_report: Instant,
    running_last_input_recv: Instant,
    /// Whether this endpoint owes its peer an [`InputAck`] (#1035): set when
    /// an `Input` that brings at most one new frame arrives, cleared when any
    /// `Input` (whose `ack_frame` carries the same cumulative acknowledgement)
    /// or `InputAck` is queued. A batch that recovers lost frames or shows
    /// half of `pending_output_limit` unacknowledged, or a stale retry, is
    /// acked at once instead. A peer that sends an `Input` every frame sends
    /// no ack alone, however often it polls on a clock that moves between
    /// polls (#1042); one that sends none (at
    /// the prediction limit, in lockstep, or a spectator) sends it from `poll`
    /// once it has been owed for [`Self::input_ack_delay`] and its own next
    /// `Input` is overdue (see [`Self::own_input_overdue`]), for half the
    /// retry interval in any case, or for [`INPUT_ACK_STOPPED_CLOCK_POLLS`]
    /// consecutive polls at one instant.
    input_ack_owed: bool,
    /// Consecutive polls at one instant that have seen the current owed ack
    /// (0 until a poll first sees it), the instant of the last of them, and
    /// the time of the first poll that saw the ack.
    input_ack_owed_polls: u8,
    input_ack_last_poll: Instant,
    input_ack_owed_since: Instant,
    /// When this endpoint last queued an `Input`, the cadence an owed ack
    /// waits on (#1042). `None` until the first one.
    last_input_queued: Option<Instant>,
    disconnect_notify_sent: bool,
    disconnect_event_sent: bool,

    // constants
    disconnect_timeout: Duration,
    disconnect_notify_start: Duration,
    shutdown_started_at: Instant,
    fps: usize,
    conn_id: u32,

    // sync configuration
    sync_config: SyncConfig,
    local_handshake: HandshakeConfig,
    handshake_failed: Option<IncompatibleSessionReason>,

    // protocol configuration
    protocol_config: ProtocolConfig,

    // the other client
    peer_addr: T::Address,
    remote_conn_id: u32,
    peer_connect_status: Vec<ConnectionStatus>,
    /// Monotone latch: true once any cached peer view ever reported a slot
    /// disconnected. Reset only when the endpoint is rebuilt (`rearm_for_rejoin`
    /// constructs a fresh endpoint). The session's per-advance disconnect fold
    /// uses it to skip the full-mesh scan while every view is healthy.
    peer_connect_status_has_disconnect: bool,
    /// How many [`Self::peer_connect_status`] entries are disconnected, kept
    /// exact at every write so the session's relay gate (#995) can compare
    /// this endpoint's disconnected set with its settled drops without a
    /// per-slot scan. [`Self::peer_disconnected_count`] checks it in debug
    /// builds.
    peer_disconnected_count: usize,
    /// Test-only: number of `classify_ack_frame` calls, proving `on_input`
    /// classifies a piggybacked ack exactly once.
    #[cfg(test)]
    ack_classifications: std::sync::atomic::AtomicU64,
    /// Last per-packet connect-status snapshot shared with decoded `Event::Input`s.
    ///
    /// Every input frame decoded from one packet observes the same immutable
    /// status array. Keeping the most recent `Arc` and reusing it while the
    /// incoming statuses are unchanged saves an allocation for packets that
    /// repeat the previous gossip, such as resends. A packet with new frames
    /// usually advances some `last_frame`, so it still builds a new snapshot.
    /// Only endpoints that opted in build one at all (#899).
    peer_connect_status_snapshot: Option<Arc<[ConnectionStatus]>>,
    /// Whether `Event::Input` carries a connect-status snapshot. Only the
    /// spectator's host endpoints read it, so they opt in with
    /// [`Self::enable_input_connect_status_snapshots`]; P2P endpoints skip the
    /// per-packet `Arc` (#899).
    input_connect_status_snapshots: bool,
    /// The newest frame `on_input` may accept from this endpoint, or `None`
    /// for no limit. A spectator sets it on each host endpoint every poll to
    /// the last frame its staging ring can hold without overwriting a frame it
    /// has not resolved yet (#1147). A frame above it is neither staged nor
    /// acked, so the host keeps it pending and sends it again. P2P endpoints
    /// never set it.
    input_receive_ceiling: Option<Frame>,

    // ---- floor-round (double-failure-relay connected-relay reorder fix, S55) ----
    // A relay reports its per-slot pessimistic floor (the `min` over its own
    // receipt/freeze and every source it still folds, surfacing a departed
    // global-min origin's low) through a sequence-numbered request/response round
    // (`FloorRequest`/`FloorReply`) the observer re-issues periodically while in
    // the relay topology — NOT via the `Input`-gossip cache an out-of-order
    // packet could clobber stale-HIGH (verified-sound mode `AsyncAckSoundRoundSeq`
    // in `specs/tla/DoubleFailureRelay.tla`).
    /// This endpoint's cache of the peer's per-slot pessimistic floors as
    /// reported in its latest ACCEPTED [`FloorReply`] — the **dedicated,
    /// reorder-immune reply channel** (`roundFloor`). Parallel to
    /// [`Self::peer_connect_status`] (index = handle, length `num_players`),
    /// `Frame::NULL`-seeded. Written ONLY by [`Self::on_floor_reply`] for an
    /// ACCEPTED reply — one whose `round_seq` is strictly newer in serial order
    /// than the latest accepted ([`Self::floor_reply_seq`]), is not serial-newer
    /// than the latest request issued ([`Self::floor_request_seq`]), and reports
    /// a floor for every slot.
    /// A reordered stale reply (older/equal `round_seq`), an unsolicited one
    /// (`round_seq` beyond any issued request), or a short/incomplete `floors`
    /// vector is dropped — which is what keeps this cache reorder-immune and
    /// prevents a partial reply from leaving a slot reading a stale prior round.
    /// An accepted reply (its length checked first) fully rewrites every slot.
    round_floor: Vec<Frame>,
    /// Wrapping per-request serial number, bumped on every outgoing
    /// [`FloorRequest`] ([`Self::send_floor_request`]) and stamped on it. Zero is
    /// reserved for "none yet"; after [`u32::MAX`] the next serial is one.
    /// Half-range serial comparison keeps post-wrap replies ordered and rejects
    /// reordered pre-wrap packets.
    floor_request_seq: u32,
    /// The `round_seq` of the latest ACCEPTED [`FloorReply`] (`0` = none yet).
    /// `round_floor` always holds the floors of this reply.
    floor_reply_seq: u32,
    /// The [`Self::floor_request_seq`] value snapshotted at the most recent
    /// prune ([`Self::reset_floor_freshness`]). An accepted reply makes the
    /// round **post-prune fresh** when its `round_seq` is serial-newer than
    /// `floor_prune_seq`, i.e. it answers a request issued after the prune and
    /// so captures the relay's settled floor. Freshness is decided by the
    /// first accepted reply serial-newer than the prune, while the gap is
    /// small; see [`Self::floor_round_fresh`].
    floor_prune_seq: u32,
    /// The spec's `ackFresh`: set when [`Self::on_floor_reply`] accepts a
    /// reply that postdates the latest prune, cleared by every prune. Latching
    /// it, rather than re-comparing `floor_reply_seq` with the fixed
    /// `floor_prune_seq` on every poll, keeps an answering relay fresh after
    /// more than half the u32 serial space of rounds (#989).
    floor_round_fresh: bool,
    /// Set every poll by [`Self::set_floor_request_needed`]: `true` when the
    /// session is in the relay topology and this endpoint is a folded relay. While set,
    /// `poll` issues a [`FloorRequest`] about once per frame, without waiting
    /// for earlier replies (#979) — issued
    /// CONTINUOUSLY (not stopped once fresh) so the cached floor tracks the
    /// relay's advancing pessimistic floor for live slots rather than freezing at
    /// the first post-prune reply (which would pin live-slot confirmation in a
    /// capped mesh).
    floor_request_needed: bool,
    /// Last time a [`FloorRequest`] was sent; spaces requests by
    /// [`Self::floor_request_interval`] (a dedicated timer so quality reports /
    /// keepalives do not starve it).
    last_floor_request_time: Instant,
    /// A received [`FloorRequest`]'s `round_seq`, recorded by
    /// [`Self::on_floor_request`] and drained by the session (which computes
    /// `pessimistic_floors` and answers via [`Self::send_floor_reply`]).
    /// Highest-seq-wins: a newer request supersedes an undrained older one
    /// regardless of arrival order, so a reordered stale `FloorRequest` cannot
    /// clobber a higher pending one.
    pending_floor_request: Option<u32>,
    /// Whether this endpoint was [`is_running`](Self::is_running) at the previous
    /// [`detect_prune_transition`](Self::detect_prune_transition) poll. The
    /// session reads a `true → false` flip as a prune (running→pruned) and resets
    /// every endpoint's floor freshness. Seeded `false` (endpoints start
    /// non-running).
    floor_round_was_running: bool,

    // input compression
    pending_output: VecDeque<InputBytes>,
    /// On a spectator link, the connect-status each frame of `pending_output`
    /// was queued with, so a re-send keeps each frame's own (#1097). Empty on
    /// a player link, whose re-sends carry the current status.
    pending_status_runs: StatusRuns,
    /// Reusable XOR-delta scratch for [`Self::send_pending_output_with_decoded_byte_cap`]
    /// and the connect-status nudge. Cleared per encode and kept across sends so
    /// the intermediate delta buffer is not reallocated every packet.
    encode_scratch: Vec<u8>,
    last_acked_input: InputBytes,
    /// The buffers of the references acks replaced, reused by
    /// [`Self::send_encoded_input`] so a warmed send copies the session's
    /// shared encoding without allocating (#893). An ack that retires `k`
    /// frames keeps all `k` buffers, so the `k` sends after it reuse them
    /// (#1094). Bounded: at most `pending_output_limit` buffers, each one
    /// frame of input long, and the list keeps its storage between acks.
    spare_input_buffers: Vec<Vec<u8>>,
    max_prediction: usize,
    recv_inputs: BTreeMap<Frame, InputBytes>,
    /// The blank input a remote batch flagged
    /// [`blank_reference`](Input::blank_reference) decodes against, built
    /// once at construction (#1074).
    recv_blank_reference: Vec<u8>,

    // connect-status nudge (see `send_connect_status_nudge`)
    /// When `true` (set by the session each poll via
    /// [`set_connect_status_nudge`](Self::set_connect_status_nudge)), this
    /// endpoint keeps gossiping the session's connect status even when
    /// input-idle, by re-sending a status-bearing duplicate `Input` message on
    /// the keepalive cadence. The session enables it while it holds a locally
    /// disconnected player slot whose drop is not yet mesh-agreed, and clears
    /// it as soon as the mesh agrees (or the slot reconnects).
    connect_status_nudge: bool,
    /// Last time a connect-status nudge was sent. A dedicated timer (rather
    /// than reusing `last_send_time`) because quality reports — whose default
    /// interval equals the keepalive interval — refresh `last_send_time` on
    /// every cycle and would otherwise starve the bare-keepalive branch (and
    /// any nudge hooked on it) indefinitely.
    last_nudge_time: Instant,
    /// Monotonic observation bit set only after a connect-status nudge has been
    /// successfully built and queued. Ordinary and retransmitted inputs do not
    /// touch it.
    connect_status_nudge_sent_seen: bool,
    /// Last time a REAL `Input` message (fresh send or pending retransmission,
    /// not a nudge) was queued. The nudge is an input-idle SUBSTITUTE: while
    /// genuine input traffic flows it must stay completely silent so enabling
    /// the flag changes nothing about an actively-advancing session's packet
    /// stream (and therefore cannot perturb gossip-race resolutions that
    /// in-flight Input packets would have decided). Tracked separately from
    /// `last_send_time`, which control traffic also refreshes.
    last_input_send_time: Instant,

    // time sync
    time_sync_layer: TimeSync,
    /// Retained so the endpoint can rebuild its `TimeSync` for a hot-join rejoin
    /// via [`rearm_for_rejoin`](Self::rearm_for_rejoin); only read under that
    /// feature, so it is gated to keep the default build's dead-code lint clean.
    #[cfg(feature = "hot-join")]
    time_sync_config: TimeSyncConfig,
    local_frame_advantage: i32,
    remote_frame_advantage: i32,

    // network
    /// The instant when synchronization started, used for elapsed time calculations.
    /// Using Instant (monotonic clock) instead of wall-clock time ensures reliable
    /// duration measurements even if the system clock is adjusted.
    stats_start_time: Instant,
    // `u64` (not `usize`) so these lifetime counters cannot wrap on 32-bit
    // targets (notably `wasm32`): a `usize` `bytes_sent` would overflow after
    // ~4 GiB of cumulative traffic and corrupt `network_stats()`.
    packets_sent: u64,
    bytes_sent: u64,
    // Per-peer receive accounting mirroring `packets_sent`/`bytes_sent`, surfaced
    // (with the send counters) via `peer_metrics()`. Wire-exact through
    // `Message::encoded_len`; same `u64` 32-bit-safety rationale as the send side.
    packets_received: u64,
    bytes_received: u64,
    // Per-`MessageKind` send/receive tallies. Each stays in lockstep with the
    // matching packet counter (one bucket increment per counted packet), so
    // `messages_*_by_kind.total() == packets_*` by construction.
    messages_sent_by_kind: MessageKindCounts,
    messages_received_by_kind: MessageKindCounts,
    // Cumulative raw (pre-compression) and encoded (post-compression) input bytes
    // batched into `Input` packets, for realized-compression accounting.
    input_bytes_pre_compression: u64,
    input_bytes_post_compression: u64,
    // Logical messages at or above the conservative 1200-byte cross-transport
    // budget and the 1472-byte IPv4 fragmentation boundary. Count every
    // occurrence but diagnose each threshold once per endpoint era.
    portability_risk_messages_sent: u64,
    portability_warning_sent: bool,
    fragmentation_risk_messages_sent: u64,
    /// See [`PeerMetrics::inputs_held_past_activation`].
    inputs_held_past_activation: u64,
    /// See [`PeerMetrics::messages_dropped_after_shutdown`].
    messages_dropped_after_shutdown: u64,
    /// See [`PeerMetrics::messages_dropped_stale_connection`].
    messages_dropped_stale_connection: u64,
    /// See [`PeerMetrics::messages_dropped_out_of_state`].
    messages_dropped_out_of_state: u64,
    /// See [`PeerMetrics::floor_replies_superseded`].
    floor_replies_superseded: u64,
    /// See [`PeerMetrics::floor_messages_rejected`].
    floor_messages_rejected: u64,
    fragmentation_alarm_sent: bool,
    round_trip_time: u128,
    /// Origin instant for quality-report `ping` timestamps, captured from the
    /// protocol clock at endpoint construction. The peer echoes `ping` back
    /// verbatim ([`Self::on_quality_report`]), so timestamps are only ever
    /// compared against this endpoint's own clock — a session-local monotonic
    /// origin is sufficient. Deriving it from [`Self::now`] honors an injected
    /// [`ProtocolConfig::clock`] (deterministic simulation) and is immune to
    /// the wall-clock adjustments (NTP steps, VM snapshot restores) that could
    /// corrupt RTT when this was derived from `SystemTime`.
    ping_epoch_base: Instant,
    last_send_time: Instant,
    last_recv_time: Instant,

    // debug desync
    /// Pending peer-reported checksums. Hard-capped at
    /// [`ProtocolConfig::max_checksum_history`] entries regardless of the order
    /// in which report frames arrive (the report frame is peer-controlled).
    pub(crate) pending_checksums: BTreeMap<Frame, u128>,
    /// Basis token attached to each pending checksum report. Kept in a
    /// parallel map so direct test fixtures that insert only a checksum keep
    /// the unrewritten (`0`) basis.
    pub(crate) pending_checksum_basis_tokens: BTreeMap<Frame, u64>,
    /// Highest frame at which a checksum this peer sent matched our local
    /// checksum history. Per-peer so that verification against one remote does
    /// not leak into another remote's sync verdict (an N>=3 logical error if it
    /// were session-global). `None` until the first matching checksum.
    pub(crate) last_verified_frame: Option<Frame>,
    /// Earliest confirmed frame at which this peer's checksum did NOT match our
    /// local history, together with both compared values. A confirmed-frame
    /// mismatch is a permanent divergence in the trusted-peer model, so
    /// [`P2PSession::sync_health`] must keep reporting it instead of falling
    /// back to `InSync` from a stale earlier match. Per-peer for the same
    /// reason as `last_verified_frame`.
    ///
    /// [`P2PSession::sync_health`]: crate::P2PSession::sync_health
    pub(crate) checksum_mismatch_frame: Option<(Frame, u128, u128)>,
    /// Number of confirmed frames at which this peer's checksum did NOT match
    /// our local history (the per-peer persistence signal behind B3 trust
    /// downgrade). Monotonic (saturating), per-peer (never leaks across
    /// remotes). On a confirmed frame a mismatch is a genuine state divergence
    /// in the trusted-peer model; in an untrusted deployment a single one may be
    /// a malicious/buggy peer's one-off bad checksum, so a count that climbs is
    /// what marks a peer whose state *persistently* disagrees. Counted per
    /// confirmed frame, so one divergence spanning many frames increments many
    /// times. The library does NOT auto-eject on this — with two endpoints it
    /// cannot tell which side is wrong — it only surfaces it (one advisory
    /// WARNING at `CHECKSUM_MISMATCH_TRUST_DOWNGRADE_THRESHOLD`, plus
    /// `P2PSession::peer_checksum_mismatch_count` for the raw value).
    pub(crate) checksum_mismatch_count: u32,
    desync_detection: DesyncDetection,

    /// Optional deterministic RNG for protocol randomness.
    ///
    /// When set (via `ProtocolConfig::protocol_rng_seed`), this RNG is used for
    /// generating connection IDs and sync request IDs, enabling fully reproducible
    /// protocol behavior. When `None`, the thread-local RNG is used instead.
    protocol_rng: Option<Pcg32>,

    // hot-join (chunk 5 orchestration drives these; last-writer-wins)
    /// A `JoinRequest`'s requested slot received from the peer, awaiting drain.
    #[cfg(feature = "hot-join")]
    pending_join_request: Option<usize>,
    /// A `StateSnapshot` received from the peer, awaiting drain.
    #[cfg(feature = "hot-join")]
    received_snapshot: Option<StateSnapshot>,
    /// The frame from a received `StateSnapshotAck`, awaiting drain.
    #[cfg(feature = "hot-join")]
    received_snapshot_ack: Option<Frame>,
    /// A `ReactivateSlot` received from the peer, awaiting drain.
    #[cfg(feature = "hot-join")]
    received_reactivate_slot: Option<ReactivateSlot>,
    /// A `ReactivateSlotAck` received from the peer, awaiting drain.
    #[cfg(feature = "hot-join")]
    received_reactivate_slot_ack: Option<ReactivateSlotAck>,
    /// A `JoinCommitted` received from the peer, awaiting drain.
    #[cfg(feature = "hot-join")]
    received_join_committed: Option<JoinCommitted>,
    /// A `JoinAborted` received from the peer, awaiting drain.
    #[cfg(feature = "hot-join")]
    received_join_aborted: Option<JoinAborted>,
    /// Per-slot reactivation floor for the gossip merge: the agreed
    /// pre-activation bound (`F - 1`) of the most recent reactivation of each
    /// slot whose COMMIT this session has local evidence of, armed by
    /// [`arm_reactivation_floor`](Self::arm_reactivation_floor) and monotone
    /// (`max`) across reactivations. While armed for a slot, the merge
    /// ignores incoming `disconnected` claims whose freeze frame is STRICTLY
    /// below the floor: those are stale pre-reactivation carriers (packets in
    /// flight at the sender's status flip — every retransmit rebuilds the
    /// status at send time, so only genuinely in-flight packets can be stale)
    /// that would otherwise permanently re-stick the cache and re-drop the
    /// just-reactivated live slot. Sound threshold: every commit participant
    /// stamps its local receipt for the slot at exactly `F - 1` when it
    /// reopens, so a GENUINE post-reactivation re-drop's freeze frame — a
    /// `min` over participants' receipts — is always `>= F - 1`, while every
    /// pre-attempt claim carries the old freeze frame `f0 <= S = F - 1`.
    ///
    /// **Lifecycle (commit-evidence-only arming; session-33 round-2 review
    /// Finding 1):** the threshold theorem is valid only in COMMITTED worlds,
    /// so the floor arms exactly when this session acquires commit evidence
    /// (coordinator commit; survivor `JoinCommitted` receipt; commit-evidence
    /// implied/local close) and NEVER at the pre-commit reopen. In an aborted
    /// world the mesh's live convergence target IS the pre-attempt
    /// `f0 < F - 1` — a floor armed at reopen would filter it forever,
    /// pinning the survivor's confirmed frame at `F - 1` and stalling the
    /// whole mesh behind it. Window coverage: pre-reopen the slot is
    /// reserved/frozen at the f0 truth; from reopen to commit evidence the
    /// session's pending-reactivation shield keeps the disconnect fold off
    /// the slot (a re-stuck cache is tolerated and re-seeded at the
    /// evidence point); from commit evidence on, the floor filters; an abort
    /// restores the f0 truth with the floor still unarmed, so the genuine
    /// drop gossip re-converges. The single ambiguous corner is `f0 == F - 1`
    /// exactly (a serve opened at the very freeze frame, i.e. the coordinator
    /// never advanced between the drop and the rejoin): a stale carrier is
    /// then indistinguishable from an instant post-commit re-drop without
    /// per-slot reactivation epochs in the gossip — the same no-epoch root
    /// cause as the session-31/32 residual corners, tracked as the epoch
    /// wire-format future-work item. Bounded: `num_players` entries,
    /// validated at construction.
    #[cfg(feature = "hot-join")]
    reactivation_floor: Vec<Frame>,
    /// When `true`, `on_input` ignores incoming `Input` messages entirely (no
    /// decode, recv, ack, or `Event::Input`). A hot-joiner sets this on its host
    /// endpoint while it is still `HotJoining` so it neither processes nor *acks*
    /// the host's inputs before the snapshot defines the activation frame —
    /// acking pre-snapshot inputs would let the host trim its `pending_output`
    /// below the activation frame, permanently losing the host inputs the joiner
    /// needs after loading. Cleared once the snapshot is applied.
    #[cfg(feature = "hot-join")]
    defer_input_processing: bool,
    /// The `start_frame` of the newest non-empty `Input` that arrived while
    /// [`defer_input_processing`](Self::defer_input_processing) was set. A 2-peer
    /// host reads it as proof that its joiner has applied a snapshot: a
    /// joiner sends inputs only once it runs, and its unacked stream starts
    /// at its activation frame (#953).
    #[cfg(feature = "hot-join")]
    deferred_input_start: Option<Frame>,
    /// The activation frame of a hot-joiner that resumed `Input` processing
    /// after applying its snapshot. Until this endpoint has received an input,
    /// one that does not cover this frame (it starts past it, or ends before
    /// it) is held back and counted in
    /// [`PeerMetrics::inputs_held_past_activation`] (#1045). The sender queued
    /// its inputs from this frame at the commit, but an Input sent before that
    /// can still arrive first. Accepting one that starts later would make the
    /// stream from this frame look stale, and one that ends earlier would make
    /// it look like a gap, so the joiner could never confirm the frame.
    #[cfg(feature = "hot-join")]
    first_input_frame: Option<Frame>,
}

impl<T: Config> PartialEq for UdpProtocol<T> {
    fn eq(&self, other: &Self) -> bool {
        self.peer_addr == other.peer_addr
    }
}

/// Maximum draws before [`draw_valid_conn_id`] accepts a deterministic fallback.
///
/// A live RNG yields a v1-valid connection ID on the first draw with
/// probability `1 - 2^-16`, so the fallback is unreachable in normal operation.
/// The bound keeps a degenerate draw (a test double or a broken RNG wrapper)
/// from stalling endpoint construction forever.
const MAX_CONN_ID_DRAWS: u32 = 64;

fn draw_valid_conn_id(mut draw: impl FnMut() -> u32) -> u32 {
    let mut last = 0;
    for _ in 0..MAX_CONN_ID_DRAWS {
        last = draw();
        if super::is_valid_conn_id(last) {
            return last;
        }
    }
    // Preserve the final draw but force the low bit so the result is v1-valid:
    // nonzero with a nonzero low 16-bit half.
    last | 1
}

/// Fuzz-only helper that exercises the protocol `Input` acceptance path with
/// arbitrary packet fields while keeping construction inside this private
/// module. This is re-exported through `__internal` for `cargo fuzz`; it is not
/// part of the stable public API.
#[doc(hidden)]
pub fn fuzz_protocol_input_packet(
    start_frame: i32,
    ack_frame: i32,
    blank_reference: bool,
    peer_connect_status: &[(bool, i32)],
    bytes: &[u8],
    pending_frames: &[i32],
) {
    #[derive(Debug, Clone)]
    struct FuzzConfig;

    impl Config for FuzzConfig {
        type Input = u8;
        type State = u8;
        type Address = u16;
    }

    let protocol_config = ProtocolConfig {
        pending_output_limit: 16,
        protocol_rng_seed: Some(0),
        ..ProtocolConfig::default()
    };
    let Ok(mut protocol) = UdpProtocol::<FuzzConfig>::new(
        vec![PlayerHandle::new(0), PlayerHandle::new(1)],
        1,
        2,
        1,
        8,
        crate::input_queue::INPUT_QUEUE_LENGTH,
        Duration::from_secs(5),
        Duration::from_secs(3),
        60,
        DesyncDetection::Off,
        SyncConfig::default(),
        protocol_config,
        TimeSyncConfig::default(),
    ) else {
        return;
    };
    // Keep the snapshot cache path under fuzzing (#899).
    protocol.enable_input_connect_status_snapshots();

    protocol.state = ProtocolState::Running;
    for &frame in pending_frames
        .iter()
        .take(protocol.protocol_config.pending_output_limit)
    {
        if protocol.pending_output.len() >= protocol.protocol_config.pending_output_limit {
            break;
        }
        let mut pending_bytes = Vec::new();
        // reserve-in-loop: one fresh single-byte gap-fill buffer per pending frame (loop bounded by `pending_output_limit`).
        if pending_bytes.try_reserve_exact(1).is_err() {
            return;
        }
        pending_bytes.push(0);
        protocol.pending_output.push_back(InputBytes {
            frame: Frame::new(frame),
            bytes: pending_bytes,
        });
    }

    let mut status = Vec::new();
    if status
        .try_reserve_exact(peer_connect_status.len().min(8))
        .is_err()
    {
        return;
    }
    for &(disconnected, last_frame) in peer_connect_status.iter().take(8) {
        status.push(ConnectionStatus {
            disconnected,
            last_frame: Frame::new(last_frame),
            epoch: 0,
        });
    }

    let mut packet_bytes = Vec::new();
    let byte_limit = bytes.len().min(4096);
    if packet_bytes.try_reserve_exact(byte_limit).is_err() {
        return;
    }
    // byte_limit <= bytes.len() by construction, so `get(..byte_limit)` is always
    // Some; `unwrap_or_default()` keeps this panic-free (zero-panic policy /
    // `clippy::indexing_slicing`) rather than indexing with `[..byte_limit]`.
    packet_bytes.extend_from_slice(bytes.get(..byte_limit).unwrap_or_default());

    let body = Input {
        peer_connect_status: status,
        start_frame: Frame::new(start_frame),
        ack_frame: Frame::new(ack_frame),
        blank_reference,
        bytes: packet_bytes,
    };
    protocol.on_input(&body);

    let history_limit = protocol
        .protocol_config
        .input_history_multiplier
        .saturating_mul(protocol.max_prediction);
    assert!(
        protocol.recv_inputs.len() <= history_limit.saturating_add(1),
        "protocol input history exceeded configured bound"
    );
    assert!(
        protocol.pending_output.len() <= protocol.protocol_config.pending_output_limit,
        "protocol pending output exceeded configured bound"
    );
}

struct StagedInputFrame<I>
where
    I: Copy + Clone + PartialEq + Eq,
{
    input_data: InputBytes,
    player_inputs: SmallVec<[PlayerInput<I>; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AckDisposition {
    Apply,
    Ignore,
}

fn input_batch_decoded_byte_limit_with_cap(
    reference_len: usize,
    pending_output_limit: usize,
    decoded_byte_cap: usize,
) -> Option<usize> {
    reference_len
        .checked_mul(pending_output_limit)
        .map(|configured_limit| configured_limit.min(decoded_byte_cap))
}

fn input_batch_decoded_byte_limit(
    reference_len: usize,
    pending_output_limit: usize,
) -> Option<usize> {
    input_batch_decoded_byte_limit_with_cap(
        reference_len,
        pending_output_limit,
        rle::DEFAULT_MAX_DECODED_LEN,
    )
}

fn input_batch_len_for_limits(
    pending_len: usize,
    reference_len: usize,
    pending_output_limit: usize,
    decoded_byte_cap: usize,
) -> Option<usize> {
    if reference_len == 0 {
        return Some(0);
    }

    let max_decoded_input_bytes = input_batch_decoded_byte_limit_with_cap(
        reference_len,
        pending_output_limit,
        decoded_byte_cap,
    )?;
    let byte_limited_frames = max_decoded_input_bytes / reference_len;

    Some(
        pending_len
            .min(pending_output_limit)
            .min(byte_limited_frames),
    )
}

fn validate_default_input_wire_size<T: Config>() -> Result<usize, FortressError> {
    let input_size = codec::encoded_len(&T::Input::default()).map_err(|err| {
        report_violation!(
            ViolationSeverity::Critical,
            ViolationKind::InternalError,
            "Failed to measure default input type serialization: {}",
            err
        );
        SerializationErrorKind::EndpointCreationFailed
    })?;
    if input_size == 0 {
        return Err(SerializationErrorKind::InputSerializedSizeZero.into());
    }
    Ok(input_size)
}

fn validate_input_frame_wire_size(
    input_size: usize,
    player_count: usize,
) -> Result<usize, FortressError> {
    let frame_len = input_size.checked_mul(player_count).ok_or({
        FortressError::SerializationErrorStructured {
            kind: SerializationErrorKind::InputSerializedFrameTooLarge {
                frame_len: usize::MAX,
                max: rle::DEFAULT_MAX_DECODED_LEN,
            },
        }
    })?;
    if frame_len > rle::DEFAULT_MAX_DECODED_LEN {
        return Err(SerializationErrorKind::InputSerializedFrameTooLarge {
            frame_len,
            max: rle::DEFAULT_MAX_DECODED_LEN,
        }
        .into());
    }
    Ok(frame_len)
}

fn validate_protocol_input_wire_sizes<T: Config>(
    recv_player_num: usize,
    local_players: usize,
) -> Result<usize, FortressError> {
    let input_size = validate_default_input_wire_size::<T>()?;
    validate_input_frame_wire_size(input_size, recv_player_num)?;
    validate_input_frame_wire_size(input_size, local_players)?;
    Ok(input_size)
}

/// Polling and outbound transport for [`UdpProtocol`].
///
/// Extracted from `network/protocol/mod.rs` as a behavior-preserving module
/// split (#593). These remain inherent methods on [`UdpProtocol`].
mod transport;

impl<T: Config> UdpProtocol<T> {
    /// Internal constructor for UDP protocol handler.
    ///
    /// Note: This is an internal constructor called via SessionBuilder. The many parameters are
    /// acceptable here because users interact through the builder pattern, not this method directly.
    ///
    /// # Errors
    ///
    /// Returns a structured configuration, serialization, or allocation error
    /// if the endpoint cannot be constructed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        mut handles: Vec<PlayerHandle>,
        peer_addr: T::Address,
        num_players: usize,
        local_players: usize,
        max_prediction: usize,
        queue_length: usize,
        disconnect_timeout: Duration,
        disconnect_notify_start: Duration,
        fps: usize,
        desync_detection: DesyncDetection,
        sync_config: SyncConfig,
        protocol_config: ProtocolConfig,
        time_sync_config: TimeSyncConfig,
    ) -> Result<Self, FortressError> {
        sync_config.validate()?;
        protocol_config.validate()?;
        validate_disconnect_timing(disconnect_timeout, disconnect_notify_start)?;

        // Compute initial time using custom clock if configured, or Instant::now()
        let now = match &protocol_config.clock {
            Some(clock_fn) => clock_fn(),
            None => Instant::now(),
        };

        handles.sort_unstable();
        let recv_player_num = handles.len();
        let input_size = validate_protocol_input_wire_sizes::<T>(recv_player_num, local_players)?;
        let desync_interval = match desync_detection {
            DesyncDetection::Off => 0,
            DesyncDetection::On { interval: 0 } => {
                return Err(InvalidRequestKind::ConfigValueOutOfRange {
                    field: "desync_detection.interval",
                    min: 1,
                    max: u64::from(u32::MAX),
                    actual: 0,
                }
                .into());
            },
            DesyncDetection::On { interval } => interval,
        };
        // A spectator link advertises queue length 0 and compares neither the
        // queue length (#912) nor the pending-output limit (#1044); see
        // `SessionConfigBlock`. A player link's queue length is at least 2.
        let pending_output_limit = if queue_length == 0 {
            0
        } else {
            narrow_u32("pending_output_limit", protocol_config.pending_output_limit)?
        };
        let local_handshake = HandshakeConfig::new(SessionConfigBlock {
            num_players: narrow_u16("num_players", num_players)?,
            input_bytes_per_player: narrow_u16("input_bytes_per_player", input_size)?,
            fps: narrow_u32("fps", fps)?,
            max_prediction: narrow_u16("max_prediction", max_prediction)?,
            desync_interval,
            queue_length: narrow_u32("queue_length", queue_length)?,
            pending_output_limit,
        });

        // Initialize protocol RNG if a deterministic seed is provided
        let mut protocol_rng = protocol_config.protocol_rng_seed.map(Pcg32::seed_from_u64);

        // Generate a v1 connection ID using either deterministic or thread-local RNG.
        let conn_id = draw_valid_conn_id(|| match &mut protocol_rng {
            Some(rng) => rng.gen(),
            None => random(),
        });

        // Convert Vec to Arc<[PlayerHandle]> for cheap cloning in hot path
        let handles: Arc<[PlayerHandle]> = handles.into();

        // peer connection status
        let mut peer_connect_status = Vec::new();
        peer_connect_status
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("protocol.peer_connect_status", num_players))?;
        for _ in 0..num_players {
            peer_connect_status.push(ConnectionStatus::default());
        }

        // floor-round reply cache (double-failure-relay connected-relay reorder
        // fix), parallel to `peer_connect_status`. Seeded to `Frame::NULL` ("no
        // reply yet"), which the session fold reads as "no floor known"; the
        // hold keeps confirmation at the current confirmed frame until a fresh
        // reply lands.
        let mut round_floor = Vec::new();
        round_floor
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("protocol.round_floor", num_players))?;
        for _ in 0..num_players {
            round_floor.push(Frame::NULL);
        }

        // received input history - may fail if serialization is broken
        let mut recv_inputs = BTreeMap::new();
        let recv_blank = InputBytes::zeroed::<T>(recv_player_num)?;
        let recv_blank_reference = recv_blank.bytes.clone();
        recv_inputs.insert(Frame::NULL, recv_blank);

        // last acked input - may fail if serialization is broken
        let last_acked_input = InputBytes::zeroed::<T>(local_players)?;

        let time_sync_layer = TimeSync::try_with_config(time_sync_config)?;

        Ok(Self {
            num_players,
            #[cfg(feature = "hot-join")]
            local_players,
            handles,
            send_queue: VecDeque::new(),
            event_queue: VecDeque::new(),
            received_drop_messages: VecDeque::new(),
            drop_mailbox_warning_sent: false,
            #[cfg(feature = "trace-validation")]
            handshake_trace: None,

            // state
            state: ProtocolState::Initializing,
            sync_remaining_roundtrips: sync_config.num_sync_packets,
            sync_random_requests: BTreeSet::new(),
            sync_requests_sent: 0,
            sync_retry_warning_sent: false,
            sync_duration_warning_sent: false,
            sync_timeout_event_sent: false,
            running_last_quality_report: now,
            running_last_input_recv: now,
            input_ack_owed: false,
            input_ack_owed_polls: 0,
            input_ack_last_poll: now,
            input_ack_owed_since: now,
            last_input_queued: None,
            disconnect_notify_sent: false,
            disconnect_event_sent: false,

            // constants
            disconnect_timeout,
            disconnect_notify_start,
            shutdown_started_at: now,
            fps,
            conn_id,

            // sync configuration
            sync_config,
            local_handshake,
            handshake_failed: None,

            // protocol configuration
            protocol_config,

            // the other client
            peer_addr,
            remote_conn_id: 0,
            peer_connect_status,
            peer_connect_status_has_disconnect: false,
            peer_disconnected_count: 0,
            #[cfg(test)]
            ack_classifications: std::sync::atomic::AtomicU64::new(0),
            peer_connect_status_snapshot: None,
            input_connect_status_snapshots: false,
            input_receive_ceiling: None,

            // floor-round (double-failure-relay connected-relay reorder fix)
            round_floor,
            floor_request_seq: 0,
            floor_reply_seq: 0,
            floor_prune_seq: 0,
            floor_round_fresh: false,
            floor_request_needed: false,
            last_floor_request_time: now,
            pending_floor_request: None,
            floor_round_was_running: false,

            // input compression
            pending_output: VecDeque::new(),
            pending_status_runs: StatusRuns::default(),
            encode_scratch: Vec::new(),
            last_acked_input,
            spare_input_buffers: Vec::new(),
            max_prediction,
            recv_inputs,
            recv_blank_reference,

            // connect-status nudge
            connect_status_nudge: false,
            last_nudge_time: now,
            connect_status_nudge_sent_seen: false,
            last_input_send_time: now,

            // time sync
            time_sync_layer,
            #[cfg(feature = "hot-join")]
            time_sync_config,
            local_frame_advantage: 0,
            remote_frame_advantage: 0,

            // network
            stats_start_time: now,
            packets_sent: 0,
            bytes_sent: 0,
            packets_received: 0,
            bytes_received: 0,
            messages_sent_by_kind: MessageKindCounts::default(),
            messages_received_by_kind: MessageKindCounts::default(),
            input_bytes_pre_compression: 0,
            input_bytes_post_compression: 0,
            portability_risk_messages_sent: 0,
            portability_warning_sent: false,
            fragmentation_risk_messages_sent: 0,
            inputs_held_past_activation: 0,
            messages_dropped_after_shutdown: 0,
            messages_dropped_stale_connection: 0,
            messages_dropped_out_of_state: 0,
            floor_replies_superseded: 0,
            floor_messages_rejected: 0,
            fragmentation_alarm_sent: false,
            round_trip_time: 0,
            ping_epoch_base: now,
            last_send_time: now,
            last_recv_time: now,

            // debug desync
            pending_checksums: BTreeMap::new(),
            pending_checksum_basis_tokens: BTreeMap::new(),
            last_verified_frame: None,
            checksum_mismatch_frame: None,
            checksum_mismatch_count: 0,
            desync_detection,

            // deterministic protocol RNG (if configured)
            protocol_rng,

            // hot-join
            #[cfg(feature = "hot-join")]
            pending_join_request: None,
            #[cfg(feature = "hot-join")]
            received_snapshot: None,
            #[cfg(feature = "hot-join")]
            received_snapshot_ack: None,
            #[cfg(feature = "hot-join")]
            received_reactivate_slot: None,
            #[cfg(feature = "hot-join")]
            received_reactivate_slot_ack: None,
            #[cfg(feature = "hot-join")]
            received_join_committed: None,
            #[cfg(feature = "hot-join")]
            received_join_aborted: None,
            #[cfg(feature = "hot-join")]
            // alloc-bound: `num_players` is validated at session construction (mirrors `peer_connect_status`).
            reactivation_floor: vec![Frame::NULL; num_players],
            #[cfg(feature = "hot-join")]
            defer_input_processing: false,
            #[cfg(feature = "hot-join")]
            deferred_input_start: None,
            #[cfg(feature = "hot-join")]
            first_input_frame: None,
        })
    }

    /// The injected protocol clock, if one is configured.
    pub(crate) fn clock(&self) -> Option<&crate::sessions::config::ClockFn> {
        self.protocol_config.clock.as_ref()
    }

    /// Returns the current time, using the custom clock if configured, or
    /// [`Instant::now()`] otherwise. Inside a session call this is the call's
    /// one shared reading (see [`crate::clock_lease`]), so an endpoint costs no
    /// clock reads of its own per message or send (#1036).
    fn now(&self) -> Instant {
        crate::clock_lease::now(self.protocol_config.clock.as_ref())
    }

    /// Returns milliseconds elapsed on the protocol clock since this endpoint
    /// was constructed — the timestamp basis for quality-report pings (see
    /// [`Self::ping_epoch_base`]).
    ///
    /// Saturates to zero if the clock reads earlier than the construction
    /// instant (impossible for a monotonic clock; defensive for injected ones).
    fn ping_millis(&self) -> u128 {
        self.now()
            .saturating_duration_since(self.ping_epoch_base)
            .as_millis()
    }

    pub(crate) fn update_local_frame_advantage(&mut self, local_frame: Frame) {
        let last_recv_frame = self.last_recv_frame();
        if local_frame == Frame::NULL || last_recv_frame == Frame::NULL {
            return;
        }

        if !local_frame.is_valid() || !last_recv_frame.is_valid() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "update_local_frame_advantage received invalid frame(s)"
            );
            return;
        }

        // Estimate which frame the other client is on by looking at the last frame they gave us
        // plus some delta for the packet roundtrip time. RTT is peer-influenced, so every step
        // uses checked or saturating arithmetic before narrowing back to frame units.
        let remote_frame_delta = self
            .round_trip_time
            .checked_div(2)
            .and_then(|half_rtt| half_rtt.checked_mul(self.fps as u128))
            .map(|frame_ms| frame_ms / 1000)
            .and_then(|frames| i32::try_from(frames).ok())
            .unwrap_or(i32::MAX);
        let remote_frame = safe_frame_add!(
            last_recv_frame,
            remote_frame_delta,
            "UdpProtocol::update_local_frame_advantage"
        );

        // Our frame "advantage" is how many frames behind the remote client we are. (It's an advantage because they will have to predict more often)
        self.local_frame_advantage = remote_frame.as_i32().saturating_sub(local_frame.as_i32());
    }

    pub(crate) fn network_stats(&self) -> Result<NetworkStats, FortressError> {
        if self.state != ProtocolState::Synchronizing && self.state != ProtocolState::Running {
            return Err(FortressError::NotSynchronized);
        }

        let elapsed = self.now().saturating_duration_since(self.stats_start_time);
        let seconds = elapsed.as_secs();
        if seconds == 0 {
            return Err(FortressError::NotSynchronized);
        }

        // All-`u64` so the sum cannot overflow on 32-bit targets before the rate
        // math runs (`bytes_sent`/`packets_sent` are already `u64`).
        let total_bytes_sent = self
            .bytes_sent
            .saturating_add(self.packets_sent.saturating_mul(UDP_HEADER_SIZE as u64));
        // The `kbps_sent` field is documented and named as **kilobits per
        // second**. The
        // previous `bytes / seconds / 1024` produced kibibytes/sec — wrong by the
        // 8× byte<->bit factor against the field's own unit. Correct it to bits
        // (x8) over elapsed seconds, per SI kilo (/1000, the standard base for
        // network bit-rates). `bytes_sent` is exact encoded protocol enqueue
        // demand, so this is a UDP-equivalent offered rate rather than adapter
        // acceptance or observed network throughput. Saturating multiply avoids
        // overflow on long sessions; the divisions then bring it back into
        // `usize` range.
        let kbps_sent = usize::try_from(total_bytes_sent.saturating_mul(8) / seconds / 1000)
            .unwrap_or(usize::MAX);

        Ok(NetworkStats {
            ping: self.round_trip_time,
            send_queue_len: self.pending_output.len(),
            kbps_sent,
            local_frames_behind: self.local_frame_advantage,
            remote_frames_behind: self.remote_frame_advantage,
            // Checksum fields are populated by P2PSession::network_stats()
            // which has access to both local and remote checksum histories
            last_compared_frame: None,
            local_checksum: None,
            remote_checksum: None,
            checksums_match: None,
        })
    }

    /// A [`PeerMetrics`] snapshot for this endpoint.
    ///
    /// Unlike [`network_stats`](Self::network_stats), this never fails and is
    /// valid from construction: the byte / packet / message-kind / compression
    /// fields are always-on cumulative counters, and the remaining fields read
    /// current endpoint state as instantaneous gauges.
    pub(crate) fn peer_metrics(&self) -> PeerMetrics {
        PeerMetrics {
            bytes_sent: self.bytes_sent,
            bytes_received: self.bytes_received,
            packets_sent: self.packets_sent,
            packets_received: self.packets_received,
            messages_sent_by_kind: self.messages_sent_by_kind,
            messages_received_by_kind: self.messages_received_by_kind,
            input_bytes_pre_compression: self.input_bytes_pre_compression,
            input_bytes_post_compression: self.input_bytes_post_compression,
            portability_risk_messages_sent: self.portability_risk_messages_sent,
            fragmentation_risk_messages_sent: self.fragmentation_risk_messages_sent,
            inputs_held_past_activation: self.inputs_held_past_activation,
            messages_dropped_after_shutdown: self.messages_dropped_after_shutdown,
            messages_dropped_stale_connection: self.messages_dropped_stale_connection,
            messages_dropped_out_of_state: self.messages_dropped_out_of_state,
            floor_replies_superseded: self.floor_replies_superseded,
            floor_messages_rejected: self.floor_messages_rejected,
            pending_output_len: u64::try_from(self.pending_output.len()).unwrap_or(u64::MAX),
            pending_checksums_len: u64::try_from(self.pending_checksums.len()).unwrap_or(u64::MAX),
            ping_ms: self.round_trip_time,
            remote_frame_advantage: self.remote_frame_advantage,
            average_frame_advantage: self.average_frame_advantage(),
        }
    }

    pub(crate) fn handles(&self) -> Arc<[PlayerHandle]> {
        Arc::clone(&self.handles)
    }

    /// The player handles this endpoint carries, borrowed, for per-poll walks
    /// that should not clone the `Arc`.
    pub(crate) fn handle_slice(&self) -> &[PlayerHandle] {
        &self.handles
    }

    /// The connection id this endpoint stamps on outgoing messages. The peer
    /// accepts headers carrying it as its learned `remote_conn_id`, so a direct
    /// socket send can reach the peer even after this endpoint is marked
    /// disconnected.
    pub(crate) fn local_conn_id(&self) -> u32 {
        self.conn_id
    }

    /// The connection id this endpoint learned for its remote peer. `0` means
    /// the handshake has not locked an id yet.
    pub(crate) fn remote_conn_id(&self) -> u32 {
        self.remote_conn_id
    }

    pub(crate) fn is_synchronized(&self) -> bool {
        self.state == ProtocolState::Running
            || self.state == ProtocolState::Disconnected
            || self.state == ProtocolState::Shutdown
    }

    pub(crate) fn is_running(&self) -> bool {
        self.state == ProtocolState::Running
    }

    /// Whether this endpoint holds a queued input or has had one
    /// acknowledged. A re-arm resets both, and so does clearing the queue
    /// before any acknowledgement.
    ///
    /// A started stream must stay contiguous: an `Input` message encodes the
    /// queue as one run of consecutive frames from its oldest, so frames
    /// skipped after it has started would mislabel the ones after them
    /// (#1057).
    #[cfg(feature = "hot-join")]
    pub(crate) fn input_stream_started(&self) -> bool {
        !self.pending_output.is_empty() || !self.last_acked_input.frame.is_null()
    }

    /// Whether the endpoint is in the departed generation's `Disconnected`
    /// shutdown window, before a hot-join rearm replaces it.
    pub(crate) fn is_disconnected(&self) -> bool {
        self.state == ProtocolState::Disconnected
    }

    /// Whether the endpoint has stopped: `Disconnected` or `Shutdown`. One
    /// still initializing or synchronizing has not.
    pub(crate) fn has_stopped(&self) -> bool {
        matches!(
            self.state,
            ProtocolState::Disconnected | ProtocolState::Shutdown
        )
    }

    /// Whether this endpoint has already emitted its silence-timeout
    /// `Event::Disconnected` verdict.
    ///
    /// The protocol keeps running after that verdict so a transiently silent
    /// peer can still deliver `NetworkResumed`, and the flag is intentionally
    /// latched (the timeout is a verdict, not a connectivity poll). Callers use
    /// it as the reachability half of the automatic-drop quorum: an endpoint
    /// that timed out cannot witness a certificate it never answered.
    pub(crate) fn has_reported_disconnect(&self) -> bool {
        self.disconnect_event_sent
    }

    /// When this endpoint's silence-timeout verdict is or was due, if nothing
    /// has arrived from the peer for at least `min_silence` at `now`.
    ///
    /// The verdict ([`Self::has_reported_disconnect`]) fires once
    /// `disconnect_timeout` has passed since the last received packet, so it is
    /// due at that receive time plus the timeout. Returns `None` while the peer
    /// is audible, and also when the sum would overflow `Instant`.
    pub(crate) fn silence_verdict_due(
        &self,
        now: Instant,
        min_silence: Duration,
    ) -> Option<Instant> {
        if now.saturating_duration_since(self.last_recv_time) < min_silence {
            return None;
        }
        self.last_recv_time.checked_add(self.disconnect_timeout)
    }

    /// The silence after which this endpoint reports a disconnect.
    pub(crate) fn disconnect_timeout(&self) -> Duration {
        self.disconnect_timeout
    }

    /// Activates the bounded raw handshake trace before synchronization begins.
    ///
    /// Re-activating while still initializing replaces the unused recorder. The
    /// complete capacity is reserved fallibly here; subsequent recording never
    /// allocates. A zero capacity is rejected because it cannot retain the
    /// required activation record. The verification caller is the capacity
    /// authority: this low-level hook intentionally does not invent a hard
    /// ceiling for caller-owned configuration, and instead reports reservation
    /// failure structurally. Any future higher-level builder option must impose
    /// the trace driver's semantic event/byte budget before calling this hook.
    ///
    /// # Errors
    ///
    /// Returns an invalid-request error when the endpoint is no longer
    /// initializing, the capacity is zero, or the fixed reservation fails.
    #[cfg(feature = "trace-validation")]
    pub fn activate_handshake_trace(&mut self, capacity: usize) -> Result<(), FortressError> {
        if self.state != ProtocolState::Initializing {
            return Err(InvalidRequestKind::WrongProtocolState {
                current_state: self.state.as_str(),
                expected_state: "Initializing",
            }
            .into());
        }
        if capacity == 0 {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "handshake_trace_capacity",
                min: 1,
                max: u64::MAX,
                actual: 0,
            }
            .into());
        }

        self.handshake_trace = Some(HandshakeTraceRecorder::try_new(capacity)?);
        self.record_handshake_trace(HandshakeTraceAction::Activated, None);
        Ok(())
    }

    /// Returns the complete trace, or its explicit terminal overflow status.
    #[cfg(feature = "trace-validation")]
    pub fn handshake_trace(
        &self,
    ) -> Option<Result<&[HandshakeTraceEvent], HandshakeTraceOverflow>> {
        self.handshake_trace
            .as_ref()
            .map(HandshakeTraceRecorder::result)
    }

    #[cfg(feature = "trace-validation")]
    fn record_handshake_trace(
        &mut self,
        action: HandshakeTraceAction,
        remote_config: Option<HandshakeTraceConfig>,
    ) {
        let event = HandshakeTraceEvent {
            action,
            state: self.state,
            local_config: self.local_handshake.into(),
            remote_config,
            sync_remaining_roundtrips: self.sync_remaining_roundtrips,
            outstanding_request_count: self.sync_random_requests.len(),
            remote_conn_id: self.remote_conn_id,
            timeout_event_sent: self.sync_timeout_event_sent,
            incompatibility: self.handshake_failed,
        };
        if let Some(recorder) = &mut self.handshake_trace {
            recorder.record(event);
        }
    }

    /// Backdates the last received packet, so a test can make the peer look
    /// silent without advancing an injected clock.
    #[cfg(test)]
    pub(crate) fn set_last_recv_time_for_tests(&mut self, at: Instant) {
        self.last_recv_time = at;
    }

    #[cfg(test)]
    pub(crate) fn force_running_for_tests(&mut self) {
        self.state = ProtocolState::Running;
        self.remote_conn_id = 1;
    }

    /// Seeds the acknowledged-frame premise required to build a connect-status
    /// nudge without directly setting the observation bit.
    #[cfg(test)]
    pub(crate) fn seed_last_acked_input_frame_for_tests(&mut self, frame: Frame) {
        self.last_acked_input.frame = frame;
    }

    /// Test-only: a compact snapshot of the synchronization-relevant endpoint
    /// state — `(state name, remaining sync roundtrips, outstanding sync
    /// randoms, local conn_id, learned remote conn_id)` — consumed by harness
    /// stall diagnostics (for example the npeer mesh's `sync_joiner_with`),
    /// so a starved handshake reports WHICH side wedged and on what instead
    /// of a bare budget-exhaustion panic. Gated to the hot-join feature with
    /// its only consumers (the crate denies dead code in default-feature
    /// test builds).
    #[cfg(all(test, feature = "hot-join"))]
    pub(crate) fn sync_debug_snapshot(&self) -> (&'static str, u32, usize, u32, u32) {
        (
            self.state.as_str(),
            self.sync_remaining_roundtrips,
            self.sync_random_requests.len(),
            self.conn_id,
            self.remote_conn_id,
        )
    }

    /// Test-only: forces this endpoint into `Synchronizing`, the canonical
    /// non-running state a survivor endpoint occupies after a hot-join rearm
    /// (`rearm_for_rejoin` rebuilds via `new` → `Initializing` → `synchronize()`
    /// → `Synchronizing`). Unlike `rearm_for_rejoin`, this does NOT reset
    /// `peer_connect_status`, so tests can manufacture the (prod-unreachable)
    /// state where an endpoint is non-running yet still holds a stale lower view
    /// — used to prove the `is_running()` filter in `update_player_disconnects`
    /// is the only thing excluding such an endpoint from the global min.
    #[cfg(test)]
    pub(crate) fn force_synchronizing_for_tests(&mut self) {
        self.state = ProtocolState::Synchronizing;
    }

    /// Test-only: directly seeds the cached per-handle connection status this
    /// endpoint reports via [`peer_connect_status`](Self::peer_connect_status).
    /// In production this cache is written only by `merge_peer_connect_status`
    /// (driven by `on_input`); this helper lets session-level tests pin a known
    /// view without replaying a packet exchange. Out-of-range handles are ignored.
    #[cfg(test)]
    pub(crate) fn set_peer_connect_status_for_tests(
        &mut self,
        handle: PlayerHandle,
        status: ConnectionStatus,
    ) {
        self.store_peer_connect_status(handle, status);
    }

    /// Overwrites the cached view of `handle`, keeping
    /// [`Self::peer_disconnected_count`] and the disconnect latch in step.
    /// Out-of-range handles are ignored.
    #[cfg(any(test, feature = "hot-join"))]
    fn store_peer_connect_status(&mut self, handle: PlayerHandle, status: ConnectionStatus) {
        if let Some(slot) = self.peer_connect_status.get_mut(handle.as_usize()) {
            match (slot.disconnected, status.disconnected) {
                (false, true) => self.peer_disconnected_count += 1,
                (true, false) => {
                    self.peer_disconnected_count = self.peer_disconnected_count.saturating_sub(1);
                },
                _ => {},
            }
            *slot = status;
            if status.disconnected {
                self.peer_connect_status_has_disconnect = true;
            }
        }
    }

    /// How many slots this endpoint's cached view reports disconnected.
    ///
    /// Checked builds recount the view, report any drift, and return the
    /// recount, so a drift can never let the relay gate disengage on a
    /// wrong count there.
    pub(crate) fn peer_disconnected_count(&self) -> usize {
        #[cfg(any(debug_assertions, feature = "paranoid"))]
        {
            let recount = self
                .peer_connect_status
                .iter()
                .filter(|status| status.disconnected)
                .count();
            if recount != self.peer_disconnected_count {
                report_violation!(
                    ViolationSeverity::Critical,
                    ViolationKind::Invariant,
                    "peer disconnected count {} disagrees with the cached view's {}",
                    self.peer_disconnected_count,
                    recount
                );
                return recount;
            }
        }
        self.peer_disconnected_count
    }

    /// Whether any cached peer view has ever reported a slot disconnected.
    ///
    /// Monotone for one endpoint era (the peer reports freeze frames, so a
    /// disconnected observation never becomes stale enough to clear safely).
    /// The session uses it as a healthy-path early-out for the full-mesh
    /// disconnect fold; an endpoint rebuild resets it with a fresh cache.
    pub(crate) fn peer_connect_status_has_disconnect(&self) -> bool {
        self.peer_connect_status_has_disconnect
    }

    /// Test-only: seeds this endpoint's [`round_floor`](Self::round_floor) reply
    /// cache for a slot AND marks the round **post-prune fresh** (a reply serial
    /// newer than the prune threshold), as if a fresh post-prune `FloorReply`
    /// had been accepted. Lets session-level tests pin a known post-prune round
    /// outcome without driving a request/response exchange. Out-of-range handles
    /// ignored.
    ///
    /// Keeps the request seq consistent: a reply can only be accepted for a
    /// request actually issued, so `floor_request_seq` advances to the reply
    /// when needed. Without this the helper would leave the impossible state in
    /// which the reply serial is newer than the request and poison subsequent
    /// solicitation checks.
    #[cfg(test)]
    pub(crate) fn set_round_floor_for_tests(&mut self, handle: PlayerHandle, floor: Frame) {
        if let Some(slot) = self.round_floor.get_mut(handle.as_usize()) {
            *slot = floor;
        }
        // Mark fresh: a reply serial newer than the prune threshold.
        self.floor_reply_seq = next_floor_round_seq(self.floor_prune_seq);
        self.floor_round_fresh = true;
        // A reply is only accepted for an issued request, so keep the request
        // serial at least as new as the accepted reply (no poisoned endpoint).
        if floor_round_seq_is_newer(self.floor_reply_seq, self.floor_request_seq) {
            self.floor_request_seq = self.floor_reply_seq;
        }
        self.check_floor_round_invariants();
    }

    /// Test-only: deterministically seeds this endpoint's rolling frame-advantage
    /// average so that [`average_frame_advantage`](Self::average_frame_advantage)
    /// returns exactly `target`. Delegates to `TimeSync::seed_average_for_tests`.
    #[cfg(test)]
    pub(crate) fn seed_frame_advantage_for_tests(&mut self, target: i32) {
        self.time_sync_layer.seed_average_for_tests(target);
    }

    pub(crate) fn is_handling_message(&self, addr: &T::Address) -> bool {
        self.peer_addr == *addr
    }

    /// Test-only: number of ack classifications performed by this endpoint.
    #[cfg(test)]
    pub(crate) fn ack_classifications(&self) -> u64 {
        self.ack_classifications
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn peer_connect_status(&self, handle: PlayerHandle) -> ConnectionStatus {
        self.peer_connect_status
            .get(handle.as_usize())
            .copied()
            .unwrap_or_default()
    }

    /// Applies a local verdict that the remote endpoint is gone.
    ///
    /// This path must stay silent: sending Goodbye here would tell a still-live
    /// remote that *we* left, causing reciprocal drops to cascade through an
    /// N-peer mesh. User-initiated link closure uses [`Self::disconnect`].
    pub(crate) fn disconnect_remote(&mut self) {
        if matches!(
            self.state,
            ProtocolState::Disconnected | ProtocolState::Shutdown
        ) {
            return;
        }

        self.state = ProtocolState::Disconnected;
        // schedule the timeout which will lead to shutdown
        self.shutdown_started_at = self.now();
    }

    /// Closes this side of a live link and sends a best-effort v1 Goodbye.
    pub(crate) fn disconnect(&mut self) {
        self.queue_goodbye(0);
        self.disconnect_remote();
    }

    /// Queues a best-effort v1 Goodbye without changing protocol state.
    ///
    /// Session-level explicit disconnect uses this split operation so it can
    /// send the closure notices before applying local disconnect bookkeeping.
    pub(crate) fn queue_goodbye(&mut self, reason: u8) {
        if matches!(
            self.state,
            ProtocolState::Disconnected | ProtocolState::Shutdown
        ) {
            return;
        }

        for _ in 0..3 {
            self.queue_message(MessageBody::Goodbye(Goodbye { reason }));
        }
    }

    /// Sends the three closure notices immediately for an explicit session-level
    /// disconnect.
    pub(crate) fn send_goodbye_now(
        &mut self,
        socket: &mut Box<dyn NonBlockingSocket<T::Address>>,
        reason: u8,
    ) {
        let queued_before = self.send_queue.len();
        self.queue_goodbye(reason);
        while self.send_queue.len() > queued_before {
            if let Some(message) = self.send_queue.pop_back() {
                socket.send_to(&message, &self.peer_addr);
            }
        }
    }

    /// Transitions this protocol from `Initializing` to `Synchronizing` state.
    ///
    /// # Returns
    /// - `Ok(())` if the protocol was in `Initializing` state and successfully transitioned
    /// - `Err(FortressError::InvalidRequestStructured)` with [`InvalidRequestKind::WrongProtocolState`]
    ///   if the protocol was not in `Initializing` state
    pub(crate) fn synchronize(&mut self) -> Result<(), FortressError> {
        if self.state != ProtocolState::Initializing {
            return Err(InvalidRequestKind::WrongProtocolState {
                current_state: self.state.as_str(),
                expected_state: "Initializing",
            }
            .into());
        }
        self.state = ProtocolState::Synchronizing;
        self.sync_remaining_roundtrips = self.sync_config.num_sync_packets;
        self.stats_start_time = self.now();
        #[cfg(feature = "trace-validation")]
        self.record_handshake_trace(HandshakeTraceAction::BeginSynchronization, None);
        self.send_sync_request();
        Ok(())
    }

    /// Rebuilds this endpoint to a pristine pre-synchronization state and
    /// re-enters synchronization, so a returning peer can hot-join the slot it
    /// just vacated.
    ///
    /// The protocol state machine is otherwise strictly one-directional
    /// (`Initializing → Synchronizing → Running → Disconnected → Shutdown`) with no
    /// reconnect edge. After a graceful drop the endpoint is `Disconnected` (then
    /// `Shutdown`) and can never sync, ack, or serve a snapshot again. This method
    /// reconstructs the endpoint through [`new`](Self::new) — reusing every
    /// retained construction parameter — so the result is equivalent to a freshly
    /// built reserved endpoint (empty send/recv/pending queues, reset sync
    /// counters and timers, cleared hot-join scratch state), then calls
    /// [`synchronize`](Self::synchronize) to return to `Synchronizing`.
    ///
    /// Rebuilding through the constructor — rather than resetting fields one by one
    /// — is deliberate: it guarantees no runtime state from the previous
    /// connection can leak into the new one, and it stays correct automatically if
    /// `new` gains or drops fields.
    ///
    /// # Era fence (monotonic per-endpoint era counter)
    ///
    /// The rebuilt endpoint must NEVER reuse a recent era's conn_id. If a vacating
    /// peer is still live when the slot re-arms (a voluntary leave: the session
    /// removed the player while the remote process keeps running briefly), that
    /// peer still holds the OLD conn_id as its learned `remote_conn_id`. With a reused
    /// conn_id it would accept and answer the rebuilt endpoint's sync handshake; the
    /// rebuilt endpoint would then complete synchronization against the doomed peer
    /// and lock `remote_conn_id` to it — permanently filtering out the future
    /// rejoiner (a silent liveness blackhole).
    ///
    /// The fence is a **monotonic counter**: the rebuilt era's conn_id is the
    /// previous era's conn_id plus one (wrapping past the reserved `0`). This is
    /// strictly stronger than re-rolling a fresh random conn_id and excluding only
    /// the *immediately-previous* value — it makes the conn_id distinct from EVERY
    /// era while walking the `2^32 - 2^16` valid-ID namespace, so a ghost from
    /// *any* recent era (not just the last one) can never match. Recurrence is
    /// impossible until that namespace is exhausted, at no extra state. The
    /// **initial** connection ID
    /// stays randomly drawn — so two unrelated endpoints do not share a counter
    /// origin and a stale packet from an earlier *connection* to the same address
    /// is still filtered — and only the rearm transition is monotonic. The RNG
    /// stream is still carried across the rebuild so the unrelated sync-request IDs
    /// stay reproducible under a deterministic `protocol_rng_seed` and never reset.
    ///
    /// # Errors
    ///
    /// Propagates the same construction errors as [`new`](Self::new) (a
    /// should-never-happen serialization/allocation failure) and the
    /// [`synchronize`](Self::synchronize) transition error. On error `self` is left
    /// rebuilt-but-not-synchronized only if `synchronize` fails after a successful
    /// rebuild; a rebuild failure leaves `self` untouched.
    #[cfg(feature = "hot-join")]
    pub(crate) fn rearm_for_rejoin(&mut self) -> Result<(), FortressError> {
        // Construct the replacement BEFORE mutating `self`: if `new` fails (the
        // should-never-happen serialization path) the existing endpoint is left
        // untouched rather than half-reset.
        let mut rebuilt = Self::new(
            self.handles.to_vec(),
            self.peer_addr.clone(),
            self.num_players,
            self.local_players,
            self.max_prediction,
            // `new` narrowed this from a `usize`, so widening it back is
            // lossless; a 16-bit target that cannot hold it fails `new`.
            usize::try_from(self.local_handshake.config.queue_length).unwrap_or(usize::MAX),
            self.disconnect_timeout,
            self.disconnect_notify_start,
            self.fps,
            self.desync_detection,
            self.sync_config,
            self.protocol_config.clone(),
            self.time_sync_config,
        )?;

        // Era fence (see the rustdoc): advance the conn_id as a MONOTONIC
        // per-endpoint counter — the previous era's conn_id plus one, wrapping past
        // the reserved `0`. This makes the rebuilt era's conn_id distinct from EVERY
        // era while walking the valid 32-bit namespace (not merely the immediately-previous
        // one), so a still-live peer from ANY recent era — which holds that era's
        // conn_id as its learned `remote_conn_id` — can never answer, and wedge, the
        // rebuilt endpoint's handshake. The RNG stream is still carried across the
        // rebuild so the unrelated sync-request IDs stay reproducible under a
        // deterministic `protocol_rng_seed` and never reset to the seed origin.
        let old_conn_id = self.conn_id;
        if self.protocol_rng.is_some() {
            rebuilt.protocol_rng = self.protocol_rng.take();
        }
        #[cfg(feature = "trace-validation")]
        {
            rebuilt.handshake_trace = self.handshake_trace.take();
        }
        rebuilt.conn_id = super::next_conn_id(old_conn_id);
        // The snapshot opt-in is set after construction, so carry it too (#899).
        rebuilt.input_connect_status_snapshots = self.input_connect_status_snapshots;

        *self = rebuilt;
        self.synchronize()
    }

    pub(crate) fn average_frame_advantage(&self) -> i32 {
        self.time_sync_layer.average_frame_advantage()
    }

    /// Returns the newest local input frame this peer has acknowledged, or
    /// [`Frame::NULL`] before the first acknowledgement. Exposed only through
    /// the hidden ack-exposure diagnostic used by the deterministic #388
    /// experiment; it is not part of the stable public API.
    pub(crate) fn last_acked_input_frame(&self) -> Frame {
        self.last_acked_input.frame
    }

    pub(crate) fn peer_addr(&self) -> T::Address {
        self.peer_addr.clone()
    }

    pub(crate) fn handle_message(&mut self, msg: &Message) {
        // Per-peer receive accounting (always-on, exact encoded Fortress
        // payload size). Counted for every message delivered to this endpoint
        // *before* any protocol-state filter below, so `bytes_received` reflects
        // all traffic that arrived from this peer and
        // `packets_received == messages_received_by_kind.total()` holds by
        // construction (the send-side mirror of `queue_message`). Saturating so
        // the lifetime counters degrade to a ceiling rather than wrapping.
        self.packets_received = self.packets_received.saturating_add(1);
        self.bytes_received = self.bytes_received.saturating_add(msg.encoded_len() as u64);
        self.messages_received_by_kind.record(msg.kind());

        // don't handle messages if shutdown
        if self.state == ProtocolState::Shutdown {
            self.messages_dropped_after_shutdown =
                self.messages_dropped_after_shutdown.saturating_add(1);
            return;
        }

        // filter packets that don't match the conn_id if we have set it already
        if self.remote_conn_id != 0 && msg.header.conn_id != self.remote_conn_id {
            self.messages_dropped_stale_connection =
                self.messages_dropped_stale_connection.saturating_add(1);
            return;
        }

        if !self.message_allowed_in_current_state(&msg.body) {
            self.messages_dropped_out_of_state =
                self.messages_dropped_out_of_state.saturating_add(1);
            return;
        }

        // During synchronization, accept a Goodbye only after a valid
        // random-echo reply has bound this endpoint to the sender's conn_id.
        // Otherwise a delayed closure from an old era could disconnect a fresh
        // session while `remote_conn_id == 0` still acts as the sync wildcard.
        if matches!(msg.body, MessageBody::Goodbye(_)) && self.remote_conn_id == 0 {
            self.messages_dropped_out_of_state =
                self.messages_dropped_out_of_state.saturating_add(1);
            return;
        }

        // update time when we last received packages
        self.last_recv_time = self.now();

        // if the connection has been marked as interrupted, send an event to signal we are receiving again
        if self.disconnect_notify_sent && self.state == ProtocolState::Running {
            self.disconnect_notify_sent = false;
            self.event_queue.push_back(Event::NetworkResumed);
        }

        // handle the message
        match &msg.body {
            MessageBody::SyncRequest(body) => self.on_sync_request(*body),
            MessageBody::SyncReply(body) => self.on_sync_reply(msg.header, *body),
            MessageBody::Input(body) => self.on_input(body),
            MessageBody::InputAck(body) => self.on_input_ack(*body),
            MessageBody::QualityReport(body) => self.on_quality_report(body),
            MessageBody::QualityReply(body) => self.on_quality_reply(body),
            MessageBody::ChecksumReport(body) => self.on_checksum_report(body),
            MessageBody::FloorRequest(body) => self.on_floor_request(body),
            MessageBody::FloorReply(body) => self.on_floor_reply(body),
            MessageBody::KeepAlive => (),
            MessageBody::Goodbye(body) => self.on_goodbye(*body),
            MessageBody::DropPrepare(body) => {
                self.on_drop_control_message(DropControlMessage::Prepare(body.clone()));
            },
            MessageBody::DropReport(body) => {
                self.on_drop_control_message(DropControlMessage::Report(body.clone()));
            },
            MessageBody::DropBackfill(body) => {
                self.on_drop_control_message(DropControlMessage::Backfill(body.clone()));
            },
            MessageBody::DropCommit(body) => {
                self.on_drop_control_message(DropControlMessage::Commit(*body));
            },
            MessageBody::DropAbort(body) => {
                self.on_drop_control_message(DropControlMessage::Abort(body.clone()));
            },
            #[cfg(feature = "hot-join")]
            MessageBody::JoinRequest(body) => self.on_join_request(body),
            #[cfg(feature = "hot-join")]
            MessageBody::StateSnapshot(body) => self.on_state_snapshot(body),
            #[cfg(feature = "hot-join")]
            MessageBody::StateSnapshotAck(body) => self.on_state_snapshot_ack(body),
            #[cfg(feature = "hot-join")]
            MessageBody::ReactivateSlot(body) => self.on_reactivate_slot(body),
            #[cfg(feature = "hot-join")]
            MessageBody::ReactivateSlotAck(body) => self.on_reactivate_slot_ack(body),
            #[cfg(feature = "hot-join")]
            MessageBody::JoinCommitted(body) => self.on_join_committed(body),
            #[cfg(feature = "hot-join")]
            MessageBody::JoinAborted(body) => self.on_join_aborted(body),
            #[cfg(not(feature = "hot-join"))]
            MessageBody::JoinRequest(_)
            | MessageBody::StateSnapshot(_)
            | MessageBody::StateSnapshotAck(_)
            | MessageBody::ReactivateSlot(_)
            | MessageBody::ReactivateSlotAck(_)
            | MessageBody::JoinCommitted(_)
            | MessageBody::JoinAborted(_) => (),
        }
    }

    fn message_allowed_in_current_state(&self, body: &MessageBody) -> bool {
        match self.state {
            ProtocolState::Initializing | ProtocolState::Synchronizing => match body {
                MessageBody::SyncRequest(_)
                | MessageBody::SyncReply(_)
                | MessageBody::Goodbye(_) => true,
                // A hot-join rearm resets the endpoint to Synchronizing. The
                // removed target's advisory acknowledgement must still reach
                // the survivor so it can stop retransmitting.
                MessageBody::DropReport(report) => report.stage == DropReportStage::TargetAck,
                _ => false,
            },
            ProtocolState::Running => true,
            // The shutdown window after a committed graceful removal still
            // carries the target's acknowledgement back to its survivors, so
            // they can stop retransmitting. Only a `TargetAck` report is
            // admitted: inventory/ready/committed reports from a disconnected
            // address must not influence another operation's cut, readiness, or
            // survivor commit accounting, and a commit arriving on an
            // already-disconnected link belongs to some other operation. All of
            // those stay filtered.
            ProtocolState::Disconnected => match body {
                MessageBody::SyncRequest(_) => true,
                MessageBody::DropReport(report) => report.stage == DropReportStage::TargetAck,
                _ => false,
            },
            ProtocolState::Shutdown => false,
        }
    }

    /// Upon receiving a `SyncRequest`, answer with a `SyncReply` with the proper data
    fn on_sync_request(&mut self, body: SyncRequest) {
        #[cfg(feature = "trace-validation")]
        let already_incompatible = self.handshake_failed.is_some();
        // Always answer with our own configuration, including after our local
        // handshake has failed, so the requester can independently diagnose
        // the same incompatibility with its own ours/theirs orientation.
        let reply_body = self.local_handshake.reply(body.random_request);
        self.queue_message(MessageBody::SyncReply(reply_body));

        if self.state == ProtocolState::Synchronizing {
            self.observe_handshake(HandshakeConfig::from_request(body));
        }

        #[cfg(feature = "trace-validation")]
        {
            let disposition = if self.state != ProtocolState::Synchronizing {
                HandshakeRequestDisposition::AnsweredOnly
            } else if already_incompatible {
                HandshakeRequestDisposition::AlreadyIncompatible
            } else if self.handshake_failed.is_some() {
                HandshakeRequestDisposition::Incompatible
            } else {
                HandshakeRequestDisposition::Observed
            };
            self.record_handshake_trace(
                HandshakeTraceAction::HandleRequest {
                    request_id: body.random_request,
                    disposition,
                },
                Some(HandshakeConfig::from_request(body).into()),
            );
        }
    }

    fn on_goodbye(&mut self, _body: Goodbye) {
        if !self.disconnect_event_sent {
            self.event_queue.push_back(Event::Goodbye);
            self.disconnect_event_sent = true;
        }
    }

    /// Stages one running-state D14 control message for the session layer.
    fn on_drop_control_message(&mut self, message: DropControlMessage) {
        if self.received_drop_messages.len() >= MAX_RECEIVED_DROP_MESSAGES {
            if !self.drop_mailbox_warning_sent {
                self.drop_mailbox_warning_sent = true;
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "coordinated graceful-drop mailbox reached its {}-message bound; dropping further control messages until the session drains it",
                    MAX_RECEIVED_DROP_MESSAGES
                );
            }
            return;
        }
        self.received_drop_messages.push_back(message);
    }

    /// Upon receiving a `SyncReply`, check validity and either continue the synchronization process or conclude synchronization.
    fn on_sync_reply(&mut self, header: MessageHeader, body: SyncReply) {
        // ignore sync replies when not syncing
        if self.state != ProtocolState::Synchronizing {
            #[cfg(feature = "trace-validation")]
            self.record_handshake_trace(
                HandshakeTraceAction::HandleReply {
                    request_id: body.random_reply,
                    disposition: HandshakeReplyDisposition::NotSynchronizing,
                },
                Some(HandshakeConfig::from_reply(body).into()),
            );
            return;
        }
        if self.handshake_failed.is_some() {
            #[cfg(feature = "trace-validation")]
            self.record_handshake_trace(
                HandshakeTraceAction::HandleReply {
                    request_id: body.random_reply,
                    disposition: HandshakeReplyDisposition::AlreadyIncompatible,
                },
                Some(HandshakeConfig::from_reply(body).into()),
            );
            return;
        }
        // this is not the correct reply
        if !self.sync_random_requests.remove(&body.random_reply) {
            #[cfg(feature = "trace-validation")]
            {
                let disposition = match &self.handshake_trace {
                    Some(trace) if trace.request_id_collision_was_recorded(body.random_reply) => {
                        HandshakeReplyDisposition::AmbiguousRequestIdCollision
                    },
                    Some(trace) if trace.accepted_reply_was_recorded(body.random_reply) => {
                        HandshakeReplyDisposition::Duplicate
                    },
                    Some(_) | None => HandshakeReplyDisposition::Unknown,
                };
                self.record_handshake_trace(
                    HandshakeTraceAction::HandleReply {
                        request_id: body.random_reply,
                        disposition,
                    },
                    Some(HandshakeConfig::from_reply(body).into()),
                );
            }
            return;
        }
        // A reply's peer-controlled configuration is trusted only after its
        // random echo proves it answers one of this endpoint's live requests.
        // Otherwise a stale/forged reply could terminally poison a handshake.
        self.observe_handshake(HandshakeConfig::from_reply(body));
        if self.handshake_failed.is_some() {
            #[cfg(feature = "trace-validation")]
            self.record_handshake_trace(
                HandshakeTraceAction::HandleReply {
                    request_id: body.random_reply,
                    disposition: HandshakeReplyDisposition::Incompatible,
                },
                Some(HandshakeConfig::from_reply(body).into()),
            );
            return;
        }
        // A correct random echo binds the header connection ID. Lock it
        // on the first successful roundtrip so later synchronized-state
        // Goodbyes can be accepted without opening the pre-binding
        // wildcard to delayed closure packets from an old era.
        if self.remote_conn_id == 0 {
            self.remote_conn_id = header.conn_id;
        }
        // the sync reply is good, so we send a sync request again until we have finished the required roundtrips. Then, we can conclude the syncing process.
        let Some(remaining_roundtrips) = self.sync_remaining_roundtrips.checked_sub(1) else {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::Synchronization,
                "Accepted a sync reply with no remaining synchronization roundtrips"
            );
            return;
        };
        self.sync_remaining_roundtrips = remaining_roundtrips;
        let elapsed_ms = self
            .now()
            .saturating_duration_since(self.stats_start_time)
            .as_millis();
        if self.sync_remaining_roundtrips > 0 {
            // register an event
            let evt = Event::Synchronizing {
                total: self.sync_config.num_sync_packets,
                count: self
                    .sync_config
                    .num_sync_packets
                    .saturating_sub(self.sync_remaining_roundtrips),
                total_requests_sent: self.sync_requests_sent,
                elapsed_ms,
            };
            self.event_queue.push_back(evt);
            #[cfg(feature = "trace-validation")]
            self.record_handshake_trace(
                HandshakeTraceAction::HandleReply {
                    request_id: body.random_reply,
                    disposition: HandshakeReplyDisposition::Accepted,
                },
                Some(HandshakeConfig::from_reply(body).into()),
            );
            // send another sync request
            self.send_sync_request();
        } else {
            // switch to running state
            self.state = ProtocolState::Running;
            // register an event
            self.event_queue.push_back(Event::Synchronized);
            #[cfg(feature = "trace-validation")]
            self.record_handshake_trace(
                HandshakeTraceAction::HandleReply {
                    request_id: body.random_reply,
                    disposition: HandshakeReplyDisposition::Accepted,
                },
                Some(HandshakeConfig::from_reply(body).into()),
            );
        }
    }

    fn observe_handshake(&mut self, theirs: HandshakeConfig) {
        if self.handshake_failed.is_some() {
            return;
        }
        if let Some(reason) = self.local_handshake.first_mismatch(theirs) {
            self.handshake_failed = Some(reason);
            self.event_queue.push_back(Event::Incompatible { reason });
        }
    }

    /// Merges a remote peer's gossiped view of every slot's connect status into
    /// our cached copy ([`peer_connect_status`](Self::peer_connect_status)).
    ///
    /// For a CONNECTED slot, `last_frame` is monotone forward progress and only
    /// ever rises. For a DISCONNECTED slot, `last_frame` is the agreed freeze
    /// frame, which must converge DOWNWARD to the global-min as a lower freeze
    /// gossip relays across the mesh: taking `max` here would clobber a relayed
    /// lowering and leave survivors frozen at different frames for the dropped slot
    /// (silent desync).
    ///
    /// The merge is loss/reorder safe by construction — a stale packet can neither
    /// regress a connected slot's progress (`max`), re-raise an already-converged
    /// freeze frame (`min` for both-disconnected), nor resurrect a converged
    /// disconnect (local-disconnected wins over stale remote-connected). Because
    /// of that, it is also safe to apply from a packet whose *inputs* we could not
    /// decode: the gossip carried by an undecodable or stale packet cannot move
    /// our cached view in an unsafe direction. Processing it regardless lets
    /// disconnect gossip — the convergence driver behind
    /// `update_player_disconnects` — ride EVERY received packet, not only the
    /// decodable ones, narrowing the N>=3 disconnect-convergence window under
    /// asymmetric loss.
    ///
    /// Callers MUST validate `body.peer_connect_status.len() == num_players`
    /// first; a mismatched length is silently ignored here (the zipped iterator
    /// stops at the shorter side) but should already have been rejected upstream.
    fn merge_peer_connect_status(&mut self, body: &Input) {
        #[cfg(feature = "hot-join")]
        let floors = &self.reactivation_floor;
        let mut has_disconnect = self.peer_connect_status_has_disconnect;
        let mut newly_disconnected = 0_usize;
        for (slot, (local, remote)) in self
            .peer_connect_status
            .iter_mut()
            .zip(body.peer_connect_status.iter())
            .enumerate()
        {
            // Reactivation floor (N-peer hot-join): ignore stale DISCONNECTED
            // claims from before the slot's most recent committed
            // reactivation — see `reactivation_floor` for the threshold
            // soundness argument and the one ambiguous equality corner.
            // Without this, a single pre-attempt packet reordered past the
            // final reactivation seed re-sticks the cache (the merge is
            // deliberately sticky-disconnected) and makes this survivor fail
            // closed on uncertified gossip (#1003); before #1003 it
            // permanently re-dropped the live slot.
            #[cfg(feature = "hot-join")]
            if remote.disconnected
                && floors
                    .get(slot)
                    .is_some_and(|floor| !floor.is_null() && remote.last_frame < *floor)
            {
                continue;
            }
            #[cfg(not(feature = "hot-join"))]
            let _ = slot;
            if remote.disconnected || local.disconnected {
                if local.disconnected && remote.disconnected {
                    // Both views are freeze frames: take the lower so a relayed
                    // lowering wins and a stale higher disconnect packet cannot
                    // un-converge us.
                    local.last_frame = std::cmp::min(local.last_frame, remote.last_frame);
                } else if remote.disconnected {
                    // First time we learn this peer considers the slot
                    // disconnected: adopt its authoritative freeze frame (its true
                    // last-received frame for the slot). This may be lower OR higher
                    // than our stale connected forward-progress value — `min` would
                    // under-claim a peer that genuinely received the slot through a
                    // higher frame before it dropped, freezing too early and
                    // discarding valid confirmed inputs every peer actually received.
                    local.last_frame = remote.last_frame;
                }
                // else: local disconnected, remote still reports connected — a STALE
                // pre-drop gossip arriving after we already converged the freeze
                // frame. Do NOT raise `last_frame` (that would re-introduce the
                // clobber) and do NOT resurrect the slot below.
                if !local.disconnected {
                    newly_disconnected += 1;
                }
                local.disconnected = true;
            } else {
                // Both connected: monotone forward progress.
                local.last_frame = std::cmp::max(local.last_frame, remote.last_frame);
            }
            has_disconnect |= local.disconnected;
        }
        self.peer_connect_status_has_disconnect = has_disconnect;
        self.peer_disconnected_count += newly_disconnected;
    }

    /// Makes every `Event::Input` from this endpoint carry the packet's
    /// connect-status snapshot. The spectator session needs it to merge host
    /// gossip; a P2P session reads connect status from the endpoint instead.
    pub(crate) fn enable_input_connect_status_snapshots(&mut self) {
        self.input_connect_status_snapshots = true;
    }

    /// Sets the newest frame [`Self::on_input`] may accept; see
    /// `input_receive_ceiling`. A spectator calls it on every host endpoint
    /// before each poll's messages are handled (#1147).
    pub(crate) fn set_input_receive_ceiling(&mut self, ceiling: Option<Frame>) {
        self.input_receive_ceiling = ceiling;
    }

    /// Returns the immutable snapshot shared by every input event decoded from
    /// this packet, reusing the previous allocation while the statuses match.
    fn packet_connect_status_snapshot(
        &mut self,
        statuses: &[ConnectionStatus],
    ) -> Arc<[ConnectionStatus]> {
        if let Some(cached) = self.peer_connect_status_snapshot.as_ref() {
            if cached.as_ref() == statuses {
                return Arc::clone(cached);
            }
        }
        let snapshot: Arc<[ConnectionStatus]> = Arc::from(statuses);
        self.peer_connect_status_snapshot = Some(Arc::clone(&snapshot));
        snapshot
    }

    fn on_input(&mut self, body: &Input) {
        // A hot-joiner defers ALL input processing until it has applied the
        // snapshot. Crucially this also defers the ack: acking now would let the
        // host trim pending_output below the activation frame. The `ack_frame`
        // piggybacked on a deferred Input is dropped with it (#1035); it is
        // applied again from the first Input processed after the snapshot, or
        // from a standalone `InputAck`.
        #[cfg(feature = "hot-join")]
        if self.defer_input_processing {
            if !body.bytes.is_empty() && body.start_frame.is_valid() {
                self.deferred_input_start = Some(body.start_frame);
            }
            return;
        }

        let ack_disposition = self.classify_ack_frame(body.ack_frame);

        if body.peer_connect_status.len() != self.num_players {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Received input with {} connection-status entries, expected {}",
                body.peer_connect_status.len(),
                self.num_players
            );
            return;
        }

        if !body.start_frame.is_valid() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Received input with invalid start frame {}",
                body.start_frame
            );
            return;
        }

        // Process the disconnect-gossip merge BEFORE the two decode-skip paths
        // below (the gap-too-large early return and the missing-decode-reference
        // guard). The merge is loss/reorder/stale safe (see
        // `merge_peer_connect_status`), so applying it from a packet whose inputs
        // we cannot decode is strictly correct and lets C's disconnect gossip
        // reach `update_player_disconnects` even when the carrying packet's inputs
        // are dropped — narrowing the convergence window under asymmetric loss.
        // Length/validity are already checked above; ack/input-staging/event
        // ordering and the recv-time bump intentionally remain gated on decode.
        self.merge_peer_connect_status(body);

        // Validate that received inputs are in a recoverable order.
        // If we receive an input for a frame that's too far ahead, we can't decode it
        // because we don't have the reference frame. This is normal UDP behavior -
        // packets can be lost or reordered. We just drop it and wait for retransmission.
        let last_recv_frame = self.last_recv_frame();
        // A hot-joiner waits for each stream from its activation frame (#1045).
        // Holding back an Input that starts later is an expected step of a
        // join, not a loss, so it is counted rather than reported.
        #[cfg(feature = "hot-join")]
        if last_recv_frame == Frame::NULL
            && self
                .first_input_frame
                .is_some_and(|first| first < body.start_frame)
        {
            self.inputs_held_past_activation = self.inputs_held_past_activation.saturating_add(1);
            return;
        }
        let next_expected =
            safe_frame_add!(last_recv_frame, 1, "UdpProtocol::on_input next_expected");
        if last_recv_frame != Frame::NULL && next_expected < body.start_frame {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Received input for frame {} but last received was frame {} - gap too large to decode (likely packet loss)",
                body.start_frame,
                self.last_recv_frame()
            );
            // The piggybacked ack does not depend on the inputs this packet
            // cannot decode: apply it, as the stale-reference branch does, so
            // it is not lost until the next one (#1042).
            self.apply_classified_ack_frame(body.ack_frame, ack_disposition);
            return;
        }

        // Decode against the reference the sender used. A batch flagged
        // `blank_reference` was encoded against the blank input, whatever this
        // endpoint has received: its sender holds no ack from us and may have
        // restarted its stream at a later frame, after a batch of the
        // discarded stream reached us (#1074). Any other batch was encoded
        // against our input at the frame before it, which the sender's ack
        // shows we received; before we receive anything that is the blank.
        let decode_frame = if last_recv_frame == Frame::NULL {
            Frame::NULL
        } else {
            safe_frame_sub!(body.start_frame, 1, "UdpProtocol::on_input decode_frame")
        };
        let decode_reference = if body.blank_reference {
            Some(self.recv_blank_reference.as_slice())
        } else {
            self.recv_inputs
                .get(&decode_frame)
                .map(|input| input.bytes.as_slice())
        };

        // if we have the necessary input saved, we decode
        if let Some(decode_reference) = decode_reference {
            let max_decoded_input_bytes = match input_batch_decoded_byte_limit(
                decode_reference.len(),
                self.protocol_config.pending_output_limit,
            ) {
                Some(max) => max,
                None => {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::NetworkProtocol,
                        "Input decode limit overflow: reference bytes {} * pending output limit {}",
                        decode_reference.len(),
                        self.protocol_config.pending_output_limit
                    );
                    return;
                },
            };

            // Frames at or below `last_recv_frame` are already held. Skip them
            // in the decoder instead of materializing and dropping them: a
            // link with an RTT of k frames resends k of them in every packet
            // (#898).
            let stale_frames = if last_recv_frame == Frame::NULL {
                0
            } else {
                usize::try_from(
                    i64::from(last_recv_frame.as_i32())
                        .saturating_sub(i64::from(body.start_frame.as_i32()))
                        .saturating_add(1),
                )
                .unwrap_or(0)
            };
            let recv_inputs = match decode_with_max_len_from(
                decode_reference,
                &body.bytes,
                max_decoded_input_bytes,
                stale_frames,
            ) {
                Ok(inputs) => inputs,
                Err(e) => {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::NetworkProtocol,
                        "Failed to decode input packet: {:?}. Packet may be corrupted.",
                        e
                    );
                    return;
                },
            };

            let mut staged_frames: SmallVec<[StagedInputFrame<T::Input>; 4]> = SmallVec::new();
            if staged_frames.try_reserve(recv_inputs.len()).is_err() {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "Failed to reserve {} decoded input frame(s)",
                    recv_inputs.len()
                );
                return;
            }

            for (i, inp) in recv_inputs.into_iter().enumerate() {
                let Ok(frame_offset) = i32::try_from(stale_frames.saturating_add(i)) else {
                    // Unreachable by construction: `stale_frames + i` is below
                    // the batch's frame count, which the decoder caps at
                    // `MAX_DELTA_DECODED_FRAMES`, far below `i32::MAX`.
                    // Retained as fail-closed defense.
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::NetworkProtocol,
                        "Decoded input batch has too many frames to represent as i32 offsets"
                    );
                    return;
                };
                let Some(inp_frame) = body.start_frame.checked_add(frame_offset) else {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::NetworkProtocol,
                        "Decoded input frame overflow from start frame {} and offset {}",
                        body.start_frame,
                        frame_offset
                    );
                    return;
                };
                // skip inputs that we don't need. The decoder already skipped
                // the stale prefix (#898), so this only guards against a
                // miscounted `stale_frames`.
                if inp_frame <= last_recv_frame {
                    continue;
                }
                // A frame above the receiver's ceiling is neither staged nor
                // acked, so the sender keeps it pending and resends it once
                // the receiver has room (#1147). Frames are consecutive, so
                // every later frame in the batch is above the ceiling too.
                if self
                    .input_receive_ceiling
                    .is_some_and(|ceiling| inp_frame > ceiling)
                {
                    break;
                }

                let input_data = InputBytes {
                    frame: inp_frame,
                    bytes: inp,
                };
                let player_inputs =
                    match input_data.try_to_player_inputs_exact::<T>(self.handles.len()) {
                        Ok(player_inputs) => player_inputs,
                        Err(err) => {
                            log_input_decode_error(err);
                            return;
                        },
                    };

                staged_frames.push(StagedInputFrame {
                    input_data,
                    player_inputs,
                });
            }

            // A first batch that ends before the activation frame is useless
            // to a hot-joiner, and accepting it would move the receive cursor
            // below that frame, so the stream from it would look like a gap
            // (#1045). Hold it back too, before it is acked or staged.
            #[cfg(feature = "hot-join")]
            if last_recv_frame == Frame::NULL {
                if let (Some(first), Some(newest)) = (self.first_input_frame, staged_frames.last())
                {
                    if newest.input_data.frame < first {
                        self.inputs_held_past_activation =
                            self.inputs_held_past_activation.saturating_add(1);
                        return;
                    }
                }
            }

            if ack_disposition == AckDisposition::Apply {
                self.apply_classified_ack_frame(body.ack_frame, ack_disposition);
            }

            // The connect-status merge ran earlier (before the decode-skip paths)
            // via `merge_peer_connect_status`, so disconnect gossip converges even
            // for packets whose inputs we cannot decode.

            // Refresh the pending-output retransmission pacer ONLY when this
            // packet staged at least one NEW frame. `running_last_input_recv`
            // feeds exactly one consumer — the `running_retry_interval` resend
            // gate in `poll` — while liveness/disconnect-timeout tracking uses
            // the separate `last_recv_time`, which `handle_message` refreshes
            // for EVERY packet (including progress-free ones); this gate
            // changes retry pacing only, never disconnect detection.
            // Progress-free decodable Inputs — connect-status nudges and
            // duplicate retransmissions — must not suppress the resend: a
            // peer nudging on the keepalive cadence (== the default retry
            // interval) would otherwise starve our pending Input forever, and
            // that pending Input is the only carrier of our post-agreement
            // connect status (see `send_connect_status_nudge`'s rustdoc and
            // the blackout regression test in `tests/sessions/peer_drop.rs`).
            // Trade-off: duplicate-heavy legitimate traffic (retransmissions
            // under loss) now lets our retry fire on its normal interval —
            // at most one extra resend per `running_retry_interval`, benign.
            let new_frames = staged_frames.len();
            if !staged_frames.is_empty() {
                self.running_last_input_recv = self.now();
                // Every event decoded from this packet observes the same immutable
                // status snapshot, reused while the gossip is unchanged. Only
                // endpoints that read it (spectator hosts) build it (#899).
                let peer_connect_status = self
                    .input_connect_status_snapshots
                    .then(|| self.packet_connect_status_snapshot(&body.peer_connect_status));
                for staged in staged_frames {
                    self.recv_inputs
                        .insert(staged.input_data.frame, staged.input_data);

                    for (player_input, &player_handle) in
                        staged.player_inputs.into_iter().zip(self.handles.iter())
                    {
                        self.event_queue.push_back(Event::Input {
                            input: player_input,
                            player: player_handle,
                            peer_connect_status: peer_connect_status.clone(),
                        });
                    }
                }
            }

            // Steady traffic brings one new frame per Input, so its ack is owed:
            // the next Input this endpoint sends carries it, and `poll` sends it
            // alone if none goes out soon (#1035). A batch that brings several
            // new frames is the sender draining a backlog after loss; ack it at
            // once so that backlog shrinks before it reaches
            // `pending_output_limit` and the sender disconnects. The batch also
            // shows that backlog, since it starts one past the last ack its
            // sender saw: once it reaches half this session's limit, owing the
            // ack would spend round-trip budget the sender lacks, so it goes out
            // at once as before (always, for a limit of 1 or 2). An older
            // reordered batch can only overstate it, which only acks sooner.
            // On a spectator link this endpoint is normally the spectator,
            // which queues no `Input` to carry the ack: owing it would only delay it, and
            // spend round-trip budget the host measures against its own limit,
            // which the handshake does not compare on that link (#1082).
            let sender_backlog = stale_frames.saturating_add(new_frames);
            if new_frames > 1
                || sender_backlog.saturating_mul(2) >= self.protocol_config.pending_output_limit
                || self.on_spectator_link()
            {
                self.send_input_ack();
            } else {
                self.input_ack_owed = true;
            }

            // delete received inputs that are too old. `recv_inputs` is keyed by
            // frame in ascending order, so pop the stale prefix instead of
            // scanning the whole history on every decoded packet.
            self.prune_recv_inputs();
        } else {
            // A stale retransmission can outlive its delta reference after the
            // receiver prunes old input history. The frames are already known,
            // so decoding/staging is unnecessary, but silence here strands the
            // sender if our earlier cumulative InputAck was lost: it retains
            // the old front forever, keeps `pending_output` nonempty, and both
            // peers can exhaust their prediction windows. Re-ack the receiver's
            // contiguous high-water and consume the independent piggyback ACK;
            // neither operation depends on the missing input reference.
            if ack_disposition == AckDisposition::Apply {
                self.apply_classified_ack_frame(body.ack_frame, ack_disposition);
            }
            // At once, not owed (#1035): this sender is retrying because our
            // acks were lost, and its new frames stay undecodable until one lands.
            self.send_input_ack();
        }
    }

    /// Upon receiving a `InputAck`, discard the oldest buffered input including the acked input.
    fn on_input_ack(&mut self, body: InputAck) {
        self.apply_ack_frame(body.ack_frame);
    }

    /// Upon receiving a `QualityReport`, update network stats and reply with a `QualityReply`.
    fn on_quality_report(&mut self, body: &QualityReport) {
        self.remote_frame_advantage = body.frame_advantage as i32;
        let reply_body = QualityReply { pong: body.ping };
        self.queue_message(MessageBody::QualityReply(reply_body));
    }

    /// Upon receiving a `QualityReply`, update network stats.
    fn on_quality_reply(&mut self, body: &QualityReply) {
        let millis = self.ping_millis();
        // Saturating: a pong is normally an echo of this endpoint's own earlier
        // ping (never in the future), but a stale packet from a previous
        // endpoint era could carry an arbitrary value. A 0 RTT is harmless -
        // it will be corrected on the next quality report.
        self.round_trip_time = millis.saturating_sub(body.pong);
    }

    // ---- floor-round (double-failure-relay connected-relay reorder fix) ----

    /// Pushed by the session every poll: `request_needed` is `true` when this
    /// endpoint is a folded relay in the relay topology (so `poll` keeps
    /// issuing `FloorRequest`s, about one per frame). Allocation-free.
    pub(crate) fn set_floor_request_needed(&mut self, request_needed: bool) {
        self.floor_request_needed = request_needed;
    }

    /// Records this endpoint's current [`is_running`](Self::is_running) state and
    /// returns `true` iff it just transitioned running→pruned since the last
    /// call — the running→pruned **prune** the session counts to reset every
    /// endpoint's floor freshness ([`Self::reset_floor_freshness`]). Centralizing
    /// detection here (rather than at every `disconnect()` call site) catches
    /// every prune, including disconnect timeouts. Called once per endpoint per
    /// `poll_remote_clients`.
    pub(crate) fn detect_prune_transition(&mut self) -> bool {
        let running = self.is_running();
        let pruned = self.floor_round_was_running && !running;
        self.floor_round_was_running = running;
        pruned
    }

    /// Spacing between [`FloorRequest`]s while this endpoint is a folded relay
    /// (#979): three quarters of a simulation frame at the session's `fps`, so
    /// an application polling once per frame issues a round on every poll even
    /// with timing jitter, and never below [`MIN_FLOOR_REQUEST_INTERVAL`], so the
    /// rate stays bounded for any `fps` (including an unvalidated zero or an
    /// extreme value). Panic-free: every step is checked or saturating.
    fn floor_request_interval(&self) -> Duration {
        (self.frame_interval().saturating_mul(3) / 4).max(MIN_FLOOR_REQUEST_INTERVAL)
    }

    /// One simulation frame at the session's `fps`, or zero for an `fps` that
    /// gives none (an unvalidated zero). Panic-free.
    fn frame_interval(&self) -> Duration {
        u32::try_from(self.fps)
            .ok()
            .and_then(|fps| Duration::from_secs(1).checked_div(fps))
            .unwrap_or(Duration::ZERO)
    }

    /// Whether this endpoint is one end of a spectator link, which advertises
    /// input-queue length 0 (#912); a player link's is at least 2. Of its two
    /// ends only the spectator's receives `Input`, and it sends none.
    fn on_spectator_link(&self) -> bool {
        self.local_handshake.config.queue_length == 0
    }

    /// How long an owed [`InputAck`] may wait for an `Input` to carry it: the
    /// same sub-frame spacing as [`Self::floor_request_interval`], so a peer
    /// that advances every frame and polls once per frame sends none alone
    /// (#1035), and at most half the retry interval, so at a low `fps` the
    /// sender's retry does not fire before the ack lands.
    pub(super) fn input_ack_delay(&self) -> Duration {
        self.floor_request_interval().min(self.input_ack_max_wait())
    }

    /// The longest an owed [`InputAck`] waits for an `Input` to carry it:
    /// half the retry interval, so the sender's retry does not fire before
    /// the ack lands.
    pub(super) fn input_ack_max_wait(&self) -> Duration {
        self.sync_config.running_retry_interval / 2
    }

    /// Whether this endpoint's own next `Input`, which would carry an owed
    /// ack, is overdue at `now` (#1042): none has been queued, or the last
    /// was queued at least a frame plus [`Self::input_ack_delay`] ago. A
    /// peer that advances every frame queues one about a frame after the
    /// last, wherever in the frame the acknowledged `Input` arrived, so it
    /// sends no ack alone however often it polls, as long as its clock moves
    /// between polls ([`INPUT_ACK_STOPPED_CLOCK_POLLS`] still bounds a
    /// stopped one).
    pub(super) fn own_input_overdue(&self, now: Instant) -> bool {
        self.last_input_queued.is_none_or(|queued| {
            now.saturating_duration_since(queued)
                >= self.frame_interval().saturating_add(self.input_ack_delay())
        })
    }

    /// Bumps the monotonic per-request sequence number and queues a
    /// [`FloorRequest`] stamped with it.
    fn send_floor_request(&mut self) {
        self.floor_request_seq = next_floor_round_seq(self.floor_request_seq);
        self.queue_message(MessageBody::FloorRequest(FloorRequest {
            round_seq: self.floor_request_seq,
        }));
        self.check_floor_round_invariants();
    }

    /// On receiving a [`FloorRequest`] (we are a relay for the requester): record
    /// the request's `round_seq` for the session to answer (it computes
    /// `pessimistic_floors` and replies via [`Self::send_floor_reply`]).
    ///
    /// Newest-serial-wins — a newer request supersedes an undrained older one,
    /// regardless of arrival order or `u32` wrap. Under packet reorder an older
    /// `round_seq` must not clobber a newer undrained one.
    fn on_floor_request(&mut self, body: &FloorRequest) {
        if body.round_seq == 0 {
            self.floor_messages_rejected = self.floor_messages_rejected.saturating_add(1);
            return;
        }
        if self
            .pending_floor_request
            .is_none_or(|pending| floor_round_seq_is_newer(body.round_seq, pending))
        {
            self.pending_floor_request = Some(body.round_seq);
        }
    }

    /// Whether a [`FloorRequest`] is awaiting a reply (peek without draining).
    pub(crate) fn has_pending_floor_request(&self) -> bool {
        self.pending_floor_request.is_some()
    }

    /// Drains a pending [`FloorRequest`]'s `round_seq` for the session to answer.
    pub(crate) fn take_pending_floor_request(&mut self) -> Option<u32> {
        self.pending_floor_request.take()
    }

    /// Queues a [`FloorReply`] echoing `round_seq` and carrying the session's
    /// current per-slot pessimistic `floors`.
    pub(crate) fn send_floor_reply(&mut self, round_seq: u32, floors: &[Frame]) {
        self.queue_message(MessageBody::FloorReply(FloorReply {
            round_seq,
            floors: floors.to_vec(),
        }));
    }

    /// On receiving a [`FloorReply`], accept it ONLY when all three guards pass;
    /// any failure DROPS the reply, leaving every floor-round field untouched
    /// (the conservative `slot_round_incomplete` hold then keeps capping the
    /// slot — never advancing on an unvalidated relay floor):
    ///
    /// 1. **Reorder/duplicate.** Its echoed `round_seq` must be STRICTLY NEWER
    ///    than the latest accepted ([`Self::floor_reply_seq`]). An older/equal
    ///    seq is a reordered stale (or duplicate) reply — dropping it is what
    ///    makes [`Self::round_floor`] reorder-immune (a plain `Input`-gossip
    ///    floor cache could not survive a reordered stale-HIGH packet).
    /// 2. **Solicitation.** Its `round_seq` must not be serial-newer than the
    ///    latest request this endpoint actually issued
    ///    ([`Self::floor_request_seq`]). A reply
    ///    echoing a never-issued seq is forged or corrupt; accepting it would
    ///    advance `floor_reply_seq` past every legitimate future reply (a
    ///    permanent round stall) and spuriously flip
    ///    [`Self::floor_round_is_fresh`] — handing peer-controlled state into the
    ///    floor cache (mirrors the request-tracking gate in
    ///    [`Self::on_sync_reply`]).
    /// 3. **Completeness.** Its `floors` must cover EVERY slot
    ///    (`len >= num_players`). Accepting a reply RELEASES the
    ///    `slot_round_incomplete` hold for this relay, so a short vector would
    ///    leave the omitted slots reading a stale prior round while the hold is
    ///    down — re-opening the connected-relay over-confirmation the round
    ///    exists to prevent. The honest relay always reports every slot
    ///    (`P2PSession::pessimistic_floors` is `num_players` long), so this
    ///    rejects only malformed replies.
    ///
    /// An accepted reply OVERWRITES the reply cache with the relay's reported
    /// floors (the spec's `roundFloor' = AckReportFloor`) — every slot, since the
    /// length is checked first, so no slot survives from a prior round — and
    /// advances `floor_reply_seq`. If its seq exceeds the prune threshold
    /// ([`Self::floor_prune_seq`]) it also latches the round POST-PRUNE fresh
    /// ([`Self::floor_round_is_fresh`]) until the next prune. Excess entries beyond
    /// `num_players` are ignored; a reported `Frame::NULL` slot makes the session
    /// fold fall back to `last_frame`.
    fn on_floor_reply(&mut self, body: &FloorReply) {
        // Round 0 is reserved and never requested, so no honest peer echoes
        // it: reject it before the serial comparison would call it stale.
        if body.round_seq == 0 {
            self.floor_messages_rejected = self.floor_messages_rejected.saturating_add(1);
            return;
        }
        if !floor_round_seq_is_newer(body.round_seq, self.floor_reply_seq) {
            self.floor_replies_superseded = self.floor_replies_superseded.saturating_add(1);
            return;
        }
        let unsolicited = if self.floor_reply_seq == 0 {
            // Before the first accepted reply there is no wrapping comparison
            // baseline. Requests start at one, so numeric order is the exact
            // issued range; this rejects a forged high serial at bootstrap.
            body.round_seq > self.floor_request_seq
        } else {
            floor_round_seq_is_newer(body.round_seq, self.floor_request_seq)
        };
        if unsolicited || body.floors.len() < self.round_floor.len() {
            self.floor_messages_rejected = self.floor_messages_rejected.saturating_add(1);
            return;
        }
        for (slot, cached) in self.round_floor.iter_mut().enumerate() {
            if let Some(&floor) = body.floors.get(slot) {
                *cached = floor;
            }
        }
        self.floor_reply_seq = body.round_seq;
        // Replies are accepted in serial order, so the first accepted reply
        // serial-newer than the prune decides freshness while the gap since
        // the prune is small and the comparison unambiguous; later replies
        // only re-set the latch (#989).
        if floor_round_seq_is_newer(body.round_seq, self.floor_prune_seq) {
            self.floor_round_fresh = true;
        }
        self.check_floor_round_invariants();
    }

    /// This endpoint's cached per-slot pessimistic floor from its latest accepted
    /// [`FloorReply`] (`Frame::NULL` if none for the slot — the session fold
    /// then falls back to `last_frame`).
    pub(crate) fn round_floor(&self, handle: PlayerHandle) -> Frame {
        self.round_floor
            .get(handle.as_usize())
            .copied()
            .unwrap_or(Frame::NULL)
    }

    /// `true` when this endpoint has accepted a [`FloorReply`] that POSTDATES the
    /// most recent prune in wrapping serial order — i.e. a fresh post-prune
    /// round has completed and [`Self::round_floor`] may be trusted. A
    /// never-replied relay is never fresh, so its slot holds. The answer is
    /// latched at accept time, so it does not expire however many rounds
    /// follow (#989).
    pub(crate) fn floor_round_is_fresh(&self) -> bool {
        self.floor_round_fresh
    }

    /// Hidden diagnostics for deterministic hostile-gossip integration tests.
    pub(crate) fn floor_round_diagnostic(&self) -> (u32, u32, u32) {
        (
            self.floor_request_seq,
            self.floor_reply_seq,
            self.floor_prune_seq,
        )
    }

    /// Resets this endpoint's floor freshness on a prune: snapshots the current
    /// request sequence as the threshold, so only a reply to a request issued
    /// AFTER this prune counts as fresh again (the spec's `ackFresh` reset). The
    /// session calls this on EVERY endpoint whenever ANY remote is pruned.
    pub(crate) fn reset_floor_freshness(&mut self) {
        self.floor_prune_seq = self.floor_request_seq;
        self.floor_round_fresh = false;
        self.check_floor_round_invariants();
    }

    /// Diagnostic floor-round state invariants, checked at the end of every
    /// method that mutates floor-round state. Violations are reported instead
    /// of panicking so debug and paranoid deployments preserve availability.
    /// The relations:
    ///
    /// 1. `floor_reply_seq` is not serial-newer than `floor_request_seq` — a
    ///    reply is accepted only for a request actually issued.
    /// 2. While the round is not yet fresh, `floor_prune_seq` is not
    ///    serial-newer than `floor_request_seq` — a prune snapshots the current
    ///    request serial. Once a fresh reply is latched the prune serial is
    ///    spent, and requests may legitimately run more than half the serial
    ///    space past it (#989).
    /// 3. A fresh round has an accepted reply (`floor_reply_seq != 0`). The
    ///    latch is stored state, so a future partial reset that zeroed the
    ///    serials but left it set would release the slot hold on a floor the
    ///    relay never reported (#989 review).
    /// 4. `round_floor.len() == peer_connect_status.len()` — both are seeded to
    ///    `num_players` at construction and neither is ever resized, so the
    ///    per-slot floor cache must stay parallel to the connect-status cache.
    ///
    /// The checks compile to a no-op in ordinary release builds and remain
    /// active when debug assertions or the `paranoid` feature are enabled.
    fn check_floor_round_invariants(&self) {
        if !cfg!(any(debug_assertions, feature = "paranoid")) {
            return;
        }
        if floor_round_seq_is_newer(self.floor_reply_seq, self.floor_request_seq) {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::Invariant,
                "floor reply seq {} exceeds request seq {}",
                self.floor_reply_seq,
                self.floor_request_seq
            );
        }
        if !self.floor_round_fresh
            && floor_round_seq_is_newer(self.floor_prune_seq, self.floor_request_seq)
        {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::Invariant,
                "floor prune seq {} exceeds request seq {}",
                self.floor_prune_seq,
                self.floor_request_seq
            );
        }
        if self.floor_round_fresh && self.floor_reply_seq == 0 {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::Invariant,
                "floor round is fresh without an accepted reply (prune seq {})",
                self.floor_prune_seq
            );
        }
        if self.round_floor.len() != self.peer_connect_status.len() {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::Invariant,
                "round_floor length {} differs from peer_connect_status length {}",
                self.round_floor.len(),
                self.peer_connect_status.len()
            );
        }
    }

    /// Upon receiving a `ChecksumReport`, add it to the checksum history
    fn on_checksum_report(&mut self, body: &ChecksumReport) {
        let interval = if let DesyncDetection::On { interval } = self.desync_detection {
            interval
        } else {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::Configuration,
                "Received checksum report, but desync detection is off. Check that configuration is consistent between peers."
            );
            1
        };

        let max_history = self.protocol_config.max_checksum_history;
        // While our slot is connected at the peer, it cannot confirm, and so
        // cannot checksum, a frame past our own input for it. Once we have sent
        // this endpoint an input, its newest frame bounds the reports we can
        // compare now, so a peer-controlled far-future frame must not anchor
        // retention or outlive comparable reports at the cap (#939).
        // Acceptance is unchanged; with nothing sent yet, so is retention.
        let sent_horizon = self
            .pending_output
            .back()
            .map_or(self.last_acked_input.frame, |input| input.frame);
        let anchor = if sent_horizon.is_null() {
            body.frame
        } else {
            std::cmp::min(body.frame, sent_horizon)
        };
        if self.pending_checksums.len() >= max_history {
            // Calculate frames to keep, using saturating arithmetic to prevent underflow
            let history_frames = i32::try_from(max_history).unwrap_or(i32::MAX);
            let interval_frames = i32::try_from(interval).unwrap_or(i32::MAX);
            let frames_to_subtract = history_frames
                .saturating_sub(1)
                .saturating_mul(interval_frames);
            let oldest_frame_to_keep = safe_frame_sub!(
                anchor,
                frames_to_subtract,
                "UdpProtocol::on_checksum_report"
            );
            self.pending_checksums
                .retain(|&frame, _| frame >= oldest_frame_to_keep);
            self.pending_checksum_basis_tokens
                .retain(|&frame, _| frame >= oldest_frame_to_keep);
        }
        self.pending_checksums.insert(body.frame, body.checksum);
        self.pending_checksum_basis_tokens
            .insert(body.frame, body.basis_token);

        // `body.frame` is peer-controlled: a strictly descending report stream
        // makes the frame-relative retain above keep every existing entry, so
        // it cannot be the only bound. Enforce the configured count cap
        // unconditionally, dropping the lowest frames just as an in-order
        // stream's retain would, except that entries past the sent horizon
        // (which cannot be compared yet) go first (#939).
        while self.pending_checksums.len() > max_history {
            let above_horizon = !sent_horizon.is_null()
                && self
                    .pending_checksums
                    .last_key_value()
                    .is_some_and(|(&frame, _)| frame > sent_horizon);
            let evicted = if above_horizon {
                self.pending_checksums.pop_last()
            } else {
                self.pending_checksums.pop_first()
            };
            let Some((frame, _checksum)) = evicted else {
                break;
            };
            self.pending_checksum_basis_tokens.remove(&frame);
        }
    }

    /// Basis token attached to a pending checksum report.
    ///
    /// Direct test fixtures that predate the metadata carry no entry; they
    /// describe an unrewritten basis and default to `0`.
    pub(crate) fn pending_checksum_basis_token(&self, frame: Frame) -> u64 {
        self.pending_checksum_basis_tokens
            .get(&frame)
            .copied()
            .unwrap_or(0)
    }

    /// Upon receiving a `JoinRequest`, store the requested slot for the orchestration
    /// layer to drain via [`take_pending_join_request`](Self::take_pending_join_request).
    #[cfg(feature = "hot-join")]
    fn on_join_request(&mut self, body: &JoinRequest) {
        self.pending_join_request = Some(body.player_handle);
    }

    /// Upon receiving a `StateSnapshot`, store it for the orchestration layer to drain
    /// via [`take_received_snapshot`](Self::take_received_snapshot).
    #[cfg(feature = "hot-join")]
    fn on_state_snapshot(&mut self, body: &StateSnapshot) {
        self.received_snapshot = Some(body.clone());
    }

    /// Upon receiving a `StateSnapshotAck`, store the acked frame for the orchestration
    /// layer to drain via [`take_received_snapshot_ack`](Self::take_received_snapshot_ack).
    #[cfg(feature = "hot-join")]
    fn on_state_snapshot_ack(&mut self, body: &StateSnapshotAck) {
        self.received_snapshot_ack = Some(body.frame);
    }

    /// Upon receiving a `ReactivateSlot`, store it for the orchestration layer to drain
    /// via [`take_received_reactivate_slot`](Self::take_received_reactivate_slot).
    #[cfg(feature = "hot-join")]
    fn on_reactivate_slot(&mut self, body: &ReactivateSlot) {
        self.received_reactivate_slot = Some(body.clone());
    }

    /// Upon receiving a `ReactivateSlotAck`, store it for the orchestration layer to
    /// drain via [`take_received_reactivate_slot_ack`](Self::take_received_reactivate_slot_ack).
    #[cfg(feature = "hot-join")]
    fn on_reactivate_slot_ack(&mut self, body: &ReactivateSlotAck) {
        self.received_reactivate_slot_ack = Some(body.clone());
    }

    /// Upon receiving a `JoinCommitted`, store it for the orchestration layer to
    /// drain via [`take_received_join_committed`](Self::take_received_join_committed).
    #[cfg(feature = "hot-join")]
    fn on_join_committed(&mut self, body: &JoinCommitted) {
        self.received_join_committed = Some(body.clone());
    }

    /// Upon receiving a `JoinAborted`, store it for the orchestration layer to
    /// drain via [`take_received_join_aborted`](Self::take_received_join_aborted).
    #[cfg(feature = "hot-join")]
    fn on_join_aborted(&mut self, body: &JoinAborted) {
        self.received_join_aborted = Some(body.clone());
    }

    /// Returns the frame of the last received input
    fn last_recv_frame(&self) -> Frame {
        match self.recv_inputs.last_key_value() {
            Some((&frame, _)) => frame,
            None => Frame::NULL,
        }
    }

    /// Drops received inputs older than the configured history window.
    ///
    /// `recv_inputs` is keyed by frame in ascending order, so the stale prefix
    /// is popped in O(pruned) rather than scanning the whole map. The frame at
    /// exactly `last_recv_frame - history_frames` is retained (inclusive
    /// floor).
    fn prune_recv_inputs(&mut self) {
        let last_recv_frame = self.last_recv_frame();
        let history_frames = self
            .protocol_config
            .input_history_multiplier
            .checked_mul(self.max_prediction)
            .and_then(|frames| i32::try_from(frames).ok())
            .unwrap_or(i32::MAX);
        let prune_floor = safe_frame_sub!(
            last_recv_frame,
            history_frames,
            "UdpProtocol::on_input history prune"
        );
        while self
            .recv_inputs
            .first_key_value()
            .is_some_and(|(&frame, _)| frame < prune_floor)
        {
            self.recv_inputs.pop_first();
        }
    }

    pub(crate) fn send_checksum_report(
        &mut self,
        frame_to_send: Frame,
        checksum: u128,
        basis_token: u64,
    ) {
        let body = ChecksumReport {
            frame: frame_to_send,
            checksum,
            basis_token,
        };
        self.queue_message(MessageBody::ChecksumReport(body));
    }

    /// Queues one coordinated graceful-drop control message. No-op unless the
    /// endpoint is running; synchronization and terminal states cannot carry a
    /// lifecycle operation from an unbound or closed connection era.
    #[allow(dead_code)] // consumed by session orchestration in the next D14 layer
    pub(crate) fn send_drop_control_message(&mut self, message: DropControlMessage) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(message.into_body());
    }

    /// Returns the number of coordinated graceful-drop messages currently
    /// staged in the bounded endpoint mailbox.
    #[must_use]
    pub(crate) fn received_drop_message_count(&self) -> usize {
        self.received_drop_messages.len()
    }

    /// Drains every coordinated graceful-drop control message staged since the
    /// previous drain. The endpoint mailbox itself is bounded by
    /// [`MAX_RECEIVED_DROP_MESSAGES`].
    #[allow(dead_code)] // consumed by session orchestration in the next D14 layer
    pub(crate) fn take_received_drop_messages(&mut self) -> Drain<'_, DropControlMessage> {
        self.drop_mailbox_warning_sent = false;
        self.received_drop_messages.drain(..)
    }

    /// Queues a `JoinRequest` for the slot `player_handle`. No-op unless `Running`.
    // dead_code: consumed by chunk 5's session orchestration; only the message +
    // protocol layer lands in this chunk.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub(crate) fn send_join_request(&mut self, player_handle: usize) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(MessageBody::JoinRequest(JoinRequest { player_handle }));
    }

    /// Queues a `StateSnapshot`. No-op unless `Running`.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub(crate) fn send_state_snapshot(&mut self, snapshot: StateSnapshot) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(MessageBody::StateSnapshot(snapshot));
    }

    /// Queues a `StateSnapshotAck` for `frame`. No-op unless `Running`.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub(crate) fn send_state_snapshot_ack(&mut self, frame: Frame) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(MessageBody::StateSnapshotAck(StateSnapshotAck { frame }));
    }

    /// Queues a `ReactivateSlot` reopening `handle` at `frame`. No-op unless `Running`.
    #[cfg(feature = "hot-join")]
    pub(crate) fn send_reactivate_slot(&mut self, handle: usize, frame: Frame) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(MessageBody::ReactivateSlot(ReactivateSlot {
            handle,
            frame,
        }));
    }

    /// Queues a `ReactivateSlotAck` for `handle` at `frame`; `concluded` says
    /// nothing for the attempt is pending here any more. No-op unless `Running`.
    #[cfg(feature = "hot-join")]
    pub(crate) fn send_reactivate_slot_ack(
        &mut self,
        handle: usize,
        frame: Frame,
        concluded: bool,
    ) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(MessageBody::ReactivateSlotAck(ReactivateSlotAck {
            handle,
            frame,
            concluded,
        }));
    }

    /// Queues a `JoinCommitted` for `handle` at activation frame `frame`. No-op
    /// unless `Running`.
    #[cfg(feature = "hot-join")]
    pub(crate) fn send_join_committed(&mut self, handle: usize, frame: Frame) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(MessageBody::JoinCommitted(JoinCommitted { handle, frame }));
    }

    /// Queues a `JoinAborted` for `handle` at activation frame `frame`. No-op
    /// unless `Running`.
    #[cfg(feature = "hot-join")]
    pub(crate) fn send_join_aborted(&mut self, handle: usize, frame: Frame) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(MessageBody::JoinAborted(JoinAborted { handle, frame }));
    }

    /// Drains the most recently received `JoinRequest`'s requested slot, if any.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub(crate) fn take_pending_join_request(&mut self) -> Option<usize> {
        self.pending_join_request.take()
    }

    /// Test seam: stage a pending `JoinRequest` for `handle` exactly as if one
    /// had arrived from the peer, without driving the full sync + message path.
    /// Used to unit-test the host-side join-request authorization gate.
    #[cfg(all(test, feature = "hot-join"))]
    pub(crate) fn set_pending_join_request_for_test(&mut self, handle: usize) {
        self.pending_join_request = Some(handle);
    }

    /// Drains the most recently received `StateSnapshot`, if any.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub(crate) fn take_received_snapshot(&mut self) -> Option<StateSnapshot> {
        self.received_snapshot.take()
    }

    /// Drains the most recently received `StateSnapshotAck` frame, if any.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub(crate) fn take_received_snapshot_ack(&mut self) -> Option<Frame> {
        self.received_snapshot_ack.take()
    }

    /// Drains the most recently received `ReactivateSlot`, if any.
    #[cfg(feature = "hot-join")]
    pub(crate) fn take_received_reactivate_slot(&mut self) -> Option<ReactivateSlot> {
        self.received_reactivate_slot.take()
    }

    /// Drains the most recently received `ReactivateSlotAck`, if any.
    #[cfg(feature = "hot-join")]
    pub(crate) fn take_received_reactivate_slot_ack(&mut self) -> Option<ReactivateSlotAck> {
        self.received_reactivate_slot_ack.take()
    }

    /// Drains the most recently received `JoinCommitted`, if any.
    #[cfg(feature = "hot-join")]
    pub(crate) fn take_received_join_committed(&mut self) -> Option<JoinCommitted> {
        self.received_join_committed.take()
    }

    /// Drains the most recently received `JoinAborted`, if any.
    #[cfg(feature = "hot-join")]
    pub(crate) fn take_received_join_aborted(&mut self) -> Option<JoinAborted> {
        self.received_join_aborted.take()
    }

    /// Test seam: stage a received `ReactivateSlot` exactly as if one had arrived
    /// from the peer, without forging the conn_id-validated wire path. Used by
    /// session-level survivor fail-closed-validation tests. Mirrors
    /// [`set_pending_join_request_for_test`](Self::set_pending_join_request_for_test).
    #[cfg(all(test, feature = "hot-join"))]
    pub(crate) fn set_received_reactivate_slot_for_test(&mut self, body: ReactivateSlot) {
        self.received_reactivate_slot = Some(body);
    }

    /// Test seam: stage a received `JoinCommitted` (see
    /// [`set_received_reactivate_slot_for_test`](Self::set_received_reactivate_slot_for_test)).
    #[cfg(all(test, feature = "hot-join"))]
    pub(crate) fn set_received_join_committed_for_test(&mut self, body: JoinCommitted) {
        self.received_join_committed = Some(body);
    }

    /// Test seam: stage a received `JoinAborted` (see
    /// [`set_received_reactivate_slot_for_test`](Self::set_received_reactivate_slot_for_test)).
    #[cfg(all(test, feature = "hot-join"))]
    pub(crate) fn set_received_join_aborted_for_test(&mut self, body: JoinAborted) {
        self.received_join_aborted = Some(body);
    }

    /// Test seam: stage a received `StateSnapshot` (see
    /// [`set_received_reactivate_slot_for_test`](Self::set_received_reactivate_slot_for_test)).
    #[cfg(all(test, feature = "hot-join"))]
    pub(crate) fn set_received_snapshot_for_test(&mut self, body: StateSnapshot) {
        self.received_snapshot = Some(body);
    }

    /// Test seam: reads whether this endpoint currently defers (ignores)
    /// incoming `Input` messages — pins the joiner-side un-defer contract.
    #[cfg(all(test, feature = "hot-join"))]
    pub(crate) fn defers_input_processing(&self) -> bool {
        self.defer_input_processing
    }

    /// Sets whether this endpoint defers (ignores) incoming `Input` messages.
    /// See `defer_input_processing`.
    #[cfg(feature = "hot-join")]
    #[allow(dead_code)]
    pub(crate) fn set_defer_input_processing(&mut self, defer: bool) {
        self.defer_input_processing = defer;
        self.deferred_input_start = None;
    }

    /// Resumes `Input` processing on a hot-joiner's endpoint once its snapshot
    /// is applied at `activation_frame`. Until an input arrives, one that
    /// starts past `activation_frame` is held back. See `first_input_frame`.
    #[cfg(feature = "hot-join")]
    pub(crate) fn resume_input_processing_from(&mut self, activation_frame: Frame) {
        self.set_defer_input_processing(false);
        self.first_input_frame = Some(activation_frame);
    }

    /// Drains the `start_frame` of the newest non-empty `Input` that arrived
    /// while input processing was deferred. See `deferred_input_start`.
    #[cfg(feature = "hot-join")]
    pub(crate) fn take_deferred_input_start(&mut self) -> Option<Frame> {
        self.deferred_input_start.take()
    }

    /// Re-seeds this endpoint's cached view of `handle`'s connection status to
    /// `{connected, last_frame}` — the N-peer slot-reactivation un-stick. The
    /// seed deliberately does **not** arm the slot's `reactivation_floor`;
    /// only [`arm_reactivation_floor`](Self::arm_reactivation_floor) does,
    /// and only at commit-evidence points (see both docs for why a
    /// reopen-armed floor is a liveness bug).
    ///
    /// The gossip merge ([`merge_peer_connect_status`]) is deliberately
    /// **sticky-disconnected**: once a peer claims a slot disconnected, later
    /// `connected` gossip never resurrects the cached view (that stickiness is
    /// what makes drop convergence loss/reorder-safe, and it is also what makes
    /// an *aborted* reactivation attempt's transient `connected` gossip
    /// invisible to non-participants). A **committed** reactivation therefore
    /// needs this explicit out-of-band reset, invoked by the session at its own
    /// reactivation points (coordinator commit; survivor reopen and
    /// commit-receipt) — every mesh member un-sticks its own caches when *it*
    /// learns the slot is live. `last_frame` is seeded to `F - 1` (the agreed
    /// pre-activation bound every reopening peer also stamps locally), which is
    /// faithful: every participant of a committed attempt reopens the slot at
    /// exactly `F`. Subsequent genuine gossip max-merges forward from there.
    /// A pre-commit (reopen-time) seed is equally safe without a floor: a
    /// stale `disconnected` claim re-sticking the cache mid-attempt is
    /// tolerated by design — the session's pending-reactivation shield keeps
    /// the fold off the slot for the attempt's lifetime, and the
    /// commit-receipt re-seed un-sticks the cache again — while after an
    /// ABORT the re-stuck `{disconnected, f0}` view is exactly the state the
    /// mesh re-converges on.
    ///
    /// [`merge_peer_connect_status`]: Self::merge_peer_connect_status
    #[cfg(feature = "hot-join")]
    pub(crate) fn seed_peer_connect_status_for_reactivation(
        &mut self,
        handle: PlayerHandle,
        last_frame: Frame,
    ) {
        if let Some(&status) = self.peer_connect_status.get(handle.as_usize()) {
            self.store_peer_connect_status(
                handle,
                ConnectionStatus {
                    disconnected: false,
                    last_frame,
                    // Preserve the cached generation. This is the receiver-side
                    // player-mesh cache, whose `epoch` is inert: the confirmed/freeze
                    // folds read only `disconnected`/`last_frame`, and a spectator
                    // consumes each host's own armed `local_connect_status`, never
                    // this relayed cache (`merge_peer_connect_status` likewise never
                    // copies a sender's epoch in). Preserved only to avoid a spurious
                    // field reset.
                    ..status
                },
            );
        }
    }

    /// Seeds this (freshly rebuilt joiner) endpoint's cached view of `handle`
    /// to `status` WITHOUT arming the reactivation floor — the N-peer
    /// joiner-endpoint cache bootstrap.
    ///
    /// A rearmed joiner endpoint holds default `{connected, NULL}` caches for
    /// EVERY slot; once it is un-reserved at the reactivation point, those
    /// NULL terms enter the session's confirmed-frame fold and pin the
    /// session's confirmed frame at `NULL` until the joiner's first own
    /// gossip arrives — a mesh-wide stall window (and, for a capped survivor,
    /// a gossip-silence wedge that can starve the coordinator's
    /// wait-then-capture gate). The session therefore bootstraps the caches
    /// at its reactivation point with claims the snapshot contract makes
    /// faithful: the joiner participates only by acking the snapshot at
    /// `S = F - 1`, which bakes in every slot's effects through `S`, so live
    /// slots are claimed `{connected, min(local view, F - 1)}` and dropped
    /// slots keep the agreed frozen view. Soundness: every fold consuming
    /// these claims `min`s them with the folding session's own receipts, so a
    /// bootstrap claim can never make a session confirm an input it does not
    /// hold — it only stops the rebuilt endpoint from vetoing with `NULL`.
    /// The floor is NOT armed here: the floor's `>= F - 1` re-drop theorem
    /// holds only for the reactivated slot itself (other slots can genuinely
    /// re-drop below `F - 1` when a lagging third party's receipt trails the
    /// snapshot frame).
    #[cfg(feature = "hot-join")]
    pub(crate) fn seed_peer_connect_status_for_joiner_bootstrap(
        &mut self,
        handle: PlayerHandle,
        status: ConnectionStatus,
    ) {
        self.store_peer_connect_status(handle, status);
    }

    /// Arms the slot's `reactivation_floor` (see that field's documentation)
    /// at `floor_frame` (`F - 1`), max-monotone across reactivations.
    ///
    /// MUST be called only at a **commit-evidence point** (coordinator commit,
    /// survivor `JoinCommitted` receipt, or a commit-evidence implied/local
    /// close): the floor's `>= F - 1` re-drop theorem is valid only in
    /// committed worlds. Arming at the (pre-commit) survivor reopen is a
    /// liveness bug (session-33 round-2 review Finding 1): after an ABORT the
    /// mesh's live convergence target is the pre-attempt freeze `f0 < F - 1`
    /// — exactly what an armed floor filters — so a post-reopen-aborted
    /// survivor would pin its confirmed frame at `F - 1` forever and stall
    /// the mesh. The pre-commit window needs no floor: the session's
    /// pending-reactivation shield exempts the slot from the disconnect-
    /// convergence fold for the attempt's whole lifetime, and the
    /// commit-receipt re-seed un-sticks any cache a stale claim re-stuck
    /// mid-attempt.
    ///
    /// Once armed the floor persists for the endpoint's lifetime (every
    /// world in which it armed is committed, so the genuine convergence
    /// target is always `>= F - 1`); only
    /// [`rearm_for_rejoin`](Self::rearm_for_rejoin) resets it (constructor
    /// rebuild) — and the rearmed endpoint is the JOINER's, which is
    /// fold-excluded (reserved) until its own next reopen re-seeds it, so the
    /// reset floor is never consulted while stale.
    #[cfg(feature = "hot-join")]
    pub(crate) fn arm_reactivation_floor(&mut self, handle: PlayerHandle, floor_frame: Frame) {
        if let Some(floor) = self.reactivation_floor.get_mut(handle.as_usize()) {
            *floor = if floor.is_null() {
                floor_frame
            } else {
                std::cmp::max(*floor, floor_frame)
            };
        }
    }

    /// Test seam: the slot's current reactivation floor ([`Frame::NULL`] when
    /// unarmed or out of range) — lets session tests pin the floor's
    /// commit-evidence-only lifecycle.
    #[cfg(all(test, feature = "hot-join"))]
    pub(crate) fn reactivation_floor_for_test(&self, handle: PlayerHandle) -> Frame {
        self.reactivation_floor
            .get(handle.as_usize())
            .copied()
            .unwrap_or(Frame::NULL)
    }

    /// Drops all unacked entries from `pending_output` (the host's queue of
    /// inputs awaiting the peer's ack).
    ///
    /// Used when a hot-join serve is aborted at the Phase-4 timeout: while a
    /// serve is open the host is paused and never sends inputs, but inputs may
    /// have accumulated *before* the pause began. Once the serve aborts the host
    /// resumes solo and `send_encoded_input` would otherwise see a full `pending_output`
    /// (the abandoned joiner never acked) and emit `Event::Disconnected` on every
    /// subsequent frame. The aborted joiner never needs these pre-snapshot host
    /// inputs (a future join loads a snapshot), so discarding them is safe and
    /// stops the disconnect spam. `last_acked_input` is left intact so the
    /// reference byte-length used to validate later sends stays valid.
    ///
    /// An N-peer survivor also discards a joiner's unacknowledged stream when
    /// the coordinator aborts a reopened attempt (#1074). The next stream
    /// starts again from the blank, which its batches flag in
    /// [`Input::blank_reference`], so a batch of the discarded stream that
    /// arrives first cannot change how the joiner decodes the new one.
    #[cfg(feature = "hot-join")]
    pub(crate) fn clear_pending_output(&mut self) {
        self.pending_output.clear();
        self.pending_status_runs.clear();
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

// ============================================================================
// Property-Based Tests for Protocol State Machine
// ============================================================================
//
// These tests verify invariants of the UDP protocol state machine using proptest.
//
// # Invariants Tested
//
// ## State Machine Invariants (INV-PROTO)
// - INV-PROTO-1: State transitions are valid (follow state diagram)
// - INV-PROTO-2: sync_remaining_roundtrips never exceeds num_sync_packets
// - INV-PROTO-3: sync_remaining_roundtrips is non-negative (decrements correctly)
// - INV-PROTO-4: Connection ID number is never zero
// - INV-PROTO-5: State predicates are consistent (is_running, is_synchronized)
// - INV-PROTO-6: Input frame sequence is monotonic
// - INV-PROTO-7: Checksum history is bounded
//
// ## Message Handling Invariants
// - INV-PROTO-8: Sync replies only decrement counter for valid random values
// - INV-PROTO-9: Messages in shutdown state are dropped

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod property_tests;

// =============================================================================
// Kani Formal Verification Proofs
//
// These proofs verify core invariants of the UDP protocol layer using exhaustive
// symbolic verification. Kani explores ALL possible values within the specified
// bounds.
//
// ## Verified Invariants
//
// 1. **Frame Arithmetic**: Frame::is_null() correctly identifies NULL frames
// 2. **PlayerHandle Preservation**: Handle indices are preserved through operations
// 3. **ConnectionStatus Invariants**: last_frame is always set correctly
//
// ## Design Notes
//
// The UdpProtocol type is complex with many dependencies (Vec, BTreeMap, Instant).
// We focus on verifying types that CAN be instantiated in Kani:
// - ConnectionStatus: Simple struct with primitives
// - Frame: Wrapper around i32
// - PlayerHandle: Wrapper around usize
// =============================================================================
#[cfg(kani)]
// Syntax-only cargo-mutants skip marker; Kani owns this cfg-disabled proof module.
#[cfg_attr(any(), mutants::skip)]
mod kani_proofs;
