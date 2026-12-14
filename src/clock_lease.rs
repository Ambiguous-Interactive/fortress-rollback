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
    /// A session call is in progress and has not read a clock yet.
    Open,
    /// A session call read `clock` at `at`.
    Read { clock: *const (), at: Instant },
}

thread_local! {
    static LEASE: Cell<Lease> = const { Cell::new(Lease::Closed) };
}

/// Keeps the current thread's clock lease open while it lives.
///
/// Guards nest: only the outermost one closes the lease, so a nested entry
/// point (for example `advance_frame` polling the endpoints) shares its
/// caller's reading. The guard is `!Send`, because it must drop on the thread
/// whose lease it opened.
#[must_use = "the lease closes when the guard drops"]
pub(crate) struct ClockLease {
    outermost: bool,
    _not_send: PhantomData<*const ()>,
}

impl ClockLease {
    /// Opens the current thread's lease, or joins the one already open.
    pub(crate) fn open() -> Self {
        let outermost = LEASE.with(|lease| {
            let closed = matches!(lease.get(), Lease::Closed);
            if closed {
                lease.set(Lease::Open);
            }
            closed
        });
        Self {
            outermost,
            _not_send: PhantomData,
        }
    }
}

impl Drop for ClockLease {
    fn drop(&mut self) {
        if self.outermost {
            LEASE.with(|lease| lease.set(Lease::Closed));
        }
    }
}

/// The scope a network session's public entry point holds for its whole body:
/// the session's violation observer, if one is configured, and a clock lease.
#[must_use = "the scope ends when the guard drops"]
pub(crate) struct CallScope {
    _observer: Option<ScopedObserverGuard>,
    _clock: ClockLease,
}

impl CallScope {
    /// Installs `observer` (when present) and opens or joins the clock lease.
    pub(crate) fn open(observer: Option<ScopedObserverGuard>) -> Self {
        Self {
            _observer: observer,
            _clock: ClockLease::open(),
        }
    }
}

/// Identifies `clock` for the cache: the injected closure's allocation, or
/// null for the platform clock.
fn identity(clock: Option<&ClockFn>) -> *const () {
    clock.map_or(std::ptr::null(), |clock_fn| {
        std::sync::Arc::as_ptr(clock_fn).cast::<()>()
    })
}

/// Reads `clock` (the platform's monotonic clock when `None`).
fn read(clock: Option<&ClockFn>) -> Instant {
    match clock {
        Some(clock_fn) => clock_fn(),
        None => Instant::now(),
    }
}

/// Returns the current instant on `clock`, reusing the reading the current
/// session call already took when a lease is open.
pub(crate) fn now(clock: Option<&ClockFn>) -> Instant {
    let id = identity(clock);
    match LEASE.with(Cell::get) {
        Lease::Closed => read(clock),
        Lease::Read { clock: held, at } if std::ptr::eq(held, id) => at,
        Lease::Read { .. } => read(clock),
        Lease::Open => {
            // Read outside `LEASE.with`, so an injected clock that itself
            // touches the lease cannot observe a half-updated state.
            let at = read(clock);
            LEASE.with(|lease| {
                if matches!(lease.get(), Lease::Open) {
                    lease.set(Lease::Read { clock: id, at });
                }
            });
            at
        },
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::Arc;
    use web_time::Duration;

    /// A clock that advances one millisecond on every read, and counts reads.
    fn stepping_clock() -> (ClockFn, Arc<AtomicUsize>) {
        let base = Instant::now();
        let reads = Arc::new(AtomicUsize::new(0));
        let ticks = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&reads);
        let clock: ClockFn = Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
            base + Duration::from_millis(ticks.fetch_add(1, Ordering::Relaxed))
        });
        (clock, reads)
    }

    #[test]
    fn without_a_lease_every_read_goes_to_the_clock() {
        let (clock, reads) = stepping_clock();
        let first = now(Some(&clock));
        let second = now(Some(&clock));
        assert!(second > first);
        assert_eq!(reads.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn a_lease_reads_the_clock_once_and_closes_with_its_guard() {
        let (clock, reads) = stepping_clock();
        let leased = {
            let _lease = ClockLease::open();
            let first = now(Some(&clock));
            assert_eq!(now(Some(&clock)), first, "a call shares one reading");
            first
        };
        assert_eq!(reads.load(Ordering::Relaxed), 1);
        assert!(
            now(Some(&clock)) > leased,
            "no reading outlives the call that took it"
        );
        assert_eq!(reads.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn nested_leases_share_the_outer_reading() {
        let (clock, reads) = stepping_clock();
        let _outer = ClockLease::open();
        let outer = now(Some(&clock));
        {
            let _inner = ClockLease::open();
            assert_eq!(now(Some(&clock)), outer);
        }
        assert_eq!(
            now(Some(&clock)),
            outer,
            "dropping an inner guard keeps the outer lease open"
        );
        assert_eq!(reads.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn another_clock_bypasses_the_cached_reading() {
        let (own, own_reads) = stepping_clock();
        let (other, other_reads) = stepping_clock();
        let _lease = ClockLease::open();
        let held = now(Some(&own));
        let _ = now(Some(&other));
        let _ = now(Some(&other));
        assert_eq!(other_reads.load(Ordering::Relaxed), 2);
        assert_eq!(now(Some(&own)), held);
        assert_eq!(own_reads.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_lease_is_per_thread() {
        let (clock, reads) = stepping_clock();
        let _lease = ClockLease::open();
        let _ = now(Some(&clock));
        let remote = Arc::clone(&clock);
        std::thread::spawn(move || {
            let _ = now(Some(&remote));
            let _ = now(Some(&remote));
        })
        .join()
        .expect("join the reader thread");
        assert_eq!(
            reads.load(Ordering::Relaxed),
            3,
            "another thread has no lease open, so it reads every time"
        );
    }
}
