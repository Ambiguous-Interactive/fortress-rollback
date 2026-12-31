//! One player lies while another one is removed (#1305).

use super::census::peer_dropped_key;
use super::harness::oracle::OracleFailure;
use super::harness::removal_lie::{
    take_false_inputs_told, OWN_CUT, OWN_CUT_LATE, TWO_CUTS, TWO_CUTS_FORGED, TWO_CUTS_FORGED_OWN,
    TWO_CUTS_OWN, TWO_HISTORIES,
};
use super::harness::schedule::ScheduleEvent;
use super::harness::{run, RemovalLieOptions, RunOptions};
use super::withheld_input::schedule;
use fortress_rollback::__internal::removal_lie_names;

/// What the honest players got out of the match.
#[derive(Debug, PartialEq)]
struct Outcome {
    /// The fewest frames that an honest player confirmed.
    confirmed: i32,
    longest_freeze: u64,
    /// Why this is not a good match.
    trouble: Option<String>,
}

/// Those in `misses` hear nothing from the crashed player in its last six steps, so that the others
/// must hand over inputs.
fn play(n_players: usize, seed: u64, lie: Option<RemovalLieOptions>, misses: &[usize]) -> Outcome {
    play_with_outage(n_players, seed, lie, misses, None)
}

/// Whether the honest players of a match stopped, and nothing else went wrong.
fn only_stopped(trouble: &str) -> bool {
    let worse = ["SPLIT", "unexpected"];
    trouble.contains("stopped at") && !worse.iter().any(|it| trouble.contains(it))
}

/// The two honest players do not hear each other in the steps of `outage`.
fn play_with_outage(
    n_players: usize,
    seed: u64,
    lie: Option<RemovalLieOptions>,
    misses: &[usize],
    outage: Option<(&[[usize; 2]], std::ops::Range<u32>)>,
) -> Outcome {
    let mut schedule = schedule(n_players, 60, 1.0, seed);
    let late_report = outage.is_some();
    let crashed = n_players - 1;
    for &to in misses {
        let (from, blocked) = (crashed, true);
        let block = ScheduleEvent::Block { from, to, blocked };
        schedule.events.push((194, block));
    }
    if let Some((pairs, steps)) = outage {
        for (from, to) in pairs.iter().flat_map(|&[a, b]| [(a, b), (b, a)]) {
            for (at, blocked) in [(steps.start, true), (steps.end, false)] {
                let block = ScheduleEvent::Block { from, to, blocked };
                schedule.events.push((at, block));
            }
        }
    }
    let early = lie.as_ref().filter(|it| it.lie == OWN_CUT_LATE);
    let ends = match early {
        // The liar removes it, long before the others notice that it is gone.
        Some(liar) => ScheduleEvent::GracefulRemove {
            by: liar.liar,
            target: crashed,
        },
        None => ScheduleEvent::PeerKill { peer: crashed },
    };
    schedule.events.push((200, ends));
    schedule.events.sort_by_key(|(step, _)| *step);
    let liar = lie.as_ref().map(|lie| lie.liar);
    // A liar may tell itself another history. If only one player has the last inputs of the crashed
    // one, the others play on without them, but the crashed one used them. The survivors must agree.
    let mut ignored_history: Vec<_> = liar.into_iter().collect();
    if liar.is_some() || late_report {
        ignored_history.push(crashed);
    }
    let options = RunOptions {
        removal_lie: lie,
        ignored_history,
        ..RunOptions::default()
    };
    let report = run(&schedule, &options);
    let honest: Vec<_> = (0..crashed).filter(|it| Some(*it) != liar).collect();
    let confirmed = honest.iter().map(|&it| report.final_confirmed[it]).min();
    let confirmed = confirmed.expect("somebody is honest");
    let mut trouble = Vec::new();
    for &player in &honest {
        let events = &report.peer_event_payload_counts_by_peer[player];
        for other in 0..n_players {
            let dropped = events.contains_key(&peer_dropped_key(other));
            if dropped != (other == crashed) && Some(other) != liar {
                trouble.push(format!("{player} removed {other}: {dropped}"));
            }
        }
    }
    for failure in &report.verdict.failures {
        let kind = match failure {
            OracleFailure::ConfirmedInputDivergence { .. }
            | OracleFailure::StateDivergence { .. }
            | OracleFailure::FreezeFrameDivergence { .. } => "SPLIT",
            // Whoever stops is found below. The liar and the crashed one may.
            OracleFailure::Violation { .. } | OracleFailure::EndProgress { .. } => continue,
            _ => "unexpected",
        };
        let text = format!("{kind} {failure:?}");
        trouble.push(text.chars().take(200).collect());
    }
    // The crash is near frame 157. Whoever halts there stays there.
    if confirmed < 400 {
        trouble.push(format!("stopped at {:?}", report.final_confirmed));
    }
    Outcome {
        confirmed,
        longest_freeze: honest
            .iter()
            .map(|&it| report.freezes[it].play.longest)
            .max()
            .unwrap_or(0),
        trouble: (!trouble.is_empty()).then(|| trouble.join("; ")),
    }
}

