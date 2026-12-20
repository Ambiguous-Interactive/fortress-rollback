use super::*;

/// The same converged history yields one token. A survivor that froze a
/// slot high and then converged lower ends with the same single term as a
/// survivor that recorded the lower boundary directly; the fold is
/// order-independent, so map iteration order cannot change the token.
#[kani::proof]
#[kani::unwind(64)]
fn proof_checksum_basis_same_converged_history_same_token() {
    let low: i32 = kani::any();
    let high: i32 = kani::any();
    let frame: i32 = kani::any();
    kani::assume((0..=3).contains(&low));
    kani::assume(low < high && high <= 4);
    kani::assume(high <= frame && frame <= 4);

    assert_eq!(
        freeze_action(Some(Frame::new(high)), Frame::new(low), Frame::NULL),
        FreezeAction::Insert(Frame::new(low))
    );
    assert_eq!(
        freeze_action(Some(Frame::new(low)), Frame::new(low), Frame::NULL),
        FreezeAction::Ignore
    );

    let late = [
        (PlayerHandle::new(1), Frame::new(low)),
        (PlayerHandle::new(2), Frame::new(low)),
    ];
    let direct = [
        (PlayerHandle::new(2), Frame::new(low)),
        (PlayerHandle::new(1), Frame::new(low)),
    ];
    assert_eq!(
        fold_token(0, Frame::NULL, late, Frame::new(frame)),
        fold_token(0, Frame::NULL, direct, Frame::new(frame))
    );
}

/// A lower boundary replaces the slot's term instead of accumulating it.
#[kani::proof]
#[kani::unwind(64)]
fn proof_checksum_basis_lower_boundary_replaces_term() {
    let low: i32 = kani::any();
    let high: i32 = kani::any();
    let frame: i32 = kani::any();
    kani::assume((0..=3).contains(&low));
    kani::assume(low < high && high <= 4);
    kani::assume(high <= frame && frame <= 4);

    assert_eq!(
        freeze_action(Some(Frame::new(high)), Frame::new(low), Frame::NULL),
        FreezeAction::Insert(Frame::new(low))
    );
    let handle = PlayerHandle::new(1);
    let low_token = fold_token(
        0,
        Frame::NULL,
        [(handle, Frame::new(low))],
        Frame::new(frame),
    );
    let high_token = fold_token(
        0,
        Frame::NULL,
        [(handle, Frame::new(high))],
        Frame::new(frame),
    );
    assert_ne!(low_token, high_token);
}

/// An equal or higher re-detection is idempotent: the slot's term stays.
#[kani::proof]
#[kani::unwind(4)]
fn proof_checksum_basis_higher_or_equal_redetection_idempotent() {
    let low: i32 = kani::any();
    let high: i32 = kani::any();
    kani::assume((0..=3).contains(&low));
    kani::assume(low <= high && high <= 4);

    assert_eq!(
        freeze_action(Some(Frame::new(low)), Frame::new(high), Frame::NULL),
        FreezeAction::Ignore
    );
    assert_eq!(
        freeze_action(Some(Frame::new(low)), Frame::new(low), Frame::NULL),
        FreezeAction::Ignore
    );
}

/// A boundary above the frame does not contribute to that frame's token.
#[kani::proof]
#[kani::unwind(64)]
fn proof_checksum_basis_token_unchanged_below_boundary() {
    let floor: i32 = kani::any();
    let frame: i32 = kani::any();
    kani::assume((1..=4).contains(&floor));
    kani::assume((0..floor).contains(&frame));

    let handle = PlayerHandle::new(1);
    assert_eq!(
        fold_token(
            0,
            Frame::NULL,
            [(handle, Frame::new(floor))],
            Frame::new(frame)
        ),
        Some(0)
    );
    assert_eq!(fold_token(0, Frame::NULL, [], Frame::new(frame)), Some(0));
}

/// Adopting a snapshot basis preserves retained per-frame tokens and the
/// adopted base above the snapshot frame.
///
/// The nonempty-event copy is covered by the Rust test
/// `adopting_a_snapshot_basis_preserves_tokens_above_the_snapshot_frame`;
/// the Kani budget does not support the BTreeMap collect for symbolic event
/// lists, so this harness uses the empty map and checks the retained token
/// and base paths.
#[kani::proof]
#[kani::unwind(4)]
fn proof_checksum_basis_adopt_preserves_tokens_above_snapshot() {
    let base: u64 = kani::any();
    let fold: i32 = kani::any();
    kani::assume((0..=2).contains(&fold));

    let mut tracker = ChecksumBasisTracker::default();
    tracker.history_tokens.insert(Frame::new(3), Some(7));
    tracker.adopt(&ChecksumBasis {
        base,
        floor: Frame::new(fold),
        events: Vec::new(),
    });

    assert_eq!(tracker.history_token_for(Frame::new(3)), Some(7));
    assert_eq!(tracker.token_at(Frame::new(4)), Some(base));
}
