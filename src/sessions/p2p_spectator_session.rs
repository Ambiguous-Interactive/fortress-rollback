use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;

use smallvec::SmallVec;

use crate::error::{allocation_failed, try_reserve_hint};
#[cfg(test)]
use crate::sessions::event_drain::remove_event_for_overflow;
use crate::{
    frame_info::PlayerInput,
    network::{
        messages::ConnectionStatus,
        protocol::{Event, UdpProtocol},
    },
    report_violation, report_violation_to,
    sessions::event_drain::enqueue_event_bounded,
    sessions::session_trait::Session,
    telemetry::{ViolationKind, ViolationObserver, ViolationSeverity},
    Config, EventDrain, FortressError, FortressEvent, FortressRequest, FortressResult, Frame,
    GameStateCell, InputStatus, InputVec, InternalErrorKind, InvalidFrameReason,
    InvalidRequestKind, NetworkStats, NonBlockingSocket, PeerMetrics, PlayerHandle, RequestVec,
    SessionMetrics, SessionState,
};

mod convergence;

/// The number of frames the spectator advances in a single step during normal operation.
///
/// When not catching up to the host, spectators advance one frame at a time to maintain
/// smooth playback. During catchup mode (when far behind), `catchup_speed` is used instead.
const NORMAL_SPEED: usize = 1;

struct HostFrameSnapshot<I>
where
    I: Copy + Clone + PartialEq + Eq,
{
    frame: Frame,
    inputs: Vec<Option<PlayerInput<I>>>,
    status: Arc<[ConnectionStatus]>,
    /// The slots whose `status` was stale when it arrived (#1101).
    stale: StaleSlots,
}

/// Whether connection-status epoch `a` is newer than `b` in serial-number
/// order (RFC 1982): the forward distance from `b` to `a` is in `1..0x8000`.
/// A host arms its epochs with `wrapping_add`, and the epochs one host
/// reports stay within a short window of each other, so this order holds
/// across the `u16` wrap where `>` does not (#1119). At a distance of exactly
/// `0x8000` neither epoch is newer.
fn epoch_newer(a: u16, b: u16) -> bool {
    let distance = a.wrapping_sub(b);
    distance != 0 && distance < 0x8000
}

/// Whether connection-status epoch `a` is `b` or newer ([`epoch_newer`]). An
/// epoch exactly half the space away from `b` is neither, so a gate that
/// needs a report at or past `b` refuses it rather than guess (#1119).
fn epoch_at_or_after(a: u16, b: u16) -> bool {
    a == b || epoch_newer(a, b)
}

/// The slots of one host report whose [`ConnectionStatus::epoch`] was not at
/// or after ([`epoch_at_or_after`]) that host's high-water for them when it
/// arrived ([`SpectatorSession::host_status_epoch`]): an earlier cycle than the
/// host's own stream had already reported, so its freeze must not lower a
/// later cycle's (#1101). A bitset that stays empty, with no allocation,
/// unless a slot is stale, and holds 64 slots inline.
#[derive(Debug, Default)]
struct StaleSlots(SmallVec<[u64; 1]>);

impl StaleSlots {
    /// Marks `player_index`; returns `false` if the bitset could not grow.
    fn mark(&mut self, player_index: usize) -> bool {
        let word = player_index / 64;
        if self.0.len() <= word {
            let missing = word + 1 - self.0.len();
            if !stale_growth_allowed() || self.0.try_reserve(missing).is_err() {
                return false;
            }
            // alloc-bound: one word per 64 slots. Exactly the words reserved
            // just above, so this cannot allocate.
            self.0.extend(std::iter::repeat_n(0, missing));
        }
        let Some(bits) = self.0.get_mut(word) else {
            return false;
        };
        *bits |= 1_u64 << (player_index % 64);
        true
    }

    fn contains(&self, player_index: usize) -> bool {
        self.0
            .get(player_index / 64)
            .is_some_and(|bits| bits & (1_u64 << (player_index % 64)) != 0)
    }
}

/// Whether a [`StaleSlots`] may grow. Always outside unit tests. A unit test
/// can refuse every growth, even into the inline word that a real allocator
/// cannot fail, to reach the drop of a host whose acked input cannot be
/// staged: the path a failed allocation takes past 64 slots (#1123). One
/// function serves both builds, so no compiled-out variant leaves mutants
/// only the other could catch.
fn stale_growth_allowed() -> bool {
    #[cfg(test)]
    let refused = tests::STALE_GROWTH_REFUSED.with(std::cell::Cell::get);
    #[cfg(not(test))]
    let refused = false;
    !refused
}

impl<I> HostFrameSnapshot<I>
where
    I: Copy + Clone + PartialEq + Eq,
{
    fn new(
        frame: Frame,
        num_players: usize,
        status: Arc<[ConnectionStatus]>,
        stale: StaleSlots,
    ) -> Result<Self, FortressError> {
        let mut inputs = Vec::new();
        inputs
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("spectator.host_frame_snapshot", num_players))?;
        for _ in 0..num_players {
            inputs.push(None);
        }

        Ok(Self {
            frame,
            inputs,
            status,
            stale,
        })
    }

    fn is_complete(&self) -> bool {
        self.inputs.iter().all(Option::is_some)
    }
}

struct HostEventBatch<T>
where
    T: Config,
{
    host_index: usize,
    addr: T::Address,
    events: Vec<Event<T>>,
}

#[derive(Clone)]
struct CanonicalFrameHost<A> {
    frame: Frame,
    addr: A,
}

#[derive(Clone)]
struct SpectatorDivergenceState<A> {
    frame: Frame,
    player: PlayerHandle,
    _marker: std::marker::PhantomData<A>,
}

/// [`SpectatorSession`] provides all functionality to connect to a remote host in a peer-to-peer fashion.
///
/// The host will broadcast all confirmed inputs to this session.
/// This session can be used to spectate a session without contributing to the game input.
///
/// This type implements the [`Session`] trait. Note that [`add_local_input`](Session::add_local_input)
/// and [`local_player_handle_required`](Session::local_player_handle_required) return
/// "not supported" errors, since spectators do not contribute input.
///
/// [`Session`]: crate::Session
pub struct SpectatorSession<T>
where
    T: Config,
{
    state: SessionState,
    num_players: usize,
    buffer_size: usize,
    /// The canonical host's forwarded input per committed frame and player,
    /// indexed by `frame.buffer_index(buffer_size)`. A frozen value is read
    /// from here (the input at the freeze frame); playback reads
    /// [`Self::labels`].
    inputs: Vec<Vec<PlayerInput<T::Input>>>,
    /// What each committed frame plays, per player: the `(input, status)`
    /// pair [`Self::inputs_at_frame`] returns (#1039). Parallel to
    /// [`Self::inputs`] and tagged with its frame, so a slot the ring reused
    /// is never misread. A frame is labelled when it commits, from the
    /// latched [`Self::host_connect_status`] at that point; a later change
    /// to the latch relabels only the frames that change affects:
    ///
    /// - adopting a drop at `F`, or lowering the latched freeze to `F`,
    ///   relabels the current cycle's frames above `F` frozen
    ///   (`relabel_current_cycle`);
    /// - lowering a closed era's freeze relabels that era's frames
    ///   (`relabel_frozen_era`);
    /// - following a reactivation relabels nothing: the frames before it
    ///   keep what they played.
    ///
    /// So a frame plays the same however many follows land before playback,
    /// or a seek, reaches it.
    labels: Vec<Vec<FrameLabel<T::Input>>>,
    /// Per player, the input at the latched freeze frame, kept while the
    /// slot stays dropped at that frame, so frames committed after the
    /// freeze frame leaves the input ring still play the frozen value
    /// rather than the canonical host's own forwarded one (#1039). `None`
    /// while the slot is live, while the freeze frame has not committed yet
    /// (a host's status runs ahead of the frames it forwards), or when the
    /// freeze frame had already left the ring when it was latched.
    latched_frozen_inputs: Vec<Option<FrozenInput<T::Input>>>,
    host_connect_status: Vec<ConnectionStatus>,
    socket: Box<dyn NonBlockingSocket<T::Address>>,
    /// One or more redundant hosts feeding confirmed inputs to this spectator.
    ///
    /// Unresolved frames use the highest-priority currently connected host by
    /// this vector's order as the canonical source. A host that disconnects is
    /// removed; spectation continues while at least one host remains. See
    /// [`SpectatorSession::num_hosts`].
    hosts: Vec<UdpProtocol<T>>,
    host_snapshots: Vec<Vec<Option<HostFrameSnapshot<T::Input>>>>,
    /// Per-host disconnect-witness provenance: `host_drop_witness[host][player]`
    /// records that host's own most-recent forwarded **drop** of the slot — its
    /// freeze `last_frame` and the [`ConnectionStatus::epoch`] generation it
    /// dropped at (`None` if it has not dropped the slot in the current,
    /// not-yet-consumed cycle). A drop report at a strictly NEWER epoch resets
    /// the witness to the new cycle; one at the SAME epoch max-merges the freeze
    /// (retransmits / pre-convergence-high views); one at a STRICTLY OLDER epoch
    /// than [`Self::host_status_epoch`] is a reordered earlier-cycle packet and
    /// is ignored. RE-ARMED at commit time for the committing host whenever its
    /// snapshot's drop is adopted into a connected slot
    /// ([`Self::witness_adopted_drop`] — a follow can consume the arrival-time
    /// witness between staging and commit, and a spectator-authored freeze must
    /// stay re-openable by its author), and CONSUMED — cleared for the player
    /// across all hosts — whenever a reactivation is followed
    /// ([`Self::consume_drop_witnesses`]).
    ///
    /// This gates the `disconnected -> connected` reactivation FOLLOW in
    /// [`merge_connection_status`]: a genuine hot-join re-open is gossiped by a
    /// host that itself previously gossiped the slot disconnected (every live
    /// host transitions its own `local_connect_status` through the drop before
    /// the rearm re-opens it, and gossip rides every packet, so a live witness
    /// re-establishes itself after consumption), whereas a stale lagging host
    /// that never observed the drop gossips connected without ever having
    /// reported the drop. The follow additionally requires the connected
    /// report's epoch to be `>=` the witnessed drop's epoch (a genuine
    /// reactivation strictly postdates the drop that bumped the generation; a
    /// reordered PRE-drop connected snapshot carries the older pre-drop epoch and
    /// is rejected) — see [`Self::reactivation_provenance`]. Kept index-parallel
    /// with [`Self::hosts`]/[`Self::host_snapshots`] (entries are removed
    /// together in [`Self::remove_disconnected_hosts_from`]).
    host_drop_witness: Vec<Vec<Option<DropWitness>>>,
    /// Per-host high-water [`ConnectionStatus::epoch`] generation:
    /// `host_status_epoch[host][player]` is the newest epoch this spectator has
    /// observed in that host's forwarded connect-status stream for the slot, in
    /// serial-number order ([`epoch_newer`]), or `None` before the first report.
    /// Every report that is not stale, connected or disconnected, advances it;
    /// a stale one leaves it alone. It is the cross-cycle discriminator the
    /// consumed witness table cannot provide: a reordered earlier-cycle drop
    /// report arriving after a follow consumed the witness re-arms it on a
    /// pre-epoch gate, but its epoch is older than this high-water (which the
    /// reactivation the host forwarded already advanced), so the re-arm is
    /// rejected. Unlike the witness it is NOT consumed (it is a watermark that
    /// only moves forward, not per-cycle provenance).
    /// Index-parallel with [`Self::host_drop_witness`].
    host_status_epoch: Vec<Vec<Option<u16>>>,
    /// Per-player frozen eras that followed reactivations closed, oldest
    /// first: each covers the frames strictly between the prior freeze frame
    /// and the frame whose commit followed the reactivation (#1033). The
    /// labels of those frames already say what they play ([`Self::labels`]);
    /// the eras only bound convergence. A late report that lowers a closed
    /// cycle's freeze lowers its era (`converge_frozen_era`) and relabels the
    /// era's frames, never the current cycle's, and never to or below the
    /// follow before it. Follows commit at strictly increasing frames, and an
    /// era is pruned once all its frames have left the input ring, so at most
    /// `buffer_size` eras per player are live.
    ///
    /// A status never names the frame a slot reopened at, so hosts send each
    /// frame under the status that held for it (#1097). Frames below a
    /// reopened slot's activation frame go out under the drop the reopen
    /// ended, even when the host forwards them after reopening. The slot's
    /// first live frames go out connected, even when it dropped again before
    /// they were forwarded. Each keeps that status on every re-send. A follow
    /// therefore lands at the first live frame the spectator commits.
    frozen_eras: Vec<FrozenEras>,
    canonical_hosts: Vec<Option<CanonicalFrameHost<T::Address>>>,
    event_queue: VecDeque<FortressEvent<T>>,
    current_frame: Frame,
    last_recv_frame: Frame,
    max_frames_behind: usize,
    catchup_speed: usize,
    /// Number of frames to hold playback back from the live edge (anti-stream-sniping).
    stream_delay: usize,
    /// Whether the spectator records game state every frame to support rewind/seek.
    enable_rewind: bool,
    /// Per-frame saved game-state ring buffer used for rewind/seek.
    ///
    /// Empty when [`Self::enable_rewind`] is `false`. When rewind is enabled,
    /// its length equals [`Self::buffer_size`] and each slot is indexed by
    /// `frame.buffer_index(buffer_size)`.
    state_buffer: Vec<GameStateCell<T::State>>,
    /// Optional observer for specification violations.
    violation_observer: Option<Arc<dyn ViolationObserver>>,
    /// Hard event-queue bound; routine events are discarded first on overflow.
    max_event_queue_size: usize,
    /// Cumulative, always-on session metrics (see [`SpectatorSession::metrics`]).
    metrics: SessionMetrics,
    /// Whether an event-queue-overflow `Warning` has already been reported since
    /// the last [`events`](SpectatorSession::events) drain. Rate-limits the
    /// overflow violation to one per overflow episode; `metrics` keeps the full
    /// history regardless.
    event_discard_warned: bool,
    /// Whether this session has already reported its one unknown-source
    /// diagnostic. The cumulative metric preserves the full count.
    unknown_source_warned: bool,
    spectator_divergence: Option<SpectatorDivergenceState<T::Address>>,
    /// Host indices that will emit `Disconnected` during the current poll.
    /// Cross-host comparisons must ignore these hosts so same-poll failover
    /// cannot falsely latch divergence against a host that is no longer connected.
    disconnecting_hosts: Vec<usize>,
    /// Host indices whose disconnect event has already been handled this poll.
    ///
    /// Constructor-reserved to the immutable host-count bound and cleared after
    /// every poll so the input-idle hot path does not allocate scratch storage.
    disconnected_hosts: Vec<usize>,
    /// Per-host event batches staged before same-poll disconnect handling.
    ///
    /// Constructor-reserved to the immutable host-count bound. Draining with
    /// `pop_front` preserves host order and retains the allocation for reuse.
    host_event_batches: VecDeque<HostEventBatch<T>>,
    /// How often, and how widely, the label ring was rewritten. Tests pin
    /// that a relabel runs only when a latch or era actually freezes more,
    /// and never visits more than `buffer_size` frames. Zero-sized outside
    /// tests.
    relabel_stats: RelabelStats,
}

