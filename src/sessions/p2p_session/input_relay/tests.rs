//! The rule for copies, checked over every case of one input and two versions.

use super::{chosen, supported, Late, Usage, BYTES_PER_SECOND};
use crate::Frame;
use smallvec::smallvec;
use std::time::Duration;
use web_time::Instant;

const TRUE_INPUT: &[u8] = &[0];
const FORGED: &[u8] = &[1];

/// Every way in which `machines` can each send one of two versions, or nothing: because they have no
/// copy, crashed, or their packets are lost.
fn all_offers(machines: usize) -> impl Iterator<Item = Vec<Option<&'static [u8]>>> {
    (0..3_usize.pow(machines as u32)).map(move |case| {
        (0..machines)
            .map(|machine| match case / 3_usize.pow(machine as u32) % 3 {
                0 => None,
                1 => Some(TRUE_INPUT),
                _ => Some(FORGED),
            })
            .collect()
    })
}

fn choose(offers: &[Option<&'static [u8]>]) -> Option<&'static [u8]> {
    let copies: Vec<_> = offers.iter().flatten().copied().collect();
    chosen(&copies, offers.len() < 2)
}

/// The author is honest, so every honest machine has the true input. One of the others lies.
#[test]
fn with_four_or_more_machines_one_liar_cannot_forge_an_input() {
    for others in 2..=6 {
        for liar in 0..others {
            for offers in all_offers(others) {
                let honest_are_true = offers
                    .iter()
                    .enumerate()
                    .all(|(machine, offer)| machine == liar || *offer != Some(FORGED));
                if honest_are_true {
                    assert_ne!(choose(&offers), Some(FORGED), "liar {liar}: {offers:?}");
                }
            }
        }
    }
}

/// The author keeps its input from the victim. Two honest copies are enough, whatever else arrives.
#[test]
fn two_honest_copies_end_the_wait_despite_a_liar_and_lost_votes() {
    for others in 2..=6 {
        for offers in all_offers(others) {
            let copies = |version| offers.iter().filter(|it| **it == Some(version)).count();
            if copies(TRUE_INPUT) >= 2 && copies(FORGED) < 2 {
                assert_eq!(choose(&offers), Some(TRUE_INPUT), "{offers:?}");
            }
            // An author that sent both versions around does not stop the match either.
            let enough = copies(TRUE_INPUT) >= 2 || copies(FORGED) >= 2;
            assert_eq!(choose(&offers).is_some(), enough, "{offers:?}");
        }
    }
}

/// With three machines no rule can do both: a victim sees the same messages if the author keeps its
/// input back, and if the author is slow and the third machine invents one. The match goes on.
#[test]
fn with_three_machines_the_only_copy_is_taken() {
    assert_eq!(choose(&[Some(TRUE_INPUT)]), Some(TRUE_INPUT));
    assert_eq!(choose(&[Some(FORGED)]), Some(FORGED));
    assert_eq!(choose(&[None]), None);
    // Not before the author had its time.
    assert_eq!(chosen(&[TRUE_INPUT], false), None);
}

#[test]
fn a_report_counts_up_to_the_frame_that_two_machines_saw() {
    let frames = |frames: [i32; 3]| frames.into_iter().map(Frame::new).collect();
    assert_eq!(supported(frames([5, 90, 7]), false), Some(Frame::new(7)));
    assert_eq!(supported(frames([5, 90, 7]), true), Some(Frame::new(90)));
    assert_eq!(supported(smallvec![Frame::new(5)], false), None);
    assert_eq!(supported(smallvec![], true), None);
}

/// Frames that trickle in do not hide that a player is behind.
#[test]
fn late_counts_until_the_first_missing_frame_arrives() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut late = Late::default();
    let mut by = |heard, now, have, want| {
        let by = late.by(at(heard), at(now), Frame::new(have), Frame::new(want));
        by.as_millis()
    };
    assert_eq!(by(0, 0, 9, 9), 0);
    assert_eq!(by(10, 10, 9, 20), 0);
    assert_eq!(by(200, 200, 19, 40), 190);
    // The peer says nothing at all, which is not the same as holding inputs back.
    assert_eq!(by(200, 900, 19, 90), 190);
    assert_eq!(by(910, 910, 20, 90), 0);
    assert_eq!(by(940, 940, 89, 95), 30);
    assert_eq!(by(950, 950, 95, 95), 0);
}

#[test]
fn the_usage_of_an_asker_fades_at_the_allowed_rate() {
    let start = Instant::now();
    let mut usage = Usage {
        bytes: 3 * BYTES_PER_SECOND,
        at: start,
    };
    usage.fade(start);
    assert_eq!(usage.bytes, 3 * BYTES_PER_SECOND);
    // Many short steps count as much as a long one, except for parts of a byte.
    for step in 1..=10_000 {
        usage.fade(start + Duration::from_micros(100) * step);
    }
    let left = usage.bytes.abs_diff(2 * BYTES_PER_SECOND);
    assert!(left <= 1000, "{left}");
    usage.fade(start + Duration::from_secs(2));
    assert!(usage.bytes.abs_diff(BYTES_PER_SECOND) <= 1000);
    usage.fade(start + Duration::from_secs(9));
    assert_eq!(usage.bytes, 0);
}
