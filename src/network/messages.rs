use serde::ser::SerializeTuple;
use serde::{Serialize, Serializer};

use crate::metrics::MessageKind;
use crate::network::input_fingerprint::Claim;
use crate::Frame;

/// Connection status for a peer in the network protocol.
///
/// # Note
///
/// This type is re-exported in [`__internal`](crate::__internal) for testing and fuzzing.
/// It is not part of the stable public API.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ConnectionStatus {
    /// Whether this peer has disconnected.
    pub disconnected: bool,
    /// The last frame received from this peer.
    ///
    /// The bounded wire decoder accepts [`Frame::NULL`] or any non-negative
    /// frame through `i32::MAX`, matching [`Frame`]'s complete value domain.
    pub last_frame: Frame,
    /// Per-slot connection-status **generation**, incremented by the owning peer
    /// on every `connected <-> disconnected` transition (a drop or a
    /// reactivation/hot-join re-open) of this slot in its own
    /// `local_connect_status`. It rides on the connect-status gossip carried by
    /// every input packet so a receiver can order a slot's reports by drop
    /// cycle: a report with an older `epoch` is from an earlier cycle (a
    /// reordered or relay-lagged packet) and must not be mistaken for a fresh
    /// one. Epochs are ordered in serial-number order (RFC 1982), not as plain
    /// integers, so the order holds across the wrap.
    ///
    /// The spectator session is the only consumer today — it uses the epoch to
    /// close the two host->spectator reactivation fail-open corners (a stale
    /// earlier-cycle drop report re-arming consumed provenance; a reordered
    /// pre-drop connected snapshot transiently resurrecting a dropped slot). The
    /// player-mesh confirmed/freeze folds deliberately ignore it (they read only
    /// `disconnected`/`last_frame`), so carrying the epoch is behavior-neutral
    /// there.
    ///
    /// Wraps at [`u16::MAX`] (`wrapping_add`). A slot toggling 65,536 times in
    /// one session is rare but reachable, and the serial order is unaffected,
    /// since one host's reports for a slot stay far closer together than half
    /// the epoch space (#1119).
    pub epoch: u16,
}

impl ConnectionStatus {
    /// The bytes of a full status, as a hot-join snapshot carries it: `disconnected` (`bool`),
    /// `last_frame` ([`Frame`]) and `epoch` (`u16`).
    pub(crate) const WIRE_LEN: usize = 1 + 4 + 2;

    /// The frame that the short statuses of an [`Input`] count from. A host gets no inputs from its
    /// spectators, so it has no ack frame for them.
    pub(crate) fn short_base(start_frame: Frame, ack_frame: Frame) -> Frame {
        if ack_frame.is_null() {
            start_frame
        } else {
            ack_frame
        }
    }

    /// The bytes of this status in an [`Input`] that counts from `base`: a short status in one, or a
    /// marker and the full status (#1248).
    pub(crate) fn wire_len_from(&self, base: Frame) -> usize {
        match self.short(base) {
            Some(_) => 1,
            None => 1 + Self::WIRE_LEN,
        }
    }

    /// The marker before a full status. No short status has it, because bit 7 is clear there.
    pub(crate) const FULL: u8 = 0x80;
    /// The distances from the base that a short status holds: `-32..=31`, stored plus 32.
    const SHORT_BIAS: i32 = 32;

    /// This status in one byte, if its epoch is 0 and its frame is near `base`: bit 6 is
    /// `disconnected`, and the low six bits are the distance from `base`.
    ///
    /// Every packet holds every player's whole status, so a lost packet cannot hide a change.
    pub(crate) fn short(&self, base: Frame) -> Option<u8> {
        let distance = self.last_frame.as_i32().checked_sub(base.as_i32())?;
        let biased = u8::try_from(distance.checked_add(Self::SHORT_BIAS)?).ok()?;
        (self.epoch == 0 && biased < 64).then_some(biased | u8::from(self.disconnected) << 6)
    }

    /// The status that [`Self::short`] made `byte` from. `None` if its frame is out of range.
    pub(crate) fn from_short(byte: u8, base: Frame) -> Option<Self> {
        let distance = i32::from(byte & 63) - Self::SHORT_BIAS;
        Some(Self {
            disconnected: byte & 64 != 0,
            last_frame: Frame::new(base.as_i32().checked_add(distance)?),
            epoch: 0,
        })
    }
}

impl Default for ConnectionStatus {
    fn default() -> Self {
        Self {
            disconnected: false,
            last_frame: Frame::NULL,
            epoch: 0,
        }
    }
}

impl std::fmt::Display for ConnectionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Destructure to ensure all fields are included when new fields are added.
        let Self {
            disconnected,
            last_frame,
            epoch,
        } = self;

        if *disconnected {
            write!(
                f,
                "Disconnected(last_frame={}, epoch={epoch})",
                last_frame.as_i32()
            )
        } else {
            write!(
                f,
                "Connected(last_frame={}, epoch={epoch})",
                last_frame.as_i32()
            )
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Default)]
pub(crate) struct SessionConfigBlock {
    pub num_players: u16,
    pub input_bytes_per_player: u16,
    pub fps: u32,
    pub max_prediction: u16,
    /// `0` means [`crate::DesyncDetection::Off`].
    pub desync_interval: u32,
    /// The player link's input-queue length ([`crate::InputQueueConfig`]),
    /// which sizes its input rings (#894, #912). Spectator links send `0`:
    /// a spectator's buffering does not depend on the players' rings, so the
    /// field is compared only between player links. A real queue length is
    /// at least 2, so `0` never matches a player link.
    pub queue_length: u32,
    /// The player link's pending-output limit
    /// ([`crate::ProtocolConfig::pending_output_limit`]), which sets how long a
    /// receiver may defer an input acknowledgement (#1044). Spectator links
    /// send `0`, as for `queue_length`, so the field is compared only between
    /// player links. A real limit is at least 1, so `0` never matches a player
    /// link.
    pub pending_output_limit: u32,
}

