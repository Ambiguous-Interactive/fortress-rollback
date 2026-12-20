use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::Arc;

use crate::error::{allocation_failed, FortressError, InternalErrorKind, InvalidRequestKind};
use crate::frame_info::PlayerInput;
use crate::network::messages::ConnectionStatus;
use crate::report_violation;
use crate::sessions::config::SaveMode;
use crate::sessions::event_drain::EventDrain;
use crate::sessions::session_trait::Session;
use crate::sync_layer::{RollbackCheckpoint, SyncLayer};
use crate::telemetry::{ViolationKind, ViolationObserver, ViolationSeverity};
use crate::{
    Config, FortressEvent, FortressRequest, FortressResult, Frame, HandleVec, PlayerHandle,
    RequestVec,
};

/// During a [`SyncTestSession`], Fortress Rollback will simulate a rollback every frame and resimulate the last n states, where n is the given check distance.
///
/// The resimulated checksums will be compared with the original checksums and report if there was a mismatch.
///
/// This type implements the [`Session`] trait. The default implementations for
/// [`current_state`](Session::current_state) (returns [`SessionState::Running`]) and
/// [`poll_remote_clients`](Session::poll_remote_clients) (no-op) are used,
/// since sync tests have no network component.
///
/// [`Session`]: crate::Session
/// [`SessionState::Running`]: crate::SessionState::Running
pub struct SyncTestSession<T>
where
    T: Config,
{
    num_players: usize,
    max_prediction: usize,
    check_distance: usize,
    sync_layer: SyncLayer<T>,
    dummy_connect_status: Vec<ConnectionStatus>,
    checksum_history: BTreeMap<Frame, Option<u128>>,
    local_inputs: Vec<Option<PlayerInput<T::Input>>>,
    /// Pending events to be consumed via [`events()`](Self::events).
    event_queue: VecDeque<FortressEvent<T>>,
    /// Optional observer for specification violations.
    violation_observer: Option<Arc<dyn ViolationObserver>>,
    /// Reused across advances: every advance past `check_distance` rolls
    /// back, so a fresh checkpoint would allocate per frame above four
    /// players (#918).
    rollback_checkpoint: RollbackCheckpoint<T::Input>,
}

impl<T: Config> SyncTestSession<T> {
    /// Creates a new sync test session with the default queue length.
    ///
    /// Note: This function exists for backward compatibility.
    /// The main construction path uses `with_queue_length` via `SessionBuilder`.
    #[allow(dead_code)]
    pub(crate) fn new(
        num_players: usize,
        max_prediction: usize,
        check_distance: usize,
        input_delay: usize,
        violation_observer: Option<Arc<dyn ViolationObserver>>,
    ) -> Self {
        Self::with_queue_length(
            num_players,
            max_prediction,
            check_distance,
            input_delay,
            violation_observer,
            crate::input_queue::INPUT_QUEUE_LENGTH,
        )
    }

