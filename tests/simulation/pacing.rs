//! How a game keeps level with the others: `paced_frame_time` against `WaitRecommendation` (#1247).
//!
//! The players have different clocks, unequal delays, or a player that hangs for a moment.
//! [`pacing_table`] prints the table in `docs/tuning.md`.

use super::baseline_sweep::CellParams;
use super::harness::schedule::{AppModel, FrameModel, Schedule, ScheduleEvent};
use super::harness::{run_with_input, InputHold, RunOptions, SimInput};
use crate::common::stubs::StubInput;
use std::time::Duration;

/// One minute.
const STEPS: u32 = 3750;
const SEEDS: u64 = 6;

#[derive(Clone, Copy, Debug)]
struct Case {
    name: &'static str,
    /// How much slower each player's clock runs than the fastest one, in parts per million. The
    /// length is the number of players.
    slower_ppm: &'static [i32],
    /// One-way delay in ms from a player to a later one, and back.
    delay: (u64, u64),
    /// The delays go round a ring of three instead.
    ring: bool,
    /// One-way delay in ms of the last player's links, if it differs.
    last_player_delay: Option<u64>,
    /// Every 10 s, one player in turn hangs for this many steps.
    hang: u32,
}

const EVEN: Case = Case {
    name: "2 players, equal clocks",
    slower_ppm: &[0, 0],
    delay: (30, 30),
    ring: false,
    last_player_delay: None,
    hang: 0,
};

const CASES: [Case; 13] = [
    EVEN,
    Case {
        name: "2 players, 60 and 59.94 Hz",
        slower_ppm: &[0, -1000],
        ..EVEN
    },
    Case {
        name: "2 players, 60 and 59.7 Hz",
        slower_ppm: &[0, -5000],
        ..EVEN
    },
    Case {
        name: "2 players, 60 and 59 Hz",
        slower_ppm: &[0, -17_000],
        ..EVEN
    },
    Case {
        name: "2 players, 10 ms there and 90 ms back",
        delay: (10, 90),
        ..EVEN
    },
    Case {
        name: "2 players, a 0.1 s hang every 10 s",
        hang: 6,
        ..EVEN
    },
    // Each player leads the next one, as far as their delays can tell.
    Case {
        name: "3 players, 20 ms one way round and 50 ms the other",
        slower_ppm: &[0; 3],
        delay: (20, 50),
        ring: true,
        ..EVEN
    },
    Case {
        name: "4 players, equal clocks",
        slower_ppm: &[0; 4],
        ..EVEN
    },
    Case {
        name: "4 players, clocks up to 0.2% apart",
        slower_ppm: &[0, -2000, -1000, -500],
        ..EVEN
    },
    Case {
        name: "4 players, the last one far away and 0.1% faster",
        slower_ppm: &[-1000, -1000, -1000, 0],
        last_player_delay: Some(75),
        ..EVEN
    },
    Case {
        name: "4 players, a 0.1 s hang every 10 s",
        slower_ppm: &[0; 4],
        hang: 6,
        ..EVEN
    },
    Case {
        name: "8 players, equal clocks",
        slower_ppm: &[0; 8],
        ..EVEN
    },
    Case {
        name: "8 players, one 0.5% slower",
        slower_ppm: &[0, 0, 0, -5000, 0, 0, 0, 0],
        ..EVEN
    },
];

impl Case {
    fn schedule(self, app_model: AppModel, seed: u64) -> Schedule {
        let n_players = self.slower_ppm.len();
        let mut schedule = CellParams {
            label: "pacing",
            n_players,
            loss_pct: 1.0,
            rtt_ms: 60,
            jitter_ms: 10,
            input_width_bytes: StubInput::WIDTH_BYTES,
            steps: STEPS,
            seed,
        }
        .schedule();
        for (from, to, link) in &mut schedule.initial_links {
            let first = if self.ring {
                (*from + 1) % n_players == *to
            } else {
                *from < *to
            };
            let usual = if first { self.delay.0 } else { self.delay.1 };
            let to_last = *from.max(to) == n_players - 1;
            let delay = self.last_player_delay.filter(|_| to_last).unwrap_or(usual);
            link.base_delay = Duration::from_millis(delay);
        }
        schedule.config.frame_model = FrameModel::SkewGated60Hz;
        schedule.config.clock_skew_ppm = self.slower_ppm.to_vec();
        schedule.config.app_model = app_model;
        if self.hang > 0 {
            let first = 600 + seed as u32 * 17;
            for (i, at) in (first..STEPS - 300).step_by(625).enumerate() {
                let peer = i % n_players;
                let steps = self.hang;
                let hang = ScheduleEvent::PeerStall { peer, steps };
                schedule.events.push((at, hang));
            }
        }
        schedule
    }
}

