//! Feel scorecard (#1246): what a player notices, measured over realistic play.
//!
//! The cost sweep in [`super::baseline_sweep`] changes every input on every
//! frame and runs one seed. Here each player holds an input for a random time,
//! as a person does, and every row pools several seeds. Virtual time makes each
//! row reproduce exactly.
//!
//! - [`feel_pr_gate`] checks a few rows against `baselines/feel-v1.json`.
//! - [`feel_scorecard_full`] prints the table in `docs/tuning.md`. It runs
//!   nightly.
//! - [`a_crash_never_stops_the_others`] crashes one player in every row with three or more.
//! - [`an_outage_near_the_timeout_never_stops_the_others`] cuts one player off for about as long as
//!   the disconnect timeout, or for a shorter time while another one has crashed.
#![allow(clippy::cast_precision_loss)] // test: totals far below 2^53

use super::baseline_sweep::{depth_percentile, CellParams};
use super::harness::oracle::OracleFailure;
use super::harness::schedule::{AppModel, DropPolicy, Schedule, ScheduleEvent};
use super::harness::{run_with_input, FreezeLog, InputHold, RunOptions, SimInput};
use crate::common::stubs::StubInput;
use fortress_rollback::RollbackDepthHistogram;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// 3 to 24 steps, 48 to 384 ms: about 4.6 input changes a second per player.
const HOLD: InputHold = InputHold {
    min_steps: 3,
    max_steps: 24,
};
const STEPS: u32 = 1_000;
const JITTER_MS: u64 = 20;
const FULL_SEEDS: u64 = 10;
const GATE_SEEDS: u64 = 4;

/// One table row before it is measured.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct FeelRow {
    n_players: usize,
    rtt_ms: u64,
    loss_pct: f64,
    /// `false`: the worst case, a new input on every frame.
    held_inputs: bool,
    /// Seeds `1..=seeds` are pooled.
    seeds: u64,
}

/// What the players of one row see. Rates are per player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Feel {
    row: FeelRow,
    /// Refused updates after the first second: the game stands still for one frame.
    stalls_per_min: f64,
    /// Frames the game skipped because the session asked it to wait for the
    /// others.
    waits_per_min: f64,
    /// Longest freeze of any player in any seed, after the first second.
    longest_freeze_ms: u64,
    /// The same for a freeze that begins in a player's first second.
    start_freeze_ms: u64,
    /// Rollbacks, each of which can show as a visible correction.
    corrections_per_min: f64,
    correction_depth_p50: u32,
    correction_depth_p99: u32,
    /// Extra simulation work.
    resimulated_frames_per_sec: f64,
    /// Encoded payload, without IP and UDP headers.
    kib_sent_per_sec: f64,
    /// From the input to its effect on the player's own screen, when nothing
    /// stalls: the configured input delay.
    input_latency_ms: u64,
}

/// Totals of one or more runs of a row.
#[derive(Clone, Default)]
struct Totals {
    stalls: u64,
    waits: u64,
    longest_freeze: u64,
    start_freeze: u64,
    rollbacks: u64,
    depths: [u64; RollbackDepthHistogram::BUCKETS],
    resimulated: u64,
    bytes: u64,
}

impl FeelRow {
    fn schedule(self, seed: u64) -> Schedule {
        let mut schedule = CellParams {
            label: "feel",
            n_players: self.n_players,
            loss_pct: self.loss_pct,
            rtt_ms: self.rtt_ms,
            jitter_ms: JITTER_MS,
            input_width_bytes: StubInput::WIDTH_BYTES,
            steps: STEPS,
            seed,
        }
        .schedule();
        // The user guide tells the game to wait when the session asks for it.
        schedule.config.app_model = AppModel::Obey;
        schedule
    }

    fn options(self) -> RunOptions {
        RunOptions {
            input_hold: self.held_inputs.then_some(HOLD),
            ..RunOptions::default()
        }
    }
}

