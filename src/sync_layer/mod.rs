//! # Sync Layer - Rollback Networking Core
//!
//! The sync layer manages game state synchronization for rollback-based netcode.
//! It handles state saving, input prediction, and rollback/re-simulation.
//!
//! ## How Rollback Works
//!
//! Rollback networking allows games to run smoothly despite network latency by
//! predicting remote player inputs and correcting mistakes when actual inputs arrive.
//!
//! ### Step 1: State Saving
//!
//! Each frame, the game state is saved to a circular buffer managed by [`SavedStates`].
//! The buffer holds `max_prediction + 1` frames, allowing rollback up to `max_prediction`
//! frames into the past. States are stored in [`GameStateCell`] containers for thread-safe
//! access. When the buffer is full, the oldest state is overwritten.
//!
//! ### Step 2: Input Handling
//!
//! - **Local inputs**: Added immediately via `SyncLayer::add_local_input`
//! - **Remote inputs**: Arrive over the network with variable latency
//! - Each player has a dedicated [`InputQueue`] tracking confirmed and predicted inputs
//! - The `input_delay` setting adds buffer frames to smooth network jitter
//!
//! ### Step 3: Prediction
//!
//! When remote inputs haven't arrived for a frame, the sync layer uses the
//! [`PredictionStrategy`] to guess what
//! the remote player will do:
//!
//! - **`RepeatLastConfirmed`** (default): Use the last known input - works well
//!   for most games since players typically hold inputs for multiple frames
//! - **`BlankPrediction`**: Use a neutral/default input
//!
//! **Critical**: Predictions must be deterministic. Given the same game state and
//! last confirmed input, all peers must predict the same value.
//!
//! ### Step 4: Rollback
//!
//! When actual remote inputs arrive and differ from predictions:
//!
//! 1. **Detection**: The input queue detects the misprediction
//! 2. **Load State**: Load the saved state from before the misprediction via
//!    [`FortressRequest::LoadGameState`]
//! 3. **Re-simulation**: Advance forward with correct inputs, generating
//!    [`FortressRequest::AdvanceFrame`] requests
//! 4. **Bounds**: Rollback is bounded by `max_prediction` frames
//!
//! ### Step 5: Desync Detection
//!
//! Checksums are compared between peers to detect when game states have diverged.
//! Desyncs typically indicate non-determinism bugs and cannot be automatically
//! recovered - the game must be restarted or resynchronized.
//!
//! ## Data Flow
//!
//! ```text
//! ┌─────────────────────────────────────────────────────────────┐
//! │                      Game Loop (per frame)                   │
//! ├─────────────────────────────────────────────────────────────┤
//! │  1. Add local inputs    ──►  InputQueue (local player)      │
//! │  2. Receive network     ──►  InputQueue (remote players)    │
//! │  3. Check for rollback  ──►  If misprediction detected:     │
//! │                              └─► LoadGameState request      │
//! │                              └─► Re-simulate frames         │
//! │  4. Get synchronized    ──►  All players' inputs for frame  │
//! │     inputs                                                   │
//! │  5. Save state          ──►  SavedStates circular buffer    │
//! │  6. Advance simulation  ──►  AdvanceFrame request           │
//! └─────────────────────────────────────────────────────────────┘
//! ```
//!
//! ## Bounds and Limits
//!
//! - **`max_prediction`**: Maximum frames of prediction (default: 8, typical: 7-15)
//!   - Higher = more latency tolerance, more memory, longer rollbacks
//!   - At 60 FPS: 8 frames ≈ 133ms, 15 frames ≈ 250ms
//! - **State buffer size**: `max_prediction + 1` slots in circular buffer
//! - **Input queue length**: Configurable, default 128 frames (~2.1s at 60 FPS)
//!
//! ## Determinism Requirement
//!
//! **Critical**: The game simulation MUST be deterministic. Given the same inputs,
//! every peer must produce identical game states. Non-determinism causes desyncs.
//!
//! Common sources of non-determinism to avoid:
//! - **Floating-point**: Use fixed-point or integers for physics/positions
//! - **HashMap iteration**: Use `BTreeMap` or sort keys before iterating
//! - **System time**: Use frame counter, not wall clock
//! - **Random numbers**: Use the provided deterministic [`Rng`]
//! - **Uninitialized memory**: Always initialize all fields
//! - **Multithreading**: Run simulation on a single thread
//! - **External I/O**: Only read inputs from the input queue
//!
//! ## Module Structure
//!
//! - [`GameStateCell`] and [`GameStateAccessor`] - Types for saving/loading game states
//! - [`SavedStates`] - Circular buffer holding saved game states
//! - [`SyncLayer`] - The main synchronization layer managing state and inputs
//!
//! [`PredictionStrategy`]: crate::input_queue::PredictionStrategy
//! [`Rng`]: crate::rng::Rng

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
use crate::telemetry::{InvariantChecker, InvariantViolation, ViolationKind, ViolationSeverity};
use crate::{report_violation, safe_frame_add};
use smallvec::SmallVec;
// `safe_frame_sub!` is invoked from the confirmed-frame discard pass (compiled
// out under Kani; see `set_last_confirmed_frame`) and, under the `hot-join`
// feature, from `seek_to_frame`. Import it whenever either consumer is present.
#[cfg(any(not(kani), feature = "hot-join"))]
use crate::safe_frame_sub;
#[cfg(feature = "hot-join")]
use crate::InvalidRequestKind;
use crate::{
    Config, FortressError, FortressRequest, Frame, IndexOutOfBounds, InputStatus, InputVec,
    InternalErrorKind, InvalidFrameReason, PlayerHandle,
};

