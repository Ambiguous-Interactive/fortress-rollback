//! One player keeps its inputs from some of the others, on links that stay alive (#1256).

use super::baseline_sweep::CellParams;
use super::census::peer_dropped_key;
use super::harness::schedule::{AppModel, DropPolicy, Schedule, ScheduleEvent};
use super::harness::{
    run, run_with_input, BadHelper, RunOptions, RunReport, WideStubInput, Withheld, WithholdOptions,
};
use fortress_rollback::{EventKind, MessageKind};
use std::time::Duration;

const STEPS: u32 = 700;
const FROM_STEP: u32 = 150;
const EVERY_WAY: [Withheld; 4] = [
    Withheld::Inputs,
    Withheld::InputPackets,
    Withheld::MostInputPackets(40),
    Withheld::Reports,
];

pub(super) fn schedule(n_players: usize, rtt_ms: u64, loss_pct: f64, seed: u64) -> Schedule {
    let mut schedule = CellParams {
        label: "withhold",
        n_players,
        loss_pct,
        rtt_ms,
        jitter_ms: 5,
        input_width_bytes: 4,
        steps: STEPS,
        seed,
    }
    .schedule();
    schedule.config.app_model = AppModel::Obey;
    schedule.config.disconnect_behavior = DropPolicy::ContinueWithout;
    schedule
}

pub(super) fn withhold(
    schedule: &Schedule,
    liar: usize,
    victims: &[usize],
    what: Withheld,
    bad_helper: Option<(usize, BadHelper)>,
) -> RunReport {
    let options = RunOptions {
        withhold: Some(WithholdOptions {
            liar,
            victims: victims.to_vec(),
            from_step: FROM_STEP,
            until_step: u32::MAX,
            what,
            bad_helper,
        }),
        ..RunOptions::default()
    };
    let report = run(schedule, &options);
    report.expect_pass(schedule);
    report
}

/// Everybody plays to the end, and nobody is removed.
#[track_caller]
pub(super) fn assert_match_continues(report: &RunReport, context: &str) {
    let last = i32::try_from(STEPS).unwrap() - 120;
    assert!(
        report.final_confirmed.iter().all(|frame| *frame > last),
        "{context}: stopped at {:?}",
        report.final_confirmed
    );
    for kind in [
        EventKind::PeerDropped,
        EventKind::Disconnected,
        EventKind::InputMismatch,
        EventKind::DesyncDetected,
    ] {
        assert!(
            !report.peer_event_counts.contains_key(&kind),
            "{context}: {kind:?}"
        );
    }
}

/// The longest freeze in steps of 16 ms.
pub(super) fn longest_freeze(report: &RunReport) -> u64 {
    let longest = report.freezes.iter().map(|log| log.play.longest);
    longest.max().unwrap_or(0)
}

fn sent(report: &RunReport, kind: MessageKind) -> u64 {
    let wires = report.peer_wire.iter();
    let at = MessageKind::ALL.iter().position(|it| *it == kind).unwrap();
    wires.map(|wire| wire.messages_sent_by_kind[at]).sum()
}

#[test]
fn inputs_withheld_from_one_player_stop_nobody() {
    for n_players in 3..=5 {
        for (seed, what) in (1..).zip(EVERY_WAY) {
            let schedule = schedule(n_players, 60, 1.0, seed);
            let report = withhold(&schedule, n_players - 1, &[1], what, None);
            let context = format!("{n_players} players, {what:?}");
            assert_match_continues(&report, &context);
            let freeze = longest_freeze(&report);
            assert!(freeze <= 35, "{context}: froze for {freeze} steps");
        }
    }
}

/// The packets come too rarely for "heard now", and too often for a timeout.
#[test]
fn rare_packets_do_not_hide_that_inputs_are_withheld() {
    for n_players in 3..=5 {
        for steps in [35, 60, 100] {
            let schedule = schedule(n_players, 60, 0.0, 1);
            let what = Withheld::AllButOneStepIn(steps);
            let report = withhold(&schedule, n_players - 1, &[1], what, None);
            let confirmed = &report.final_confirmed;
            assert!(confirmed.iter().all(|it| *it > 500), "{confirmed:?}");
            assert_eq!(report.peer_event_counts.get(&EventKind::PeerDropped), None);
        }
    }
}

/// With input delay, the newest input is further ahead than the window.
#[test]
fn withheld_inputs_stop_nobody_with_input_delay_and_a_small_window() {
    for (window, delay) in [(0, 2), (0, 5), (1, 5), (2, 5), (12, 5)] {
        for what in [Withheld::Inputs, Withheld::Reports] {
            let mut schedule = schedule(4, 60, 0.0, 1);
            schedule.config.max_prediction = window;
            schedule.config.input_delay = delay;
            let honest = run(&schedule, &RunOptions::default()).final_confirmed[0];
            let report = withhold(&schedule, 3, &[1], what, None);
            let frames = report.final_confirmed.iter().min().unwrap();
            assert!(
                frames * 10 > honest * 7,
                "window {window}, delay {delay}, {what:?}: {frames} of {honest}"
            );
        }
    }
}

/// A join needs a confirmed frame, so it needs the inputs too.
#[cfg(feature = "hot-join")]
#[test]
fn a_player_can_join_while_inputs_are_withheld() {
    for n_players in 4..=5 {
        let mut schedule = schedule(n_players, 60, 0.0, 1);
        schedule.config.input_delay = 0;
        let join = ScheduleEvent::HotJoin { slot: 2 };
        schedule.events.push((300, join));
        let what = Withheld::InputPackets;
        let report = withhold(&schedule, n_players - 1, &[1], what, None);
        let confirmed = &report.final_confirmed;
        assert!(confirmed.iter().all(|frame| *frame > 540), "{confirmed:?}");
    }
}