/// Who plays which slot, as the sender of a sync message sees its link (#1195).
///
/// The two sides hold different slots, so this is not part of [`SessionConfigBlock`], which must be
/// equal on both. A spectator link sends zeros and compares nothing.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Default)]
pub(crate) struct SlotClaim {
    /// How many slots the sender plays itself.
    pub count: u16,
    /// Digest of the slots the sender plays, then the slots it registered for the receiver.
    pub digest: u64,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Default)]
pub(crate) struct SyncRequest {
    pub random_request: u32, // please reply back with this random data
    pub min_compat_version: u8,
    pub features: u32,
    pub config: SessionConfigBlock,
    pub config_digest: u64,
    pub slots: SlotClaim,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Default)]
pub(crate) struct SyncReply {
    pub random_reply: u32, // here's your random data back
    pub min_compat_version: u8,
    pub features: u32,
    pub config: SessionConfigBlock,
    pub config_digest: u64,
    pub slots: SlotClaim,
    /// The sender's half of the link's fingerprint key, or zero (#1260). Only a reply carries it: a
    /// request can be forged.
    pub secret: u128,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Input {
    pub peer_connect_status: Vec<ConnectionStatus>,
    pub start_frame: Frame,
    pub ack_frame: Frame,
    /// Whether `bytes` are encoded against the blank input rather than the
    /// receiver's input at `start_frame - 1`. The sender sets it while it holds
    /// no acknowledgment from the receiver (#1074). The receiver decodes by
    /// this flag, not by what it has received: a sender with no ack can
    /// discard its stream and restart it from the blank at a later frame, as a
    /// hot-join survivor does when a reopened attempt aborts, so a batch from
    /// the discarded stream can arrive first and leave the receiver holding a
    /// real input at the restarted stream's reference frame. Both streams
    /// carry the sender's inputs, so a stale batch decodes to true values.
    pub blank_reference: bool,
    /// The sender's [`InputFingerprint`](crate::network::input_fingerprint::InputFingerprint).
    pub fingerprint: Option<Claim>,
    pub bytes: Vec<u8>,
}

impl Input {
    pub(crate) const BLANK_REFERENCE: u8 = 1;
    pub(crate) const FINGERPRINT: u8 = 2;
    /// [`Claim::starts`] is not zero, and follows the sum.
    pub(crate) const STARTS: u8 = 4;
}

/// The bytes of `value` in base 128, lowest group first. Bit 7 is set on all but the last.
pub(crate) fn varint_len(value: usize) -> usize {
    let mut rest = value >> 7;
    let mut len: usize = 1;
    while rest != 0 {
        rest >>= 7;
        len = len.saturating_add(1);
    }
    len
}

fn serialize_varint<S: SerializeTuple>(out: &mut S, value: usize) -> Result<(), S::Error> {
    let mut rest = value;
    while rest > 0x7F {
        out.serialize_element(&((rest & 0x7F) as u8 | 0x80))?;
        rest >>= 7;
    }
    out.serialize_element(&(rest as u8))
}

/// The wire format of [`codec::decode_message`](crate::codec::decode_message): the frames and the
/// flag, then each list with a short length. The frames come before the statuses that count from
/// them.
impl Serialize for Input {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self {
            peer_connect_status,
            start_frame,
            ack_frame,
            blank_reference,
            fingerprint,
            bytes,
        } = self;
        // A binary tuple has no length prefix, and bincode ignores this count.
        let mut out = serializer.serialize_tuple(self.encoded_len())?;
        out.serialize_element(start_frame)?;
        out.serialize_element(ack_frame)?;
        let mut flags = u8::from(*blank_reference) * Self::BLANK_REFERENCE;
        if let Some(claim) = fingerprint {
            flags |= Self::FINGERPRINT;
            if claim.starts != 0 {
                flags |= Self::STARTS;
            }
        }
        out.serialize_element(&flags)?;
        if let Some(claim) = fingerprint {
            out.serialize_element(&claim.sum)?;
            if claim.starts != 0 {
                out.serialize_element(&claim.starts)?;
            }
        }
        serialize_varint(&mut out, peer_connect_status.len())?;
        let base = ConnectionStatus::short_base(*start_frame, *ack_frame);
        for status in peer_connect_status {
            if let Some(short) = status.short(base) {
                out.serialize_element(&short)?;
            } else {
                out.serialize_element(&ConnectionStatus::FULL)?;
                out.serialize_element(status)?;
            }
        }
        serialize_varint(&mut out, bytes.len())?;
        for byte in bytes {
            out.serialize_element(byte)?;
        }
        out.end()
    }
}

impl Input {
    fn encoded_len(&self) -> usize {
        let base = ConnectionStatus::short_base(self.start_frame, self.ack_frame);
        let statuses: usize = self
            .peer_connect_status
            .iter()
            .map(|status| status.wire_len_from(base))
            .sum();
        4 + 4 // start_frame, ack_frame
            + 1 // flags
            + self.fingerprint.map_or(0, |claim| if claim.starts == 0 { 4 } else { 8 })
            + varint_len(self.peer_connect_status.len())
            + statuses
            + varint_len(self.bytes.len())
            + self.bytes.len()
    }
}

impl Default for Input {
    fn default() -> Self {
        Self {
            peer_connect_status: Vec::new(),
            start_frame: Frame::NULL,
            ack_frame: Frame::NULL,
            blank_reference: false,
            fingerprint: None,
            bytes: Vec::new(),
        }
    }
}

impl std::fmt::Debug for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Destructure to ensure all fields are included when new fields are added.
        let Self {
            peer_connect_status,
            start_frame,
            ack_frame,
            blank_reference,
            fingerprint,
            bytes,
        } = self;

        f.debug_struct("Input")
            .field("peer_connect_status", peer_connect_status)
            .field("start_frame", start_frame)
            .field("ack_frame", ack_frame)
            .field("blank_reference", blank_reference)
            .field("fingerprint", fingerprint)
            .field("bytes", &BytesDebug(bytes))
            .finish()
    }
}
struct BytesDebug<'a>(&'a [u8]);

