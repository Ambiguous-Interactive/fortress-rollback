//! One player reports that healthy players were removed (#1283).

use super::census::peer_dropped_key;
use super::harness::schedule::{Schedule, ScheduleEvent};
#[cfg(feature = "hot-join")]
use super::harness::{run, RunOptions, WithholdOptions};
use super::harness::{RunReport, Withheld};
use super::withheld_input::{assert_match_continues, longest_freeze, schedule, withhold};
#[cfg(feature = "hot-join")]
use crate::common::sim_net::LinkPolicy;
#[cfg(feature = "hot-join")]
use std::time::Duration;

/// The last player tells `victims` this from the 150th step on.
fn lie(schedule: &Schedule, what: Withheld, victims: &[usize]) -> RunReport {
    withhold(schedule, schedule.config.n_players - 1, victims, what, None)
}

#[test]
fn a_false_report_of_a_removal_stops_nobody() {
    for n_players in 3..=5 {
        let honest: Vec<_> = (0..n_players - 1).collect();
        for (seed, what, victims) in [
            (1, Withheld::NothingButClaimsRemoved(0), &honest[1..2]),
            (2, Withheld::NothingButClaimsRemoved(1), &honest[..]),
            (3, Withheld::NothingButClaimsAllRemoved, &honest[..]),
        ] {
            let schedule = schedule(n_players, 60, 1.0, seed);
            let report = lie(&schedule, what, victims);
            let context = format!("{n_players} players, {what:?} to {victims:?}");
            assert_match_continues(&report, &context);
            let freeze = longest_freeze(&report);
            assert!(freeze <= 15, "{context}: froze for {freeze} steps");
        }
    }
}

/// The named player crashes 1.6 s after the lie. The others must still remove it.
#[test]
fn a_real_removal_after_a_false_report_of_it_works() {
    for n_players in 3..=5 {
        let mut schedule = schedule(n_players, 60, 1.0, 1);
        let kill = ScheduleEvent::PeerKill { peer: 0 };
        schedule.events.push((250, kill));
        let what = Withheld::NothingButClaimsRemoved(0);
        let honest: Vec<_> = (1..n_players - 1).collect();
        let report = lie(&schedule, what, &honest);
        for player in 1..n_players {
            let events = &report.peer_event_payload_counts_by_peer[player];
            for other in 0..n_players {
                let dropped = events.contains_key(&peer_dropped_key(other));
                assert_eq!(dropped, other == 0, "{n_players}: {player} drops {other}");
            }
            let confirmed = report.final_confirmed[player];
            assert!(confirmed > 450, "{n_players} players: {confirmed}");
        }
    }
}

/// The slot is really removed later, and somebody joins in it. The old report names an earlier last
/// frame than the one that everybody agreed on, and that must not block the join.
#[cfg(feature = "hot-join")]
#[test]
fn a_player_can_join_the_slot_of_a_false_report() {
    for n_players in 3..=5 {
        for join_at in [160, 200, 260] {
            let mut schedule = schedule(n_players, 0, 0.0, 1);
            schedule.config.input_delay = 0;
            let join = ScheduleEvent::HotJoin { slot: 1 };
            schedule.events.push((join_at, join));
            let honest: Vec<_> = (0..n_players - 1).collect();
            let report = lie(&schedule, Withheld::NothingButClaimsAllRemoved, &honest);
            let confirmed = &report.final_confirmed;
            assert!(
                confirmed.iter().all(|frame| *frame > 540),
                "{n_players} players, join at {join_at}: {confirmed:?}"
            );
        }
    }
}

/// A player that has just joined lies, while the others learn late that it joined.
#[cfg(feature = "hot-join")]
#[test]
fn a_new_player_stops_nobody_with_a_false_report() {
    for n_players in 3..=5 {
        for what in [
            Withheld::NothingButClaimsRemoved(0),
            Withheld::NothingButClaimsAllRemoved,
        ] {
            let mut schedule = schedule(n_players, 20, 0.0, 1);
            schedule.config.input_delay = 0;
            let slot = n_players - 1;
            for to in 1..slot {
                let policy = LinkPolicy {
                    base_delay: Duration::from_millis(120),
                    ..LinkPolicy::clean()
                };
                let from = 0;
                let slow = ScheduleEvent::SetLink { from, to, policy };
                schedule.events.push((180, slow));
            }
            let join = ScheduleEvent::HotJoin { slot };
            schedule.events.push((200, join));
            let options = RunOptions {
                withhold: Some(WithholdOptions {
                    liar: slot,
                    victims: (0..slot).collect(),
                    from_step: 201,
                    until_step: u32::MAX,
                    what,
                    bad_helper: None,
                }),
                ..RunOptions::default()
            };
            let report = run(&schedule, &options);
            report.expect_pass(&schedule);
            let confirmed = &report.final_confirmed;
            assert!(
                confirmed.iter().all(|frame| *frame > 540),
                "{n_players} players, {what:?}: {confirmed:?}"
            );
        }
    }
}