/// During a join, the helper holds inputs that its reports do not show yet.
#[cfg(feature = "hot-join")]
#[test]
fn a_join_right_after_the_withholding_begins_is_no_long_freeze() {
    let mut schedule = schedule(4, 60, 0.0, 1);
    schedule.config.input_delay = 0;
    let join = ScheduleEvent::HotJoin { slot: 2 };
    schedule.events.push((FROM_STEP + 12, join));
    let report = withhold(&schedule, 3, &[1], Withheld::Inputs, None);
    let freeze = longest_freeze(&report);
    assert!(freeze < 60, "froze for {freeze} steps");
}

/// Two other players still have the inputs.
#[test]
fn inputs_withheld_from_two_players_stop_nobody() {
    let schedule = schedule(5, 100, 1.0, 2);
    let report = withhold(&schedule, 0, &[1, 2], Withheld::InputPackets, None);
    assert_match_continues(&report, "two victims");
}

/// The oracles compare the inputs that everybody confirmed, so they would see a forged one.
#[test]
fn a_bad_helper_neither_forges_an_input_nor_stops_the_match() {
    for bad_helper in [BadHelper::Forges, BadHelper::Refuses] {
        for what in EVERY_WAY {
            let schedule = schedule(5, 60, 1.0, 3);
            let report = withhold(&schedule, 4, &[1], what, Some((2, bad_helper)));
            assert_match_continues(&report, &format!("{what:?}, {bad_helper:?}"));
        }
    }
}

/// Another player crashes meanwhile. It alone is removed, as without the liar.
#[test]
fn a_crash_while_inputs_are_withheld_removes_only_the_crashed_player() {
    for n_players in 4..=5 {
        for what in EVERY_WAY {
            let mut schedule = schedule(n_players, 60, 1.0, 1);
            let crashed = n_players - 2;
            let kill = ScheduleEvent::PeerKill { peer: crashed };
            schedule.events.push((250, kill));
            let report = withhold(&schedule, n_players - 1, &[0], what, None);
            for player in (0..n_players).filter(|player| *player != crashed) {
                let events = &report.peer_event_payload_counts_by_peer[player];
                for other in 0..n_players {
                    let dropped = events.contains_key(&peer_dropped_key(other));
                    assert_eq!(dropped, other == crashed, "{what:?}: {player} {other}");
                }
                let confirmed = report.final_confirmed[player];
                assert!(
                    confirmed > 450,
                    "{n_players} players, {what:?}: {confirmed}"
                );
            }
        }
    }
}

/// The liar tells one player nothing of the removal, so that player cannot confirm past it.
#[test]
fn a_hidden_removal_stops_nobody() {
    for n_players in 4..=5 {
        let mut schedule = schedule(n_players, 60, 0.0, 1);
        let kill = ScheduleEvent::PeerKill {
            peer: n_players - 2,
        };
        schedule.events.push((250, kill));
        let report = withhold(&schedule, n_players - 1, &[0], Withheld::Removals, None);
        for player in (0..n_players).filter(|player| *player != n_players - 2) {
            let confirmed = report.final_confirmed[player];
            assert!(confirmed > 450, "{n_players} players: {confirmed}");
        }
    }
}

/// With two players there is nobody to ask, and on a usual link there is no reason to.
#[test]
fn an_honest_match_asks_for_no_copies() {
    for n_players in 2..=5 {
        let schedule = schedule(n_players, 100, 1.0, 1);
        let report = run(&schedule, &RunOptions::default());
        assert_match_continues(&report, &format!("{n_players} players"));
        assert_eq!(sent(&report, MessageKind::InputRequest), 0);
        assert_eq!(sent(&report, MessageKind::RelayedInput), 0);
    }
}

/// A player that asks for everything, all the time, gets 64 KiB per second from each other one.
#[test]
fn the_copies_for_one_asker_are_limited() {
    let schedule = schedule(5, 60, 0.0, 1);
    let options = |what| RunOptions {
        withhold: Some(WithholdOptions {
            liar: 0,
            victims: vec![1, 2, 3, 4],
            from_step: FROM_STEP,
            until_step: u32::MAX,
            what,
            bad_helper: None,
        }),
        ..RunOptions::default()
    };
    let bytes = |what| {
        let report = run_with_input::<WideStubInput>(&schedule, &options(what));
        assert_match_continues(&report, &format!("{what:?}"));
        report.peer_wire[1].bytes_sent
    };
    let usual = bytes(Withheld::Removals);
    let extra = bytes(Withheld::NothingButAsksForCopies(100)) - usual;
    let seconds = u64::from(STEPS - FROM_STEP) * 16 / 1000;
    let allowed = (seconds + 1) * 64 * 1024;
    assert!(
        extra < allowed + allowed / 4,
        "{extra} bytes, {allowed} allowed"
    );
    // The asker does get copies.
    assert!(extra > allowed / 4, "{extra} bytes");
}

/// With three players, one of them on a slow link, the copies bring nothing. Then few are asked for.
#[test]
fn useless_copies_are_soon_asked_for_less_often() {
    let mut schedule = schedule(3, 20, 0.0, 1);
    for (from, to, link) in &mut schedule.initial_links {
        if *from + *to == 1 {
            link.base_delay = Duration::from_millis(250);
        }
    }
    let report = run(&schedule, &RunOptions::default());
    report.expect_pass(&schedule);
    let requests = sent(&report, MessageKind::InputRequest);
    assert!((1..200).contains(&requests), "{requests} requests");
}
