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
        assert!(
            now(Some(&own)) > held,
            "inside the inner lease only the inner clock is cached"
        );
    }
    assert_eq!(now(Some(&own)), held, "the outer lease is restored");
    assert_eq!(own_reads.load(Ordering::Relaxed), 2);
    assert_eq!(other_reads.load(Ordering::Relaxed), 1);
    drop(_outer);
    let _ = now(Some(&own));
    assert_eq!(own_reads.load(Ordering::Relaxed), 3, "the lease closed");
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
