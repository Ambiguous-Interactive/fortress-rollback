//! A minimal test harness that runs one test on the process's only thread.
//!
//! The `stats_alloc` contract binaries measure the process-global allocator.
//! Under the default libtest harness the test runs on a spawned thread, and
//! libtest's main thread allocates its own bookkeeping right after the spawn.
//! When that main thread is scheduled late, its allocations land inside an
//! early measured region (#823, #826). A probe that only slept inside a region
//! caught the same 4-allocation, 900-byte burst in 17 of 300 libtest runs and
//! in none of 300 runs of a `harness = false` binary.
//!
//! These binaries therefore set `harness = false` in `Cargo.toml` and call
//! [`run_single_test`] from `main`. It speaks the subset of the libtest command
//! line that `cargo test` and `cargo nextest` use: `--list` (with
//! `--format terse` and `--ignored`), name filters with `--exact` and
//! `--skip`, and ignored flags such as `--nocapture`. A failing test panics on
//! the main thread, so the process exits with code 101, as libtest does.

// The libtest protocol is stdout: `cargo test` and `cargo nextest` read the
// `--list` lines and the result lines this harness prints.
#![allow(clippy::print_stdout, clippy::disallowed_macros)]

/// libtest options that take a value, so that value is not read as a filter.
const OPTIONS_WITH_VALUE: [&str; 7] = [
    "--color",
    "--format",
    "--logfile",
    "--shuffle-seed",
    "--skip",
    "--test-threads",
    "-Z",
];

use std::sync::OnceLock;

/// The process's thread count when [`run_single_test`] started, where the
/// platform exposes it. Under an emulator such as `qemu-user` this includes
/// the emulator's own threads, which never allocate on the guest's heap.
static STARTING_THREADS: OnceLock<Option<usize>> = OnceLock::new();

/// Runs `test` as the only test of this binary, on the main thread, after
/// interpreting the libtest command line in `std::env::args`.
pub fn run_single_test(name: &str, test: fn()) {
    STARTING_THREADS.get_or_init(process_thread_count);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|arg| arg == flag);

    let mut filters = Vec::new();
    let mut skips = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--skip" {
            if let Some(value) = iter.next() {
                skips.push(value.as_str());
            }
        } else if OPTIONS_WITH_VALUE.contains(&arg.as_str()) {
            iter.next();
        } else if !arg.starts_with('-') {
            filters.push(arg.as_str());
        }
    }
    let exact = has("--exact");
    let matches = |pattern: &str| {
        if exact {
            name == pattern
        } else {
            name.contains(pattern)
        }
    };
    // This binary has no ignored tests, so `--ignored` selects nothing.
    let selected = !has("--ignored")
        && (filters.is_empty() || filters.iter().any(|filter| matches(filter)))
        && !skips.iter().any(|skip| matches(skip));

    if has("--list") {
        if selected {
            println!("{name}: test");
        }
        if !has("--format") {
            println!();
            println!("{} tests, 0 benchmarks", usize::from(selected));
        }
        return;
    }
    if !selected {
        println!();
        println!("running 0 tests");
        println!();
        println!("test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out");
        return;
    }

    println!();
    println!("running 1 test");
    test();
    println!("test {name} ... ok");
    println!();
    println!("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out");
}

/// The number of threads in this process, where the platform exposes it.
///
/// Measured regions are only free of foreign allocations when this is 1.
pub fn process_thread_count() -> Option<usize> {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_dir("/proc/self/task")
            .ok()
            .map(Iterator::count)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Asserts that no other thread of this program can allocate inside a
/// measured region (#823). Call it before the first measurement.
///
/// The test must run on the main thread, which it only does under
/// [`run_single_test`]: libtest runs a test on a thread named after the test
/// while its own main thread keeps allocating. Where the platform exposes the
/// thread count, it must also not have grown since start-up, so a fixture that
/// leaves a thread running fails here instead of flaking.
pub fn assert_single_threaded(name: &str) {
    assert_eq!(
        std::thread::current().name(),
        Some("main"),
        "{name} must run on the main thread of its `harness = false` binary: \
         another thread's allocations would be counted inside measured regions (#823)"
    );
    if let (Some(Some(starting)), Some(now)) = (STARTING_THREADS.get(), process_thread_count()) {
        assert_eq!(
            now, *starting,
            "{name} started with {starting} threads and now has {now}: a thread \
             left running could allocate inside measured regions (#823)"
        );
    }
}
