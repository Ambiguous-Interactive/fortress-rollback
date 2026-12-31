use super::*;

#[test]
fn removal_certificate_quorum_is_a_majority_of_the_pre_removal_epoch() {
    // (participants, pre-removal epoch, witnesses needed)
    for (participants, quorum) in [
        (0, 1),
        (1, 1),  // N=2 one-survivor exception
        (2, 2),  // 2 of 3
        (3, 3),  // 3 of 4 (was 2: an even split certified both halves)
        (4, 3),  // 3 of 5
        (5, 4),  // 4 of 6
        (6, 4),  // 4 of 7
        (7, 5),  // 5 of 8
        (15, 9), // 9 of 16
    ] {
        assert_eq!(
            removal_certificate_quorum(participants),
            quorum,
            "participants {participants}"
        );
        if participants >= 2 {
            let epoch = participants + 1;
            assert!(quorum * 2 > epoch, "strict majority of epoch {epoch}");
            assert!(quorum <= participants, "reachable without the target");
        }
    }
    assert_eq!(removal_certificate_quorum(usize::MAX), usize::MAX / 2 + 1);
}

#[test]
fn fallback_coordinator_is_the_first_survivor_after_the_coordinator() {
    assert_eq!(fallback_coordinator(&[0, 1, 2]), Some(1));
    assert_eq!(fallback_coordinator(&[3, 7]), Some(7));
    assert_eq!(fallback_coordinator(&[3]), None);
    assert_eq!(fallback_coordinator(&[]), None);
}

#[test]
fn effective_coordinator_prefers_the_acting_authority() {
    assert_eq!(effective_coordinator(Some(2), Some(0)), Some(2));
    assert_eq!(effective_coordinator(None, Some(0)), Some(0));
    assert_eq!(effective_coordinator(Some(2), None), Some(2));
    assert_eq!(effective_coordinator(None, None), None);
}

#[test]
fn backfill_plan_uses_one_kib_chunks_and_counts_the_inclusive_range() {
    let plan = backfill_plan(4, 1, Frame::new(0), Frame::new(9))
        .expect("a short range fits the chunk bound");
    assert_eq!(plan.input_width, 4);
    assert_eq!(plan.frame_width, 4);
    assert_eq!(plan.frames_per_chunk, 256);
    assert_eq!(plan.frame_count, 10);
    assert_eq!(plan.chunk_count, 1);

    // The ceiling is exact: one full chunk covers exactly 256 frames, and
    // frame 257 starts the second chunk.
    let exact = backfill_plan(4, 1, Frame::new(0), Frame::new(255))
        .expect("a full chunk needs no extra chunk");
    assert_eq!(exact.frame_count, 256);
    assert_eq!(exact.chunk_count, 1);
    let next = backfill_plan(4, 1, Frame::new(0), Frame::new(256))
        .expect("one frame past a full chunk needs a second chunk");
    assert_eq!(next.frame_count, 257);
    assert_eq!(next.chunk_count, 2);
}

#[test]
fn backfill_plan_splits_a_wide_frame_into_single_frame_chunks() {
    let plan = backfill_plan(1_024, 1, Frame::new(0), Frame::new(9))
        .expect("a wide input still fits the chunk index");
    assert_eq!(plan.frames_per_chunk, 1);
    assert_eq!(plan.frame_count, 10);
    assert_eq!(plan.chunk_count, 10);
}

#[test]
fn backfill_plan_rejects_a_zero_width_frame() {
    assert_eq!(
        backfill_plan(0, 1, Frame::new(0), Frame::new(0)),
        Err(DropAbortReason::ResourceLimit)
    );
    assert_eq!(
        backfill_plan(4, 0, Frame::new(0), Frame::new(0)),
        Err(DropAbortReason::ResourceLimit)
    );
}

fn attempt_with_buffered_grid() -> CoordinatedDropAttempt<()> {
    let operation = DropOperationId {
        coordinator: 0,
        coordinator_generation: 0,
        sequence: 1,
        target_set_digest: 0,
        participant_set_digest: 0,
        terminal_epoch: 0,
    };
    let chunk = DropBackfill {
        operation,
        donor: 1,
        range_start: Frame::new(0),
        chunk_index: 1,
        chunk_count: 2,
        start_frame: Frame::new(128),
        frame_count: 1,
        bytes: vec![0],
    };
    let now = web_time::Instant::now();
    CoordinatedDropAttempt {
        operation,
        target_addr: (),
        targets: Vec::new(),
        participants: vec![0, 1, 2],
        quorum: removal_certificate_quorum(3),
        local_participant: 0,
        held_at: Frame::new(127),
        phase: CoordinatedDropPhase::Backfill,
        reports: BTreeMap::new(),
        ready: ReadyTranscripts::default(),
        committed_acks: BTreeSet::new(),
        cut: Some(Frame::new(127)),
        pending_commit: None,
        backfill_chunks: BTreeMap::from([(1, chunk.clone())]),
        relayed_backfill: BTreeMap::from([(1, chunk)]),
        next_backfill_chunk: 2,
        expected_backfill_chunks: Some(2),
        expected_backfill_start: Some(Frame::new(0)),
        backfill_grid_source: Some(BackfillGridSource::Announced),
        backfill_donor: Some(1),
        donor_announcements: BTreeMap::new(),
        acting_coordinator: Some(2),
        coordinator_heard_at: None,
        started_at: now,
        trust: crate::sessions::coordinated_drop::RemovalTrust::default(),
    }
}

#[test]
fn reset_backfill_grid_clears_only_the_uninstalled_grid_identity() {
    let mut attempt = attempt_with_buffered_grid();
    reset_backfill_grid(&mut attempt);

    assert!(attempt.backfill_chunks.is_empty());
    assert!(attempt.relayed_backfill.is_empty());
    assert_eq!(attempt.next_backfill_chunk, 0);
    assert_eq!(attempt.expected_backfill_chunks, None);
    assert_eq!(attempt.expected_backfill_start, None);
    assert_eq!(attempt.backfill_grid_source, None);
    assert_eq!(attempt.backfill_donor, None);
    assert_eq!(attempt.operation.sequence, 1);
    assert_eq!(attempt.cut, Some(Frame::new(127)));
    assert_eq!(attempt.participants, vec![0, 1, 2]);
    assert_eq!(attempt.acting_coordinator, Some(2));
}

#[test]
fn backfill_plan_rejects_a_range_that_ends_before_it_starts() {
    assert_eq!(
        backfill_plan(4, 1, Frame::new(9), Frame::new(0)),
        Err(DropAbortReason::ResourceLimit)
    );
}

#[test]
fn a_full_journal_forgets_its_oldest_entry() {
    let mut journal = VecDeque::new();
    for entry in 1..=3 {
        remember(&mut journal, entry, 3);
    }
    assert_eq!(journal, [1, 2, 3]);
    remember(&mut journal, 4, 3);
    assert_eq!(journal, [2, 3, 4]);
}
