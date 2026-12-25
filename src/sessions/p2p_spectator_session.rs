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

/// Frames advanced per call when not catching up.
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

/// Whether connection-status epoch `a` is newer than `b` in serial-number order (RFC 1982): the
/// forward distance from `b` to `a` is in `1..0x8000`. Unlike `>`, this holds across the `u16` wrap
/// (#1119), because the epochs one host reports stay close together. At a distance of exactly
/// `0x8000` neither is newer.
fn epoch_newer(a: u16, b: u16) -> bool {
    let distance = a.wrapping_sub(b);
    distance != 0 && distance < 0x8000
}

/// Whether connection-status epoch `a` is `b` or newer ([`epoch_newer`]). False for an epoch
/// exactly half the space away, so a gate refuses it rather than guess (#1119).
fn epoch_at_or_after(a: u16, b: u16) -> bool {
    a == b || epoch_newer(a, b)
}

/// The slots of one host report whose [`ConnectionStatus::epoch`] was not at or after
/// ([`epoch_at_or_after`]) what that host had already reported
/// ([`SpectatorSession::host_status_epoch`]). Such a freeze belongs to an earlier drop cycle and
/// must not lower a later one's (#1101). A bitset that holds 64 slots inline and stays empty unless
/// a slot is stale.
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
            // alloc-bound: one word per 64 slots, reserved just above, so this cannot allocate.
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

/// Whether a [`StaleSlots`] may grow. A unit test can refuse growth to reach the path of a failed
/// allocation, which drops the host (#1123). One function serves both builds, so no compiled-out
/// variant leaves mutants only the other could catch.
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

