//! The sync layer: saved states, input queues, and rollback.
//!
//! 1. Local inputs go to the player's [`InputQueue`] at once, and remote ones when they arrive.
//! 2. For a frame without a player's input, the queue predicts one ([`PredictionStrategy`]). All
//!    peers must predict the same from the same confirmed input.
//! 3. [`SavedStates`] keeps the last `max_prediction + 1` states, each in a [`GameStateCell`].
//! 4. If an input differs from its prediction, the session loads the state before it
//!    ([`FortressRequest::LoadGameState`]) and simulates again
//!    ([`FortressRequest::AdvanceFrame`]).
//!
//! The simulation must be deterministic: the same inputs must give the same state on every peer.
//! The user guide lists what breaks that.
//!
//! [`PredictionStrategy`]: crate::input_queue::PredictionStrategy

mod game_state_cell;
mod saved_states;

pub use game_state_cell::{GameStateAccessor, GameStateCell};
pub use saved_states::SavedStates;

use crate::frame_info::PlayerInput;
use crate::input_queue::{
    InputQueue, PredictionCheckpoint, RetainedHistoryError, RetainedInputRange,
};
use crate::network::messages::ConnectionStatus;
use crate::proof_vec::ProofVec;
use crate::sessions::config::SaveMode;
use crate::sessions::window::RollbackWindow;
use crate::telemetry::{InvariantChecker, InvariantViolation, ViolationKind, ViolationSeverity};
use crate::{report_violation, safe_frame_add};
use smallvec::SmallVec;
// Kani compiles out one of its users, and the other needs `hot-join`.
#[cfg(any(not(kani), feature = "hot-join"))]
use crate::safe_frame_sub;
#[cfg(feature = "hot-join")]
use crate::{input_queue::frame_distance_usize, InvalidRequestKind};
use crate::{
    Config, FortressError, FortressRequest, Frame, IndexOutOfBounds, InputStatus, InputVec,
    InternalErrorKind, InvalidFrameReason, PlayerHandle,
};

/// The inputs of all players, in the order of their handles. Up to four players need no
/// allocation.
pub(crate) type PlayerInputVec<I> = SmallVec<[PlayerInput<I>; 4]>;

/// Why a change to the retained history was refused. Nothing was changed.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum TransactionalHistoryError {
    TooManyHandles {
        count: usize,
        maximum: usize,
    },
    InvalidPlayerHandle {
        handle: PlayerHandle,
        max_handle: PlayerHandle,
    },
    MissingQueue {
        handle: PlayerHandle,
    },
    DuplicateHandle {
        handle: PlayerHandle,
    },
    Queue {
        handle: PlayerHandle,
        source: RetainedHistoryError,
    },
}

/// What a rollback changes before its replay can fail. See [`SyncLayer::rollback_checkpoint`].
pub(crate) struct RollbackCheckpoint<I: Copy + Eq> {
    current_frame: Frame,
    last_saved_frame: Frame,
    queues: SmallVec<[PredictionCheckpoint<I>; 4]>,
}

impl<I: Copy + Eq> RollbackCheckpoint<I> {
    /// An empty one, for [`SyncLayer::rollback_checkpoint_into`] to fill.
    pub(crate) fn new() -> Self {
        Self {
            current_frame: Frame::NULL,
            last_saved_frame: Frame::NULL,
            queues: SmallVec::new(),
        }
    }
}

/// The game's states, input queues and frame counters. `specs/tla/Rollback.tla` models it, and
/// INV-1, 2, 6, 7 and 8 in `docs/specs/formal-spec.md` are about it.
///
/// Re-exported in [`__internal`](crate::__internal) for tests and fuzzing. Not part of the
/// stable public API.
pub struct SyncLayer<T>
where
    T: Config,
{
    num_players: usize,
    /// The deepest rollback (INV-2). A P2P session passes its rollback window, which can be
    /// twice the configured `max_prediction` (#1244).
    rollback_window: RollbackWindow,
    saved_states: SavedStates<T::State>,
    /// The last frame for which every player's input is confirmed (INV-7).
    last_confirmed_frame: Frame,
    /// The frame that was saved or loaded last (INV-8).
    last_saved_frame: Frame,
    /// The frame to simulate next. It only falls in a rollback (INV-1).
    current_frame: Frame,
    input_queues: ProofVec<InputQueue<T>>,
    /// What a reopened slot shows before its activation frame. Only an N-peer hot-join sets one,
    /// with [`Self::set_reactivation_floor`].
    #[cfg(feature = "hot-join")]
    reactivation_floors: Vec<Option<ReactivationFloor<T::Input>>>,
    /// For tests (#918): `synchronized_inputs` succeeds this many times and fails from then on.
    #[cfg(test)]
    synchronized_inputs_budget_for_test: Option<usize>,
}