impl std::fmt::Debug for BytesDebug<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("0x")?;
        for byte in self.0 {
            write!(f, "{:02x}", byte)?;
        }
        Ok(())
    }
}

/// The sender has connected to every player (#1252).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Ready {
    /// So has everybody else.
    pub all: bool,
}

/// Asks for a copy of the inputs of `player`'s machine, because that machine does not deliver them
/// (#1256).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct InputRequest {
    pub player: u16,
    /// The first missing frame, or [`Frame::NULL`] if no input has arrived yet.
    pub frame: Frame,
}

/// The answer to an [`InputRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct RelayedInput {
    pub player: u16,
    /// The statuses are the last ones that `player`'s machine reported to the sender, and the bytes
    /// are its inputs, not compressed. The other fields have no meaning.
    pub input: Input,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct InputAck {
    pub ack_frame: Frame,
}

impl Default for InputAck {
    fn default() -> Self {
        Self {
            ack_frame: Frame::NULL,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Default)]
pub(crate) struct QualityReport {
    /// Frame advantage of other player.
    ///
    /// While on the one hand 2 bytes is overkill for a value that is typically in the range of say
    /// -8 to 8 (for the default prediction window size of 8), on the other hand if we don't get a
    /// chance to read quality reports for a time (due to being paused in a background tab, or
    /// someone stepping through code in a debugger) then it is easy to exceed the range of a signed
    /// 1 byte integer at common FPS values.
    ///
    /// So by using an i16 instead of an i8, we can avoid clamping the value for +/- ~32k frames, or
    /// about +/- 524 seconds of frame advantage - and after 500+ seconds it's a pretty reasonable
    /// assumption that the other player will have been disconnected, or at least that they're so
    /// far ahead/behind that clamping the value to an i16 won't matter for any practical purpose.
    pub frame_advantage: i16,
    pub ping: u128,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Default)]
pub(crate) struct QualityReply {
    pub pong: u128,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Default)]
pub(crate) struct ChecksumReport {
    pub checksum: u128,
    /// The confirmed frame whose state produced `checksum`.
    ///
    /// The bounded wire decoder accepts every non-negative [`Frame`] through
    /// `i32::MAX`; unlike status and floor fields, the null sentinel is invalid.
    pub frame: Frame,
    /// Additive token of each frozen slot's converged boundary at or below
    /// `frame`, or `0` when no frozen slot affects this frame.
    ///
    /// The boundary is the first frame whose confirmed input repeats the slot's
    /// frozen value. A slot contributes exactly one term, so survivors that
    /// converged to the same frozen history derive the same token even when they
    /// reached it through different intermediate rewrite floors. A lower
    /// convergence replaces the term; a higher re-detection is idempotent;
    /// reactivation removes it.
    ///
    /// A checksum is only comparable with a local history entry carrying the
    /// same token. A delayed report sent before a rewrite carries the previous
    /// token and describes a basis the receiver has already replaced, so it must
    /// not relatch a mismatch. The token is a fixed 64-bit summary, so distinct
    /// bases can collide; the collision bound is the usual 64-bit birthday bound
    /// over the number of distinct bases compared in a session. Every peer
    /// derives it locally with no authority handshake and no per-report floor
    /// history.
    pub basis_token: u64,
}

/// Observer → relay: a **floor-round request** for the double-failure-relay
/// connected-relay reorder fix (the audit's last open player-vs-player desync
/// sub-shape; verified-sound mode `AsyncAckSoundRoundSeq` in
/// `specs/tla/DoubleFailureRelay.tla`, S54).
///
/// While an observer is in the N≥4 relay topology (it has pruned a remote and
/// ≥2 remotes still run), a connected relay's connect-status receipt is its own
/// (possibly high) `last_frame`, not a freeze, so it can hide a departed
/// origin's low the relay still folds — and piggybacking the relay's pessimistic
/// floor on out-of-order `Input` gossip would let a reordered stale-HIGH packet
/// erase a fresh-low one. Instead the observer solicits the relay's CURRENT
/// pessimistic floor through this dedicated request/response round whose
/// [`round_seq`](Self::round_seq) makes the reply reorder-immune.
///
/// [`round_seq`](Self::round_seq) is a monotonic **per-request sequence
/// number** the observer bumps on every outgoing `FloorRequest`. The relay
/// echoes it verbatim in its [`FloorReply`], so the observer can drop a
/// reordered stale (or duplicate) reply — accepting only a `round_seq` strictly
/// newer than the latest accepted, and never one exceeding the latest request
/// it actually issued (an unsolicited/forged seq). Post-prune **freshness** is
/// tracked separately, observer-local: the reply must answer a request issued
/// AFTER the observer's most recent prune. No floor-epoch wire field is needed
/// (S54 machine-shows the seq + dedicated channel replace it).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Default)]
pub(crate) struct FloorRequest {
    /// The requesting observer's monotonic per-request sequence number, echoed
    /// verbatim in [`FloorReply`] (see the struct docs).
    pub round_seq: u32,
}