/// Receives the confirmed inputs of a running match from one or more hosts and plays them, without
/// contributing input.
///
/// Implements [`Session`]. [`add_local_input`](Session::add_local_input) and
/// [`local_player_handle_required`](Session::local_player_handle_required) always return
/// [`InvalidRequestKind::NotSupported`].
pub struct SpectatorSession<T>
where
    T: Config,
{
    state: SessionState,
    num_players: usize,
    buffer_size: usize,
    /// The canonical host's forwarded input per committed frame and player, indexed by
    /// `frame.buffer_index(buffer_size)`. Playback reads [`Self::labels`]; this supplies the value
    /// a frozen slot repeats.
    inputs: Vec<Vec<PlayerInput<T::Input>>>,
    /// What each committed frame plays, per player (#1039). Parallel to [`Self::inputs`], and
    /// tagged with its frame so a reused ring slot is never misread.
    ///
    /// A frame is labelled when it commits, from [`Self::host_connect_status`] at that point. Later
    /// changes relabel only the frames they affect, so a frame plays the same however many follows
    /// land before playback or a seek reaches it:
    ///
    /// - adopting a drop at `F`, or lowering the latched freeze to `F`, relabels the current
    ///   cycle's frames above `F` (`relabel_current_cycle`);
    /// - lowering a closed era's freeze relabels that era's frames (`converge_frozen_era`);
    /// - following a reactivation relabels nothing.
    labels: Vec<Vec<FrameLabel<T::Input>>>,
    /// Per player, the input at the latched freeze frame, so frames committed after that frame
    /// leaves the ring still play the frozen value (#1039). `None` while the slot is live, while
    /// the freeze frame has not committed yet (a host's status runs ahead of its frames), or if the
    /// freeze frame was not in the ring when it was latched.
    latched_frozen_inputs: Vec<Option<FrozenInput<T::Input>>>,
    host_connect_status: Vec<ConnectionStatus>,
    socket: Box<dyn NonBlockingSocket<T::Address>>,
    /// In priority order. The canonical source of unresolved frames is
    /// [`Self::first_surviving_host`]. A host that disconnects is removed.
    hosts: Vec<UdpProtocol<T>>,
    host_snapshots: Vec<Vec<Option<HostFrameSnapshot<T::Input>>>>,
    /// Per host and player, that host's own latest report of the slot as dropped, or `None` if it
    /// has not reported a drop in the current cycle.
    ///
    /// This gates following a reactivation ([`Self::reactivation_provenance`]): a host that really
    /// reopened a slot reported it dropped first, while a lagging host that never saw the drop did
    /// not. Reports update it on arrival ([`Self::witness_host_status_reports`]), adopting a drop
    /// re-arms the committing host's entry ([`Self::witness_adopted_drop`]), and a follow clears
    /// the player's entries for all hosts ([`Self::consume_drop_witnesses`]). See
    /// [`merge_connection_status`].
    ///
    /// Index-parallel with [`Self::hosts`], as are [`Self::host_snapshots`] and
    /// [`Self::host_status_epoch`].
    host_drop_witness: Vec<Vec<Option<DropWitness>>>,
    /// Per host and player, the newest [`ConnectionStatus::epoch`] seen in that host's reports
    /// ([`epoch_newer`]), or `None` before the first one. An older report is stale and is ignored,
    /// so it cannot restore a witness that a follow cleared. A follow does not reset this.
    host_status_epoch: Vec<Vec<Option<u16>>>,
    /// Per player, the closed drop cycles that a late report may still correct, oldest first. An
    /// era covers the frames strictly between a freeze frame and the frame whose commit followed
    /// the reactivation (#1033). [`Self::labels`] already says what those frames play.
    ///
    /// A late report that lowers a closed cycle's freeze lowers its era and relabels the era's
    /// frames (`converge_frozen_era`), never the current cycle's, and never below the follow before
    /// it. Follows commit at strictly increasing frames, and each follow prunes the eras that have
    /// left the input ring, so at most `buffer_size` eras per player are kept.
    ///
    /// A status never names the frame a slot reopened at, so hosts send each frame, and every
    /// re-send of it, under the status that held for it (#1097). A follow therefore lands at the
    /// first live frame the spectator commits.
    frozen_eras: Vec<FrozenEras>,
    canonical_hosts: Vec<Option<CanonicalFrameHost<T::Address>>>,
    event_queue: VecDeque<FortressEvent<T>>,
    current_frame: Frame,
    last_recv_frame: Frame,
    max_frames_behind: usize,
    catchup_speed: usize,
    /// Frames that playback is held back from the live edge.
    stream_delay: usize,
    enable_rewind: bool,
    /// Saved game states, indexed like [`Self::inputs`]. Empty unless [`Self::enable_rewind`] is
    /// set.
    state_buffer: Vec<GameStateCell<T::State>>,
    violation_observer: Option<Arc<dyn ViolationObserver>>,
    max_event_queue_size: usize,
    metrics: SessionMetrics,
    /// Whether an overflow was already warned about since the last
    /// [`events`](SpectatorSession::events) drain.
    event_discard_warned: bool,
    /// Whether an unknown source address was already warned about.
    unknown_source_warned: bool,
    spectator_divergence: Option<SpectatorDivergenceState<T::Address>>,
    /// Hosts that leave during the current poll. Cross-host comparisons skip them while another
    /// synchronized host remains, so a failover cannot latch a divergence against a host that is gone.
    disconnecting_hosts: Vec<usize>,
    /// Hosts whose events this poll has handled and that must be removed. Reserved at construction
    /// for every host, so polling does not allocate for it.
    disconnected_hosts: Vec<usize>,
    /// Each host's events, staged so that all leaving hosts are known before any event is handled.
    /// Reserved at construction for every host.
    host_event_batches: VecDeque<HostEventBatch<T>>,
    /// How often, and how widely, labels were rewritten. Zero-sized outside tests.
    relabel_stats: RelabelStats,
}