/// What a reopened slot shows for the frames before its activation frame `F` (N-peer hot-join).
///
/// [`InputQueue::reset_to_frame`] empties the ring, but the session may still need earlier frames:
/// for an input of another player that arrives late, for the game, a slow spectator or a replay.
/// They must look exactly as they did before the reopen, or the peers differ. So frames in
/// `(frozen_bound, F)` show the frozen value as `Disconnected`, and `history` keeps the ones up to
/// `frozen_bound` (#1338). See "The rule for reopening a slot" in
/// `docs/specs/hot-join-lifecycle.md`.
///
/// Anything older was gone before the reopen too, so the session fails closed.
#[cfg(feature = "hot-join")]
#[derive(Clone)]
struct ReactivationFloor<I> {
    /// The activation frame `F`.
    activation_frame: Frame,
    /// The frame at which the slot was frozen.
    frozen_bound: Frame,
    /// The frozen value. Kept here, because the joiner's inputs replace the queue's own.
    frozen_input: Option<I>,
    /// How the slot looked in the frames up to `frozen_bound`, newest first and without a gap. At
    /// most as many as the ring holds.
    history: Vec<(I, InputStatus)>,
}

#[cfg(feature = "hot-join")]
impl<I: Copy + Default> ReactivationFloor<I> {
    /// What `frame` shows, or `None` if it cannot be known.
    fn presentation(&self, frame: Frame) -> Option<(I, InputStatus)> {
        if frame >= self.activation_frame {
            return None;
        }
        if frame > self.frozen_bound {
            return Some((
                self.frozen_input.unwrap_or_default(),
                InputStatus::Disconnected,
            ));
        }
        let age = frame_distance_usize(frame, self.frozen_bound)?;
        self.history.get(age).copied()
    }

    /// The oldest frame that has a presentation, or `F` if there is none.
    fn first(&self) -> Frame {
        let kept = i32::try_from(self.history.len()).unwrap_or(i32::MAX);
        let after = self.frozen_bound.saturating_add(1);
        after.saturating_sub(kept).min(self.activation_frame)
    }
}

/// The error for a missing input queue.
#[inline]
fn input_queue_oob(index: usize, length: usize) -> FortressError {
    FortressError::InternalErrorStructured {
        kind: InternalErrorKind::IndexOutOfBounds(IndexOutOfBounds {
            name: "input_queues",
            index,
            length,
        }),
    }
}

/// Freezing and reopening of slots.
mod freeze;

/// Adding, reading and confirming inputs.
mod inputs;

/// Moving to another frame, and snapshots.
mod snapshot;

impl<T: Config> SyncLayer<T> {
    /// A layer with queues of the default length, for tests.
    #[must_use]
    pub fn new(num_players: usize, rollback_window: usize) -> Self {
        Self::with_queue_length(
            num_players,
            rollback_window,
            crate::input_queue::INPUT_QUEUE_LENGTH,
        )
    }

