//! Replay playback session for deterministic match replay.
//!
//! [`ReplaySession`] plays back a recorded [`Replay`] frame by frame,
//! returning the confirmed inputs from each frame without requiring
//! network communication, save/load, or local input.
//!
//! # Example
//!
//! ```
//! use fortress_rollback::replay::{Replay, ReplayMetadata};
//! use fortress_rollback::sessions::replay_session::ReplaySession;
//! use fortress_rollback::Session;
//! use serde::{Deserialize, Serialize};
//! use std::net::SocketAddr;
//!
//! #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
//! struct MyInput { buttons: u8 }
//!
//! #[derive(Debug)]
//! struct ReplayConfig;
//! impl fortress_rollback::Config for ReplayConfig {
//!     type Input = MyInput;
//!     type State = Vec<u8>;
//!     type Address = SocketAddr;
//! }
//!
//! let replay = Replay {
//!     num_players: 2,
//!     frames: vec![
//!         vec![MyInput { buttons: 1 }, MyInput { buttons: 2 }],
//!         vec![MyInput { buttons: 3 }, MyInput { buttons: 4 }],
//!     ],
//!     checksums: vec![None; 2],
//!     metadata: ReplayMetadata {
//!         library_version: env!("CARGO_PKG_VERSION").to_string(),
//!         num_players: 2,
//!         total_frames: 2,
//!         skipped_frames: 0,
//!     },
//! };
//!
//! let mut session = ReplaySession::<ReplayConfig>::new(replay)?;
//! assert!(!session.is_complete());
//!
//! // Advance through each frame
//! let requests = session.advance_frame()?;
//! assert_eq!(requests.len(), 1); // One AdvanceFrame request
//! assert!(!session.is_complete());
//!
//! let requests = session.advance_frame()?;
//! assert_eq!(requests.len(), 1);
//! assert!(session.is_complete());
//! # Ok::<(), fortress_rollback::FortressError>(())
//! ```
//!
//! [`Replay`]: crate::replay::Replay
//! [`ReplaySession`]: crate::sessions::replay_session::ReplaySession

use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;

use crate::error::allocation_failed;
use crate::replay::Replay;
use crate::sessions::builder::DEFAULT_EVENT_QUEUE_SIZE;
use crate::sessions::event_drain::enqueue_event_bounded;
use crate::sessions::session_trait::Session;
use crate::sync_layer::GameStateCell;
use crate::telemetry::{ViolationKind, ViolationObserver, ViolationSeverity};
use crate::{
    report_violation_to, Config, EventDrain, FortressError, FortressEvent, FortressRequest,
    FortressResult, Frame, InputStatus, InputVec, InvalidRequestKind, PlayerHandle, RequestVec,
    SessionMetrics, SessionState,
};

/// A session that plays back a recorded [`Replay`] deterministically.
///
/// This session type reads pre-recorded inputs from a [`Replay`] and
/// returns them as [`FortressRequest::AdvanceFrame`] requests, one frame
/// at a time. It does not require network communication, save/load
/// operations, or local input.
///
/// # Not Supported
///
/// Since replay sessions play back pre-recorded data:
/// - [`add_local_input`](Session::add_local_input) returns a "not supported" error
/// - [`local_player_handle_required`](Session::local_player_handle_required) returns a "not supported" error
/// - [`poll_remote_clients`](Session::poll_remote_clients) is a no-op
///
/// # Example
///
/// ```
/// use fortress_rollback::replay::{Replay, ReplayMetadata};
/// use fortress_rollback::sessions::replay_session::ReplaySession;
/// use fortress_rollback::{Config, Session, Frame};
/// use serde::{Deserialize, Serialize};
/// use std::net::SocketAddr;
///
/// #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
/// struct Input(u8);
///
/// #[derive(Debug)]
/// struct Cfg;
/// impl Config for Cfg {
///     type Input = Input;
///     type State = ();
///     type Address = SocketAddr;
/// }
///
/// let replay = Replay {
///     num_players: 1,
///     frames: vec![vec![Input(42)]],
///     checksums: vec![None],
///     metadata: ReplayMetadata {
///         library_version: String::new(),
///         num_players: 1,
///         total_frames: 1,
///         skipped_frames: 0,
///     },
/// };
///
/// let mut session = ReplaySession::<Cfg>::new(replay)?;
/// assert_eq!(session.current_frame(), Frame::NULL);
/// assert_eq!(session.total_frames(), 1);
///
/// let requests = session.advance_frame()?;
/// assert_eq!(session.current_frame(), Frame::new(0));
/// assert!(session.is_complete());
/// # Ok::<(), fortress_rollback::FortressError>(())
/// ```
///
/// [`Replay`]: crate::replay::Replay
pub struct ReplaySession<T>
where
    T: Config,
{
    /// The replay data being played back.
    replay: Replay<T::Input>,
    /// The current frame index. Starts at NULL (-1) and increments on advance.
    current_frame: Frame,
    /// Event queue for desync detection and other events.
    event_queue: VecDeque<FortressEvent<T>>,
    /// Hard event-queue bound, configured by `SessionBuilder` or the shared
    /// default for direct constructors.
    max_event_queue_size: usize,
    /// Event overflow counters and high-water mark.
    metrics: SessionMetrics,
    /// Whether this drain gap already reported its rate-limited overflow warning.
    event_discard_warned: bool,
    /// Optional session-specific violation observer supplied by the builder.
    violation_observer: Option<Arc<dyn ViolationObserver>>,
    /// Whether checksum validation is enabled.
    validate_checksums: bool,
    /// Pending validation cell from the previous frame's `SaveGameState` request.
    /// Stored as `(frame, cell)` so we can compare the checksum after the user
    /// has filled the cell.
    pending_validation: Option<(Frame, GameStateCell<T::State>)>,
}