fn run_seed(row: FeelRow, seed: u64) -> Totals {
    let schedule = row.schedule(seed);
    let report = run_with_input::<StubInput>(&schedule, &row.options());
    // Only a correct run is worth measuring.
    report.expect_pass(&schedule);
    let longest = |of: fn(&FreezeLog) -> u64| report.freezes.iter().map(of).max().unwrap_or(0);
    let mut totals = Totals {
        waits: report.wait_frames_obeyed.iter().sum(),
        stalls: report.freezes.iter().map(|log| log.play.stalls).sum(),
        longest_freeze: longest(|log| log.play.longest),
        start_freeze: longest(|log| log.start.longest),
        bytes: report.peer_wire.iter().map(|wire| wire.bytes_sent).sum(),
        ..Totals::default()
    };
    for metrics in &report.metrics {
        totals.rollbacks += metrics.rollback_count;
        totals.resimulated += metrics.resimulated_frames;
        for (slot, bucket) in totals.depths.iter_mut().enumerate() {
            *bucket += metrics.rollback_depth_histogram.bucket(slot);
        }
    }
    totals
}

/// Measures every row, spread over the CPUs. The result does not depend on the
/// order: each run is a pure function of its row and seed.
fn measure(rows: &[FeelRow]) -> Vec<Feel> {
    let jobs: Vec<(usize, u64)> = rows
        .iter()
        .enumerate()
        .flat_map(|(index, row)| (1..=row.seeds).map(move |seed| (index, seed)))
        .collect();
    let next = AtomicUsize::new(0);
    let pooled = Mutex::new(vec![Totals::default(); rows.len()]);
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(&(index, seed)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let run = run_seed(rows[index], seed);
                    let mut pooled = pooled.lock().unwrap();
                    let sum = &mut pooled[index];
                    sum.stalls += run.stalls;
                    sum.waits += run.waits;
                    sum.longest_freeze = sum.longest_freeze.max(run.longest_freeze);
                    sum.start_freeze = sum.start_freeze.max(run.start_freeze);
                    sum.rollbacks += run.rollbacks;
                    sum.resimulated += run.resimulated;
                    sum.bytes += run.bytes;
                    for (total, count) in sum.depths.iter_mut().zip(run.depths) {
                        *total += count;
                    }
                }
            });
        }
    });
    let pooled = pooled.into_inner().unwrap();
    rows.iter()
        .zip(&pooled)
        .map(|(row, totals)| feel(*row, totals))
        .collect()
}

fn feel(row: FeelRow, totals: &Totals) -> Feel {
    let config = row.schedule(1).config;
    let step_ms = config.step_dt_ms;
    let player_secs =
        (u64::from(STEPS) * step_ms * row.seeds) as f64 / 1_000.0 * row.n_players as f64;
    let per_sec = |total: u64| total as f64 / player_secs;
    Feel {
        row,
        stalls_per_min: per_sec(totals.stalls) * 60.0,
        waits_per_min: per_sec(totals.waits) * 60.0,
        longest_freeze_ms: totals.longest_freeze * step_ms,
        start_freeze_ms: totals.start_freeze * step_ms,
        corrections_per_min: per_sec(totals.rollbacks) * 60.0,
        correction_depth_p50: depth_percentile(&totals.depths, 0.50),
        correction_depth_p99: depth_percentile(&totals.depths, 0.99),
        resimulated_frames_per_sec: per_sec(totals.resimulated),
        kib_sent_per_sec: per_sec(totals.bytes) / 1_024.0,
        input_latency_ms: config.input_delay as u64 * step_ms,
    }
}

fn full_rows() -> Vec<FeelRow> {
    let mut rows = Vec::new();
    for held_inputs in [true, false] {
        for n_players in [2, 3, 4, 8] {
            for rtt_ms in [50, 100, 150] {
                for loss_pct in [0.0, 1.0, 5.0] {
                    rows.push(FeelRow {
                        n_players,
                        rtt_ms,
                        loss_pct,
                        held_inputs,
                        seeds: FULL_SEEDS,
                    });
                }
            }
        }
    }
    rows
}

fn baseline_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/simulation/baselines/feel-v1.json")
}