impl<T: Config> SpectatorSession<T> {
    /// Creates a new [`SpectatorSession`] for a spectator.
    /// The session will receive inputs from all players from the given host(s) directly.
    /// The session will use the provided socket.
    ///
    /// `hosts` may contain more than one endpoint for failover: unresolved frames
    /// use the highest-priority currently connected host by host order as their
    /// canonical source, and the session keeps advancing while at least one host
    /// remains connected.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        num_players: usize,
        socket: Box<dyn NonBlockingSocket<T::Address>>,
        hosts: Vec<UdpProtocol<T>>,
        buffer_size: usize,
        max_frames_behind: usize,
        catchup_speed: usize,
        stream_delay: usize,
        enable_rewind: bool,
        violation_observer: Option<Arc<dyn ViolationObserver>>,
        event_queue_size: usize,
    ) -> Result<Self, FortressError> {
        // host connection status
        let mut host_connect_status = Vec::new();
        host_connect_status
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("spectator.host_connect_status", num_players))?;
        for _ in 0..num_players {
            host_connect_status.push(ConnectionStatus::default());
        }

        // Use at least 1 for buffer size to prevent panics
        let actual_buffer_size = buffer_size.max(1);

        // When rewind is enabled, allocate one game-state cell per ring slot.
        let mut state_buffer = Vec::new();
        if enable_rewind {
            state_buffer
                .try_reserve_exact(actual_buffer_size)
                .map_err(|_err| allocation_failed("spectator.state_buffer", actual_buffer_size))?;
            for _ in 0..actual_buffer_size {
                state_buffer.push(GameStateCell::default());
            }
        }

        let mut inputs = Vec::new();
        inputs
            .try_reserve_exact(actual_buffer_size)
            .map_err(|_err| allocation_failed("spectator.inputs", actual_buffer_size))?;
        for _ in 0..actual_buffer_size {
            let mut frame_inputs = Vec::new();
            // reserve-in-loop: one fresh per-player input buffer per frame slot, reserved once to its exact bounded size (`num_players`).
            let reserved = frame_inputs.try_reserve_exact(num_players);
            reserved.map_err(|_err| allocation_failed("spectator.frame_inputs", num_players))?;
            for _ in 0..num_players {
                frame_inputs.push(PlayerInput::blank_input(Frame::NULL));
            }
            inputs.push(frame_inputs);
        }

        let mut host_snapshots = Vec::new();
        host_snapshots
            .try_reserve_exact(hosts.len())
            .map_err(|_err| allocation_failed("spectator.host_snapshots", hosts.len()))?;
        for _ in 0..hosts.len() {
            let mut frames = Vec::new();
            // reserve-in-loop: one fresh snapshot-frame buffer per host, reserved once to its exact bounded size (`actual_buffer_size`).
            let reserved = frames.try_reserve_exact(actual_buffer_size);
            reserved.map_err(|_err| {
                allocation_failed("spectator.host_snapshot_frames", actual_buffer_size)
            })?;
            for _ in 0..actual_buffer_size {
                frames.push(None);
            }
            host_snapshots.push(frames);
        }

        let mut host_drop_witness = Vec::new();
        host_drop_witness
            .try_reserve_exact(hosts.len())
            .map_err(|_err| allocation_failed("spectator.host_drop_witness", hosts.len()))?;
        for _ in 0..hosts.len() {
            let mut witness = Vec::new();
            // reserve-in-loop: one fresh per-player drop-witness row per host, reserved once to its exact bounded size (`num_players`).
            let reserved = witness.try_reserve_exact(num_players);
            reserved.map_err(|_err| {
                allocation_failed("spectator.host_drop_witness_row", num_players)
            })?;
            for _ in 0..num_players {
                witness.push(None);
            }
            host_drop_witness.push(witness);
        }

        let mut host_status_epoch = Vec::new();
        host_status_epoch
            .try_reserve_exact(hosts.len())
            .map_err(|_err| allocation_failed("spectator.host_status_epoch", hosts.len()))?;
        for _ in 0..hosts.len() {
            let mut row = Vec::new();
            // reserve-in-loop: one fresh per-player epoch-watermark row per host, reserved once to its exact bounded size (`num_players`).
            row.try_reserve_exact(num_players).map_err(|_err| {
                allocation_failed("spectator.host_status_epoch_row", num_players)
            })?;
            // Fills the just-reserved exact capacity in place (no reallocation).
            // alloc-bound: `num_players` is the session-validated player count, bounded at construction (parallels the `host_drop_witness` row).
            row.resize(num_players, None);
            host_status_epoch.push(row);
        }

        let mut labels = Vec::new();
        labels
            .try_reserve_exact(actual_buffer_size)
            .map_err(|_err| allocation_failed("spectator.labels", actual_buffer_size))?;
        for _ in 0..actual_buffer_size {
            let mut frame_labels = Vec::new();
            // reserve-in-loop: one label row per ring slot, reserved once to its exact bounded size (`num_players`).
            let reserved = frame_labels.try_reserve_exact(num_players);
            reserved.map_err(|_err| allocation_failed("spectator.frame_labels", num_players))?;
            for _ in 0..num_players {
                frame_labels.push(FrameLabel::unwritten());
            }
            labels.push(frame_labels);
        }

        let mut latched_frozen_inputs = Vec::new();
        latched_frozen_inputs
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("spectator.latched_frozen_inputs", num_players))?;
        for _ in 0..num_players {
            latched_frozen_inputs.push(None);
        }

        let mut frozen_eras = Vec::new();
        frozen_eras
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("spectator.frozen_eras", num_players))?;
        for _ in 0..num_players {
            // Empty until a follow: allocates nothing here.
            frozen_eras.push(FrozenEras::default());
        }

        let mut canonical_hosts = Vec::new();
        canonical_hosts
            .try_reserve_exact(actual_buffer_size)
            .map_err(|_err| allocation_failed("spectator.canonical_hosts", actual_buffer_size))?;
        for _ in 0..actual_buffer_size {
            canonical_hosts.push(None);
        }

        let mut event_queue = VecDeque::new();
        event_queue
            .try_reserve_exact(event_queue_size)
            .map_err(|_err| allocation_failed("spectator.event_queue", event_queue_size))?;

        let mut disconnecting_hosts = Vec::new();
        disconnecting_hosts
            .try_reserve_exact(hosts.len())
            .map_err(|_err| allocation_failed("spectator.disconnecting_hosts", hosts.len()))?;
        let mut disconnected_hosts = Vec::new();
        disconnected_hosts
            .try_reserve_exact(hosts.len())
            .map_err(|_err| allocation_failed("spectator.disconnected_hosts", hosts.len()))?;
        let mut host_event_batches = VecDeque::new();
        host_event_batches
            .try_reserve_exact(hosts.len())
            .map_err(|_err| allocation_failed("spectator.host_event_batches", hosts.len()))?;

        Ok(Self {
            state: SessionState::Synchronizing,
            num_players,
            buffer_size: actual_buffer_size,
            inputs,
            labels,
            latched_frozen_inputs,
            host_connect_status,
            socket,
            hosts,
            host_snapshots,
            host_drop_witness,
            host_status_epoch,
            frozen_eras,
            canonical_hosts,
            event_queue,
            current_frame: Frame::NULL,
            last_recv_frame: Frame::NULL,
            max_frames_behind,
            catchup_speed,
            stream_delay,
            enable_rewind,
            state_buffer,
            violation_observer,
            max_event_queue_size: event_queue_size,
            metrics: SessionMetrics::new(),
            event_discard_warned: false,
            unknown_source_warned: false,
            spectator_divergence: None,
            disconnecting_hosts,
            disconnected_hosts,
            host_event_batches,
            relabel_stats: RelabelStats::new(),
        })
    }

    /// Returns the number of hosts currently feeding this spectator.
    ///
    /// For a single-host spectator this starts at `1` and may drop to `0` if
    /// the host disconnects. For a failover spectator created via
    /// [`SessionBuilder::try_start_spectator_session_multi`], this starts at the
    /// number of supplied addresses and drops by one each time a host
    /// disconnects, letting the application observe redundancy in real time.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::prelude::*;
    /// # use fortress_rollback::Message;
    /// # use std::net::SocketAddr;
    /// # #[derive(Debug)]
    /// # struct TestConfig;
    /// # impl Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// # struct DummySocket;
    /// # impl NonBlockingSocket<SocketAddr> for DummySocket {
    /// #     fn send_to(&mut self, _msg: &Message, _addr: &SocketAddr) {}
    /// #     fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> { Vec::new() }
    /// # }
    /// let host_a: SocketAddr = "127.0.0.1:7000".parse()?;
    /// let host_b: SocketAddr = "127.0.0.1:7001".parse()?;
    /// let session = SessionBuilder::<TestConfig>::new()
    ///     .with_num_players(2)?
    ///     .try_start_spectator_session_multi(&[host_a, host_b], DummySocket)?;
    /// assert_eq!(session.num_hosts(), 2);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// [`SessionBuilder::try_start_spectator_session_multi`]: crate::SessionBuilder::try_start_spectator_session_multi
    #[must_use = "the host count should be inspected"]
    pub fn num_hosts(&self) -> usize {
        self.hosts.len()
    }

    /// Returns `true` if this spectator records state for rewind/seek.
    ///
    /// This reflects the [`SpectatorConfig::enable_rewind`] setting the session
    /// was built with. When `false`, [`Self::seek_to_frame`] returns a
    /// "not supported" error.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::prelude::*;
    /// # use fortress_rollback::Message;
    /// # use std::net::SocketAddr;
    /// # #[derive(Debug)]
    /// # struct TestConfig;
    /// # impl Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// # struct DummySocket;
    /// # impl NonBlockingSocket<SocketAddr> for DummySocket {
    /// #     fn send_to(&mut self, _msg: &Message, _addr: &SocketAddr) {}
    /// #     fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> { Vec::new() }
    /// # }
    /// # use fortress_rollback::SpectatorConfig;
    /// let host: SocketAddr = "127.0.0.1:7000".parse()?;
    /// let config = SpectatorConfig { enable_rewind: true, ..SpectatorConfig::default() };
    /// let session = SessionBuilder::<TestConfig>::new()
    ///     .with_num_players(2)?
    ///     .with_spectator_config(config)
    ///     .try_start_spectator_session(host, DummySocket)?;
    /// assert!(session.is_rewind_enabled());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// [`SpectatorConfig::enable_rewind`]: crate::SpectatorConfig::enable_rewind
    #[must_use = "the rewind setting should be inspected"]
    pub fn is_rewind_enabled(&self) -> bool {
        self.enable_rewind
    }

    /// Returns the configured stream delay in frames.
    ///
    /// This reflects the [`SpectatorConfig::stream_delay`] setting the session
    /// was built with. The spectator never advances past
    /// `last_received_frame - stream_delay`.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::prelude::*;
    /// # use fortress_rollback::Message;
    /// # use std::net::SocketAddr;
    /// # #[derive(Debug)]
    /// # struct TestConfig;
    /// # impl Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// # struct DummySocket;
    /// # impl NonBlockingSocket<SocketAddr> for DummySocket {
    /// #     fn send_to(&mut self, _msg: &Message, _addr: &SocketAddr) {}
    /// #     fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> { Vec::new() }
    /// # }
    /// # use fortress_rollback::SpectatorConfig;
    /// let host: SocketAddr = "127.0.0.1:7000".parse()?;
    /// let config = SpectatorConfig { stream_delay: 6, ..SpectatorConfig::default() };
    /// let session = SessionBuilder::<TestConfig>::new()
    ///     .with_num_players(2)?
    ///     .with_spectator_config(config)
    ///     .try_start_spectator_session(host, DummySocket)?;
    /// assert_eq!(session.stream_delay(), 6);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// [`SpectatorConfig::stream_delay`]: crate::SpectatorConfig::stream_delay
    #[must_use = "the stream delay should be inspected"]
    pub fn stream_delay(&self) -> usize {
        self.stream_delay
    }

    /// Computes the most recent frame the spectator is currently allowed to view.
    ///
    /// This is the live edge ([`Self::last_recv_frame`]) pulled back by
    /// [`Self::stream_delay`] frames. It stays clamped to [`Frame::NULL`] when
    /// no delayed frame is viewable yet, so callers never try to grab a negative
    /// frame.
    fn viewable_frame(&self) -> Frame {
        if self.hosts.is_empty() && self.spectator_divergence.is_none() {
            return self.last_recv_frame;
        }

        let Ok(delay) = i32::try_from(self.stream_delay) else {
            return Frame::NULL;
        };
        self.last_recv_frame
            .checked_sub(delay)
            .filter(|frame| *frame >= Frame::NULL)
            .unwrap_or(Frame::NULL)
    }

    fn spectator_divergence_error(&self) -> Option<FortressError> {
        self.spectator_divergence
            .as_ref()
            .map(|divergence| FortressError::SpectatorDivergence {
                frame: divergence.frame,
                player: divergence.player,
            })
    }

    /// Returns the current [`SessionState`] of a session.
    #[must_use]
    pub fn current_state(&self) -> SessionState {
        self.state
    }

    /// Returns the number of frames behind the host
    #[must_use]
    pub fn frames_behind_host(&self) -> usize {
        let _violation_scope = self.scoped_violation_observer();
        // Gracefully handle the case where current_frame somehow exceeds last_recv_frame.
        // This shouldn't happen in normal operation, but we report it and return 0 rather than panic.
        if self.current_frame > self.last_recv_frame {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::FrameSync,
                "frames_behind_host: current_frame {} exceeds last_recv_frame {} - returning 0",
                self.current_frame,
                self.last_recv_frame
            );
            return 0;
        }
        Self::positive_frame_distance(self.last_recv_frame, self.current_frame).unwrap_or(0)
    }

    fn positive_frame_distance(lead: Frame, base: Frame) -> Option<usize> {
        let diff = i64::from(lead.as_i32()) - i64::from(base.as_i32());
        (diff > 0).then(|| usize::try_from(diff).unwrap_or(usize::MAX))
    }

    /// Used to fetch some statistics about the quality of the network connection.
    ///
    /// For a multi-host (failover) spectator this reports stats for the first
    /// currently-connected host, so the reported peer can change after a failover
    /// removes the original first host.
    ///
    /// # Errors
    /// - Returns [`NotSynchronized`] if the session is not connected to other clients yet.
    ///
    /// [`NotSynchronized`]: FortressError::NotSynchronized
    #[must_use = "network stats should be inspected or logged"]
    pub fn network_stats(&self) -> Result<NetworkStats, FortressError> {
        self.hosts
            .first()
            .ok_or(FortressError::NotSynchronized)?
            .network_stats()
    }

    /// Returns the local player handle.
    ///
    /// Spectators do not have a local player, so this always returns a
    /// "not supported" error.
    ///
    /// # Errors
    ///
    /// Always returns [`InvalidRequestKind::NotSupported`].
    ///
    /// [`InvalidRequestKind::NotSupported`]: crate::InvalidRequestKind::NotSupported
    #[must_use = "returns the local player handle which should be used"]
    pub fn local_player_handle_required(&self) -> FortressResult<PlayerHandle> {
        Err(InvalidRequestKind::NotSupported {
            operation: "local_player_handle_required",
        }
        .into())
    }

    /// Adds local input for the given player.
    ///
    /// Spectators do not contribute input, so this always returns a
    /// "not supported" error.
    ///
    /// # Errors
    ///
    /// Always returns [`InvalidRequestKind::NotSupported`].
    ///
    /// [`InvalidRequestKind::NotSupported`]: crate::InvalidRequestKind::NotSupported
    #[must_use = "error should be handled"]
    pub fn add_local_input(
        &mut self,
        _player_handle: PlayerHandle,
        _input: T::Input,
    ) -> FortressResult<()> {
        Err(InvalidRequestKind::NotSupported {
            operation: "add_local_input",
        }
        .into())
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

    /// Returns a snapshot of this spectator's cumulative [`SessionMetrics`].
    ///
    /// Cumulative counters and high-water marks are always-on and monotonic for
    /// the life of the session; current-value gauges may move in either
    /// direction. The returned snapshot is cheap to read (`Copy`). A non-zero
    /// [`events_discarded_total`](SessionMetrics::events_discarded_total) means
    /// the application is draining [`events`](Self::events) slower than they
    /// arrive and has lost notifications.
    /// [`unknown_source_packets`](SessionMetrics::unknown_source_packets)
    /// counts decoded messages ignored because their source address is not a
    /// configured host endpoint.
    ///
    /// [`SessionMetrics`] is shared with [`P2PSession`](crate::P2PSession), so
    /// per-kind categories a spectator never emits (for example
    /// `wait_recommendation`) stay at zero here.
    pub fn metrics(&self) -> SessionMetrics {
        let mut metrics = self.metrics;
        metrics.socket = self.socket.socket_metrics();
        metrics
    }

    /// Returns an exact encoded [`PeerMetrics`] snapshot for the host at
    /// `host_index`, or `None` if the index is out of range. Sent counters are
    /// protocol enqueue demand, not socket-adapter or network acceptance.
    ///
    /// Hosts are addressed by dense index below
    /// [`num_hosts()`](Self::num_hosts),
    /// in the builder-priority order passed to
    /// [`try_start_spectator_session_multi`]. Unlike
    /// [`P2PSession::peer_metrics`], which takes an opaque
    /// [`PlayerHandle`], a spectator has no player handles for its upstream
    /// hosts, so it uses the same index space as `num_hosts()` — and returns an
    /// [`Option`] (à la [`slice::get`]) rather than a `Result`, since an
    /// out-of-range index is the only failure mode.
    ///
    /// The returned counters (cumulative bytes/packets sent and received, the
    /// per-[`MessageKind`](crate::metrics::MessageKind) breakdown, input
    /// compression totals, and the connection gauges) are always-on and valid
    /// from endpoint construction — the host need not be synchronized. See
    /// [`P2PSession::peer_metrics`] for the field semantics.
    ///
    /// **Failover caveat:** when a host disconnects it is removed and the
    /// remaining hosts are compacted (lower-priority survivors shift down to
    /// fill the gap). A host endpoint is never rebuilt, so the counters at a
    /// fixed `host_index` do not reset across a failover — they discontinuously
    /// **jump** to the promoted survivor's own already-running totals. Per-index
    /// rate math is therefore only meaningful between failovers; re-anchor after
    /// [`num_hosts()`](Self::num_hosts) changes. This mirrors the documented
    /// instability of [`network_stats`](Self::network_stats), which reports the
    /// first host.
    ///
    /// [`P2PSession::peer_metrics`]: crate::P2PSession::peer_metrics
    /// [`try_start_spectator_session_multi`]: crate::SessionBuilder::try_start_spectator_session_multi
    #[must_use = "peer metrics should be inspected or logged"]
    pub fn peer_metrics(&self, host_index: usize) -> Option<PeerMetrics> {
        self.hosts.get(host_index).map(UdpProtocol::peer_metrics)
    }

    /// Returns a reference to the violation observer, if one was configured.
    ///
    /// This allows checking for violations that occurred during session operations
    /// when using a [`CollectingObserver`] or similar.
    ///
    /// [`CollectingObserver`]: crate::telemetry::CollectingObserver
    #[must_use]
    pub fn violation_observer(&self) -> Option<&Arc<dyn ViolationObserver>> {
        self.violation_observer.as_ref()
    }

    /// Installs the session's configured violation observer (if any) as the
    /// current thread's scoped observer for the duration of a public entry
    /// point, so every `report_violation!` emitted beneath it routes to the
    /// per-session observer; without one, violations fall back to the default
    /// [`TracingObserver`]. It also opens the thread's clock lease, so the call
    /// shares one protocol-clock reading (#1036).
    ///
    /// Mirrors the scoping in [`P2PSession`] and [`SyncTestSession`]. Nested
    /// entry points (e.g. `advance_frame` calling `poll_remote_clients`) push
    /// the same observer twice and pop in LIFO order, which is harmless, and
    /// share the outer call's clock reading. Sites
    /// that already hold the observer in hand use `report_violation_to!` and
    /// route directly regardless of this scope.
    ///
    /// [`TracingObserver`]: crate::telemetry::TracingObserver
    /// [`P2PSession`]: crate::P2PSession
    /// [`SyncTestSession`]: crate::SyncTestSession
    #[inline]
    fn scoped_violation_observer(&self) -> crate::clock_lease::CallScope {
        crate::clock_lease::CallScope::open(
            self.violation_observer
                .as_ref()
                .map(|observer| crate::telemetry::push_violation_observer(Arc::clone(observer))),
            self.hosts.first().and_then(UdpProtocol::clock),
        )
    }

    /// Computes the request-batch preallocation capacity for [`advance_frame`].
    ///
    /// `frames_to_advance` is clamped to `buffer_size` because the advance loop
    /// breaks once `frame_to_grab` passes the viewable boundary, and the number
    /// of buffered-but-unsimulated frames can never exceed `buffer_size`. This
    /// keeps the allocation bounded even when an unvalidated `catchup_speed`
    /// (e.g. from a directly constructed [`crate::SpectatorConfig`]) is pathologically
    /// large. When rewind is enabled each advanced frame also emits a
    /// `SaveGameState`, so the batch can hold up to twice as many requests.
    ///
    /// [`advance_frame`]: Self::advance_frame
    fn advance_capacity(
        frames_to_advance: usize,
        buffer_size: usize,
        enable_rewind: bool,
    ) -> usize {
        let bounded = frames_to_advance.min(buffer_size);
        if enable_rewind {
            bounded.saturating_mul(2)
        } else {
            bounded
        }
    }

    /// You should call this to notify Fortress Rollback that you are ready to advance your gamestate by a single frame.
    /// Returns an order-sensitive [`RequestVec`]. You should fulfill all requests in the exact order they are provided.
    /// Failure to do so will result in incorrect game state, potential desync, or errors returned from subsequent API calls.
    ///
    /// # Errors
    /// - Returns [`NotSynchronized`] if the session is not yet ready to accept input.
    ///   In this case, you either need to start the session or wait for synchronization between clients.
    /// - Returns [`PredictionThreshold`] while waiting for host inputs, as long as at
    ///   least one host is still connected.
    /// - Returns [`SpectatorStreamEnded`] once every host has disconnected and no
    ///   host remains to complete synchronization or supply the next frame. The
    ///   buffered prefix is drained first when the session was already running;
    ///   later packets from a removed host are treated as unknown sources and
    ///   cannot resume playback.
    ///
    /// [`RequestVec`]: crate::RequestVec
    /// [`NotSynchronized`]: FortressError::NotSynchronized
    /// [`PredictionThreshold`]: FortressError::PredictionThreshold
    /// [`SpectatorStreamEnded`]: FortressError::SpectatorStreamEnded
    #[must_use = "FortressRequests must be processed to advance the game state"]
    pub fn advance_frame(&mut self) -> FortressResult<RequestVec<T>> {
        let _violation_scope = self.scoped_violation_observer();
        if let Some(err) = self.spectator_divergence_error() {
            return Err(err);
        }

        // receive info from host, trigger events and send messages
        self.poll_remote_clients();

        if let Some(err) = self.spectator_divergence_error() {
            return Err(err);
        }

        // A host can send `Goodbye` after its sync binding but before the
        // session ever sees `Synchronized`. Once that last host is removed no
        // future host can complete synchronization, so report the terminal
        // truncation here rather than returning `NotSynchronized` forever. A
        // running spectator still falls through to drain any buffered frames.
        if self.hosts.is_empty() && self.state != SessionState::Running {
            return Err(FortressError::SpectatorStreamEnded {
                frame: self.current_frame.try_add(1)?,
            });
        }

        if self.state != SessionState::Running {
            return Err(FortressError::NotSynchronized);
        }

        // The most recent frame the spectator may display. With stream_delay == 0
        // this is the live edge; otherwise it trails the live edge so playback is
        // held back from the host's most recent inputs.
        let viewable = self.viewable_frame();

        // How far behind the viewable edge we are. We use this (rather than the raw
        // distance to the live edge) so a configured stream_delay does not force the
        // spectator into perpetual catchup mode.
        let effective_behind =
            Self::positive_frame_distance(viewable, self.current_frame).unwrap_or(0);

        let frames_to_advance = if effective_behind > self.max_frames_behind {
            // With no host left this is the terminal drain: deliver the
            // buffered prefix before reporting SpectatorStreamEnded even when
            // catch-up is disabled. While a host remains, a zero catch-up
            // speed still means "do not advance while behind".
            if self.hosts.is_empty() {
                self.catchup_speed.max(1)
            } else {
                self.catchup_speed
            }
        } else {
            NORMAL_SPEED
        };

        // Reserve fallibly for the expected catch-up batch. In normal operation
        // this stays inline; when users configure a very large catchup_speed, a
        // failed heap reservation becomes a structured error instead of an abort.
        let capacity =
            Self::advance_capacity(frames_to_advance, self.buffer_size, self.enable_rewind);
        let mut requests = RequestVec::<T>::new();
        requests
            .try_reserve(capacity)
            .map_err(|_err| allocation_failed("spectator.advance.requests", capacity))?;

        for _ in 0..frames_to_advance {
            // get inputs for the next frame
            let frame_to_grab = self.current_frame.try_add(1)?;

            // Respect the stream-delay boundary: never advance past the viewable
            // frame. If no earlier frame was gathered in this batch, the post-loop
            // guard reports PredictionThreshold so callers know playback is waiting
            // for newer host inputs to move the delayed boundary forward.
            if frame_to_grab > viewable {
                break;
            }

            match self.inputs_at_frame(frame_to_grab) {
                Ok(synced_inputs) => {
                    // SAVE/SEEK FRAME INVARIANT (the crux of rewind support):
                    //
                    // The GameStub/contract requires SaveGameState{frame: F} be emitted
                    // when the user's game is AT frame F. The spectator's `current_frame`
                    // is the LAST simulated frame (starts at NULL == -1); the user's game
                    // frame == current_frame + 1 (the next frame to simulate). So when we
                    // are about to simulate `frame_to_grab` (== current_frame + 1), the
                    // user's game is exactly at `frame_to_grab`. We therefore emit
                    // SaveGameState{frame: frame_to_grab} BEFORE AdvanceFrame. The saved
                    // cell labeled F holds the state at the START of frame F, stored in
                    // state_buffer[F.buffer_index(buffer_size)].
                    if self.enable_rewind {
                        if let Some(cell) = self.save_cell_for(frame_to_grab) {
                            requests.push(FortressRequest::SaveGameState {
                                cell,
                                frame: frame_to_grab,
                            });
                        }
                    }

                    requests.push(FortressRequest::AdvanceFrame {
                        inputs: synced_inputs,
                    });

                    // advance the frame, but only after grabbing the inputs succeeded
                    self.current_frame = frame_to_grab;
                },
                // Nothing more is available yet — stop and return whatever progress we
                // have already gathered (returning partial progress is correct; the old
                // code discarded gathered catchup requests on a mid-batch error here).
                Err(FortressError::PredictionThreshold) => break,
                // A genuine error (e.g. SpectatorTooFarBehind) must propagate.
                Err(other) => return Err(other),
            }
        }

        // Preserve the historical Ok(empty) result when no advance was even attempted
        // (e.g. catchup_speed == 0 while behind). Only surface "nothing available yet"
        // as PredictionThreshold when we actually tried to advance at least one frame.
        //
        // Once every host has disconnected there is no source left for the missing
        // frame: a final input that arrives in a later poll is rejected as an unknown
        // source after the host slot is removed. Report the terminal truncation
        // explicitly instead of wedging callers on PredictionThreshold forever. This
        // outranks the catch-up-disabled compatibility behavior: `catchup_speed == 0`
        // makes no advance attempt while behind, so without this check a drained
        // session would return Ok(empty) on every call forever.
        if self.hosts.is_empty() && requests.is_empty() {
            return Err(FortressError::SpectatorStreamEnded {
                frame: self.current_frame.try_add(1)?,
            });
        }
        if frames_to_advance > 0 && requests.is_empty() {
            return Err(FortressError::PredictionThreshold);
        }

        Ok(requests)
    }

    /// Returns the rewind ring cell for `frame`, cloned so the user can save into it.
    ///
    /// Cloning shares the underlying storage (the cell is backed by an `Arc<Mutex<…>>`),
    /// so a save through the returned clone is visible via [`Self::state_buffer`]. Returns
    /// `None` only if `frame` cannot be mapped to a ring slot (negative frame or empty
    /// buffer), which should not happen for the valid `frame_to_grab` values used here.
    fn save_cell_for(&self, frame: Frame) -> Option<GameStateCell<T::State>> {
        let idx = frame.buffer_index(self.buffer_size)?;
        self.state_buffer.get(idx).cloned()
    }

    /// Seeks the spectator to `target_frame` within the buffered rewind window.
    /// After the returned requests are processed, [`current_frame()`](Self::current_frame)
    /// `== target_frame` and the game state reflects all frames up to and including
    /// `target_frame`.
    ///
    /// Because every in-window frame is saved (when rewind is enabled), a seek is a single
    /// [`LoadGameState`](crate::FortressRequest::LoadGameState) — no re-simulation is
    /// required. After seeking backwards, a normal [`advance_frame`](Self::advance_frame)
    /// resumes from `target_frame` (catchup may kick in to return to the live edge).
    /// Forward-seeking to a previously visited frame still held in the ring is also
    /// supported.
    ///
    /// The seekable upper bound is [`current_frame()`](Self::current_frame) `- 1`:
    /// seeking to `target` loads the saved cell labeled `target + 1`, and the cell
    /// labeled `current_frame + 1` is only saved on the *next* advance, so seeking
    /// to the exact current frame returns [`MissingState`](InvalidFrameReason::MissingState).
    ///
    /// # Errors
    ///
    /// - Returns [`InvalidRequestKind::NotSupported`] if rewind was not enabled via
    ///   [`SpectatorConfig::enable_rewind`].
    /// - Returns [`FortressError::InvalidFrameStructured`] with
    ///   [`InvalidFrameReason::MustBeNonNegative`] if `target_frame` is negative.
    /// - Returns [`FortressError::FrameArithmeticOverflow`] if `target_frame + 1`
    ///   cannot be represented.
    /// - Returns [`FortressError::InvalidFrameStructured`] with
    ///   [`InvalidFrameReason::MissingState`] if the requested frame's state has rolled
    ///   out of the ring or was never saved.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::prelude::*;
    /// # use fortress_rollback::Message;
    /// # use std::net::SocketAddr;
    /// # #[derive(Debug)]
    /// # struct TestConfig;
    /// # impl Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// # struct DummySocket;
    /// # impl NonBlockingSocket<SocketAddr> for DummySocket {
    /// #     fn send_to(&mut self, _msg: &Message, _addr: &SocketAddr) {}
    /// #     fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> { Vec::new() }
    /// # }
    /// # use fortress_rollback::SpectatorConfig;
    /// let host: SocketAddr = "127.0.0.1:7000".parse()?;
    /// let config = SpectatorConfig { enable_rewind: true, ..SpectatorConfig::default() };
    /// let mut session = SessionBuilder::<TestConfig>::new()
    ///     .with_num_players(2)?
    ///     .with_spectator_config(config)
    ///     .try_start_spectator_session(host, DummySocket)?;
    /// // Seeking to a frame that was never saved reports MissingState.
    /// assert!(session.seek_to_frame(Frame::new(0)).is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// [`InvalidRequestKind::NotSupported`]: crate::InvalidRequestKind::NotSupported
    /// [`InvalidFrameReason::MustBeNonNegative`]: crate::InvalidFrameReason::MustBeNonNegative
    /// [`InvalidFrameReason::MissingState`]: crate::InvalidFrameReason::MissingState
    /// [`SpectatorConfig::enable_rewind`]: crate::SpectatorConfig::enable_rewind
    #[must_use = "FortressRequests must be processed to seek the game state"]
    pub fn seek_to_frame(&mut self, target_frame: Frame) -> FortressResult<RequestVec<T>> {
        let _violation_scope = self.scoped_violation_observer();
        if !self.enable_rewind {
            return Err(InvalidRequestKind::NotSupported {
                operation: "seek_to_frame",
            }
            .into());
        }

        if !target_frame.is_valid() {
            return Err(FortressError::InvalidFrameStructured {
                frame: target_frame,
                reason: InvalidFrameReason::MustBeNonNegative,
            });
        }

        // The saved-state label we need is `target_frame + 1`: loading the cell
        // labeled `label` restores the user's game to frame `label`, which leaves
        // current_frame == label - 1 == target_frame.
        let label = target_frame.try_add(1)?;

        let idx =
            label
                .buffer_index(self.buffer_size)
                .ok_or(FortressError::InvalidFrameStructured {
                    frame: target_frame,
                    reason: InvalidFrameReason::MissingState,
                })?;
        let cell = self
            .state_buffer
            .get(idx)
            .ok_or(FortressError::InvalidFrameStructured {
                frame: target_frame,
                reason: InvalidFrameReason::MissingState,
            })?
            .clone();

        // The requested state has rolled out of the ring (a newer frame overwrote
        // the slot) or was never saved.
        if cell.frame() != label {
            return Err(FortressError::InvalidFrameStructured {
                frame: target_frame,
                reason: InvalidFrameReason::MissingState,
            });
        }

        let mut requests = RequestVec::<T>::with_capacity(1);
        requests.push(FortressRequest::LoadGameState { cell, frame: label });
        self.current_frame = target_frame;
        Ok(requests)
    }

    /// Receive UDP packages, distribute them to corresponding UDP endpoints, handle all occurring events and send all outgoing UDP packages.
    /// Should be called periodically by your application to give Fortress Rollback a chance to do internal work like packet transmissions.
    pub fn poll_remote_clients(&mut self) {
        let _violation_scope = self.scoped_violation_observer();
        // No host may stage a frame whose ring slot still holds a frame this
        // spectator has not resolved. The ceiling is fixed for the whole poll:
        // commits only raise `last_recv_frame`, so it stays safe (#1147).
        let receive_ceiling = self.host_receive_ceiling();
        for host in &mut self.hosts {
            host.set_input_receive_ceiling(receive_ceiling);
        }
        // Get all udp packets and distribute them to associated endpoints.
        // The endpoints will handle their packets, which will trigger both events and UDP replies.
        // Route each message to the FIRST host that claims to handle it, then stop.
        for (from, msg) in &self.socket.receive_all_messages() {
            let mut known_source = false;
            for host in &mut self.hosts {
                if host.is_handling_message(from) {
                    known_source = true;
                    host.handle_message(msg);
                    break;
                }
            }
            if !known_source {
                self.metrics.record_unknown_source_packet();
                if !self.unknown_source_warned {
                    self.unknown_source_warned = true;
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::NetworkProtocol,
                        "ignoring decoded message from unknown source address {:?}; this may indicate stale traffic, spoofing, or a host NAT rebind. Further warnings are suppressed for this session; see SessionMetrics::unknown_source_packets for the running count",
                        from
                    );
                }
            }
        }

        // Handle all events locally, recording which hosts disconnected this poll.
        // Host events are drained into a per-host temporary first to avoid a
        // borrow conflict between the mutable host poll and event handling that
        // mutates the wider spectator session. Every batch is collected before
        // handling begins so hosts that emit Disconnected later in host order are
        // already excluded from unresolved-frame canonical comparisons.
        //
        let hosts_len = self.hosts.len();

        // alloc-bound: disconnecting host indices are deduplicated on insertion,
        // so this vector is bounded by the number of hosts present at poll start.
        self.disconnecting_hosts.clear();
        if self
            .disconnecting_hosts
            .try_reserve_exact(hosts_len)
            .is_err()
        {
            report_violation_to!(
                &self.violation_observer,
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "spectator: failed to reserve disconnecting host collection for {} hosts",
                hosts_len
            );
            return;
        }

        // alloc-bound: disconnected host indices are deduplicated on insertion,
        // so this retained vector is bounded by the number of hosts present at
        // construction (hosts can only be removed).
        self.disconnected_hosts.clear();
        if self
            .disconnected_hosts
            .try_reserve_exact(hosts_len)
            .is_err()
        {
            report_violation_to!(
                &self.violation_observer,
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "spectator: failed to reserve disconnected host collection for {} hosts",
                hosts_len
            );
            self.disconnecting_hosts.clear();
            return;
        }

        // alloc-bound: one drained event batch is stored per host present at
        // poll start, so this retained collection is bounded by the immutable
        // construction-time host count.
        self.host_event_batches.clear();
        if self
            .host_event_batches
            .try_reserve_exact(hosts_len)
            .is_err()
        {
            report_violation_to!(
                &self.violation_observer,
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "spectator: failed to reserve event batches for {} hosts",
                hosts_len
            );
            self.disconnecting_hosts.clear();
            return;
        }

        for host_index in 0..hosts_len {
            // alloc-bound: this temporary is scoped to one host's drained
            // protocol events for one poll. Growth is fallible, so an
            // unexpectedly large protocol queue reports an internal violation
            // instead of risking allocator abort.
            let mut host_events = Vec::new();
            let addr = {
                let Some(host) = self.hosts.get_mut(host_index) else {
                    continue;
                };
                let addr = host.peer_addr();
                let events = host.poll(&self.host_connect_status);
                // Best-effort single bulk reservation: prefer the (untrusted)
                // upper bound, falling back to the lower bound when the upper is
                // absent. `try_reserve_hint` reserves with saturating arithmetic
                // and silently ignores failure, so it never aborts and never
                // changes behavior; the per-event guard below is the load-bearing
                // panic-free growth path.
                let (lower_bound, upper_bound) = events.size_hint();
                try_reserve_hint(&mut host_events, upper_bound.or(Some(lower_bound)), 1);
                for event in events {
                    // The bulk pre-reservation above covers the common case in a
                    // single allocation; this fallible guard keeps growth
                    // panic-free when the untrusted size_hint under-reported.
                    // reserve-in-loop: guards an under-reporting/absent size_hint.
                    if host_events.try_reserve(1).is_err() {
                        report_violation_to!(
                            &self.violation_observer,
                            ViolationSeverity::Error,
                            ViolationKind::InternalError,
                            "spectator: failed to grow host event collection"
                        );
                        return;
                    }
                    host_events.push(event);
                }
                addr
            };

            self.host_event_batches.push_back(HostEventBatch {
                host_index,
                addr,
                events: host_events,
            });
        }

        self.process_host_event_batches();

        // send out all pending UDP messages
        for host in &mut self.hosts {
            host.send_all_messages(&mut self.socket);
        }
    }

    /// Handles the event batches this poll drained, then removes the hosts
    /// that disconnected during it and commits the frames that are ready.
    fn process_host_event_batches(&mut self) {
        for batch in &self.host_event_batches {
            if !batch
                .events
                .iter()
                .any(|event| matches!(event, Event::Disconnected | Event::Goodbye))
            {
                continue;
            }
            if !self.disconnecting_hosts.contains(&batch.host_index) {
                self.disconnecting_hosts.push(batch.host_index);
            }
        }

        while let Some(batch) = self.host_event_batches.pop_front() {
            // A graceful host disconnects by sending Goodbye *after* its final
            // reliable inputs, but UDP does not preserve datagram order: the
            // Goodbye can be decoded first within the same drained batch. Process
            // every event in this poll before tombstoning the host so a reversed
            // (Goodbye, Input) order still records the final prefix. Hosts are
            // removed after the loop; later-poll stragglers remain out of scope.
            let mut disconnect_observed = false;
            for event in batch.events {
                if self.disconnected_hosts.contains(&batch.host_index) {
                    continue;
                }
                // Collapse duplicate terminal events while still allowing a
                // final input that was decoded after the first one.
                if disconnect_observed && matches!(&event, Event::Disconnected | Event::Goodbye) {
                    continue;
                }
                // A host leaves once per poll: report it once, whether it
                // disconnected, said goodbye, or was dropped for an input it
                // could not stage, and however many of those follow (#1121).
                if self
                    .handle_event(batch.host_index, event, batch.addr.clone())
                    .is_some()
                    && !disconnect_observed
                {
                    disconnect_observed = true;
                    self.enqueue_event(FortressEvent::Disconnected {
                        addr: batch.addr.clone(),
                    });
                }
            }
            if disconnect_observed && !self.disconnected_hosts.contains(&batch.host_index) {
                self.disconnected_hosts.push(batch.host_index);
            }
        }

        // With no host surviving this poll, commit what the leaving hosts
        // staged before they are removed. The batches ran in host order, so a
        // host dropped for an input it could not stage may still have been
        // canonical when an earlier batch's leaving host staged its final
        // frame, which then waited on the dropped host's snapshot (#1121).
        if !self.has_surviving_host() {
            for host_index in 0..self.hosts.len() {
                self.try_commit_ready_frames_with_pending_host(Some(host_index));
            }
        }

        // Remove any hosts that disconnected during this poll. host_index is only
        // used during event handling above (before removal), so removing entries now
        // is safe. The shared `host_connect_status` is not per-host, so removal does
        // not disturb it.
        let mut disconnected_hosts = std::mem::take(&mut self.disconnected_hosts);
        self.remove_disconnected_hosts_from(&mut disconnected_hosts);
        self.disconnected_hosts = disconnected_hosts;
        self.disconnecting_hosts.clear();
        self.try_commit_ready_frames();
    }

    #[cfg(test)]
    fn remove_disconnected_hosts(&mut self, mut disconnected_hosts: Vec<usize>) {
        self.remove_disconnected_hosts_from(&mut disconnected_hosts);
    }

    fn remove_disconnected_hosts_from(&mut self, disconnected_hosts: &mut Vec<usize>) {
        if disconnected_hosts.is_empty() {
            return;
        }

        let hosts_len = self.hosts.len();
        disconnected_hosts.sort_unstable();
        disconnected_hosts.dedup();
        for &host_index in disconnected_hosts.iter() {
            if host_index >= hosts_len {
                report_violation_to!(
                    &self.violation_observer,
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "spectator: disconnected host index {} out of bounds (hosts.len()={})",
                    host_index,
                    hosts_len
                );
            }
        }

        retain_surviving_hosts(&mut self.hosts, disconnected_hosts);
        retain_surviving_hosts(&mut self.host_snapshots, disconnected_hosts);
        // Keep the disconnect-witness table index-parallel with `hosts`: a
        // surviving host's witness rows must follow it to its new index, or a
        // promoted host would inherit the removed host's drop provenance and a
        // stale-connected gossip could wrongly pass the reactivation gate.
        retain_surviving_hosts(&mut self.host_drop_witness, disconnected_hosts);
        // The epoch watermark is likewise per-host and must follow its host to
        // the new index alongside the witness it discriminates.
        retain_surviving_hosts(&mut self.host_status_epoch, disconnected_hosts);
        disconnected_hosts.clear();
    }

    /// Returns the current frame of a session.
    #[must_use]
    pub fn current_frame(&self) -> Frame {
        self.current_frame
    }

    /// Returns the number of players this session was constructed with.
    #[must_use]
    pub fn num_players(&self) -> usize {
        self.num_players
    }

    fn inputs_at_frame(&self, frame_to_grab: Frame) -> Result<InputVec<T::Input>, FortressError> {
        // Validate frame is valid before computing index
        if frame_to_grab.is_null() || frame_to_grab.as_i32() < 0 {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "inputs_at_frame called with invalid frame {:?}",
                frame_to_grab
            );
            return Err(FortressError::InvalidFrameStructured {
                frame: frame_to_grab,
                reason: InvalidFrameReason::NullOrNegative,
            });
        }

        let buffer_index = frame_to_grab.as_i32() as usize % self.buffer_size;
        let player_inputs =
            self.inputs
                .get(buffer_index)
                .ok_or(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::BufferIndexOutOfBounds,
                })?;

        if player_inputs.is_empty() {
            return Err(FortressError::InternalErrorStructured {
                kind: InternalErrorKind::EmptyPlayerInputs,
            });
        }

        let mut saw_stale_slot = false;
        for (player_index, player_input) in player_inputs.iter().enumerate() {
            if player_input.frame > frame_to_grab {
                report_violation_to!(
                    &self.violation_observer,
                    ViolationSeverity::Error,
                    ViolationKind::FrameSync,
                    "spectator: player {} input frame {} is newer than requested frame {}",
                    player_index,
                    player_input.frame,
                    frame_to_grab
                );
                return Err(FortressError::SpectatorTooFarBehind);
            }

            if player_input.frame < frame_to_grab {
                saw_stale_slot = true;
            }
        }

        if saw_stale_slot {
            return Err(FortressError::PredictionThreshold);
        }

        let labels =
            self.labels
                .get(buffer_index)
                .ok_or(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::BufferIndexOutOfBounds,
                })?;
        Ok(player_inputs
            .iter()
            .enumerate()
            .map(|(player_index, player_input)| {
                match labels.get(player_index) {
                    Some(label) if label.frame == frame_to_grab => (label.input, label.status),
                    _ => {
                        // Every commit labels the frame it writes, so an
                        // input without its label means the two rings fell
                        // out of step. Surface it rather than guess a
                        // frozen status.
                        report_violation!(
                            ViolationSeverity::Error,
                            ViolationKind::InternalError,
                            "spectator: player {} has no label for committed frame {}",
                            player_index,
                            frame_to_grab
                        );
                        (player_input.input, InputStatus::Confirmed)
                    },
                }
            })
            .collect())
    }

    /// Returns the input the spectator committed for `player_index` at
    /// `frame`, or `None` if that frame is not in the ring buffer (evicted or
    /// never committed).
    ///
    /// A frozen slot plays the input at its freeze frame (see
    /// [`Self::frame_label`]). The lookup validates the buffered entry's frame
    /// so a ring-buffer slot reused for a later frame is rejected rather than
    /// misread.
    fn committed_input_at(&self, player_index: usize, frame: Frame) -> Option<T::Input> {
        // `buffer_index` already returns `None` for null/negative frames
        // (`Frame::NULL == -1`), so no separate guard is needed.
        let buffer_index = frame.buffer_index(self.buffer_size)?;
        let entry = self.inputs.get(buffer_index)?.get(player_index)?;
        if entry.frame != frame {
            return None;
        }
        Some(entry.input)
    }

    fn snapshot_input(
        &self,
        host_index: usize,
        frame: Frame,
        player_index: usize,
    ) -> Option<PlayerInput<T::Input>> {
        let buffer_index = frame.buffer_index(self.buffer_size)?;
        let snapshot = self
            .host_snapshots
            .get(host_index)?
            .get(buffer_index)?
            .as_ref()?;
        if snapshot.frame != frame {
            return None;
        }
        snapshot.inputs.get(player_index).copied().flatten()
    }

    fn snapshot_is_complete(&self, host_index: usize, frame: Frame) -> bool {
        let Some(buffer_index) = frame.buffer_index(self.buffer_size) else {
            return false;
        };
        self.host_snapshots
            .get(host_index)
            .and_then(|host| host.get(buffer_index))
            .and_then(Option::as_ref)
            .is_some_and(|snapshot| snapshot.frame == frame && snapshot.is_complete())
    }

    /// The newest frame any host may stage this poll: the last frame whose
    /// slot in a host's `buffer_size` staging ring holds a frame at or below
    /// `last_recv_frame`, which is resolved. A host stages without waiting for
    /// the canonical one, so a lower-priority host can run a whole ring ahead
    /// while a silent primary is still canonical. Staging past this ceiling
    /// overwrote frames that host had already acked and would never resend,
    /// and the spectator stalled for good once it was promoted (#1147).
    /// `None` (no limit) only if the frame would overflow `i32`, where no
    /// stream reaches.
    fn host_receive_ceiling(&self) -> Option<Frame> {
        i32::try_from(self.buffer_size)
            .ok()
            .and_then(|buffer_size| self.last_recv_frame.checked_add(buffer_size))
    }

    fn host_is_disconnect_pending(&self, host_index: usize) -> bool {
        self.disconnecting_hosts.contains(&host_index)
    }

    /// Marks `host_index` as leaving this poll because it sent an input this
    /// spectator could not stage; the caller returns it for removal. The input was
    /// acked, so it will not be re-sent, and that frame can never complete
    /// from this host's snapshots: the host stops being canonical at once, so
    /// it does not hold back the other hosts' commits for the rest of the poll
    /// (#1121).
    fn drop_host_for_input(&mut self, host_index: usize) {
        if !self.disconnecting_hosts.contains(&host_index) {
            // alloc-bound: distinct indices below the poll's host count, within
            // the capacity `poll` reserved for every host.
            self.disconnecting_hosts.push(host_index);
        }
    }

    fn has_surviving_host(&self) -> bool {
        (0..self.hosts.len()).any(|host_index| !self.host_is_disconnect_pending(host_index))
    }

    fn latch_spectator_divergence(
        &mut self,
        frame: Frame,
        player: PlayerHandle,
        primary_addr: T::Address,
        conflicting_addr: T::Address,
    ) {
        if self.spectator_divergence.is_some() {
            return;
        }

        report_violation_to!(
            &self.violation_observer,
            ViolationSeverity::Error,
            ViolationKind::FrameSync,
            "spectator: divergent host input for player {} at frame {}; failing closed",
            player,
            frame
        );
        self.enqueue_event(FortressEvent::SpectatorDivergence {
            frame,
            player,
            primary_addr,
            conflicting_addr,
        });
        self.spectator_divergence = Some(SpectatorDivergenceState {
            frame,
            player,
            _marker: std::marker::PhantomData,
        });
    }

    /// Corrects a test queue that is already over `max_event_queue_size`, dropping
    /// the oldest queued routine first, or the oldest durable if none is routine.
    /// Production enqueue retains the incoming event's identity: at capacity it
    /// evicts the oldest queued routine first; otherwise it discards an incoming
    /// routine or replaces the oldest durable with an incoming durable.
    ///
    /// Overflow means the application is draining events slower than they
    /// arrive; the dropped events are lost. This used to happen silently
    /// (defect D9). Every drop is now recorded in [`SessionMetrics`] (total +
    /// per-[`EventKind`](crate::metrics::EventKind)), and one rate-limited
    /// `Warning` violation is reported per overflow episode (the flag is cleared
    /// on each [`events`](Self::events) drain) so the loss is observable via
    /// [`metrics`](Self::metrics) and any registered violation observer without
    /// flooding on a churn burst.
    #[cfg(test)]
    fn trim_event_queue(&mut self) {
        while self.event_queue.len() > self.max_event_queue_size {
            if let Some(dropped) = remove_event_for_overflow(&mut self.event_queue) {
                self.record_event_discard(dropped);
            } else {
                break;
            }
        }
        self.metrics.observe_event_queue_len(self.event_queue.len());
    }

    /// Enqueues within the fallibly reserved hard cap: evict the oldest queued
    /// routine first; otherwise discard an incoming routine or replace the oldest
    /// durable with an incoming durable.
    fn enqueue_event(&mut self, event: FortressEvent<T>) {
        if let Some(dropped) =
            enqueue_event_bounded(&mut self.event_queue, self.max_event_queue_size, event)
        {
            self.record_event_discard(dropped);
        }
        self.metrics.observe_event_queue_len(self.event_queue.len());
    }

    fn record_event_discard(&mut self, dropped: FortressEvent<T>) {
        self.metrics.record_event_discard(dropped.kind());
        if !self.event_discard_warned {
            self.event_discard_warned = true;
            report_violation_to!(
                &self.violation_observer,
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "spectator event queue overflow at capacity: evicting the oldest queued routine \
                 first; otherwise discarding an incoming routine or replacing the oldest durable \
                 with an incoming durable (queue cap {}); \
                 drain events every poll or raise the event-queue size to avoid losing \
                 notifications. See SessionMetrics::events_discarded_total for the running count",
                self.max_event_queue_size
            );
        }
    }

    fn detect_staged_input_disagreement(
        &mut self,
        host_index: usize,
        input: PlayerInput<T::Input>,
        player: PlayerHandle,
        addr: T::Address,
        compare_disconnect_pending: bool,
    ) -> bool {
        let player_index = player.as_usize();
        for other_host_index in 0..self.hosts.len() {
            if other_host_index == host_index {
                continue;
            }
            if self.host_is_disconnect_pending(other_host_index) && !compare_disconnect_pending {
                continue;
            }
            let Some(other_input) =
                self.snapshot_input(other_host_index, input.frame, player_index)
            else {
                continue;
            };
            if input.equal(&other_input, true) {
                continue;
            }

            let Some(other_addr) = self.hosts.get(other_host_index).map(UdpProtocol::peer_addr)
            else {
                continue;
            };
            let (primary_addr, conflicting_addr) = if other_host_index < host_index {
                (other_addr, addr)
            } else {
                (addr, other_addr)
            };
            self.latch_spectator_divergence(input.frame, player, primary_addr, conflicting_addr);
            return true;
        }

        if input.frame <= self.last_recv_frame {
            let Some(buffer_index) = input.frame.buffer_index(self.buffer_size) else {
                return false;
            };
            let Some(Some(canonical_host)) = self.canonical_hosts.get(buffer_index) else {
                return false;
            };
            if canonical_host.frame != input.frame {
                return false;
            }
            let Some(committed_input) = self
                .inputs
                .get(buffer_index)
                .and_then(|frame_inputs| frame_inputs.get(player_index))
                .copied()
            else {
                return false;
            };
            if !committed_input.equal(&input, true) {
                self.latch_spectator_divergence(
                    input.frame,
                    player,
                    canonical_host.addr.clone(),
                    addr,
                );
                return true;
            }
        }

        false
    }

    /// Handles a single protocol event originating from `host_index`.
    ///
    /// Returns `Some(host_index)` if the event was an [`Event::Disconnected`] or
    /// [`Event::Goodbye`], or if this host must be dropped for an input it could
    /// not stage, signalling that this host should be removed from
    /// [`Self::hosts`] after all events for this poll have been processed; the
    /// caller reports it once as [`FortressEvent::Disconnected`]. Returns `None`
    /// otherwise.
    fn handle_event(
        &mut self,
        host_index: usize,
        event: Event<T>,
        addr: T::Address,
    ) -> Option<usize> {
        let mut disconnected_host = None;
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
            // synced with a host, then forward to user. The first host to sync flips
            // the session to Running; subsequent hosts are idempotent.
            Event::Synchronized => {
                self.state = SessionState::Running;
                self.enqueue_event(FortressEvent::Synchronized { addr });
            },
            // disconnect the host; the caller forwards it to the user and
            // removes the host after all events have been handled.
            Event::Disconnected | Event::Goodbye => {
                disconnected_host = Some(host_index);
            },
            // forward sync timeout to user
            Event::SyncTimeout { elapsed_ms } => {
                self.enqueue_event(FortressEvent::SyncTimeout { addr, elapsed_ms });
            },
            Event::Incompatible { reason } => {
                self.enqueue_event(FortressEvent::IncompatibleSession { addr, reason });
            },
            // add the input and all associated information
            Event::Input {
                input,
                player,
                peer_connect_status: Some(peer_connect_status),
            } => {
                if !self.handle_host_input(host_index, input, player, peer_connect_status, addr) {
                    self.drop_host_for_input(host_index);
                    disconnected_host = Some(host_index);
                }
            },
            // Unreachable: the builder enables snapshots on every host endpoint
            // (#899). Without one, this host's gossip can never be merged, and
            // its inputs are already acked, so skipping them would stall the
            // stream silently. Drop the host instead, so the user sees it.
            Event::Input {
                input,
                player,
                peer_connect_status: None,
            } => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "spectator: host {} input for player {} at frame {} carried no connect-status snapshot - dropping the host",
                    host_index,
                    player,
                    input.frame
                );
                self.drop_host_for_input(host_index);
                disconnected_host = Some(host_index);
            },
        }

        disconnected_host
    }
}