impl<T: Config> ReplaySession<T> {
    /// Creates a new [`ReplaySession`] from a recorded [`Replay`].
    ///
    /// The session starts at [`Frame::NULL`] and will advance through each
    /// recorded frame when [`advance_frame`](Session::advance_frame) is called.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::replay::{Replay, ReplayMetadata};
    /// use fortress_rollback::sessions::replay_session::ReplaySession;
    /// use fortress_rollback::{Config, Frame};
    /// use serde::{Deserialize, Serialize};
    /// use std::net::SocketAddr;
    ///
    /// #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
    /// struct Input(u8);
    ///
    /// #[derive(Debug)]
    /// struct Cfg;
    /// impl Config for Cfg {
    ///     type Input = Input;
    ///     type State = ();
    ///     type Address = SocketAddr;
    /// }
    ///
    /// let replay = Replay {
    ///     num_players: 1,
    ///     frames: vec![vec![Input(0)]],
    ///     checksums: vec![None],
    ///     metadata: ReplayMetadata {
    ///         library_version: String::new(),
    ///         num_players: 1,
    ///         total_frames: 1,
    ///         skipped_frames: 0,
    ///     },
    /// };
    ///
    /// let session = ReplaySession::<Cfg>::new(replay)?;
    /// assert_eq!(session.current_frame(), Frame::NULL);
    /// # Ok::<(), fortress_rollback::FortressError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns an error if the replay fails internal consistency validation
    /// (see [`Replay::validate`]) or the default event queue cannot be reserved.
    pub fn new(replay: Replay<T::Input>) -> FortressResult<Self> {
        Self::new_with_options(replay, false, DEFAULT_EVENT_QUEUE_SIZE, None)
    }

    /// Creates a new [`ReplaySession`] with checksum validation enabled.
    ///
    /// When validation is enabled, the session emits [`FortressRequest::SaveGameState`]
    /// requests before each [`FortressRequest::AdvanceFrame`], allowing the application
    /// to compute checksums. These checksums are compared against the checksums stored
    /// in the replay to detect non-determinism.
    ///
    /// If a mismatch is detected, a [`FortressEvent::ReplayDesync`] event is emitted
    /// with the frame number and both checksums.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::replay::{Replay, ReplayMetadata};
    /// use fortress_rollback::sessions::replay_session::ReplaySession;
    /// use fortress_rollback::{Config, Frame, Session, FortressRequest};
    /// use serde::{Deserialize, Serialize};
    /// use std::net::SocketAddr;
    ///
    /// #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
    /// struct Input(u8);
    ///
    /// #[derive(Debug)]
    /// struct Cfg;
    /// impl Config for Cfg {
    ///     type Input = Input;
    ///     type State = ();
    ///     type Address = SocketAddr;
    /// }
    ///
    /// let replay = Replay {
    ///     num_players: 1,
    ///     frames: vec![vec![Input(0)]],
    ///     checksums: vec![Some(0xABCD)],
    ///     metadata: ReplayMetadata {
    ///         library_version: String::new(),
    ///         num_players: 1,
    ///         total_frames: 1,
    ///         skipped_frames: 0,
    ///     },
    /// };
    ///
    /// let mut session = ReplaySession::<Cfg>::new_with_validation(replay)?;
    /// let requests = session.advance_frame()?;
    /// // With validation, SaveGameState is emitted before AdvanceFrame
    /// assert_eq!(requests.len(), 2);
    /// assert!(matches!(requests[0], FortressRequest::SaveGameState { .. }));
    /// assert!(matches!(requests[1], FortressRequest::AdvanceFrame { .. }));
    /// # Ok::<(), fortress_rollback::FortressError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns an error if the replay fails internal consistency validation
    /// (see [`Replay::validate`]) or the default event queue cannot be reserved.
    pub fn new_with_validation(replay: Replay<T::Input>) -> FortressResult<Self> {
        Self::new_with_options(replay, true, DEFAULT_EVENT_QUEUE_SIZE, None)
    }