/// What got worse than `base`, one line each. Runs are exact, so the margin only spares a
/// re-bless for changes that nobody can feel.
fn regressions(current: &Feel, base: &Feel) -> Vec<String> {
    let columns = [
        (
            "stalls/min",
            current.stalls_per_min,
            base.stalls_per_min,
            2.0,
        ),
        ("waits/min", current.waits_per_min, base.waits_per_min, 2.0),
        (
            "longest freeze (ms)",
            current.longest_freeze_ms as f64,
            base.longest_freeze_ms as f64,
            16.0,
        ),
        (
            "start freeze (ms)",
            current.start_freeze_ms as f64,
            base.start_freeze_ms as f64,
            16.0,
        ),
        (
            "corrections/min",
            current.corrections_per_min,
            base.corrections_per_min,
            2.0,
        ),
        (
            "correction depth p50",
            f64::from(current.correction_depth_p50),
            f64::from(base.correction_depth_p50),
            0.0,
        ),
        (
            "correction depth p99",
            f64::from(current.correction_depth_p99),
            f64::from(base.correction_depth_p99),
            0.0,
        ),
        (
            "re-simulated frames/s",
            current.resimulated_frames_per_sec,
            base.resimulated_frames_per_sec,
            0.5,
        ),
        (
            "KiB/s",
            current.kib_sent_per_sec,
            base.kib_sent_per_sec,
            0.1,
        ),
        (
            "input latency (ms)",
            current.input_latency_ms as f64,
            base.input_latency_ms as f64,
            0.0,
        ),
    ];
    columns
        .into_iter()
        .filter(|(_, now, before, margin)| *now > before.mul_add(1.05, *margin))
        .map(|(name, now, before, _)| format!("{:?}: {name} {before:.1} -> {now:.1}", base.row))
        .collect()
}

/// The approved targets of `docs/tuning.md` that `feel` misses, one line each. The start freeze
/// is not checked: matches still start unevenly (#1252).
fn missed_targets(feel: &Feel) -> Vec<String> {
    let mut targets = vec![
        ("stalls/min", feel.stalls_per_min, 5.0),
        ("longest freeze (ms)", feel.longest_freeze_ms as f64, 50.0),
        (
            "correction depth p99",
            f64::from(feel.correction_depth_p99),
            8.0,
        ),
        ("input latency (ms)", feel.input_latency_ms as f64, 16.0),
    ];
    if feel.row.n_players <= 4 {
        targets.push((
            "re-simulated frames/s",
            feel.resimulated_frames_per_sec,
            60.0,
        ));
    }
    targets
        .into_iter()
        .filter(|(_, now, target)| now > target)
        .map(|(name, now, target)| format!("{:?}: {name} {now:.1}, target {target:.1}", feel.row))
        .collect()
}

/// The rows the PR gate checks: the common 100 ms case for each small lobby, and the 4-player
/// 50 ms case.
fn gate_rows() -> Vec<FeelRow> {
    [(2, 100), (3, 100), (4, 100), (4, 50)]
        .into_iter()
        .map(|(n_players, rtt_ms)| FeelRow {
            n_players,
            rtt_ms,
            loss_pct: 1.0,
            held_inputs: true,
            seeds: GATE_SEEDS,
        })
        .collect()
}

/// Three or more players do not stall on an ordinary connection (#1244).
#[test]
fn gate_rows_reach_the_feel_targets() {
    let missed: Vec<_> = measure(&gate_rows())
        .iter()
        .flat_map(missed_targets)
        .collect();
    assert!(missed.is_empty(), "missed targets:\n{}", missed.join("\n"));
}

/// Fails when a gate row feels worse than its baseline. Some changes trade one column for
/// another; bless those with `FORTRESS_FEEL_BLESS=1` and explain the trade in the PR.
#[test]
fn feel_pr_gate() {
    let current = measure(&gate_rows());
    if std::env::var_os("FORTRESS_FEEL_BLESS").is_some() {
        let json = serde_json::to_string_pretty(&current).expect("scorecard serializes");
        std::fs::write(baseline_path(), format!("{json}\n")).expect("write baseline");
        return;
    }
    let raw = std::fs::read_to_string(baseline_path()).expect("read feel-v1.json");
    let baseline: Vec<Feel> = serde_json::from_str(&raw).expect("baseline parses");
    let rows = |feels: &[Feel]| feels.iter().map(|feel| feel.row).collect::<Vec<_>>();
    assert_eq!(rows(&current), rows(&baseline), "the gate rows changed");
    let worse: Vec<_> = current
        .iter()
        .zip(&baseline)
        .flat_map(|(now, base)| regressions(now, base))
        .collect();
    assert!(
        worse.is_empty(),
        "a row feels worse. If the trade is intended, refresh with `FORTRESS_FEEL_BLESS=1 cargo \
         test --test simulation feel_pr_gate`:\n{}",
        worse.join("\n")
    );
}