/// Removes the entries at `disconnected_hosts` (sorted, deduplicated host
/// indices) from a host-index-parallel table, keeping every surviving entry in
/// its original relative order so the table stays aligned with
/// [`SpectatorSession::hosts`] after the removal re-indexes survivors.
fn retain_surviving_hosts<E>(entries: &mut Vec<E>, disconnected_hosts: &[usize]) {
    let mut host_index = 0;
    entries.retain(|_entry| {
        let should_remove = disconnected_hosts.binary_search(&host_index).is_ok();
        host_index += 1;
        !should_remove
    });
}

/// What one player's committed frame plays: the `(input, status)` pair
/// [`SpectatorSession::inputs_at_frame`] returns. See
/// [`SpectatorSession::labels`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrameLabel<I> {
    /// The frame this label belongs to; [`Frame::NULL`] until first written.
    frame: Frame,
    input: I,
    status: InputStatus,
}

impl<I: Default> FrameLabel<I> {
    fn unwritten() -> Self {
        Self {
            frame: Frame::NULL,
            input: I::default(),
            status: InputStatus::Confirmed,
        }
    }
}

/// Test-only counts of label-ring rewrites. See
/// [`SpectatorSession::relabel_stats`].
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
struct RelabelStats {
    /// Calls to `relabel_current_cycle`.
    current_cycle_passes: usize,
    /// Calls to `relabel_frozen_era`.
    era_passes: usize,
    /// The most frames any one pass visited.
    max_frames_visited: usize,
}