/// Relay → observer: a **floor-round reply** answering a [`FloorRequest`] with
/// the relay's current per-slot pessimistic floors (the double-failure-relay
/// connected-relay reorder fix; see [`FloorRequest`]).
///
/// [`round_seq`](Self::round_seq) echoes the request's value verbatim so the
/// observer can drop reordered stale / duplicate / unsolicited replies (accept
/// only a `round_seq` strictly newer than the latest accepted and not exceeding
/// the latest request issued) and, separately, decide whether the reply
/// postdates its most recent prune (an observer-local freshness check).
/// [`floors`](Self::floors) is the relay's `P2PSession::pessimistic_floors`
/// snapshot at reply time — per slot, the `min` over the relay's own
/// receipt/freeze and the committed DISCONNECTED freezes it still folds (a
/// departed global-min origin's low the observer has already pruned from its own
/// fold). Index = player handle, length `num_players` (the relay always reports
/// every slot). The observer accepts a reply ONLY when `floors` covers every
/// slot; a short vector is malformed and dropped, so an accepted reply fully
/// (re)defines the observer's cached floors with no slot left reading a stale
/// prior round (excess trailing entries are ignored). A reported `Frame::NULL`
/// slot is read as "fall back to `last_frame`" and never confirms higher than
/// the legacy fold.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Default)]
pub(crate) struct FloorReply {
    /// The originating [`FloorRequest::round_seq`], echoed verbatim.
    pub round_seq: u32,
    /// The relay's per-slot pessimistic floors at reply time (handle-indexed).
    ///
    /// Each bounded wire value may be [`Frame::NULL`] or any non-negative frame
    /// through `i32::MAX`, matching [`Frame`]'s complete value domain.
    pub floors: Vec<Frame>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct MessageHeader {
    pub sentinel: [u8; 2],
    pub protocol_version: u8,
    pub flags: u8,
    pub conn_id: u32,
}

impl MessageHeader {
    pub(crate) const fn new(conn_id: u32) -> Self {
        Self {
            sentinel: super::WIRE_SENTINEL,
            protocol_version: crate::PROTOCOL_VERSION,
            flags: 0,
            conn_id,
        }
    }
}

impl Default for MessageHeader {
    fn default() -> Self {
        Self::new(1)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct JoinRequest {
    /// The player handle (slot index) the joiner wants to occupy.
    pub player_handle: usize,
}
/// Bounded confirmed-history basis metadata carried by a hot-join snapshot.
///
/// A dropped slot contributes one term keyed by its **converged freeze
/// boundary**: the first frame whose confirmed input repeats the slot's frozen
/// value (`last_frame + 1`). Frames below that boundary are unchanged; a later
/// lower boundary replaces the earlier one, so survivors that reach the same
/// frozen history through different intermediate detections derive one token.
/// A reactivated slot stops contributing. `events` holds every frozen slot's
/// `(freeze_floor, slot_handle)` pair, sorted by `(floor, handle)`. Conforming
/// hosts carry all of them and send `base = 0`, `floor = NULL`; the fields let a
/// receiver interpret a basis from a peer that folded (older or non-conforming)
/// and frames below its fold floor have no reconstructible basis. A session with
/// more simultaneously frozen slots than [`MAX_CHECKSUM_BASIS_EVENTS`] refuses
/// the hot-join serve instead of folding identities a joiner could not update.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ChecksumBasis {
    /// Folded per-slot term sum.
    pub base: u64,
    /// Highest freeze floor folded into `base`, or [`Frame::NULL`].
    pub floor: Frame,
    /// Active `(freeze floor, slot handle)` pairs, sorted by `(floor, handle)`.
    pub events: Vec<(Frame, u32)>,
}

/// Wire cap on distinct frozen slots in [`ChecksumBasis::events`].
#[cfg(any(feature = "hot-join", test))]
pub(crate) const MAX_CHECKSUM_BASIS_EVENTS: usize = 64;

impl ChecksumBasis {
    /// Empty basis: no frozen history has affected any frame.
    #[cfg(any(feature = "hot-join", test))]
    pub(crate) const fn none() -> Self {
        Self {
            base: 0,
            floor: Frame::NULL,
            events: Vec::new(),
        }
    }

    /// Whether this basis is canonical and bounded enough to adopt.
    #[cfg(any(feature = "hot-join", test))]
    pub(crate) fn is_valid(&self) -> bool {
        if self.events.len() > MAX_CHECKSUM_BASIS_EVENTS {
            return false;
        }
        if !self.floor.is_null() && !self.floor.is_valid() {
            return false;
        }
        let mut previous: Option<(Frame, u32)> = None;
        for (index, &(floor, slot)) in self.events.iter().enumerate() {
            // A negative (or null) event floor is not a canonical freeze
            // boundary, whether or not a fold floor is present (#561).
            if !floor.is_valid() {
                return false;
            }
            if !self.floor.is_null() && floor <= self.floor {
                return false;
            }
            if previous.is_some_and(|prior| (floor, slot) <= prior) {
                return false;
            }
            if self
                .events
                .iter()
                .take(index)
                .any(|&(_, prior_slot)| prior_slot == slot)
            {
                return false;
            }
            previous = Some((floor, slot));
        }
        true
    }

