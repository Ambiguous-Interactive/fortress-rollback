//! The two limits on how far a session runs ahead. Each is a type, so that one cannot stand for the
//! other (#1262, #1306).

use std::fmt;

/// `max_prediction`: how many frames the game may run past the inputs that it received.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct PredictionWindow(usize);

impl PredictionWindow {
    pub(crate) const fn new(max_prediction: usize) -> Self {
        Self(max_prediction)
    }

    pub(crate) const fn frames(self) -> usize {
        self.0
    }

    pub(crate) const fn is_lockstep(self) -> bool {
        self.0 == 0
    }
}

/// How many frames the game may run past the confirmed frame, and so the deepest correction.
///
/// With one other machine, a frame is confirmed as soon as its inputs arrive, and this is the
/// [`PredictionWindow`]. With more, confirmation also waits for every machine's report, which takes
/// one more trip. Twice the window keeps that wait from stopping the game (#1244), while the
/// [`PredictionWindow`] still limits how far it runs past the inputs it received.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct RollbackWindow(usize);

impl RollbackWindow {
    pub(crate) const fn new(prediction: PredictionWindow, remote_machines: usize) -> Self {
        if remote_machines > 1 {
            Self(prediction.0.saturating_mul(2))
        } else {
            Self(prediction.0)
        }
    }

    /// A window of exactly this many frames, for a layer without a session.
    pub(crate) const fn exactly(frames: usize) -> Self {
        Self(frames)
    }

    pub(crate) const fn frames(self) -> usize {
        self.0
    }

    pub(crate) const fn saturating_add(self, frames: usize) -> usize {
        self.0.saturating_add(frames)
    }

    pub(crate) fn as_i32(self) -> i32 {
        i32::try_from(self.0).unwrap_or(i32::MAX)
    }
}

impl fmt::Display for RollbackWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}
