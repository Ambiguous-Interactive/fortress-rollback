use std::collections::{vec_deque::Drain, VecDeque};
use std::iter::FusedIterator;

use crate::{Config, EventKind, FortressEvent};

/// Whether an event should survive queue pressure ahead of routine updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EventRetention {
    Routine,
    Durable,
}

/// Classifies every public event kind for bounded-queue retention.
///
/// Routine progress and advisory events may be superseded by newer observations.
/// Durable events describe lifecycle changes, link-state transitions, or faults
/// that applications commonly need to act on.
const fn event_retention(kind: EventKind) -> EventRetention {
    match kind {
        EventKind::Synchronizing
        | EventKind::WaitRecommendation
        | EventKind::InputDelayRecommendation => EventRetention::Routine,
        EventKind::Synchronized
        | EventKind::Disconnected
        | EventKind::NetworkInterrupted
        | EventKind::NetworkResumed
        | EventKind::DesyncDetected
        | EventKind::SyncTimeout
        | EventKind::IncompatibleSession
        | EventKind::ReplayDesync
        | EventKind::SpectatorDivergence
        | EventKind::PeerDropped => EventRetention::Durable,
        #[cfg(feature = "hot-join")]
        EventKind::JoinRequested => EventRetention::Routine,
        #[cfg(feature = "hot-join")]
        EventKind::PeerJoined => EventRetention::Durable,
    }
}

/// Removes one event to restore a bounded queue after overflow.
///
/// The oldest routine event is removed first, wherever it sits in the queue.
/// If the queue contains only durable events, the oldest durable event is
/// removed: bounded allocation remains mandatory even during a fault storm.
/// Relative order among all retained events is preserved.
#[cfg(test)]
pub(crate) fn remove_event_for_overflow<T: Config>(
    queue: &mut VecDeque<FortressEvent<T>>,
) -> Option<FortressEvent<T>> {
    let routine_index = queue
        .iter()
        .position(|event| event_retention(event.kind()) == EventRetention::Routine);
    match routine_index {
        Some(index) => queue.remove(index),
        None => queue.pop_front(),
    }
}

/// Inserts an event without ever letting the queue exceed its reserved cap.
///
/// Callers reserve `cap` elements fallibly during session construction. At
/// capacity, this removes the oldest queued routine event and inserts the new
/// event when one exists. Otherwise it rejects an incoming routine event, or
/// removes the oldest durable event before inserting an incoming durable event.
/// The returned event is exactly the rejected incoming event or removed queued
/// event. Thus every insertion stays within the reservation and cannot trigger
/// growth. A zero cap rejects every event.
pub(crate) fn enqueue_event_bounded<T: Config>(
    queue: &mut VecDeque<FortressEvent<T>>,
    cap: usize,
    event: FortressEvent<T>,
) -> Option<FortressEvent<T>> {
    if cap == 0 {
        return Some(event);
    }
    if queue.len() >= cap {
        if let Some(routine_index) = queue
            .iter()
            .position(|queued| event_retention(queued.kind()) == EventRetention::Routine)
        {
            let dropped = queue.remove(routine_index);
            queue.push_back(event);
            return dropped;
        }
        if event_retention(event.kind()) == EventRetention::Routine {
            return Some(event);
        }
        let dropped = queue.pop_front();
        queue.push_back(event);
        return dropped;
    }
    queue.push_back(event);
    None
}

/// A zero-allocation opaque iterator that drains events from a session.
///
/// This type wraps the internal event queue drain, providing a stable public API
/// that doesn't expose `std::collections::vec_deque::Drain` directly. It implements
/// [`Iterator`], [`DoubleEndedIterator`], [`ExactSizeIterator`], and [`FusedIterator`].
///
/// Obtain an `EventDrain` by calling [`P2PSession::events()`],
/// [`SpectatorSession::events()`], [`ReplaySession::events()`],
/// [`SyncTestSession::events()`], or the [`Session::events()`] trait method.
///
/// # Examples
///
/// ```ignore
/// for event in session.events() {
///     match event {
///         FortressEvent::WaitRecommendation { skip_frames } => {
///             println!("Should skip {skip_frames} frames");
///         }
///         _ => { /* handle other events */ }
///     }
/// }
/// ```
///
/// [`P2PSession::events()`]: crate::P2PSession::events
/// [`ReplaySession::events()`]: crate::ReplaySession::events
/// [`SpectatorSession::events()`]: crate::SpectatorSession::events
/// [`SyncTestSession::events()`]: crate::SyncTestSession::events
/// [`Session::events()`]: crate::Session::events
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct EventDrain<'a, T: Config> {
    inner: EventDrainInner<'a, T>,
}

enum EventDrainInner<'a, T: Config> {
    Queue(Drain<'a, FortressEvent<T>>),
    #[allow(dead_code)]
    Empty,
}

impl<'a, T: Config> EventDrain<'a, T> {
    pub(crate) fn from_drain(drain: Drain<'a, FortressEvent<T>>) -> Self {
        Self {
            inner: EventDrainInner::Queue(drain),
        }
    }

    #[allow(dead_code)]
    pub(crate) fn empty() -> Self {
        Self {
            inner: EventDrainInner::Empty,
        }
    }
}

impl<T: Config> Iterator for EventDrain<'_, T> {
    type Item = FortressEvent<T>;

    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.inner {
            EventDrainInner::Queue(drain) => drain.next(),
            EventDrainInner::Empty => None,
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match &self.inner {
            EventDrainInner::Queue(drain) => drain.size_hint(),
            EventDrainInner::Empty => (0, Some(0)),
        }
    }
}

impl<T: Config> DoubleEndedIterator for EventDrain<'_, T> {
    fn next_back(&mut self) -> Option<Self::Item> {
        match &mut self.inner {
            EventDrainInner::Queue(drain) => drain.next_back(),
            EventDrainInner::Empty => None,
        }
    }
}

impl<T: Config> ExactSizeIterator for EventDrain<'_, T> {
    fn len(&self) -> usize {
        match &self.inner {
            EventDrainInner::Queue(drain) => drain.len(),
            EventDrainInner::Empty => 0,
        }
    }
}

impl<T: Config> FusedIterator for EventDrain<'_, T> {}

impl<T: Config> std::fmt::Debug for EventDrain<'_, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventDrain")
            .field("remaining", &self.len())
            .finish()
    }
}

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::iter_with_drain
)]
mod tests;