    /// Whether every event's slot handle names a player in `num_players`.
    #[cfg(any(feature = "hot-join", test))]
    pub(crate) fn slots_are_valid_for(&self, num_players: usize) -> bool {
        self.events
            .iter()
            .all(|&(_, slot)| usize::try_from(slot).is_ok_and(|slot| slot < num_players))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct StateSnapshot {
    /// The frame the serialized state corresponds to. On the 2-peer host path
    /// this is the activation frame `F` (the joiner is real from the frame it
    /// loads); on the N-peer coordinator path this is the snapshot frame
    /// `S = F - 1` (the joiner bridges one frame using
    /// [`bridge_inputs`](Self::bridge_inputs)).
    pub frame: Frame,
    /// Total player count the snapshot was produced with (receiver validates equality).
    pub num_players: usize,
    /// bincode-serialized `Config::State` at `frame`.
    pub state_bytes: Vec<u8>,
    /// N-peer bridge inputs (chunk N4): the **confirmed** inputs at `frame`
    /// (= `S`) for all `num_players` slots, in handle order, each
    /// `codec`-encoded with the crate's fixed-int configuration and
    /// concatenated (`Config::Input` is fixed-width by the network-input-width
    /// rule, so this is exactly `num_players × input_width` bytes). The
    /// joining slot's entry is its agreed frozen value. **Empty on the 2-peer
    /// host path** — emptiness is the explicit wire discriminator between the
    /// two serve shapes, and both joiner roles reject the mismatched shape
    /// fail-closed (an N-peer joiner must never invent bridge inputs).
    /// A zero-width `Config::Input` cannot make a genuine N-peer blob empty:
    /// network sessions reject zero-byte input encodings at endpoint
    /// construction (`validate_default_input_wire_size` →
    /// `SerializationErrorKind::InputSerializedSizeZero`), so the
    /// discriminator is unambiguous for every constructible session.
    pub bridge_inputs: Vec<u8>,
    /// N-peer per-slot connection statuses at `frame` (= `S`), in handle
    /// order (S34 fix round 1). Protocol v2 normalizes each epoch to the
    /// coordinator's canonical connected-era membership generation (or that
    /// generation plus one for a carried-disconnected slot); flags and frame
    /// values retain the coordinator's local status captured with the
    /// snapshot. The joiner derives each slot's
    /// bridge [`InputStatus`] from exactly the predicate every survivor's
    /// simulation of `S` used (`disconnected && last_frame < S` ⇒
    /// `Disconnected`, else `Confirmed` — so the `f0 == S` boundary presents
    /// the slot's real frame-`S` input as `Confirmed` mesh-wide), keeps
    /// carried-disconnected slots frozen at their carried value, and stamps
    /// its own connection-status table from these instead of assuming every
    /// slot live. **Empty on the 2-peer host path** — the same
    /// shape-discriminator contract as [`bridge_inputs`](Self::bridge_inputs)
    /// (both joiner roles reject the mismatched shape fail-closed).
    ///
    /// [`InputStatus`]: crate::InputStatus
    pub bridge_statuses: Vec<ConnectionStatus>,
    /// Certified-dropped slots in the snapshot's membership era (sorted,
    /// unique handles). A fresh joiner imports these exclusions so its
    /// coordinated-drop participant set matches the existing survivors'
    /// certified membership. A locally observed disconnected status is not
    /// authoritative membership and is not used for this purpose.
    pub certified_dropped: Vec<u16>,
    /// Optional checksum of the saved state at `frame`.
    pub checksum: Option<u128>,
    /// Sender's bounded confirmed-history basis metadata.
    ///
    /// A fresh joiner copies this basis so its post-snapshot checksum reports
    /// are comparable with the host's recomputed basis for every frame,
    /// including rewrite floors above the snapshot frame. Without the event
    /// list, the joiner would compute a token from its own empty rewrite
    /// history and reports would be suppressed or mismatched.
    pub checksum_basis: ChecksumBasis,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct StateSnapshotAck {
    /// The frame the joiner successfully loaded.
    pub frame: Frame,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ReactivateSlot {
    /// The player handle (slot index) the survivor should reopen.
    pub handle: usize,
    /// The activation frame at which the slot becomes live again.
    pub frame: Frame,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ReactivateSlotAck {
    /// The player handle (slot index) the survivor reopened.
    pub handle: usize,
    /// The activation frame the survivor acknowledged.
    pub frame: Frame,
    /// `false`: the survivor reopened the slot and awaits the attempt's
    /// outcome. `true`: nothing for `(handle, frame)` is pending at the
    /// survivor any more; it acknowledges a `JoinCommitted` or `JoinAborted`,
    /// so the coordinator stops re-sending the outcome to it (#1084).
    pub concluded: bool,
}

/// Coordinator → joiner + survivors: the N-peer join for `handle` at activation
/// frame `frame` is committed (every survivor reopened and acked, the joiner
/// acked the snapshot, and the coordinator reactivated the slot locally).
///
/// `frame` is the activation frame `F` of the attempt, carried for attempt
/// discrimination: receivers ignore a `JoinCommitted` whose `(handle, frame)`
/// does not match their pending attempt (a stale resend from an earlier serve).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct JoinCommitted {
    /// The player handle (slot index) whose join committed.
    pub handle: usize,
    /// The activation frame `F` of the committed attempt.
    pub frame: Frame,
}

/// Coordinator → joiner + survivors: the N-peer join for `handle` at activation
/// frame `frame` is aborted (serve timeout or joiner loss before commit). A
/// survivor that already reopened the slot restores its pre-reopen frozen state;
/// the joiner discards its buffered snapshot and may retry.
///
/// `frame` is the activation frame `F` of the aborted attempt (see
/// [`JoinCommitted`] for the attempt-discrimination contract).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct JoinAborted {
    /// The player handle (slot index) whose join aborted.
    pub handle: usize,
    /// The activation frame `F` of the aborted attempt.
    pub frame: Frame,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Default)]
pub(crate) struct Goodbye {
    pub reason: u8,
}

/// Stable identity of one coordinated graceful-drop attempt.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Default)]
pub(crate) struct DropOperationId {
    /// Smallest player handle owned by the coordinating endpoint.
    pub coordinator: u16,
    /// Connected-era generation of `coordinator` when the attempt opened.
    pub coordinator_generation: u16,
    /// Coordinator-local monotonic operation sequence.
    pub sequence: u32,
    /// Digest of the canonical sorted [`DropTarget`] list.
    pub target_set_digest: u64,
    /// Digest of the canonical sorted participant set.
    ///
    /// The participant set is the agreed membership epoch minus the targets.
    /// Binding it into the identity keeps two split-view requesters that derive
    /// different quorums for one target from minting the same operation, and
    /// keeps artifacts from an earlier membership era from colliding with a
    /// retry that names a different participant set.
    pub participant_set_digest: u64,
    /// Monotone terminal-attempt epoch minted by the operation's authority.
    ///
    /// The value is the authority's *next acceptable* epoch for this target set
    /// at the time the operation is proposed; admission consumes it and
    /// advances the authority's next epoch. An operation from an older epoch is
    /// a terminal replay and is rejected even after the bounded exact-identity
    /// window has evicted it (issue #516). Epochs are scoped to the coordinator
    /// identity (`coordinator`, `coordinator_generation`), so a new coordinator
    /// generation or a hot-join authority change starts a fresh space rather
    /// than importing agreed state.
    pub terminal_epoch: u32,
}

/// One player slot owned by the endpoint being gracefully dropped.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Default)]
pub(crate) struct DropTarget {
    /// Player handle of the target slot.
    pub handle: u16,
    /// Connected-era generation the operation is fenced to.
    pub generation: u16,
}

/// Opens a coordinated graceful-drop attempt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Default)]
pub(crate) struct DropPrepare {
    pub operation: DropOperationId,
    /// Canonical sorted target slots belonging to the departing endpoint.
    pub targets: Vec<DropTarget>,
    /// Canonical sorted survivor endpoint representatives.
    pub participants: Vec<u16>,
}

/// Phase represented by a [`DropReport`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Default, PartialOrd, Ord)]
pub(crate) enum DropReportStage {
    /// Initial exposed-confirmation and retained-history inventory.
    #[default]
    Inventory,
    /// The participant has verified the selected cut and its digest.
    Ready,
    /// The participant has applied the commit idempotently.
    Committed,
    /// A participant's assertion that its CURRENT retained history can serve a
    /// backfill range. `cut` carries the earliest servable frame and
    /// `cut_digest` the digest the donor computes for the certified cut.
    Donor,
    /// A removed target's acknowledgement of its own certificate. Distinct from
    /// [`Self::Committed`] so a target (or an omitted session that failed
    /// closed) can never be counted as survivor commit evidence.
    TargetAck,
}

/// Contiguous retained input range for one target slot.
///
/// `Frame::NULL` on both ends is an empty receipt: the participant holds none
/// of the target's inputs. It is valid only while nothing is exposed (#947).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct DropReceipt {
    pub target: u16,
    pub available_from: Frame,
    pub contiguous_through: Frame,
}

impl Default for DropReceipt {
    fn default() -> Self {
        Self {
            target: 0,
            available_from: Frame::NULL,
            contiguous_through: Frame::NULL,
        }
    }
}

/// Participant inventory, ready acknowledgement, or committed acknowledgement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct DropReport {
    pub operation: DropOperationId,
    pub participant: u16,
    pub stage: DropReportStage,
    /// Highest frame this participant has exposed as confirmed.
    pub exposed_confirmed: Frame,
    /// Selected non-retracting cut for ready/committed reports.
    pub cut: Frame,
    /// Digest of every target input at `cut` for ready/committed reports.
    pub cut_digest: u64,
    /// All inputs up to `cut` that a ready/committed report stands for.
    pub history: DropHistory,
    /// Per-target retained ranges for inventory reports.
    pub receipts: Vec<DropReceipt>,
}

/// The inputs of all targets from `start` to the cut, as one digest (#1317).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct DropHistory {
    pub start: Frame,
    pub digest: u64,
}

impl DropHistory {
    /// For the reports that are no vote.
    pub(crate) const NONE: Self = Self {
        start: Frame::NULL,
        digest: 0,
    };
}

/// One bounded chunk of target input history used to close receipt gaps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct DropBackfill {
    pub operation: DropOperationId,
    /// Participant handle that produced this chunk. Relays preserve it, so a
    /// receiver attributes every chunk of a grid to the selected donor instead
    /// of inferring the donor from the layout alone.
    pub donor: u16,
    /// First frame of the donor's whole backfill range. Every chunk of the
    /// range carries it, so the canonical grid is independent of delivery
    /// order and a stale higher-start chunk is recognizable.
    pub range_start: Frame,
    pub chunk_index: u16,
    pub chunk_count: u16,
    pub start_frame: Frame,
    pub frame_count: u16,
    /// Fixed-width target inputs in frame-major, canonical-target order.
    pub bytes: Vec<u8>,
}