/// The gate can fail: it reports each column that got worse, and nothing else.
#[test]
fn a_worse_column_is_a_regression_and_a_better_one_is_not() {
    let row = gate_rows()[0];
    let base = Feel {
        row,
        stalls_per_min: 100.0,
        waits_per_min: 10.0,
        longest_freeze_ms: 160,
        start_freeze_ms: 320,
        corrections_per_min: 200.0,
        correction_depth_p50: 3,
        correction_depth_p99: 6,
        resimulated_frames_per_sec: 15.0,
        kib_sent_per_sec: 4.0,
        input_latency_ms: 16,
    };
    assert_eq!(regressions(&base, &base), Vec::<String>::new());
    let worse = Feel {
        row,
        stalls_per_min: 108.0,
        waits_per_min: 13.0,
        longest_freeze_ms: 192,
        start_freeze_ms: 368,
        corrections_per_min: 213.0,
        correction_depth_p50: 4,
        correction_depth_p99: 7,
        resimulated_frames_per_sec: 16.5,
        kib_sent_per_sec: 4.4,
        input_latency_ms: 32,
    };
    assert_eq!(regressions(&worse, &base).len(), 10);
    assert_eq!(missed_targets(&worse).len(), 3);
    assert_eq!(regressions(&base, &worse), Vec::<String>::new());
}

/// Held inputs really are held: far fewer corrections than with a new input on every frame.
#[test]
fn held_inputs_need_fewer_corrections_than_changing_ones() {
    let held = FeelRow {
        seeds: 1,
        ..gate_rows()[0]
    };
    let changing = FeelRow {
        held_inputs: false,
        ..held
    };
    let feels = measure(&[held, changing]);
    assert!(
        feels[0].corrections_per_min * 4.0 < feels[1].corrections_per_min,
        "{feels:?}"
    );
    assert!(feels[0].corrections_per_min > 60.0, "{feels:?}");
}

/// The scorecard: every row, as the Markdown table in `docs/tuning.md`.
#[test]
#[ignore = "full table; run nightly or offline"]
#[allow(clippy::print_stdout, clippy::disallowed_macros)]
fn feel_scorecard_full() {
    let table = measure(&full_rows());
    println!(
        "| Inputs | Players | RTT | Loss | Stalls/min | Waits/min | Longest freeze | Start freeze | Corrections/min \
         | Depth p50 / p99 | Re-simulated frames/s | KiB/s |"
    );
    println!(
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    );
    for feel in &table {
        println!(
            "| {} | {} | {} ms | {}% | {:.1} | {:.1} | {} ms | {} ms | {:.0} | {} / {} | {:.1} | {:.1} |",
            if feel.row.held_inputs {
                "held"
            } else {
                "every frame"
            },
            feel.row.n_players,
            feel.row.rtt_ms,
            feel.row.loss_pct,
            feel.stalls_per_min,
            feel.waits_per_min,
            feel.longest_freeze_ms,
            feel.start_freeze_ms,
            feel.corrections_per_min,
            feel.correction_depth_p50,
            feel.correction_depth_p99,
            feel.resimulated_frames_per_sec,
            feel.kib_sent_per_sec,
        );
    }
}

/// One player crashes, at one of two moments, in every row with three or more players. The others
/// must play on and stay equal.
#[test]
#[ignore = "1,080 runs; run nightly or offline"]
#[allow(clippy::print_stdout, clippy::disallowed_macros)]
fn a_crash_never_stops_the_others() {
    let jobs: Vec<(FeelRow, u64, u32)> = full_rows()
        .into_iter()
        .filter(|row| row.n_players > 2)
        .flat_map(|row| {
            (1..=row.seeds).flat_map(move |seed| [300, 415].map(|step| (row, seed, step)))
        })
        .collect();
    let next = AtomicUsize::new(0);
    let deepest = Mutex::new(BTreeMap::<u32, u32>::new());
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(&(row, seed, step)) = jobs.get(next.fetch_add(1, Ordering::Relaxed))
                {
                    let depth = crash_run(row, seed, step + 3 * seed as u32);
                    *deepest.lock().unwrap().entry(depth).or_default() += 1;
                }
            });
        }
    });
    println!(
        "{} crash runs; deepest correction of each: {:?}",
        jobs.len(),
        deepest.into_inner().unwrap()
    );
}

