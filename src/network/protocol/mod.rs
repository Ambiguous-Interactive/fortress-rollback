//! UDP protocol endpoint for one remote peer.

mod event;
#[cfg(feature = "trace-validation")]
#[doc(hidden)]
mod handshake_trace;
mod input_bytes;
mod reported_status;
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
pub(crate) use reported_status::ReportedStatus;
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
use crate::network::input_fingerprint::{Claim, InputFingerprint};
use crate::network::messages::{
    ChecksumReport, ConnectionStatus, DropAbort, DropBackfill, DropCommit, DropPrepare, DropReport,
    DropReportStage, FloorReply, FloorRequest, Goodbye, Input, InputAck, InputRequest, Message,
    MessageBody, MessageHeader, QualityReply, QualityReport, Ready, RelayedInput,
    SessionConfigBlock, SlotClaim, SyncReply, SyncRequest,
};
#[cfg(feature = "hot-join")]
use crate::network::messages::{
    JoinAborted, JoinCommitted, JoinRequest, ReactivateSlot, ReactivateSlotAck, StateSnapshot,
    StateSnapshotAck,
};
use crate::rle;
use crate::rng::{os_secret, random, Pcg32, Rng, SeedableRng};
use crate::sessions::config::{validate_disconnect_timing, ProtocolConfig, SyncConfig};
use crate::sessions::window::PredictionWindow;
use crate::telemetry::{ViolationKind, ViolationSeverity};
use crate::time_sync::{TimeSync, TimeSyncConfig};
use crate::{report_violation, safe_frame_add, safe_frame_sub};

/// Encodes one frame of inputs into `bytes`, reusing its capacity, and returns the frame,
/// or `None` after reporting a violation. A session encodes once and hands the bytes to
/// every endpoint's [`UdpProtocol::send_encoded_input`] (#893). Call it only after an
/// endpoint is ready ([`UdpProtocol::ready_to_send_input`]), so a failed encode never skips
/// an endpoint's pending-output disconnect.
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