/// Per-slot inputs in ascending [`PlayerHandle`] order, indexed by handle.
///
/// The inline capacity covers the common 1-4 player session so the spectator
/// confirmation/send path does not allocate per frame; larger sessions reserve
/// once through the fallible path in [`SyncLayer::confirmed_inputs`].
pub(crate) type PlayerInputVec<I> = SmallVec<[PlayerInput<I>; 4]>;

/// A retained-history transaction failed before commit.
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

/// The sync-layer state a rollback mutates before its replay can fail. See
/// [`SyncLayer::rollback_checkpoint`].
pub(crate) struct RollbackCheckpoint<I: Copy + Eq> {
    current_frame: Frame,
    last_saved_frame: Frame,
    queues: SmallVec<[PredictionCheckpoint<I>; 4]>,
}

impl<I: Copy + Eq> RollbackCheckpoint<I> {
    /// An empty checkpoint, for [`SyncLayer::rollback_checkpoint_into`] to
    /// fill.
    pub(crate) fn new() -> Self {
        Self {
            current_frame: Frame::NULL,
            last_saved_frame: Frame::NULL,
            queues: SmallVec::new(),
        }
    }
}

/// The synchronization layer manages game state, input queues, and rollback operations.
///
/// # Note
///
/// This type is re-exported in [`__internal`](crate::__internal) for testing and fuzzing.
/// It is not part of the stable public API.
///
/// # Formal Specification Alignment
/// - **TLA+**: `SyncLayer` state in `specs/tla/Rollback.tla`
/// - **Invariants verified**:
///   - INV-1: Frame monotonicity (except during rollback)
///   - INV-2: Rollback bounded by `max_prediction`
///   - INV-6: State availability for rollback frames
///   - INV-7: `last_confirmed_frame <= current_frame`
///   - INV-8: `last_saved_frame <= current_frame`
/// - **Kani proofs**: 14 proofs in `sync_layer.rs` verify bounds and state transitions
/// - **Loom tests**: `GameStateCell` concurrent access verified in `loom-tests/`
pub struct SyncLayer<T>
where
    T: Config,
{
    num_players: usize,
    /// Maximum frames of prediction allowed before rollback is required.
    ///
    /// # Formal Specification Alignment
    /// - **TLA+**: `MAX_PREDICTION` in `specs/tla/Rollback.tla`
    /// - **Z3**: `MAX_PREDICTION` in `tests/test_z3_verification.rs`
    /// - **formal-spec.md**: INV-2 requires `rollback_depth <= max_prediction`
    max_prediction: usize,
    saved_states: SavedStates<T::State>,
    /// The last frame where all player inputs are confirmed.
    ///
    /// # Formal Specification Alignment
    /// - **TLA+**: `lastConfirmedFrame` in `specs/tla/Rollback.tla`
    /// - **formal-spec.md**: INV-7 requires `last_confirmed_frame <= current_frame`
    last_confirmed_frame: Frame,
    /// The most recently saved frame.
    ///
    /// # Formal Specification Alignment
    /// - **TLA+**: `lastSavedFrame` in `specs/tla/Rollback.tla`
    /// - **formal-spec.md**: INV-8 requires `last_saved_frame <= current_frame`
    last_saved_frame: Frame,
    /// The current simulation frame.
    ///
    /// # Formal Specification Alignment
    /// - **TLA+**: `currentFrame` in `specs/tla/Rollback.tla`
    /// - **formal-spec.md**: INV-1 requires monotonic increase (except rollback)
    current_frame: Frame,
    input_queues: ProofVec<InputQueue<T>>,
    /// Per-player pre-activation serving floors for reactivated slots
    /// (N-peer hot-join). `None` until
    /// [`Self::set_reactivation_floor`] arms a slot; see there for the full
    /// contract. Never read for 2-peer hot-join or non-hot-join sessions
    /// (nothing arms it), so their behavior is byte-identical.
    #[cfg(feature = "hot-join")]
    reactivation_floors: Vec<Option<ReactivationFloor<T::Input>>>,
    /// Test-only fault injection (#918): when `Some(n)`, the next `n` calls to
    /// `synchronized_inputs` succeed and every later call fails, so a test can
    /// let a rollback's replay complete and fail a later step of the same
    /// advance.
    #[cfg(test)]
    synchronized_inputs_budget_for_test: Option<usize>,
}

