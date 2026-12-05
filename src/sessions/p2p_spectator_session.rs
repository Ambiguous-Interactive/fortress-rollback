use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;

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
}

impl<I> HostFrameSnapshot<I>
where
    I: Copy + Clone + PartialEq + Eq,
{
    fn new(
        frame: Frame,
        num_players: usize,
        status: Arc<[ConnectionStatus]>,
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
    inputs: Vec<Vec<PlayerInput<T::Input>>>,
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
    /// `host_status_epoch[host][player]` is the maximum epoch this spectator has
    /// observed in that host's forwarded connect-status stream for the slot
    /// (monotone non-decreasing, advanced by EVERY report — connected or
    /// disconnected). It is the cross-cycle discriminator the consumed witness
    /// table cannot provide: a reordered earlier-cycle drop report arriving after
    /// a follow consumed the witness re-arms it on a pre-epoch gate, but its
    /// epoch is strictly below this high-water (which the reactivation the host
    /// forwarded already advanced), so the re-arm is rejected. Unlike the witness
    /// it is NOT consumed (it is a monotone watermark, not per-cycle provenance).
    /// Index-parallel with [`Self::host_drop_witness`].
    host_status_epoch: Vec<Vec<u16>>,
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
            row.resize(num_players, 0_u16);
            host_status_epoch.push(row);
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
            host_connect_status,
            socket,
            hosts,
            host_snapshots,
            host_drop_witness,
            host_status_epoch,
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
    /// per-session observer. Returns `None` (a no-op — violations fall back to
    /// the default [`TracingObserver`]) when no observer was configured.
    ///
    /// Mirrors the scoping in [`P2PSession`] and [`SyncTestSession`]. Nested
    /// entry points (e.g. `advance_frame` calling `poll_remote_clients`) push
    /// the same observer twice and pop in LIFO order, which is harmless. Sites
    /// that already hold the observer in hand use `report_violation_to!` and
    /// route directly regardless of this scope.
    ///
    /// [`TracingObserver`]: crate::telemetry::TracingObserver
    /// [`P2PSession`]: crate::P2PSession
    /// [`SyncTestSession`]: crate::SyncTestSession
    #[inline]
    #[must_use]
    fn scoped_violation_observer(&self) -> Option<crate::telemetry::ScopedObserverGuard> {
        self.violation_observer
            .as_ref()
            .map(|observer| crate::telemetry::push_violation_observer(Arc::clone(observer)))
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
                if let Some(_host_index) =
                    self.handle_event(batch.host_index, event, batch.addr.clone())
                {
                    disconnect_observed = true;
                }
            }
            if disconnect_observed && !self.disconnected_hosts.contains(&batch.host_index) {
                self.disconnected_hosts.push(batch.host_index);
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

        // send out all pending UDP messages
        for host in &mut self.hosts {
            host.send_all_messages(&mut self.socket);
        }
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

        let host_connect_status_len = self.host_connect_status.len();
        Ok(player_inputs
            .iter()
            .enumerate()
            .map(|(player_index, player_input)| {
                if let Some(status) = self.host_connect_status.get(player_index) {
                    if status.disconnected && status.last_frame < frame_to_grab {
                        // Frozen-slot value convergence (audit finding F9).
                        //
                        // The host's player-side stream surfaces a dropped peer's
                        // input at the AGREED FREEZE FRAME `F` (=
                        // `status.last_frame`), NOT the value it happened to have
                        // forwarded for `frame_to_grab`: `synchronized_inputs` /
                        // `confirmed_inputs` both return `last_confirmed_input()`,
                        // the queue value re-rolled to `F` by `set_frozen_value_at`
                        // every time 3rd-peer gossip mines `F` down (sync_layer
                        // mod.rs frozen-slot bypass). The spectator stream, however,
                        // is append-only: the host forwards each frame exactly once
                        // (`next_spectator_frame` is monotonic) and never re-sends a
                        // frame whose dropped-slot value a later gossip lowered. So
                        // if the host had directly detected the drop and frozen
                        // "high" — forwarding `frame_to_grab`'s pre-convergence
                        // value before the lower gossip arrived — the spectator's
                        // committed buffer value for `frame_to_grab` is stale and
                        // would silently diverge from the mesh.
                        //
                        // Fix: surface the value the spectator committed at `F`
                        // itself (when that slot was still Confirmed), mirroring the
                        // host's frozen-value semantics. `host_connect_status`
                        // converges `F` DOWN via `merge_connection_status` (S22), so
                        // this self-corrects as gossip lowers `F` — no host re-send
                        // path needed. If the buffered value at `F` is unavailable
                        // (evicted from the ring, or `F` predates this spectator's
                        // history), fall back to the forwarded value: that is the
                        // same `F`-evicted residual the host tolerates, and it
                        // preserves the prior behaviour for the common case where
                        // `F` equals the last forwarded frame.
                        let frozen = self
                            .frozen_input_at(player_index, status.last_frame)
                            .unwrap_or(player_input.input);
                        (frozen, InputStatus::Disconnected)
                    } else {
                        (player_input.input, InputStatus::Confirmed)
                    }
                } else {
                    // `host_connect_status` is sized by construction to
                    // cover every host player; reaching this branch means
                    // the spectator's snapshot of the host's connect-status
                    // table is shorter than the host's player list. Surface
                    // the mismatch rather than silently treating the input
                    // as Confirmed.
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::InternalError,
                        "spectator: host_connect_status missing for player_index {} (host_connect_status.len()={})",
                        player_index,
                        host_connect_status_len
                    );
                    (player_input.input, InputStatus::Confirmed)
                }
            })
            .collect())
    }

    /// Returns the dropped slot's committed input value at the agreed freeze frame
    /// `freeze_frame` (= `host_connect_status[player_index].last_frame`), or `None`
    /// if that frame is not in the ring buffer (evicted or never committed).
    ///
    /// This is the spectator analog of the host's frozen-slot bypass (the dropped
    /// peer's input at the agreed freeze frame `F`). See the call site in
    /// [`Self::inputs_at_frame`] for the F9 convergence rationale. The lookup
    /// validates the buffered entry's frame so a ring-buffer slot reused for a
    /// later frame is rejected rather than misread.
    fn frozen_input_at(&self, player_index: usize, freeze_frame: Frame) -> Option<T::Input> {
        // `buffer_index` already returns `None` for null/negative frames
        // (`Frame::NULL == -1`), so no separate guard is needed.
        let buffer_index = freeze_frame.buffer_index(self.buffer_size)?;
        let entry = self.inputs.get(buffer_index)?.get(player_index)?;
        if entry.frame != freeze_frame {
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

    fn host_is_disconnect_pending(&self, host_index: usize) -> bool {
        self.disconnecting_hosts.contains(&host_index)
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

    /// Returns the dropped-slot freeze frame (`ConnectionStatus.last_frame`) that
    /// `host_index` reported for `player_index` in its staged snapshot at `frame`,
    /// or `None` if there is no matching snapshot or the host does not report that
    /// slot as disconnected there.
    fn snapshot_freeze_frame(
        &self,
        host_index: usize,
        frame: Frame,
        player_index: usize,
    ) -> Option<Frame> {
        let buffer_index = frame.buffer_index(self.buffer_size)?;
        let snapshot = self
            .host_snapshots
            .get(host_index)?
            .get(buffer_index)?
            .as_ref()?;
        if snapshot.frame != frame {
            return None;
        }
        let status = snapshot.status.get(player_index)?;
        if !status.disconnected {
            return None;
        }
        Some(status.last_frame)
    }

    /// Folds a dropped slot's freeze frame down to the global minimum reported by
    /// ANY connected host with a staged snapshot at `frame`, returning the
    /// converged status.
    ///
    /// This is the spectator analog of the mesh's asymmetric-loss convergence
    /// (c25fc1f): under packet loss two hosts can freeze the same dropped peer at
    /// DIFFERENT frames. The spectator replays a dropped slot from `self.inputs[F]`
    /// where `F` is the adopted freeze frame, so it must adopt the GLOBAL-MIN `F`
    /// across all hosts — that is the only frame every survivor confirmed the same
    /// value for. The existing [`merge_connection_status`] converges DOWN only when
    /// the host reporting the lower `F` becomes the canonical committer; if a host
    /// with the higher `F` is permanently canonical (e.g. always host index 0),
    /// the lower-`F` host's value is never folded in and the spectator replays a
    /// frozen value from the non-overlapping region that no other host vouched for.
    /// Pre-folding the canonical status against every connected host's staged
    /// freeze frame closes that gap regardless of canonical-host selection.
    fn converged_drop_status(
        &self,
        canonical_host_index: usize,
        frame: Frame,
        player_index: usize,
        canonical_status: ConnectionStatus,
    ) -> ConnectionStatus {
        if !canonical_status.disconnected {
            return canonical_status;
        }
        let mut converged = canonical_status;
        for other_host_index in 0..self.hosts.len() {
            if other_host_index == canonical_host_index {
                continue;
            }
            if self.host_is_disconnect_pending(other_host_index) {
                continue;
            }
            if let Some(other_freeze_frame) =
                self.snapshot_freeze_frame(other_host_index, frame, player_index)
            {
                converged.last_frame = std::cmp::min(converged.last_frame, other_freeze_frame);
            }
        }
        converged
    }

    /// Folds `host_index`'s raw forwarded connect-status report into the per-host
    /// epoch watermark ([`Self::host_status_epoch`]) and disconnect-witness table
    /// ([`Self::host_drop_witness`]).
    ///
    /// For every slot: advance the host's epoch high-water by the report's
    /// [`ConnectionStatus::epoch`] (monotone max, ALL reports — connected or
    /// disconnected). Then, for a slot the host reports **disconnected** whose
    /// epoch is NOT strictly below that high-water (i.e. it is the current cycle,
    /// not a reordered earlier one), record/refresh the witness: a strictly newer
    /// epoch resets it to the new drop cycle; the same epoch max-merges the freeze
    /// (retransmits / pre-convergence-high views). A drop report at a strictly
    /// older epoch is a reordered earlier-cycle packet and is ignored — closing
    /// the cross-cycle stale-re-arm fail-open that a freeze-only witness could not
    /// discriminate.
    fn witness_host_status_reports(
        &mut self,
        host_index: usize,
        status_snapshot: &[ConnectionStatus],
    ) {
        let (Some(witness_row), Some(epoch_row)) = (
            self.host_drop_witness.get_mut(host_index),
            self.host_status_epoch.get_mut(host_index),
        ) else {
            return;
        };
        for (player_index, status) in status_snapshot.iter().enumerate() {
            let Some(seen) = epoch_row.get_mut(player_index) else {
                continue;
            };
            // A report whose epoch is strictly below the high-water is a
            // reordered earlier-cycle packet.
            let is_stale = status.epoch < *seen;
            *seen = (*seen).max(status.epoch);
            if !status.disconnected || is_stale {
                continue;
            }
            let Some(slot) = witness_row.get_mut(player_index) else {
                continue;
            };
            *slot = Some(match *slot {
                // Strictly newer cycle: reset to this drop.
                Some(witness) if status.epoch > witness.epoch => DropWitness {
                    freeze: status.last_frame,
                    epoch: status.epoch,
                },
                // Same cycle: max-merge the freeze.
                Some(witness) if status.epoch == witness.epoch => DropWitness {
                    freeze: witness.freeze.max(status.last_frame),
                    epoch: witness.epoch,
                },
                // Older than the witness — unreachable given `!is_stale`
                // (high-water >= witness epoch), but never regress the witness.
                Some(witness) => witness,
                None => DropWitness {
                    freeze: status.last_frame,
                    epoch: status.epoch,
                },
            });
        }
    }

    /// Classifies whether a `disconnected -> connected` report from
    /// `host_index` for `player_index` may be followed as a genuine
    /// reactivation.
    ///
    /// `Witnessed` iff the spectator's slot is currently latched disconnected,
    /// AND `host_index`'s own gossip has reported that slot disconnected at a
    /// freeze frame `>=` the latched freeze (since the last followed reactivation
    /// consumed the witness for this player — [`Self::consume_drop_witnesses`]),
    /// AND the `incoming_epoch` of the connected report being merged is `>=` that
    /// witnessed drop's [`ConnectionStatus::epoch`].
    ///
    /// The freeze comparison accepts every genuine current-drop witness once the
    /// latch has converged at or below that host's view (the host reported the
    /// drop at its own possibly-higher view; the latch converges DOWN). The
    /// EPOCH comparison is what discriminates drop CYCLES, which the freeze
    /// cannot: an earlier cycle's pre-convergence-high freeze can numerically
    /// cover a later drop's converged (global-min) freeze (a rejoin re-bases
    /// `last_frame` to `activation_frame - 1`). A genuine reactivation bumps the
    /// generation strictly past the drop it re-opens, so its connected report
    /// carries `epoch > witnessed.epoch`; a reordered PRE-drop connected snapshot
    /// carries the older pre-drop epoch (`< witnessed.epoch`) and is rejected
    /// (the within-cycle fail-open). Paired with the witness's own stale-drop
    /// rejection in [`Self::witness_host_status_reports`], a reordered earlier
    /// drop can no longer re-arm consumed provenance either (the cross-cycle
    /// fail-open). `>=` (not `>`) is deliberate: in the legacy uniform-epoch
    /// world every report shares epoch `0`, so the comparison is inert and the
    /// gate reduces to the freeze-only behavior — no regression for peers that
    /// do not arm the epoch.
    ///
    /// One transient micro-window still fails closed (the safe direction,
    /// self-correcting): a genuine witness whose own freeze sits BELOW a
    /// still-unconverged latch — possible only when all its drop-era arrivals
    /// are retransmits masked by first-writer staging — is blocked until its next
    /// fresh drop-bearing packet converges the latch down. When the slot is not
    /// latched disconnected the returned value is inert (only the
    /// `(disconnected, connected)` merge arm consults it).
    fn reactivation_provenance(
        &self,
        host_index: usize,
        player_index: usize,
        incoming_epoch: u16,
    ) -> ReactivationProvenance {
        let witness = self
            .host_drop_witness
            .get(host_index)
            .and_then(|row| row.get(player_index))
            .copied()
            .flatten();
        let Some(witness) = witness else {
            return ReactivationProvenance::Unwitnessed;
        };
        match self.host_connect_status.get(player_index) {
            Some(current)
                if current.disconnected
                    && witness.freeze >= current.last_frame
                    && incoming_epoch >= witness.epoch =>
            {
                ReactivationProvenance::Witnessed
            },
            Some(_) | None => ReactivationProvenance::Unwitnessed,
        }
    }

    /// Consumes every host's disconnect witness for `player_index` after a
    /// reactivation FOLLOW: provenance for the drop that was just re-opened
    /// must not survive into the next drop cycle, because a host's own
    /// (possibly pre-convergence-high) view of THIS drop can numerically cover
    /// the NEXT drop's converged freeze and would otherwise authorize
    /// resurrecting it. A live host that witnesses the next drop
    /// re-establishes its witness on its next drop-bearing packet (gossip
    /// rides every packet); a host whose drop reports all arrived before the
    /// follow fails closed at the frozen label, the safe direction — except
    /// when the spectator itself authors the next freeze by committing that
    /// host's stale staged drop snapshot, in which case the commit re-arms the
    /// committing host ([`Self::witness_adopted_drop`]) so the freeze stays
    /// re-openable.
    fn consume_drop_witnesses(&mut self, player_index: usize) {
        for witness in &mut self.host_drop_witness {
            if let Some(slot) = witness.get_mut(player_index) {
                *slot = None;
            }
        }
    }

    /// Re-arms the COMMITTING host's disconnect witness at the adopted freeze
    /// frame and generation (mirroring [`Self::witness_host_status_reports`]'s
    /// newer-resets / same-max-merges policy) when the `(connected,
    /// disconnected)` ADOPT arm of [`merge_connection_status`] fires at commit
    /// time.
    ///
    /// Needed because witnessing is otherwise arrival-time only
    /// ([`Self::handle_host_input`]) while adoption happens at COMMIT time: a
    /// followed reactivation can consume the witness table between the two, so
    /// a stale STAGED drop snapshot that then commits would re-freeze the slot
    /// with the committing host's witness left `None` — a spectator-authored
    /// freeze that the host's own later connected gossip could never re-open
    /// (permanent freeze). Re-arming the committing host at the freeze it just
    /// latched keeps the spectator's adopt self-consistent: per-host in-order
    /// delivery guarantees that host's later connected report postdates this
    /// drop in its own stream, so following it merely undoes the spectator's
    /// own adopt. See the adopt-arm interaction notes on
    /// [`merge_connection_status`] for the analyzed soundness cost.
    fn witness_adopted_drop(
        &mut self,
        host_index: usize,
        player_index: usize,
        freeze: Frame,
        epoch: u16,
    ) {
        if let Some(slot) = self
            .host_drop_witness
            .get_mut(host_index)
            .and_then(|witness| witness.get_mut(player_index))
        {
            *slot = Some(match *slot {
                Some(witness) if epoch > witness.epoch => DropWitness { freeze, epoch },
                Some(witness) if epoch == witness.epoch => DropWitness {
                    freeze: witness.freeze.max(freeze),
                    epoch: witness.epoch,
                },
                Some(witness) => witness,
                None => DropWitness { freeze, epoch },
            });
        }
    }

    fn try_commit_ready_frames(&mut self) {
        self.try_commit_ready_frames_with_pending_host(None);
    }

    fn try_commit_ready_frames_with_pending_host(
        &mut self,
        pending_host_to_include: Option<usize>,
    ) {
        loop {
            if self.spectator_divergence.is_some() {
                return;
            }

            let Some(next_frame) = self.last_recv_frame.checked_add(1) else {
                return;
            };
            let canonical_host_index = (0..self.hosts.len())
                .find(|&index| !self.host_is_disconnect_pending(index))
                .or(pending_host_to_include);
            let Some(canonical_host_index) = canonical_host_index else {
                return;
            };
            if !self.snapshot_is_complete(canonical_host_index, next_frame) {
                return;
            }

            if self.detect_snapshot_disagreement(
                canonical_host_index,
                next_frame,
                !self.has_surviving_host(),
            ) {
                return;
            }

            self.commit_canonical_snapshot(canonical_host_index, next_frame);
        }
    }

    fn detect_snapshot_disagreement(
        &mut self,
        canonical_host_index: usize,
        frame: Frame,
        compare_disconnect_pending: bool,
    ) -> bool {
        let primary_addr = match self.hosts.get(canonical_host_index) {
            Some(host) => host.peer_addr(),
            None => return false,
        };

        for host_index in 0..self.hosts.len() {
            if host_index == canonical_host_index {
                continue;
            }
            if self.host_is_disconnect_pending(host_index) && !compare_disconnect_pending {
                continue;
            }
            let conflicting_addr = match self.hosts.get(host_index) {
                Some(host) => host.peer_addr(),
                None => continue,
            };

            for player_index in 0..self.num_players {
                let Some(primary_input) =
                    self.snapshot_input(canonical_host_index, frame, player_index)
                else {
                    continue;
                };
                let Some(conflicting_input) = self.snapshot_input(host_index, frame, player_index)
                else {
                    continue;
                };
                if !primary_input.equal(&conflicting_input, true) {
                    self.latch_spectator_divergence(
                        frame,
                        PlayerHandle::new(player_index),
                        primary_addr,
                        conflicting_addr,
                    );
                    return true;
                }
            }
        }

        false
    }

    fn commit_canonical_snapshot(&mut self, host_index: usize, frame: Frame) {
        let Some(buffer_index) = frame.buffer_index(self.buffer_size) else {
            return;
        };

        for player_index in 0..self.num_players {
            let Some(input) = self.snapshot_input(host_index, frame, player_index) else {
                return;
            };
            if let Some(slot) = self
                .inputs
                .get_mut(buffer_index)
                .and_then(|frame_inputs| frame_inputs.get_mut(player_index))
            {
                *slot = input;
            } else {
                report_violation_to!(
                    &self.violation_observer,
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "spectator: canonical input slot missing for player {} at frame {}",
                    player_index,
                    frame
                );
                return;
            }
        }

        for player_index in 0..self.num_players {
            // Re-borrow per player so `converged_drop_status` (which borrows
            // `&self.host_snapshots`/`&self.hosts`) does not conflict with the
            // mutable `host_connect_status` borrow below.
            let Some(canonical_status) = self
                .host_snapshots
                .get(host_index)
                .and_then(|host| host.get(buffer_index))
                .and_then(Option::as_ref)
                .and_then(|snapshot| snapshot.status.get(player_index).copied())
            else {
                report_violation_to!(
                    &self.violation_observer,
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "spectator: canonical status missing for player {} at frame {}",
                    player_index,
                    frame
                );
                return;
            };
            // Converge a dropped slot's freeze frame DOWN to the global minimum
            // across every connected host with a staged snapshot at this frame —
            // not just the canonical host. Without this, a host that permanently
            // holds the canonical role while reporting a HIGHER freeze frame makes
            // the spectator replay `self.inputs[F_high]`, a frozen value from the
            // non-overlapping region that the lower-`F` host never vouched for
            // (the c25fc1f asymmetric-loss desync, spectator-side).
            let status =
                self.converged_drop_status(host_index, frame, player_index, canonical_status);
            let provenance = self.reactivation_provenance(host_index, player_index, status.epoch);
            let outcome = self.host_connect_status.get_mut(player_index).map_or(
                MergeOutcome::NoTransition,
                |slot| {
                    // Reactivation-safe merge rather than raw overwrite: the canonical
                    // host can oscillate across frames (redundant hosts failing over
                    // under asymmetric loss), so a later canonical host that reports a
                    // dropped slot disconnected at a HIGHER last_frame would otherwise
                    // raise this spectator's already-frozen freeze frame and push the
                    // input-status path back to `Confirmed` for frames the mesh already
                    // froze. The merge converges a dropped slot's freeze `last_frame`
                    // DOWN to the mesh global-min and never raises it — the spectator
                    // analog of the protocol `on_input` convergence (audit F4,
                    // Session 20). It still FOLLOWS a genuine disconnected->connected
                    // reactivation (so hot-join re-opens are tracked), but only from a
                    // canonical host whose own gossip has witnessed the latched drop
                    // (`reactivation_provenance`): a stale lagging host that never
                    // observed the drop and becomes canonical can no longer resurrect
                    // a permanently-dropped slot's label (the critic-#1 reactivation
                    // residual). A fresh drop is still adopted. The only consumer of
                    // `host_connect_status` that this affects is the `inputs_at_frame`
                    // input-status path: the spectator never fills `pending_output`
                    // for these host endpoints, so `host.poll` reads the slice but
                    // never transmits it.
                    merge_connection_status(slot, status, provenance)
                },
            );
            match outcome {
                MergeOutcome::FollowedReactivation => {
                    // A follow consumes every host's witness for this player:
                    // the re-opened drop's provenance (possibly a
                    // pre-convergence-high view) must not be allowed to
                    // authorize re-opening the NEXT drop, whose converged
                    // freeze it can numerically cover.
                    self.consume_drop_witnesses(player_index);
                },
                MergeOutcome::AdoptedDrop => {
                    // An adopt re-arms the COMMITTING host's witness at the
                    // adopted freeze: the spectator just made this host's
                    // report the latch, so the host's own later connected
                    // report (which postdates the drop in its in-order stream)
                    // must stay able to undo the spectator's own adopt — even
                    // when a follow consumed the arrival-time witness between
                    // staging and commit (`witness_adopted_drop`).
                    self.witness_adopted_drop(
                        host_index,
                        player_index,
                        status.last_frame,
                        status.epoch,
                    );
                },
                MergeOutcome::NoTransition => {},
            }
        }

        if let Some(host) = self.hosts.get_mut(host_index) {
            host.update_local_frame_advantage(frame);
            if let Some(slot) = self.canonical_hosts.get_mut(buffer_index) {
                *slot = Some(CanonicalFrameHost {
                    frame,
                    addr: host.peer_addr(),
                });
            }
        }

        self.last_recv_frame = frame;
    }

    fn handle_host_input<S>(
        &mut self,
        host_index: usize,
        input: PlayerInput<T::Input>,
        player: PlayerHandle,
        status_snapshot: S,
        addr: T::Address,
    ) where
        S: Into<Arc<[ConnectionStatus]>>,
    {
        let status_snapshot = status_snapshot.into();
        // Validate frame before using as index - negative frames would wrap around
        if input.frame.is_null() || input.frame.as_i32() < 0 {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::FrameSync,
                "Received input with invalid frame {:?} for player {} - ignoring",
                input.frame,
                player
            );
            return;
        }

        // Validate player handle is in bounds
        if player.as_usize() >= self.num_players {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "Received input for player {} but only {} players configured - ignoring",
                player,
                self.num_players
            );
            return;
        }

        // Record this host's own gossip into the per-host disconnect-witness
        // table BEFORE staging: every connect-status observation from a host
        // flows through this single chokepoint (staged snapshots are derived
        // from `status_snapshot`), so the table sees each host's stream
        // regardless of which host is canonical, of arrival order, and of the
        // first-writer-wins staged-snapshot policy below (which would mask a
        // retransmitted frame's newer status).
        self.witness_host_status_reports(host_index, &status_snapshot);

        let Some(frame_index) = input.frame.buffer_index(self.buffer_size) else {
            return;
        };

        let mut same_host_conflict = false;
        {
            let Some(host_ring) = self.host_snapshots.get_mut(host_index) else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::InternalError,
                    "Received input from unknown host index {} - ignoring",
                    host_index
                );
                return;
            };
            let Some(slot) = host_ring.get_mut(frame_index) else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::InternalError,
                    "Failed to stage input at frame {} - frame index {} out of bounds",
                    input.frame,
                    frame_index
                );
                return;
            };
            if !matches!(slot, Some(snapshot) if snapshot.frame == input.frame) {
                let Ok(snapshot) =
                    HostFrameSnapshot::new(input.frame, self.num_players, status_snapshot)
                else {
                    return;
                };
                *slot = Some(snapshot);
            }

            let Some(snapshot) = slot.as_mut() else {
                return;
            };
            let Some(player_slot) = snapshot.inputs.get_mut(player.as_usize()) else {
                return;
            };
            if let Some(existing_input) = player_slot {
                same_host_conflict = !existing_input.equal(&input, true);
            } else {
                *player_slot = Some(input);
            }
        }

        if same_host_conflict {
            self.latch_spectator_divergence(input.frame, player, addr.clone(), addr);
            return;
        }

        let host_disconnect_pending = self.host_is_disconnect_pending(host_index);
        let compare_disconnect_pending = host_disconnect_pending && !self.has_surviving_host();
        if (!host_disconnect_pending || compare_disconnect_pending)
            && self.detect_staged_input_disagreement(
                host_index,
                input,
                player,
                addr,
                compare_disconnect_pending,
            )
        {
            return;
        }

        // Late-arrival convergence: if this host's dropped-slot freeze frame is
        // LOWER than the freeze frame the spectator already latched (e.g. the
        // higher-`F` host raced ahead and committed first), converge DOWN so the
        // dropped slot replays the global-min frozen value. Commit-time
        // `converged_drop_status` only sees hosts already staged when the frame
        // commits; this closes the non-overlapping ordering where the lower-`F`
        // host arrives after the commit (the c25fc1f asymmetric-loss desync).
        if !host_disconnect_pending {
            self.converge_latched_drop_status(host_index, input.frame);
        }

        if input.frame > self.last_recv_frame {
            self.try_commit_ready_frames_with_pending_host(
                host_disconnect_pending.then_some(host_index),
            );
        }
    }

    /// Converges the spectator's latched per-player freeze frame DOWN to a
    /// connected host's lower reported freeze frame for an already-observed frame.
    ///
    /// Mirrors [`Self::converged_drop_status`] for the late-arrival ordering: a
    /// host whose dropped-slot freeze frame is lower than the latched
    /// `host_connect_status` value lowers it (never raises), so the dropped slot
    /// replays the global-min frozen value regardless of canonical-host selection
    /// or arrival order. Only lowers an already-disconnected slot; it never
    /// reactivates, re-drops, or raises a freeze frame.
    fn converge_latched_drop_status(&mut self, host_index: usize, frame: Frame) {
        for player_index in 0..self.num_players {
            let Some(host_freeze_frame) =
                self.snapshot_freeze_frame(host_index, frame, player_index)
            else {
                continue;
            };
            if let Some(slot) = self.host_connect_status.get_mut(player_index) {
                if slot.disconnected && host_freeze_frame < slot.last_frame {
                    slot.last_frame = host_freeze_frame;
                }
            }
        }
    }

    /// Handles a single protocol event originating from `host_index`.
    ///
    /// Returns `Some(host_index)` if the event was an [`Event::Disconnected`],
    /// signalling that this host should be removed from [`Self::hosts`] after all
    /// events for this poll have been processed. Returns `None` otherwise.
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
            // disconnect the host, then forward to user. The host is removed by the
            // caller after all events have been handled.
            Event::Disconnected | Event::Goodbye => {
                disconnected_host = Some(host_index);
                self.enqueue_event(FortressEvent::Disconnected { addr });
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
                peer_connect_status,
            } => {
                self.handle_host_input(host_index, input, player, peer_connect_status, addr);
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
///   records a drop whose epoch is NOT strictly below the host's high-water, and
///   a host that forwarded the intervening reactivation has already advanced its
///   high-water past the stale drop's generation, so the re-arm is rejected.
/// - **Within-cycle (CLOSED):** a host's own REORDERED PRE-drop connected
///   snapshot carries the older pre-drop generation, so the
///   `incoming_epoch >= witness.epoch` clause in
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
