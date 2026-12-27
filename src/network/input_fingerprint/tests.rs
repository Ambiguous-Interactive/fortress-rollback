//! Tests for the hash and for one link's comparison, without a session.

use super::*;
use std::hash::Hasher;

/// The 64 published values for the key `00..0f` and the messages `""`, `00`, `00 01`, and so on:
/// `vectors_sip64` in <https://github.com/veorq/SipHash/blob/master/vectors.h>.
const PUBLISHED: [u64; 64] = [
    0x726fdb47dd0e0e31,
    0x74f839c593dc67fd,
    0x0d6c8009d9a94f5a,
    0x85676696d7fb7e2d,
    0xcf2794e0277187b7,
    0x18765564cd99a68d,
    0xcbc9466e58fee3ce,
    0xab0200f58b01d137,
    0x93f5f5799a932462,
    0x9e0082df0ba9e4b0,
    0x7a5dbbc594ddb9f3,
    0xf4b32f46226bada7,
    0x751e8fbc860ee5fb,
    0x14ea5627c0843d90,
    0xf723ca908e7af2ee,
    0xa129ca6149be45e5,
    0x3f2acc7f57c29bdb,
    0x699ae9f52cbe4794,
    0x4bc1b3f0968dd39c,
    0xbb6dc91da77961bd,
    0xbed65cf21aa2ee98,
    0xd0f2cbb02e3b67c7,
    0x93536795e3a33e88,
    0xa80c038ccd5ccec8,
    0xb8ad50c6f649af94,
    0xbce192de8a85b8ea,
    0x17d835b85bbb15f3,
    0x2f2e6163076bcfad,
    0xde4daaaca71dc9a5,
    0xa6a2506687956571,
    0xad87a3535c49ef28,
    0x32d892fad841c342,
    0x7127512f72f27cce,
    0xa7f32346f95978e3,
    0x12e0b01abb051238,
    0x15e034d40fa197ae,
    0x314dffbe0815a3b4,
    0x027990f029623981,
    0xcadcd4e59ef40c4d,
    0x9abfd8766a33735c,
    0x0e3ea96b5304a7d0,
    0xad0c42d6fc585992,
    0x187306c89bc215a9,
    0xd4a60abcf3792b95,
    0xf935451de4f21df2,
    0xa9538f0419755787,
    0xdb9acddff56ca510,
    0xd06c98cd5c0975eb,
    0xe612a3cb9ecba951,
    0xc766e62cfcadaf96,
    0xee64435a9752fe72,
    0xa192d576b245165a,
    0x0a8787bf8ecb74b2,
    0x81b3e73d20b49b6f,
    0x7fa8220ba3b2ecea,
    0x245731c13ca42499,
    0xb78dbfaf3a8d83bd,
    0xea1ad565322a1a0b,
    0x60e61c23a3795013,
    0x6606d7e446282b93,
    0x6ca4ecb15c5f91e1,
    0x9f626da15c9625f3,
    0xe51b38608ef25f57,
    0x958a324ceb064572,
];

#[test]
fn sip_hash_matches_every_published_vector() {
    let key = u128::from_le_bytes(std::array::from_fn(|index| index as u8));
    let message: Vec<u8> = (0..64).collect();
    for (len, &expected) in PUBLISHED.iter().enumerate() {
        assert_eq!(sip_hash(key, &message[..len]), expected, "length {len}");
    }
}

/// The standard library has the same function under a deprecated name. This covers other keys, and
/// lengths past 255, where the stored length wraps.
#[test]
#[allow(deprecated)]
fn sip_hash_matches_the_standard_library() {
    let mut state = 1_u64;
    let mut next = || {
        state = state
            .wrapping_mul(0x5851_f42d_4c95_7f2d)
            .wrapping_add(0x1405_7b7e_f767_814f);
        state ^ state >> 29
    };
    for len in (0..40).chain([255, 256, 257, 300]) {
        let (k0, k1) = (next(), next());
        let message: Vec<u8> = (0..len).map(|_| next() as u8).collect();
        let mut reference = std::hash::SipHasher::new_with_keys(k0, k1);
        reference.write(&message);
        let key = u128::from(k1) << 64 | u128::from(k0);
        assert_eq!(sip_hash(key, &message), reference.finish(), "length {len}");
    }
}