#[cfg(test)]
impl RelabelStats {
    fn new() -> Self {
        Self::default()
    }

    fn current_cycle_pass(&mut self) {
        self.current_cycle_passes += 1;
    }

    fn era_pass(&mut self) {
        self.era_passes += 1;
    }

    fn visit(&mut self, first: i32, last: i32) {
        let span = i64::from(last) - i64::from(first) + 1;
        let span = usize::try_from(span.max(0)).unwrap_or(usize::MAX);
        self.max_frames_visited = self.max_frames_visited.max(span);
    }
}

/// Outside tests the relabel counts are not kept.
#[cfg(not(test))]
#[derive(Clone, Copy, Debug)]
struct RelabelStats;

#[cfg(not(test))]
#[allow(clippy::unused_self)] // no-op stand-ins for the test-only counters
impl RelabelStats {
    #[inline]
    const fn new() -> Self {
        Self
    }

    #[inline]
    fn current_cycle_pass(&self) {}

    #[inline]
    fn era_pass(&self) {}

    #[inline]
    fn visit(&self, _first: i32, _last: i32) {}
}

/// The input at a latched freeze frame. See
/// [`SpectatorSession::latched_frozen_inputs`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrozenInput<I> {
    freeze: Frame,
    input: I,
}

/// The frames a followed reactivation closed: strictly after `freeze` (the
/// slot's latched freeze frame when the follow landed) and strictly before
/// `followed_at` (the frame whose commit followed it). See
/// [`SpectatorSession::frozen_eras`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrozenEra {
    freeze: Frame,
    followed_at: Frame,
}

