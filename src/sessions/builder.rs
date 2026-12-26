use std::collections::BTreeMap;
use std::sync::Arc;

use web_time::Duration;

use crate::{
    error::{allocation_failed, InvalidRequestKind},
    network::protocol::UdpProtocol,
    replay::Replay,
    sessions::player_registry::PlayerRegistry,
    sessions::replay_session::ReplaySession,
    telemetry::{SessionTelemetry, ViolationObserver},
    time_sync::TimeSyncConfig,
    Config, DesyncDetection, FortressError, FortressResult, NonBlockingSocket, P2PSession,
    PlayerHandle, PlayerType, SpectatorSession, SyncTestSession,
};

pub use crate::sessions::config::{
    DisconnectBehavior, InputQueueConfig, ProtocolConfig, SaveMode, SpectatorConfig, SyncConfig,
};

const DEFAULT_PLAYERS: usize = 2;
/// Checksums are compared once per second at 60 fps, so a desync shows up early. GGRS defaults to
/// `Off`.
const DEFAULT_DETECTION_MODE: DesyncDetection = DesyncDetection::On { interval: 60 };

const DEFAULT_INPUT_DELAY: usize = 0;
/// `DEFAULT_DISCONNECT_TIMEOUT` in `docs/specs/formal-spec.md`.
const DEFAULT_DISCONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const DEFAULT_DISCONNECT_NOTIFY_START: Duration = Duration::from_millis(500);
/// `DEFAULT_FPS` in `docs/specs/formal-spec.md`.
const DEFAULT_FPS: usize = 60;
/// `DEFAULT_MAX_PREDICTION` in `docs/specs/formal-spec.md` (INV-2 bounds the rollback depth) and
/// `MAX_PREDICTION` in `tests/verification/z3.rs`. `specs/tla/Rollback.tla` checks smaller windows.
const DEFAULT_MAX_PREDICTION_FRAMES: usize = 8;
const DEFAULT_CHECK_DISTANCE: usize = 2;
/// Default event queue size; see [`SessionBuilder::with_event_queue_size`].
pub(crate) const DEFAULT_EVENT_QUEUE_SIZE: usize = 100;
/// Most records one endpoint's handshake trace may reserve. Leaves room for retries, duplicates and
/// the timeout, and keeps the allocation small.
#[cfg(feature = "trace-validation")]
const MAX_HANDSHAKE_TRACE_EVENTS: usize = 64;

/// Configures and starts every kind of session.
#[must_use = "SessionBuilder must be consumed by calling a start_*_session method"]
pub struct SessionBuilder<T>
where
    T: Config,
{
    num_players: usize,
    local_players: usize,
    max_prediction: usize,
    fps: usize,
    save_mode: SaveMode,
    desync_detection: DesyncDetection,
    disconnect_timeout: Duration,
    disconnect_notify_start: Duration,
    player_reg: PlayerRegistry<T>,
    input_delay: usize,
    check_dist: usize,
    violation_observer: Option<Arc<dyn ViolationObserver>>,
    sync_config: SyncConfig,
    protocol_config: ProtocolConfig,
    spectator_config: SpectatorConfig,
    time_sync_config: TimeSyncConfig,
    input_queue_config: InputQueueConfig,
    event_queue_size: usize,
    recording: bool,
    telemetry: Option<Arc<dyn SessionTelemetry>>,
    disconnect_behavior: DisconnectBehavior,
    #[cfg(feature = "trace-validation")]
    handshake_trace_capacity: Option<usize>,
    #[cfg(feature = "trace-validation")]
    coordinated_drop_trace_capacity: Option<usize>,
    #[cfg(feature = "hot-join")]
    accept_hot_join: bool,
    #[cfg(feature = "hot-join")]
    reserved_slots: std::collections::BTreeSet<PlayerHandle>,
    /// In `poll_remote_clients` calls, as is `hot_join_ack_resends`.
    #[cfg(feature = "hot-join")]
    hot_join_serve_timeout_polls: usize,
    #[cfg(feature = "hot-join")]
    hot_join_max_snapshot_wire_bytes: usize,
    #[cfg(feature = "hot-join")]
    hot_join_ack_resends: usize,
}

impl<T: Config> std::fmt::Debug for SessionBuilder<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Destructured, so a new field that is missing here fails to compile.
        let Self {
            num_players,
            local_players,
            max_prediction,
            fps,
            save_mode,
            desync_detection,
            disconnect_timeout,
            disconnect_notify_start,
            player_reg,
            input_delay,
            check_dist,
            violation_observer,
            sync_config,
            protocol_config,
            spectator_config,
            time_sync_config,
            input_queue_config,
            event_queue_size,
            recording,
            telemetry,
            disconnect_behavior,
            #[cfg(feature = "trace-validation")]
            handshake_trace_capacity,
            #[cfg(feature = "trace-validation")]
            coordinated_drop_trace_capacity,
            #[cfg(feature = "hot-join")]
            accept_hot_join,
            #[cfg(feature = "hot-join")]
            reserved_slots,
            #[cfg(feature = "hot-join")]
            hot_join_serve_timeout_polls,
            #[cfg(feature = "hot-join")]
            hot_join_max_snapshot_wire_bytes,
            #[cfg(feature = "hot-join")]
            hot_join_ack_resends,
        } = self;

        let mut debug = f.debug_struct("SessionBuilder");
        debug
            .field("num_players", num_players)
            .field("local_players", local_players)
            .field("max_prediction", max_prediction)
            .field("fps", fps)
            .field("save_mode", save_mode)
            .field("desync_detection", desync_detection)
            .field("disconnect_timeout", disconnect_timeout)
            .field("disconnect_notify_start", disconnect_notify_start)
            .field("player_reg", player_reg)
            .field("input_delay", input_delay)
            .field("check_dist", check_dist)
            .field("has_violation_observer", &violation_observer.is_some())
            .field("has_telemetry", &telemetry.is_some())
            .field("sync_config", sync_config)
            .field("protocol_config", protocol_config)
            .field("spectator_config", spectator_config)
            .field("time_sync_config", time_sync_config)
            .field("input_queue_config", input_queue_config)
            .field("event_queue_size", event_queue_size)
            .field("recording", recording)
            .field("disconnect_behavior", disconnect_behavior);
        #[cfg(feature = "trace-validation")]
        debug
            .field("handshake_trace_capacity", handshake_trace_capacity)
            .field(
                "coordinated_drop_trace_capacity",
                coordinated_drop_trace_capacity,
            );
        #[cfg(feature = "hot-join")]
        debug
            .field("accept_hot_join", accept_hot_join)
            .field("reserved_slots", reserved_slots)
            .field("hot_join_serve_timeout_polls", hot_join_serve_timeout_polls)
            .field(
                "hot_join_max_snapshot_wire_bytes",
                hot_join_max_snapshot_wire_bytes,
            )
            .field("hot_join_ack_resends", hot_join_ack_resends);
        debug.finish()
    }
}

impl<T: Config> Default for SessionBuilder<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Config> SessionBuilder<T> {
    /// Creates a builder with every setting at its default.
    pub fn new() -> Self {
        Self {
            player_reg: PlayerRegistry::new(),
            local_players: 0,
            num_players: DEFAULT_PLAYERS,
            max_prediction: DEFAULT_MAX_PREDICTION_FRAMES,
            fps: DEFAULT_FPS,
            save_mode: SaveMode::default(),
            desync_detection: DEFAULT_DETECTION_MODE,
            disconnect_timeout: DEFAULT_DISCONNECT_TIMEOUT,
            disconnect_notify_start: DEFAULT_DISCONNECT_NOTIFY_START,
            input_delay: DEFAULT_INPUT_DELAY,
            check_dist: DEFAULT_CHECK_DISTANCE,
            violation_observer: None,
            sync_config: SyncConfig::default(),
            protocol_config: ProtocolConfig::default(),
            spectator_config: SpectatorConfig::default(),
            time_sync_config: TimeSyncConfig::default(),
            input_queue_config: InputQueueConfig::default(),
            event_queue_size: DEFAULT_EVENT_QUEUE_SIZE,
            recording: false,
            telemetry: None,
            disconnect_behavior: DisconnectBehavior::default(),
            #[cfg(feature = "trace-validation")]
            handshake_trace_capacity: None,
            #[cfg(feature = "trace-validation")]
            coordinated_drop_trace_capacity: None,
            #[cfg(feature = "hot-join")]
            accept_hot_join: false,
            #[cfg(feature = "hot-join")]
            reserved_slots: std::collections::BTreeSet::new(),
            #[cfg(feature = "hot-join")]
            hot_join_serve_timeout_polls:
                crate::sessions::p2p_session::DEFAULT_HOT_JOIN_SERVE_TIMEOUT_POLLS,
            #[cfg(feature = "hot-join")]
            hot_join_max_snapshot_wire_bytes:
                crate::sessions::hot_join::DEFAULT_HOT_JOIN_MAX_SNAPSHOT_WIRE_BYTES,
            #[cfg(feature = "hot-join")]
            hot_join_ack_resends: crate::sessions::p2p_session::DEFAULT_HOT_JOIN_ACK_RESENDS,
        }
    }