    /// A layer with queues of `queue_length` slots, for tests. Sessions use
    /// `Self::try_with_queue_length` or `Self::try_for_p2p`, which return the error.
    ///
    /// If it cannot be built, this reports the error and returns a layer without players, which
    /// cannot advance.
    #[must_use]
    pub fn with_queue_length(
        num_players: usize,
        rollback_window: usize,
        queue_length: usize,
    ) -> Self {
        match Self::try_with_queue_length(
            num_players,
            RollbackWindow::exactly(rollback_window),
            queue_length,
        ) {
            Ok(sync_layer) => sync_layer,
            Err(error) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::FrameSync,
                    "Failed to create SyncLayer: {}. Falling back to an empty internal layer.",
                    error
                );
                Self {
                    num_players: 0,
                    rollback_window: RollbackWindow::exactly(0),
                    last_confirmed_frame: Frame::NULL,
                    last_saved_frame: Frame::NULL,
                    current_frame: Frame::new(0),
                    saved_states: SavedStates::new(0),
                    input_queues: ProofVec::new(),
                    #[cfg(feature = "hot-join")]
                    reactivation_floors: Vec::new(),
                    #[cfg(test)]
                    synchronized_inputs_budget_for_test: None,
                }
            },
        }
    }

    pub(crate) fn try_with_queue_length(
        num_players: usize,
        rollback_window: RollbackWindow,
        queue_length: usize,
    ) -> Result<Self, FortressError> {
        Self::try_with_ring_capacity(num_players, rollback_window, queue_length, queue_length)
    }

    fn try_with_ring_capacity(
        num_players: usize,
        rollback_window: RollbackWindow,
        queue_length: usize,
        ring_capacity: usize,
    ) -> Result<Self, FortressError> {
        let mut input_queues =
            crate::error::try_with_capacity(num_players, "sync_layer.input_queues")?;
        for player_index in 0..num_players {
            input_queues.push(InputQueue::try_with_ring_capacity(
                player_index,
                queue_length,
                ring_capacity,
            )?);
        }

        let saved_states = SavedStates::try_new(rollback_window.frames())?;

        Ok(Self {
            num_players,
            rollback_window,
            last_confirmed_frame: Frame::NULL,
            last_saved_frame: Frame::NULL,
            current_frame: Frame::new(0),
            saved_states,
            input_queues,
            // alloc-bound: one entry per player; `num_players` is validated
            // at session construction (mirrors `input_queues` above).
            #[cfg(feature = "hot-join")]
            reactivation_floors: (0..num_players).map(|_| None).collect(),
            #[cfg(test)]
            synchronized_inputs_budget_for_test: None,
        })
    }

    /// The layer of a P2P session: `queue_length` limits the input delays, but every ring holds
    /// twice as many frames (#894).
    ///
    /// The handshake does not carry the delay, so a peer may use any that its own builder
    /// accepts. A's ring for B must hold everything from the oldest frame that A still needs to
    /// B's newest input. With `P` for the rollback window and `d` for the delay, that is at most
    /// `P_A + d_A + max(P_B, 1) + d_B`: A stands at its limit with its input sent, and B
    /// predicts beyond what it has of A, by one frame even in lockstep. Each builder enforces
    /// `P + d <= queue_length - 1`, so it is at most `2 * queue_length - 1`. A ring of
    /// `queue_length` plus the window is too short once both peers use a delay. One more input
    /// can be held, so `asymmetric_legal_input_delays_survive_a_stalled_peer` fills all
    /// `2 * queue_length` slots. Peers with different `queue_length` are not covered (#912).
    pub(crate) fn try_for_p2p(
        num_players: usize,
        rollback_window: RollbackWindow,
        queue_length: usize,
    ) -> Result<Self, FortressError> {
        // A length that overflows saturates, and then fails as an allocation.
        Self::try_with_ring_capacity(
            num_players,
            rollback_window,
            queue_length,
            queue_length.saturating_mul(2),
        )
    }

    /// The frame to simulate next. Public only through `__internal`, not stable API.
    #[must_use]
    pub fn current_frame(&self) -> Frame {
        self.current_frame
    }

    /// Moves on by one frame. Reports an overflow. Public only through `__internal`, not stable
    /// API.
    pub fn advance_frame(&mut self) {
        self.current_frame = safe_frame_add!(self.current_frame, 1, "SyncLayer::advance_frame");
    }

    /// The oldest frame that a rollback may still ask for. A full ring may drop anything before
    /// it.
    fn rollback_window_floor(&self) -> Frame {
        let prediction = self.rollback_window.as_i32();
        Frame::new(
            self.current_frame
                .as_i32()
                .saturating_sub(prediction)
                .max(0),
        )
    }

    /// The oldest frame that every live queue can serve, with what a [`ReactivationFloor`] adds.
    /// A rollback may go there even if a reopened ring starts later. An empty or frozen queue
    /// sets no limit. `Frame::NULL` if none does.
    pub(crate) fn oldest_servable_input_frame(&self, connect_status: &[ConnectionStatus]) -> Frame {
        let mut oldest: Option<Frame> = None;
        for (index, queue) in self.input_queues.iter().enumerate() {
            if queue.is_frozen() {
                continue;
            }
            let Some(range) = queue.retained_input_range() else {
                continue;
            };
            let mut first = range.first;
            if let Some(status) = connect_status.get(index) {
                if status.disconnected {
                    // Above `last_frame` a disconnected slot shows its frozen value, without the
                    // ring.
                    let frozen_first = status.last_frame.saturating_add(1);
                    first = first.min(frozen_first);
                }
            }
            #[cfg(feature = "hot-join")]
            if let Some(floor) = self.reactivation_floors.get(index).and_then(Option::as_ref) {
                // Once the ring has dropped the first live frame, there is a gap between the two.
                if first <= floor.activation_frame {
                    first = first.min(floor.first());
                }
            }
            oldest = Some(oldest.map_or(first, |current| current.max(first)));
        }
        oldest.unwrap_or(Frame::NULL)
    }

    /// Asks the game to save the current frame. Public only through `__internal`, not stable
    /// API.
    pub fn save_current_state(&mut self) -> FortressRequest<T> {
        self.last_saved_frame = self.current_frame;
        let cell = match self.saved_states.get_cell(self.current_frame) {
            Ok(cell) => cell,
            Err(_) => {
                // Cannot happen, because `current_frame` is never negative.
                report_violation!(
                    ViolationSeverity::Critical,
                    ViolationKind::InternalError,
                    "save_current_state: current_frame {} failed get_cell - this indicates an internal bug",
                    self.current_frame
                );
                GameStateCell::default()
            },
        };
        FortressRequest::SaveGameState {
            cell,
            frame: self.current_frame,
        }
    }

    /// Restores `last_saved_frame` after an advance failed without a rollback. Its save requests
    /// were dropped, so the game never saved those frames (#933).
    pub(crate) fn forget_dropped_saves(&mut self, last_saved_frame: Frame) {
        // The advance did not move `current_frame`, so INV-8 holds. With sparse saving
        // `last_confirmed_frame` may now be above this frame. The retry then saves the current
        // frame before it confirms more. If gossip lowered the confirmed frame meanwhile, the
        // rollback for the next save may start later, at an input that is still held. That skips
        // only frames that are already right. The session fails closed only if a frame known to
        // be wrong is out of reach (#1176).
        self.last_saved_frame = last_saved_frame;
    }

    /// Sets the input delay of a player. Public only through `__internal`, not stable API.
    ///
    /// # Errors
    /// [`FortressError::InvalidPlayerHandle`], or what
    /// [`InputQueue::set_frame_delay`](crate::__internal::InputQueue::set_frame_delay) returns:
    /// the delay is too large, or lower than now although inputs were added, or the frames that
    /// a longer delay skips cannot be filled. A frozen queue ignores the call.
    pub fn set_frame_delay(
        &mut self,
        player_handle: PlayerHandle,
        delay: usize,
    ) -> Result<(), FortressError> {
        if !player_handle.is_valid_player_for(self.num_players) {
            return Err(FortressError::InvalidPlayerHandle {
                handle: player_handle,
                max_handle: PlayerHandle::new(self.num_players.saturating_sub(1)),
            });
        }
        let reclaim_before = self.rollback_window_floor();
        let len = self.input_queues.len();
        self.input_queues
            .get_mut(player_handle.as_usize())
            .ok_or_else(|| input_queue_oob(player_handle.as_usize(), len))?
            .set_frame_delay_reclaiming_before(delay, reclaim_before)?;
        Ok(())
    }

    /// The input delay of a player.
    ///
    /// # Errors
    /// [`FortressError::InvalidPlayerHandle`] if there is no such player.
    pub fn frame_delay(&self, player_handle: PlayerHandle) -> Result<usize, FortressError> {
        if !player_handle.is_valid_player_for(self.num_players) {
            return Err(FortressError::InvalidPlayerHandle {
                handle: player_handle,
                max_handle: PlayerHandle::new(self.num_players.saturating_sub(1)),
            });
        }
        let len = self.input_queues.len();
        let queue = self
            .input_queues
            .get(player_handle.as_usize())
            .ok_or_else(|| input_queue_oob(player_handle.as_usize(), len))?;
        Ok(queue.frame_delay())
    }

    /// The largest input delay of any player: all queues have the same limit. 0 without players.
    #[must_use]
    pub fn max_frame_delay(&self) -> usize {
        self.input_queues
            .first()
            .map_or(0, InputQueue::max_frame_delay)
    }

    /// The frame of a player's newest input, or [`Frame::NULL`].
    pub(crate) fn last_added_frame(
        &self,
        player_handle: PlayerHandle,
    ) -> Result<Frame, FortressError> {
        if !player_handle.is_valid_player_for(self.num_players) {
            return Err(FortressError::InvalidPlayerHandle {
                handle: player_handle,
                max_handle: PlayerHandle::new(self.num_players.saturating_sub(1)),
            });
        }
        let len = self.input_queues.len();
        let queue = self
            .input_queues
            .get(player_handle.as_usize())
            .ok_or_else(|| input_queue_oob(player_handle.as_usize(), len))?;
        Ok(queue.last_added_frame())
    }

    /// A player's confirmed input for `frame`. An error if the queue does not hold it.
    pub(crate) fn confirmed_input(
        &self,
        player_handle: PlayerHandle,
        frame: Frame,
    ) -> Result<PlayerInput<T::Input>, FortressError> {
        if !player_handle.is_valid_player_for(self.num_players) {
            return Err(FortressError::InvalidPlayerHandle {
                handle: player_handle,
                max_handle: PlayerHandle::new(self.num_players.saturating_sub(1)),
            });
        }
        let len = self.input_queues.len();
        let queue = self
            .input_queues
            .get(player_handle.as_usize())
            .ok_or_else(|| input_queue_oob(player_handle.as_usize(), len))?;
        queue.confirmed_input(frame)
    }

    /// Whether [`Self::freeze_player`] would succeed, with the same errors. So a caller can
    /// check all players of a machine first, and then freeze all or none.
    pub(crate) fn validate_freeze_player(
        &self,
        player_handle: PlayerHandle,
    ) -> Result<(), FortressError> {
        if !player_handle.is_valid_player_for(self.num_players) {
            return Err(FortressError::InvalidPlayerHandle {
                handle: player_handle,
                max_handle: PlayerHandle::new(self.num_players.saturating_sub(1)),
            });
        }
        if self.input_queues.get(player_handle.as_usize()).is_none() {
            return Err(input_queue_oob(
                player_handle.as_usize(),
                self.input_queues.len(),
            ));
        }
        Ok(())
    }

    fn history_queue(
        &self,
        handle: PlayerHandle,
    ) -> Result<&InputQueue<T>, TransactionalHistoryError> {
        if !handle.is_valid_player_for(self.num_players) {
            return Err(TransactionalHistoryError::InvalidPlayerHandle {
                handle,
                max_handle: PlayerHandle::new(self.num_players.saturating_sub(1)),
            });
        }
        self.input_queues
            .get(handle.as_usize())
            .ok_or(TransactionalHistoryError::MissingQueue { handle })
    }

    /// The confirmed inputs that a player's queue still holds.
    pub(crate) fn retained_input_range(
        &self,
        handle: PlayerHandle,
    ) -> Result<Option<RetainedInputRange>, TransactionalHistoryError> {
        self.history_queue(handle)
            .map(InputQueue::retained_input_range)
    }

    /// How many frames of a player this layer holds at most.
    pub(crate) fn input_ring_slots(&self) -> usize {
        self.input_queues
            .first()
            .map_or(0, InputQueue::queue_length)
    }

    /// Whether any ring ever held one input less than the configured length.
    pub(crate) fn input_ring_within_one_slot_of_capacity_seen(&self) -> bool {
        self.input_queues
            .iter()
            .any(InputQueue::within_one_slot_of_capacity_seen)
    }

    /// Whether any ring ever held one input less than it has slots: twice the configured length
    /// in P2P (#894).
    pub(crate) fn input_ring_within_one_slot_of_physical_capacity_seen(&self) -> bool {
        self.input_queues
            .iter()
            .any(InputQueue::within_one_slot_of_physical_capacity_seen)
    }

    /// Checks `inputs` against what the queue of `handle` holds, and adds the ones that follow.
    /// An error changes nothing.
    pub(crate) fn install_missing_backfill(
        &mut self,
        handle: PlayerHandle,
        inputs: &[PlayerInput<T::Input>],
    ) -> Result<usize, TransactionalHistoryError> {
        if !handle.is_valid_player_for(self.num_players) {
            return Err(TransactionalHistoryError::InvalidPlayerHandle {
                handle,
                max_handle: PlayerHandle::new(self.num_players.saturating_sub(1)),
            });
        }
        let reclaim_before = self.rollback_window_floor();
        let queue = self
            .input_queues
            .get_mut(handle.as_usize())
            .ok_or(TransactionalHistoryError::MissingQueue { handle })?;
        queue
            .install_missing_backfill(inputs, reclaim_before)
            .map_err(|source| TransactionalHistoryError::Queue { handle, source })
    }

    /// Freezes the named queues at their cuts: all of them or none. Everything is checked before
    /// the first change.
    pub(crate) fn freeze_players_at_cuts(
        &mut self,
        cuts: &[(PlayerHandle, Frame)],
    ) -> Result<(), TransactionalHistoryError> {
        if cuts.len() > self.num_players {
            return Err(TransactionalHistoryError::TooManyHandles {
                count: cuts.len(),
                maximum: self.num_players,
            });
        }
        for (index, &(handle, cut)) in cuts.iter().enumerate() {
            if cuts
                .get(..index)
                .is_some_and(|earlier| earlier.iter().any(|(seen, _cut)| *seen == handle))
            {
                return Err(TransactionalHistoryError::DuplicateHandle { handle });
            }
            let queue = self.history_queue(handle)?;
            if let Err(source) = queue.validate_freeze_at_cut(cut) {
                // The reopen emptied the ring here, but all participants agree on the floor's
                // value (#964).
                #[cfg(feature = "hot-join")]
                if matches!(source, RetainedHistoryError::MissingRetainedInput { .. })
                    && self.reactivation_floor_input(handle, cut).is_some()
                {
                    continue;
                }
                return Err(TransactionalHistoryError::Queue { handle, source });
            }
        }

        for &(handle, cut) in cuts {
            #[cfg(feature = "hot-join")]
            let floor_value = self.reactivation_floor_input(handle, cut);
            if let Some(queue) = self.input_queues.get_mut(handle.as_usize()) {
                #[cfg(feature = "hot-join")]
                if queue.validate_freeze_at_cut(cut).is_err() {
                    // Checked above.
                    queue.refreeze_with_value(floor_value);
                    continue;
                }
                queue.freeze_at_prevalidated_cut(cut);
            }
        }
        Ok(())
    }

    /// Ends every open prediction. Public only through `__internal`, not stable API.
    pub fn reset_prediction(&mut self) {
        for queue in self.input_queues.iter_mut() {
            queue.reset_prediction();
        }
    }

    /// Ends the predictions that were wrong. The others stay open, so a later input is still
    /// compared with what was simulated.
    pub(crate) fn reset_detected_mispredictions(&mut self) {
        for queue in self.input_queues.iter_mut() {
            if !queue.first_incorrect_frame().is_null() {
                queue.reset_prediction();
            }
        }
    }

    /// Captures what a rollback changes before its replay can fail (#900). Fails only if the
    /// memory cannot be reserved.
    pub(crate) fn rollback_checkpoint(
        &self,
    ) -> Result<RollbackCheckpoint<T::Input>, FortressError> {
        let mut checkpoint = RollbackCheckpoint::new();
        self.rollback_checkpoint_into(&mut checkpoint)?;
        Ok(checkpoint)
    }

    /// [`Self::rollback_checkpoint`] into a buffer that is used again, so that it does not
    /// allocate each frame (#918). After an error, `checkpoint` must not be restored.
    pub(crate) fn rollback_checkpoint_into(
        &self,
        checkpoint: &mut RollbackCheckpoint<T::Input>,
    ) -> Result<(), FortressError> {
        let queues = &mut checkpoint.queues;
        queues.clear();
        if queues.try_reserve(self.input_queues.len()).is_err() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "Failed to reserve the rollback checkpoint for {} input queues",
                self.input_queues.len()
            );
            return Err(crate::error::allocation_failed(
                "SyncLayer::rollback_checkpoint",
                self.input_queues.len(),
            ));
        }
        queues.extend(
            self.input_queues
                .iter()
                .map(InputQueue::prediction_checkpoint),
        );
        checkpoint.current_frame = self.current_frame;
        checkpoint.last_saved_frame = self.last_saved_frame;
        Ok(())
    }

    /// Undoes a rollback, up to the captured checkpoint.
    pub(crate) fn restore_rollback_checkpoint(
        &mut self,
        checkpoint: &RollbackCheckpoint<T::Input>,
    ) {
        self.current_frame = checkpoint.current_frame;
        self.last_saved_frame = checkpoint.last_saved_frame;
        for (queue, state) in self.input_queues.iter_mut().zip(&checkpoint.queues) {
            queue.restore_prediction_checkpoint(*state);
        }
    }

    /// The newest saved frame within the bounds (both included) and before `current_frame`, or
    /// [`Frame::NULL`]. [`Self::load_frame`] can load it if it lies in the prediction window.
    ///
    /// For sparse saving: the last save can lie above the frame to which a removal goes back,
    /// and then contains inputs that nobody agreed on. The ring often still holds the save
    /// before it.
    pub(crate) fn newest_saved_frame_in_range(
        &self,
        lower_bound: Frame,
        upper_bound: Frame,
    ) -> Frame {
        let mut best = Frame::NULL;
        for cell in self.saved_states.states.iter() {
            let cell_frame = cell.frame();
            if cell_frame.is_null() || !cell.has_data() {
                continue;
            }
            if cell_frame < lower_bound
                || cell_frame > upper_bound
                || cell_frame >= self.current_frame
            {
                continue;
            }
            if best.is_null() || cell_frame > best {
                best = cell_frame;
            }
        }
        best
    }

    /// Asks the game to load `frame_to_load`. Public only through `__internal`, not stable API.
    ///
    /// # Errors
    /// `FortressError::InvalidFrameStructured` if the frame is NULL, not in the past, outside
    /// the prediction window, or not saved.
    pub fn load_frame(
        &mut self,
        frame_to_load: Frame,
    ) -> Result<FortressRequest<T>, FortressError> {
        if frame_to_load.is_null() {
            return Err(FortressError::InvalidFrameStructured {
                frame: frame_to_load,
                reason: InvalidFrameReason::NullFrame,
            });
        }

        if frame_to_load >= self.current_frame {
            return Err(FortressError::InvalidFrameStructured {
                frame: frame_to_load,
                reason: InvalidFrameReason::NotInPast {
                    current_frame: self.current_frame,
                },
            });
        }

        let prediction = self.rollback_window.as_i32();
        if frame_to_load.as_i32() < self.current_frame.as_i32().saturating_sub(prediction) {
            return Err(FortressError::InvalidFrameStructured {
                frame: frame_to_load,
                reason: InvalidFrameReason::OutsidePredictionWindow {
                    current_frame: self.current_frame,
                    max_prediction: self.rollback_window.frames(),
                },
            });
        }

        let cell = self.saved_states.get_cell(frame_to_load)?;
        #[cfg(all(not(loom), not(kani)))]
        let cell_frame = cell.0.lock().frame;
        #[cfg(loom)]
        let cell_frame = cell.0.lock().unwrap().frame;
        #[cfg(kani)]
        let cell_frame = cell.0.borrow().frame;
        if cell_frame != frame_to_load {
            return Err(FortressError::InvalidFrameStructured {
                frame: frame_to_load,
                reason: InvalidFrameReason::WrongSavedFrame {
                    saved_frame: cell_frame,
                },
            });
        }
        if !cell.has_data() {
            return Err(FortressError::InvalidFrameStructured {
                frame: frame_to_load,
                reason: InvalidFrameReason::MissingState,
            });
        }
        self.current_frame = frame_to_load;
        // `last_saved_frame` must not be above `current_frame`.
        self.last_saved_frame = frame_to_load;

        Ok(FortressRequest::LoadGameState {
            cell,
            frame: frame_to_load,
        })
    }

    /// The earliest wrong prediction of all queues, or `first_incorrect` if that is earlier.
    pub(crate) fn check_simulation_consistency(&self, mut first_incorrect: Frame) -> Frame {
        for queue in self.input_queues.iter() {
            let incorrect = queue.first_incorrect_frame();
            if !incorrect.is_null() && (first_incorrect.is_null() || incorrect < first_incorrect) {
                first_incorrect = incorrect;
            }
        }
        first_incorrect
    }

    /// How many players were predicted wrongly up to `disconnect_frame`, or at all if it is
    /// NULL. For the metrics, so without allocating.
    pub(crate) fn count_players_with_incorrect_predictions(&self, disconnect_frame: Frame) -> u64 {
        let mut count: u64 = 0;
        for queue in self.input_queues.iter() {
            let incorrect = queue.first_incorrect_frame();
            if !incorrect.is_null() && (disconnect_frame.is_null() || incorrect <= disconnect_frame)
            {
                count = count.saturating_add(1);
            }
        }
        count
    }

    /// The players that were predicted wrongly up to `disconnect_frame`, or at all if it is
    /// NULL, each with its first wrong frame.
    pub(crate) fn players_with_incorrect_predictions(
        &self,
        disconnect_frame: Frame,
    ) -> Vec<(PlayerHandle, Frame)> {
        let mut result = Vec::new();
        for (handle, queue) in self.input_queues.iter().enumerate() {
            let incorrect = queue.first_incorrect_frame();
            if !incorrect.is_null() && (disconnect_frame.is_null() || incorrect <= disconnect_frame)
            {
                result.push((PlayerHandle::new(handle), incorrect));
            }
        }
        result
    }

    /// The saved state of `frame`, if the ring still holds it.
    pub(crate) fn saved_state_by_frame(&self, frame: Frame) -> Option<GameStateCell<T::State>> {
        let cell = self.saved_states.get_cell(frame).ok()?;

        #[cfg(all(not(loom), not(kani)))]
        let cell_frame = cell.0.lock().frame;
        #[cfg(loom)]
        let cell_frame = cell.0.lock().unwrap().frame;
        #[cfg(kani)]
        let cell_frame = cell.0.borrow().frame;

        (cell_frame == frame && cell.has_data()).then_some(cell)
    }

    /// The frame that was saved or loaded last. Public only through `__internal`, not stable
    /// API.
    #[must_use]
    pub fn last_saved_frame(&self) -> Frame {
        self.last_saved_frame
    }

    /// The last confirmed frame. Public only through `__internal`, not stable API.
    #[must_use]
    pub fn last_confirmed_frame(&self) -> Frame {
        self.last_confirmed_frame
    }
}