/// One player's closed frozen eras (see [`SpectatorSession::frozen_eras`]).
#[derive(Debug)]
struct FrozenEras {
    /// Sorted by strictly increasing `followed_at`, and disjoint.
    eras: VecDeque<FrozenEra>,
    /// The `followed_at` of the newest era pruned from the ring, or
    /// [`Frame::NULL`]: every frame below it belongs to a cycle the spectator
    /// can no longer read, so no late report may lower an era below it.
    pruned_follow: Frame,
}

impl Default for FrozenEras {
    fn default() -> Self {
        Self {
            eras: VecDeque::new(),
            pruned_follow: Frame::NULL,
        }
    }
}

impl FrozenEras {
    /// Index of the only era that can hold `frame`: the first one that
    /// follows after it.
    fn index_of(&self, frame: Frame) -> usize {
        self.eras.partition_point(|era| era.followed_at <= frame)
    }

    /// The frame below which every frame belongs to a closed cycle: the
    /// newest follow, kept or pruned.
    fn closed_until(&self) -> Frame {
        self.eras
            .back()
            .map_or(self.pruned_follow, |era| era.followed_at)
    }

    /// The lowest frame a live drop may relabel: just past the latest
    /// closed era's freeze, whose frames at or below it were live in that
    /// cycle. With no era kept (none recorded yet, or a record that failed
    /// after pruning), the newest follow.
    fn current_cycle_floor(&self) -> Frame {
        self.eras.back().map_or(self.pruned_follow, |era| {
            Frame::new(era.freeze.as_i32().saturating_add(1))
        })
    }
}