/// Pre-activation serving floor for a reactivated slot (N-peer hot-join).
///
/// [`InputQueue::reset_to_frame`] blanks the ring below the activation frame
/// `F`, but a SURVIVOR (unlike the wait-gated coordinator) can still be asked
/// for frames `< F` after its reopen: a late-arriving misprediction below `F`
/// rolls the simulation back across them, and a lagging spectator/replay
/// flush requests their confirmed inputs. Those frames must present EXACTLY
/// as the original pre-reopen simulation presented them — the agreed frozen
/// value with `Disconnected` status for frames in `(frozen_bound, F)` — or
/// fail closed where even that is impossible (frames at or below
/// `frozen_bound` belonged to the slot's live era, whose real ring history
/// the reset discarded). The one exception is frame `frozen_bound` itself
/// when the window is empty (`frozen_bound == F - 1`, a serve whose snapshot
/// sits at the slot's freeze frame): the floor records how that frame was
/// presented when it was armed and serves exactly that (#968). Without the
/// floor, a sub-`F` request either leaks
/// `InputStatus::Predicted` where every non-rolling-back peer simulated
/// `Disconnected` (silent status divergence) or fails deep inside the queue
/// (`SynchronizedInputsFailed` / `NoConfirmedInput`) once the joiner's real
/// inputs occupy the ring.
///
/// **Reachability of the `f <= frozen_bound` fail-closed arm (session-33
/// round-2 review): plain packet loss suffices — it is not adversarial-only.**
/// A lost-and-mispredicted third-slot input at a frame `<= f0`, still
/// outstanding when a prompt rejoin reopens the slot, rolls the simulation
/// back across the discarded live-era window and lands here, producing a
/// permanent `SynchronizedInputsFailed` halt on that survivor. That is the
/// intended fail-closed trade (pre-floor this was a silent value
/// divergence); the longer-term fix is gating the reopen on
/// `confirmed >= f0` with no pending sub-`f0` misprediction, so the window
/// can never be rolled across.
#[cfg(feature = "hot-join")]
#[derive(Copy, Clone)]
struct ReactivationFloor<I> {
    /// The activation frame `F`: frames `< F` take the pre-activation path.
    activation_frame: Frame,
    /// The pre-reactivation frozen bound (the slot's agreed freeze frame
    /// `f0`): frames in `(f0, F)` are served with the frozen value +
    /// `Disconnected`; frames `< f0` are unservable (fail closed), and so is
    /// `f0` itself unless `bound` records it.
    frozen_bound: Frame,
    /// The frozen value, captured when the floor is armed — the reopened
    /// queue's own tracked value is later overwritten by the joiner's real
    /// confirms, so it cannot be read lazily.
    frozen_input: Option<I>,
    /// How frame `frozen_bound` was presented when the floor was armed, kept
    /// only when the window `(frozen_bound, F)` is empty. A certified drop of
    /// the slot then cuts at `F - 1 == frozen_bound` and re-simulates that
    /// frame, which must present exactly as it first did (#968). `None` when
    /// the window is non-empty or the presentation is unknown.
    bound: Option<(I, InputStatus)>,
}

#[cfg(feature = "hot-join")]
impl<I: Copy + Default> ReactivationFloor<I> {
    /// How this floor presents `frame`: the frozen value with `Disconnected`
    /// inside the window `(frozen_bound, F)`, the recorded presentation at
    /// `frozen_bound`, and `None` (unservable) anywhere else below `F`.
    fn presentation(&self, frame: Frame) -> Option<(I, InputStatus)> {
        if self.frozen_bound < frame && frame < self.activation_frame {
            Some((
                self.frozen_input.unwrap_or_default(),
                InputStatus::Disconnected,
            ))
        } else if frame == self.frozen_bound {
            self.bound
        } else {
            None
        }
    }
}

/// Builds an `InternalErrorStructured`/`IndexOutOfBounds` error tagged with
/// the literal collection name `"input_queues"`. Concentrating the literal
/// in one place avoids drift between callsites and removes the structured-
/// error ceremony from the surrounding control flow.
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

/// Freeze and reactivation state for [`SyncLayer`].
///
/// Extracted from `sync_layer/mod.rs` as a behavior-preserving module split
/// (#593). These remain inherent methods on [`SyncLayer`].
mod freeze;

/// Input ingestion, synchronization, and confirmation for [`SyncLayer`].
///
/// Extracted from `sync_layer/mod.rs` as a behavior-preserving module split
/// (#593). These remain inherent methods on [`SyncLayer`].
mod inputs;

/// Seek and snapshot transfer for [`SyncLayer`].
///
/// Extracted from `sync_layer/mod.rs` as a behavior-preserving module split
/// (#593). These remain inherent methods on [`SyncLayer`].
mod snapshot;

impl<T: Config> SyncLayer<T> {
    /// Creates a new `SyncLayer` instance with given values and default queue length.
    ///
    /// Note: This function exists for backward compatibility and testing.
    /// The main construction path uses `with_queue_length` via `SessionBuilder`.
    #[allow(dead_code)]
    #[must_use]
    pub fn new(num_players: usize, max_prediction: usize) -> Self {
        Self::with_queue_length(
            num_players,
            max_prediction,
            crate::input_queue::INPUT_QUEUE_LENGTH,
        )
    }