/// Every `step`th lie once, spread over the liars, their victims, the seeds, and whether the truth is
/// sent too. In every second match one player misses inputs. `parts` are the halves to play: `0` where
/// nobody does, and `1`. Returns the lies that spoil the match, and why.
fn play_lies(n_players: usize, step: usize, parts: &[usize]) -> Vec<String> {
    let survivors = n_players - 1;
    let mut spoiled = Vec::new();
    let names = removal_lie_names().into_iter();
    // The bare name of a message means that the liar never sends it.
    let silences = ["Prepare", "Report", "Backfill", "Commit", "Abort"];
    let silences = silences.into_iter().map(|kind| format!("Drop{kind}"));
    for (index, lie) in names.chain(silences).enumerate() {
        let turn = index / step;
        if index % step != 0 || !parts.contains(&(turn % 2)) {
            continue;
        }
        let liar = turn % survivors;
        let honest: Vec<_> = (0..n_players).filter(|it| *it != liar).collect();
        let victims = match turn / survivors % 3 {
            0 => honest,
            1 => vec![honest[0]],
            _ => vec![honest[survivors - 2]],
        };
        let misses: Vec<_> = victims.iter().copied().take(turn % 2).collect();
        let options = RemovalLieOptions {
            liar,
            victims,
            lie,
            truth_too: turn / survivors / 3 % 2 == 0,
        };
        let seed = 1 + u64::try_from(turn % 7).expect("small");
        let outcome = play(n_players, seed, Some(options.clone()), &misses);
        if let Some(trouble) = outcome.trouble {
            spoiled.push(format!(
                "{options:?}, {misses:?} miss inputs, seed {seed}: {trouble}"
            ));
        }
    }
    spoiled
}

/// A pull request plays a sample, and the nightly run all. Two tests share the sample: one alone took
/// more than its 60 s on a slow runner.
const SAMPLE: usize = 9;

#[test]
fn four_players_play_on_whatever_one_says() {
    assert_eq!(play_lies(4, SAMPLE, &[0]), [""; 0]);
}

#[test]
fn four_players_play_on_whatever_one_says_if_inputs_are_missing() {
    assert_eq!(play_lies(4, SAMPLE, &[1]), [""; 0]);
}

#[test]
fn five_players_play_on_whatever_one_says() {
    assert_eq!(play_lies(5, SAMPLE, &[0]), [""; 0]);
}

#[test]
fn five_players_play_on_whatever_one_says_if_inputs_are_missing() {
    assert_eq!(play_lies(5, SAMPLE, &[1]), [""; 0]);
}

/// Nobody lies. The leader alone has the last inputs, and does not hear player 2 until it has chosen
/// a cut. Player 2 must accept that cut although all reports are here by then.
#[test]
fn four_players_play_on_if_an_honest_report_comes_late() {
    for start in [290, 295, 300] {
        for length in [60, 70, 80] {
            let outage = (&[[0, 2]][..], start..start + length);
            let outcome = play_with_outage(4, 1, None, &[1, 2], Some(outage));
            assert_eq!(outcome.trouble, None, "{length} steps from {start} on");
        }
    }
}