/// Irrevocable coordinated graceful-drop decision.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct DropCommit {
    pub operation: DropOperationId,
    pub cut: Frame,
    pub cut_digest: u64,
}

/// Why a coordinated graceful-drop attempt closed without committing.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) enum DropAbortReason {
    /// A deterministically higher-priority concurrent operation won.
    Superseded,
    /// No participant retained enough target history to form a safe cut.
    MissingHistory,
    /// Two retained copies disagreed on a target input.
    ConflictingHistory,
    /// A declared survivor disappeared before the operation completed.
    ParticipantLost,
    /// The bounded operation deadline elapsed.
    Timeout,
    /// A target or participant generation changed during the operation.
    GenerationChanged,
    /// A configured allocation or protocol bound would be exceeded.
    ResourceLimit,
}

/// Closes an uncommitted coordinated graceful-drop attempt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct DropAbort {
    pub operation: DropOperationId,
    pub reason: DropAbortReason,
    /// The sending authority's next acceptable terminal epoch for the
    /// operation's target set.
    ///
    /// An authority includes this on every abort so a requester whose proposal
    /// was rejected as stale can advance its epoch and retry without waiting
    /// for the operation deadline. Receivers only apply it when the abort comes
    /// from an authority; a peer cannot poison an epoch.
    pub terminal_epoch: u32,
    /// Canonical target slots the operation covers.
    ///
    /// The authority includes the target set so a participant that missed the
    /// prepare (or every prepare for the operation) can still fence a delayed
    /// replay: the abort updates the terminal-epoch entry even when no local
    /// attempt matches. Receivers validate the digest, ordering, and roster
    /// bound before using it, and fall back to the active attempt's targets
    /// when the list is empty (legacy peers and local internal aborts).
    pub targets: Vec<DropTarget>,
}

/// A participant's claim that its **current** retained history can serve the
/// whole backfill range for a coordinated drop.
///
/// Inventory reports are start-of-attempt snapshots. A survivor can become able
/// to donate afterwards (for example by receiving the last missing target
/// frames through ordinary input replication), and every receiver needs to
/// attribute and bound the chunks it then sends. The announcement is carried by
/// a [`DropReport`] with [`DropReportStage::Donor`]: `cut` is the donor's
/// earliest servable frame and `cut_digest` is the digest it computes for the
/// operation's certified cut. Receivers re-derive the canonical chunk count
/// from `[start, cut]` and the target set instead of trusting a range width.

