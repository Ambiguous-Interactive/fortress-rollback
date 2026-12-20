use super::*;

/// Lowering a slot below an adopted fold floor folds the new term and must
/// remove the superseded explicit boundary; otherwise the token counts both
/// terms (review finding on the extraction).
#[test]
fn folding_a_lowered_boundary_removes_the_explicit_slot() {
    let handle = PlayerHandle::new(1);
    let mut tracker = ChecksumBasisTracker {
        fold_floor: Frame::new(4),
        ..ChecksumBasisTracker::default()
    };
    tracker.freeze_floors.insert(handle, Frame::new(6));

    tracker.record_freeze(handle, Frame::new(3));

    assert!(
        !tracker.freeze_floors.contains_key(&handle),
        "the superseded explicit boundary must be removed"
    );
    assert_eq!(
        tracker.token_at(Frame::new(6)),
        Some(checksum_freeze_floor_term(Frame::new(3), handle)),
        "the token must count only the folded term"
    );
}

/// The pre-#563 token was an additive multiset of every applied rewrite
/// floor. Two survivors that converged to the same single boundary kept
/// different tokens forever (the #562 false negative); the converged fold
/// must differ from that legacy multiset.
#[test]
fn old_additive_floor_multiset_diverges_from_converged_token() {
    let handle = PlayerHandle::new(1);
    let low = Frame::new(5);
    let high = Frame::new(9);
    let converged = fold_token(0, Frame::NULL, [(handle, low)], Frame::new(10))
        .expect("a conforming frame has a token");
    let legacy = checksum_freeze_floor_term(high, handle)
        .wrapping_add(checksum_freeze_floor_term(low, handle));
    assert_ne!(
        converged, legacy,
        "the legacy floor multiset must not equal the converged single-term token"
    );
}