/// One tells a single other player nothing about the removal, so that one lacks a vote.
#[test]
fn four_players_play_on_if_one_is_silent_to_another_one() {
    for liar in 0..3 {
        for victim in (0..3).filter(|it| *it != liar) {
            for misses in [&[][..], &[victim]] {
                let lie = RemovalLieOptions {
                    liar,
                    victims: vec![victim],
                    lie: "DropReport".to_owned(),
                    truth_too: false,
                };
                let outcome = play(4, 1, Some(lie), misses);
                let text = format!("{liar} is silent to {victim}, {misses:?} miss inputs");
                assert_eq!(outcome.trouble, None, "{text}");
            }
        }
    }
}

#[test]
#[ignore = "every lie; run nightly"]
fn nightly_four_players_play_on_whatever_one_says() {
    assert_eq!(play_lies(4, 1, &[0, 1]), [""; 0]);
}

#[test]
#[ignore = "every lie; run nightly"]
fn nightly_five_players_play_on_whatever_one_says() {
    assert_eq!(play_lies(5, 1, &[0, 1]), [""; 0]);
}

/// Two survivors must both vote, so one can always block the removal. No rule can change that
/// (`RemovalCertificateAgreement_TwoSurvivorsOneVote.cfg`). But most lies do no harm.
#[test]
#[ignore = "every lie; run nightly"]
fn nightly_three_players_never_split_and_most_lies_do_no_harm() {
    let spoiled = play_lies(3, 1, &[0, 1]);
    let split: Vec<_> = spoiled.iter().filter(|it| it.contains("SPLIT")).collect();
    assert_eq!(split, [""; 0]);
    // Lower it when fewer lies stop the match.
    assert!(spoiled.len() <= 45, "{}: {spoiled:#?}", spoiled.len());
}

/// A lying coordinator names one cut to one of two honest players, and an earlier one to the other.
/// Both are possible, and each votes once. The match stops, but it does not split.
#[test]
fn a_coordinator_with_two_possible_cuts_stops_four_players_but_never_splits_them() {
    let lie = RemovalLieOptions {
        liar: 0,
        victims: vec![2],
        lie: "DropReport(Ready).cut=less".to_owned(),
        truth_too: false,
    };
    let trouble = play(4, 1, Some(lie), &[]).trouble.unwrap_or_default();
    assert!(trouble.contains("stopped"), "fixed? {trouble}");
    assert!(!trouble.contains("SPLIT"), "{trouble}");
}

/// Only the liar has the last inputs. It tells one player about them, and hides them from the other.
#[test]
fn one_that_hides_the_later_cut_from_one_player_splits_nobody() {
    for n_players in [4, 5] {
        let survivors = n_players - 1;
        for liar in 0..survivors {
            for misled in (0..survivors).filter(|it| *it != liar) {
                let mut lies = vec![TWO_CUTS, TWO_CUTS_FORGED];
                if liar == 0 {
                    // Only a leader chooses the cut.
                    lies.extend([TWO_CUTS_OWN, TWO_CUTS_FORGED_OWN]);
                }
                for lie in lies {
                    let may_stop = n_players == 4 && lie.contains("own cut");
                    let lie = RemovalLieOptions {
                        liar,
                        victims: vec![misled],
                        lie: lie.to_owned(),
                        truth_too: false,
                    };
                    let honest: Vec<_> = (0..survivors).filter(|it| *it != liar).collect();
                    let text = format!("{n_players} players, {lie:?}");
                    let outcome = play(n_players, 1, Some(lie), &honest);
                    let trouble = outcome.trouble.unwrap_or_default();
                    let stops = may_stop && only_stopped(&trouble);
                    assert!(trouble.is_empty() || stops, "{text}: {trouble}");
                }
            }
        }
    }
}

