//! Long links, small windows and lockstep (#1306).

use super::harness::{run, RunOptions};
use super::withheld_input::schedule;

/// The part of all steps that everybody has confirmed at the end, in percent.
fn played(n_players: usize, window: usize, rtt_ms: u64, loss_pct: f64) -> i32 {
    let mut schedule = schedule(n_players, rtt_ms, loss_pct, 1);
    let config = &mut schedule.config;
    // Enough for the inputs to arrive, and for the reports of the others if the window is too small
    // to cover those.
    let trips = if window == 8 { 1 } else { 2 };
    let delay = (rtt_ms * trips / 2).div_ceil(config.step_dt_ms) + 2;
    config.max_prediction = window;
    config.input_delay = usize::try_from(delay).unwrap();
    let steps = i32::try_from(config.steps).unwrap();
    let report = run(&schedule, &RunOptions::default());
    report.expect_pass(&schedule);
    report.final_confirmed.iter().min().unwrap() * 100 / steps
}

/// The receiver threw inputs away while the sender still referred to them. Then it could not decode
/// the new ones, and more than half of the frames were lost.
#[test]
fn a_long_link_costs_no_frames_whatever_the_window() {
    let mut slow = Vec::new();
    for n_players in [2, 4] {
        for window in [0, 2, 4, 8] {
            for rtt_ms in [200, 400] {
                for loss_pct in [0.0, 2.0] {
                    let played = played(n_players, window, rtt_ms, loss_pct);
                    // The start takes several round trips.
                    let least = if rtt_ms == 200 { 84 } else { 77 };
                    if played < least {
                        slow.push(format!(
                            "{n_players} players, window {window}, {rtt_ms} ms, {loss_pct}%: {played}%"
                        ));
                    }
                }
            }
        }
    }
    assert_eq!(slow, [""; 0]);
}