const HISTORY: usize = 8;

fn status(frame: i32) -> ConnectionStatus {
    ConnectionStatus {
        last_frame: Frame::new(frame),
        ..ConnectionStatus::default()
    }
}

fn dropped(frame: i32) -> ConnectionStatus {
    ConnectionStatus {
        disconnected: true,
        ..status(frame)
    }
}

/// One end of the link between players 0 and 1. The players from 2 on are elsewhere.
fn end(players: usize, secret: u128) -> InputFingerprint {
    InputFingerprint::new(2..players, HISTORY, secret).unwrap()
}

/// Both ends of a started link.
fn link(players: usize) -> [InputFingerprint; 2] {
    let (mut a, mut b) = (end(players, 11), end(players, 7));
    a.set_peer_secret(b.local_secret());
    b.set_peer_secret(a.local_secret());
    assert!(a.start().is_empty() && b.start().is_empty());
    [a, b]
}

fn record(end: &mut InputFingerprint, player: usize, frame: i32, input: u8) {
    let mut message = Vec::new();
    message.extend_from_slice(&frame.to_le_bytes());
    message.extend_from_slice(&[player as u8, 0, 0, 0, input]);
    end.record(player, Frame::new(frame), &message);
}

/// Sends `from`'s claim to `to` and compares it there.
fn exchange(
    from: &InputFingerprint,
    to: &mut InputFingerprint,
    statuses: &[ConnectionStatus],
) -> Option<Frame> {
    to.receive(from.claim(statuses).expect("a claim"), statuses);
    to.compare()
}

#[test]
fn two_machines_have_nothing_to_compare() {
    assert!(InputFingerprint::new(2..2, HISTORY, 1).is_none());
}

#[test]
fn a_different_input_is_found_with_the_first_claim_that_covers_it() {
    let [mut a, mut b] = link(3);
    for frame in 0..4 {
        record(&mut a, 2, frame, 5);
        record(&mut b, 2, frame, if frame == 2 { 6 } else { 5 });
        let statuses = [status(9), status(9), status(frame)];
        let expected = (frame == 2).then(|| Frame::new(2));
        assert_eq!(exchange(&a, &mut b, &statuses), expected, "frame {frame}");
        assert_eq!(exchange(&b, &mut a, &statuses), expected, "frame {frame}");
    }
    // A second lie is a new difference, although the first one lasts.
    record(&mut a, 2, 4, 1);
    record(&mut b, 2, 4, 2);
    let statuses = [status(9), status(9), status(4)];
    assert_eq!(exchange(&a, &mut b, &statuses), Some(Frame::new(4)));
}

/// The same bytes count differently for another frame or player.
#[test]
fn swapped_inputs_are_different_inputs() {
    let [mut a, mut b] = link(4);
    for (player, frame, to_a, to_b) in [(2, 0, 1, 2), (2, 1, 2, 1), (3, 0, 3, 3), (3, 1, 3, 3)] {
        record(&mut a, player, frame, to_a);
        record(&mut b, player, frame, to_b);
    }
    let statuses = [status(9), status(9), status(1), status(1)];
    assert_eq!(exchange(&a, &mut b, &statuses), Some(Frame::new(1)));

    let [mut a, mut b] = link(4);
    for (player, to_a, to_b) in [(2, 1, 2), (3, 2, 1)] {
        record(&mut a, player, 0, to_a);
        record(&mut b, player, 0, to_b);
    }
    let statuses = [status(9), status(9), status(0), status(0)];
    assert_eq!(exchange(&a, &mut b, &statuses), Some(Frame::new(0)));
}

#[test]
fn a_claim_waits_for_late_inputs_and_newer_claims_do_not_replace_it() {
    let [mut a, mut b] = link(3);
    for frame in 0..5 {
        record(&mut a, 2, frame, 1);
    }
    let at = |frame| [status(9), status(9), status(frame)];
    b.receive(a.claim(&at(1)).unwrap(), &at(1));
    b.receive(a.claim(&at(4)).unwrap(), &at(4));
    record(&mut b, 2, 0, 1);
    assert_eq!(b.compare(), None);
    record(&mut b, 2, 1, 9);
    assert_eq!(b.compare(), Some(Frame::new(1)), "the claim about frame 1");
}

