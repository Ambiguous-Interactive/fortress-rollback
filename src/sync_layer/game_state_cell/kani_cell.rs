//! The Kani-only `GameStateCell`: a non-atomic `Rc<RefCell<..>>` instead of `Arc<Mutex<..>>`.
//! The package leaves this file out (#1269).
//!
//! Kani proofs are single-threaded, so the thread-safe machinery (atomic refcounts, `Weak`
//! teardown, the parking_lot word lock) only serves to blow up CBMC's SAT solver.

use core::cell::RefCell;
use std::ops::Deref;
use std::rc::Rc;

use crate::frame_info::GameState;
use crate::report_violation;
use crate::telemetry::{ViolationKind, ViolationSeverity};
use crate::Frame;

/// Kani-only representation: a non-atomic `Rc<RefCell<..>>`. See the module-level
/// import comment for why. The public API is identical to the production struct.
pub struct GameStateCell<T>(pub(crate) Rc<RefCell<GameState<T>>>);

/// Kani version: builds the non-atomic `Rc<RefCell<..>>` representation.
impl<T> Default for GameStateCell<T> {
    fn default() -> Self {
        Self(Rc::new(RefCell::new(GameState::default())))
    }
}

/// Kani version: shallow `Rc::clone` of the shared cell.
impl<T> Clone for GameStateCell<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T> std::fmt::Debug for GameStateCell<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self.0.borrow();
        f.debug_struct("GameStateCell")
            .field("frame", &inner.frame)
            .field("checksum", &inner.checksum)
            .finish_non_exhaustive()
    }
}

/// Kani version: a `RefMut` projected to the inner `T`. Single-threaded
/// interior-mutability borrow that models the production `MappedMutexGuard`.
pub struct GameStateAccessor<'c, T>(core::cell::RefMut<'c, T>);

impl<T> Deref for GameStateAccessor<'_, T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T> GameStateAccessor<'_, T> {
    /// Kani version of [`as_mut_dangerous()`]. See the production version for
    /// the full safety contract.
    pub fn as_mut_dangerous(&mut self) -> &mut T {
        &mut self.0
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for GameStateAccessor<'_, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("GameStateAccessor").field(&*self.0).finish()
    }
}

impl<T> GameStateCell<T> {
    /// Saves a game state into the cell (Kani version).
    ///
    /// See the production version for full documentation and examples.
    pub fn save(&self, frame: Frame, data: Option<T>, checksum: Option<u128>) -> bool {
        if frame.is_null() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::StateManagement,
                "Attempted to save state with null frame"
            );
            return false;
        }
        let mut state = self.0.borrow_mut();
        state.frame = frame;
        state.data = data;
        state.checksum = checksum;
        true
    }

    /// Kani version of [`data()`](Self::data). Projects a `RefMut` to the inner
    /// `Option<T>`, returning `None` (releasing the borrow) when no data exists.
    #[must_use]
    pub fn data(&self) -> Option<GameStateAccessor<'_, T>> {
        let guard = self.0.borrow_mut();
        if guard.data.is_none() {
            return None;
        }
        // Project the RefMut down to the inner `T`. `core::cell::RefMut::map`
        // requires the closure to return a reference; we have already confirmed
        // `data` is `Some`, so the `expect` cannot fire.
        let mapped = core::cell::RefMut::map(guard, |state| {
            state
                .data
                .as_mut()
                .expect("data presence checked before projection")
        });
        Some(GameStateAccessor(mapped))
    }

    /// Returns the frame number for this saved state (Kani version).
    #[must_use]
    pub fn frame(&self) -> Frame {
        self.0.borrow().frame
    }

    /// Returns whether the cell currently holds game-state data (Kani version).
    //
    // Kani owns this cfg-disabled variant; the default body is mutation-tested.
    #[cfg_attr(any(), mutants::skip)]
    #[must_use]
    pub(crate) fn has_data(&self) -> bool {
        self.0.borrow().data.is_some()
    }

    /// Returns the checksum for this saved state (Kani version).
    #[must_use]
    pub fn checksum(&self) -> Option<u128> {
        self.0.borrow().checksum
    }
}