#[derive(Clone, Debug, PartialEq, Eq)]
// Without `hot-join`, nothing builds the hot-join bodies, but their tags stay reserved.
#[cfg_attr(not(feature = "hot-join"), allow(dead_code))]
pub(crate) enum MessageBody {
    SyncRequest(SyncRequest),
    SyncReply(SyncReply),
    Input(Input),
    InputAck(InputAck),
    QualityReport(QualityReport),
    QualityReply(QualityReply),
    ChecksumReport(ChecksumReport),
    KeepAlive,
    // Floor-round messages (double-failure-relay connected-relay reorder fix,
    // S55) are appended AFTER the original core variants so the existing core
    // tags (0..=7) stay stable. `Self::tag` numbers them, and the hand-written
    // `codec::decode_message` mirrors it.
    FloorRequest(FloorRequest),
    FloorReply(FloorReply),
    JoinRequest(JoinRequest),
    StateSnapshot(StateSnapshot),
    StateSnapshotAck(StateSnapshotAck),
    ReactivateSlot(ReactivateSlot),
    ReactivateSlotAck(ReactivateSlotAck),
    JoinCommitted(JoinCommitted),
    JoinAborted(JoinAborted),
    // Tag 17.
    Goodbye(Goodbye),
    // D14 coordinated graceful-drop barrier, tags 18..=22. These stay in every
    // feature build so the tags remain feature-independent.
    DropPrepare(DropPrepare),
    DropReport(DropReport),
    DropBackfill(DropBackfill),
    DropCommit(DropCommit),
    DropAbort(DropAbort),
    InputRequest(InputRequest),
    RelayedInput(RelayedInput),
    Ready(Ready),
}

/// A message that [`NonBlockingSocket`] sends and receives. When implementing [`NonBlockingSocket`],
/// encode a message with [`codec::encode`](crate::codec::encode) and decode the received bytes with
/// [`codec::decode_message`](crate::codec::decode_message).
///
/// [`NonBlockingSocket`]: crate::NonBlockingSocket
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Message {
    pub(crate) header: MessageHeader,
    pub(crate) body: MessageBody,
}

fn tagged<S: Serializer>(serializer: S, tag: u8, body: &impl Serialize) -> Result<S::Ok, S::Error> {
    (tag, body).serialize(serializer)
}

/// A one-byte tag, then the body. The tags are the variants' positions.
impl Serialize for MessageBody {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::SyncRequest(body) => tagged(serializer, 0, body),
            Self::SyncReply(body) => tagged(serializer, 1, body),
            Self::Input(body) => tagged(serializer, 2, body),
            Self::InputAck(body) => tagged(serializer, 3, body),
            Self::QualityReport(body) => tagged(serializer, 4, body),
            Self::QualityReply(body) => tagged(serializer, 5, body),
            Self::ChecksumReport(body) => tagged(serializer, 6, body),
            Self::KeepAlive => tagged(serializer, 7, &()),
            Self::FloorRequest(body) => tagged(serializer, 8, body),
            Self::FloorReply(body) => tagged(serializer, 9, body),
            Self::JoinRequest(body) => tagged(serializer, 10, body),
            Self::StateSnapshot(body) => tagged(serializer, 11, body),
            Self::StateSnapshotAck(body) => tagged(serializer, 12, body),
            Self::ReactivateSlot(body) => tagged(serializer, 13, body),
            Self::ReactivateSlotAck(body) => tagged(serializer, 14, body),
            Self::JoinCommitted(body) => tagged(serializer, 15, body),
            Self::JoinAborted(body) => tagged(serializer, 16, body),
            Self::Goodbye(body) => tagged(serializer, 17, body),
            Self::DropPrepare(body) => tagged(serializer, 18, body),
            Self::DropReport(body) => tagged(serializer, 19, body),
            Self::DropBackfill(body) => tagged(serializer, 20, body),
            Self::DropCommit(body) => tagged(serializer, 21, body),
            Self::DropAbort(body) => tagged(serializer, 22, body),
            Self::InputRequest(body) => tagged(serializer, 23, body),
            Self::RelayedInput(body) => tagged(serializer, 24, body),
            Self::Ready(body) => tagged(serializer, 25, body),
        }
    }
}

