use super::*;

#[test]
fn non_authority_report_stays_provisional_until_the_digest_locks() {
    let cut = Frame::new(10);
    let mut ready = ReadyTranscripts::default();

    assert_eq!(ready.admit(3, cut, 7, false), Ok(true));
    assert_eq!(ready.digest(), None);
    assert!(!ready.is_counted(3));
    assert!(!ready.has_locked_transcript(3));

    assert_eq!(ready.lock_digest(cut, 7), Ok(true));
    assert_eq!(ready.digest(), Some(7));
    assert!(ready.is_counted(3));
    assert!(ready.transcript_matches(3, cut, 7));
}

#[test]
fn mismatching_provisional_report_is_discarded_on_lock() {
    let cut = Frame::new(10);
    let mut ready = ReadyTranscripts::default();

    assert_eq!(ready.admit(3, cut, 7, false), Ok(true));
    assert_eq!(ready.lock_digest(cut, 8), Ok(true));

    assert_eq!(ready.digest(), Some(8));
    assert!(!ready.is_counted(3));
    assert!(!ready.has_locked_transcript(3));
}

#[test]
fn non_authority_report_conflicts_with_a_different_locked_digest() {
    let cut = Frame::new(10);
    let mut ready = ReadyTranscripts::default();
    assert_eq!(ready.lock_digest(cut, 8), Ok(true));

    assert_eq!(ready.admit(3, cut, 7, false), Err(ReadyConflict));
    assert_eq!(ready.digest(), Some(8));
    assert!(!ready.is_counted(3));

    assert_eq!(ready.admit(0, cut, 8, true), Ok(true));
    assert!(ready.is_counted(0));
}

#[test]
fn a_matching_digest_under_another_cut_is_a_conflict() {
    let cut = Frame::new(10);
    let other_cut = Frame::new(11);
    let mut ready = ReadyTranscripts::default();
    assert_eq!(ready.lock_digest(cut, 7), Ok(true));

    assert_eq!(ready.lock_digest(other_cut, 7), Err(ReadyConflict));
    assert_eq!(ready.locked_cut(), Some(cut));
    assert_eq!(ready.admit(3, other_cut, 7, true), Err(ReadyConflict));
    assert_eq!(ready.admit(3, other_cut, 7, false), Err(ReadyConflict));
    assert_eq!(ready.count(), 0);
    assert_eq!(ready.adopt_digest(other_cut, 7), Err(ReadyConflict));
    assert_eq!(ready.locked_cut(), Some(cut));
}

#[test]
fn conflicting_retry_for_one_participant_is_a_conflict() {
    let cut = Frame::new(10);
    let mut ready = ReadyTranscripts::default();
    assert_eq!(ready.admit(3, cut, 7, false), Ok(true));
    assert_eq!(ready.admit(3, cut, 8, false), Err(ReadyConflict));
    assert!(!ready.is_counted(3));

    assert_eq!(ready.lock_digest(cut, 7), Ok(true));
    assert!(ready.is_counted(3));
    assert_eq!(ready.admit(3, cut, 8, false), Err(ReadyConflict));
}

#[test]
fn transcript_before_the_lock_is_a_conflict_and_never_counts() {
    let cut = Frame::new(10);
    let mut ready = ReadyTranscripts::default();

    assert_eq!(ready.record_locked(3, cut, 7), Err(ReadyConflict));
    assert_eq!(ready.count(), 0);
    assert!(!ready.has_locked_transcript(3));
}

#[test]
fn adopted_commit_digest_does_not_promote_provisional_reports() {
    let cut = Frame::new(10);
    let mut ready = ReadyTranscripts::default();
    assert_eq!(ready.admit(3, cut, 7, false), Ok(true));
    assert_eq!(ready.adopt_digest(cut, 7), Ok(true));
    assert_eq!(ready.digest(), Some(7));
    assert!(
        !ready.is_counted(3),
        "the commit path defers promotion to the Ready reconciliation"
    );

    assert_eq!(ready.record_locked(1, cut, 7), Ok(true));
    assert!(ready.is_counted(1));
    assert_eq!(ready.record_locked(1, cut, 7), Ok(false));
    assert_eq!(ready.count(), 1);
    assert_eq!(ready.record_locked(2, cut, 9), Err(ReadyConflict));
}

#[test]
fn resync_counts_only_matching_digests_and_rejects_a_foreign_cut() {
    let cut = Frame::new(10);
    let mut ready =
        ReadyTranscripts::from_parts(Some((cut, 7)), [(1, cut, 7), (2, cut, 9)], [], []);

    assert_eq!(ready.resync_counted(cut), Ok(()));
    assert!(ready.is_counted(1));
    assert!(!ready.is_counted(2));

    assert_eq!(
        ready.resync_counted(Frame::new(11)),
        Err(ReadyConflict),
        "a locked transcript for another cut conflicts with the selected cut"
    );
}

#[test]
fn locked_transcripts_are_exposed_in_participant_order() {
    let cut = Frame::new(10);
    let ready =
        ReadyTranscripts::from_parts(Some((cut, 7)), [(3, cut, 7), (1, cut, 7)], [], [1, 3]);

    assert_eq!(
        ready.locked_transcripts().collect::<Vec<_>>(),
        vec![(1, cut, 7), (3, cut, 7)]
    );
    assert_eq!(ready.count(), 2);
}

// Methods that only tests call. They live here because the package leaves this file out (#1269).

impl ReadyTranscripts {
    /// The established cut, if any.
    pub(crate) const fn locked_cut(&self) -> Option<Frame> {
        match self.lock {
            Some(lock) => Some(lock.cut),
            None => None,
        }
    }

    /// Whether any report has been locked against the digest.
    pub(crate) fn locked_is_empty(&self) -> bool {
        self.locked.is_empty()
    }

    /// Whether one participant's locked transcript matches this cut and digest.
    pub(crate) fn transcript_matches(&self, participant: u16, cut: Frame, digest: u64) -> bool {
        self.locked
            .get(&participant)
            .is_some_and(|transcript| transcript.cut() == cut && transcript.digest() == digest)
    }

    /// Builds arbitrary test fixtures, including the pre-extraction
    /// inconsistent shapes the regression tests pin.
    pub(crate) fn from_parts(
        lock: Option<(Frame, u64)>,
        locked: impl IntoIterator<Item = (u16, Frame, u64)>,
        provisional: impl IntoIterator<Item = (u16, Frame, u64)>,
        counted: impl IntoIterator<Item = u16>,
    ) -> Self {
        Self {
            lock: lock.map(|(cut, digest)| LockedDigest { cut, digest }),
            locked: locked
                .into_iter()
                .map(|(participant, cut, digest)| (participant, ReadyTranscript::new(cut, digest)))
                .collect(),
            provisional: provisional
                .into_iter()
                .map(|(participant, cut, digest)| (participant, ReadyTranscript::new(cut, digest)))
                .collect(),
            counted: counted.into_iter().collect(),
        }
    }

    /// Overrides the lock for tests that stage a partial attempt.
    pub(crate) fn set_lock_for_test(&mut self, lock: Option<(Frame, u64)>) {
        self.lock = lock.map(|(cut, digest)| LockedDigest { cut, digest });
    }
}