/// Whether `candidate` is newer than `baseline` in the wrapping floor-round serial space,
/// where zero means "no round yet". Unambiguous while the two are less than half the serial
/// space apart.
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
/// Consecutive polls at one instant after which an owed [`InputAck`] goes out anyway
/// (#1035), so a stopped or coarse injected clock cannot hold it. A poll and the next
/// advance's own poll make two, so a steady loop still carries the ack on its Input.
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
const SLOT_DIGEST_DOMAIN: &[u8; 8] = b"FRv6-slt";
const HOT_JOIN_FEATURE: u32 = 1 << 0;
/// Per-endpoint D14 carrier mailbox bound, aligned with the raw receive-poll cap.
const MAX_RECEIVED_DROP_MESSAGES: usize = crate::network::MAX_RECEIVE_MESSAGES_PER_POLL;
/// Bound on outstanding sync-request IDs, so a peer that never replies cannot grow the set
/// by one ID per retry. IDs are random, so pruning the lowest drops an arbitrary earlier
/// request; a reply to any retained ID still advances the handshake.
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
/// `min_compat_version` is reserved for a future speak-down policy. Range negotiation is
/// not implemented: a received floor other than [`crate::PROTOCOL_VERSION`] is a terminal
/// [`IncompatibleSessionReason::ProtocolVersion`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HandshakeConfig {
    min_compat_version: u8,
    features: u32,
    config: SessionConfigBlock,
    config_digest: u64,
    /// The sender's own slots, which [`Self::first_mismatch`] cannot compare: each side holds
    /// different ones. See [`UdpProtocol::compare_slots`].
    slots: SlotClaim,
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
            slots: SlotClaim::default(),
        }
    }

    const fn from_request(request: SyncRequest) -> Self {
        Self {
            min_compat_version: request.min_compat_version,
            features: request.features,
            config: request.config,
            config_digest: request.config_digest,
            slots: request.slots,
        }
    }

    const fn from_reply(reply: SyncReply) -> Self {
        Self {
            min_compat_version: reply.min_compat_version,
            features: reply.features,
            config: reply.config,
            config_digest: reply.config_digest,
            slots: reply.slots,
        }
    }

    const fn request(self, random_request: u32) -> SyncRequest {
        SyncRequest {
            random_request,
            min_compat_version: self.min_compat_version,
            features: self.features,
            config: self.config,
            config_digest: self.config_digest,
            slots: self.slots,
        }
    }

    const fn reply(self, random_reply: u32, secret: u128) -> SyncReply {
        SyncReply {
            random_reply,
            min_compat_version: self.min_compat_version,
            features: self.features,
            config: self.config,
            config_digest: self.config_digest,
            slots: self.slots,
            secret,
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

/// What a peer that plays `sender` and registered `receiver` for the other side sends. Both lists
/// are in ascending order.
///
/// The digest covers both lists, so the two ends of a link always reach the same verdict: a peer
/// also learns that the other one registered the wrong slots for it.
fn slot_claim(sender: &[PlayerHandle], receiver: &[PlayerHandle]) -> SlotClaim {
    let mut hasher = DeterministicHasher::new();
    hasher.write(SLOT_DIGEST_DOMAIN);
    for slots in [sender, receiver] {
        // The length keeps a slot from moving between the lists unnoticed.
        hasher.write(&(slots.len() as u64).to_le_bytes());
        for slot in slots {
            hasher.write(&(slot.as_usize() as u64).to_le_bytes());
        }
    }
    SlotClaim {
        // The session's player count fits in a `u16`, so this never saturates.
        count: u16::try_from(sender.len()).unwrap_or(u16::MAX),
        digest: hasher.finish(),
    }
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

/// A removal that the peer reports and the session has not accepted (#1283).
#[derive(Clone, Copy, Debug)]
pub(crate) struct RemovalReport {
    last_frame: Frame,
    /// When the peer first reported it.
    pub(crate) since: Instant,
    /// The session has disbelieved it.
    pub(crate) refuted: bool,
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
    /// Retained so [`Self::rearm_for_rejoin`] can rebuild this endpoint.
    #[cfg(feature = "hot-join")]
    local_players: usize,
    handles: Arc<[PlayerHandle]>,
    send_queue: VecDeque<Message>,
    event_queue: VecDeque<Event<T>>,
    /// Bounded running-state mailbox drained by session-level D14 orchestration.
    received_drop_messages: VecDeque<DropControlMessage>,
    /// What the peer last said about the start of the match (#1252).
    peer_ready: Option<Ready>,
    owes_ready_answer: bool,
    last_ready_time: Option<Instant>,
    handshake_round_trip: Duration,
    /// The newest request and answer for each player (#1256).
    input_requests: Vec<InputRequest>,
    first_input: Option<Frame>,
    last_new_input: Option<Instant>,
    last_new_report: Option<Instant>,
    relayed_inputs: Vec<RelayedInput>,
    /// Limits the full-mailbox diagnostic to one per drain.
    drop_mailbox_warning_sent: bool,
    /// Opt-in bounded runtime-refinement trace. Absent from normal builds.
    #[cfg(feature = "trace-validation")]
    handshake_trace: Option<HandshakeTraceRecorder>,

    // state
    state: ProtocolState,
    sync_remaining_roundtrips: u32,
    sync_random_requests: BTreeSet<u32>,
    /// Includes retries.
    sync_requests_sent: u32,
    sync_retry_warning_sent: bool,
    sync_duration_warning_sent: bool,
    /// Latched: the timeout is reported once per endpoint era.
    sync_timeout_event_sent: bool,
    running_last_quality_report: Instant,
    running_last_input_recv: Instant,
    /// Whether this endpoint owes its peer an [`InputAck`] (#1035). Set by an `Input` that
    /// brings at most one new frame, cleared when any `Input` (which carries the same
    /// cumulative ack) or `InputAck` is queued, so a peer that sends an `Input` every frame
    /// sends no ack alone. Otherwise `poll` sends the ack once it has waited
    /// [`Self::input_ack_delay`] and this endpoint's own next `Input` is overdue
    /// ([`Self::own_input_overdue`]), once it has waited [`Self::input_ack_max_wait`], or
    /// after [`INPUT_ACK_STOPPED_CLOCK_POLLS`] polls at one instant. `on_input` acks some
    /// batches at once instead.
    input_ack_owed: bool,
    /// Consecutive polls at one instant that have seen the current owed ack (0 until a poll
    /// first sees it), then the instant of the last of them and the time of the first poll
    /// that saw the ack.
    input_ack_owed_polls: u8,
    input_ack_last_poll: Instant,
    input_ack_owed_since: Instant,
    /// When this endpoint last queued an `Input`: the cadence an owed ack waits on (#1042).
    last_input_queued: Option<Instant>,
    disconnect_notify_sent: bool,
    disconnect_event_sent: bool,
    /// See [`Self::set_hold_timeout`].
    hold_timeout: bool,
    /// See [`Self::set_halted`].
    halted: bool,
    last_halt_goodbye: Option<Instant>,

    // constants
    disconnect_timeout: Duration,
    disconnect_notify_start: Duration,
    shutdown_started_at: Instant,
    fps: usize,
    conn_id: u32,

    // sync configuration
    sync_config: SyncConfig,
    local_handshake: HandshakeConfig,
    /// The slot claim this endpoint accepts from its peer. Zero on a spectator link.
    expected_slots: SlotClaim,
    /// `None` on a spectator link, and when no third machine plays.
    input_fingerprint: Option<InputFingerprint>,
    /// See [`PeerMetrics::input_mismatches`].
    input_mismatches: u64,
    handshake_failed: Option<IncompatibleSessionReason>,
    /// Whether the peer may be a joiner. One joiner after another may try, so a refused one must
    /// not stop the handshake with the next (#1195).
    #[cfg(feature = "hot-join")]
    awaits_joiner: bool,
    /// Whether [`Event::Incompatible`] was sent. An endpoint that waits for a joiner refuses any
    /// number of messages, which must not flood the event queue.
    incompatible_reported: bool,

    // protocol configuration
    protocol_config: ProtocolConfig,

    // the other client
    peer_addr: T::Address,
    remote_conn_id: u32,
    peer_connect_status: Vec<ConnectionStatus>,
    /// Latched once any cached peer view reports a slot disconnected; only an endpoint
    /// rebuild resets it. Lets the per-advance disconnect fold skip the full-mesh scan
    /// while every view is healthy.
    peer_connect_status_has_disconnect: bool,
    /// Whether [`Self::removal_reports`] keeps the peer's reports of removals out of its view.
    hold_removal_reports: bool,
    /// Removals that the peer reported and the session has not accepted (#1283).
    removal_reports: BTreeMap<PlayerHandle, RemovalReport>,
    /// How many [`Self::peer_connect_status`] entries are disconnected. Every write must
    /// keep it exact: release builds do not recount, and the session's relay gate (#995)
    /// and its handling of uncertified gossip (#1003) rely on it.
    peer_disconnected_count: usize,
    /// Proves that `on_input` classifies a piggybacked ack exactly once.
    #[cfg(test)]
    ack_classifications: std::sync::atomic::AtomicU64,
    /// The last status snapshot shared with decoded `Event::Input`s, reused while the
    /// gossip is unchanged so repeats such as resends do not allocate.
    peer_connect_status_snapshot: Option<Arc<[ConnectionStatus]>>,
    /// Whether `Event::Input` carries a connect-status snapshot. Only the spectator's host
    /// endpoints read it, so only they opt in (#899).
    input_connect_status_snapshots: bool,

    // Floor round (S55): a relay reports its per-slot pessimistic floor through a
    // sequence-numbered `FloorRequest`/`FloorReply` exchange, not the `Input`-gossip cache,
    // which a reordered packet could leave stale-high. Modeled as `AsyncAckSoundRoundSeq`
    // in `specs/tla/DoubleFailureRelay.tla`.
    /// The peer's per-slot pessimistic floors from its latest accepted [`FloorReply`],
    /// indexed by handle; `Frame::NULL` until one arrives. Written only by
    /// [`Self::on_floor_reply`], which rewrites every slot.
    round_floor: Vec<Frame>,
    /// Serial of the latest [`FloorRequest`] sent. Zero means none yet, so the serial wraps
    /// from [`u32::MAX`] to one.
    floor_request_seq: u32,
    /// The `round_seq` of the latest accepted [`FloorReply`], whose floors `round_floor`
    /// holds (`0` = none yet).
    floor_reply_seq: u32,
    /// [`Self::floor_request_seq`] at the latest freshness reset. A reply to a newer
    /// request captures the relay's settled floor, so it makes the round fresh.
    floor_prune_seq: u32,
    /// The spec's `ackFresh`: set by an accepted reply that postdates the latest
    /// [`Self::reset_floor_freshness`], which clears it. Latched rather than re-compared on
    /// every poll, so an answering relay stays fresh after more than half the u32 serial
    /// space of rounds (#989).
    floor_round_fresh: bool,
    /// Whether the session is in the relay topology and this endpoint is a folded relay.
    /// While set, `poll` issues a [`FloorRequest`] about once per frame, without waiting
    /// for earlier replies (#979). It does not stop once the round is fresh: a floor frozen
    /// at the first post-prune reply would pin live-slot confirmation.
    floor_request_needed: bool,
    /// Dedicated timer, so quality reports and keepalives do not starve [`FloorRequest`]s.
    last_floor_request_time: Instant,
    /// The newest [`FloorRequest`] serial received that the session has not answered yet.
    pending_floor_request: Option<u32>,
    /// Whether this endpoint was in the fold at the previous [`Self::detect_fold_exit`].
    floor_round_was_folded: bool,

    // input compression
    pending_output: VecDeque<InputBytes>,
    /// On a spectator link, the connect-status each frame of `pending_output`
    /// was queued with, so a re-send keeps each frame's own (#1097). Empty on
    /// a player link, whose re-sends carry the current status.
    pending_status_runs: StatusRuns,
    /// Reusable XOR-delta scratch for input and connect-status-nudge sends.
    encode_scratch: Vec<u8>,
    last_acked_input: InputBytes,
    /// Buffers of the references that acks replaced, reused by [`Self::send_encoded_input`]
    /// so a warmed send copies the session's shared encoding without allocating (#893,
    /// #1094). Holds at most `pending_output_limit` buffers of one input frame each.
    spare_input_buffers: Vec<Vec<u8>>,
    max_prediction: PredictionWindow,
    recv_inputs: BTreeMap<Frame, InputBytes>,
    /// The newest received input that the peer has encoded a batch against. On a player link it
    /// never refers to an older one again.
    recv_reference: Frame,
    /// The blank input that a batch flagged [`blank_reference`](Input::blank_reference)
    /// decodes against (#1074).
    recv_blank_reference: Vec<u8>,

    // connect-status nudge (see `send_connect_status_nudge`)
    /// Set by the session each poll while a locally disconnected slot is not yet
    /// mesh-agreed, or while stale gossip holds confirmation below the local receipts.
    /// While set, an input-idle endpoint keeps gossiping connect status by re-sending a
    /// duplicate `Input` on the keepalive cadence.
    connect_status_nudge: bool,
    /// Dedicated timer: quality reports refresh `last_send_time` every cycle and would
    /// starve a nudge paced on it.
    last_nudge_time: Instant,
    /// Set once a nudge has been queued; other `Input`s do not touch it.
    connect_status_nudge_sent_seen: bool,
    /// When a real `Input` (fresh or retransmitted, not a nudge) was last queued. The nudge
    /// stays silent while input flows, so enabling it does not change an advancing
    /// session's packet stream. Unlike `last_send_time`, control traffic does not refresh
    /// it.
    last_input_send_time: Instant,

    // time sync
    time_sync_layer: TimeSync,
    /// Retained so [`Self::rearm_for_rejoin`] can rebuild this endpoint.
    #[cfg(feature = "hot-join")]
    time_sync_config: TimeSyncConfig,
    local_frame_advantage: i32,
    remote_frame_advantage: i32,

    // network
    /// When synchronization started.
    stats_start_time: Instant,
    // `u64`, not `usize`: on 32-bit targets such as `wasm32`, `bytes_sent` would overflow
    // after about 4 GiB.
    packets_sent: u64,
    bytes_sent: u64,
    // Counted for every message that arrives, before any state filter.
    packets_received: u64,
    bytes_received: u64,
    // Each total equals the matching packet counter: one bucket increment per packet.
    messages_sent_by_kind: MessageKindCounts,
    messages_received_by_kind: MessageKindCounts,
    // Input bytes batched into `Input` packets, before and after compression.
    input_bytes_pre_compression: u64,
    input_bytes_post_compression: u64,
    // Messages at or above the 1200-byte portable budget and the 1472-byte IPv4
    // fragmentation boundary. Every one is counted; each threshold is diagnosed once per
    // endpoint era.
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
    /// Origin of quality-report `ping` timestamps. The peer echoes `ping` verbatim, so this
    /// endpoint's own clock is enough, and an injected [`ProtocolConfig::clock`] is
    /// honored. With `SystemTime`, wall-clock adjustments could corrupt the RTT.
    ping_epoch_base: Instant,
    last_send_time: Instant,
    /// Paces the `SyncRequest` retry. `last_send_time` cannot: checksum reports and sync
    /// replies also leave a synchronizing endpoint and would postpone the retry (#1194).
    last_sync_request_time: Instant,
    last_recv_time: Instant,
    /// A poll found the peer silent for longer than [`Self::recent_silence_limit`].
    was_silent: bool,
    /// When the peer was heard again after such a silence.
    heard_again_at: Option<Instant>,

    // debug desync
    /// Pending peer-reported checksums, capped at [`ProtocolConfig::max_checksum_history`]
    /// entries whatever order the peer-controlled report frames arrive in.
    pub(crate) pending_checksums: BTreeMap<Frame, u128>,
    /// Basis token of each pending checksum report. A frame without one has the unrewritten
    /// basis (`0`).
    pub(crate) pending_checksum_basis_tokens: BTreeMap<Frame, u64>,
    /// Highest frame at which this peer's checksum matched ours. Per-peer, so verification
    /// against one remote does not leak into another's sync verdict.
    pub(crate) last_verified_frame: Option<Frame>,
    /// Earliest confirmed frame at which this peer's checksum did not match ours, with both
    /// values. Kept so [`P2PSession::sync_health`](crate::P2PSession::sync_health) goes on
    /// reporting a permanent divergence instead of falling back to `InSync` from an earlier
    /// match.
    pub(crate) checksum_mismatch_frame: Option<(Frame, u128, u128)>,
    /// How many confirmed frames this peer's checksum did not match ours on (saturating).
    /// One divergence counts once per frame it spans, so a climbing count marks a peer
    /// whose state persistently disagrees, not a one-off bad checksum. With two endpoints
    /// the library cannot tell which side is wrong, so it only surfaces the count: one
    /// advisory warning at `CHECKSUM_MISMATCH_TRUST_DOWNGRADE_THRESHOLD`, and
    /// `P2PSession::peer_checksum_mismatch_count`.
    pub(crate) checksum_mismatch_count: u32,
    desync_detection: DesyncDetection,

    /// Set by `ProtocolConfig::protocol_rng_seed` to make connection and sync-request IDs
    /// reproducible; otherwise the thread-local RNG draws them.
    protocol_rng: Option<Pcg32>,

    // hot-join messages awaiting a drain by the session; the last one received wins
    /// The requested slot.
    #[cfg(feature = "hot-join")]
    pending_join_request: Option<usize>,
    #[cfg(feature = "hot-join")]
    received_snapshot: Option<StateSnapshot>,
    /// The acked frame.
    #[cfg(feature = "hot-join")]
    received_snapshot_ack: Option<Frame>,
    #[cfg(feature = "hot-join")]
    received_reactivate_slot: Option<ReactivateSlot>,
    #[cfg(feature = "hot-join")]
    received_reactivate_slot_ack: Option<ReactivateSlotAck>,
    #[cfg(feature = "hot-join")]
    received_join_committed: Option<JoinCommitted>,
    #[cfg(feature = "hot-join")]
    received_join_aborted: Option<JoinAborted>,
    /// Per-slot bound for the gossip merge: `F - 1` for the slot's latest committed
    /// reactivation at frame `F`. The merge ignores a `disconnected` claim that froze
    /// strictly below it: such a packet left before the reactivation and would re-stick the
    /// cache for good. A genuine later drop freezes at `F - 1` or above, because every
    /// participant stamps its receipt for the slot at `F - 1` when it reopens.
    ///
    /// Armed only on commit evidence: if the attempt aborts, the mesh must still converge
    /// on the old freeze frame. "Reactivation floor" in `docs/specs/hot-join-lifecycle.md`
    /// has the argument and its one ambiguous case.
    #[cfg(feature = "hot-join")]
    reactivation_floor: Vec<Frame>,
    /// While set, `on_input` ignores `Input` messages entirely. A hot-joiner sets it until
    /// its snapshot is applied: acking the host's inputs earlier would let the host trim
    /// ones the joiner needs after loading. A 2-peer host sets it on its joiner's endpoint
    /// from the serve until the commit, and after an abort: acking input for a slot that is
    /// still disconnected would leave a permanent sequence gap.
    #[cfg(feature = "hot-join")]
    defer_input_processing: bool,
    /// The `start_frame` of the newest non-empty `Input` ignored while deferring. A 2-peer
    /// host reads it as proof that its joiner applied a snapshot: a joiner sends inputs
    /// only once it runs, starting at its activation frame (#953).
    #[cfg(feature = "hot-join")]
    deferred_input_start: Option<Frame>,
    /// The activation frame of a hot-joiner that has applied its snapshot. Until an input
    /// arrives, a batch that does not cover this frame is held back and counted in
    /// [`PeerMetrics::inputs_held_past_activation`] (#1045). Accepting one that starts
    /// later would make the stream from this frame look stale, and one that ends earlier
    /// would make it look like a gap, so the joiner could never confirm the frame.
    #[cfg(feature = "hot-join")]
    first_input_frame: Option<Frame>,
}

impl<T: Config> PartialEq for UdpProtocol<T> {
    fn eq(&self, other: &Self) -> bool {
        self.peer_addr == other.peer_addr
    }
}

/// Draws before [`draw_valid_conn_id`] forces a valid ID. A working RNG succeeds on the
/// first draw with probability `1 - 2^-16`; the bound keeps a broken one from stalling
/// endpoint construction.
const MAX_CONN_ID_DRAWS: u32 = 64;

fn draw_valid_conn_id(mut draw: impl FnMut() -> u32) -> u32 {
    let mut last = 0;
    for _ in 0..MAX_CONN_ID_DRAWS {
        last = draw();
        if super::is_valid_conn_id(last) {
            return last;
        }
    }
    // Valid: nonzero, with a nonzero low 16-bit half.
    last | 1
}

/// Fuzz-only: drives the `Input` acceptance path with arbitrary packet fields. Re-exported
/// through `__internal`; not part of the stable public API.
#[doc(hidden)]
pub fn fuzz_protocol_input_packet(
    start_frame: i32,
    ack_frame: i32,
    blank_reference: bool,
    fingerprint: Option<(u32, u32)>,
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
        PredictionWindow::new(8),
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
    if fingerprint.is_some() {
        // Players 3 and 4 are on other machines, so there is something to compare.
        protocol.num_players = 5;
        protocol.compare_slots(&[PlayerHandle::new(2)]);
        if let Some(fingerprint) = &mut protocol.input_fingerprint {
            fingerprint.set_peer_secret(1);
        }
        let _ = protocol.start_input_fingerprint();
        for frame in 0..4 {
            for player in [3, 4] {
                protocol.record_input(PlayerHandle::new(player), Frame::new(frame), &[0]);
            }
        }
    }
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
    // `byte_limit <= bytes.len()`, so the default is never taken.
    packet_bytes.extend_from_slice(bytes.get(..byte_limit).unwrap_or_default());

    let body = Input {
        peer_connect_status: status,
        start_frame: Frame::new(start_frame),
        ack_frame: Frame::new(ack_frame),
        blank_reference,
        fingerprint: fingerprint.map(|(sum, starts)| Claim { sum, starts }),
        bytes: packet_bytes,
    };
    protocol.on_input(&body);
    let _ = protocol.take_input_mismatch();

    let history_limit = protocol
        .configured_input_history()
        .max(protocol.protocol_config.pending_output_limit);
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
mod transport;

impl<T: Config> UdpProtocol<T> {
    /// Builds an endpoint in `Initializing`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        mut handles: Vec<PlayerHandle>,
        peer_addr: T::Address,
        num_players: usize,
        local_players: usize,
        max_prediction: PredictionWindow,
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
            max_prediction: narrow_u16("max_prediction", max_prediction.frames())?,
            desync_interval,
            queue_length: narrow_u32("queue_length", queue_length)?,
            pending_output_limit,
        });

        let mut protocol_rng = protocol_config.protocol_rng_seed.map(Pcg32::seed_from_u64);

        let conn_id = draw_valid_conn_id(|| match &mut protocol_rng {
            Some(rng) => rng.gen(),
            None => random(),
        });

        let handles: Arc<[PlayerHandle]> = handles.into();

        let mut peer_connect_status = Vec::new();
        peer_connect_status
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("protocol.peer_connect_status", num_players))?;
        for _ in 0..num_players {
            peer_connect_status.push(ConnectionStatus::default());
        }

        // `Frame::NULL` means no reply yet; the session's hold keeps confirmation where it
        // is until a fresh reply lands.
        let mut round_floor = Vec::new();
        round_floor
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("protocol.round_floor", num_players))?;
        for _ in 0..num_players {
            round_floor.push(Frame::NULL);
        }

        let mut recv_inputs = BTreeMap::new();
        let recv_blank = InputBytes::zeroed::<T>(recv_player_num)?;
        let recv_blank_reference = recv_blank.bytes.clone();
        recv_inputs.insert(Frame::NULL, recv_blank);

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
            peer_ready: None,
            owes_ready_answer: false,
            last_ready_time: None,
            handshake_round_trip: Duration::ZERO,
            input_requests: Vec::new(),
            first_input: None,
            last_new_input: None,
            last_new_report: None,
            relayed_inputs: Vec::new(),
            drop_mailbox_warning_sent: false,
            #[cfg(feature = "trace-validation")]
            handshake_trace: None,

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
            hold_timeout: false,
            halted: false,
            last_halt_goodbye: None,

            disconnect_timeout,
            disconnect_notify_start,
            shutdown_started_at: now,
            fps,
            conn_id,

            sync_config,
            local_handshake,
            expected_slots: SlotClaim::default(),
            input_fingerprint: None,
            input_mismatches: 0,
            handshake_failed: None,
            #[cfg(feature = "hot-join")]
            awaits_joiner: false,
            incompatible_reported: false,

            protocol_config,

            peer_addr,
            remote_conn_id: 0,
            peer_connect_status,
            peer_connect_status_has_disconnect: false,
            hold_removal_reports: false,
            removal_reports: BTreeMap::new(),
            peer_disconnected_count: 0,
            #[cfg(test)]
            ack_classifications: std::sync::atomic::AtomicU64::new(0),
            peer_connect_status_snapshot: None,
            input_connect_status_snapshots: false,

            round_floor,
            floor_request_seq: 0,
            floor_reply_seq: 0,
            floor_prune_seq: 0,
            floor_round_fresh: false,
            floor_request_needed: false,
            last_floor_request_time: now,
            pending_floor_request: None,
            floor_round_was_folded: false,

            pending_output: VecDeque::new(),
            pending_status_runs: StatusRuns::default(),
            encode_scratch: Vec::new(),
            last_acked_input,
            spare_input_buffers: Vec::new(),
            max_prediction,
            recv_inputs,
            recv_reference: Frame::NULL,
            recv_blank_reference,

            connect_status_nudge: false,
            last_nudge_time: now,
            connect_status_nudge_sent_seen: false,
            last_input_send_time: now,

            time_sync_layer,
            #[cfg(feature = "hot-join")]
            time_sync_config,
            local_frame_advantage: 0,
            remote_frame_advantage: 0,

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
            last_sync_request_time: now,
            last_recv_time: now,
            was_silent: false,
            heard_again_at: None,

            pending_checksums: BTreeMap::new(),
            pending_checksum_basis_tokens: BTreeMap::new(),
            last_verified_frame: None,
            checksum_mismatch_frame: None,
            checksum_mismatch_count: 0,
            desync_detection,

            protocol_rng,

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

    pub(crate) fn clock(&self) -> Option<&crate::sessions::config::ClockFn> {
        self.protocol_config.clock.as_ref()
    }

    /// The current time on the configured clock. Inside a session call this is the call's
    /// one shared reading (see [`crate::clock_lease`]), so an endpoint makes no clock reads
    /// of its own (#1036).
    fn now(&self) -> Instant {
        crate::clock_lease::now(self.protocol_config.clock.as_ref())
    }

    /// Milliseconds on the protocol clock since construction, the timestamp basis for
    /// quality-report pings (see [`Self::ping_epoch_base`]).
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

        // Estimate the remote's frame as its last input plus half the RTT. The RTT is
        // peer-influenced, so every step is checked or saturating.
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

        // How many frames we are behind the remote: an "advantage" because the remote has
        // to predict more often.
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

        let total_bytes_sent = self
            .bytes_sent
            .saturating_add(self.packets_sent.saturating_mul(UDP_HEADER_SIZE as u64));
        // SI kilobits per second of encoded protocol demand plus UDP/IP headers: an offered
        // rate, not observed network throughput.
        let kbps_sent = usize::try_from(total_bytes_sent.saturating_mul(8) / seconds / 1000)
            .unwrap_or(usize::MAX);

        Ok(NetworkStats {
            ping: self.round_trip_time,
            send_queue_len: self.pending_output.len(),
            kbps_sent,
            local_frames_behind: self.local_frame_advantage,
            remote_frames_behind: self.remote_frame_advantage,
        })
    }

    /// Unlike [`network_stats`](Self::network_stats), never fails and is valid from
    /// construction.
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
            input_mismatches: self.input_mismatches,
            pending_output_len: u64::try_from(self.pending_output.len()).unwrap_or(u64::MAX),
            pending_checksums_len: u64::try_from(self.pending_checksums.len()).unwrap_or(u64::MAX),
            last_verified_frame: self.last_verified_frame,
            ping_ms: self.round_trip_time,
            remote_frame_advantage: self.remote_frame_advantage,
            average_frame_advantage: self.average_frame_advantage(),
        }
    }

    pub(crate) fn handles(&self) -> Arc<[PlayerHandle]> {
        Arc::clone(&self.handles)
    }

    /// [`Self::handles`] without the `Arc` clone, for per-poll walks.
    pub(crate) fn handle_slice(&self) -> &[PlayerHandle] {
        &self.handles
    }

    /// The connection ID stamped on outgoing messages. The peer accepts headers carrying
    /// it, so a direct socket send can reach the peer even after this endpoint is marked
    /// disconnected.
    pub(crate) fn local_conn_id(&self) -> u32 {
        self.conn_id
    }

    /// The peer's connection ID, or `0` before the handshake locks one.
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

    /// Whether this endpoint holds a queued input or has had one acknowledged. A re-arm
    /// resets both, and so does clearing the queue before any acknowledgement.
    ///
    /// A started stream must stay contiguous: an `Input` encodes the queue as consecutive
    /// frames from its oldest, so skipping frames would mislabel the ones after them
    /// (#1057).
    #[cfg(feature = "hot-join")]
    pub(crate) fn input_stream_started(&self) -> bool {
        !self.pending_output.is_empty() || !self.last_acked_input.frame.is_null()
    }

    /// Whether the endpoint is in its `Disconnected` window before `Shutdown`.
    pub(crate) fn is_disconnected(&self) -> bool {
        self.state == ProtocolState::Disconnected
    }

    pub(crate) fn has_stopped(&self) -> bool {
        matches!(
            self.state,
            ProtocolState::Disconnected | ProtocolState::Shutdown
        )
    }

    /// Whether this endpoint has reported its peer gone, by silence timeout, `Goodbye`, or
    /// closing a spectator link. Latched: `NetworkResumed` can still follow a timeout, but
    /// the timeout is a verdict, not a connectivity poll. The automatic-drop quorum uses it
    /// as its reachability half, because an endpoint that timed out cannot witness a
    /// certificate it never answered.
    pub(crate) fn has_reported_disconnect(&self) -> bool {
        self.disconnect_event_sent
    }

    /// When the silence-timeout verdict is or was due: the last receive time plus
    /// `disconnect_timeout`. `None` if the peer was heard less than `min_silence` before
    /// `now`, or if the sum overflows `Instant`.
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

    /// How long the peer has been silent, if no verdict fell yet and it is `Running`.
    pub(crate) fn silence(&self, now: Instant) -> Option<Duration> {
        (self.is_running() && !self.disconnect_event_sent)
            .then(|| now.saturating_duration_since(self.last_recv_time))
    }

    /// Whether the next poll must not report a silence timeout yet (#1255). Meanwhile the endpoint
    /// asks a silent peer for a reply on every frame, because a stalled peer sends little by itself.
    pub(crate) fn set_hold_timeout(&mut self, hold: bool) {
        self.hold_timeout = hold;
    }

    /// Whether to tell the peer that this session has halted for good, so that it does not wait for
    /// more inputs (#1255). The goodbye repeats, because the link is often down at that moment, and
    /// may come back in one direction only.
    pub(crate) fn set_halted(&mut self, halted: bool) {
        self.halted = halted;
    }

    fn halt_goodbye_due(&self, now: Instant) -> bool {
        // A spectator still gets the frames that were sent to it.
        let owes_frames = self.on_spectator_link() && !self.pending_output.is_empty();
        self.halted
            && !owes_frames
            && self.last_halt_goodbye.is_none_or(|at| {
                now.saturating_duration_since(at) > self.sync_config.keepalive_interval
            })
    }

    /// When a silent peer stops counting as heard. A stalled peer sends only keepalives, so one of
    /// them may be lost.
    fn recent_silence_limit(&self) -> Duration {
        let keepalives = self.sync_config.keepalive_interval.saturating_mul(5) / 2;
        std::cmp::min(
            std::cmp::max(self.disconnect_timeout / 4, keepalives),
            self.disconnect_timeout,
        )
    }

    /// Whether the silence timeout has passed and nothing holds it back. The hold is bounded, so
    /// that a peer heard only now and then cannot keep a dead one in the match.
    fn silence_timed_out(&self, now: Instant) -> bool {
        let hold = if self.hold_timeout {
            self.recent_silence_limit().saturating_mul(2)
        } else {
            Duration::ZERO
        };
        now.saturating_duration_since(self.last_recv_time)
            > self.disconnect_timeout.saturating_add(hold)
    }

    /// Whether the peer is heard now, and was for a while. The packets of several peers do not
    /// come back at the same moment after an outage here.
    pub(crate) fn is_heard_steadily(&self, now: Instant) -> bool {
        let limit = self.recent_silence_limit();
        now.saturating_duration_since(self.last_recv_time) <= limit
            && self
                .heard_again_at
                .is_none_or(|at| now.saturating_duration_since(at) > limit)
    }

    /// Only a poll after the receive can tell a silent peer from an application that rarely polls.
    pub(crate) fn note_silence(&mut self, now: Instant) {
        self.was_silent |=
            now.saturating_duration_since(self.last_recv_time) > self.recent_silence_limit();
    }

    fn note_received(&mut self, now: Instant) {
        if std::mem::take(&mut self.was_silent) {
            self.heard_again_at = Some(now);
        }
        self.last_recv_time = now;
    }

    pub(crate) fn disconnect_timeout(&self) -> Duration {
        self.disconnect_timeout
    }

    /// Activates the bounded handshake trace before synchronization begins. Re-activating
    /// replaces the unused recorder.
    ///
    /// The whole capacity is reserved here, so recording never allocates. There is no
    /// ceiling on `capacity`; a reservation failure is returned as an error.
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

    /// Overwrites the cached view of `handle`, keeping [`Self::peer_disconnected_count`]
    /// and the disconnect latch in step. Ignores out-of-range handles.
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

    /// How many slots this endpoint's cached view reports disconnected. Checked builds
    /// recount, report any drift and return the recount, so a wrong count cannot disengage
    /// the relay gate there.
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

    pub(crate) fn peer_connect_status_has_disconnect(&self) -> bool {
        self.peer_connect_status_has_disconnect
    }

    pub(crate) fn is_handling_message(&self, addr: &T::Address) -> bool {
        self.peer_addr == *addr
    }

    pub(crate) fn peer_connect_status(&self, handle: PlayerHandle) -> ConnectionStatus {
        self.peer_connect_status
            .get(handle.as_usize())
            .copied()
            .unwrap_or_default()
    }

    /// Applies a local verdict that the remote endpoint is gone.
    ///
    /// Must stay silent: a Goodbye would tell a still-live remote that *we* left, and
    /// reciprocal drops would cascade through an N-peer mesh. [`Self::disconnect`] is the
    /// user-initiated close.
    pub(crate) fn disconnect_remote(&mut self) {
        if matches!(
            self.state,
            ProtocolState::Disconnected | ProtocolState::Shutdown
        ) {
            return;
        }

        self.state = ProtocolState::Disconnected;
        // Starts the countdown to `Shutdown`.
        self.shutdown_started_at = self.now();
    }

    /// Closes this side of a live link and sends a best-effort v1 Goodbye.
    pub(crate) fn disconnect(&mut self) {
        self.queue_goodbye(0);
        self.disconnect_remote();
    }

    /// Queues a best-effort v1 Goodbye without changing state, so an explicit session
    /// disconnect can send it before the local bookkeeping.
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

    /// Sends the closure notices immediately, for an explicit session-level disconnect.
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

    /// Makes the handshake check who plays which slot (#1195). `local_slots` are the slots this
    /// session plays, in ascending order.
    ///
    /// A receiver splits each `Input` packet over the slots it registered for the sender, so peers
    /// that disagree would play wrong inputs. Every player link needs this call before it
    /// synchronizes; without it, a peer that did call it refuses the link. A spectator link carries
    /// all slots and does not call it.
    pub(crate) fn compare_slots(&mut self, local_slots: &[PlayerHandle]) {
        self.local_handshake.slots = slot_claim(local_slots, &self.handles);
        self.expected_slots = slot_claim(&self.handles, local_slots);
        let third_party = (0..self.num_players).filter(|&slot| {
            let slot = PlayerHandle::new(slot);
            !local_slots.contains(&slot) && !self.handles.contains(&slot)
        });
        let history = usize::try_from(self.local_handshake.config.queue_length).unwrap_or(0);
        self.input_fingerprint =
            InputFingerprint::new(third_party, history, self.new_fingerprint_secret());
    }

    /// With [`ProtocolConfig::protocol_rng_seed`] the packets must be reproducible, so the secret
    /// follows from the seed.
    fn new_fingerprint_secret(&self) -> u128 {
        self.protocol_config
            .protocol_rng_seed
            .map_or_else(os_secret, |seed| u128::from(seed) << 1 | 1)
    }

    /// Begins to compare the inputs of third machines with this peer (#1260). Returns the inputs
    /// that arrived before; see [`InputFingerprint::start`].
    pub(crate) fn start_input_fingerprint(&mut self) -> Vec<(usize, Frame, Frame)> {
        self.input_fingerprint
            .as_mut()
            .map(InputFingerprint::start)
            .unwrap_or_default()
    }

    /// Whether [`Self::record_input`] uses `player`'s inputs.
    pub(crate) fn fingerprints_player(&self, player: PlayerHandle) -> bool {
        self.input_fingerprint
            .as_ref()
            .is_some_and(|it| it.tracks(player.as_usize()))
    }

    /// Adds an input that this session received from a third machine.
    pub(crate) fn record_input(&mut self, player: PlayerHandle, frame: Frame, message: &[u8]) {
        if let Some(fingerprint) = &mut self.input_fingerprint {
            fingerprint.record(player.as_usize(), frame, message);
        }
    }

    pub(crate) fn stop_input_fingerprint(&mut self) {
        if let Some(fingerprint) = &mut self.input_fingerprint {
            fingerprint.stop();
        }
    }

    /// `player`'s slot has a new occupant.
    #[cfg(feature = "hot-join")]
    pub(crate) fn restart_fingerprint_of(&mut self, player: PlayerHandle) {
        if let Some(fingerprint) = &mut self.input_fingerprint {
            fingerprint.restart_player(player.as_usize());
        }
    }

    /// This session joins late, so it misses inputs that the peer has hashed.
    #[cfg(feature = "hot-join")]
    pub(crate) fn expect_late_fingerprint_start(&mut self) {
        if let Some(fingerprint) = &mut self.input_fingerprint {
            fingerprint.expect_late_start();
        }
    }

    /// Returns the newest frame of the compared inputs when the peer's first differ from ours.
    pub(crate) fn take_input_mismatch(&mut self) -> Option<Frame> {
        let frame = self.input_fingerprint.as_mut()?.compare()?;
        self.input_mismatches = self.input_mismatches.saturating_add(1);
        (self.input_mismatches == 1).then_some(frame)
    }

    /// Makes this endpoint keep its handshake open while it refuses wrong peers. For an endpoint
    /// whose peer may be a joiner.
    #[cfg(feature = "hot-join")]
    pub(crate) fn await_joiner(&mut self) {
        self.awaits_joiner = true;
        self.expect_late_fingerprint_start();
    }

    /// Moves from `Initializing` to `Synchronizing`, or returns
    /// [`InvalidRequestKind::WrongProtocolState`] from any other state.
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

    /// Rebuilds this endpoint and re-enters synchronization, so a returning peer can
    /// hot-join the slot it vacated. Rebuilding through [`new`](Self::new) guarantees that
    /// no state of the previous connection leaks into the next, except what is carried over
    /// explicitly below.
    ///
    /// The new connection ID is the next valid one after the old, not a random draw. A
    /// departed peer that still runs holds an old ID; if a rebuilt endpoint reused it, that
    /// peer could answer the new handshake and lock `remote_conn_id` to itself, silently
    /// shutting out the real rejoiner. See "Connection IDs across a re-arm" in
    /// `docs/specs/hot-join-lifecycle.md`.
    ///
    /// If the rebuild fails, `self` is untouched.
    #[cfg(feature = "hot-join")]
    pub(crate) fn rearm_for_rejoin(&mut self) -> Result<(), FortressError> {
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

        let old_conn_id = self.conn_id;
        // Carried over so that sync-request IDs stay reproducible under a seed without
        // restarting its stream.
        if self.protocol_rng.is_some() {
            rebuilt.protocol_rng = self.protocol_rng.take();
        }
        #[cfg(feature = "trace-validation")]
        {
            rebuilt.handshake_trace = self.handshake_trace.take();
        }
        rebuilt.conn_id = super::next_conn_id(old_conn_id);
        // So that the rebuild cannot hide that this endpoint left the fold (#1167).
        rebuilt.floor_round_was_folded = self.floor_round_was_folded;
        // The snapshot opt-in is set after construction, so carry it too (#899).
        rebuilt.input_connect_status_snapshots = self.input_connect_status_snapshots;
        // The slots are set after construction too (#1195).
        rebuilt.local_handshake.slots = self.local_handshake.slots;
        rebuilt.expected_slots = self.expected_slots;
        rebuilt.input_fingerprint = self.input_fingerprint.take();
        let secret = rebuilt.new_fingerprint_secret();
        if let Some(fingerprint) = &mut rebuilt.input_fingerprint {
            fingerprint.restart(secret);
        }
        rebuilt.awaits_joiner = true;

        *self = rebuilt;
        self.synchronize()
    }

    /// Whether the joiner that this endpoint has locked onto fell silent before the handshake
    /// finished (#1219).
    ///
    /// A peer in the handshake may send only once per retry interval, so a shorter disconnect
    /// timeout must not count a live one as gone.
    #[cfg(feature = "hot-join")]
    fn joiner_is_silent(&self, now: Instant) -> bool {
        let limit = self
            .disconnect_timeout
            .max(self.sync_config.sync_retry_interval.saturating_mul(4));
        self.awaits_joiner
            && self.remote_conn_id != 0
            && now.saturating_duration_since(self.last_recv_time) > limit
    }

    /// Starts the handshake again and accepts any joiner.
    ///
    /// Unlike [`Self::rearm_for_rejoin`], this keeps the connection ID: a joiner that only stalled
    /// may already be locked to it, and can then still finish.
    #[cfg(feature = "hot-join")]
    fn restart_handshake(&mut self) {
        self.remote_conn_id = 0;
        self.sync_remaining_roundtrips = self.sync_config.num_sync_packets;
        // A late reply to the old joiner's requests must not lock its ID again.
        self.sync_random_requests.clear();
        #[cfg(feature = "trace-validation")]
        self.record_handshake_trace(HandshakeTraceAction::BeginSynchronization, None);
        self.send_sync_request();
    }

    pub(crate) fn average_frame_advantage(&self) -> i32 {
        self.time_sync_layer.average_frame_advantage()
    }

    /// [`average_frame_advantage`](Self::average_frame_advantage) in units of `1 / scale` frames.
    pub(crate) fn scaled_frame_advantage(&self, scale: i32) -> i32 {
        self.time_sync_layer.scaled_frame_advantage(scale)
    }

    /// The newest local input frame this peer has acknowledged, or [`Frame::NULL`]. Exposed
    /// only through the hidden ack-exposure diagnostic (#388).
    pub(crate) fn last_acked_input_frame(&self) -> Frame {
        self.last_acked_input.frame
    }

    pub(crate) fn peer_addr(&self) -> T::Address {
        self.peer_addr.clone()
    }

    pub(crate) fn handle_message(&mut self, msg: &Message) {
        // Counted before the state filters below, so `bytes_received` covers everything
        // that arrived from this peer.
        self.packets_received = self.packets_received.saturating_add(1);
        self.bytes_received = self.bytes_received.saturating_add(msg.encoded_len() as u64);
        self.messages_received_by_kind.record(msg.kind());

        if self.state == ProtocolState::Shutdown {
            self.messages_dropped_after_shutdown =
                self.messages_dropped_after_shutdown.saturating_add(1);
            return;
        }

        if self.remote_conn_id != 0 && msg.header.conn_id != self.remote_conn_id {
            self.messages_dropped_stale_connection =
                self.messages_dropped_stale_connection.saturating_add(1);
            return;
        }

        // A joiner can finish its side of the handshake first and then send other messages. They
        // are dropped below, but they prove that it is alive (see `joiner_is_silent`).
        #[cfg(feature = "hot-join")]
        if self.state == ProtocolState::Synchronizing && self.remote_conn_id != 0 {
            self.last_recv_time = self.now();
        }

        if !self.message_allowed_in_current_state(&msg.body) {
            self.messages_dropped_out_of_state =
                self.messages_dropped_out_of_state.saturating_add(1);
            return;
        }

        // Before the handshake locks a conn_id, `0` matches any sender, so a delayed
        // closure from an old era could disconnect a fresh session.
        if matches!(msg.body, MessageBody::Goodbye(_)) && self.remote_conn_id == 0 {
            self.messages_dropped_out_of_state =
                self.messages_dropped_out_of_state.saturating_add(1);
            return;
        }

        self.note_received(self.now());

        if self.disconnect_notify_sent && self.state == ProtocolState::Running {
            self.disconnect_notify_sent = false;
            self.event_queue.push_back(Event::NetworkResumed);
        }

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
            MessageBody::Ready(body) => self.on_ready(*body),
            MessageBody::InputRequest(body) => self.on_input_request(*body),
            MessageBody::RelayedInput(body) => self.on_relayed_input(body),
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
                // A hot-join rearm resets the endpoint to `Synchronizing`, but the removed
                // target's acknowledgement must still reach the survivor so it can stop
                // retransmitting.
                MessageBody::DropReport(report) => report.stage == DropReportStage::TargetAck,
                _ => false,
            },
            ProtocolState::Running => true,
            // The target of a committed graceful removal still acknowledges to its
            // survivors in this window, so they can stop retransmitting. No other drop
            // message is admitted: a disconnected address must not influence another
            // operation's cut, readiness, or commit accounting.
            ProtocolState::Disconnected => match body {
                // A spectator still in its handshake would synchronize with a host that sends no
                // more inputs, and wait for it (#1231). A player must get the answer: it learns
                // the connection ID from it, and then that the link is gone.
                MessageBody::SyncRequest(_) => !self.on_spectator_link(),
                MessageBody::DropReport(report) => report.stage == DropReportStage::TargetAck,
                _ => false,
            },
            ProtocolState::Shutdown => false,
        }
    }

    fn on_sync_request(&mut self, body: SyncRequest) {
        #[cfg(feature = "trace-validation")]
        let already_incompatible = self.handshake_failed.is_some();
        // Answer even after our own handshake has failed, so the requester can diagnose the
        // same incompatibility itself.
        let secret = self
            .input_fingerprint
            .as_ref()
            .map_or(0, InputFingerprint::local_secret);
        let reply_body = self.local_handshake.reply(body.random_request, secret);
        self.queue_message(MessageBody::SyncReply(reply_body));

        let compatible = self.state != ProtocolState::Synchronizing
            || self.observe_handshake(HandshakeConfig::from_request(body));

        #[cfg(not(feature = "trace-validation"))]
        let _ = compatible;
        #[cfg(feature = "trace-validation")]
        {
            let disposition = if self.state != ProtocolState::Synchronizing {
                HandshakeRequestDisposition::AnsweredOnly
            } else if already_incompatible {
                HandshakeRequestDisposition::AlreadyIncompatible
            } else if compatible {
                HandshakeRequestDisposition::Observed
            } else {
                HandshakeRequestDisposition::Incompatible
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

    fn on_sync_reply(&mut self, header: MessageHeader, body: SyncReply) {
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
        // Trust a reply's configuration only once its echo matches a live request: a stale
        // or forged reply could otherwise terminally fail the handshake.
        if !self.observe_handshake(HandshakeConfig::from_reply(body)) {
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
        // The echo binds the sender's conn_id. Lock it on the first roundtrip, so a Goodbye
        // from this peer is accepted without opening the wildcard to delayed closures from
        // an old era.
        if self.remote_conn_id == 0 {
            self.remote_conn_id = header.conn_id;
        }
        if let Some(fingerprint) = &mut self.input_fingerprint {
            fingerprint.set_peer_secret(body.secret);
        }
        let Some(remaining_roundtrips) = self.sync_remaining_roundtrips.checked_sub(1) else {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::Synchronization,
                "Accepted a sync reply with no remaining synchronization roundtrips"
            );
            return;
        };
        self.sync_remaining_roundtrips = remaining_roundtrips;
        // Short after a retry, if the reply answers an older request. Then the start is less exact.
        self.handshake_round_trip = self
            .now()
            .saturating_duration_since(self.last_sync_request_time);
        let elapsed_ms = self
            .now()
            .saturating_duration_since(self.stats_start_time)
            .as_millis();
        if self.sync_remaining_roundtrips > 0 {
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
            self.send_sync_request();
        } else {
            self.state = ProtocolState::Running;
            // A joiner can say goodbye in the middle of the handshake and still finish it, or
            // another one can. The goodbye must not hide that the link falls silent later.
            #[cfg(feature = "hot-join")]
            if self.awaits_joiner {
                self.disconnect_event_sent = false;
            }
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

    /// Returns whether the peer's handshake matches. A mismatch is reported once and is final,
    /// except on an endpoint that waits for a joiner: that one only ignores the message.
    fn observe_handshake(&mut self, theirs: HandshakeConfig) -> bool {
        let slots_mismatch = (self.expected_slots != theirs.slots).then_some(
            IncompatibleSessionReason::PlayerSlots {
                ours: self.expected_slots.count,
                theirs: theirs.slots.count,
            },
        );
        let mismatch = self
            .local_handshake
            .first_mismatch(theirs)
            .or(slots_mismatch);
        let Some(reason) = mismatch else {
            return true;
        };
        if !self.incompatible_reported {
            self.incompatible_reported = true;
            self.event_queue.push_back(Event::Incompatible { reason });
        }
        #[cfg(feature = "hot-join")]
        if self.awaits_joiner {
            return false;
        }
        self.handshake_failed.get_or_insert(reason);
        false
    }

    /// Merges a peer's gossiped connect status into our cached copy.
    ///
    /// A connected slot's `last_frame` only rises. A disconnected slot's is a freeze frame,
    /// which converges down to the mesh-wide minimum; taking `max` there would leave
    /// survivors frozen at different frames, a silent desync.
    ///
    /// No stale or reordered packet can move the view in an unsafe direction, so this also
    /// runs for packets whose inputs cannot be decoded, which narrows the N>=3 convergence
    /// window under asymmetric loss. The caller has already checked that the lengths match.
    fn merge_peer_connect_status(&mut self, body: &Input) {
        #[cfg(feature = "hot-join")]
        let floors = &self.reactivation_floor;
        let now = self.now();
        let mut has_disconnect = self.peer_connect_status_has_disconnect;
        let mut newly_disconnected = 0_usize;
        let mut new_report = false;
        for (slot, (local, remote)) in self
            .peer_connect_status
            .iter_mut()
            .zip(body.peer_connect_status.iter())
            .enumerate()
        {
            // A claim from before the slot's latest committed reactivation (see
            // `reactivation_floor`). Accepting it would re-stick the cache and make this
            // survivor fail closed on uncertified gossip (#1003).
            #[cfg(feature = "hot-join")]
            if remote.disconnected
                && floors
                    .get(slot)
                    .is_some_and(|floor| !floor.is_null() && remote.last_frame < *floor)
            {
                continue;
            }
            if self.hold_removal_reports && remote.disconnected && !local.disconnected {
                // alloc-bound: one entry per player; the statuses were checked for their length.
                self.removal_reports
                    .entry(PlayerHandle::new(slot))
                    .and_modify(|report| {
                        report.last_frame = std::cmp::min(report.last_frame, remote.last_frame);
                    })
                    .or_insert(RemovalReport {
                        last_frame: remote.last_frame,
                        since: now,
                        refuted: false,
                    });
                continue;
            }
            if remote.disconnected || local.disconnected {
                if local.disconnected && remote.disconnected {
                    // The lower freeze wins, so a stale higher one cannot undo convergence.
                    local.last_frame = std::cmp::min(local.last_frame, remote.last_frame);
                } else if remote.disconnected {
                    // First report of this disconnect: adopt the peer's freeze frame even
                    // if it is above our stale connected value. `min` would freeze too
                    // early and discard confirmed inputs that every peer received.
                    local.last_frame = remote.last_frame;
                }
                // else: stale pre-drop gossip; neither raise `last_frame` nor resurrect the
                // slot.
                if !local.disconnected {
                    newly_disconnected += 1;
                }
                local.disconnected = true;
            } else {
                new_report |= remote.last_frame > local.last_frame;
                local.last_frame = std::cmp::max(local.last_frame, remote.last_frame);
            }
            has_disconnect |= local.disconnected;
        }
        self.peer_connect_status_has_disconnect = has_disconnect;
        self.peer_disconnected_count += newly_disconnected;
        if new_report {
            self.last_new_report = Some(now);
        }
    }

    /// Keeps the removals that the peer reports from now on out of its view, until the session
    /// accepts them ([`Self::accept_removal_report`]).
    pub(crate) fn hold_removal_reports(&mut self, hold: bool) {
        self.hold_removal_reports = hold;
    }

    pub(crate) fn removal_reports(&self) -> &BTreeMap<PlayerHandle, RemovalReport> {
        &self.removal_reports
    }

    /// Believes a held report. Does nothing if there is none.
    ///
    /// The frame that the peer stands for does not fall below what it reported before, so an old or
    /// false report cannot take confirmed frames back. That is different while the slot `reopens` for
    /// a joiner: then the peer may go back to the old last frame, because the join was given up.
    pub(crate) fn accept_removal_report(&mut self, player: PlayerHandle, reopens: bool) {
        let Some(report) = self.removal_reports.remove(&player) else {
            return;
        };
        if let Some(&status) = self.peer_connect_status.get(player.as_usize()) {
            let status = ConnectionStatus {
                disconnected: true,
                last_frame: if reopens {
                    report.last_frame
                } else {
                    std::cmp::max(report.last_frame, status.last_frame)
                },
                ..status
            };
            self.store_peer_connect_status(player, status);
        }
    }

    /// All players agreed that `cut` is the last frame of the removed `player`, so a report that
    /// names an earlier one is wrong.
    pub(crate) fn correct_removal_frame(&mut self, player: PlayerHandle, cut: Frame) {
        if let Some(status) = self.peer_connect_status.get_mut(player.as_usize()) {
            if status.disconnected {
                status.last_frame = std::cmp::max(status.last_frame, cut);
            }
        }
    }

    /// Disbelieves a held report. The peer then says nothing about `player` any more, so its view
    /// follows what this session has `received` and holds no frame back. Returns whether this is new.
    pub(crate) fn refute_removal_report(&mut self, player: PlayerHandle, received: Frame) -> bool {
        let Some(report) = self.removal_reports.get_mut(&player) else {
            return false;
        };
        let new = !std::mem::replace(&mut report.refuted, true);
        if let Some(status) = self.peer_connect_status.get_mut(player.as_usize()) {
            status.last_frame = std::cmp::max(status.last_frame, received);
        }
        new
    }

    /// Makes every `Event::Input` carry the packet's connect-status snapshot, which the
    /// spectator session merges as host gossip. A P2P session reads the endpoint's status
    /// instead.
    pub(crate) fn enable_input_connect_status_snapshots(&mut self) {
        self.input_connect_status_snapshots = true;
    }

    /// Reuses the previous allocation while the statuses match.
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
        // This defers the ack too, for the reasons on `defer_input_processing`. The ack
        // piggybacked on a dropped `Input` (#1035) arrives again with the first `Input`
        // processed after the snapshot, or with an `InputAck`.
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

        // Merge before the decode-skip paths below, so disconnect gossip converges even
        // when the carrying packet's inputs are dropped.
        self.merge_peer_connect_status(body);
        if let (Some(fingerprint), Some(claim)) = (&mut self.input_fingerprint, body.fingerprint) {
            fingerprint.receive(claim, &body.peer_connect_status);
        }

        let last_recv_frame = self.last_recv_frame();
        // A hot-joiner waits for each stream from its activation frame (#1045), so holding
        // back a later one is expected, and counted rather than reported.
        #[cfg(feature = "hot-join")]
        if last_recv_frame == Frame::NULL
            && self
                .first_input_frame
                .is_some_and(|first| first < body.start_frame)
        {
            self.inputs_held_past_activation = self.inputs_held_past_activation.saturating_add(1);
            return;
        }
        // After a gap there is no reference frame to decode against. This is normal loss or
        // reordering; the sender retransmits.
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
            // The piggybacked ack does not depend on the undecodable inputs (#1042).
            self.apply_classified_ack_frame(body.ack_frame, ack_disposition);
            return;
        }

        // A batch flagged `blank_reference` was encoded against the blank input, whatever
        // this endpoint has received: its sender holds no ack from us and may have
        // restarted its stream at a later frame (#1074). Any other batch was encoded
        // against our input at the frame before it, or against the blank if we have
        // received nothing. A connect-status nudge is the exception, and its frame is
        // always stale.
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

            // Have the decoder skip frames already held: a link with an RTT of k frames
            // resends k of them in every packet (#898).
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
                    // Unreachable: the decoder caps a batch at `MAX_DELTA_DECODED_FRAMES`,
                    // far below `i32::MAX`.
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
                // The decoder already skipped these (#898); this guards against a
                // miscounted `stale_frames`.
                if inp_frame <= last_recv_frame {
                    continue;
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

            // A first batch that ends before the activation frame would move the receive
            // cursor below it, and the stream from that frame would look like a gap
            // (#1045). Hold it back before it is acked or staged.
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

            // Only new frames refresh this resend pacer; disconnect detection uses
            // `last_recv_time`. A peer's connect-status nudges arrive on the keepalive
            // cadence, by default the retry interval, and would otherwise starve our
            // pending `Input`, the only carrier of our post-agreement connect status.
            let new_frames = staged_frames.len();
            if !staged_frames.is_empty() {
                self.running_last_input_recv = self.now();
                self.last_new_input = Some(self.running_last_input_recv);
                let peer_connect_status = self
                    .input_connect_status_snapshots
                    .then(|| self.packet_connect_status_snapshot(&body.peer_connect_status));
                for staged in staged_frames {
                    self.first_input.get_or_insert(staged.input_data.frame);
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

            // A batch with at most one new frame is steady traffic: this endpoint's next
            // `Input` carries the ack, or `poll` sends it alone (#1035). Ack at once when
            // the sender is draining a backlog after loss (several new frames) or its
            // unacknowledged frames reach half this session's limit; waiting could push it
            // to `pending_output_limit` and a disconnect. A spectator link always acks at
            // once, because the spectator queues no `Input` to carry the ack (#1082).
            let sender_backlog = stale_frames.saturating_add(new_frames);
            if new_frames > 1
                || sender_backlog.saturating_mul(2) >= self.protocol_config.pending_output_limit
                || self.on_spectator_link()
            {
                self.send_input_ack();
            } else {
                self.input_ack_owed = true;
            }

            self.recv_reference = self.recv_reference.max(decode_frame);
            self.prune_recv_inputs();
        } else {
            // A stale retransmission outlived its pruned reference. Its oldest frames are
            // already known, but if our cumulative ack was lost, silence would leave the
            // sender resending them forever, and both peers could exhaust their prediction
            // windows. Re-ack, and apply the piggybacked ack, which needs no reference.
            if ack_disposition == AckDisposition::Apply {
                self.apply_classified_ack_frame(body.ack_frame, ack_disposition);
            }
            // At once, not owed (#1035): the sender's new frames stay undecodable until an
            // ack lands.
            self.send_input_ack();
        }
    }

    fn on_ready(&mut self, body: Ready) {
        self.owes_ready_answer = !body.all;
        let all = body.all || self.has_started();
        self.peer_ready = Some(Ready { all });
    }

    /// Whether the peer has connected to everybody.
    pub(crate) fn is_ready(&self) -> bool {
        self.peer_ready.is_some() || self.has_started()
    }

    /// Whether the peer knows that everybody is ready.
    pub(crate) fn has_started(&self) -> bool {
        self.peer_ready.is_some_and(|ready| ready.all) || self.first_input.is_some()
    }

    /// Whether the peer still waits for somebody, so it may have missed a packet.
    pub(crate) fn owes_ready_answer(&self) -> bool {
        self.owes_ready_answer
    }

    /// At most once a frame. The caller repeats it, because the packet may be lost.
    pub(crate) fn send_ready(&mut self, all: bool) {
        let now = self.now();
        let recent = |at| now.saturating_duration_since(at) < self.floor_request_interval();
        if !self.last_ready_time.is_some_and(recent) {
            self.last_ready_time = Some(now);
            self.owes_ready_answer = false;
            self.queue_message(MessageBody::Ready(Ready { all }));
        }
    }

    pub(crate) fn handshake_round_trip(&self) -> Duration {
        self.handshake_round_trip
    }

    fn on_input_request(&mut self, body: InputRequest) {
        let known = |request: &&mut InputRequest| request.player == body.player;
        if let Some(request) = self.input_requests.iter_mut().find(known) {
            *request = body;
        } else if self.input_requests.len() < self.num_players {
            self.input_requests.push(body);
        }
    }

    fn on_relayed_input(&mut self, body: &RelayedInput) {
        let known = |relayed: &&mut RelayedInput| relayed.player == body.player;
        if let Some(relayed) = self.relayed_inputs.iter_mut().find(known) {
            relayed.clone_from(body);
        } else if self.relayed_inputs.len() < self.num_players {
            self.relayed_inputs.push(body.clone());
        }
    }

    pub(crate) fn take_input_requests(&mut self) -> std::vec::Drain<'_, InputRequest> {
        self.input_requests.drain(..)
    }

    pub(crate) fn take_relayed_inputs(&mut self) -> std::vec::Drain<'_, RelayedInput> {
        self.relayed_inputs.drain(..)
    }

    pub(crate) fn send_input_request(&mut self, request: InputRequest) {
        self.queue_message(MessageBody::InputRequest(request));
    }

    pub(crate) fn send_relayed_input(&mut self, relayed: RelayedInput) {
        self.queue_message(MessageBody::RelayedInput(relayed));
    }

    pub(crate) fn round_trip_time(&self) -> Duration {
        Duration::from_millis(u64::try_from(self.round_trip_time).unwrap_or(u64::MAX))
    }

    /// When the peer itself last sent an input that was new here.
    pub(crate) fn last_new_input(&self) -> Option<Instant> {
        self.last_new_input
    }

    /// The same for a report about anybody's inputs.
    pub(crate) fn last_new_report(&self) -> Option<Instant> {
        self.last_new_report
    }

    pub(crate) fn last_heard(&self) -> Instant {
        self.last_recv_time
    }

    /// The bytes of one frame of the peer's inputs.
    pub(crate) fn input_frame_width(&self) -> usize {
        self.recv_blank_reference.len()
    }

    /// The first frame of the peer's input stream. Its input delay decides it.
    pub(crate) fn first_input(&self) -> Option<Frame> {
        self.first_input
    }

    /// The first frame that the peer still owes, or `None` if its stream may start anywhere.
    pub(crate) fn next_input_frame(&self) -> Option<Frame> {
        let last = self.last_recv_frame();
        #[cfg(feature = "hot-join")]
        if last.is_null() {
            return self.first_input_frame;
        }
        (!last.is_null()).then(|| last.saturating_next())
    }

    /// Accepts the peer's next input as if the peer had sent it.
    pub(crate) fn accept_relayed_input(&mut self, frame: Frame, bytes: &[u8]) -> bool {
        #[cfg(feature = "hot-join")]
        if self.defer_input_processing {
            return false;
        }
        // The last possible frame is its own next frame.
        let is_next = self.next_input_frame().is_none_or(|next| next == frame);
        if !frame.is_valid() || !is_next || frame <= self.last_recv_frame() {
            return false;
        }
        let input = InputBytes {
            frame,
            bytes: bytes.to_vec(),
        };
        let players = match input.try_to_player_inputs_exact::<T>(self.handles.len()) {
            Ok(players) => players,
            Err(error) => {
                log_input_decode_error(error);
                return false;
            },
        };
        self.first_input.get_or_insert(frame);
        self.recv_inputs.insert(frame, input);
        for (input, &player) in players.into_iter().zip(self.handles.iter()) {
            self.event_queue.push_back(Event::Input {
                input,
                player,
                peer_connect_status: None,
            });
        }
        self.input_ack_owed = true;
        self.prune_recv_inputs();
        true
    }

    /// Accepts what the peer reported to others. Returns whether any of it is new. A report only
    /// ever rises while the slot is connected, so an old one cannot do harm.
    pub(crate) fn accept_relayed_reports(&mut self, reports: &[Option<Frame>]) -> bool {
        let mut new = false;
        for (status, report) in self.peer_connect_status.iter_mut().zip(reports) {
            if let Some(frame) = report.filter(|&it| !status.disconnected && it > status.last_frame)
            {
                status.last_frame = frame;
                new = true;
            }
        }
        new
    }

    /// The peer told others that it `agreed` to remove `player`.
    pub(crate) fn accept_relayed_removal(
        &mut self,
        player: PlayerHandle,
        agreed: ConnectionStatus,
    ) -> bool {
        let new = !self.peer_connect_status(player).disconnected;
        if new {
            self.store_peer_connect_status(player, agreed);
        }
        new
    }

    /// The peer told others that it holds this session's inputs up to `frame`. The `unsure` newest
    /// ones stay for a resend, because what cannot be sent again would stop the match.
    pub(crate) fn accept_relayed_ack(&mut self, frame: Frame, unsure: usize) {
        let limit = self.protocol_config.pending_output_limit;
        let unsure = unsure.min(limit.saturating_sub(limit / 4));
        if self
            .pending_output
            .front()
            .is_some_and(|input| input.frame <= frame)
            && self
                .pending_output
                .back()
                .is_some_and(|input| input.frame >= frame)
        {
            let sure = self.pending_output.iter().rev().nth(unsure);
            if let Some(sure) = sure.map(|input| input.frame) {
                self.apply_ack_frame(frame.min(sure));
            }
        }
    }

    fn on_input_ack(&mut self, body: InputAck) {
        self.apply_ack_frame(body.ack_frame);
    }

    fn on_quality_report(&mut self, body: &QualityReport) {
        self.remote_frame_advantage = body.frame_advantage as i32;
        let reply_body = QualityReply { pong: body.ping };
        self.queue_message(MessageBody::QualityReply(reply_body));
    }

    fn on_quality_reply(&mut self, body: &QualityReply) {
        let millis = self.ping_millis();
        // Saturating: a stale pong from a previous endpoint era can hold any value. The
        // next quality report corrects a zero RTT.
        self.round_trip_time = millis.saturating_sub(body.pong);
    }

    /// Pushed by the session every poll.
    pub(crate) fn set_floor_request_needed(&mut self, request_needed: bool) {
        self.floor_request_needed = request_needed;
    }

    /// Records whether this endpoint is in the confirmed-frame fold (running, and not
    /// `reserved` for a hot-join) and returns whether it left since the last call: a prune,
    /// on which the session resets every endpoint's floor freshness
    /// ([`Self::reset_floor_freshness`]). It compares two samples, so an endpoint that
    /// leaves and returns in between goes unseen; see "Leaving the fold" in
    /// `docs/specs/confirmed-frame-fold.md` (#1167).
    pub(crate) fn detect_fold_exit(&mut self, reserved: bool) -> bool {
        let folded = self.is_running() && !reserved;
        let left = self.floor_round_was_folded && !folded;
        self.floor_round_was_folded = folded;
        left
    }

    /// Spacing between [`FloorRequest`]s (#979): three quarters of a frame, so an
    /// application polling once per frame issues a round on every poll despite timing
    /// jitter, and at least [`MIN_FLOOR_REQUEST_INTERVAL`] whatever the `fps`.
    pub(crate) fn floor_request_interval(&self) -> Duration {
        (self.frame_interval().saturating_mul(3) / 4).max(MIN_FLOOR_REQUEST_INTERVAL)
    }

    /// One simulation frame at the session's `fps`, or zero for an `fps` that gives none
    /// (an unvalidated zero).
    fn frame_interval(&self) -> Duration {
        u32::try_from(self.fps)
            .ok()
            .and_then(|fps| Duration::from_secs(1).checked_div(fps))
            .unwrap_or(Duration::ZERO)
    }

    /// Whether this is one end of a spectator link, which advertises input-queue length 0
    /// (#912). Only the spectator's end receives `Input`, and it sends none.
    fn on_spectator_link(&self) -> bool {
        self.local_handshake.config.queue_length == 0
    }

    /// How long an owed [`InputAck`] waits for an `Input` to carry it: less than a frame,
    /// so a peer that polls and advances once per frame sends none alone (#1035), and at
    /// most [`Self::input_ack_max_wait`].
    pub(super) fn input_ack_delay(&self) -> Duration {
        self.floor_request_interval().min(self.input_ack_max_wait())
    }

    /// The longest an owed [`InputAck`] waits for an `Input` to carry it:
    /// half the retry interval, so the sender's retry does not fire before
    /// the ack lands.
    pub(super) fn input_ack_max_wait(&self) -> Duration {
        self.sync_config.running_retry_interval / 2
    }

    /// Whether this endpoint's own next `Input`, which would carry an owed ack, is overdue
    /// at `now`: none has been queued, or the last was at least a frame plus
    /// [`Self::input_ack_delay`] ago. A peer that advances every frame queues one about a
    /// frame after the last, so it sends no ack alone however often it polls, as long as
    /// its clock moves between polls (#1042).
    pub(super) fn own_input_overdue(&self, now: Instant) -> bool {
        self.last_input_queued.is_none_or(|queued| {
            now.saturating_duration_since(queued)
                >= self.frame_interval().saturating_add(self.input_ack_delay())
        })
    }

    fn send_floor_request(&mut self) {
        self.floor_request_seq = next_floor_round_seq(self.floor_request_seq);
        self.queue_message(MessageBody::FloorRequest(FloorRequest {
            round_seq: self.floor_request_seq,
        }));
        self.check_floor_round_invariants();
    }

    /// Records the request's serial for the session to answer. The newest serial wins, so a
    /// reordered older request cannot replace it.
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

    pub(crate) fn has_pending_floor_request(&self) -> bool {
        self.pending_floor_request.is_some()
    }

    pub(crate) fn take_pending_floor_request(&mut self) -> Option<u32> {
        self.pending_floor_request.take()
    }

    pub(crate) fn send_floor_reply(&mut self, round_seq: u32, floors: &[Frame]) {
        self.queue_message(MessageBody::FloorReply(FloorReply {
            round_seq,
            floors: floors.to_vec(),
        }));
    }

    /// Accepts a reply only when it passes three guards. A dropped reply leaves every
    /// floor-round field untouched, so the session's `slot_round_incomplete` hold keeps
    /// capping the slot.
    ///
    /// 1. **Reorder:** its `round_seq` is strictly newer than the latest accepted one, so a
    ///    reordered stale-high floor cannot land.
    /// 2. **Solicitation:** its `round_seq` is not newer than the latest request issued. A
    ///    forged serial would block every legitimate later reply and could mark this round
    ///    fresh.
    /// 3. **Completeness:** its `floors` cover every slot. Accepting a reply releases the
    ///    hold, so an omitted slot would be read from a stale prior round.
    ///
    /// An accepted reply rewrites every slot, ignoring excess entries, and makes the round
    /// fresh if it postdates the latest prune. A reported `Frame::NULL` makes the session
    /// fold fall back to `last_frame`. See "Accepting a floor reply" in
    /// `docs/specs/confirmed-frame-fold.md`.
    fn on_floor_reply(&mut self, body: &FloorReply) {
        // Reserved, so never requested. Rejected before the comparison below would count it
        // as superseded.
        if body.round_seq == 0 {
            self.floor_messages_rejected = self.floor_messages_rejected.saturating_add(1);
            return;
        }
        if !floor_round_seq_is_newer(body.round_seq, self.floor_reply_seq) {
            self.floor_replies_superseded = self.floor_replies_superseded.saturating_add(1);
            return;
        }
        let unsolicited = if self.floor_reply_seq == 0 {
            // There is no wrapping baseline yet. Requests start at one, so numeric order is
            // the exact issued range and rejects a forged high serial.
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
        // Replies are accepted in serial order, so the first one newer than the prune
        // decides freshness while the gap is still small enough to compare; later ones only
        // re-set the latch (#989).
        if floor_round_seq_is_newer(body.round_seq, self.floor_prune_seq) {
            self.floor_round_fresh = true;
        }
        self.check_floor_round_invariants();
    }

    /// The peer's floor for `handle` from its latest accepted [`FloorReply`], or
    /// `Frame::NULL`.
    pub(crate) fn round_floor(&self, handle: PlayerHandle) -> Frame {
        self.round_floor
            .get(handle.as_usize())
            .copied()
            .unwrap_or(Frame::NULL)
    }

    /// Whether a [`FloorReply`] that postdates the latest prune has been accepted, so
    /// [`Self::round_floor`] may be trusted.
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

    /// Called on every endpoint when any remote leaves the fold or the relay gate disengages
    /// (#995): only a reply to a request issued after this call makes the round fresh
    /// again.
    pub(crate) fn reset_floor_freshness(&mut self) {
        self.floor_prune_seq = self.floor_request_seq;
        self.floor_round_fresh = false;
        self.check_floor_round_invariants();
    }

    /// Floor-round invariants, checked after every mutation when debug assertions or
    /// `paranoid` are enabled. Violations are reported, not panicked on.
    ///
    /// 1. The accepted reply is not newer than the latest request.
    /// 2. Until the round is fresh, the prune serial is not newer than the latest request.
    ///    After that, requests may run more than half the serial space past it (#989).
    /// 3. A fresh round has an accepted reply; otherwise the slot hold would be released on
    ///    a floor the relay never reported.
    /// 4. `round_floor` stays parallel to `peer_connect_status`.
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
        // While our slot is connected at the peer, it cannot confirm a frame past our own
        // newest input, so that input bounds the reports we can compare now. A
        // peer-controlled far-future frame must not anchor retention or outlive comparable
        // reports at the cap (#939).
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

        // A strictly descending, peer-controlled report stream makes the retain above keep
        // everything, so enforce the count cap here. Entries past the sent horizon cannot
        // be compared yet and go first (#939), then the lowest frames.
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

    /// Basis token of a pending checksum report; `0` (unrewritten) if it has none.
    pub(crate) fn pending_checksum_basis_token(&self, frame: Frame) -> u64 {
        self.pending_checksum_basis_tokens
            .get(&frame)
            .copied()
            .unwrap_or(0)
    }

    #[cfg(feature = "hot-join")]
    fn on_join_request(&mut self, body: &JoinRequest) {
        self.pending_join_request = Some(body.player_handle);
    }

    #[cfg(feature = "hot-join")]
    fn on_state_snapshot(&mut self, body: &StateSnapshot) {
        self.received_snapshot = Some(body.clone());
    }

    #[cfg(feature = "hot-join")]
    fn on_state_snapshot_ack(&mut self, body: &StateSnapshotAck) {
        self.received_snapshot_ack = Some(body.frame);
    }

    #[cfg(feature = "hot-join")]
    fn on_reactivate_slot(&mut self, body: &ReactivateSlot) {
        self.received_reactivate_slot = Some(body.clone());
    }

    #[cfg(feature = "hot-join")]
    fn on_reactivate_slot_ack(&mut self, body: &ReactivateSlotAck) {
        self.received_reactivate_slot_ack = Some(body.clone());
    }

    #[cfg(feature = "hot-join")]
    fn on_join_committed(&mut self, body: &JoinCommitted) {
        self.received_join_committed = Some(body.clone());
    }

    #[cfg(feature = "hot-join")]
    fn on_join_aborted(&mut self, body: &JoinAborted) {
        self.received_join_aborted = Some(body.clone());
    }

    fn last_recv_frame(&self) -> Frame {
        match self.recv_inputs.last_key_value() {
            Some((&frame, _)) => frame,
            None => Frame::NULL,
        }
    }

    fn configured_input_history(&self) -> usize {
        self.protocol_config
            .input_history_multiplier
            .saturating_mul(self.max_prediction.frames())
    }

    /// Drops the received inputs that the peer cannot encode a batch against any more.
    fn prune_recv_inputs(&mut self) {
        let last_recv_frame = self.last_recv_frame();
        let behind = |frames: usize| {
            let frames = i32::try_from(frames).unwrap_or(i32::MAX);
            safe_frame_sub!(last_recv_frame, frames, "UdpProtocol::prune_recv_inputs")
        };
        // The peer holds no more unacknowledged inputs than this, if its limit is the same.
        let oldest_possible = behind(self.protocol_config.pending_output_limit);
        let still_needed = if self.on_spectator_link() {
            // One send can hold several batches, each encoded against the one before it (#1097).
            oldest_possible
        } else {
            oldest_possible.max(self.recv_reference)
        };
        let configured = behind(self.configured_input_history());
        let prune_floor = still_needed.min(configured);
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

    /// No-op unless running: the other states cannot carry an operation from an unbound or
    /// closed connection era.
    pub(crate) fn send_drop_control_message(&mut self, message: DropControlMessage) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(message.into_body());
    }

    #[must_use]
    pub(crate) fn received_drop_message_count(&self) -> usize {
        self.received_drop_messages.len()
    }

    /// Drains the mailbox and re-arms its full-mailbox diagnostic.
    pub(crate) fn take_received_drop_messages(&mut self) -> Drain<'_, DropControlMessage> {
        self.drop_mailbox_warning_sent = false;
        self.received_drop_messages.drain(..)
    }

    #[cfg(feature = "hot-join")]
    pub(crate) fn send_join_request(&mut self, player_handle: usize) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(MessageBody::JoinRequest(JoinRequest { player_handle }));
    }

    #[cfg(feature = "hot-join")]
    pub(crate) fn send_state_snapshot(&mut self, snapshot: StateSnapshot) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(MessageBody::StateSnapshot(snapshot));
    }

    #[cfg(feature = "hot-join")]
    pub(crate) fn send_state_snapshot_ack(&mut self, frame: Frame) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(MessageBody::StateSnapshotAck(StateSnapshotAck { frame }));
    }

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

    /// `concluded` says that nothing for the attempt is pending here any more.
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

    #[cfg(feature = "hot-join")]
    pub(crate) fn send_join_committed(&mut self, handle: usize, frame: Frame) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(MessageBody::JoinCommitted(JoinCommitted { handle, frame }));
    }

    #[cfg(feature = "hot-join")]
    pub(crate) fn send_join_aborted(&mut self, handle: usize, frame: Frame) {
        if self.state != ProtocolState::Running {
            return;
        }
        self.queue_message(MessageBody::JoinAborted(JoinAborted { handle, frame }));
    }

    #[cfg(feature = "hot-join")]
    pub(crate) fn take_pending_join_request(&mut self) -> Option<usize> {
        self.pending_join_request.take()
    }

    #[cfg(feature = "hot-join")]
    pub(crate) fn take_received_snapshot(&mut self) -> Option<StateSnapshot> {
        self.received_snapshot.take()
    }

    #[cfg(feature = "hot-join")]
    pub(crate) fn take_received_snapshot_ack(&mut self) -> Option<Frame> {
        self.received_snapshot_ack.take()
    }

    #[cfg(feature = "hot-join")]
    pub(crate) fn take_received_reactivate_slot(&mut self) -> Option<ReactivateSlot> {
        self.received_reactivate_slot.take()
    }

    #[cfg(feature = "hot-join")]
    pub(crate) fn take_received_reactivate_slot_ack(&mut self) -> Option<ReactivateSlotAck> {
        self.received_reactivate_slot_ack.take()
    }

    #[cfg(feature = "hot-join")]
    pub(crate) fn take_received_join_committed(&mut self) -> Option<JoinCommitted> {
        self.received_join_committed.take()
    }

    #[cfg(feature = "hot-join")]
    pub(crate) fn take_received_join_aborted(&mut self) -> Option<JoinAborted> {
        self.received_join_aborted.take()
    }

    /// See `defer_input_processing`.
    #[cfg(feature = "hot-join")]
    pub(crate) fn set_defer_input_processing(&mut self, defer: bool) {
        self.defer_input_processing = defer;
        self.deferred_input_start = None;
    }

    /// Resumes `Input` processing once a hot-joiner's snapshot is applied at
    /// `activation_frame`. See `first_input_frame`.
    #[cfg(feature = "hot-join")]
    pub(crate) fn resume_input_processing_from(&mut self, activation_frame: Frame) {
        self.set_defer_input_processing(false);
        self.first_input_frame = Some(activation_frame);
    }

    /// See `deferred_input_start`.
    #[cfg(feature = "hot-join")]
    pub(crate) fn take_deferred_input_start(&mut self) -> Option<Frame> {
        self.deferred_input_start.take()
    }

    /// Resets the cached view of `handle` to `{connected, last_frame}` when its slot is
    /// reactivated. The gossip merge never resurrects a disconnected slot, so every mesh
    /// member does this when it learns the slot is live. `last_frame` is `F - 1`, the bound
    /// every reopening peer also stamps locally.
    ///
    /// Does not arm the slot's `reactivation_floor`. See "Re-seeding a reactivated slot" in
    /// `docs/specs/hot-join-lifecycle.md`.
    #[cfg(feature = "hot-join")]
    pub(crate) fn seed_peer_connect_status_for_reactivation(
        &mut self,
        handle: PlayerHandle,
        last_frame: Frame,
    ) {
        self.removal_reports.remove(&handle);
        if let Some(&status) = self.peer_connect_status.get(handle.as_usize()) {
            self.store_peer_connect_status(
                handle,
                ConnectionStatus {
                    disconnected: false,
                    last_frame,
                    // Inert in this receiver-side cache: the folds and spectators never
                    // read it. Kept only to avoid a spurious reset.
                    ..status
                },
            );
        }
    }

    /// Seeds this endpoint's cached view of `handle` after a hot-join, on a joiner's rebuilt
    /// endpoint and on the joiner's own endpoints (#1169). The default `{connected, NULL}` views
    /// would otherwise pin the session's confirmed frame at `NULL`, or lower a dead slot's freeze
    /// to it, until the peer's first gossip arrives. The caller caps each live seed at its own
    /// receipt, so a seed cannot confirm an input the session does not hold.
    ///
    /// Does not arm the `reactivation_floor`, whose guarantee covers only the reactivated
    /// slot. See "Joiner endpoint cache bootstrap" in `docs/specs/hot-join-lifecycle.md`.
    #[cfg(feature = "hot-join")]
    pub(crate) fn seed_peer_connect_status_for_joiner_bootstrap(
        &mut self,
        handle: PlayerHandle,
        status: ConnectionStatus,
    ) {
        self.removal_reports.remove(&handle);
        self.store_peer_connect_status(handle, status);
    }

    /// Raises the slot's `reactivation_floor` to `floor_frame` (`F - 1`).
    ///
    /// Call only on commit evidence. After an abort the mesh converges on the old freeze
    /// frame, which an armed floor would filter out, pinning this session's confirmed frame
    /// and stalling the mesh. See "Arming the reactivation floor" in
    /// `docs/specs/hot-join-lifecycle.md`.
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

    /// Drops every unacknowledged input.
    ///
    /// Used when a hot-join serve or a reopened attempt is aborted, and before an
    /// activation-window backfill replaces the queue. An abandoned joiner never acks, so a
    /// full queue would emit `Event::Disconnected` on every later frame.
    ///
    /// Call only while the peer has acknowledged nothing. The next stream then starts from
    /// the blank, which its batches flag in [`Input::blank_reference`], so a late batch of
    /// the old one cannot change how the joiner decodes it (#1074). After an ack, a stream
    /// that does not continue at the next frame is never sent. `last_acked_input` stays,
    /// because its byte length validates later sends.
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

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod property_tests;

#[cfg(kani)]
mod kani_proofs;