/// A host's most-recent forwarded drop of a slot, recorded in
/// [`SpectatorSession::host_drop_witness`]: the freeze frame it dropped at and
/// the [`ConnectionStatus::epoch`] generation of that drop. The epoch lets
/// [`SpectatorSession::reactivation_provenance`] discriminate drop cycles a bare
/// freeze frame cannot (an earlier cycle's pre-convergence-high freeze can
/// numerically cover a later cycle's converged freeze).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DropWitness {
    /// Highest freeze `last_frame` reported for this drop cycle.
    freeze: Frame,
    /// The [`ConnectionStatus::epoch`] generation of this drop.
    epoch: u16,
}

/// Whether a host's `disconnected -> connected` report may be followed as a
/// genuine reactivation. Computed per (canonical host, player) by
/// [`SpectatorSession::reactivation_provenance`] from the per-host
/// disconnect-witness table; only the `(disconnected, connected)` arm of
/// [`merge_connection_status`] consults it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReactivationProvenance {
    /// The reporting host's own gossip previously reported this slot
    /// disconnected at (or above) the spectator's latched freeze frame, so its
    /// connected report is a genuine re-open and must be followed.
    Witnessed,
    /// The reporting host never reported this slot disconnected for the
    /// latched drop; its connected report is indistinguishable from a stale
    /// pre-drop view and must not resurrect the latched drop.
    Unwitnessed,
}