    /// Shared construction tail for public direct constructors and builder paths.
    pub(crate) fn new_with_options(
        replay: Replay<T::Input>,
        validate_checksums: bool,
        max_event_queue_size: usize,
        violation_observer: Option<Arc<dyn ViolationObserver>>,
    ) -> FortressResult<Self> {
        replay.validate()?;
        let mut event_queue = VecDeque::new();
        event_queue
            .try_reserve_exact(max_event_queue_size)
            .map_err(|_err| allocation_failed("replay.event_queue", max_event_queue_size))?;
        Ok(Self {
            replay,
            current_frame: Frame::NULL,
            event_queue,
            max_event_queue_size,
            metrics: SessionMetrics::new(),
            event_discard_warned: false,
            violation_observer,
            validate_checksums,
            pending_validation: None,
        })
    }

    /// Checks and resolves any pending validation from the previous frame.
    ///
    /// If a [`FortressRequest::SaveGameState`] was issued on the previous frame,
    /// this compares the checksum stored in the cell by the application against
    /// the replay's recorded checksum. On mismatch, a [`FortressEvent::ReplayDesync`]
    /// event is enqueued.
    fn check_pending_validation(&mut self) {
        if let Some((prev_frame, cell)) = self.pending_validation.take() {
            let prev_index = prev_frame.try_as_usize().ok();
            let replay_checksum = prev_index
                .and_then(|idx| self.replay.checksums.get(idx).copied())
                .flatten();
            let actual_checksum = cell.checksum();

            if let (Some(expected), Some(actual)) = (replay_checksum, actual_checksum) {
                if expected != actual {
                    self.enqueue_event(FortressEvent::ReplayDesync {
                        frame: prev_frame,
                        expected_checksum: expected,
                        actual_checksum: actual,
                    });
                }
            }
        }
    }

    /// Returns `true` when a pending validation can be resolved immediately.
    ///
    /// This method is used by [`events`](Self::events) to make final-frame
    /// desyncs observable in the common `while !is_complete()` loop pattern
    /// without requiring an additional failing [`advance_frame`](Self::advance_frame)
    /// call.
    fn pending_validation_ready_to_check(&self) -> bool {
        let Some((prev_frame, cell)) = self.pending_validation.as_ref() else {
            return false;
        };

        let prev_index = prev_frame.try_as_usize().ok();
        let replay_checksum = prev_index
            .and_then(|idx| self.replay.checksums.get(idx).copied())
            .flatten();

        replay_checksum.is_none() || cell.checksum().is_some()
    }

    /// Returns `true` if checksum validation mode is enabled.
    ///
    /// When validating, [`advance_frame`](Session::advance_frame) emits
    /// [`FortressRequest::SaveGameState`] requests so the application can
    /// provide checksums for comparison against the replay recording.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::replay::{Replay, ReplayMetadata};
    /// # use fortress_rollback::sessions::replay_session::ReplaySession;
    /// # use fortress_rollback::Config;
    /// # use serde::{Deserialize, Serialize};
    /// # use std::net::SocketAddr;
    /// # #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
    /// # struct Input(u8);
    /// # #[derive(Debug)]
    /// # struct Cfg;
    /// # impl Config for Cfg {
    /// #     type Input = Input;
    /// #     type State = ();
    /// #     type Address = SocketAddr;
    /// # }
    /// let replay = Replay {
    ///     num_players: 1,
    ///     frames: vec![vec![Input(0)]],
    ///     checksums: vec![Some(0x1234)],
    ///     metadata: ReplayMetadata {
    ///         library_version: String::new(),
    ///         num_players: 1,
    ///         total_frames: 1,
    ///         skipped_frames: 0,
    ///     },
    /// };
    /// let normal = ReplaySession::<Cfg>::new(replay.clone())?;
    /// assert!(!normal.is_validating());
    ///
    /// let validating = ReplaySession::<Cfg>::new_with_validation(replay)?;
    /// assert!(validating.is_validating());
    /// # Ok::<(), fortress_rollback::FortressError>(())
    /// ```
    #[must_use]
    pub fn is_validating(&self) -> bool {
        self.validate_checksums
    }