    /// Creates a new `SyncLayer` instance with a custom input queue length.
    ///
    /// # Arguments
    /// * `num_players` - The number of players in the session
    /// * `max_prediction` - Maximum frames of prediction allowed
    /// * `queue_length` - The size of the input queue circular buffer per player
    ///
    /// Production construction uses [`Self::try_with_queue_length`] so invalid
    /// configuration and failed reservations can be returned as structured
    /// errors. This compatibility wrapper reports the error and returns an
    /// empty internal layer rather than panicking or allocating unchecked.
    ///
    /// # Degraded fallback
    ///
    /// On error this returns a layer with `num_players == 0`, `max_prediction
    /// == 0`, and no input queues — a valid-but-inert object that cannot
    /// advance frames. This wrapper exists only for backward compatibility and
    /// internal testing (`SyncLayer` is re-exported under
    /// [`__internal`](crate::__internal) with no stability guarantees); the
    /// production session path never hits this fallback because it constructs
    /// via the fallible [`Self::try_with_queue_length`] and propagates the
    /// structured error. Callers that need to distinguish or recover from
    /// construction failures must use the fallible constructor directly.
    #[must_use]
    pub fn with_queue_length(
        num_players: usize,
        max_prediction: usize,
        queue_length: usize,
    ) -> Self {
        match Self::try_with_queue_length(num_players, max_prediction, queue_length) {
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
                    max_prediction: 0,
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

    /// Creates a new `SyncLayer`, returning a structured error if any backing
    /// buffer cannot be reserved.
    pub(crate) fn try_with_queue_length(
        num_players: usize,
        max_prediction: usize,
        queue_length: usize,
    ) -> Result<Self, FortressError> {
        Self::try_with_ring_capacity(num_players, max_prediction, queue_length, queue_length)
    }

    fn try_with_ring_capacity(
        num_players: usize,
        max_prediction: usize,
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

        let saved_states = SavedStates::try_new(max_prediction)?;

        Ok(Self {
            num_players,
            max_prediction,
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

    /// Creates the `SyncLayer` of a P2P session: input delays are limited by
    /// `queue_length`, but every ring holds `2 * queue_length` frames (#894).
    ///
    /// The handshake carries neither peer's delay, so a remote peer may run
    /// at any delay its own builder accepts. A's ring for B must hold every
    /// frame from the oldest one A may not reclaim to B's newest input. With
    /// `P` for `max_prediction` and `d` for a delay, that span is at most
    /// `P_A + d_A + max(P_B, 1) + d_B`: A may be held at its own prediction
    /// cap with its current frame's input already sent, and B predicts past
    /// what it confirmed of A's input (one frame in lockstep) before adding
    /// its delay. Each builder enforces `P + d <= queue_length - 1`, so the
    /// span is at most `2 * queue_length - 1` when both peers share an
    /// `InputQueueConfig`. Peers with different `queue_length` values are not
    /// covered (#912). A ring of `queue_length + max_prediction` overflows
    /// once both peers use a delay. Retained occupancy can exceed this span by
    /// one input: the tightest legal case (lockstep, both delays
    /// `queue_length - 1`) fills all `2 * queue_length` slots, which
    /// `asymmetric_legal_input_delays_survive_a_stalled_peer` pins.
    pub(crate) fn try_for_p2p(
        num_players: usize,
        max_prediction: usize,
        queue_length: usize,
    ) -> Result<Self, FortressError> {
        // An unrepresentable length saturates and fails as an allocation,
        // like any other ring the platform cannot reserve.
        Self::try_with_ring_capacity(
            num_players,
            max_prediction,
            queue_length,
            queue_length.saturating_mul(2),
        )
    }

    /// Returns the current simulation frame.
    ///
    /// # Note
    /// This method is exposed via `__internal` for testing. It is not part of the stable public API.
    #[must_use]
    pub fn current_frame(&self) -> Frame {
        self.current_frame
    }

    /// Advances the simulation by one frame.
    ///
    /// Uses safe arithmetic that reports a violation if overflow would occur.
    /// In practice, at 60 FPS, it would take over a year to reach `i32::MAX`,
    /// but we detect and report it gracefully rather than panicking.
    ///
    /// # Note
    /// This method is exposed via `__internal` for testing. It is not part of the stable public API.
    pub fn advance_frame(&mut self) {
        self.current_frame = safe_frame_add!(self.current_frame, 1, "SyncLayer::advance_frame");
    }

    /// Earliest input frame that any in-window rollback may still request.
    /// Frames strictly before this floor are outside the saved-state window and
    /// may be reclaimed from a full input ring.
    fn rollback_window_floor(&self) -> Frame {
        let prediction = i32::try_from(self.max_prediction).unwrap_or(i32::MAX);
        Frame::new(
            self.current_frame
                .as_i32()
                .saturating_sub(prediction)
                .max(0),
        )
    }

    /// Earliest frame from which every live input queue still retains confirmed
    /// inputs.
    ///
    /// Rollback can clamp a below-window target up to
    /// [`Self::rollback_window_floor`], but confirmation may already have
    /// discarded frames down to `confirmed - 1`. A re-simulation must start no
    /// earlier than this shared retained floor. Empty queues do not constrain
    /// it; returns [`Frame::NULL`] when no queue retains an input.
    #[cfg(test)]
    pub(crate) fn oldest_retained_input_frame(&self) -> Frame {
        let mut oldest: Option<Frame> = None;
        for queue in self.input_queues.iter() {
            // Empty queues (a peer dropped before its first input, or a
            // hot-join reactivated slot whose ring is blanked) do not constrain
            // the floor: `synchronized_inputs` serves them from frozen/default
            // or reactivation-floor semantics. Only queues with retained ring
            // history can make an earlier target unloadable.
            let Some(range) = queue.retained_input_range() else {
                continue;
            };
            oldest = Some(oldest.map_or(range.first, |current| current.max(range.first)));
        }
        oldest.unwrap_or(Frame::NULL)
    }

    /// Oldest frame every live queue can actually serve, including
    /// pre-activation frames provided by a hot-join reactivation floor.
    ///
    /// `oldest_retained_input_frame` reports the oldest ring entry. A reopened
    /// slot's ring begins at its activation frame, but its
    /// [`ReactivationFloor`] can still serve the frozen
    /// `(frozen_bound, activation_frame)` window, or the bound frame of an
    /// empty one, exactly as the pre-reopen simulation did. A rollback target
    /// there is servable and must not be raised merely because the ring's
    /// oldest entry is newer. Queues with no retained range (empty/frozen) impose no
    /// constraint here; `synchronized_inputs` serves them from frozen/default
    /// semantics. `Frame::NULL` means no live queue constrains the target.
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
                    // `synchronized_inputs` serves a disconnected slot from
                    // its frozen value for every frame strictly above
                    // `last_frame`, independent of the ring. Frames at or
                    // below `last_frame` still need the retained ring. The
                    // minimum servable frame is therefore whichever of those
                    // two windows starts earlier.
                    let frozen_first = status.last_frame.saturating_add(1);
                    first = first.min(frozen_first);
                }
            }
            #[cfg(feature = "hot-join")]
            if let Some(floor) = self.reactivation_floors.get(index).and_then(Option::as_ref) {
                // The floor serves frames in `(frozen_bound, activation_frame)`
                // with the agreed frozen value, so a rollback target below the
                // activation frame can still be servable even when the reopened
                // ring begins at the activation frame.
                if floor.frozen_bound < floor.activation_frame {
                    first = first.min(floor.frozen_bound.saturating_add(1));
                }
                // With an empty window it also serves `frozen_bound` (#968).
                if floor.bound.is_some() {
                    first = first.min(floor.frozen_bound);
                }
            }
            oldest = Some(oldest.map_or(first, |current| current.max(first)));
        }
        oldest.unwrap_or(Frame::NULL)
    }

    /// Saves the current game state.
    ///
    /// This method relies on the invariant that `current_frame` is always valid
    /// (`>= 0`). Construction initializes it to `0`; frame-advance increments it;
    /// rollback and hot-join seek paths validate their target frames before
    /// assigning it.
    ///
    /// # Note
    /// This method is exposed via `__internal` for testing. It is not part of the stable public API.
    pub fn save_current_state(&mut self) -> FortressRequest<T> {
        self.last_saved_frame = self.current_frame;
        // Use match to handle the theoretical error case gracefully instead of panicking.
        // In the impossible case of an invalid frame, create a default cell.
        let cell = match self.saved_states.get_cell(self.current_frame) {
            Ok(cell) => cell,
            Err(_) => {
                // This should never happen due to our invariants, but if it does,
                // report it and return a default cell to avoid panicking.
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

    /// Restores `last_saved_frame` after an advance returned `Err` without a
    /// rollback. That `Err` drops the advance's `SaveGameState` requests, so
    /// the application never saved the frames `save_current_state` recorded;
    /// the retry must see the last save it did perform (#933).
    pub(crate) fn forget_dropped_saves(&mut self, last_saved_frame: Frame) {
        // The advance did not move `current_frame`, so the entry value still
        // satisfies INV-8 (`last_saved_frame <= current_frame`). In Sparse
        // mode the failed advance may already have confirmed, and discarded
        // inputs, up to the dropped save, so `last_confirmed_frame` can sit
        // above the restored frame until the retry. Those frames are
        // confirmed, so the retry saves the current frame again before
        // confirming further. A retry whose confirmed frame was gossiped
        // lower in the meantime is handled as before this fix: its rollback
        // target is raised to the oldest input still kept.
        self.last_saved_frame = last_saved_frame;
    }

    /// Sets the frame delay for a player.
    ///
    /// # Errors
    /// - Returns [`FortressError::InvalidPlayerHandle`] if `player_handle >= num_players`.
    /// - Returns [`FortressError::InternalErrorStructured`] with
    ///   [`InternalErrorKind::IndexOutOfBounds`] (name `"input_queues"`) if
    ///   the input-queue entry for `player_handle` is missing. This indicates
    ///   an internal-invariant violation and should not occur in correct code.
    /// - Surfaces every error variant that
    ///   [`InputQueue::set_frame_delay`](crate::__internal::InputQueue::set_frame_delay)
    ///   can return:
    ///   - [`FortressError::InvalidRequestStructured`] with
    ///     [`InvalidRequestKind::FrameDelayTooLarge`] if `delay` exceeds the
    ///     queue's `max_frame_delay()`.
    ///   - [`FortressError::InvalidRequestStructured`] with
    ///     [`InvalidRequestKind::InputDelayDecreaseUnsupported`] if `delay`
    ///     is strictly less than the current frame delay and inputs have
    ///     already been added (mid-session decreases are unsupported).
    ///   - [`FortressError::InternalErrorStructured`] with
    ///     [`InternalErrorKind::IndexOutOfBounds`] (name `"inputs"`) if the
    ///     queue's most-recent input slot cannot be located while computing
    ///     the gap-fill source — an internal-invariant violation.
    ///   - [`FortressError::InternalErrorStructured`] with
    ///     [`InternalErrorKind::InputQueueGapFillFailed`] if a replicated
    ///     gap-fill frame cannot be appended (queue overflow or
    ///     prediction-frame collision) — an internal-invariant violation.
    ///
    /// [`InvalidRequestKind::FrameDelayTooLarge`]: crate::error::InvalidRequestKind::FrameDelayTooLarge
    /// [`InvalidRequestKind::InputDelayDecreaseUnsupported`]: crate::error::InvalidRequestKind::InputDelayDecreaseUnsupported
    /// [`InternalErrorKind::InputQueueGapFillFailed`]: crate::error::InternalErrorKind::InputQueueGapFillFailed
    ///
    /// # Note
    /// This method is exposed via `__internal` for testing. It is not part of the stable public API.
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

    /// Returns the current frame delay for a player.
    ///
    /// # Errors
    /// - Returns [`FortressError::InvalidPlayerHandle`] if `player_handle >= num_players`.
    /// - Returns [`FortressError::InternalErrorStructured`] with
    ///   [`InternalErrorKind::IndexOutOfBounds`] (name `"input_queues"`) if
    ///   the input-queue entry for `player_handle` is missing. This indicates
    ///   an internal-invariant violation and should not occur in correct code.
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

    /// Returns the maximum allowed frame delay for any player in this `SyncLayer`.
    ///
    /// All input queues share the same configured `queue_length`, so this is
    /// the same value for every player, even where the rings hold more frames
    /// (see [`Self::try_for_p2p`]). Returns `0` when no input queues are
    /// present, which only occurs in degenerate sessions with zero players.
    #[must_use]
    pub fn max_frame_delay(&self) -> usize {
        self.input_queues
            .first()
            .map_or(0, InputQueue::max_frame_delay)
    }

    /// Returns the most recently added input frame for the given player, or
    /// [`Frame::NULL`] if no inputs have been added yet.
    ///
    /// # Errors
    /// Returns a [`FortressError`] if `player_handle >= num_players`.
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

    /// Returns the confirmed input for the given player at the given frame.
    /// Used by the session layer to retrieve the replicated gap-fill bytes
    /// after a mid-session frame-delay increase.
    ///
    /// # Errors
    /// Returns a [`FortressError`] if `player_handle >= num_players`, the
    /// queue's slot does not contain `frame`, or the queue is missing.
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

    /// Pre-validates that a subsequent call to [`Self::freeze_player`] for
    /// `player_handle` would succeed.
    ///
    /// Returns the exact same error variant ([`FortressError::InvalidPlayerHandle`]
    /// or [`InternalErrorKind::IndexOutOfBounds`]) that [`Self::freeze_player`]
    /// would produce for the same handle. This lets callers pre-validate every
    /// handle in a multi-handle endpoint before performing any state-mutating
    /// work, so the freeze step can be made transactional (all-or-nothing) —
    /// the application-level graceful-drop contract is honored for every
    /// handle, or no handle.
    ///
    /// # Errors
    /// - Returns [`FortressError::InvalidPlayerHandle`] if `player_handle` is
    ///   out of range for this sync layer.
    /// - Returns [`FortressError::InternalErrorStructured`] with
    ///   [`InternalErrorKind::IndexOutOfBounds`] if no input queue exists for
    ///   `player_handle` (an internal-invariant violation).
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

    /// Returns the exact contiguous confirmed-input interval retained for one
    /// player queue.
    #[allow(dead_code)] // D14 session orchestration consumes this substrate next.
    pub(crate) fn retained_input_range(
        &self,
        handle: PlayerHandle,
    ) -> Result<Option<RetainedInputRange>, TransactionalHistoryError> {
        self.history_queue(handle)
            .map(InputQueue::retained_input_range)
    }

    /// Returns whether any player queue has ever retained one slot less than
    /// its configured queue length.
    pub(crate) fn input_ring_within_one_slot_of_capacity_seen(&self) -> bool {
        self.input_queues
            .iter()
            .any(InputQueue::within_one_slot_of_capacity_seen)
    }

    /// Returns whether any player queue has ever retained one slot less than
    /// its physical ring capacity, which is twice the configured length for
    /// P2P sessions (#894).
    pub(crate) fn input_ring_within_one_slot_of_physical_capacity_seen(&self) -> bool {
        self.input_queues
            .iter()
            .any(InputQueue::within_one_slot_of_physical_capacity_seen)
    }

    /// Validates retained overlaps and installs only a sequential missing
    /// suffix for `handle`, bounded by that queue's fixed capacity.
    #[allow(dead_code)] // D14 session orchestration consumes this substrate next.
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

    /// Atomically freezes every named player queue at its retained cut.
    ///
    /// All handles, duplicates, and cut inputs are checked before the first
    /// queue mutation. With the exclusive layer borrow held, the commit pass is
    /// therefore infallible and cannot leave a multi-handle endpoint partially
    /// frozen.
    #[allow(dead_code)] // D14 session orchestration consumes this substrate next.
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
                // A cut inside a reactivated slot's floor window freezes with
                // the floor's value: the reopen blanked the ring there, and
                // the floor is the history every participant agrees on (#964).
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
                    // Validated above: the floor serves this cut.
                    queue.refreeze_with_value(floor_value);
                    continue;
                }
                queue.freeze_at_prevalidated_cut(cut);
            }
        }
        Ok(())
    }