/// The survivors' deepest correction when the last player crashes at `step`.
fn crash_run(row: FeelRow, seed: u64, step: u32) -> u32 {
    let mut schedule = row.schedule(seed);
    schedule.config.disconnect_behavior = DropPolicy::ContinueWithout;
    let crashed = row.n_players - 1;
    schedule
        .events
        .push((step, ScheduleEvent::PeerKill { peer: crashed }));
    schedule.events.sort_by_key(|(step, _)| *step);
    let report = run_with_input::<StubInput>(&schedule, &row.options());
    report.expect_pass(&schedule);
    let slowest = report.final_confirmed[..crashed].iter().min().unwrap();
    // The 2 s timeout is 125 steps.
    assert!(
        *slowest > step as i32 + 150,
        "{row:?}, seed {seed}: the others stopped at {slowest}, crash at {step}"
    );
    report.metrics[..crashed]
        .iter()
        .map(|metrics| metrics.max_rollback_depth)
        .max()
        .unwrap()
}

/// Players without the network at the wrong moment must not end the match for the others (#1255).
#[derive(Clone, Copy, Debug)]
enum Trouble {
    /// The last player is cut off for this many steps. The timeout is 62 steps, so some links time
    /// out and others do not. The player may be removed or stay.
    Outage(u32),
    /// The last player crashes, and player 0 is cut off for 40 steps while the others wait for the
    /// timeout.
    CrashAndShortOutage,
}

#[test]
fn an_outage_near_the_timeout_never_stops_the_others() {
    let mut jobs = Vec::new();
    for n_players in [3, 4] {
        for (rtt_ms, loss_pct) in [(50, 0.0), (100, 1.0), (150, 5.0)] {
            let row = FeelRow {
                n_players,
                rtt_ms,
                loss_pct,
                held_inputs: true,
                seeds: 7,
            };
            for steps in [58, 62] {
                jobs.extend([1, 10, 12, 15].map(|seed| (row, seed, Trouble::Outage(steps))));
            }
            jobs.extend([1, 3, 9].map(|seed| (row, seed, Trouble::CrashAndShortOutage)));
        }
    }
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(&(row, seed, trouble)) =
                    jobs.get(next.fetch_add(1, Ordering::Relaxed))
                {
                    trouble_run(row, seed, trouble);
                }
            });
        }
    });
}

fn trouble_run(row: FeelRow, seed: u64, trouble: Trouble) {
    let mut schedule = row.schedule(seed);
    schedule.config.disconnect_behavior = DropPolicy::ContinueWithout;
    schedule.config.steps = 700;
    let last = row.n_players - 1;
    let begin = 300 + 7 * seed as u32;
    let (cut_off, from_step, steps) = match trouble {
        Trouble::Outage(steps) => (last, begin, steps),
        Trouble::CrashAndShortOutage => {
            schedule
                .events
                .push((begin, ScheduleEvent::PeerKill { peer: last }));
            (0, begin + 27, 40)
        },
    };
    for (step, blocked) in [(from_step, true), (from_step + steps, false)] {
        for other in (0..row.n_players).filter(|&other| other != cut_off) {
            for (from, to) in [(cut_off, other), (other, cut_off)] {
                schedule
                    .events
                    .push((step, ScheduleEvent::Block { from, to, blocked }));
            }
        }
    }
    schedule.events.sort_by_key(|(step, _)| *step);
    let mut options = row.options();
    options.disconnect_timeout = Some(web_time::Duration::from_secs(1));
    options.probe_confirmed_at = Some(schedule.config.steps - 80);
    let report = run_with_input::<StubInput>(&schedule, &options);
    let context = format!("{row:?}, seed {seed}, {trouble:?}");
    assert_eq!(report.probe_confirmed.len(), row.n_players, "{context}");
    for (before, after) in report.probe_confirmed[..last]
        .iter()
        .zip(&report.final_confirmed)
    {
        assert!(*after > before + 30, "{context}: {before} to {after}");
    }
    for order in &report.peer_dropped_order_by_peer[..last] {
        assert!(
            order.iter().all(|slot| usize::from(*slot) == last),
            "{context}: removed {order:?}"
        );
    }
    for failure in &report.verdict.failures {
        // The last player may halt. The others must still be running at the end.
        if let OracleFailure::EndProgress { peer, .. } | OracleFailure::SessionError { peer, .. } =
            failure
        {
            assert_eq!(*peer, last, "{context}: {failure:?}");
        }
        // The removed player may have confirmed last inputs of its own that nobody else received.
        if let OracleFailure::ConfirmedInputDivergence {
            peer, first_author, ..
        }
        | OracleFailure::StateDivergence {
            peer, first_author, ..
        } = failure
        {
            assert!(
                *peer == last || *first_author == last,
                "{context}: {failure:?}"
            );
        }
    }
}