/// [`SyncLayer::new`] needs at least 2.
const _INPUT_QUEUE_LENGTH_IS_VALID: () = {
    assert!(crate::input_queue::INPUT_QUEUE_LENGTH >= 2);
};

impl<T: Config> InvariantChecker for SyncLayer<T> {
    /// Checks the counts, the frame order (INV-7, INV-8) and every queue.
    fn check_invariants(&self) -> Result<(), InvariantViolation> {
        if self.num_players == 0 {
            return Err(InvariantViolation::new(
                "SyncLayer",
                "num_players must be greater than 0",
            ));
        }

        if self.rollback_window.frames() == 0 {
            return Err(InvariantViolation::new(
                "SyncLayer",
                "max_prediction must be greater than 0",
            ));
        }

        if self.current_frame.as_i32() < 0 {
            return Err(
                InvariantViolation::new("SyncLayer", "current_frame must be non-negative")
                    .with_field_value("current_frame", self.current_frame),
            );
        }

        if !self.last_confirmed_frame.is_null() && self.last_confirmed_frame > self.current_frame {
            return Err(InvariantViolation::new(
                "SyncLayer",
                "last_confirmed_frame exceeds current_frame",
            )
            .with_bounds_violation(
                "last_confirmed_frame",
                self.last_confirmed_frame,
                "NULL",
                self.current_frame,
            ));
        }

        if !self.last_saved_frame.is_null() && self.last_saved_frame > self.current_frame {
            return Err(InvariantViolation::new(
                "SyncLayer",
                "last_saved_frame exceeds current_frame",
            )
            .with_bounds_violation(
                "last_saved_frame",
                self.last_saved_frame,
                "NULL",
                self.current_frame,
            ));
        }

        if self.input_queues.len() != self.num_players {
            return Err(InvariantViolation::new(
                "SyncLayer",
                "input_queues count does not match num_players",
            )
            .with_bounds_violation(
                "input_queues.len()",
                self.input_queues.len(),
                self.num_players,
                self.num_players,
            ));
        }

        let expected_states = self.rollback_window.saturating_add(1);
        if self.saved_states.states.len() != expected_states {
            return Err(
                InvariantViolation::new("SyncLayer", "saved_states count is incorrect")
                    .with_bounds_violation(
                        "saved_states.len()",
                        self.saved_states.states.len(),
                        expected_states,
                        expected_states,
                    ),
            );
        }

        for (i, queue) in self.input_queues.iter().enumerate() {
            if let Err(violation) = queue.check_invariants() {
                return Err(
                    InvariantViolation::new("SyncLayer", "input_queue invariant violated")
                        .with_input_queue_index(i, violation.to_string()),
                );
            }
        }

        Ok(())
    }
}

// #########
// # TESTS #
// #########

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod sync_layer_tests;

#[cfg(kani)]
mod kani_sync_layer_proofs;

#[cfg(all(test, feature = "hot-join"))]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod hot_join_sync_layer_tests;
