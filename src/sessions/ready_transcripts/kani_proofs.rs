use super::*;

/// A count decision always has either an authority reporter or a matching
/// lock. This is the admission rule stated without any collection state.
#[kani::proof]
fn proof_ready_admission_count_requires_authority_or_lock() {
    let locked: Option<u64> = kani::any();
    let reported: u64 = kani::any();
    let authority: bool = kani::any();

    match ready_admission(locked, reported, authority) {
        Admission::Count => {
            assert!(
                authority || locked == Some(reported),
                "only an authority or a matching lock may count"
            );
        },
        Admission::Provisional => {
            assert!(!authority, "an authority never stays provisional");
            assert!(locked.is_none(), "a locked digest never stays provisional");
        },
        Admission::Conflict => {
            assert!(
                locked.is_some_and(|expected| expected != reported),
                "conflict requires a differing locked digest"
            );
        },
    }
}

/// A non-authority report cannot lock the digest or count. The provisional
/// map is the only state it may create.
#[kani::proof]
#[kani::unwind(4)]
fn proof_ready_transcripts_provisional_never_counts() {
    let cut = Frame::new(0);
    let digest: u64 = kani::any();
    let mut ready = ReadyTranscripts::default();

    let result = ready.admit(1, cut, digest, false);

    assert!(
        result.is_ok(),
        "a fresh digest accepts a provisional report"
    );
    assert_eq!(
        ready.digest(),
        None,
        "a non-authority cannot lock the digest"
    );
    assert_eq!(ready.count(), 0, "a provisional report never counts");
    assert!(!ready.is_counted(1));
}

/// Promotion counts exactly the provisional reports whose digest matches
/// the established lock; a mismatch is discarded (the #529 regression).
///
/// The three BTree collections hold at most one entry here, so their drop
/// and navigation loops unroll three times and the loop assertion fires at
/// `#[kani::unwind(4)]`. The default bound of eight makes CBMC explore
/// redundant deallocation paths and exceeds the per-proof timeout on CI;
/// four keeps the same symbolic property tractable.
#[kani::proof]
#[kani::unwind(4)]
fn proof_ready_transcripts_promotion_requires_matching_digest() {
    let cut = Frame::new(0);
    let provisional_digest: u64 = kani::any();
    let locked_digest: u64 = kani::any();
    let mut ready = ReadyTranscripts::default();

    assert!(ready.admit(1, cut, provisional_digest, false).is_ok());
    assert_eq!(ready.digest(), None);
    assert_eq!(ready.count(), 0);

    assert_eq!(ready.lock_digest(cut, locked_digest), Ok(true));

    assert_eq!(ready.digest(), Some(locked_digest));
    assert_eq!(
        ready.is_counted(1),
        provisional_digest == locked_digest,
        "the provisional report counts only when its digest matches the lock"
    );
    assert_eq!(
        ready.has_locked_transcript(1),
        provisional_digest == locked_digest,
        "a mismatching provisional report is discarded, not relabeled"
    );

    let other_cut = Frame::new(1);
    assert_eq!(
        ready.admit(1, other_cut, locked_digest, true),
        Err(ReadyConflict),
        "a matching digest under another cut cannot count"
    );
    assert_eq!(
        ready.count(),
        usize::from(provisional_digest == locked_digest),
        "a wrong-cut report leaves the counted set unchanged"
    );
}