    /// Enables the unstable handshake trace recorder, for verification only.
    ///
    /// It applies to every endpoint of a P2P session, from before the endpoint's first
    /// synchronization request. Applications must not depend on this hidden API.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRequestKind::ConfigValueOutOfRange`] when `capacity` is zero or above 64
    /// records.
    #[cfg(feature = "trace-validation")]
    #[doc(hidden)]
    pub fn with_handshake_trace_capacity(mut self, capacity: usize) -> Result<Self, FortressError> {
        if !(1..=MAX_HANDSHAKE_TRACE_EVENTS).contains(&capacity) {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "handshake_trace_capacity",
                min: 1,
                max: MAX_HANDSHAKE_TRACE_EVENTS as u64,
                actual: u64::try_from(capacity).unwrap_or(u64::MAX),
            }
            .into());
        }
        self.handshake_trace_capacity = Some(capacity);
        Ok(self)
    }

    /// Enables the unstable coordinated-drop trace recorder, for verification only.
    ///
    /// It applies to a session started with [`start_p2p_session`](Self::start_p2p_session), from
    /// before the first poll. Applications must not depend on this hidden API.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRequestKind::ConfigValueOutOfRange`] when `capacity` is zero or above 256
    /// records.
    #[cfg(feature = "trace-validation")]
    #[doc(hidden)]
    pub fn with_coordinated_drop_trace_capacity(
        mut self,
        capacity: usize,
    ) -> Result<Self, FortressError> {
        if !(1..=crate::sessions::coordinated_drop_trace::MAX_COORDINATED_DROP_TRACE_EVENTS)
            .contains(&capacity)
        {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "coordinated_drop_trace_capacity",
                min: 1,
                max: crate::sessions::coordinated_drop_trace::MAX_COORDINATED_DROP_TRACE_EVENTS
                    as u64,
                actual: u64::try_from(capacity).unwrap_or(u64::MAX),
            }
            .into());
        }
        self.coordinated_drop_trace_capacity = Some(capacity);
        Ok(self)
    }

    /// Registers a player or spectator.
    ///
    /// Every player slot must be registered before a P2P session starts. Player handles run from
    /// `0` to `num_players - 1`; spectator handles start at `num_players`. Call
    /// [`with_num_players`](Self::with_num_players) first: a handle is checked against the player
    /// count set at the time of this call. You need the handle later to add input, or to change or
    /// disconnect the player.
    ///
    /// # Errors
    /// - Returns [`InvalidRequestKind::PlayerHandleInUse`] if the handle is already registered.
    /// - Returns [`InvalidRequestKind::InvalidLocalPlayerHandle`],
    ///   [`InvalidRequestKind::InvalidRemotePlayerHandle`] or
    ///   [`InvalidRequestKind::InvalidSpectatorHandle`] if the handle is outside the range for its
    ///   [`PlayerType`].
    pub fn add_player(
        mut self,
        player_type: PlayerType<T::Address>,
        player_handle: PlayerHandle,
    ) -> Result<Self, FortressError> {
        if self.player_reg.handles.contains_key(&player_handle) {
            return Err(InvalidRequestKind::PlayerHandleInUse {
                handle: player_handle,
            }
            .into());
        }
        Self::check_handle_range(player_handle, &player_type, self.num_players)?;
        if player_type == PlayerType::Local {
            self.local_players = self.local_players.saturating_add(1);
        }
        self.player_reg.handles.insert(player_handle, player_type);
        Ok(self)
    }

    /// Whether `handle` is in the range for its [`PlayerType`] in a match of `num_players`.
    fn check_handle_range(
        handle: PlayerHandle,
        player_type: &PlayerType<T::Address>,
        num_players: usize,
    ) -> Result<(), InvalidRequestKind> {
        let (fits, error) = match player_type {
            PlayerType::Local => (
                handle.is_valid_player_for(num_players),
                InvalidRequestKind::InvalidLocalPlayerHandle {
                    handle,
                    num_players,
                },
            ),
            PlayerType::Remote(_) => (
                handle.is_valid_player_for(num_players),
                InvalidRequestKind::InvalidRemotePlayerHandle {
                    handle,
                    num_players,
                },
            ),
            PlayerType::Spectator(_) => (
                handle.is_spectator_for(num_players),
                InvalidRequestKind::InvalidSpectatorHandle {
                    handle,
                    num_players,
                },
            ),
        };
        if fits {
            Ok(())
        } else {
            Err(error)
        }
    }

    /// Adds a local player: [`add_player`](Self::add_player) with [`PlayerType::Local`], and the
    /// same errors.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::prelude::*;
    /// # use std::net::SocketAddr;
    /// # #[derive(Debug)]
    /// # struct TestConfig;
    /// # impl Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let builder = SessionBuilder::<TestConfig>::new()
    ///     .with_num_players(2)?
    ///     .add_local_player(PlayerHandle::new(0))?;
    /// # Ok::<(), FortressError>(())
    /// ```
    pub fn add_local_player(self, handle: PlayerHandle) -> Result<Self, FortressError> {
        self.add_player(PlayerType::Local, handle)
    }

    /// Adds a remote player at `addr`: [`add_player`](Self::add_player) with
    /// [`PlayerType::Remote`], and the same errors.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::prelude::*;
    /// # use std::net::SocketAddr;
    /// # #[derive(Debug)]
    /// # struct TestConfig;
    /// # impl Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let addr: SocketAddr = "127.0.0.1:7000".parse()?;
    /// let builder = SessionBuilder::<TestConfig>::new()
    ///     .with_num_players(2)?
    ///     .add_remote_player(PlayerHandle::new(0), addr)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn add_remote_player(
        self,
        handle: PlayerHandle,
        addr: T::Address,
    ) -> Result<Self, FortressError> {
        self.add_player(PlayerType::Remote(addr), handle)
    }

    /// Sets whether this session serves hot-joins (the host role). Off by default.
    ///
    /// A serving host answers a hot-joiner's request for a reserved or dropped slot with a snapshot
    /// of its saved state. It re-sends the snapshot until the joiner acks it, and only then
    /// reactivates the slot. See [`add_reserved_player`](Self::add_reserved_player) for the slots
    /// and [`start_hot_join_session`](Self::start_hot_join_session) for the joining side.
    ///
    /// **The host pauses while a join is in flight**, normally for 1-2 round trips:
    /// [`advance_frame`](P2PSession::advance_frame) succeeds but does not advance the simulation.
    /// With two machines it returns no requests; in a larger mesh it can still return the requests
    /// of a rollback. Keep calling it and handling its requests. The pause ends when the join
    /// completes or the serve times out.
    ///
    /// Hot-join needs `max_prediction >= 1`: in lockstep mode the host never saves a loadable
    /// state, so the start methods reject it.
    ///
    /// Requires the `hot-join` feature.
    ///
    /// # N-peer meshes (3+ machines)
    ///
    /// The pause also holds every survivor's confirmed frame at the snapshot frame while the mesh
    /// agrees on the reactivation. A serving host in a mesh needs [`SaveMode::EveryFrame`], zero
    /// input delay and at least one local player; [`start_p2p_session`](Self::start_p2p_session)
    /// checks this.
    ///
    /// Any number of machines may serve, but only one join runs at a time. If two hosts start one
    /// at once, the host with the lower slot goes first, and the other join follows by itself.
    ///
    /// # Abandoned joins
    ///
    /// If the joiner stops acking, the host aborts the serve after
    /// [`with_hot_join_serve_timeout_polls`](Self::with_hot_join_serve_timeout_polls) polls and
    /// advances again. It stays [`Running`](crate::SessionState::Running) and emits no event for
    /// this. The slot stays reserved, so the same joiner or a new one at that address can
    /// try again. After each timeout in a row the host first advances a growing number of frames,
    /// up to 256. A joiner that is still [`HotJoining`](crate::SessionState::HotJoining) retries by
    /// itself; one that reports `Disconnected` for the host must be rebuilt.
    ///
    /// # Rejoining a dropped slot
    ///
    /// While serving is enabled, a slot dropped gracefully becomes reserved again: through
    /// [`remove_player`](P2PSession::remove_player), or on the disconnect timeout under
    /// [`DisconnectBehavior::ContinueWithout`]. The returning peer joins with
    /// [`start_hot_join_session`](Self::start_hot_join_session) from the **same address** as
    /// before. A slot is not rejoinable after
    /// [`halt_and_disconnect`](P2PSession::halt_and_disconnect), which ends the session, or if it
    /// shared its address with another slot (a couch co-op peer): a joiner fills exactly one slot,
    /// so the host turns it away.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::prelude::*;
    /// # use std::net::SocketAddr;
    /// # #[derive(Clone)]
    /// # struct State;
    /// # #[derive(Debug)]
    /// # struct TestConfig;
    /// # impl Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let builder = SessionBuilder::<TestConfig>::new().with_hot_join(true);
    /// ```
    #[cfg(feature = "hot-join")]
    pub fn with_hot_join(mut self, enabled: bool) -> Self {
        self.accept_hot_join = enabled;
        self
    }

    /// Registers a remote slot reserved for a future hot-joiner at `addr`, and enables serving as
    /// [`with_hot_join(true)`](Self::with_hot_join) does.
    ///
    /// Until a joiner fills it, the slot is frozen and counts as disconnected from frame 0. It does
    /// not hold up synchronization or report a sync timeout, so the session runs without it.
    ///
    /// - Each reserved slot needs its own address, because a joiner fills exactly one slot.
    ///   [`start_p2p_session`](Self::start_p2p_session) rejects a shared one.
    /// - Every peer should reserve the same slot; only the host that the joiner names serves it. A
    ///   peer that registers it as an ordinary remote waits for the absent joiner while
    ///   synchronizing, and the peers would disagree on the membership that a coordinated drop
    ///   needs.
    /// - A joiner can reuse the same roster, with its own slot registered as [`PlayerType::Local`].
    ///   [`start_hot_join_session`](Self::start_hot_join_session) treats the reserved slots as
    ///   ordinary remotes and learns from the snapshot which slots are dead.
    ///
    /// Requires the `hot-join` feature.
    ///
    /// # Errors
    ///
    /// The same as [`add_player`](Self::add_player).
    #[cfg(feature = "hot-join")]
    pub fn add_reserved_player(
        mut self,
        handle: PlayerHandle,
        addr: T::Address,
    ) -> Result<Self, FortressError> {
        self = self.add_player(PlayerType::Remote(addr), handle)?;
        self.reserved_slots.insert(handle);
        self.accept_hot_join = true;
        Ok(self)
    }

    /// Sets the hot-join serve timeout, in [`poll_remote_clients`](P2PSession::poll_remote_clients)
    /// calls. The default is 600.
    ///
    /// On a **serving host**, this is how many polls one serve stays open before the host aborts it
    /// and resumes. A larger value tolerates slower or lossier joiners; a smaller one frees the
    /// paused host sooner.
    ///
    /// On a **joiner in a mesh** of 3 or more machines, it is how many of its own polls the joiner
    /// holds a received snapshot while it waits for the mesh to commit the join. After that the
    /// joiner gives up for good and reports `Disconnected` for the host; rejoin with a new session.
    /// A 2-machine joiner ignores it.
    ///
    /// Requires the `hot-join` feature.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRequestKind::NotSupported`] if `polls` is less than `2`: a serve is opened,
    /// sent and checked for its timeout in the same poll, so a one-poll timeout would abort it at
    /// once.
    #[cfg(feature = "hot-join")]
    pub fn with_hot_join_serve_timeout_polls(
        mut self,
        polls: usize,
    ) -> Result<Self, FortressError> {
        if polls < 2 {
            return Err(InvalidRequestKind::NotSupported {
                operation: "with_hot_join_serve_timeout_polls(<2) (the serve timeout must be >= 2)",
            }
            .into());
        }
        self.hot_join_serve_timeout_polls = polls;
        Ok(self)
    }

    /// Sets the largest encoded hot-join snapshot message the host sends, in bytes. The default is
    /// 4096, the receive buffer of the built-in UDP sockets. Raise it only if every peer's
    /// transport can receive larger packets.
    ///
    /// The host reports a violation instead of sending a larger snapshot, so the join never
    /// completes. With two machines the host does not pause for it. In a mesh of 3 or more the size
    /// is known only after the pause began, so each attempt pauses the host until the serve times
    /// out.
    ///
    /// Joiners ignore this setting. Requires the `hot-join` feature.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRequestKind::ConfigValueOutOfRange`] if `bytes` is `0`.
    #[cfg(feature = "hot-join")]
    pub fn with_hot_join_max_snapshot_wire_bytes(
        mut self,
        bytes: usize,
    ) -> Result<Self, FortressError> {
        if bytes == 0 {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "hot_join_max_snapshot_wire_bytes",
                min: 1,
                max: u64::MAX,
                actual: 0,
            }
            .into());
        }
        self.hot_join_max_snapshot_wire_bytes = bytes;
        Ok(self)
    }

    /// Sets how many [`poll_remote_clients`](P2PSession::poll_remote_clients) calls a 2-machine
    /// joiner re-sends its snapshot ack for, in case the ack is lost. The default is 30.
    ///
    /// It stops early once the host's inputs show that the host has moved past the activation
    /// frame, and starts over if the host sends the snapshot again. With `0` the joiner acks once;
    /// the join can still complete if that ack is lost, because the joiner's first inputs prove the
    /// same.
    ///
    /// Hosts and joiners in a larger mesh ignore this setting. Requires the `hot-join` feature.
    #[cfg(feature = "hot-join")]
    pub fn with_hot_join_ack_resends(mut self, resends: usize) -> Self {
        self.hot_join_ack_resends = resends;
        self
    }

    /// Sets the maximum prediction window, in frames. The default is 8. All peers and spectators
    /// must use the same value.
    ///
    /// The game stops when it is this many frames past the inputs it has received. With three or
    /// more machines, a frame is confirmed only once every machine has reported its inputs, and the
    /// game also stops at twice this many frames past the confirmed frame. Such a session keeps
    /// `2 * window + 1` saved states instead of `window + 1`, and one update can re-simulate up to
    /// `2 * window` frames.
    ///
    /// The window, doubled with three or more machines, plus the input delay must be less than the
    /// input queue length. The P2P, hot-join and synctest start methods check this, so the setters
    /// can be called in any order.
    ///
    /// # Lockstep mode
    ///
    /// With `0` the session runs in lockstep:
    /// - It advances only when the current frame's inputs are confirmed from all other peers.
    /// - It never rolls back. With desync detection on (the default), it requests a save at each
    ///   scheduled checksum frame, used only for its checksum; with [`DesyncDetection::Off`] it
    ///   never requests a save.
    ///
    /// Lockstep can lower the frame rate a lot: with no input delay, each frame waits for about the
    /// latency of the slowest peer. It suits games whose session frames are not rendered frames,
    /// such as one that advances once a second.
    pub fn with_max_prediction_window(mut self, window: usize) -> Self {
        self.max_prediction = window;
        self
    }

    /// Sets the input delay for local players, in frames. The default is 0.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRequestKind::FrameDelayTooLarge`] if `delay` exceeds `queue_length - 1`:
    /// 127 by default (about 2.1 seconds at 60 fps), configurable with
    /// [`with_input_queue_config`](Self::with_input_queue_config). The P2P, hot-join and
    /// synctest start methods also require `max_prediction + input_delay < queue_length`, or
    /// `2 * max_prediction + input_delay < queue_length` with three or more machines, so a large
    /// delay needs a smaller prediction window.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{SessionBuilder, Config, InputQueueConfig, FortressError};
    ///
    /// # #[derive(Debug)]
    /// # struct TestConfig;
    /// # impl Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// // Default queue allows delays up to 127
    /// let builder = SessionBuilder::<TestConfig>::new()
    ///     .with_input_delay(8)?;
    ///
    /// // With custom queue size, max delay changes
    /// let builder = SessionBuilder::<TestConfig>::new()
    ///     .with_input_queue_config(InputQueueConfig::minimal()) // queue_length = 32
    ///     .with_max_prediction_window(1)
    ///     .with_input_delay(30)?; // max is now 31
    ///
    /// // Exceeding the limit returns an error
    /// let result = SessionBuilder::<TestConfig>::new()
    ///     .with_input_delay(200);
    /// assert!(result.is_err());
    /// # Ok::<(), FortressError>(())
    /// ```
    pub fn with_input_delay(mut self, delay: usize) -> Result<Self, FortressError> {
        let max_delay = self.input_queue_config.max_frame_delay();
        if delay > max_delay {
            return Err(InvalidRequestKind::FrameDelayTooLarge { delay, max_delay }.into());
        }
        self.input_delay = delay;
        Ok(self)
    }

    /// Sets the number of players, without spectators. The default is 2. All peers and spectators
    /// must use the same value. Call it before [`add_player`](Self::add_player), which checks
    /// handles against it.
    ///
    /// # Errors
    ///
    /// - Returns [`InvalidRequestKind::ZeroPlayers`] if `num_players` is 0.
    /// - Returns the error of [`add_player`](Self::add_player) for a handle outside its range if a
    ///   player or spectator registered before does not fit the new number.
    pub fn with_num_players(mut self, num_players: usize) -> Result<Self, FortressError> {
        if num_players == 0 {
            return Err(InvalidRequestKind::ZeroPlayers.into());
        }
        for (&handle, player_type) in &self.player_reg.handles {
            Self::check_handle_range(handle, player_type, num_players)?;
        }
        self.num_players = num_players;
        Ok(self)
    }

    /// Sets how often the session requests state saves for rollback. The default is
    /// [`SaveMode::EveryFrame`].
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{SessionBuilder, SaveMode, Config};
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u32;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// // For games with expensive state serialization
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_save_mode(SaveMode::Sparse);
    /// ```
    pub fn with_save_mode(mut self, save_mode: SaveMode) -> Self {
        self.save_mode = save_mode;
        self
    }

    /// Sets the desync detection mode. The default compares checksums every 60 frames. All player
    /// peers must use the same value.
    ///
    /// The session compares its checksums with each peer's and emits a
    /// [`DesyncDetected`](crate::FortressEvent::DesyncDetected) event on a mismatch. Starting a
    /// network session fails for an interval of `0`.
    pub fn with_desync_detection_mode(mut self, desync_detection: DesyncDetection) -> Self {
        self.desync_detection = desync_detection;
        self
    }

    /// Sets how long a remote peer may stay silent before the session disconnects it. The default
    /// is 2 seconds.
    ///
    /// Starting a network session fails if this is shorter than the [notify
    /// delay](Self::with_disconnect_notify_delay).
    pub fn with_disconnect_timeout(mut self, timeout: Duration) -> Self {
        self.disconnect_timeout = timeout;
        self
    }

    /// Sets how long a remote peer may stay silent before the session emits
    /// [`NetworkInterrupted`](crate::FortressEvent::NetworkInterrupted). The default is 500 ms.
    ///
    /// Starting a network session fails if this is longer than the [disconnect
    /// timeout](Self::with_disconnect_timeout).
    pub fn with_disconnect_notify_delay(mut self, notify_delay: Duration) -> Self {
        self.disconnect_notify_start = notify_delay;
        self
    }

    /// Sets what happens when a peer disconnects mid-session. The default is
    /// [`DisconnectBehavior::Halt`].
    ///
    /// With [`DisconnectBehavior::ContinueWithout`] the remaining peers keep advancing: the dropped
    /// peer's last confirmed input repeats forever, and the session emits
    /// [`PeerDropped`](crate::FortressEvent::PeerDropped). See [`DisconnectBehavior`] for when a
    /// timeout still halts the session.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{Config, DisconnectBehavior, SessionBuilder};
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_disconnect_behavior(DisconnectBehavior::ContinueWithout);
    /// ```
    pub fn with_disconnect_behavior(mut self, behavior: DisconnectBehavior) -> Self {
        self.disconnect_behavior = behavior;
        self
    }

    /// Sets the synchronization handshake configuration. See [`SyncConfig`] for the options and
    /// presets. Starting a network session validates it.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{SessionBuilder, Config, SyncConfig};
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// // Use the high-latency preset
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_sync_config(SyncConfig::high_latency());
    ///
    /// // Or customize individual settings
    /// let custom_config = SyncConfig {
    ///     num_sync_packets: 8,
    ///     ..SyncConfig::default()
    /// };
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_sync_config(custom_config);
    /// ```
    pub fn with_sync_config(mut self, sync_config: SyncConfig) -> Self {
        self.sync_config = sync_config;
        self
    }

    /// Sets the network protocol configuration: timing, buffering and warning thresholds. See
    /// [`ProtocolConfig`] for the options and presets. Starting a network session validates it.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{SessionBuilder, Config, ProtocolConfig};
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// // Use the competitive preset for LAN play
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_protocol_config(ProtocolConfig::competitive());
    ///
    /// // Or customize individual settings
    /// let custom_config = ProtocolConfig {
    ///     quality_report_interval: web_time::Duration::from_millis(100),
    ///     ..ProtocolConfig::default()
    /// };
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_protocol_config(custom_config);
    /// ```
    pub fn with_protocol_config(mut self, protocol_config: ProtocolConfig) -> Self {
        self.protocol_config = protocol_config;
        self
    }

    /// Sets the spectator configuration: buffer size, catch-up, stream delay and rewind. See
    /// [`SpectatorConfig`] for the options and presets. Only spectator sessions use it.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{SessionBuilder, Config, SpectatorConfig};
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// // Use the fast-paced preset for action games
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_spectator_config(SpectatorConfig::fast_paced());
    ///
    /// // Or customize individual settings
    /// let custom_config = SpectatorConfig {
    ///     buffer_size: 90,
    ///     max_frames_behind: 15,
    ///     ..SpectatorConfig::default()
    /// };
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_spectator_config(custom_config);
    /// ```
    pub fn with_spectator_config(mut self, spectator_config: SpectatorConfig) -> Self {
        self.spectator_config = spectator_config;
        self
    }

    /// Sets the time synchronization configuration: how many frames the frame advantage is averaged
    /// over. A smaller window reacts faster, a larger one is steadier. See [`TimeSyncConfig`] for
    /// the presets.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{SessionBuilder, Config, TimeSyncConfig};
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// // Use the responsive preset for competitive play
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_time_sync_config(TimeSyncConfig::responsive());
    ///
    /// // Or customize the window size
    /// let custom_config = TimeSyncConfig {
    ///     window_size: 45,
    /// };
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_time_sync_config(custom_config);
    /// ```
    pub fn with_time_sync_config(mut self, time_sync_config: TimeSyncConfig) -> Self {
        self.time_sync_config = time_sync_config;
        self
    }

    /// Sets the input queue configuration. A longer queue allows a larger prediction window and
    /// input delay, but uses more memory. See [`InputQueueConfig`] for the presets.
    ///
    /// Call this before [`with_input_delay`](Self::with_input_delay), which checks the delay
    /// against the queue length set at that time.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{SessionBuilder, Config, InputQueueConfig};
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// // For a prediction window plus input delay above 127, use a larger queue. With three or
    /// // more machines, count the window twice.
    /// // Every player peer needs the same length.
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_input_queue_config(InputQueueConfig::high_latency());
    ///
    /// // For memory-constrained environments, use a smaller queue
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_input_queue_config(InputQueueConfig::minimal());
    ///
    /// // Or customize the queue length
    /// let custom_config = InputQueueConfig {
    ///     queue_length: 64,
    /// };
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_input_queue_config(custom_config);
    /// ```
    pub fn with_input_queue_config(mut self, input_queue_config: InputQueueConfig) -> Self {
        self.input_queue_config = input_queue_config;
        self
    }

    /// Sets the most events the event queue holds. The default is 100.
    ///
    /// When an event arrives at a full queue, the oldest queued routine event (progress or advice)
    /// is discarded. If only durable events are queued, an incoming routine event is discarded, and
    /// an incoming durable event replaces the oldest one. Session processing never waits for the
    /// queue.
    /// [`SessionMetrics::events_discarded_total`](crate::SessionMetrics::events_discarded_total)
    /// shows whether the queue is too small.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRequestKind::EventQueueSizeTooSmall`] if `size` is less than 10. Starting a
    /// session can fail with an allocation error if the queue cannot be reserved.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{SessionBuilder, Config, FortressError};
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// // Increase event queue for high-frequency event scenarios
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_event_queue_size(200)?;
    /// # Ok::<(), FortressError>(())
    /// ```
    pub fn with_event_queue_size(mut self, size: usize) -> Result<Self, FortressError> {
        if size < 10 {
            return Err(InvalidRequestKind::EventQueueSizeTooSmall { size }.into());
        }
        self.event_queue_size = size;
        Ok(self)
    }

    /// Sets whether a P2P session records its confirmed inputs. Off by default. Take the recording
    /// with [`P2PSession::into_replay`], which returns a [`Replay`].
    ///
    /// `start_hot_join_session` rejects recording with [`InvalidRequestKind::NotSupported`],
    /// because a joiner has no history from frame 0.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::prelude::*;
    /// # use std::net::SocketAddr;
    /// # #[derive(Debug)]
    /// # struct TestConfig;
    /// # impl Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let builder = SessionBuilder::<TestConfig>::new()
    ///     .with_recording(true);
    /// ```
    ///
    /// [`Replay`]: crate::replay::Replay
    pub fn with_recording(mut self, enabled: bool) -> Self {
        self.recording = enabled;
        self
    }

    /// Sets the session's frames per second, used to estimate how far ahead a remote peer is. The
    /// default is 60. All peers and spectators must use the same value.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRequestKind::ZeroFps`] if `fps` is 0.
    pub fn with_fps(mut self, fps: usize) -> Result<Self, FortressError> {
        if fps == 0 {
            return Err(InvalidRequestKind::ZeroFps.into());
        }
        self.fps = fps;
        Ok(self)
    }

    /// Sets how many frames a [`SyncTestSession`] rolls back and resimulates. The default is 2, the
    /// smallest distance that compares checksums; `0` turns the rollbacks off. It must be less than
    /// the prediction window. Other sessions ignore it.
    pub fn with_check_distance(mut self, check_distance: usize) -> Self {
        self.check_dist = check_distance;
        self
    }

    /// Sets an observer for specification violations, such as frame-sync problems and failed
    /// internal checks. Without one, violations go to the `tracing` crate ([`TracingObserver`]).
    ///
    /// Each session makes the observer current for its thread while one of its public methods runs,
    /// so violations raised by lower-level components reach it too.
    ///
    /// [`TracingObserver`]: crate::telemetry::TracingObserver
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{SessionBuilder, Config, telemetry::CollectingObserver};
    /// use std::sync::Arc;
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// let observer = Arc::new(CollectingObserver::new());
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_violation_observer(observer.clone());
    ///
    /// // After session operations, check for violations
    /// // assert!(observer.violations().is_empty());
    /// ```
    pub fn with_violation_observer(mut self, observer: Arc<dyn ViolationObserver>) -> Self {
        self.violation_observer = Some(observer);
        self
    }

    /// Sets an observer that a P2P session calls for rollbacks, prediction misses, frame advances
    /// and network statistics.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::prelude::*;
    /// use fortress_rollback::telemetry::{CollectingTelemetry, SessionTelemetry};
    /// use std::sync::Arc;
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// let telemetry = Arc::new(CollectingTelemetry::new());
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_telemetry(telemetry.clone());
    ///
    /// // After session operations, inspect telemetry events
    /// // assert!(telemetry.events().is_empty());
    /// ```
    pub fn with_telemetry(mut self, telemetry: Arc<dyn SessionTelemetry>) -> Self {
        self.telemetry = Some(telemetry);
        self
    }

    /// Applies settings for local networks, with round trips under about 10 ms and little packet
    /// loss: [`SyncConfig::lan()`], [`ProtocolConfig::competitive()`] and
    /// [`TimeSyncConfig::lan()`].
    ///
    /// The input delay does not change.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{SessionBuilder, Config};
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_lan_defaults();
    /// ```
    ///
    /// [`SyncConfig::lan()`]: crate::SyncConfig::lan
    /// [`ProtocolConfig::competitive()`]: crate::ProtocolConfig::competitive
    /// [`TimeSyncConfig::lan()`]: crate::TimeSyncConfig::lan
    pub fn with_lan_defaults(self) -> Self {
        self.with_sync_config(SyncConfig::lan())
            .with_protocol_config(ProtocolConfig::competitive())
            .with_time_sync_config(TimeSyncConfig::lan())
    }

    /// Applies settings for typical internet play, with round trips of 30-100 ms and under 5%
    /// packet loss: the default [`SyncConfig`], [`ProtocolConfig`] and [`TimeSyncConfig`], and an
    /// input delay of 2 frames to hide jitter.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRequestKind::FrameDelayTooLarge`] if the input queue is too short for the
    /// delay.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{SessionBuilder, Config, FortressError};
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_internet_defaults()?;
    /// # Ok::<(), FortressError>(())
    /// ```
    pub fn with_internet_defaults(self) -> Result<Self, FortressError> {
        self.with_sync_config(SyncConfig::default())
            .with_protocol_config(ProtocolConfig::default())
            .with_time_sync_config(TimeSyncConfig::default())
            .with_input_delay(2)
    }

    /// Applies settings for mobile and other unstable connections, with round trips of 100-300 ms,
    /// high jitter, 5-20% packet loss and network handoffs: [`SyncConfig::mobile()`],
    /// [`ProtocolConfig::mobile()`], [`TimeSyncConfig::mobile()`], and an input delay of 4 frames
    /// to absorb jitter spikes.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRequestKind::FrameDelayTooLarge`] if the input queue is too short for the
    /// delay.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::{SessionBuilder, Config, FortressError};
    ///
    /// # struct MyConfig;
    /// # impl Config for MyConfig {
    /// #     type Input = u8;
    /// #     type State = ();
    /// #     type Address = std::net::SocketAddr;
    /// # }
    /// let builder = SessionBuilder::<MyConfig>::new()
    ///     .with_high_latency_defaults()?;
    /// # Ok::<(), FortressError>(())
    /// ```
    ///
    /// [`SyncConfig::mobile()`]: crate::SyncConfig::mobile
    /// [`ProtocolConfig::mobile()`]: crate::ProtocolConfig::mobile
    /// [`TimeSyncConfig::mobile()`]: crate::TimeSyncConfig::mobile
    pub fn with_high_latency_defaults(self) -> Result<Self, FortressError> {
        self.with_sync_config(SyncConfig::mobile())
            .with_protocol_config(ProtocolConfig::mobile())
            .with_time_sync_config(TimeSyncConfig::mobile())
            .with_input_delay(4)
    }

    fn validate_rollback_config(&self) -> Result<(), FortressError> {
        self.input_queue_config.validate()?;
        self.input_queue_config
            .validate_frame_delay(self.input_delay)?;
        self.validate_rollback_window_storage(self.distinct_remote_machine_count())?;
        self.sync_config.validate()?;
        self.protocol_config.validate()?;
        super::config::validate_disconnect_timing(
            self.disconnect_timeout,
            self.disconnect_notify_start,
        )?;
        self.validate_network_desync_detection()?;
        Ok(())
    }

    fn validate_spectator_config(&self) -> Result<(), FortressError> {
        self.sync_config.validate()?;
        self.protocol_config.validate()?;
        super::config::validate_disconnect_timing(
            self.disconnect_timeout,
            self.disconnect_notify_start,
        )?;
        self.spectator_config.validate()?;
        self.validate_network_desync_detection()
    }

    fn validate_network_desync_detection(&self) -> Result<(), FortressError> {
        if self.desync_detection == (DesyncDetection::On { interval: 0 }) {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: "desync_detection.interval",
                min: 1,
                max: u64::from(u32::MAX),
                actual: 0,
            }
            .into());
        }
        Ok(())
    }

    fn validate_synctest_config(&self) -> Result<(), FortressError> {
        self.input_queue_config.validate()?;
        self.input_queue_config
            .validate_frame_delay(self.input_delay)?;
        self.validate_rollback_window_storage(0)
    }

    /// The queue must hold the rollback window plus the delayed-input lead. The one extra floor
    /// entry a full protocol batch can displace has its own slot
    /// (`InputQueue::reclaimed_floor_input`).
    fn validate_rollback_window_storage(&self, machines: usize) -> Result<(), FortressError> {
        let window = super::p2p_session::rollback_window(self.max_prediction, machines);
        let actual = window.saturating_add(self.input_delay);
        let max = self.input_queue_config.queue_length.saturating_sub(1);
        if actual > max {
            return Err(InvalidRequestKind::ConfigValueOutOfRange {
                field: super::p2p_session::rollback_window_field(machines),
                min: 0,
                max: u64::try_from(max).unwrap_or(u64::MAX),
                actual: u64::try_from(actual).unwrap_or(u64::MAX),
            }
            .into());
        }
        Ok(())
    }

    /// The number of distinct remote addresses. Couch co-op players that share an address count
    /// once, and reserved slots count, since they are registered as remotes. Spectators do not
    /// count.
    fn distinct_remote_machine_count(&self) -> usize {
        let mut addrs = std::collections::BTreeSet::<&T::Address>::new();
        for player_type in self.player_reg.handles.values() {
            match player_type {
                PlayerType::Remote(addr) => {
                    addrs.insert(addr);
                },
                PlayerType::Local | PlayerType::Spectator(_) => (),
            }
        }
        addrs.len()
    }

    /// Whether a reserved slot has the same address as another remote player.
    #[cfg(feature = "hot-join")]
    fn reserved_slot_shares_its_address(&self) -> bool {
        self.reserved_slots.iter().any(|reserved| {
            let Some(PlayerType::Remote(addr)) = self.player_reg.handles.get(reserved) else {
                return false;
            };
            self.player_reg.handles.iter().any(|(handle, player)| {
                handle != reserved && matches!(player, PlayerType::Remote(other) if other == addr)
            })
        })
    }

    /// Starts a [`P2PSession`] and begins synchronizing with every remote player and spectator.
    ///
    /// # Errors
    /// - Returns a configuration error if the input queue, input delay, prediction window, sync,
    ///   protocol, disconnect timing or desync detection settings are out of range.
    /// - Returns [`InvalidRequestKind::NotEnoughPlayers`] if a player slot is not registered.
    /// - Returns a serialization or allocation error if an endpoint or the session cannot be
    ///   created.
    ///
    /// With the `hot-join` feature it also returns [`InvalidRequestKind::NotSupported`] if:
    /// - a reserved slot has the same address as another remote player;
    /// - the session serves hot-joins (`with_hot_join(true)` or any reserved slot) and
    ///   `max_prediction` is 0;
    /// - the session serves hot-joins in a mesh of 3 or more machines, and one of these does not
    ///   hold:
    ///   - The save mode is [`SaveMode::EveryFrame`], because the snapshot must be taken at exactly
    ///     the last-sent frame.
    ///   - The input delay is zero. Otherwise the last-sent frame runs ahead of the simulation, and
    ///     no correct snapshot frame exists.
    ///   - There is at least one local player. The pause holds the other peers back through the
    ///     local players' last-sent frames.
    ///
    /// Machines are counted by address, so couch co-op players on one machine count once. The host
    /// checks the mesh requirements again on each join request. If you raise the delay later with
    /// [`P2PSession::set_input_delay`], it refuses joins with a Warning violation.
    pub fn start_p2p_session(
        self,
        socket: impl NonBlockingSocket<T::Address> + 'static,
    ) -> Result<P2PSession<T>, FortressError> {
        self.validate_rollback_config()?;

        // A lockstep host never saves a loadable state, so a joiner would wait forever.
        #[cfg(feature = "hot-join")]
        if (self.accept_hot_join || !self.reserved_slots.is_empty()) && self.max_prediction == 0 {
            return Err(InvalidRequestKind::NotSupported {
                operation:
                    "hot-join host with max_prediction == 0 (lockstep); hot-join requires max_prediction >= 1",
            }
            .into());
        }

        // A joiner sends input for exactly one player, but an endpoint splits
        // each packet over all the slots it owns (#1186).
        #[cfg(feature = "hot-join")]
        if self.reserved_slot_shares_its_address() {
            return Err(InvalidRequestKind::NotSupported {
                operation:
                    "a reserved slot at the address of another remote player; a hot-joiner fills exactly one slot, so each reserved slot needs its own address",
            }
            .into());
        }

        // Build-time copies of the runtime gates in `try_open_npeer_serve`, which would refuse
        // every join request. The gates stay, because the input delay can change at runtime.
        #[cfg(feature = "hot-join")]
        if self.accept_hot_join || !self.reserved_slots.is_empty() {
            let mesh_machines = 1_usize.saturating_add(self.distinct_remote_machine_count());
            if mesh_machines >= 3 {
                // Gate R2a: only `SaveMode::EveryFrame` has a saved state at the last-sent frame.
                if self.save_mode != SaveMode::EveryFrame {
                    return Err(InvalidRequestKind::NotSupported {
                        operation:
                            "hot-join serving host in an N>=3 mesh without SaveMode::EveryFrame; the N-peer snapshot serve requires saved state at exactly the last-sent frame (mirrors the runtime serve gate, which would refuse every join request under any other save mode)",
                    }
                    .into());
                }
                // Gate R2b: with an input delay the survivors' cap sits at a frame this host has
                // not simulated.
                if self.input_delay != 0 {
                    return Err(InvalidRequestKind::NotSupported {
                        operation:
                            "hot-join serving host in an N>=3 mesh with non-zero input delay; the N-peer snapshot serve requires every local slot's last-sent frame to equal the snapshot frame (mirrors the runtime serve gate, which non-zero input delay would fail on every join request)",
                    }
                    .into());
                }
                // Gate R2b: with no local player, nothing holds the survivors during the pause.
                if self.local_players == 0 {
                    return Err(InvalidRequestKind::NotSupported {
                        operation:
                            "hot-join serving host in an N>=3 mesh with no local player; the N-peer serve pause caps survivors via the local slots' gossiped last-input frames (mirrors the runtime serve gate, which would refuse every join request with no local player)",
                    }
                    .into());
                }
            }
        }

        self.start_p2p_session_after_mesh_guard(socket)
    }

    /// Starts a P2P session without the hot-join checks of
    /// [`start_p2p_session`](Self::start_p2p_session), so tests can reach the runtime gates.
    #[cfg(all(test, feature = "hot-join"))]
    pub(crate) fn start_p2p_session_skip_hot_join_build_guards_for_test(
        self,
        socket: impl NonBlockingSocket<T::Address> + 'static,
    ) -> Result<P2PSession<T>, FortressError> {
        self.validate_rollback_config()?;
        self.start_p2p_session_after_mesh_guard(socket)
    }

    /// The part of [`start_p2p_session`](Self::start_p2p_session) after the hot-join checks.
    fn start_p2p_session_after_mesh_guard(
        mut self,
        socket: impl NonBlockingSocket<T::Address> + 'static,
    ) -> Result<P2PSession<T>, FortressError> {
        // Counts registered handles instead of iterating over `num_players`, which may be huge.
        let registered_count = self
            .player_reg
            .handles
            .keys()
            .filter(|handle| handle.is_valid_player_for(self.num_players))
            .count();
        if registered_count < self.num_players {
            return Err(InvalidRequestKind::NotEnoughPlayers {
                expected: self.num_players,
                actual: registered_count,
            }
            .into());
        }

        let mut addr_count = BTreeMap::<PlayerType<T::Address>, Vec<PlayerHandle>>::new();
        for (handle, player_type) in self.player_reg.handles.iter() {
            match player_type {
                PlayerType::Remote(_) | PlayerType::Spectator(_) => addr_count
                    .entry(player_type.clone())
                    .or_insert_with(Vec::new)
                    .push(*handle),
                PlayerType::Local => (),
            }
        }

        // One endpoint per unique address.
        for (player_type, handles) in addr_count.into_iter() {
            match player_type {
                PlayerType::Remote(peer_addr) => {
                    #[cfg(feature = "hot-join")]
                    let reserved = handles
                        .iter()
                        .all(|handle| self.reserved_slots.contains(handle));
                    #[cfg_attr(not(feature = "hot-join"), allow(unused_mut))]
                    let mut endpoint = self.create_endpoint(
                        handles,
                        peer_addr.clone(),
                        self.local_players,
                        self.desync_detection,
                        self.input_queue_config.queue_length,
                    )?;
                    #[cfg(feature = "hot-join")]
                    if reserved {
                        endpoint.await_joiner();
                    }
                    self.player_reg.remotes.insert(peer_addr, endpoint);
                },
                PlayerType::Spectator(peer_addr) => {
                    // A spectator link carries the inputs of all players.
                    let endpoint = self.create_endpoint(
                        handles,
                        peer_addr.clone(),
                        self.num_players,
                        DesyncDetection::Off,
                        0,
                    )?;
                    self.player_reg.spectators.insert(peer_addr, endpoint);
                },
                PlayerType::Local => (),
            }
        }

        #[cfg(feature = "hot-join")]
        let hot_join = crate::sessions::p2p_session::HotJoinConfig {
            reserved_slots: self.reserved_slots,
            accept_hot_join: self.accept_hot_join,
            joiner: None,
            serve_timeout_polls: self.hot_join_serve_timeout_polls,
            max_snapshot_wire_bytes: self.hot_join_max_snapshot_wire_bytes,
            ack_resends: self.hot_join_ack_resends,
        };

        let session = P2PSession::<T>::new(
            self.num_players,
            self.max_prediction,
            Box::new(socket),
            self.player_reg,
            self.save_mode,
            self.desync_detection,
            self.input_delay,
            self.violation_observer,
            self.protocol_config,
            self.input_queue_config.queue_length,
            self.event_queue_size,
            self.recording,
            self.telemetry,
            self.disconnect_behavior,
            #[cfg(feature = "hot-join")]
            hot_join,
        )?;
        #[cfg(feature = "trace-validation")]
        let session = {
            let mut session = session;
            if let Some(capacity) = self.coordinated_drop_trace_capacity {
                session.activate_coordinated_drop_trace(capacity)?;
            }
            session
        };
        Ok(session)
    }

    /// Starts a [`P2PSession`] that joins a running session by filling one of its reserved slots.
    ///
    /// First register the slot to fill as the only **local** player, and every other player slot as
    /// a **remote** (a slot declared with [`add_reserved_player`](Self::add_reserved_player) counts
    /// as a remote). `host_addr` is the remote that serves the snapshot.
    ///
    /// The session starts in `HotJoining`, synchronizes with the host, and requests a snapshot.
    /// Once it applies the snapshot it becomes [`Running`](crate::SessionState::Running), and the
    /// next [`advance_frame`](P2PSession::advance_frame) returns the
    /// [`LoadGameState`](crate::FortressRequest::LoadGameState) request that restores it.
    ///
    /// In a mesh of 3 or more machines the joiner holds the snapshot until the whole mesh commits
    /// the join. The first `advance_frame` then returns one `AdvanceFrame` after the load, for the
    /// frame between the snapshot and the first frame the joiner plays.
    ///
    /// The joiner may have its own spectators, but its stream to them starts at the loaded snapshot
    /// frame. A [`SpectatorSession`] needs the stream from frame 0, so attach spectators to a peer
    /// that ran from frame 0.
    ///
    /// Requires the `hot-join` feature.
    ///
    /// # Errors
    ///
    /// In the order of the checks:
    ///
    /// - The configuration errors of [`start_p2p_session`](Self::start_p2p_session).
    /// - [`InvalidRequestKind::NotSupported`] if the input delay is not zero: the joiner must
    ///   supply input from its first frame on.
    /// - [`InvalidRequestKind::NotSupported`] if `max_prediction` is 0: a lockstep host never saves
    ///   a loadable state.
    /// - [`InvalidRequestKind::NoLocalPlayers`] or [`InvalidRequestKind::MultipleLocalPlayers`]
    ///   unless exactly one local player is registered.
    /// - [`InvalidRequestKind::NotEnoughPlayers`] if a player slot is not registered.
    /// - [`InvalidRequestKind::NotSupported`] if no remote player is registered at `host_addr`.
    /// - [`InvalidRequestKind::NotSupported`] if [recording](Self::with_recording) is enabled. A
    ///   [`Replay`] plays from frame 0, and a joiner has no history before its snapshot.
    /// - [`InvalidRequestKind::NotSupported`] in a mesh without [`SaveMode::EveryFrame`], which a
    ///   mesh joiner needs too. Machines are counted by remote address, without spectators.
    /// - A serialization or allocation error if an endpoint or the session cannot be created.
    #[cfg(feature = "hot-join")]
    pub fn start_hot_join_session(
        self,
        socket: impl NonBlockingSocket<T::Address> + 'static,
        host_addr: T::Address,
    ) -> Result<P2PSession<T>, FortressError> {
        self.validate_rollback_config()?;

        if self.input_delay != 0 {
            return Err(InvalidRequestKind::NotSupported {
                operation: "start_hot_join_session with non-zero input delay (hot-join requires input delay 0)",
            }
            .into());
        }

        // A lockstep host never saves a loadable state, so this joiner would wait forever.
        if self.max_prediction == 0 {
            return Err(InvalidRequestKind::NotSupported {
                operation:
                    "start_hot_join_session with max_prediction == 0 (lockstep); hot-join requires max_prediction >= 1",
            }
            .into());
        }

        let local_handle = self.player_reg.local_player_handle_required()?;

        let registered_count = self
            .player_reg
            .handles
            .keys()
            .filter(|handle| handle.is_valid_player_for(self.num_players))
            .count();
        if registered_count < self.num_players {
            return Err(InvalidRequestKind::NotEnoughPlayers {
                expected: self.num_players,
                actual: registered_count,
            }
            .into());
        }

        self.finish_hot_join_session(socket, host_addr, local_handle)
    }

    /// Starts a hot-joiner without the input-delay and lockstep checks of
    /// [`start_hot_join_session`](Self::start_hot_join_session), for tests. The checks in
    /// [`finish_hot_join_session`](Self::finish_hot_join_session) still apply.
    #[cfg(all(test, feature = "hot-join"))]
    pub(crate) fn start_hot_join_session_skip_build_guards_for_test(
        self,
        socket: impl NonBlockingSocket<T::Address> + 'static,
        host_addr: T::Address,
    ) -> Result<P2PSession<T>, FortressError> {
        self.validate_rollback_config()?;
        let local_handle = self.player_reg.local_player_handle_required()?;
        self.finish_hot_join_session(socket, host_addr, local_handle)
    }

    /// The part of [`start_hot_join_session`](Self::start_hot_join_session) that the test bypass
    /// shares, so its checks hold for both.
    #[cfg(feature = "hot-join")]
    fn finish_hot_join_session(
        mut self,
        socket: impl NonBlockingSocket<T::Address> + 'static,
        host_addr: T::Address,
        local_handle: PlayerHandle,
    ) -> Result<P2PSession<T>, FortressError> {
        let registered_count = self
            .player_reg
            .handles
            .keys()
            .filter(|handle| handle.is_valid_player_for(self.num_players))
            .count();
        if registered_count < self.num_players {
            return Err(InvalidRequestKind::NotEnoughPlayers {
                expected: self.num_players,
                actual: registered_count,
            }
            .into());
        }

        // Nobody else would ever send the snapshot this session waits for (#1203).
        let host_is_a_player = self
            .player_reg
            .handles
            .values()
            .any(|player| matches!(player, PlayerType::Remote(addr) if *addr == host_addr));
        if !host_is_a_player {
            return Err(InvalidRequestKind::NotSupported {
                operation: "start_hot_join_session with a host_addr that is not the address of a registered remote player",
            }
            .into());
        }

        // Recording would fill every frame below the activation frame with placeholder inputs, and
        // report a violation for each (#981).
        if self.recording {
            return Err(InvalidRequestKind::NotSupported {
                operation: "start_hot_join_session with replay recording (a Replay plays from frame 0, and a joiner has no history from frame 0; record on a peer that ran from frame 0)",
            }
            .into());
        }

        // A mesh joiner buffers its snapshot and applies it only on `JoinCommitted`.
        let npeer = self.distinct_remote_machine_count() > 1;

        // The serving side refuses other save modes too (gate R2a in `try_open_npeer_serve`). A
        // sparse mesh joiner would replay the bridge frame on its first misprediction, which is not
        // a validated configuration. A 2-machine joiner has no bridge frame, so it may save
        // sparsely.
        if npeer && self.save_mode != SaveMode::EveryFrame {
            return Err(InvalidRequestKind::NotSupported {
                operation: "start_hot_join_session as an N>=3-mesh joiner without SaveMode::EveryFrame (the N-peer joiner's rollback baseline is the bridged snapshot frame; hot-join requires SaveMode::EveryFrame on both the serving and the joining side)",
            }
            .into());
        }

        let mut addr_count = BTreeMap::<PlayerType<T::Address>, Vec<PlayerHandle>>::new();
        for (handle, player_type) in self.player_reg.handles.iter() {
            match player_type {
                PlayerType::Remote(_) | PlayerType::Spectator(_) => addr_count
                    .entry(player_type.clone())
                    .or_insert_with(Vec::new)
                    .push(*handle),
                PlayerType::Local => (),
            }
        }
        for (player_type, handles) in addr_count.into_iter() {
            match player_type {
                PlayerType::Remote(peer_addr) => {
                    let mut endpoint = self.create_endpoint(
                        handles,
                        peer_addr.clone(),
                        self.local_players,
                        self.desync_detection,
                        self.input_queue_config.queue_length,
                    )?;
                    // The joiner must not ack the host's inputs before it knows the activation
                    // frame: the host would then drop its pending inputs from that frame on. The
                    // session clears this when it applies the snapshot.
                    endpoint.set_defer_input_processing(true);
                    endpoint.expect_late_fingerprint_start();
                    // Until the snapshot arrives, any other peer may be a joiner too.
                    if peer_addr != host_addr {
                        endpoint.await_joiner();
                    }
                    self.player_reg.remotes.insert(peer_addr, endpoint);
                },
                PlayerType::Spectator(peer_addr) => {
                    let endpoint = self.create_endpoint(
                        handles,
                        peer_addr.clone(),
                        self.num_players,
                        DesyncDetection::Off,
                        0,
                    )?;
                    self.player_reg.spectators.insert(peer_addr, endpoint);
                },
                PlayerType::Local => (),
            }
        }

        let hot_join = crate::sessions::p2p_session::HotJoinConfig {
            // The joiner learns the dead slots from its snapshot (#1049). A reservation kept here
            // would freeze the slot's queue, and the snapshot apply would fail after the mesh had
            // committed the join (#1058).
            reserved_slots: std::collections::BTreeSet::new(),
            accept_hot_join: false,
            joiner: Some(crate::sessions::p2p_session::JoinerStateInit {
                local_handle,
                host_addr,
                npeer,
            }),
            serve_timeout_polls: self.hot_join_serve_timeout_polls,
            max_snapshot_wire_bytes: self.hot_join_max_snapshot_wire_bytes,
            ack_resends: self.hot_join_ack_resends,
        };

        P2PSession::<T>::new(
            self.num_players,
            self.max_prediction,
            Box::new(socket),
            self.player_reg,
            self.save_mode,
            self.desync_detection,
            self.input_delay,
            self.violation_observer,
            self.protocol_config,
            self.input_queue_config.queue_length,
            self.event_queue_size,
            self.recording,
            self.telemetry,
            self.disconnect_behavior,
            hot_join,
        )
    }

    /// Starts a [`SpectatorSession`], which receives all confirmed inputs from the host at
    /// `host_addr` and contributes none.
    ///
    /// To follow several peers at once, see
    /// [`start_spectator_session_multi`](Self::start_spectator_session_multi).
    ///
    /// # Errors
    ///
    /// Returns the configuration, serialization or allocation error that prevented the start.
    pub fn start_spectator_session(
        self,
        host_addr: T::Address,
        socket: impl NonBlockingSocket<T::Address> + 'static,
    ) -> FortressResult<SpectatorSession<T>> {
        self.validate_spectator_config()?;

        let mut hosts = Vec::new();
        hosts
            .try_reserve_exact(1)
            .map_err(|_error| allocation_failed("spectator.hosts", 1))?;

        hosts.push(self.build_spectator_host(host_addr)?);

        SpectatorSession::new(
            self.num_players,
            Box::new(socket),
            hosts,
            self.spectator_config.buffer_size,
            self.spectator_config.max_frames_behind,
            self.spectator_config.catchup_speed,
            self.spectator_config.stream_delay,
            self.spectator_config.enable_rewind,
            self.violation_observer,
            self.event_queue_size,
        )
    }

    /// Starts a [`SpectatorSession`] that follows several peers ("hosts") of the same match, so
    /// that it survives losing some of them. Each host must have registered this spectator.
    ///
    /// The order of `host_addrs` is the priority: each frame comes from the first host that is
    /// synchronized and has not left. A host is compared with the others from the moment it
    /// synchronizes, also on frames that have already played if they are still buffered. If two
    /// hosts send different inputs for the same player and frame, the session reports a violation, emits [`FortressEvent::SpectatorDivergence`], and every later
    /// [`advance_frame`](SpectatorSession::advance_frame) returns
    /// [`FortressError::SpectatorDivergence`].
    ///
    /// A host that disconnects is removed and reported with [`FortressEvent::Disconnected`];
    /// [`SpectatorSession::num_hosts`] counts the rest. After the last one leaves, frames already
    /// buffered still play. Then [`advance_frame`](SpectatorSession::advance_frame) returns
    /// [`FortressError::SpectatorStreamEnded`].
    ///
    /// # Errors
    ///
    /// The host list is checked first: [`InvalidRequestKind::NoSpectatorHosts`] if it is empty,
    /// [`InvalidRequestKind::DuplicateSpectatorHost`] if an address repeats. Otherwise returns the
    /// configuration, serialization or allocation error that prevented the start.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::prelude::*;
    /// # use fortress_rollback::{InvalidRequestKind, Message};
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
    ///
    /// // An empty address list returns a structured error.
    /// let error = SessionBuilder::<TestConfig>::new()
    ///     .with_num_players(2)?
    ///     .start_spectator_session_multi(&[], DummySocket)
    ///     .err()
    ///     .ok_or(FortressError::NotSynchronized)?;
    /// assert!(matches!(
    ///     error,
    ///     FortressError::InvalidRequestStructured {
    ///         kind: InvalidRequestKind::NoSpectatorHosts
    ///     }
    /// ));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// [`FortressEvent::Disconnected`]: crate::FortressEvent::Disconnected
    /// [`FortressEvent::SpectatorDivergence`]: crate::FortressEvent::SpectatorDivergence
    /// [`SpectatorSession::num_hosts`]: crate::SpectatorSession::num_hosts
    pub fn start_spectator_session_multi(
        self,
        host_addrs: &[T::Address],
        socket: impl NonBlockingSocket<T::Address> + 'static,
    ) -> FortressResult<SpectatorSession<T>> {
        Self::validate_spectator_hosts(host_addrs)?;

        self.validate_spectator_config()?;

        let mut hosts = Vec::new();
        hosts
            .try_reserve_exact(host_addrs.len())
            .map_err(|_error| allocation_failed("spectator.hosts", host_addrs.len()))?;
        for host_addr in host_addrs {
            hosts.push(self.build_spectator_host(host_addr.clone())?);
        }

        SpectatorSession::new(
            self.num_players,
            Box::new(socket),
            hosts,
            self.spectator_config.buffer_size,
            self.spectator_config.max_frames_behind,
            self.spectator_config.catchup_speed,
            self.spectator_config.stream_delay,
            self.spectator_config.enable_rewind,
            self.violation_observer,
            self.event_queue_size,
        )
    }

    fn validate_spectator_hosts(host_addrs: &[T::Address]) -> FortressResult<()> {
        if host_addrs.is_empty() {
            return Err(InvalidRequestKind::NoSpectatorHosts.into());
        }

        let mut indexed_hosts = Vec::new();
        indexed_hosts
            .try_reserve_exact(host_addrs.len())
            .map_err(|_error| {
                allocation_failed("spectator.host_address_validation", host_addrs.len())
            })?;
        indexed_hosts.extend(host_addrs.iter().enumerate());
        indexed_hosts.sort_unstable_by(|(left_index, left_addr), (right_index, right_addr)| {
            left_addr
                .cmp(right_addr)
                .then_with(|| left_index.cmp(right_index))
        });

        let earliest_duplicate = indexed_hosts
            .windows(2)
            .filter_map(|adjacent_hosts| {
                let [(first_index, first_addr), (duplicate_index, duplicate_addr)] = adjacent_hosts
                else {
                    return None;
                };
                (first_addr == duplicate_addr).then_some((*first_index, *duplicate_index))
            })
            .min_by_key(|(_first_index, duplicate_index)| *duplicate_index);

        if let Some((first_index, duplicate_index)) = earliest_duplicate {
            return Err(InvalidRequestKind::DuplicateSpectatorHost {
                first_index,
                duplicate_index,
            }
            .into());
        }

        Ok(())
    }

    fn build_spectator_host(&self, host_addr: T::Address) -> FortressResult<UdpProtocol<T>> {
        let mut handles = Vec::new();
        handles
            .try_reserve_exact(self.num_players)
            .map_err(|_error| {
                allocation_failed("spectator.host_player_handles", self.num_players)
            })?;
        for handle in (0..self.num_players).map(PlayerHandle::new) {
            handles.push(handle);
        }

        let mut host = UdpProtocol::new(
            handles,
            host_addr,
            self.num_players,
            1, // sizes a send buffer a spectator never uses: it sends no inputs
            self.max_prediction,
            // See `create_endpoint` for the zero queue length.
            0,
            self.disconnect_timeout,
            self.disconnect_notify_start,
            self.fps,
            DesyncDetection::Off,
            self.sync_config,
            self.protocol_config.clone(),
            self.time_sync_config,
        )?;
        // The session merges each host's connect-status gossip from its input events (#899).
        host.enable_input_connect_status_snapshots();
        host.synchronize()?;
        Ok(host)
    }

    /// Starts a [`SyncTestSession`], which checks that your game is deterministic. Once past the
    /// check distance, each frame it rolls back [`check_distance`](Self::with_check_distance)
    /// frames, resimulates them, and compares the new checksums with the originals.
    ///
    /// All players are local, so no players need to be registered. Set the input delay on this
    /// builder. A check distance below 2 never saves a frame twice, so it compares nothing.
    ///
    /// # Errors
    /// - Returns a configuration error if the input queue, input delay or prediction window is out
    ///   of range.
    /// - Returns [`InvalidRequestKind::CheckDistanceTooLarge`] unless the check distance is less
    ///   than the prediction window.
    /// - Returns an allocation error if the session cannot be created.
    pub fn start_synctest_session(self) -> Result<SyncTestSession<T>, FortressError> {
        self.validate_synctest_config()?;

        if self.check_dist >= self.max_prediction {
            return Err(InvalidRequestKind::CheckDistanceTooLarge {
                check_dist: self.check_dist,
                max_prediction: self.max_prediction,
            }
            .into());
        }

        SyncTestSession::try_with_queue_length(
            self.num_players,
            self.max_prediction,
            self.check_dist,
            self.input_delay,
            self.violation_observer,
            self.input_queue_config.queue_length,
        )
    }

    /// Starts a [`ReplaySession`], which plays the recorded inputs back frame by frame through
    /// [`advance_frame`](crate::Session::advance_frame). It needs no network, saves, loads or local
    /// input.
    ///
    /// Only the event-queue size and the violation observer of this builder are used.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::prelude::*;
    /// # use fortress_rollback::{Replay, ReplayMetadata};
    /// # use std::net::SocketAddr;
    /// # #[derive(Debug)]
    /// # struct TestConfig;
    /// # impl Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let replay = Replay::<u8> {
    ///     num_players: 2,
    ///     frames: vec![vec![0, 0]; 10],
    ///     checksums: vec![None; 10],
    ///     metadata: ReplayMetadata {
    ///         library_version: env!("CARGO_PKG_VERSION").to_string(),
    ///         num_players: 2,
    ///         total_frames: 10,
    ///         skipped_frames: 0,
    ///     },
    /// };
    /// let session = SessionBuilder::<TestConfig>::new()
    ///     .start_replay_session(replay)?;
    /// assert!(!session.is_complete());
    /// # Ok::<(), fortress_rollback::FortressError>(())
    /// ```
    ///
    /// [`Replay`]: crate::replay::Replay
    /// [`ReplaySession`]: crate::ReplaySession
    ///
    /// # Errors
    ///
    /// Returns an error if the replay fails [`Replay::validate`] or the event queue cannot be
    /// reserved.
    pub fn start_replay_session(
        self,
        replay: Replay<T::Input>,
    ) -> crate::FortressResult<ReplaySession<T>> {
        ReplaySession::new_with_options(
            replay,
            false,
            self.event_queue_size,
            self.violation_observer,
        )
    }

    /// Starts a [`ReplaySession`] that also checks for non-determinism.
    ///
    /// The session emits a [`FortressRequest::SaveGameState`] request before each
    /// [`FortressRequest::AdvanceFrame`], so the application can supply a checksum. If it differs
    /// from the one in the replay, the session emits [`FortressEvent::ReplayDesync`] with the frame
    /// and both checksums.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::prelude::*;
    /// # use fortress_rollback::{Replay, ReplayMetadata};
    /// # use std::net::SocketAddr;
    /// # #[derive(Debug)]
    /// # struct TestConfig;
    /// # impl Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let replay = Replay::<u8> {
    ///     num_players: 2,
    ///     frames: vec![vec![0, 0]; 10],
    ///     checksums: vec![Some(0x1234); 10],
    ///     metadata: ReplayMetadata {
    ///         library_version: env!("CARGO_PKG_VERSION").to_string(),
    ///         num_players: 2,
    ///         total_frames: 10,
    ///         skipped_frames: 0,
    ///     },
    /// };
    /// let session = SessionBuilder::<TestConfig>::new()
    ///     .start_replay_session_with_validation(replay)?;
    /// assert!(!session.is_complete());
    /// # Ok::<(), fortress_rollback::FortressError>(())
    /// ```
    ///
    /// [`Replay`]: crate::replay::Replay
    /// [`ReplaySession`]: crate::ReplaySession
    /// [`FortressRequest::SaveGameState`]: crate::FortressRequest::SaveGameState
    /// [`FortressRequest::AdvanceFrame`]: crate::FortressRequest::AdvanceFrame
    /// [`FortressEvent::ReplayDesync`]: crate::FortressEvent::ReplayDesync
    ///
    /// # Errors
    ///
    /// Returns an error if the replay fails [`Replay::validate`] or the event queue cannot be
    /// reserved.
    pub fn start_replay_session_with_validation(
        self,
        replay: Replay<T::Input>,
    ) -> crate::FortressResult<ReplaySession<T>> {
        ReplaySession::new_with_options(
            replay,
            true,
            self.event_queue_size,
            self.violation_observer,
        )
    }

    /// `queue_length` is the input-queue length that the handshake compares. A spectator link
    /// passes `0`, which also leaves the pending-output limit (#1044) and the slots (#1195) out of
    /// the comparison.
    fn create_endpoint(
        &self,
        handles: Vec<PlayerHandle>,
        peer_addr: T::Address,
        local_players: usize,
        desync_detection: DesyncDetection,
        queue_length: usize,
    ) -> Result<UdpProtocol<T>, FortressError> {
        let mut endpoint = UdpProtocol::new(
            handles,
            peer_addr,
            self.num_players,
            local_players,
            self.max_prediction,
            queue_length,
            self.disconnect_timeout,
            self.disconnect_notify_start,
            self.fps,
            desync_detection,
            self.sync_config,
            self.protocol_config.clone(),
            self.time_sync_config,
        )?;
        if queue_length != 0 {
            endpoint.compare_slots(&self.player_reg.local_player_handles());
        }
        #[cfg(feature = "trace-validation")]
        if let Some(capacity) = self.handshake_trace_capacity {
            endpoint.activate_handshake_trace(capacity)?;
        }
        endpoint.synchronize()?;
        Ok(endpoint)
    }
}

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;
