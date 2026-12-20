//! One protocol-clock reading shared by everything a session call does (#1036).
//!
//! A session entry point (adding input, advancing a frame, polling) opens a
//! [`ClockLease`](crate::clock_lease::ClockLease). The first protocol-clock read inside it is cached on the
//! thread, and every later read of the same clock in that call returns the
//! cached instant. A call therefore reads the clock once however many remote
//! endpoints, messages and sends it handles, instead of about ten times per
//! remote endpoint.
//!
//! The lease closes when the outermost guard drops, so no instant outlives the
//! call that read it: time loses precision only within a single call, which
//! never blocks. A read of a different clock (another session with its own
//! injected clock, driven from inside this call) bypasses the cache.

use crate::sessions::config::ClockFn;
use crate::telemetry::ScopedObserverGuard;
use std::cell::Cell;
use std::marker::PhantomData;
use web_time::Instant;

/// The current thread's lease state.
#[derive(Clone, Copy)]
enum Lease {
    /// No session call is in progress: every read goes to the clock.
    Closed,
    /// A session call on `clock` is in progress and has not read it yet.
    Open { clock: *const () },
    /// A session call on `clock` read it at `at`.
    Read { clock: *const (), at: Instant },
}

thread_local! {
    static LEASE: Cell<Lease> = const { Cell::new(Lease::Closed) };
}

/// Keeps the current thread's clock lease open for one clock while it lives.
///
/// A guard for the clock the open lease already covers joins it, so a nested
/// entry point (for example `advance_frame` polling the endpoints) shares its
/// caller's reading. A guard for any other clock (another session with its
/// own injected clock, driven from a callback inside this call) opens its own
/// lease and restores the outer one when it drops. The guard is `!Send`,
/// because it must drop on the thread whose lease it changed.
#[must_use = "the lease closes when the guard drops"]
pub(crate) struct ClockLease {
    /// The state to restore on drop, or `None` when this guard joined.
    restore: Option<Lease>,
    _not_send: PhantomData<*const ()>,
}

impl ClockLease {
    /// Opens the current thread's lease for `clock`, or joins the one already
    /// open for it.
    #[inline]
    pub(crate) fn open(clock: Option<&ClockFn>) -> Self {
        let id = identity(clock);
        let restore = LEASE.with(|lease| {
            let current = lease.get();
            match current {
                Lease::Open { clock: held } | Lease::Read { clock: held, .. }
                    if std::ptr::eq(held, id) =>
                {
                    None
                },
                Lease::Closed | Lease::Open { .. } | Lease::Read { .. } => {
                    lease.set(Lease::Open { clock: id });
                    Some(current)
                },
            }
        });
        Self {
            restore,
            _not_send: PhantomData,
        }
    }
}

impl Drop for ClockLease {
    #[inline]
    fn drop(&mut self) {
        if let Some(previous) = self.restore {
            LEASE.with(|lease| lease.set(previous));
        }
    }
}

/// The scope a network session's public entry point holds for its whole body:
/// the session's violation observer, if one is configured, and a clock lease
/// for the session's protocol clock.
#[must_use = "the scope ends when the guard drops"]
pub(crate) struct CallScope {
    _observer: Option<ScopedObserverGuard>,
    _clock: ClockLease,
}

impl CallScope {
    /// Installs `observer` (when present) and opens or joins the lease for
    /// `clock`.
    #[inline]
    pub(crate) fn open(observer: Option<ScopedObserverGuard>, clock: Option<&ClockFn>) -> Self {
        Self {
            _observer: observer,
            _clock: ClockLease::open(clock),
        }
    }
}

/// Identifies `clock` for the cache: the injected closure's allocation, or
/// null for the platform clock.
#[inline]
fn identity(clock: Option<&ClockFn>) -> *const () {
    clock.map_or(std::ptr::null(), |clock_fn| {
        std::sync::Arc::as_ptr(clock_fn).cast::<()>()
    })
}

/// Reads `clock` (the platform's monotonic clock when `None`).
#[inline]
fn read(clock: Option<&ClockFn>) -> Instant {
    match clock {
        Some(clock_fn) => clock_fn(),
        None => Instant::now(),
    }
}

/// Returns the current instant on `clock`, reusing the reading the current
/// session call already took when a lease is open for that clock.
#[inline]
pub(crate) fn now(clock: Option<&ClockFn>) -> Instant {
    let id = identity(clock);
    match LEASE.with(Cell::get) {
        Lease::Read { clock: held, at } if std::ptr::eq(held, id) => at,
        Lease::Open { clock: held } if std::ptr::eq(held, id) => {
            // Read outside `LEASE.with`, so an injected clock that itself
            // touches the lease cannot observe a half-updated state.
            let at = read(clock);
            LEASE.with(|lease| {
                if matches!(lease.get(), Lease::Open { clock: held } if std::ptr::eq(held, id)) {
                    lease.set(Lease::Read { clock: id, at });
                }
            });
            at
        },
        Lease::Closed | Lease::Open { .. } | Lease::Read { .. } => read(clock),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests;