/// Only the liar has the last inputs. It hands over a false one to one player, and the true ones to
/// the others (#1317). Returns the matches that split, and those that are spoiled in another way.
fn play_two_histories(n_players: usize, lie: &str) -> (usize, [Vec<String>; 2]) {
    let mut told = 0;
    let survivors = n_players - 1;
    let mut spoiled = [Vec::new(), Vec::new()];
    // Only a leader chooses the cut. Each match costs almost a second in CI.
    let (liars, seeds) = match lie {
        TWO_HISTORIES => (survivors, 1),
        _ => (1, 4),
    };
    for liar in 0..liars {
        for misled in (0..survivors).filter(|it| *it != liar) {
            for seed in 1..=seeds {
                let lie = RemovalLieOptions {
                    liar,
                    victims: vec![misled],
                    lie: lie.to_owned(),
                    truth_too: false,
                };
                let honest: Vec<_> = (0..survivors).filter(|it| *it != liar).collect();
                let outcome = play(n_players, seed, Some(lie), &honest);
                told += usize::from(take_false_inputs_told());
                if let Some(trouble) = outcome.trouble {
                    let text = format!("{liar} lies to {misled}, seed {seed}: {trouble}");
                    spoiled[usize::from(!trouble.contains("SPLIT"))].push(text);
                }
            }
        }
    }
    (told, spoiled)
}

fn one_that_alone_has_the_last_inputs_splits_nobody(n_players: usize, lies: &[&str]) {
    for &lie in lies {
        let (told, [split, other]) = play_two_histories(n_players, lie);
        let text = format!("{n_players} players, {lie}: told {told}, {split:?}, {other:?}");
        assert!(split.is_empty(), "{text}");
        // An honest leader asks nobody for what only one has. So a liar must choose the cut.
        assert_eq!(told > 0, lie != TWO_HISTORIES, "{text}");
        // One that chooses the cut can stop the match: each one that it reached has voted.
        let leads = |it: &str| lie != TWO_HISTORIES && it.starts_with("0 lies");
        let may_stop = |it: &&String| leads(it) && only_stopped(it);
        let unexpected = other.iter().find(|it| !may_stop(it));
        assert_eq!(unexpected, None, "{text}");
    }
}

#[test]
fn one_that_alone_has_the_last_inputs_splits_no_match_of_four() {
    let lies = [TWO_HISTORIES, OWN_CUT, OWN_CUT_LATE];
    one_that_alone_has_the_last_inputs_splits_nobody(4, &lies);
}

#[test]
fn one_that_alone_has_the_last_inputs_splits_no_match_of_five() {
    one_that_alone_has_the_last_inputs_splits_nobody(5, &[TWO_HISTORIES, OWN_CUT]);
}

#[test]
fn one_that_alone_has_the_last_inputs_and_removes_early_splits_no_match_of_five() {
    one_that_alone_has_the_last_inputs_splits_nobody(5, &[OWN_CUT_LATE]);
}

#[test]
fn one_that_alone_has_the_last_inputs_splits_no_match_of_six() {
    one_that_alone_has_the_last_inputs_splits_nobody(6, &[OWN_CUT]);
}

#[test]
fn one_that_alone_has_the_last_inputs_and_misleads_one_first_splits_no_match_of_six() {
    one_that_alone_has_the_last_inputs_splits_nobody(6, &[OWN_CUT_LATE]);
}

#[test]
fn an_honest_removal_takes_as_long_as_before() {
    for (n_players, longest) in [(3, 131), (4, 132), (5, 133)] {
        for seed in 1..=5 {
            let outcome = play(n_players, seed, None, &[]);
            assert_eq!(outcome.trouble, None, "{n_players} players, seed {seed}");
            assert!(
                outcome.longest_freeze <= longest,
                "{n_players}: {outcome:?}"
            );
        }
    }
}

/// Two survivors lose each other for good while the crashed player is removed. Then each wants to
/// remove the other, and may find one of the last two to help. Both must not succeed.
#[test]
fn two_that_lose_each_other_do_not_each_win_a_removal() {
    for start in (240..340).step_by(20) {
        for pair in [[0, 1], [0, 3], [1, 2], [2, 3]] {
            let pairs = [pair];
            let outage = Some((&pairs[..], start..690));
            let trouble = play_with_outage(5, 1, None, &[], outage).trouble;
            let trouble = trouble.unwrap_or_default();
            assert!(!trouble.contains("SPLIT"), "{pair:?} at {start}: {trouble}");
        }
    }
}