    /// Test-only invariant fault injection for disconnect error-path regressions.
    #[cfg(test)]
    pub(crate) fn truncate_input_queues_for_test(&mut self, len: usize) {
        self.input_queues.truncate(len);
    }

    /// Lets the next `calls` calls to `synchronized_inputs` succeed and fails
    /// every later one (#918 fault injection).
    #[cfg(test)]
    pub(crate) fn fail_synchronized_inputs_after_for_test(&mut self, calls: usize) {
        self.synchronized_inputs_budget_for_test = Some(calls);
    }

    /// Test-only view of the input queues, for whole-state comparisons.
    #[cfg(test)]
    pub(crate) fn input_queues_for_test(&self) -> &[InputQueue<T>] {
        &self.input_queues
    }

    /// Resets the prediction state for all input queues.
    ///
    /// # Note
    /// This method is exposed via `__internal` for testing. It is not part of the stable public API.
    pub fn reset_prediction(&mut self) {
        for queue in self.input_queues.iter_mut() {
            queue.reset_prediction();
        }
    }

    /// Resets the prediction state of every queue with a detected misprediction.
    /// Any other queue keeps its open prediction, so a real input that arrives
    /// later is still compared with the value the session simulated.
    pub(crate) fn reset_detected_mispredictions(&mut self) {
        for queue in self.input_queues.iter_mut() {
            if !queue.first_incorrect_frame().is_null() {
                queue.reset_prediction();
            }
        }
    }

