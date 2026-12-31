//! A player joins while another one withholds its inputs (#1338, #1282).

use super::harness::oracle::OracleFailure;
use super::harness::schedule::ScheduleEvent;
use super::harness::{run, RunOptions, Withheld, WithholdOptions};
use super::withheld_input::{schedule, FROM_STEP, STEPS};

/// The liar withholds from the victim, and player 2 leaves and joins again so many steps later.
#[derive(Clone, Copy, Debug)]
struct Join {
    players: usize,
    liar: usize,
    victim: usize,
    what: Withheld,
    steps: u32,
    seed: u64,
}

/// What went wrong. `None` if everybody plays to the end. With three players, only the liar has its
/// inputs once player 2 has left. The match may stop then, but no session may end with an error.
fn trouble(join: Join) -> Option<String> {
    let mut schedule = schedule(join.players, 60, 0.0, join.seed);
    schedule.config.input_delay = 0;
    let event = ScheduleEvent::HotJoin { slot: 2 };
    schedule.events.push((FROM_STEP + join.steps, event));
    let options = RunOptions {
        withhold: Some(WithholdOptions {
            liar: join.liar,
            victims: vec![join.victim],
            from_step: FROM_STEP,
            until_step: u32::MAX,
            what: join.what,
            bad_helper: None,
        }),
        ..RunOptions::default()
    };
    let report = run(&schedule, &options);
    // A serve that hangs until its timeout takes 300 steps, and the join itself up to 60.
    let last = i32::try_from(STEPS).unwrap() - 160;
    let may_stop = join.players == 3;
    let ends = report.final_confirmed.iter().all(|frame| *frame > last);
    let mut failures = report.verdict.failures.iter();
    let failure = failures.find(|it| !may_stop || !matches!(it, OracleFailure::EndProgress { .. }));
    (failure.is_some() || !(ends || may_stop))
        .then(|| format!("{join:?}: {:?}, {failure:?}", report.final_confirmed))
}

#[track_caller]
fn assert_everybody_plays_on(joins: impl IntoIterator<Item = Join>) {
    let troubles: Vec<_> = joins.into_iter().filter_map(trouble).collect();
    assert!(troubles.is_empty(), "{}: {troubles:#?}", troubles.len());
}

/// The liar has the last slot and withholds its inputs.
fn joins(players: usize, victim: usize, matches: &[(u32, u64)]) -> Vec<Join> {
    let what = Withheld::Inputs;
    let join = |&(steps, seed)| Join {
        players,
        liar: players - 1,
        victim,
        what,
        steps,
        seed,
    };
    matches.iter().map(join).collect()
}

/// The victim or a helper reopens the slot while it still needs an input from before the removal.
/// Each of these matches failed.
#[test]
fn a_join_works_although_inputs_are_withheld_from_a_survivor() {
    let matches = [
        (6, 4),
        (8, 4),
        (10, 2),
        (12, 1),
        (14, 1),
        (14, 2),
        (20, 3),
        (30, 11),
    ];
    assert_everybody_plays_on(joins(4, 1, &matches));
}

#[test]
fn a_join_works_although_inputs_are_withheld_from_the_host() {
    let matches = [
        (6, 2),
        (8, 2),
        (10, 2),
        (12, 1),
        (14, 1),
        (20, 1),
        (30, 1),
        (40, 1),
    ];
    assert_everybody_plays_on(joins(4, 0, &matches));
}

#[test]
fn a_join_of_five_works_although_inputs_are_withheld() {
    let matches = [(6, 13), (10, 2), (12, 3), (14, 1), (14, 2), (20, 1)];
    assert_everybody_plays_on(joins(5, 1, &matches));
}

/// All its inputs have arrived, so the waiting host has nothing to send. The others still have to hear
/// that it removed the player. Everybody stood still until the serve timed out.
#[test]
fn a_waiting_host_still_reports_the_removal() {
    let matches = [(6, 1), (6, 15), (6, 20), (40, 11), (40, 16)];
    assert_everybody_plays_on(joins(4, 0, &matches));
}

/// A few packets get through, so the host is not far behind when it stops to serve the joiner. These
/// are rare: 3 of 1600 matches failed because the host did not ask.
#[test]
fn a_waiting_host_asks_the_others_for_withheld_inputs() {
    let join = |(players, liar, one_in, seed)| Join {
        players,
        liar,
        victim: 0,
        what: Withheld::MostInputPackets(one_in),
        steps: 60,
        seed,
    };
    let matches = [(4, 1, 40, 18), (4, 3, 40, 7), (5, 1, 30, 12)];
    assert_everybody_plays_on(matches.map(join));
}

/// The matches of #1282: a session ended with an error, or the game could not read a final frame.
#[test]
fn no_way_to_withhold_ends_a_session_during_a_join() {
    let join = |(players, what, steps, seed)| Join {
        players,
        liar: players - 1,
        victim: 1,
        what,
        steps,
        seed,
    };
    let matches = [
        (4, Withheld::InputPackets, 6, 2),
        (4, Withheld::InputPackets, 110, 8),
        (4, Withheld::MostInputPackets(40), 30, 8),
        (4, Withheld::Reports, 6, 5),
        (4, Withheld::Reports, 110, 2),
        (5, Withheld::MostInputPackets(40), 30, 1),
    ];
    assert_everybody_plays_on(matches.map(join));
}

/// The 960 matches of #1338, one part per kind.
fn every_seed(players: usize, victim: usize) {
    let steps = [6, 8, 10, 12, 14, 20, 30, 40];
    let matches: Vec<_> = steps
        .iter()
        .flat_map(|steps| (1..=40).map(|seed| (*steps, seed)))
        .collect();
    assert_everybody_plays_on(joins(players, victim, &matches));
}

#[test]
#[ignore = "320 matches; run nightly"]
fn nightly_joins_while_inputs_are_withheld_from_a_survivor() {
    every_seed(4, 1);
}

#[test]
#[ignore = "320 matches; run nightly"]
fn nightly_joins_while_inputs_are_withheld_from_the_host() {
    every_seed(4, 0);
}

#[test]
#[ignore = "320 matches; run nightly"]
fn nightly_joins_of_five_while_inputs_are_withheld() {
    every_seed(5, 1);
}

/// The 480 matches of #1282.
#[test]
#[ignore = "480 matches; run nightly"]
fn nightly_no_way_to_withhold_ends_a_session_during_a_join() {
    let mut matches = Vec::new();
    for (players, liar, victim) in [(3, 1, 0), (4, 3, 1), (5, 4, 1)] {
        for what in super::withheld_input::EVERY_WAY {
            for steps in [6, 30, 60, 110] {
                matches.extend((1..=10).map(|seed| Join {
                    players,
                    liar,
                    victim,
                    what,
                    steps,
                    seed,
                }));
            }
        }
    }
    assert_everybody_plays_on(matches);
}