    pub(crate) fn with_queue_length(
        num_players: usize,
        max_prediction: usize,
        check_distance: usize,
        input_delay: usize,
        violation_observer: Option<Arc<dyn ViolationObserver>>,
        queue_length: usize,
    ) -> Self {
        // Route construction-time violations (e.g. a failed frame-delay setup)
        // to the configured observer, the same as runtime entry points do.
        let _violation_scope = violation_observer
            .as_ref()
            .map(|observer| crate::telemetry::push_violation_observer(Arc::clone(observer)));
        match Self::try_with_queue_length(
            num_players,
            max_prediction,
            check_distance,
            input_delay,
            violation_observer,
            queue_length,
        ) {
            Ok(session) => session,
            Err(error) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "Failed to create SyncTestSession: {}. Falling back to an empty internal session.",
                    error
                );
                Self {
                    num_players: 0,
                    max_prediction: 0,
                    check_distance,
                    sync_layer: SyncLayer::with_queue_length(
                        0,
                        0,
                        crate::input_queue::INPUT_QUEUE_LENGTH,
                    ),
                    dummy_connect_status: Vec::new(),
                    checksum_history: BTreeMap::new(),
                    local_inputs: Vec::new(),
                    event_queue: VecDeque::new(),
                    violation_observer: None,
                    rollback_checkpoint: RollbackCheckpoint::new(),
                }
            },
        }
    }

    pub(crate) fn try_with_queue_length(
        num_players: usize,
        max_prediction: usize,
        check_distance: usize,
        input_delay: usize,
        violation_observer: Option<Arc<dyn ViolationObserver>>,
        queue_length: usize,
    ) -> Result<Self, FortressError> {
        let mut dummy_connect_status = Vec::new();
        dummy_connect_status
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("synctest.dummy_connect_status", num_players))?;
        for _ in 0..num_players {
            dummy_connect_status.push(ConnectionStatus::default());
        }

        let mut local_inputs = Vec::new();
        local_inputs
            .try_reserve_exact(num_players)
            .map_err(|_err| allocation_failed("synctest.local_inputs", num_players))?;
        for _ in 0..num_players {
            local_inputs.push(None);
        }

        let mut sync_layer =
            SyncLayer::try_with_queue_length(num_players, max_prediction, queue_length)?;
        for i in 0..num_players {
            // This should never fail during construction as player handles are sequential and valid
            if let Err(e) = sync_layer.set_frame_delay(PlayerHandle::new(i), input_delay) {
                report_violation!(
                    ViolationSeverity::Critical,
                    ViolationKind::InternalError,
                    "Failed to set frame delay for player {} during session construction: {}",
                    i,
                    e
                );
            }
        }

        Ok(Self {
            num_players,
            max_prediction,
            check_distance,
            sync_layer,
            dummy_connect_status,
            checksum_history: BTreeMap::new(),
            local_inputs,
            event_queue: VecDeque::new(),
            violation_observer,
            rollback_checkpoint: RollbackCheckpoint::new(),
        })
    }

    /// Registers local input for a player for the current frame. This should be successfully called for every local player before calling [`advance_frame()`](Self::advance_frame).
    /// If this is called multiple times for the same player before advancing the frame, older given inputs will be overwritten.
    /// After [`advance_frame()`](Self::advance_frame) fails on the frame's final input assembly, the staged inputs are kept for the
    /// retry, but the frame simulates the inputs already queued for it: a different value staged before the retry is ignored (#933).
    /// In a sync test, all players are considered to be local, so you need to add input for all of them.
    ///
    /// # Errors
    /// - Returns a [`FortressError`] when the given handle is not valid (i.e. not between 0 and num_players).
    ///
    pub fn add_local_input(
        &mut self,
        player_handle: PlayerHandle,
        input: T::Input,
    ) -> Result<(), FortressError> {
        let _violation_scope = self.scoped_violation_observer();
        if !player_handle.is_valid_player_for(self.num_players) {
            return Err(InvalidRequestKind::InvalidLocalPlayerHandle {
                handle: player_handle,
                num_players: self.num_players,
            }
            .into());
        }
        let player_input = PlayerInput::<T::Input>::new(self.sync_layer.current_frame(), input);
        let local_inputs_len = self.local_inputs.len();
        let slot = self.local_inputs.get_mut(player_handle.as_usize()).ok_or(
            FortressError::InternalErrorStructured {
                kind: InternalErrorKind::IndexOutOfBounds(crate::error::IndexOutOfBounds {
                    name: "synctest.local_inputs",
                    index: player_handle.as_usize(),
                    length: local_inputs_len,
                }),
            },
        )?;
        *slot = Some(player_input);
        Ok(())
    }

    /// In a sync test, this will advance the state by a single frame and afterwards rollback `check_distance` amount of frames,
    /// resimulate and compare checksums with the original states. Returns an order-sensitive [`RequestVec`].
    /// You should fulfill all requests in the exact order they are provided. Failure to do so will result in incorrect game state, mismatched checksums, or errors returned from subsequent API calls.
    ///
    /// # Errors
    /// - Returns [`MismatchedChecksum`] if checksums don't match after resimulation.
    /// - Returns [`InvalidRequestKind::MissingLocalInput`] if a player has no
    ///   input for this frame.
    /// - Returns an internal error such as `SynchronizedInputsFailed` if the
    ///   rollback's re-simulation cannot assemble inputs, or an allocation
    ///   failure if the rollback checkpoint cannot be reserved. A failed
    ///   rollback leaves the session at the frame it started from (#918).
    ///
    /// [`RequestVec`]: crate::RequestVec
    /// [`MismatchedChecksum`]: FortressError::MismatchedChecksum
    #[must_use = "FortressRequests must be processed to advance the game state"]
    pub fn advance_frame(&mut self) -> FortressResult<RequestVec<T>> {
        let _violation_scope = self.scoped_violation_observer();
        // SmallVec inline capacity of 4 covers the typical case (save + advance)
        // without heap allocation. During rollback testing, it spills to the heap as needed.
        let mut requests = RequestVec::<T>::new();
        // An `Err` below drops every request built here, saves included, so a
        // failed final assembly restores this before returning (#933).
        let last_saved_at_entry = self.sync_layer.last_saved_frame();

        // if we advanced far enough into the game do comparisons and rollbacks
        let current_frame = self.sync_layer.current_frame();
        if self.check_distance > 0 && current_frame.as_i32() > self.check_distance as i32 {
            // compare checksums of older frames to our checksum history (where only
            // the first version of any checksum is recorded)
            //
            // The prune runs once per advance, not once per checked frame: within
            // this loop `sync_layer.current_frame()` is invariant, so per-frame
            // prunes would repeat an idempotent O(history) scan and turn the
            // window check into O(check_distance^2) BTreeMap work.
            let oldest_frame_to_check = self.prune_checksum_history();
            let newest_frame_to_check = current_frame.as_i32();
            // The common case is a fully consistent window: probe without
            // collecting so no mismatch vector is allocated per frame. On a
            // mismatch, construct a fresh full-window iterator to report every
            // inconsistent frame. `any` short-circuits and consumes its range;
            // re-running `checksums_consistent` is side-effect-idempotent for
            // frames already recorded this step (no save/load happens between
            // the two passes).
            let has_mismatch = (oldest_frame_to_check..=newest_frame_to_check)
                .any(|frame_to_check| !self.checksums_consistent(Frame::new(frame_to_check)));
            if has_mismatch {
                let mismatched_frames: Vec<_> = (oldest_frame_to_check..=newest_frame_to_check)
                    .filter(|&frame_to_check| {
                        !self.checksums_consistent(Frame::new(frame_to_check))
                    })
                    .map(Frame::new)
                    .collect();
                return Err(FortressError::MismatchedChecksum {
                    current_frame,
                    mismatched_frames,
                });
            }

            // simulate rollbacks according to the check_distance
            let frame_to = self.sync_layer.current_frame() - self.check_distance as i32;
            self.adjust_gamestate(frame_to, &mut requests)?;
        }

        // we require inputs for all players
        if self.num_players != self.local_inputs.len()
            || self.local_inputs.iter().any(Option::is_none)
        {
            return Err(InvalidRequestKind::MissingLocalInput.into());
        }
        // pass all inputs into the sync layer
        for (player, input) in self.local_inputs.iter().enumerate() {
            let input = match input {
                Some(input) => *input,
                None => return Err(InvalidRequestKind::MissingLocalInput.into()),
            };
            // send the input into the sync layer
            self.sync_layer
                .add_local_input(PlayerHandle::new(player), input);
        }
        // save the current frame in the synchronization layer
        // we can skip all the saving if the check_distance is 0
        if self.check_distance > 0 {
            requests.push(self.sync_layer.save_current_state());
        }

        // get the correct inputs for all players from the sync layer
        let inputs = match self
            .sync_layer
            .synchronized_inputs(&self.dummy_connect_status)
        {
            Some(inputs) => inputs,
            None => {
                report_violation!(
                    ViolationSeverity::Critical,
                    ViolationKind::InternalError,
                    "Failed to get synchronized inputs for frame {}",
                    self.sync_layer.current_frame()
                );
                // The frame did not advance and its save never reaches the
                // application. The staged inputs stay, so a retry re-adds
                // them; the queues keep the values already added for this
                // frame, as a P2P retry does after sending them (#933).
                self.sync_layer.forget_dropped_saves(last_saved_at_entry);
                return Err(FortressError::InternalErrorStructured {
                    kind: InternalErrorKind::SynchronizedInputsFailed {
                        frame: self.sync_layer.current_frame(),
                    },
                });
            },
        };
        // Clear values while retaining the constructor-owned player slots.
        self.local_inputs.fill(None);

        // advance the frame
        requests.push(FortressRequest::AdvanceFrame { inputs });
        self.sync_layer.advance_frame();

        // since this is a sync test, we "cheat" by setting the last confirmed state to the (current state - check_distance), so the sync layer won't complain about missing
        // inputs from other players
        let safe_frame = self.sync_layer.current_frame() - self.check_distance as i32;

        self.sync_layer
            .set_last_confirmed_frame(safe_frame, SaveMode::EveryFrame);

        // also, we update the dummy connect status to pretend that we received inputs from all players
        for con_stat in &mut self.dummy_connect_status {
            con_stat.last_frame = self.sync_layer.current_frame();
        }

        Ok(requests)
    }

    /// Returns the current frame of a session.
    #[must_use]
    pub fn current_frame(&self) -> Frame {
        self.sync_layer.current_frame()
    }

    /// Returns the number of players this session was constructed with.
    #[must_use]
    pub fn num_players(&self) -> usize {
        self.num_players
    }

    /// Returns the maximum prediction window of a session.
    #[must_use]
    pub fn max_prediction(&self) -> usize {
        self.max_prediction
    }

    /// Returns the check distance set on creation, i.e. the length of the simulated rollbacks
    #[must_use]
    pub fn check_distance(&self) -> usize {
        self.check_distance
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
    /// the default `TracingObserver`) when no observer was configured. See
    /// [`push_violation_observer`](crate::telemetry::push_violation_observer).
    #[inline]
    #[must_use]
    fn scoped_violation_observer(&self) -> Option<crate::telemetry::ScopedObserverGuard> {
        self.violation_observer
            .as_ref()
            .map(|observer| crate::telemetry::push_violation_observer(Arc::clone(observer)))
    }

    /// Returns handles for all players in the session.
    ///
    /// In a sync test session, all players are local (simulated locally for
    /// determinism testing), so this returns handles for all players.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::{SyncTestSession, PlayerHandle, FortressError};
    /// # use std::net::SocketAddr;
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u32;
    /// #     type State = Vec<u8>;
    /// #     type Address = SocketAddr;
    /// # }
    /// # fn main() -> Result<(), FortressError> {
    /// let session: SyncTestSession<TestConfig> =
    ///     fortress_rollback::SessionBuilder::new()
    ///         .with_num_players(2)?
    ///         .with_check_distance(2)
    ///         .start_synctest_session()?;
    ///
    /// let handles = session.local_player_handles();
    /// assert_eq!(handles.len(), 2);
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn local_player_handles(&self) -> HandleVec {
        self.local_player_handles_iter().collect()
    }

    /// Returns an iterator over all player handles in the session.
    ///
    /// This is a zero-allocation alternative to [`local_player_handles`].
    /// In a sync test session, all players are local (simulated locally for
    /// determinism testing), so this iterates over all player handles.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::{SyncTestSession, PlayerHandle, FortressError};
    /// # use std::net::SocketAddr;
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u32;
    /// #     type State = Vec<u8>;
    /// #     type Address = SocketAddr;
    /// # }
    /// # fn main() -> Result<(), FortressError> {
    /// let session: SyncTestSession<TestConfig> =
    ///     fortress_rollback::SessionBuilder::new()
    ///         .with_num_players(2)?
    ///         .with_check_distance(2)
    ///         .start_synctest_session()?;
    ///
    /// let count = session.local_player_handles_iter().count();
    /// assert_eq!(count, 2);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// [`local_player_handles`]: Self::local_player_handles
    #[must_use = "iterators are lazy and do nothing unless consumed"]
    pub fn local_player_handles_iter(&self) -> impl Iterator<Item = PlayerHandle> {
        (0..self.num_players).map(PlayerHandle::new)
    }

    /// Returns the single player's handle if there is exactly one player.
    ///
    /// This is a zero-allocation convenience method for single-player sync tests. It returns
    /// an error if there are no players or more than one player.
    ///
    /// # Errors
    ///
    /// - [`InvalidRequestKind::NoLocalPlayers`] if no players are configured.
    /// - [`InvalidRequestKind::MultipleLocalPlayers`] if more than one player is configured.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::{SyncTestSession, PlayerHandle, FortressError};
    /// # use std::net::SocketAddr;
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u32;
    /// #     type State = Vec<u8>;
    /// #     type Address = SocketAddr;
    /// # }
    /// # fn main() -> Result<(), FortressError> {
    /// let session: SyncTestSession<TestConfig> =
    ///     fortress_rollback::SessionBuilder::new()
    ///         .with_num_players(1)?
    ///         .with_check_distance(2)
    ///         .start_synctest_session()?;
    ///
    /// let handle = session.local_player_handle_required()?;
    /// assert_eq!(handle, PlayerHandle::new(0));
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// [`InvalidRequestKind::NoLocalPlayers`]: crate::InvalidRequestKind::NoLocalPlayers
    /// [`InvalidRequestKind::MultipleLocalPlayers`]: crate::InvalidRequestKind::MultipleLocalPlayers
    #[must_use = "returns the local player handle which should be used"]
    pub fn local_player_handle_required(&self) -> Result<PlayerHandle, FortressError> {
        match self.num_players {
            0 => Err(InvalidRequestKind::NoLocalPlayers.into()),
            1 => Ok(PlayerHandle::new(0)),
            count => Err(InvalidRequestKind::MultipleLocalPlayers { count }.into()),
        }
    }

    /// Returns the first player's handle, if any.
    ///
    /// This is a zero-allocation convenience method for games with a single player.
    /// In a sync test session, all players are local (simulated locally for determinism testing).
    /// For sessions with multiple players, use [`Self::local_player_handles`].
    ///
    /// # Returns
    ///
    /// The first player's handle, or `None` if there are no players.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::{SyncTestSession, PlayerHandle, FortressError};
    /// # use std::net::SocketAddr;
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u32;
    /// #     type State = Vec<u8>;
    /// #     type Address = SocketAddr;
    /// # }
    /// # fn main() -> Result<(), FortressError> {
    /// let session: SyncTestSession<TestConfig> =
    ///     fortress_rollback::SessionBuilder::new()
    ///         .with_num_players(2)?
    ///         .with_check_distance(2)
    ///         .start_synctest_session()?;
    ///
    /// // Get the first player handle (useful for single-player sync tests)
    /// if let Some(handle) = session.local_player_handle() {
    ///     assert_eq!(handle, PlayerHandle::new(0));
    /// }
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn local_player_handle(&self) -> Option<PlayerHandle> {
        self.local_player_handles_iter().next()
    }

    /// Returns an iterator that drains all pending events from the session.
    ///
    /// `SyncTestSession` does not currently produce any events, so this
    /// always returns an empty iterator. The method exists to provide API
    /// consistency with [`P2PSession`] and [`SpectatorSession`], and to
    /// enable future desync-detection events.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::{SyncTestSession, FortressError};
    /// # use std::net::SocketAddr;
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u32;
    /// #     type State = Vec<u8>;
    /// #     type Address = SocketAddr;
    /// # }
    /// # fn main() -> Result<(), FortressError> {
    /// let mut session: SyncTestSession<TestConfig> =
    ///     fortress_rollback::SessionBuilder::new()
    ///         .with_num_players(2)?
    ///         .with_check_distance(2)
    ///         .start_synctest_session()?;
    ///
    /// // SyncTestSession currently produces no events
    /// let events: Vec<_> = session.events().collect();
    /// assert!(events.is_empty());
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// [`P2PSession`]: crate::P2PSession
    /// [`SpectatorSession`]: crate::SpectatorSession
    #[must_use = "events should be handled to react to session state changes"]
    pub fn events(&mut self) -> EventDrain<'_, T> {
        EventDrain::from_drain(self.event_queue.drain(..))
    }

    /// Drops checksum-history entries older than the `check_distance` window.
    ///
    /// Callers must invoke this once per advance, before checking frames:
    /// `sync_layer.current_frame()` is the prune bound and is invariant across
    /// the window check.
    fn prune_checksum_history(&mut self) -> i32 {
        let oldest_allowed_frame = self.sync_layer.current_frame() - self.check_distance as i32;
        self.checksum_history
            .retain(|&k, _| k >= oldest_allowed_frame);
        oldest_allowed_frame.as_i32()
    }

    /// Checks whether the frame's recorded checksum matches its saved state.
    ///
    /// The first check of a frame records its current checksum and reports
    /// consistent; later checks compare against that record. Re-running this for
    /// a frame within one advance step is side-effect-idempotent (the history
    /// entry inserted by the first run makes the second a pure comparison).
    fn checksums_consistent(&mut self, frame_to_check: Frame) -> bool {
        match self.sync_layer.saved_state_by_frame(frame_to_check) {
            Some(latest_cell) => match self.checksum_history.get(&latest_cell.frame()) {
                Some(&cs) => cs == latest_cell.checksum(),
                None => {
                    self.checksum_history
                        .insert(latest_cell.frame(), latest_cell.checksum());
                    true
                },
            },
            None => true,
        }
    }

    /// Rolls back to `frame_to` and replays to the current frame.
    ///
    /// The load, the prediction reset, and the replay mutate the sync layer
    /// before the replay can fail. On failure the frame cursors and every
    /// queue's prediction state are restored and this call's requests are
    /// dropped, so the session stays at the frame it started from, matching
    /// the application, which never receives them (#918, the SyncTest twin of
    /// #900).
    fn adjust_gamestate(
        &mut self,
        frame_to: Frame,
        requests: &mut RequestVec<T>,
    ) -> Result<(), FortressError> {
        self.sync_layer
            .rollback_checkpoint_into(&mut self.rollback_checkpoint)?;
        let requests_before = requests.len();
        let result = self.load_and_replay(frame_to, requests);
        if result.is_err() {
            self.sync_layer
                .restore_rollback_checkpoint(&self.rollback_checkpoint);
            requests.truncate(requests_before);
        }
        result
    }

    fn load_and_replay(
        &mut self,
        frame_to: Frame,
        requests: &mut RequestVec<T>,
    ) -> Result<(), FortressError> {
        let start_frame = self.sync_layer.current_frame();
        let count = start_frame - frame_to;

        // rollback to the first incorrect state
        requests.push(self.sync_layer.load_frame(frame_to)?);
        self.sync_layer.reset_prediction();
        let actual_frame = self.sync_layer.current_frame();
        if actual_frame != frame_to {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "current frame mismatch after load: expected={}, actual={}",
                frame_to,
                actual_frame
            );
        }

        // step forward to the previous current state
        for i in 0..count {
            let inputs = match self
                .sync_layer
                .synchronized_inputs(&self.dummy_connect_status)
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

            // first save (except in the first step, because we just loaded that state)
            if i > 0 {
                requests.push(self.sync_layer.save_current_state());
            }
            // then advance
            self.sync_layer.advance_frame();

            requests.push(FortressRequest::AdvanceFrame { inputs });
        }
        let final_frame = self.sync_layer.current_frame();
        if final_frame != start_frame {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::FrameSync,
                "current frame mismatch after resimulation: expected={}, actual={}",
                start_frame,
                final_frame
            );
        }
        Ok(())
    }
}

impl<T: Config> fmt::Debug for SyncTestSession<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncTestSession")
            .field("num_players", &self.num_players)
            .field("max_prediction", &self.max_prediction)
            .field("check_distance", &self.check_distance)
            .field("current_frame", &self.sync_layer.current_frame())
            .finish_non_exhaustive()
    }
}

impl<T: Config> Session<T> for SyncTestSession<T> {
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
}

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;