    /// Captures the state a rollback mutates before its replay can fail: the
    /// frame cursors and every queue's prediction state (#900). Fails, before
    /// anything is mutated, only if the checkpoint buffer cannot be reserved.
    pub(crate) fn rollback_checkpoint(
        &self,
    ) -> Result<RollbackCheckpoint<T::Input>, FortressError> {
        let mut checkpoint = RollbackCheckpoint::new();
        self.rollback_checkpoint_into(&mut checkpoint)?;
        Ok(checkpoint)
    }

    /// [`Self::rollback_checkpoint`] into a reused buffer: once `checkpoint`
    /// has held this layer's queues, capturing again allocates nothing. A
    /// caller that checkpoints every frame (`SyncTestSession`, #918) keeps one.
    /// On failure the layer is unchanged, but `checkpoint` is not a valid
    /// capture (its queue list is cleared): return the error rather than
    /// restoring it.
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

    /// Puts back the state [`Self::rollback_checkpoint`] or
    /// [`Self::rollback_checkpoint_into`] captured from this layer, undoing a
    /// rollback's `load_frame`, `reset_prediction`, and partial replay.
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

    /// Finds the newest saved frame in the circular buffer that is loadable as a
    /// rollback target within `[lower_bound, upper_bound]` AND strictly before
    /// `current_frame`, returning [`Frame::NULL`] when no such state is present.
    ///
    /// Both bounds are inclusive. The result is additionally constrained to lie
    /// strictly in the past (`< current_frame`), since a rollback can only load a
    /// frame that has already been advanced past. The returned frame, when
    /// non-NULL, is guaranteed to satisfy [`Self::load_frame`]'s preconditions
    /// (its cell's stamped frame equals the returned frame), so a subsequent
    /// `load_frame` call cannot fail with `WrongSavedFrame`.
    ///
    /// This is used by sparse-save rollback to locate an *earlier* checkpoint
    /// when the sole tracked `last_saved_frame` sits ABOVE the rollback target a
    /// gossip-lowered disconnect demands: the contaminated `last_saved_frame`
    /// state embeds the dropped peer's pre-convergence inputs, so re-simulating
    /// from it cannot reproduce the agreed history. The circular buffer often
    /// still holds the previous sparse checkpoint (taken at or below the agreed
    /// freeze frame, where the dropped slot's value is identical across
    /// survivors), and loading that one lets re-simulation converge.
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

