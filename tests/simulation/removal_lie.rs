//! One player lies while another one is removed (#1305).

use super::census::peer_dropped_key;
use super::harness::oracle::OracleFailure;
use super::harness::removal_lie::TWO_CUTS;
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
    let mut schedule = schedule(n_players, 60, 1.0, seed);
    let crashed = n_players - 1;
    for &to in misses {
        let (from, blocked) = (crashed, true);
        let block = ScheduleEvent::Block { from, to, blocked };
        schedule.events.push((194, block));
    }
    let kill = ScheduleEvent::PeerKill { peer: crashed };
    schedule.events.push((200, kill));
    let liar = lie.as_ref().map(|lie| lie.liar);
    // A liar may tell itself another history. If the only one with the last inputs of the crashed
    // player hides them, the others play on without them.
    let mut ignored_history: Vec<_> = liar.into_iter().collect();
    if lie.as_ref().is_some_and(|lie| lie.lie == TWO_CUTS) {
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
        let text = format!("{failure:?}");
        if matches!(
            failure,
            OracleFailure::ConfirmedInputDivergence { .. } | OracleFailure::StateDivergence { .. }
        ) {
            trouble.push(format!(
                "SPLIT {}",
                text.chars().take(200).collect::<String>()
            ));
        }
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
/// sent too. Returns the lies that spoil the match, and why.
fn play_lies(n_players: usize, step: usize) -> Vec<String> {
    let survivors = n_players - 1;
    let mut spoiled = Vec::new();
    let names = removal_lie_names().into_iter();
    // The bare name of a message means that the liar never sends it.
    let silences = ["Prepare", "Report", "Backfill", "Commit", "Abort"];
    let silences = silences.into_iter().map(|kind| format!("Drop{kind}"));
    for (index, lie) in names.chain(silences).enumerate() {
        if index % step != 0 {
            continue;
        }
        let turn = index / step;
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

/// A pull request plays a sample, and the nightly run all.
const SAMPLE: usize = 9;

#[test]
fn four_players_play_on_whatever_one_says() {
    assert_eq!(play_lies(4, SAMPLE), [""; 0]);
}

#[test]
fn five_players_play_on_whatever_one_says() {
    assert_eq!(play_lies(5, SAMPLE), [""; 0]);
}

#[test]
#[ignore = "every lie; run nightly"]
fn nightly_four_players_play_on_whatever_one_says() {
    assert_eq!(play_lies(4, 1), [""; 0]);
}

#[test]
#[ignore = "every lie; run nightly"]
fn nightly_five_players_play_on_whatever_one_says() {
    assert_eq!(play_lies(5, 1), [""; 0]);
}

/// Two survivors must both vote, so one can always block the removal. No rule can change that
/// (`RemovalCertificateAgreement_TwoSurvivorsOneVote.cfg`). But most lies do no harm.
#[test]
#[ignore = "every lie; run nightly"]
fn nightly_three_players_never_split_and_most_lies_do_no_harm() {
    let spoiled = play_lies(3, 1);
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
                let lie = RemovalLieOptions {
                    liar,
                    victims: vec![misled],
                    lie: TWO_CUTS.to_owned(),
                    truth_too: false,
                };
                let honest: Vec<_> = (0..survivors).filter(|it| *it != liar).collect();
                let outcome = play(n_players, 1, Some(lie), &honest);
                let trouble = outcome.trouble.unwrap_or_default();
                assert_eq!(trouble, "", "{n_players} players, {liar} misled {misled}");
            }
        }
    }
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