/// What [`merge_connection_status`] did to the spectator's persistent slot,
/// reported so the commit path can maintain the disconnect-witness table:
/// a follow must consume every host's witness for the player
/// ([`SpectatorSession::consume_drop_witnesses`]) and an adopt must re-arm the
/// COMMITTING host's witness at the adopted freeze
/// ([`SpectatorSession::witness_adopted_drop`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MergeOutcome {
    /// The `(disconnected, connected)` arm followed a witnessed reactivation.
    FollowedReactivation,
    /// The `(connected, disconnected)` arm latched a fresh drop at the
    /// incoming freeze frame.
    AdoptedDrop,
    /// No state transition: the freeze frame converged down, the connected
    /// `last_frame` advanced, or an unwitnessed connected report was blocked.
    NoTransition,
}

/// Fold a canonical host's per-player connect-status into the spectator's
/// persistent view. This is NOT a pure monotonic latch — it must follow a
/// genuine reactivation so a hot-join spectator does not freeze a slot that the
/// live mesh has brought back. The contract, by `(current, incoming)` state:
///
/// - both disconnected: converge the freeze `last_frame` DOWN to the global
///   minimum. Never raise an already-frozen slot's freeze frame — a later
///   canonical host (redundant hosts failing over under asymmetric loss) must
///   not push the spectator's input-status path back to `Confirmed` for frames
///   the mesh already froze. This is the always-safe part of the fix and the
///   spectator analog of the protocol `on_input` convergence (audit F4,
///   Session 20).
/// - `current` disconnected, `incoming` connected: FOLLOW the reactivation
///   (`*current = incoming`) — but only when `provenance` is `Witnessed`, i.e.
///   the reporting host's own gossip previously reported this slot
///   disconnected for the latched drop. A hot-join host that re-opens a
///   dropped slot transitions its own `local_connect_status` through the drop
///   and gossips both states to spectators (`p2p_session.rs`), so a genuine
///   re-open always comes from a disconnect witness; a stale lagging host that
///   never observed the drop is `Unwitnessed` and must NOT resurrect a
///   permanently-dropped slot's label when it becomes the canonical source
///   (the critic-#1 reactivation residual, closed via per-host provenance —
///   no "usually-right" heuristic). A followed re-open CONSUMES every host's
///   witness for the player ([`SpectatorSession::consume_drop_witnesses`]) so
///   the re-opened cycle's provenance — including a pre-convergence-high view
///   that numerically covers a later drop's converged freeze — cannot
///   authorize re-opening the next drop.
/// - `current` connected, `incoming` disconnected: adopt the drop at the
///   incoming freeze frame.
/// - both connected: advance the `last_frame` via max.
///
/// Returns the [`MergeOutcome`] so the caller can maintain the witness table:
/// after a [`MergeOutcome::FollowedReactivation`] it must consume the witness
/// table for this player ([`SpectatorSession::consume_drop_witnesses`]) so the
/// re-opened drop's provenance cannot leak into the next drop cycle, and after
/// a [`MergeOutcome::AdoptedDrop`] it must re-arm the committing host's
/// witness at the adopted freeze ([`SpectatorSession::witness_adopted_drop`])
/// so a spectator-authored freeze remains re-openable by its own author (see
/// the adopt-arm interaction below).
///
/// Cross-cycle / within-cycle discrimination is by the per-slot
/// [`ConnectionStatus::epoch`] generation the owning host arms on every
/// `connected <-> disconnected` transition (`P2PSession::arm_status_epoch`),
/// tracked per (host, player) as a high-water in
/// [`SpectatorSession::host_status_epoch`] and recorded with each drop in
/// [`DropWitness::epoch`]. The two formerly fail-open corners (Session 31's
/// documented residuals) are CLOSED by it:
///
/// - **Cross-cycle (CLOSED):** a drop-era report from an EARLIER cycle that
///   ARRIVES only after a follow consumed the witnesses can no longer re-arm
///   stale provenance — [`SpectatorSession::witness_host_status_reports`] only
///   records a drop whose epoch is at or after the host's high-water, and
///   a host that forwarded the intervening reactivation has already advanced its
///   high-water past the stale drop's generation, so the re-arm is rejected.
/// - **Within-cycle (CLOSED):** a host's own REORDERED PRE-drop connected
///   snapshot carries the older pre-drop generation, so the
///   incoming-epoch-at-or-after-the-witness clause in
///   [`SpectatorSession::reactivation_provenance`] rejects it (a genuine
///   reactivation strictly postdates the drop that bumped the generation).
///
/// Residual (documented, NARROW): one fail-closed micro-window remains (the safe
/// direction, self-correcting) — a genuine reactivation gossiped only by hosts
/// whose drop-era packets never reached this spectator, or only before the
/// previous follow consumed the witness with no drop-bearing packet after it, is
/// not followed; the spectator keeps the frozen label until the host's next
/// drop-bearing packet re-establishes provenance. (In the legacy uniform-epoch
/// world — peers that never arm the epoch, all reports at generation `0` — the
/// `>=` gate and the not-strictly-below witness test are inert, so the gate
/// reduces exactly to the pre-epoch freeze-only behavior, with the old
/// transient corners; no regression for un-upgraded peers.)
///
/// Adopt-arm interaction (commit-time re-arm): the `(connected, disconnected)`
/// ADOPT arm is unconditional, so a stale STAGED drop snapshot that commits
/// after a follow consumed the witness table re-freezes the just-reactivated
/// slot — a freeze the SPECTATOR authored, leaving the committing host's own
/// witness `None`. The mitigation re-arms the COMMITTING host's witness at the
/// adopted freeze and generation (`witness_adopted_drop`, mirroring the
/// newer-resets / same-max-merges policy) whenever the adopt arm fires: the
/// spectator just made that host's report the latch, and per-host in-order
/// delivery means that host's later connected report postdates this drop in its
/// own stream (carrying a strictly newer generation), so following it merely
/// undoes the spectator's own adopt. The late-arrival path
/// ([`SpectatorSession::converge_latched_drop_status`]) needs no analogous
/// re-arm: it only LOWERS an already-disconnected slot's freeze frame (never
/// adopts from connected), and lowering the latch only widens the set of
/// witnesses that cover it.
fn merge_connection_status(
    current: &mut ConnectionStatus,
    incoming: ConnectionStatus,
    provenance: ReactivationProvenance,
) -> MergeOutcome {
    match (current.disconnected, incoming.disconnected) {
        (true, true) => {
            current.last_frame = std::cmp::min(current.last_frame, incoming.last_frame);
            MergeOutcome::NoTransition
        },
        (true, false) => match provenance {
            ReactivationProvenance::Witnessed => {
                // Follow the genuine reactivation; preserves hot-join re-open
                // (no regression vs the old raw overwrite).
                *current = incoming;
                MergeOutcome::FollowedReactivation
            },
            ReactivationProvenance::Unwitnessed => {
                // Stale-connected gossip from a host that never witnessed the
                // latched drop: keep the frozen label. The mesh froze every
                // frame past `current.last_frame`, so resurrecting here would
                // silently replay unfrozen values for frozen frames.
                MergeOutcome::NoTransition
            },
        },
        (false, true) => {
            current.disconnected = true;
            current.last_frame = incoming.last_frame;
            // Carry the adopting host's drop generation onto the latch. The latch
            // epoch is informational (the reactivation gate reads the per-host
            // witness/incoming epochs, never the latch); this just keeps it
            // faithful to the drop the spectator latched.
            current.epoch = incoming.epoch;
            MergeOutcome::AdoptedDrop
        },
        (false, false) => {
            current.last_frame = std::cmp::max(current.last_frame, incoming.last_frame);
            MergeOutcome::NoTransition
        },
    }
}

impl<T: Config> fmt::Debug for SpectatorSession<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpectatorSession")
            .field("state", &self.state)
            .field("num_players", &self.num_players)
            .field("num_hosts", &self.hosts.len())
            .field("current_frame", &self.current_frame)
            .field("last_recv_frame", &self.last_recv_frame)
            .field("buffer_size", &self.buffer_size)
            .field("max_frames_behind", &self.max_frames_behind)
            .field("catchup_speed", &self.catchup_speed)
            .field("stream_delay", &self.stream_delay)
            .field("enable_rewind", &self.enable_rewind)
            .finish_non_exhaustive()
    }
}

impl<T: Config> Session<T> for SpectatorSession<T> {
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