    /// Returns the current frame of the replay session.
    ///
    /// Starts at [`Frame::NULL`] before the first [`advance_frame`](Session::advance_frame)
    /// call. After the first advance, it will be `Frame::new(0)`.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::replay::{Replay, ReplayMetadata};
    /// # use fortress_rollback::sessions::replay_session::ReplaySession;
    /// # use fortress_rollback::{Config, Frame, Session};
    /// # use serde::{Deserialize, Serialize};
    /// # use std::net::SocketAddr;
    /// # #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
    /// # struct Input(u8);
    /// # #[derive(Debug)]
    /// # struct Cfg;
    /// # impl Config for Cfg {
    /// #     type Input = Input;
    /// #     type State = ();
    /// #     type Address = SocketAddr;
    /// # }
    /// let replay = Replay {
    ///     num_players: 1,
    ///     frames: vec![vec![Input(0)]],
    ///     checksums: vec![None],
    ///     metadata: ReplayMetadata {
    ///         library_version: String::new(),
    ///         num_players: 1,
    ///         total_frames: 1,
    ///         skipped_frames: 0,
    ///     },
    /// };
    /// let mut session = ReplaySession::<Cfg>::new(replay)?;
    /// assert_eq!(session.current_frame(), Frame::NULL);
    /// let _ = session.advance_frame()?;
    /// assert_eq!(session.current_frame(), Frame::new(0));
    /// # Ok::<(), fortress_rollback::FortressError>(())
    /// ```
    #[must_use]
    pub fn current_frame(&self) -> Frame {
        self.current_frame
    }

    /// Returns the total number of frames in the replay.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::replay::{Replay, ReplayMetadata};
    /// # use fortress_rollback::sessions::replay_session::ReplaySession;
    /// # use fortress_rollback::Config;
    /// # use serde::{Deserialize, Serialize};
    /// # use std::net::SocketAddr;
    /// # #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
    /// # struct Input(u8);
    /// # #[derive(Debug)]
    /// # struct Cfg;
    /// # impl Config for Cfg {
    /// #     type Input = Input;
    /// #     type State = ();
    /// #     type Address = SocketAddr;
    /// # }
    /// let replay = Replay {
    ///     num_players: 1,
    ///     frames: vec![vec![Input(0)]; 100],
    ///     checksums: vec![None; 100],
    ///     metadata: ReplayMetadata {
    ///         library_version: String::new(),
    ///         num_players: 1,
    ///         total_frames: 100,
    ///         skipped_frames: 0,
    ///     },
    /// };
    /// let session = ReplaySession::<Cfg>::new(replay)?;
    /// assert_eq!(session.total_frames(), 100);
    /// # Ok::<(), fortress_rollback::FortressError>(())
    /// ```
    #[must_use]
    pub fn total_frames(&self) -> usize {
        self.replay.total_frames()
    }