#[test]
fn an_old_or_repeated_claim_is_ignored() {
    let [mut a, mut b] = link(3);
    record(&mut a, 2, 0, 1);
    record(&mut b, 2, 0, 1);
    let at = |frame| [status(9), status(9), status(frame)];
    let old = a.claim(&at(0)).unwrap();
    record(&mut a, 2, 1, 1);
    record(&mut b, 2, 1, 2);
    assert_eq!(exchange(&a, &mut b, &at(1)), Some(Frame::new(1)));
    let other = Claim {
        sum: old.sum ^ 1,
        ..old
    };
    for claim in [old, other] {
        b.receive(claim, &at(0));
        b.receive(claim, &at(1));
        assert_eq!(b.compare(), None);
    }
}

/// Survivors may hold different last inputs of a removed player, and learn of the removal at
/// different times.
#[test]
fn a_removed_player_is_left_out_and_the_others_still_count() {
    let [mut a, mut b] = link(4);
    for frame in 0..3 {
        record(&mut a, 2, frame, 1);
        record(&mut b, 2, frame, 1);
        record(&mut a, 3, frame, 1);
        if frame < 2 {
            record(&mut b, 3, frame, 1);
        }
    }
    let both = [status(9), status(9), status(2), status(2)];
    assert_eq!(
        exchange(&a, &mut b, &both),
        None,
        "frame 2 of player 3 never arrives"
    );
    let left = [status(9), status(9), status(2), dropped(1)];
    assert_eq!(exchange(&a, &mut b, &left), None);
    record(&mut a, 2, 3, 1);
    record(&mut b, 2, 3, 2);
    let left = [status(9), status(9), status(3), dropped(1)];
    assert_eq!(exchange(&a, &mut b, &left), Some(Frame::new(3)));
    let nobody = [status(9), status(9), dropped(3), dropped(1)];
    assert_eq!(a.claim(&nobody), None, "two machines remain");
}

#[test]
fn a_claim_is_left_out_when_a_status_names_an_input_that_was_not_hashed() {
    let [mut a, _] = link(3);
    let at = |frame| [status(9), status(9), status(frame)];
    assert_eq!(a.claim(&at(-1)), None, "nothing to say yet");
    for frame in 3..20 {
        record(&mut a, 2, frame, 1);
    }
    assert_eq!(a.claim(&at(20)), None);
    assert!(a.claim(&at(19)).is_some());
    assert!(a.claim(&at(12)).is_some(), "the oldest of {HISTORY} frames");
    assert_eq!(a.claim(&at(11)), None);
    assert_eq!(a.claim(&[status(9), status(9)]), None, "too few statuses");
}

#[test]
fn a_claim_older_than_the_history_is_dropped() {
    let [mut a, mut b] = link(3);
    record(&mut a, 2, 0, 1);
    let at = |frame| [status(9), status(9), status(frame)];
    b.receive(a.claim(&at(0)).unwrap(), &at(0));
    for frame in 0..20 {
        record(&mut b, 2, frame, 1);
    }
    assert_eq!(b.compare(), None);
    for frame in 1..20 {
        record(&mut a, 2, frame, 1);
    }
    assert_eq!(
        exchange(&a, &mut b, &at(19)),
        None,
        "the next claim still counts"
    );
}

/// Without a key a claim says nothing, so there is none.
#[test]
fn a_link_without_a_secret_stays_off() {
    for (ours, theirs) in [(0, 7), (7, 0), (0, 0)] {
        let mut end = end(3, ours);
        end.set_peer_secret(theirs);
        end.start();
        record(&mut end, 2, 0, 1);
        let statuses = [status(9), status(9), status(0)];
        assert_eq!(end.claim(&statuses), None);
        end.receive(Claim { sum: 1, starts: 0 }, &statuses);
        assert_eq!(end.compare(), None);
    }
}

#[test]
fn both_secrets_decide_the_value() {
    let claim = |ours, theirs| {
        let mut end = end(3, ours);
        end.set_peer_secret(theirs);
        end.start();
        record(&mut end, 2, 0, 1);
        end.claim(&[status(9), status(9), status(0)]).unwrap()
    };
    assert_eq!(claim(5, 9), claim(9, 5));
    assert_ne!(claim(5, 9), claim(5, 10));
    assert_ne!(claim(5, 9), claim(6, 9));
}

