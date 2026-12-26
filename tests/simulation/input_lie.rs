//! One player sends different inputs to different players (#1260).
//!
//! The harness itself panics when honest peers are reported, so every other simulation also checks
//! that there is no false report.

use super::baseline_sweep::CellParams;
use super::harness::schedule::{DropPolicy, Schedule, ScheduleEvent};
use super::harness::{run, InputLieOptions, RunOptions, RunReport};
use fortress_rollback::EventKind;

const LIE_FRAME: i32 = 120;

/// The last player lies to player 1 about frame 120. No checksum is compared after that.
fn lie(n_players: usize, rtt_ms: u32, loss_pct: u8, seed: u64) -> RunReport {
    let mut schedule = CellParams {
        label: "lie",
        n_players,
        loss_pct: f64::from(loss_pct),
        rtt_ms: rtt_ms.into(),
        jitter_ms: 0,
        input_width_bytes: 4,
        steps: 600,
        seed,
    }
    .schedule();
    schedule.config.desync_interval = 10_000;
    lie_in(schedule, n_players - 1, 1, LIE_FRAME)
}

fn lie_in(schedule: Schedule, liar: usize, victim: usize, frame: i32) -> RunReport {
    let options = RunOptions {
        input_lie: Some(InputLieOptions {
            liar,
            victim,
            frame: Some(frame),
        }),
        ..RunOptions::default()
    };
    run(&schedule, &options)
}

/// Steps of 16 ms from when the lie was sent until both deceived players had the event.
fn steps_to_notice(report: &RunReport) -> u32 {
    let sent = report.input_lie_step.expect("the liar sent its lie");
    let noticed = |peer| {
        let seen: Vec<_> = report
            .input_mismatches
            .iter()
            .filter(|seen| seen.peer == peer)
            .collect();
        assert!(!seen.is_empty(), "player {peer} did not notice the lie");
        assert!(
            seen.iter().all(|seen| seen.frame >= LIE_FRAME),
            "reported before the lie: {seen:?}"
        );
        seen[0].step
    };
    noticed(0).max(noticed(1)) - sent
}

/// The match goes on for everybody: nobody is removed and frames are still confirmed.
fn assert_match_continues(report: &RunReport) {
    for (peer, confirmed) in report.final_confirmed.iter().enumerate() {
        assert!(
            *confirmed > 500,
            "player {peer} stopped at frame {confirmed}"
        );
    }
    for kind in [
        EventKind::PeerDropped,
        EventKind::Disconnected,
        EventKind::DesyncDetected,
    ] {
        assert!(!report.peer_event_counts.contains_key(&kind), "{kind:?}");
    }
}

/// The lie takes half a round trip to both players, and what they received takes half a round trip
/// between them.
#[test]
fn a_lie_among_three_players_is_noticed_after_one_round_trip() {
    for rtt_ms in [0, 60, 120] {
        let report = lie(3, rtt_ms, 0, 1);
        let steps = steps_to_notice(&report);
        assert!(steps <= rtt_ms / 16 + 3, "{steps} steps at {rtt_ms} ms");
        assert_match_continues(&report);
        // Only the link between the two deceived players shows it, once at each end.
        assert_eq!(report.input_mismatches.len(), 2, "{report:?}");
    }
}

#[test]
fn a_lie_is_noticed_despite_loss_and_with_more_players() {
    for (n_players, loss_pct, seed) in [(3, 10, 1), (3, 10, 2), (4, 0, 1), (4, 5, 3), (8, 2, 1)] {
        let report = lie(n_players, 60, loss_pct, seed);
        let steps = steps_to_notice(&report);
        // A lost packet is repeated with the next one, so loss adds only some steps.
        assert!(steps <= 20, "{steps} steps for {n_players} players");
        assert_match_continues(&report);
    }
}

fn noticed_by(report: &RunReport, frame: i32) -> Vec<usize> {
    let seen = &report.input_mismatches;
    assert!(seen.iter().all(|seen| seen.frame >= frame), "{seen:?}");
    let mut peers: Vec<_> = seen.iter().map(|seen| seen.peer).collect();
    peers.sort_unstable();
    peers.dedup();
    peers
}

