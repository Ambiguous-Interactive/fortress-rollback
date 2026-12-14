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
            let _lease = ClockLease::open(Some(&clock));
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
        let _outer = ClockLease::open(Some(&clock));
        let outer = now(Some(&clock));
        {
            let _inner = ClockLease::open(Some(&clock));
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
        let _lease = ClockLease::open(Some(&own));
        let held = now(Some(&own));
        let _ = now(Some(&other));
        let _ = now(Some(&other));
        assert_eq!(other_reads.load(Ordering::Relaxed), 2);
        assert_eq!(now(Some(&own)), held);
        assert_eq!(own_reads.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_nested_lease_for_another_clock_restores_the_outer_one() {
        let (own, own_reads) = stepping_clock();
        let (other, other_reads) = stepping_clock();
        let _outer = ClockLease::open(Some(&own));
        let held = now(Some(&own));
        {
            let _inner = ClockLease::open(Some(&other));
            let inner = now(Some(&other));
            assert_eq!(
                now(Some(&other)),
                inner,
                "the inner call shares its reading"
            );
            assert_eq!(
                now(Some(&own)),
                held,
                "the outer clock's reading survives the inner lease"
            );
        }
        assert_eq!(now(Some(&own)), held, "the outer lease is restored");
        assert_eq!(own_reads.load(Ordering::Relaxed), 1);
        assert_eq!(other_reads.load(Ordering::Relaxed), 1);
        drop(_outer);
        let _ = now(Some(&own));
        assert_eq!(own_reads.load(Ordering::Relaxed), 2, "the lease closed");
    }

    #[test]
    fn a_panic_inside_a_lease_closes_it() {
        let (clock, reads) = stepping_clock();
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _lease = ClockLease::open(Some(&clock));
            let _ = now(Some(&clock));
            panic!("unwind through the lease");
        }));
        assert!(unwound.is_err());
        let _ = now(Some(&clock));
        let _ = now(Some(&clock));
        assert_eq!(reads.load(Ordering::Relaxed), 3, "no lease is left open");
    }

    #[test]
    fn a_call_scope_opens_the_lease() {
        let (clock, reads) = stepping_clock();
        {
            let _scope = CallScope::open(None, Some(&clock));
            let held = now(Some(&clock));
            assert_eq!(now(Some(&clock)), held);
        }
        assert_eq!(reads.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_lease_is_per_thread() {
        let (clock, reads) = stepping_clock();
        let _lease = ClockLease::open(Some(&clock));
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