/// Inputs of a third player can arrive before this link's handshake ends. The peer hashes them, so
/// this side must too.
#[test]
fn inputs_from_before_the_key_are_returned_for_recording() {
    let (mut a, mut b) = (end(3, 11), end(3, 7));
    a.set_peer_secret(7);
    b.set_peer_secret(11);
    b.start();
    for frame in 2..5 {
        record(&mut a, 2, frame, 1);
        record(&mut b, 2, frame, 1);
    }
    let at = |frame| [status(9), status(9), status(frame)];
    assert_eq!(a.claim(&at(4)), None);
    assert_eq!(a.start(), [(2, Frame::new(2), Frame::new(4))]);
    for frame in 2..5 {
        record(&mut a, 2, frame, 1);
    }
    assert_eq!(a.claim(&at(4)), b.claim(&at(4)));
}

#[test]
fn a_gap_ends_the_comparison_instead_of_blaming_somebody() {
    let [mut a, mut b] = link(3);
    for frame in [0, 1, 3] {
        record(&mut a, 2, frame, 1);
    }
    for frame in 0..4 {
        record(&mut b, 2, frame, 1);
    }
    let statuses = [status(9), status(9), status(3)];
    assert_eq!(a.claim(&statuses), None);
    a.receive(b.claim(&statuses).unwrap(), &statuses);
    assert_eq!(a.compare(), None);
}

#[cfg(feature = "hot-join")]
#[test]
fn a_joiner_and_a_player_who_was_there_agree_and_then_find_a_lie() {
    let (mut old, mut joiner) = (end(3, 11), end(3, 7));
    old.expect_late_start();
    joiner.expect_late_start();
    for frame in 0..10 {
        record(&mut old, 2, frame, 1);
    }
    old.set_peer_secret(7);
    joiner.set_peer_secret(11);
    assert!(
        old.start().is_empty(),
        "the joiner does not have them either"
    );
    joiner.start();
    let at = |frame| [status(20), status(20), status(frame)];
    for frame in 10..14 {
        record(&mut old, 2, frame, 1);
        // The joiner's stream begins later than the other end's.
        if frame > 10 {
            record(&mut joiner, 2, frame, if frame == 13 { 2 } else { 1 });
            let expected = (frame == 13).then(|| Frame::new(13));
            assert_eq!(exchange(&old, &mut joiner, &at(frame)), expected);
            assert_eq!(exchange(&joiner, &mut old, &at(frame)), expected);
        }
    }
}

/// The two ends give a slot to its next player at different times.
#[cfg(feature = "hot-join")]
#[test]
fn a_reused_slot_does_not_count_its_former_player() {
    let [mut a, mut b] = link(4);
    for frame in 0..3 {
        for end in [&mut a, &mut b] {
            record(end, 2, frame, 1);
        }
        record(&mut a, 3, frame, 1);
    }
    let old = [status(9), status(9), status(2), status(2)];
    b.receive(a.claim(&old).unwrap(), &old);
    a.restart_player(3);
    let at = |frame| [status(9), status(9), status(2), status(frame)];
    assert_eq!(a.claim(&at(5)), None, "no input of the new player yet");
    record(&mut a, 3, 6, 4);
    b.receive(a.claim(&at(6)).unwrap(), &at(6));
    assert_eq!(b.compare(), None);
    b.restart_player(3);
    record(&mut b, 3, 6, 4);
    assert_eq!(exchange(&a, &mut b, &at(6)), None);
    record(&mut a, 3, 7, 4);
    record(&mut b, 3, 7, 5);
    assert_eq!(exchange(&a, &mut b, &at(7)), Some(Frame::new(7)));
}