/// A removed player is left out of the comparison, which goes on for the others.
#[test]
fn a_lie_after_a_removal_is_noticed() {
    for (liar, victim, honest) in [(0, 1, 2), (1, 2, 0), (2, 0, 1)] {
        let mut schedule = CellParams {
            label: "lie",
            n_players: 4,
            loss_pct: 2.0,
            rtt_ms: 60,
            jitter_ms: 5,
            input_width_bytes: 4,
            steps: 600,
            seed: 5,
        }
        .schedule();
        schedule.config.disconnect_behavior = DropPolicy::ContinueWithout;
        schedule.config.desync_interval = 10_000;
        let removal = ScheduleEvent::GracefulRemove { by: 0, target: 3 };
        schedule.events.push((150, removal));
        let report = lie_in(schedule, liar, victim, 400);
        assert!(report
            .peer_event_counts
            .contains_key(&EventKind::PeerDropped));
        let mut expected = vec![victim, honest];
        expected.sort_unstable();
        assert_eq!(
            noticed_by(&report, 400),
            expected,
            "{liar} lies to {victim}"
        );
    }
}

/// Player 3 leaves and another takes the slot. The links between the old players go on, and the
/// new player's links begin in the middle of the match.
#[cfg(feature = "hot-join")]
#[test]
fn a_lie_after_a_hot_join_is_noticed_by_every_honest_player() {
    for liar in 0..3 {
        for victim in (0..4).filter(|&victim| victim != liar) {
            let mut schedule = super::census::clean_npeer_hot_join_schedule(4);
            schedule.config.desync_interval = 10_000;
            let report = lie_in(schedule, liar, victim, 700);
            assert!(report
                .peer_event_counts
                .contains_key(&EventKind::PeerJoined));
            let expected: Vec<_> = (0..4).filter(|&peer| peer != liar).collect();
            assert_eq!(
                noticed_by(&report, 700),
                expected,
                "{liar} lies to {victim}"
            );
        }
    }
}

/// A liar may see the join coming. The links between the old players compare without a gap, so
/// each lie to one of them is noticed, whatever its frame.
#[cfg(feature = "hot-join")]
#[test]
fn a_lie_during_a_hot_join_is_noticed_by_the_old_players() {
    for (liar, victim) in [(0, 1), (1, 2), (2, 1)] {
        for frame in (152..166).step_by(2) {
            let mut schedule = super::census::clean_npeer_hot_join_schedule(4);
            schedule.config.desync_interval = 10_000;
            let report = lie_in(schedule, liar, victim, frame);
            assert!(report.input_lie_step.is_some(), "no lie in frame {frame}");
            let seen = noticed_by(&report, frame);
            for old in (0..3).filter(|&peer| peer != liar) {
                assert!(
                    seen.contains(&old),
                    "{liar} lies to {victim} in frame {frame}: noticed by {seen:?}"
                );
            }
        }
    }
}

/// The comparison only warns. A peer that sends a false fingerprint in every packet, through a
/// removal, a crash or a hot-join, changes nothing else: every other result equals the honest run.
#[test]
fn a_false_fingerprint_changes_nothing_but_the_warning() {
    let with_event = |event| {
        let mut schedule = CellParams {
            label: "false-fingerprint",
            n_players: 5,
            loss_pct: 2.0,
            rtt_ms: 60,
            jitter_ms: 5,
            input_width_bytes: 4,
            steps: 700,
            seed: 9,
        }
        .schedule();
        schedule.config.disconnect_behavior = DropPolicy::ContinueWithout;
        schedule.events.push((150, event));
        schedule
    };
    let schedules = [
        with_event(ScheduleEvent::GracefulRemove { by: 0, target: 4 }),
        with_event(ScheduleEvent::PeerKill { peer: 0 }),
        #[cfg(feature = "hot-join")]
        super::census::clean_npeer_hot_join_schedule(4),
    ];
    for schedule in schedules {
        let honest = run(&schedule, &RunOptions::default());
        honest.expect_pass(&schedule);
        let options = RunOptions {
            input_lie: Some(InputLieOptions {
                liar: 2,
                victim: 1,
                frame: None,
            }),
            ..RunOptions::default()
        };
        let mut lied = run(&schedule, &options);
        lied.expect_pass(&schedule);
        assert_eq!(lied.input_mismatches.len(), 1, "one warning, at the victim");
        assert_eq!(lied.input_mismatches[0].peer, 1);

        let warnings = lied.peer_event_counts.remove(&EventKind::InputMismatch);
        assert_eq!(warnings, Some(1));
        assert_eq!(lied.peer_event_counts, honest.peer_event_counts);
        assert_eq!(lied.final_confirmed, honest.final_confirmed);
        assert_eq!(lied.metrics, honest.metrics);
        assert_eq!(lied.net_stats, honest.net_stats);
        assert_eq!(lied.link_stats_by_link, honest.link_stats_by_link);
        assert_eq!(
            lied.load_game_state_observations,
            honest.load_game_state_observations
        );
        assert_eq!(lied.freezes, honest.freezes);
    }
}