impl MessageBody {
    /// The exact number of bytes this body serializes to under the crate's bincode
    /// configuration (little-endian, fixed-int), computed arithmetically without
    /// allocating or serializing.
    ///
    /// Wire-exactness (`encoded_len == codec::encode(..).len()`) is asserted for
    /// every variant by [`Message::encoded_len`]'s property test, so this stays
    /// honest if the codec configuration or any field ever changes. The `match`
    /// is wildcard-free: adding a `MessageBody` variant fails to compile until it
    /// is accounted here.
    pub(crate) fn encoded_len(&self) -> usize {
        // Fixed bincode widths under `standard().with_little_endian().with_fixed_int_encoding()`.
        const TAG: usize = 1;
        const FRAME: usize = 4; // Frame(i32)
        const LEN_PREFIX: usize = 8; // collection length (usize -> u64 with fixed-int)

        let payload = match self {
            Self::SyncRequest(_) | Self::SyncReply(_) => {
                let secret = if matches!(self, Self::SyncReply(_)) {
                    16 // u128
                } else {
                    0
                };
                4 // random token: u32
                    + 1 // min_compat_version: u8
                    + 4 // features: u32
                    + 22 // SessionConfigBlock
                    + 8 // config_digest: u64
                    + 10 // SlotClaim
                    + secret
            },
            Self::Input(input) => input.encoded_len(),
            Self::InputAck(_) => FRAME,                // ack_frame
            Self::QualityReport(_) => 2 + 16,          // frame_advantage: i16, ping: u128
            Self::QualityReply(_) => 16,               // pong: u128
            Self::ChecksumReport(_) => 16 + FRAME + 8, // checksum: u128, frame, basis_token: u64
            Self::KeepAlive => 0,
            Self::FloorRequest(_) => 4, // round_seq: u32
            Self::FloorReply(reply) => {
                4 // round_seq: u32
                    + LEN_PREFIX
                    + reply.floors.len() * FRAME // floors: Vec<Frame>
            },
            Self::JoinRequest(_) => 8, // player_handle: usize
            Self::StateSnapshot(snapshot) => {
                FRAME // frame
                    + 8 // num_players: usize
                    + LEN_PREFIX
                    + snapshot.state_bytes.len()
                    + LEN_PREFIX
                    + snapshot.bridge_inputs.len()
                    + LEN_PREFIX
                    + snapshot.bridge_statuses.len() * ConnectionStatus::WIRE_LEN
                    + LEN_PREFIX
                    + snapshot.certified_dropped.len() * 2 // u16 handles
                    + 1 // Option tag
                    + snapshot.checksum.map_or(0, |_| 16) // Some(u128)
                    + 8 // checksum_basis.base: u64
                    + FRAME // checksum_basis.floor
                    + LEN_PREFIX // checksum_basis.events.len
                    + snapshot.checksum_basis.events.len() * (FRAME + 4) // (Frame, u32)
            },
            Self::StateSnapshotAck(_) => FRAME,          // frame
            Self::ReactivateSlot(_) => 8 + FRAME,        // handle: usize, frame
            Self::ReactivateSlotAck(_) => 8 + FRAME + 1, // handle: usize, frame, concluded: bool
            Self::JoinCommitted(_) => 8 + FRAME,         // handle: usize, frame
            Self::JoinAborted(_) => 8 + FRAME,           // handle: usize, frame
            Self::Goodbye(_) => 1,                       // reason: u8
            Self::DropPrepare(prepare) => {
                28 // DropOperationId
                    + LEN_PREFIX
                    + prepare.targets.len() * 4 // DropTarget
                    + LEN_PREFIX
                    + prepare.participants.len() * 2 // u16 handles
            },
            Self::DropReport(report) => {
                28 // DropOperationId
                    + 2 // participant
                    + 4 // DropReportStage discriminant
                    + FRAME // exposed_confirmed
                    + FRAME // cut
                    + 8 // cut_digest
                    + FRAME // history.start
                    + 8 // history.digest
                    + LEN_PREFIX
                    + report.receipts.len() * (2 + FRAME + FRAME)
            },
            Self::DropBackfill(backfill) => {
                28 // DropOperationId
                    + 2 // donor
                    + FRAME // range_start
                    + 2 // chunk_index
                    + 2 // chunk_count
                    + FRAME // start_frame
                    + 2 // frame_count
                    + LEN_PREFIX
                    + backfill.bytes.len()
            },
            Self::DropCommit(_) => 28 + FRAME + 8,
            Self::DropAbort(abort) => {
                28 // DropOperationId
                    + 4 // DropAbortReason discriminant
                    + 4 // next terminal epoch
                    + LEN_PREFIX
                    + abort.targets.len() * 4 // DropTarget
            },
            Self::InputRequest(_) => 2 + FRAME, // player: u16, frame
            Self::RelayedInput(relayed) => 2 + relayed.input.encoded_len(), // player: u16
            Self::Ready(_) => 1,                // all: bool
        };

        TAG + payload
    }

    /// The payload-independent [`MessageKind`] category of this body.
    ///
    /// The `match` is wildcard-free: adding a `MessageBody` variant fails to
    /// compile until it is categorized here (and, in lockstep, in
    /// [`MessageKind`]).
    pub(crate) fn kind(&self) -> MessageKind {
        match self {
            Self::SyncRequest(_) => MessageKind::SyncRequest,
            Self::SyncReply(_) => MessageKind::SyncReply,
            Self::Input(_) => MessageKind::Input,
            Self::InputAck(_) => MessageKind::InputAck,
            Self::QualityReport(_) => MessageKind::QualityReport,
            Self::QualityReply(_) => MessageKind::QualityReply,
            Self::ChecksumReport(_) => MessageKind::ChecksumReport,
            Self::KeepAlive => MessageKind::KeepAlive,
            Self::FloorRequest(_) => MessageKind::FloorRequest,
            Self::FloorReply(_) => MessageKind::FloorReply,
            Self::JoinRequest(_) => MessageKind::JoinRequest,
            Self::StateSnapshot(_) => MessageKind::StateSnapshot,
            Self::StateSnapshotAck(_) => MessageKind::StateSnapshotAck,
            Self::ReactivateSlot(_) => MessageKind::ReactivateSlot,
            Self::ReactivateSlotAck(_) => MessageKind::ReactivateSlotAck,
            Self::JoinCommitted(_) => MessageKind::JoinCommitted,
            Self::JoinAborted(_) => MessageKind::JoinAborted,
            Self::Goodbye(_) => MessageKind::Goodbye,
            Self::DropPrepare(_) => MessageKind::DropPrepare,
            Self::DropReport(_) => MessageKind::DropReport,
            Self::DropBackfill(_) => MessageKind::DropBackfill,
            Self::DropCommit(_) => MessageKind::DropCommit,
            Self::DropAbort(_) => MessageKind::DropAbort,
            Self::InputRequest(_) => MessageKind::InputRequest,
            Self::RelayedInput(_) => MessageKind::RelayedInput,
            Self::Ready(_) => MessageKind::Ready,
        }
    }
}

impl Message {
    /// The exact number of bytes this message serializes to on the wire under the
    /// crate's bincode configuration: the 8-byte [`MessageHeader`] plus the
    /// [`MessageBody`] ([`MessageBody::encoded_len`]).
    ///
    /// This is the true payload size a [`NonBlockingSocket`](crate::NonBlockingSocket)
    /// transmits, used for bandwidth accounting. It is computed arithmetically
    /// (alloc-free) and kept wire-exact by a property test against
    /// [`codec::encode`](crate::codec::encode).
    pub(crate) fn encoded_len(&self) -> usize {
        const HEADER: usize = 8;
        HEADER + self.body.encoded_len()
    }

    /// The [`MessageKind`] category of this message's body.
    pub(crate) fn kind(&self) -> MessageKind {
        self.body.kind()
    }
}

#[cfg(test)]
mod checksum_basis_tests;

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;