impl<T: Config> SpectatorSession<T> {
    /// Creates a session; called by [`SessionBuilder`](crate::SessionBuilder). See [`Self::hosts`]
    /// for the order of `hosts`.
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
        let mut host_connect_status = Vec::new();
        host_connect_status
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("spectator.host_connect_status", num_players))?;
        for _ in 0..num_players {
            host_connect_status.push(ConnectionStatus::default());
        }

        // Never 0, which would panic as a modulus.
        let actual_buffer_size = buffer_size.max(1);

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
            // alloc-bound: `num_players` entries, reserved exactly above.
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
            // Allocates nothing until a follow.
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

    /// Returns the number of hosts still connected or connecting. It starts at the number of
    /// addresses given to the builder and drops by one each time a host leaves, down to `0`.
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
    ///     .start_spectator_session_multi(&[host_a, host_b], DummySocket)?;
    /// assert_eq!(session.num_hosts(), 2);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    #[must_use = "the host count should be inspected"]
    pub fn num_hosts(&self) -> usize {
        self.hosts.len()
    }

    /// Returns `true` if this spectator records state for [`Self::seek_to_frame`], as set by
    /// [`SpectatorConfig::enable_rewind`].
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
    ///     .start_spectator_session(host, DummySocket)?;
    /// assert!(session.is_rewind_enabled());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// [`SpectatorConfig::enable_rewind`]: crate::SpectatorConfig::enable_rewind
    #[must_use = "the rewind setting should be inspected"]
    pub fn is_rewind_enabled(&self) -> bool {
        self.enable_rewind
    }

    /// Returns the stream delay in frames, as set by [`SpectatorConfig::stream_delay`].
    ///
    /// While a host remains, playback never passes the newest received frame minus this delay.
    /// After the last host leaves, the held-back frames play too.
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
    ///     .start_spectator_session(host, DummySocket)?;
    /// assert_eq!(session.stream_delay(), 6);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// [`SpectatorConfig::stream_delay`]: crate::SpectatorConfig::stream_delay
    #[must_use = "the stream delay should be inspected"]
    pub fn stream_delay(&self) -> usize {
        self.stream_delay
    }

    /// The newest frame playback may reach: the live edge minus [`Self::stream_delay`], or
    /// [`Frame::NULL`] if that is negative. Once every host has left there is nothing to hold back
    /// from, so it is the live edge itself.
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

    /// Returns the current [`SessionState`].
    #[must_use]
    pub fn current_state(&self) -> SessionState {
        self.state
    }

    /// Returns how many frames playback is behind the newest frame received from the hosts.
    #[must_use]
    pub fn frames_behind_host(&self) -> usize {
        let _violation_scope = self.scoped_violation_observer();
        // Not expected in normal operation.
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

    /// Returns network statistics for the first remaining host, in priority order. After that host
    /// leaves, they describe the next one.
    ///
    /// # Errors
    /// Returns [`NotSynchronized`](FortressError::NotSynchronized) if no host remains, or if the
    /// session started connecting to the first one less than one second ago.
    #[must_use = "network stats should be inspected or logged"]
    pub fn network_stats(&self) -> Result<NetworkStats, FortressError> {
        self.hosts
            .first()
            .ok_or(FortressError::NotSynchronized)?
            .network_stats()
    }

    /// Always fails, because a spectator has no local player.
    ///
    /// # Errors
    /// Always returns [`InvalidRequestKind::NotSupported`].
    #[must_use = "returns the local player handle which should be used"]
    pub fn local_player_handle_required(&self) -> FortressResult<PlayerHandle> {
        Err(InvalidRequestKind::NotSupported {
            operation: "local_player_handle_required",
        }
        .into())
    }

    /// Always fails, because a spectator contributes no input.
    ///
    /// # Errors
    /// Always returns [`InvalidRequestKind::NotSupported`].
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

    /// Returns all events since the last call. If the queue filled up in between, some were
    /// discarded; see
    /// [`SessionBuilder::with_event_queue_size`](crate::SessionBuilder::with_event_queue_size).
    #[must_use = "events should be handled to react to session state changes"]
    pub fn events(&mut self) -> EventDrain<'_, T> {
        // Re-arms the overflow warning.
        self.event_discard_warned = false;
        EventDrain::from_drain(self.event_queue.drain(..))
    }

    /// Returns a copy of this session's cumulative [`SessionMetrics`].
    ///
    /// Counters and high-water marks only grow; gauges move both ways. A non-zero
    /// [`events_discarded_total`](SessionMetrics::events_discarded_total) means events were lost
    /// because [`events`](Self::events) is drained too slowly.
    /// [`unknown_source_packets`](SessionMetrics::unknown_source_packets) counts messages ignored
    /// because they came from no current host. Counters for events a spectator never emits stay at
    /// zero.
    pub fn metrics(&self) -> SessionMetrics {
        let mut metrics = self.metrics;
        metrics.socket = self.socket.socket_metrics();
        metrics
    }

    /// Returns the [`PeerMetrics`] of the host at `host_index`, or `None` if the index is out of
    /// range. See [`P2PSession::peer_metrics`](crate::P2PSession::peer_metrics) for the fields. The
    /// counters are valid from the start, before the host has synchronized.
    ///
    /// Indices run below [`num_hosts()`](Self::num_hosts), in priority order. When a host leaves,
    /// the ones after it move down, so an index then reports another host's totals. Compute rates
    /// only while `num_hosts()` is unchanged.
    #[must_use = "peer metrics should be inspected or logged"]
    pub fn peer_metrics(&self, host_index: usize) -> Option<PeerMetrics> {
        self.hosts.get(host_index).map(UdpProtocol::peer_metrics)
    }

    /// Returns the violation observer, if one was configured.
    #[must_use]
    pub fn violation_observer(&self) -> Option<&Arc<dyn ViolationObserver>> {
        self.violation_observer.as_ref()
    }

    /// Holds, for the length of a public call, the session's violation observer as the thread's
    /// current one and the thread's clock lease, so the call shares one protocol-clock reading
    /// (#1036). Nested entry points may open it again.
    #[inline]
    fn scoped_violation_observer(&self) -> crate::clock_lease::CallScope {
        crate::clock_lease::CallScope::open(
            self.violation_observer
                .as_ref()
                .map(|observer| crate::telemetry::push_violation_observer(Arc::clone(observer))),
            self.hosts.first().and_then(UdpProtocol::clock),
        )
    }

    /// The number of requests to reserve for one [`advance_frame`](Self::advance_frame) call.
    /// Bounded by `buffer_size` because `catchup_speed` has no limit and no batch can be longer: if
    /// the stream ran further ahead, the next frame was overwritten and the advance fails.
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

    /// How many frames one [`advance_frame`](Self::advance_frame) call tries to play when `frame` is
    /// the last one played.
    fn frames_to_advance_from(&self, frame: Frame) -> usize {
        // Measured from the viewable edge, so a stream delay does not cause constant catch-up.
        let behind = Self::positive_frame_distance(self.viewable_frame(), frame).unwrap_or(0);
        if behind <= self.max_frames_behind {
            NORMAL_SPEED
        } else if self.hosts.is_empty() {
            // With no host left, drain the buffered frames even if catch-up is disabled.
            self.catchup_speed.max(1)
        } else {
            self.catchup_speed
        }
    }

    /// Advances playback and returns the requests to fulfill, in order. Skipping or reordering them
    /// corrupts the game state.
    ///
    /// It advances one frame, or
    /// [`SpectatorConfig::catchup_speed`](crate::SpectatorConfig::catchup_speed) frames when
    /// playback is more than `max_frames_behind` behind the newest frame that `stream_delay` allows.
    /// With a speed of `0`, the result is empty while playback is that far behind, except that after
    /// the last host leaves each call still plays one buffered frame. With rewind enabled, a
    /// `SaveGameState` precedes each `AdvanceFrame`.
    ///
    /// # Errors
    /// - Returns [`NotSynchronized`](FortressError::NotSynchronized) until a host has synchronized.
    /// - Returns [`PredictionThreshold`](FortressError::PredictionThreshold) while the next frame
    ///   has not arrived, or is held back by the stream delay.
    /// - Returns [`SpectatorTooFarBehind`](FortressError::SpectatorTooFarBehind) if newer inputs
    ///   have overwritten the next frame.
    /// - Returns [`SpectatorDivergence`](FortressError::SpectatorDivergence), on every later call
    ///   too, once hosts sent different inputs for the same player and frame.
    /// - Returns [`SpectatorStreamEnded`](FortressError::SpectatorStreamEnded) once every host has
    ///   left and the buffered frames are played. Hosts do not reconnect, so no new frame can
    ///   arrive; [`seek_to_frame`](Self::seek_to_frame) can still replay buffered ones.
    #[must_use = "FortressRequests must be processed to advance the game state"]
    pub fn advance_frame(&mut self) -> FortressResult<RequestVec<T>> {
        let _violation_scope = self.scoped_violation_observer();
        if let Some(err) = self.spectator_divergence_error() {
            return Err(err);
        }

        self.poll_remote_clients();

        if let Some(err) = self.spectator_divergence_error() {
            return Err(err);
        }

        // A host can say goodbye before the session sees `Synchronized`. With no host left nothing
        // can synchronize, so report the end instead of `NotSynchronized` forever. A running
        // session still drains its buffered frames below.
        if self.hosts.is_empty() && self.state != SessionState::Running {
            return Err(FortressError::SpectatorStreamEnded {
                frame: self.current_frame.try_add(1)?,
            });
        }

        if self.state != SessionState::Running {
            return Err(FortressError::NotSynchronized);
        }

        let viewable = self.viewable_frame();

        let frames_to_advance = self.frames_to_advance_from(self.current_frame);

        // Reserve fallibly: a very large `catchup_speed` must not abort the process.
        let capacity =
            Self::advance_capacity(frames_to_advance, self.buffer_size, self.enable_rewind);
        let mut requests = RequestVec::<T>::new();
        requests
            .try_reserve(capacity)
            .map_err(|_err| allocation_failed("spectator.advance.requests", capacity))?;

        for _ in 0..frames_to_advance {
            let frame_to_grab = self.current_frame.try_add(1)?;

            if frame_to_grab > viewable {
                break;
            }

            match self.inputs_at_frame(frame_to_grab) {
                Ok(synced_inputs) => {
                    // `current_frame` is the last simulated frame, so the game is now at the start
                    // of `frame_to_grab`. Save it under that label before the advance: a cell
                    // labelled `F` holds the state at the start of frame `F`.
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

                    self.current_frame = frame_to_grab;
                },
                // Return the frames gathered so far.
                Err(FortressError::PredictionThreshold) => break,
                Err(other) => return Err(other),
            }
        }

        // Checked before the empty result below: with `catchup_speed == 0` no advance was
        // attempted, and a drained session would return `Ok` with no requests forever.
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

    /// The rewind cell to save `frame` into. A clone shares its storage with
    /// [`Self::state_buffer`].
    fn save_cell_for(&self, frame: Frame) -> Option<GameStateCell<T::State>> {
        let idx = frame.buffer_index(self.buffer_size)?;
        self.state_buffer.get(idx).cloned()
    }

    /// Moves playback to `target_frame`, backwards or forwards. Once the returned
    /// [`LoadGameState`](crate::FortressRequest::LoadGameState) request is handled, the game state
    /// includes every frame up to and including `target_frame`, and
    /// [`advance_frame`](Self::advance_frame) continues from there.
    ///
    /// The target must be an earlier frame than the newest one played, because the state after a
    /// frame is saved only when the next one is played. It must also still be in the buffer of
    /// [`SpectatorConfig::buffer_size`](crate::SpectatorConfig::buffer_size) states.
    ///
    /// The inputs of the next frame must still be buffered too. They are counted from the newest
    /// received frame, so with a [`SpectatorConfig::stream_delay`](crate::SpectatorConfig::stream_delay)
    /// or a playback that lags, the oldest saved states cannot be played on. Each input that arrives
    /// can overwrite an old one, so after a seek to the oldest playable frame the next
    /// `advance_frame` can still return [`FortressError::SpectatorTooFarBehind`]; seek to a later one.
    ///
    /// A seek that returns an error changes nothing.
    ///
    /// # Errors
    ///
    /// - Returns [`InvalidRequestKind::NotSupported`] if [`SpectatorConfig::enable_rewind`] is off.
    /// - Returns [`FortressError::SpectatorDivergence`] once hosts sent different inputs, because
    ///   no frame can play then.
    /// - Returns [`FortressError::InvalidFrameStructured`] with
    ///   [`InvalidFrameReason::MustBeNonNegative`] if `target_frame` is negative, or with
    ///   [`InvalidFrameReason::MissingState`] if its state was never saved, or if its state or the
    ///   inputs of the next frame have left the buffer.
    /// - Returns [`FortressError::SpectatorTooFarBehind`] if
    ///   [`SpectatorConfig::catchup_speed`](crate::SpectatorConfig::catchup_speed) is `0` and
    ///   playback would stand still at `target_frame`: it is more than `max_frames_behind` behind
    ///   the newest frame that `stream_delay` allows, and a host is still connected.
    /// - Returns [`FortressError::FrameArithmeticOverflow`] if `target_frame` is the largest frame.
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
    ///     .start_spectator_session(host, DummySocket)?;
    /// // Seeking to a frame that was never saved reports MissingState.
    /// assert!(session.seek_to_frame(Frame::new(0)).is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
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

        if let Some(err) = self.spectator_divergence_error() {
            return Err(err);
        }

        if !target_frame.is_valid() {
            return Err(FortressError::InvalidFrameStructured {
                frame: target_frame,
                reason: InvalidFrameReason::MustBeNonNegative,
            });
        }

        // The state after `target_frame` is the one at the start of the next frame.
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

        // The inputs that `advance_frame` plays next. They leave their ring earlier than the state
        // when playback is behind the newest input (#1202).
        let next_is_buffered = self
            .inputs
            .get(idx)
            .is_some_and(|slots| slots.iter().all(|input| input.frame == label));

        // Overwritten by a newer frame, or never saved.
        if cell.frame() != label || !next_is_buffered {
            return Err(FortressError::InvalidFrameStructured {
                frame: target_frame,
                reason: InvalidFrameReason::MissingState,
            });
        }

        // With `catchup_speed == 0`, playback would stand still there.
        if self.frames_to_advance_from(target_frame) == 0 {
            return Err(FortressError::SpectatorTooFarBehind);
        }

        let mut requests = RequestVec::<T>::with_capacity(1);
        requests.push(FortressRequest::LoadGameState { cell, frame: label });
        self.current_frame = target_frame;
        Ok(requests)
    }

    /// Receives and handles network messages, updates the host list, and sends pending messages.
    /// Call it regularly, also between [`advance_frame`](Self::advance_frame) calls, which poll
    /// too.
    pub fn poll_remote_clients(&mut self) {
        let _violation_scope = self.scoped_violation_observer();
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

        // Collect every host's events before handling any, so hosts that leave this poll are
        // already excluded from comparisons.
        let hosts_len = self.hosts.len();

        // alloc-bound: distinct host indices, at most the hosts present at poll start.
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

        // alloc-bound: distinct host indices, at most the hosts present at construction.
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

        // alloc-bound: one batch per host present at poll start.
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
            // alloc-bound: one host's events from one poll. Growth is fallible, so a very large
            // protocol queue reports a violation instead of aborting.
            let mut host_events = Vec::new();
            let addr = {
                let Some(host) = self.hosts.get_mut(host_index) else {
                    continue;
                };
                let addr = host.peer_addr();
                let events = host.poll(&self.host_connect_status);
                // One best-effort bulk reservation. It ignores failure; the check in the loop below
                // is what keeps growth from aborting.
                let (lower_bound, upper_bound) = events.size_hint();
                try_reserve_hint(&mut host_events, upper_bound.or(Some(lower_bound)), 1);
                for event in events {
                    // reserve-in-loop: covers a `size_hint` that was too low.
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

        for host in &mut self.hosts {
            host.send_all_messages(&mut self.socket);
        }
    }

    /// Handles the events this poll drained, removes the hosts that left, and commits the frames
    /// that are ready.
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
            // UDP can deliver a host's Goodbye before its final inputs, so handle its whole batch
            // before removing it.
            let mut disconnect_observed = false;
            for event in batch.events {
                if self.disconnected_hosts.contains(&batch.host_index) {
                    continue;
                }
                if disconnect_observed && matches!(&event, Event::Disconnected | Event::Goodbye) {
                    continue;
                }
                // Report a leaving host once, whatever the reason and however many terminal events
                // follow (#1121).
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

        // With no host left, commit what the leaving hosts staged. A host dropped for an input it
        // could not stage may still have been canonical when an earlier batch staged its final
        // frame, which then waited on the dropped host's snapshot (#1121).
        if !self.has_surviving_host() {
            for host_index in 0..self.hosts.len() {
                self.try_commit_ready_frames_with_pending_host(Some(host_index));
            }
        }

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
        // These tables must stay index-parallel with `hosts`, or a promoted host would inherit the
        // removed host's drop reports and could wrongly pass the reactivation gate.
        retain_surviving_hosts(&mut self.host_drop_witness, disconnected_hosts);
        retain_surviving_hosts(&mut self.host_status_epoch, disconnected_hosts);
        disconnected_hosts.clear();
    }

    /// Returns the playback position, or [`Frame::NULL`] before the first frame.
    ///
    /// [`advance_frame`](Self::advance_frame) and [`seek_to_frame`](Self::seek_to_frame) move it
    /// when they return, before your game handles their requests.
    #[must_use]
    pub fn current_frame(&self) -> Frame {
        self.current_frame
    }

    /// Returns the number of players in the watched match.
    #[must_use]
    pub fn num_players(&self) -> usize {
        self.num_players
    }

    fn inputs_at_frame(&self, frame_to_grab: Frame) -> Result<InputVec<T::Input>, FortressError> {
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
                        // Every commit labels the frame it writes, so the two rings are out of
                        // step.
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

    /// The forwarded input committed for `player_index` at `frame`, or `None` if it is not in the
    /// ring. A frozen slot may play another value; see [`Self::frame_label`].
    fn committed_input_at(&self, player_index: usize, frame: Frame) -> Option<T::Input> {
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

    fn host_is_disconnect_pending(&self, host_index: usize) -> bool {
        self.disconnecting_hosts.contains(&host_index)
    }

    /// Marks `host_index` as leaving this poll because it sent an input that could not be staged.
    /// The input was already acked and will not be re-sent, so that frame can never complete from
    /// this host. Marking it now stops it from holding back the other hosts' commits (#1121). The
    /// caller returns it for removal.
    fn drop_host_for_input(&mut self, host_index: usize) {
        if !self.disconnecting_hosts.contains(&host_index) {
            // alloc-bound: distinct host indices, within the capacity reserved for every host.
            self.disconnecting_hosts.push(host_index);
        }
    }

    /// The host that unresolved frames come from: the first synchronized one that is not leaving.
    ///
    /// A host that has not synchronized has sent nothing, so it must not hold back the others
    /// (#1201), and it does not count as a survivor of the ones that leave. If no host in the list is
    /// synchronized, the first that is not leaving counts.
    fn first_surviving_host(&self) -> Option<usize> {
        let any_synchronized = self.hosts.iter().any(UdpProtocol::is_synchronized);
        self.hosts.iter().enumerate().position(|(index, host)| {
            !self.host_is_disconnect_pending(index) && (host.is_synchronized() || !any_synchronized)
        })
    }

    fn has_surviving_host(&self) -> bool {
        self.first_surviving_host().is_some()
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

    /// Trims a queue that a test overfilled, with the eviction order of [`Self::enqueue_event`].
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

    /// Enqueues within the reserved cap; see [`enqueue_event_bounded`] for what is evicted. A
    /// discard is counted in the metrics and warned about once per [`events`](Self::events) drain.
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

    /// Handles one protocol event from `host_index`. Returns `Some(host_index)` if the host must be
    /// removed once this poll's events are handled: it disconnected, said goodbye, or sent an input
    /// that could not be staged. The caller reports it as [`FortressEvent::Disconnected`].
    fn handle_event(
        &mut self,
        host_index: usize,
        event: Event<T>,
        addr: T::Address,
    ) -> Option<usize> {
        let mut disconnected_host = None;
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
            // The first host to synchronize starts the session; for later ones this changes
            // nothing.
            Event::Synchronized => {
                self.state = SessionState::Running;
                self.enqueue_event(FortressEvent::Synchronized { addr });
            },
            Event::Disconnected | Event::Goodbye => {
                disconnected_host = Some(host_index);
            },
            Event::SyncTimeout { elapsed_ms } => {
                self.enqueue_event(FortressEvent::SyncTimeout { addr, elapsed_ms });
            },
            Event::Incompatible { reason } => {
                self.enqueue_event(FortressEvent::IncompatibleSession { addr, reason });
            },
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
            // Unreachable: the builder enables snapshots on every host endpoint (#899). Without one
            // the host's gossip cannot be merged, and the input is already acked, so skipping it
            // would stall the stream silently. Drop the host instead, which the user sees.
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

/// Removes the entries at `disconnected_hosts` (sorted, deduplicated) from a table that is
/// index-parallel with [`SpectatorSession::hosts`], keeping the order of the rest.
fn retain_surviving_hosts<E>(entries: &mut Vec<E>, disconnected_hosts: &[usize]) {
    let mut host_index = 0;
    entries.retain(|_entry| {
        let should_remove = disconnected_hosts.binary_search(&host_index).is_ok();
        host_index += 1;
        !should_remove
    });
}

/// What one player plays at one committed frame. See [`SpectatorSession::labels`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrameLabel<I> {
    /// [`Frame::NULL`] until first written.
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

/// See [`SpectatorSession::relabel_stats`].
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

/// See [`SpectatorSession::latched_frozen_inputs`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrozenInput<I> {
    freeze: Frame,
    input: I,
}

/// The frames strictly after `freeze` (the latched freeze when the follow landed) and strictly
/// before `followed_at` (the frame whose commit followed the reactivation). See
/// [`SpectatorSession::frozen_eras`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrozenEra {
    freeze: Frame,
    followed_at: Frame,
}

/// One player's closed eras. See [`SpectatorSession::frozen_eras`].
#[derive(Debug)]
struct FrozenEras {
    /// Sorted by strictly increasing `followed_at`, and disjoint.
    eras: VecDeque<FrozenEra>,
    /// The `followed_at` of the newest pruned era, or [`Frame::NULL`]. Frames below it have left
    /// the input ring, so no late report may lower an era below it.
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
    /// Index of the only era that can hold `frame`: the first with a later follow.
    fn index_of(&self, frame: Frame) -> usize {
        self.eras.partition_point(|era| era.followed_at <= frame)
    }

    /// The newest follow, kept or pruned. Every frame below it belongs to a closed cycle.
    fn closed_until(&self) -> Frame {
        self.eras
            .back()
            .map_or(self.pruned_follow, |era| era.followed_at)
    }

    /// The lowest frame a live drop may relabel: just past the latest closed era's freeze, because
    /// frames up to that freeze were live. With no era kept, the newest follow.
    fn current_cycle_floor(&self) -> Frame {
        self.eras.back().map_or(self.pruned_follow, |era| {
            Frame::new(era.freeze.as_i32().saturating_add(1))
        })
    }
}

/// A host's report of a dropped slot, kept in [`SpectatorSession::host_drop_witness`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DropWitness {
    /// Highest freeze frame reported for this drop cycle.
    freeze: Frame,
    /// Tells drop cycles apart, which the freeze cannot: an earlier cycle's high freeze can cover a
    /// later cycle's converged one.
    epoch: u16,
}

/// Whether a host's report that a dropped slot is connected again may be followed. Decided by
/// [`SpectatorSession::reactivation_provenance`]; only [`merge_connection_status`] uses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReactivationProvenance {
    /// The host itself reported this drop, at or above the latched freeze frame, so it reopened the
    /// slot.
    Witnessed,
    /// The host did not, so its report may be a stale view from before the drop.
    Unwitnessed,
}

/// What [`merge_connection_status`] did, so the commit can maintain
/// [`SpectatorSession::host_drop_witness`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MergeOutcome {
    /// A witnessed reactivation was followed. The caller must clear every host's witness for the
    /// player ([`SpectatorSession::consume_drop_witnesses`]).
    FollowedReactivation,
    /// A connected slot was latched as dropped. The caller must re-arm the committing host's
    /// witness ([`SpectatorSession::witness_adopted_drop`]).
    AdoptedDrop,
    /// Neither: a `last_frame` moved, or an unwitnessed connected report was ignored.
    NoTransition,
}

/// Folds the canonical host's status for one player into the spectator's latched one. By `(current,
/// incoming)`:
///
/// - Both disconnected: lower the freeze frame to the smaller one, never raise it. Another host may
///   become canonical with a higher freeze, and must not turn frames the mesh froze back to
///   `Confirmed`.
/// - `current` disconnected, `incoming` connected: follow the reactivation, but only if
///   `provenance` is `Witnessed`. A host that reopens a slot has reported it dropped first. A
///   lagging host that never saw the drop has not, and must not revive the slot when it becomes
///   canonical.
/// - `current` connected, `incoming` disconnected: adopt the drop.
/// - Both connected: raise `last_frame`.
///
/// **Telling drop cycles apart.** A host arms a new [`ConnectionStatus::epoch`] on every transition
/// (`P2PSession::arm_status_epoch`). That blocks two false reactivations:
///
/// - An earlier cycle's drop report that arrives after a follow cleared the witnesses is older than
///   the host's [`SpectatorSession::host_status_epoch`], so it cannot arm a witness again.
/// - A host's own connected report from before the drop is older than the witnessed drop, so
///   [`SpectatorSession::reactivation_provenance`] refuses it.
///
/// **Why a follow clears the witnesses.** A host's high view of the reopened drop can cover the
/// next drop's converged freeze, and would allow reviving that one too.
///
/// **Why an adopt re-arms one.** A drop snapshot staged before a follow can commit after it, and
/// freezes the slot again although the follow cleared the host's witness. Without a new one that
/// host could never reopen the slot. Its later connected report follows the drop in its own stream,
/// so following it only undoes this adopt. [`SpectatorSession::converge_latched_drop_status`] needs
/// no such step: it only lowers a freeze, which more witnesses then cover.
///
/// **Remaining gap, on the safe side.** A real reactivation is not followed if no canonical host
/// has a witness for it, because its drop reports never arrived or all arrived before the previous
/// follow, or because an earlier host became canonical when it synchronized after the player was
/// back (#1201). The slot then stays frozen until such a host reports a drop again.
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
                *current = incoming;
                MergeOutcome::FollowedReactivation
            },
            ReactivationProvenance::Unwitnessed => {
                // The mesh froze every frame past `current.last_frame`; reviving the slot here
                // would play unfrozen values for them.
                MergeOutcome::NoTransition
            },
        },
        (false, true) => {
            current.disconnected = true;
            current.last_frame = incoming.last_frame;
            // Informational: the reactivation gate reads only the per-host epochs.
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