    /// Loads the gamestate indicated by `frame_to_load`.
    ///
    /// # Errors
    /// Returns `FortressError::InvalidFrameStructured` if:
    /// - `frame_to_load` is `NULL_FRAME`
    /// - `frame_to_load` is not in the past (>= current_frame)
    /// - `frame_to_load` is outside the prediction window
    /// - The saved state for `frame_to_load` doesn't exist or has wrong frame
    ///
    /// # Note
    /// This method is exposed via `__internal` for testing. It is not part of the stable public API.
    pub fn load_frame(
        &mut self,
        frame_to_load: Frame,
    ) -> Result<FortressRequest<T>, FortressError> {
        // The state should not be the current state or the state should not be in the future or too far away in the past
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

        let prediction = i32::try_from(self.max_prediction).unwrap_or(i32::MAX);
        if frame_to_load.as_i32() < self.current_frame.as_i32().saturating_sub(prediction) {
            return Err(FortressError::InvalidFrameStructured {
                frame: frame_to_load,
                reason: InvalidFrameReason::OutsidePredictionWindow {
                    current_frame: self.current_frame,
                    max_prediction: self.max_prediction,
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
        // Update last_saved_frame to maintain invariant: last_saved_frame <= current_frame
        // After rollback, we're working from the loaded state, which is now our reference point
        self.last_saved_frame = frame_to_load;

        Ok(FortressRequest::LoadGameState {
            cell,
            frame: frame_to_load,
        })
    }

    /// Finds the earliest incorrect frame detected by the individual input queues
    pub(crate) fn check_simulation_consistency(&self, mut first_incorrect: Frame) -> Frame {
        for queue in self.input_queues.iter() {
            let incorrect = queue.first_incorrect_frame();
            if !incorrect.is_null() && (first_incorrect.is_null() || incorrect < first_incorrect) {
                first_incorrect = incorrect;
            }
        }
        first_incorrect
    }

    /// Returns the number of players that have incorrect predictions at or before
    /// `disconnect_frame`, without allocating. Used by always-on metrics counters.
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

    /// Returns the player handles that have incorrect predictions at or before `disconnect_frame`.
    /// Used by telemetry to identify which players' inputs were mispredicted.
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

    /// Returns a gamestate through given frame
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

    /// Returns the latest saved frame.
    ///
    /// # Note
    /// This method is exposed via `__internal` for testing. It is not part of the stable public API.
    #[must_use]
    pub fn last_saved_frame(&self) -> Frame {
        self.last_saved_frame
    }

    /// Returns the latest confirmed frame.
    ///
    /// # Note
    /// This method is exposed via `__internal` for testing. It is not part of the stable public API.
    #[must_use]
    pub fn last_confirmed_frame(&self) -> Frame {
        self.last_confirmed_frame
    }
}

/// Compile-time guarantee that the fallback inside
/// [`SyncLayer::with_queue_length`] is sound: the library constant
/// the fallback hands to `InputQueue::with_queue_length` must satisfy
/// that function's `>= 2` precondition. Evaluated in every build —
/// not only `#[cfg(test)]` — so the compiler refuses any future
/// regression that violates it (e.g., a new feature gate that
/// accidentally reduces `INPUT_QUEUE_LENGTH` below 2).
const _INPUT_QUEUE_LENGTH_IS_VALID: () = {
    assert!(crate::input_queue::INPUT_QUEUE_LENGTH >= 2);
};

impl<T: Config> InvariantChecker for SyncLayer<T> {
    /// Checks the invariants of the SyncLayer.
    ///
    /// # Invariants
    ///
    /// 1. `num_players` must be > 0
    /// 2. `max_prediction` must be > 0
    /// 3. `current_frame` must be >= 0
    /// 4. `last_confirmed_frame` must be <= `current_frame`
    /// 5. `last_saved_frame` must be <= `current_frame`
    /// 6. Input queues count must match `num_players`
    /// 7. Saved states count must be `max_prediction + 1`
    /// 8. All input queues must pass their invariant checks
    fn check_invariants(&self) -> Result<(), InvariantViolation> {
        // Invariant 1: num_players > 0
        if self.num_players == 0 {
            return Err(InvariantViolation::new(
                "SyncLayer",
                "num_players must be greater than 0",
            ));
        }

        // Invariant 2: max_prediction > 0
        if self.max_prediction == 0 {
            return Err(InvariantViolation::new(
                "SyncLayer",
                "max_prediction must be greater than 0",
            ));
        }

        // Invariant 3: current_frame >= 0
        if self.current_frame.as_i32() < 0 {
            return Err(
                InvariantViolation::new("SyncLayer", "current_frame must be non-negative")
                    .with_field_value("current_frame", self.current_frame),
            );
        }

        // Invariant 4: last_confirmed_frame <= current_frame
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

        // Invariant 5: last_saved_frame <= current_frame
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

        // Invariant 6: input queues count matches num_players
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

        // Invariant 7: saved states count is max_prediction + 1
        let expected_states = self.max_prediction.saturating_add(1);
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

        // Invariant 8: all input queues pass their invariant checks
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

// ###################
// # KANI PROOFS     #
// ###################

/// Kani proofs for SyncLayer state consistency.
///
/// These proofs verify:
/// - INV-1: Frame monotonicity (current_frame never decreases except during rollback)
/// - INV-7: Confirmed frame consistency (last_confirmed_frame <= current_frame)
/// - INV-8: Saved frame consistency (last_saved_frame <= current_frame)
/// - State cell management and rollback bounds
///
/// Note: Requires Kani verifier. Install with:
///   cargo install --locked kani-verifier
///   cargo kani setup
///
/// Run proofs with:
///   cargo kani --tests
///
/// ## Unwind Bound Guidelines for SyncLayer Proofs
///
/// SyncLayer construction is more expensive than InputQueue because it creates:
/// - Multiple InputQueues (one per player), each with Vec of INPUT_QUEUE_LENGTH elements
/// - SavedStates with (max_prediction + 1) cells
///
/// Recommended unwind bounds for `SyncLayer::new(num_players, max_prediction)`:
/// - Base: 12-15 for construction with small num_players (1-2) and max_prediction (1-3)
/// - Add loop iterations for any additional loops in the proof
///
/// If proofs timeout:
/// 1. Use concrete values instead of symbolic (kani::any())
/// 2. Reduce loop iteration counts
/// 3. Avoid calling complex methods like `add_remote_input` which involve InputQueue operations
/// 4. Test one behavior at a time rather than multiple assertions in one proof
///
/// ## Measured CBMC cost breakdown for SyncLayer proofs (2026-06)
///
/// The Tier-3 SyncLayer proofs were observed to blow up CBMC. Controlled
/// before/after measurement isolated TWO independent, additive costs:
///
/// 1. **Symbolic-execution (symex) time** — dominated by modeling
///    `GameStateCell`'s `Arc<parking_lot::Mutex<GameState>>` (atomic refcounts,
///    `Weak` teardown, parking_lot's word-lock). This is addressed by the
///    `#[cfg(kani)]` representation of `GameStateCell` (see `game_state_cell.rs`),
///    which swaps the atomic `Arc<Mutex>` for a single-threaded `Rc<RefCell>`
///    under Kani only (sound: proofs are single-threaded; zero production
///    impact because `cfg(kani)` is inactive in every normal build). Measured
///    effect on `proof_confirmed_frame_bounded`: symex 265s -> 8s.
/// 2. **Propositional-reduction (SAT) memory** — dominated by modeling Rust's
///    heap-`Vec` allocator (`RawVec`, `Layout::array`'s SAT-hard 64-bit
///    `size_of::<U>() * count` multiply, plus the capacity-overflow / `grow` /
///    `deallocate` paths) reached via `SavedStates::try_new`,
///    `InputQueue::try_with_queue_length`, and the `input_queues` vector — all
///    routed through `crate::error::try_with_capacity`. This is a *per-operation*
///    cost, independent of the element count, so shrinking sizes does not help.
///    It is addressed by backing those vectors with the `#[cfg(kani)]`
///    `InlineVec` (in `crate::proof_vec`): a stack `[Option<T>; CAP]` with no heap
///    allocation, so CBMC models a fixed-size object with no allocator circuit at
///    all. Kani-only; zero production impact (`ProofVec<T>` is exactly `Vec<T>`
///    in every real build). Measured: the rollback proofs went from ~20 GB / OOM
///    to a few seconds each.
///
/// Practical rule: build every runtime-sized collection through
/// `try_with_capacity` (so it gets the heap-free `InlineVec` backing under Kani),
/// concretize construction parameters to the minimum that still exercises the
/// asserted invariant, and `core::mem::forget` the constructed layer at the end
/// of a proof when its only remaining cost is the `[Option<T>; CAP]` drop loop
/// (orthogonal to the asserted property; needed when the proof's unwind bound is
/// below `CAP + 1`).
///
/// Critical anti-pattern (regression caught 2026-05-09): a `kani::any()` value
/// that flows into a function and becomes a *loop bound* causes CBMC path
/// explosion. Symbolic values are safe when they only size data structures
/// (single allocation), but lethal when they bound loops the verifier must
/// unroll. If a proof using kani::any() hangs or causes runner shutdown,
/// concretize the parameter that flows into the loop bound.
#[cfg(kani)]
// Syntax-only cargo-mutants skip marker; Kani owns this cfg-disabled proof module.
#[cfg_attr(any(), mutants::skip)]
mod kani_sync_layer_proofs;

#[cfg(all(test, feature = "hot-join"))]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod hot_join_sync_layer_tests;
