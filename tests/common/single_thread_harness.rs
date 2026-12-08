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
//! These binaries therefore set `harness = false` in `Cargo.toml`, expand
//! `single_thread_main!` with their one test function, and call
//! [`assert_single_threaded`] before every measured region. `main` speaks the
//! subset of the libtest command line that `cargo test` and `cargo nextest`
//! use: `--list` (with `--format terse` and `--ignored`), name filters with
//! `--exact` and `--skip`, and ignored flags such as `--nocapture` and
//! `--test-threads N`. It prints plain text only. A failing test panics on the
//! main thread, so the process exits with code 101, as libtest does.
//!
//! A `#[test]` function added to one of these binaries never runs: there is no
//! libtest. Add a new contract as its own binary instead.

// The libtest protocol is stdout: `cargo test` and `cargo nextest` read the
// `--list` lines and the result lines this harness prints.
#![allow(clippy::print_stdout, clippy::disallowed_macros)]

use std::sync::OnceLock;

/// Defines `main` for a binary whose only test is the function `$test`, so the
/// test's name is written once.
///
/// It also defines a `#[test]` that always fails. rustc compiles `#[test]`
/// items only for the libtest harness, so it never exists in a
/// `harness = false` build. If the `Cargo.toml` entry is lost, libtest would
/// find no other test and pass; this one fails it instead.
macro_rules! single_thread_main {
    ($test:ident) => {
        fn main() {
            $crate::single_thread_harness::run_single_test(stringify!($test), $test);
        }

        #[test]
        fn allocation_contract_requires_harness_false() {
            panic!(
                "{} must be built with `harness = false` in Cargo.toml, so it runs on the \
                 process's only thread (#823); see tests/common/single_thread_harness.rs",
                stringify!($test)
            );
        }
    };
}

/// libtest options whose value may follow as the next argument.
const OPTIONS_WITH_VALUE: [&str; 6] = [
    "--color",
    "--format",
    "--logfile",
    "--shuffle-seed",
    "--test-threads",
    "-Z",
];

/// The process's thread count when [`run_single_test`] started, where the
/// platform exposes it. Under an emulator such as `qemu-user` this includes
/// the emulator's own threads, which never allocate on the guest's heap.
static STARTING_THREADS: OnceLock<Option<usize>> = OnceLock::new();

fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("{count} {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// Runs `test` as the only test of this binary, on the main thread, after
/// interpreting the libtest command line in `std::env::args`.
pub fn run_single_test(name: &str, test: fn()) {
    STARTING_THREADS.get_or_init(process_thread_count);
    let args: Vec<String> = std::env::args().skip(1).collect();

    let mut flags = Vec::new();
    let mut filters = Vec::new();
    let mut skips = Vec::new();
    let mut format = None;
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            _ => (arg, None),
        };
        if flag == "--skip" {
            skips.extend(inline.or_else(|| iter.next()));
        } else if flag == "--format" {
            format = inline.or_else(|| iter.next());
        } else if OPTIONS_WITH_VALUE.contains(&flag) {
            if inline.is_none() {
                iter.next();
            }
        } else if flag.starts_with('-') {
            flags.push(flag);
        } else {
            filters.push(arg);
        }
    }
    let has = |wanted: &str| flags.contains(&wanted);

    if has("--help") || has("-h") {
        println!("Usage: {name} [FILTER...] [--exact] [--skip FILTER] [--list [--format terse]]");
        println!("A harness = false binary holding the single test `{name}` (#823).");
        return;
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
    let count = usize::from(selected);

    if has("--list") {
        if selected {
            println!("{name}: test");
        }
        if format != Some("terse") {
            if selected {
                println!();
            }
            println!("{}, 0 benchmarks", plural(count, "test"));
        }
        return;
    }

    println!();
    println!("running {}", plural(count, "test"));
    if selected {
        test();
        println!("test {name} ... ok");
    }
    println!();
    println!(
        "test result: ok. {count} passed; 0 failed; 0 ignored; 0 measured; {} filtered out",
        1 - count
    );
}

/// The number of threads in this process, where the platform exposes it.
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

/// Asserts that no other thread of this program can allocate inside the
/// measured region about to open (#823). Call it before every `Region::new`;
/// its own allocations are freed before it returns.
///
/// The test must run on the main thread, which it only does under
/// [`run_single_test`]: libtest runs a test on a thread named after the test
/// while its own main thread keeps allocating. Where the platform exposes the
/// thread count, it must also not have grown since start-up, so a fixture that
/// leaves a thread running fails here instead of flaking.
pub fn assert_single_threaded() {
    assert_eq!(
        std::thread::current().name(),
        Some("main"),
        "a stats_alloc contract must run on the main thread of its `harness = false` \
         binary: another thread's allocations would be counted inside measured regions (#823)"
    );
    if let (Some(Some(starting)), Some(now)) = (STARTING_THREADS.get(), process_thread_count()) {
        assert_eq!(
            now, *starting,
            "the process thread count grew from {starting} at start-up to {now}: a thread \
             left running could allocate inside measured regions (#823)"
        );
    }
}