/// The new player's frames may overlap those of the old one, whose last inputs were cut off.
#[cfg(feature = "hot-join")]
#[test]
fn a_packet_from_before_a_slot_was_reused_is_ignored() {
    let [mut a, mut b] = link(4);
    let at = |frame| [status(9), status(9), status(frame), status(frame)];
    for end in [&mut a, &mut b] {
        for frame in 0..5 {
            record(end, 2, frame, 1);
            record(end, 3, frame, 1);
        }
    }
    let delayed = a.claim(&at(4)).unwrap();
    assert_eq!(exchange(&a, &mut b, &at(4)), None);
    for end in [&mut a, &mut b] {
        end.restart_player(3);
        for frame in 3..5 {
            record(end, 3, frame, 7);
        }
    }
    assert_eq!(a.claim(&at(2)), None, "not the old player's inputs");
    b.receive(delayed, &at(4));
    assert_eq!(b.compare(), None);
    assert_eq!(exchange(&a, &mut b, &at(4)), None);

    record(&mut a, 2, 5, 1);
    record(&mut b, 2, 5, 2);
    record(&mut a, 3, 5, 7);
    record(&mut b, 3, 5, 7);
    assert_eq!(exchange(&a, &mut b, &at(5)), Some(Frame::new(5)));
}

/// The new player's first frames are below the last compared one of the old player.
#[cfg(feature = "hot-join")]
#[test]
fn the_first_inputs_in_a_reused_slot_are_compared() {
    let [mut a, mut b] = link(3);
    let at = |frame| [status(9), status(9), status(frame)];
    for end in [&mut a, &mut b] {
        for frame in 0..5 {
            record(end, 2, frame, 1);
        }
    }
    assert_eq!(exchange(&a, &mut b, &at(4)), None);
    a.restart_player(2);
    b.restart_player(2);
    record(&mut a, 2, 3, 1);
    record(&mut b, 2, 3, 2);
    assert_eq!(exchange(&a, &mut b, &at(3)), Some(Frame::new(3)));
}

/// On the link of a joiner the expected difference depends on which players it counts.
#[cfg(feature = "hot-join")]
#[test]
fn a_joiners_link_expects_another_difference_after_a_removal() {
    let [mut old, mut joiner] = link(4);
    old.expect_late_start();
    joiner.expect_late_start();
    for frame in 0..6 {
        for player in [2, 3] {
            record(&mut old, player, frame, 1);
            if frame >= 3 {
                record(&mut joiner, player, frame, 1);
            }
        }
    }
    let both = [status(9), status(9), status(4), status(4)];
    let left = [status(9), status(9), status(5), dropped(4)];
    assert_eq!(exchange(&old, &mut joiner, &both), None);
    assert_eq!(exchange(&old, &mut joiner, &left), None);
    record(&mut old, 2, 6, 1);
    record(&mut joiner, 2, 6, 2);
    let left = [status(9), status(9), status(6), dropped(4)];
    assert_eq!(exchange(&old, &mut joiner, &left), Some(Frame::new(6)));
}

/// A slot can be used again after an earlier join. The two ends of the earlier joiner's link had
/// counted different inputs of the slot's old player.
#[cfg(feature = "hot-join")]
#[test]
fn a_joiners_link_expects_another_difference_after_a_slot_was_reused() {
    let [mut old, mut joiner] = link(4);
    old.expect_late_start();
    joiner.expect_late_start();
    for frame in 0..5 {
        for player in [2, 3] {
            record(&mut old, player, frame, 1);
            if frame >= 3 {
                record(&mut joiner, player, frame, 1);
            }
        }
    }
    let at = |frame| [status(9), status(9), status(frame), status(frame)];
    assert_eq!(exchange(&old, &mut joiner, &at(4)), None);
    for end in [&mut old, &mut joiner] {
        end.restart_player(3);
        record(end, 2, 5, 1);
        record(end, 3, 5, 1);
    }
    assert_eq!(exchange(&old, &mut joiner, &at(5)), None);
    record(&mut old, 2, 6, 1);
    record(&mut joiner, 2, 6, 2);
    record(&mut old, 3, 6, 1);
    record(&mut joiner, 3, 6, 1);
    assert_eq!(exchange(&old, &mut joiner, &at(6)), Some(Frame::new(6)));
}

/// The tag uses the inverted key, so it is no hash of an input. Both ends of a link change
/// together, so only a fixed value shows it. A separate SipHash program computed it.
#[test]
fn a_reused_slot_has_a_tag_of_its_own() {
    let mut link = end(4, 1);
    let player = link.players.iter_mut().find(|it| it.player == 3).unwrap();
    player.first = Frame::new(50);
    let key = u128::from_le_bytes(std::array::from_fn(|index| index as u8));
    assert_eq!(player.start_tag(key), 0, "the slot's first player");
    player.reused = true;
    assert_eq!(player.start_tag(key), 0x67102956);
}