    /// Returns `true` if all frames in the replay have been played back.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::replay::{Replay, ReplayMetadata};
    /// # use fortress_rollback::sessions::replay_session::ReplaySession;
    /// # use fortress_rollback::{Config, Session};
    /// # use serde::{Deserialize, Serialize};
    /// # use std::net::SocketAddr;
    /// # #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
    /// # struct Input(u8);
    /// # #[derive(Debug)]
    /// # struct Cfg;
    /// # impl Config for Cfg {
    /// #     type Input = Input;
    /// #     type State = ();
    /// #     type Address = SocketAddr;
    /// # }
    /// let replay = Replay {
    ///     num_players: 1,
    ///     frames: vec![vec![Input(0)]],
    ///     checksums: vec![None],
    ///     metadata: ReplayMetadata {
    ///         library_version: String::new(),
    ///         num_players: 1,
    ///         total_frames: 1,
    ///         skipped_frames: 0,
    ///     },
    /// };
    /// let mut session = ReplaySession::<Cfg>::new(replay)?;
    /// assert!(!session.is_complete());
    /// let _ = session.advance_frame()?;
    /// assert!(session.is_complete());
    /// # Ok::<(), fortress_rollback::FortressError>(())
    /// ```
    #[must_use]
    pub fn is_complete(&self) -> bool {
        // current_frame starts at NULL (-1). After advancing through all frames,
        // current_frame will be total_frames - 1 (0-indexed).
        let total = self.replay.total_frames();
        if total == 0 {
            return true;
        }
        // current_frame is the last frame we advanced to (0-indexed).
        // If it equals total_frames - 1, we have played all frames.
        self.current_frame.as_i32() >= 0
            && self
                .current_frame
                .try_as_usize()
                .is_ok_and(|f| f + 1 >= total)
    }

    /// Returns a reference to the underlying [`Replay`].
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::replay::{Replay, ReplayMetadata};
    /// # use fortress_rollback::sessions::replay_session::ReplaySession;
    /// # use fortress_rollback::Config;
    /// # use serde::{Deserialize, Serialize};
    /// # use std::net::SocketAddr;
    /// # #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
    /// # struct Input(u8);
    /// # #[derive(Debug)]
    /// # struct Cfg;
    /// # impl Config for Cfg {
    /// #     type Input = Input;
    /// #     type State = ();
    /// #     type Address = SocketAddr;
    /// # }
    /// let replay = Replay {
    ///     num_players: 2,
    ///     frames: vec![],
    ///     checksums: vec![],
    ///     metadata: ReplayMetadata {
    ///         library_version: String::new(),
    ///         num_players: 2,
    ///         total_frames: 0,
    ///         skipped_frames: 0,
    ///     },
    /// };
    /// let session = ReplaySession::<Cfg>::new(replay)?;
    /// assert_eq!(session.replay().num_players, 2);
    /// # Ok::<(), fortress_rollback::FortressError>(())
    /// ```
    #[must_use]
    pub fn replay(&self) -> &Replay<T::Input> {
        &self.replay
    }

    /// Returns the local player handle.
    ///
    /// Replay sessions do not have a local player, so this always returns a
    /// "not supported" error.
    ///
    /// # Errors
    ///
    /// Always returns [`InvalidRequestKind::NotSupported`].
    #[must_use = "returns the local player handle which should be used"]
    pub fn local_player_handle_required(&self) -> FortressResult<PlayerHandle> {
        Err(InvalidRequestKind::NotSupported {
            operation: "local_player_handle_required",
        }
        .into())
    }

    /// Adds local input for the given player.
    ///
    /// Replay sessions play back pre-recorded data, so this always returns a
    /// "not supported" error.
    ///
    /// # Errors
    ///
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