/// What the players see. Rates are per player.
#[derive(Clone, Copy, Debug, Default)]
struct Pacing {
    /// Frames that the game waited for the others.
    waits_per_min: f64,
    /// Frames that the session refused, because its prediction window was full.
    stalls_per_min: f64,
    /// In frames.
    longest_freeze: u64,
    rollbacks_per_min: f64,
    /// Re-simulated frames per second, of the player with the most and with the fewest.
    most_resimulated: f64,
    fewest_resimulated: f64,
}

fn measure(case: Case, app_model: AppModel, seeds: u64) -> Pacing {
    let n_players = case.slower_ppm.len();
    let hold = InputHold {
        min_steps: 3,
        max_steps: 24,
    };
    let options = RunOptions {
        input_hold: Some(hold),
        ..RunOptions::default()
    };
    let mut pacing = Pacing::default();
    let mut resimulated = vec![0; n_players];
    let player_minutes = (seeds * n_players as u64) as f64;
    for seed in 1..=seeds {
        let schedule = case.schedule(app_model, seed);
        let report = run_with_input::<StubInput>(&schedule, &options);
        report.expect_pass(&schedule);
        for player in 0..n_players {
            let freezes = report.freezes[player].play;
            let metrics = report.metrics[player];
            pacing.waits_per_min += report.wait_frames_obeyed[player] as f64 / player_minutes;
            pacing.stalls_per_min += freezes.stalls as f64 / player_minutes;
            pacing.longest_freeze = pacing.longest_freeze.max(freezes.longest);
            pacing.rollbacks_per_min += metrics.rollback_count as f64 / player_minutes;
            resimulated[player] += metrics.resimulated_frames;
        }
    }
    let per_second = |frames: Option<u64>| frames.unwrap_or(0) as f64 / (seeds * 60) as f64;
    pacing.most_resimulated = per_second(resimulated.iter().copied().max());
    pacing.fewest_resimulated = per_second(resimulated.iter().copied().min());
    pacing
}

#[test]
fn paced_frames_never_freeze_the_game_and_share_the_rollbacks() {
    for case in [CASES[2], CASES[8]] {
        let waited = measure(case, AppModel::Obey, 1);
        let paced = measure(case, AppModel::Pace, 1);
        let context = format!("{}: {waited:?} -> {paced:?}", case.name);
        assert_eq!(waited.longest_freeze, 3, "{context}");
        assert_eq!(paced.longest_freeze, 1, "{context}");
        let gap = |pacing: Pacing| pacing.most_resimulated - pacing.fewest_resimulated;
        assert!(gap(paced) * 2.0 < gap(waited), "{context}");
        assert!(paced.stalls_per_min <= waited.stalls_per_min, "{context}");
    }
}

#[test]
fn players_do_not_slow_down_for_each_other_for_good() {
    let paced = measure(CASES[6], AppModel::Pace, 1);
    assert!(paced.waits_per_min < 5.0, "{paced:?}");
}

#[test]
#[ignore = "full table; run offline"]
#[allow(clippy::print_stdout, clippy::disallowed_macros)]
fn pacing_table() {
    println!(
        "| Match | Pacing | Waits/min | Stalls/min | Longest freeze (frames) | Rollbacks/min | Re-simulated \
         frames/s, most and fewest |"
    );
    println!("| --- | --- | ---: | ---: | ---: | ---: | ---: |");
    let jobs = CASES
        .iter()
        .flat_map(|&case| [(case, AppModel::Obey), (case, AppModel::Pace)]);
    let jobs: Vec<_> = jobs.collect();
    for batch in jobs.chunks(4) {
        let mut rows = vec![Pacing::default(); batch.len()];
        std::thread::scope(|scope| {
            for (row, &(case, app)) in rows.iter_mut().zip(batch) {
                scope.spawn(move || *row = measure(case, app, SEEDS));
            }
        });
        for (&(case, app), pacing) in batch.iter().zip(rows) {
            println!(
                "| {} | {} | {:.1} | {:.1} | {} | {:.0} | {:.1} and {:.1} |",
                case.name,
                if app == AppModel::Pace {
                    "paced"
                } else {
                    "event"
                },
                pacing.waits_per_min,
                pacing.stalls_per_min,
                pacing.longest_freeze,
                pacing.rollbacks_per_min,
                pacing.most_resimulated,
                pacing.fewest_resimulated,
            );
        }
    }
}