    /// Returns all events that happened since last queried for events.
    ///
    /// Replay validation events use the same configured hard bound as P2P and
    /// spectator sessions: evict the oldest queued routine first; otherwise
    /// discard an incoming routine or replace the oldest durable with an incoming
    /// durable. Replay currently emits only durable `ReplayDesync` events, so an
    /// arrival at capacity replaces and records the oldest mismatch in [`metrics`](Self::metrics).
    ///
    /// When replay validation is enabled and playback has completed, this method
    /// also flushes any final pending checksum validation that is ready. This makes
    /// last-frame desyncs observable for the common `while !is_complete()` loop
    /// pattern without requiring an additional failing `advance_frame()` call.
    #[must_use = "events should be handled to react to session state changes"]
    pub fn events(&mut self) -> EventDrain<'_, T> {
        // A drain starts a fresh overflow episode. Re-arm before resolving the
        // final pending checksum because that resolution may itself enqueue.
        self.event_discard_warned = false;
        if self.is_complete() && self.pending_validation_ready_to_check() {
            self.check_pending_validation();
        }
        EventDrain::from_drain(self.event_queue.drain(..))
    }

    /// Returns cumulative replay-session metrics.
    ///
    /// Replay sessions populate the bounded event-queue high-water and discard
    /// counters. Rollback, pacing, network, and checksum-comparison counters stay
    /// at zero because replay playback has no network rollback loop.
    pub fn metrics(&self) -> SessionMetrics {
        self.metrics
    }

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
                "replay event queue overflow at capacity: evicting the oldest queued routine \
                 first; otherwise discarding an incoming routine or replacing the oldest durable \
                 with an incoming durable (queue cap {}); drain events during validation or raise \
                 the event-queue size to avoid losing notifications. See \
                 SessionMetrics::events_discarded_total for the running count",
                self.max_event_queue_size
            );
        }
    }

    /// Returns the current session state.
    ///
    /// Always returns [`SessionState::Running`] since replay sessions
    /// do not require synchronization.
    #[must_use]
    pub fn current_state(&self) -> SessionState {
        SessionState::Running
    }

    /// Advances the replay by one frame, returning the recorded inputs.
    ///
    /// Returns a single [`FortressRequest::AdvanceFrame`] containing the
    /// confirmed inputs for the next frame. Returns an error if there are
    /// no more frames to play back.
    ///
    /// # Errors
    ///
    /// Returns [`FortressError::InvalidFrameStructured`] if the replay
    /// has been fully played back.
    ///
    /// # Example
    ///
    /// ```
    /// # use fortress_rollback::replay::{Replay, ReplayMetadata};
    /// # use fortress_rollback::sessions::replay_session::ReplaySession;
    /// # use fortress_rollback::{Config, Session, FortressRequest};
    /// # use serde::{Deserialize, Serialize};
    /// # use std::net::SocketAddr;
    /// # #[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
    /// # struct Input(u8);
    /// # #[derive(Debug)]
    /// # struct Cfg;
    /// # impl Config for Cfg {
    /// #     type Input = Input;
    /// #     type State = ();
    /// #     type Address = SocketAddr;
    /// # }
    /// let replay = Replay {
    ///     num_players: 1,
    ///     frames: vec![vec![Input(42)]],
    ///     checksums: vec![None],
    ///     metadata: ReplayMetadata {
    ///         library_version: String::new(),
    ///         num_players: 1,
    ///         total_frames: 1,
    ///         skipped_frames: 0,
    ///     },
    /// };
    /// let mut session = ReplaySession::<Cfg>::new(replay)?;
    /// let requests = session.advance_frame()?;
    /// assert_eq!(requests.len(), 1);
    /// # Ok::<(), fortress_rollback::FortressError>(())
    /// ```
    #[must_use = "FortressRequests must be processed to advance the game state"]
    pub fn advance_frame(&mut self) -> FortressResult<RequestVec<T>> {
        // Always check pending validation from the previous frame first,
        // even if the replay is exhausted. This ensures the last frame's
        // checksum is validated when the caller either makes the final
        // advance_frame() call (which returns an error after validation runs)
        // or drains events() after completion.
        self.check_pending_validation();

        let next_frame = self.current_frame.next()?;
        let frame_index = next_frame.try_as_usize()?;

        let frame_inputs =
            self.replay
                .frames
                .get(frame_index)
                .ok_or(FortressError::InvalidFrameStructured {
                    frame: next_frame,
                    reason: crate::InvalidFrameReason::ReplayExhausted {
                        last_frame: self.current_frame,
                    },
                })?;

        let mut inputs = InputVec::new();
        inputs
            .try_reserve(frame_inputs.len())
            .map_err(|_err| allocation_failed("replay_session.inputs", frame_inputs.len()))?;
        for input in frame_inputs {
            inputs.push((*input, InputStatus::Confirmed));
        }

        self.current_frame = next_frame;

        let mut requests = RequestVec::new();

        if self.validate_checksums {
            let cell = GameStateCell::<T::State>::default();
            requests.push(FortressRequest::SaveGameState {
                cell: cell.clone(),
                frame: next_frame,
            });
            self.pending_validation = Some((next_frame, cell));
        }

        requests.push(FortressRequest::AdvanceFrame { inputs });
        Ok(requests)
    }
}

impl<T: Config> Session<T> for ReplaySession<T> {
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
}

impl<T: Config> fmt::Debug for ReplaySession<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReplaySession")
            .field("current_frame", &self.current_frame)
            .field("total_frames", &self.replay.total_frames())
            .field("is_complete", &self.is_complete())
            .field("num_players", &self.replay.num_players)
            .field("validate_checksums", &self.validate_checksums)
            .field(
                "pending_validation_frame",
                &self.pending_validation.as_ref().map(|(frame, _)| *frame),
            )
            .field(
                "pending_validation_ready",
                &self.pending_validation_ready_to_check(),
            )
            .finish_non_exhaustive()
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
