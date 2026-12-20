use super::*;

fn operation() -> CoordinatedDropTraceOperation {
    CoordinatedDropTraceOperation {
        coordinator: 0,
        coordinator_generation: 0,
        sequence: 1,
        target_set_digest: 11,
        participant_set_digest: 22,
        terminal_epoch: 0,
    }
}

fn active_state() -> CoordinatedDropTraceState {
    let mut state = CoordinatedDropTraceState::empty();
    state.active = true;
    state.operation = Some(operation());
    state.phase = Some(CoordinatedDropTracePhase::Inventory);
    state.local_participant = 0;
    state.authority = 0;
    state.quorum = 2;
    state.participant_count = 2;
    state.target_count = 1;
    state
}

#[test]
fn recorder_derives_ordered_observable_transitions() {
    let mut recorder = CoordinatedDropTraceRecorder::try_new(16).unwrap();
    recorder.observe(&active_state());

    let mut ready = active_state();
    ready.phase = Some(CoordinatedDropTracePhase::Ready);
    ready.cut = Some(Frame::new(3));
    recorder.observe(&ready);

    let mut locked = ready;
    locked.digest = Some(7);
    recorder.observe(&locked);

    let mut counted = locked;
    counted.counted[0] = true;
    counted.counted_cut[0] = 3;
    counted.counted_digest[0] = 7;
    recorder.observe(&counted);

    let mut provisional = counted;
    provisional.provisional[1] = true;
    provisional.provisional_cut[1] = 3;
    provisional.provisional_digest[1] = 7;
    recorder.observe(&provisional);

    let mut promoted = provisional;
    promoted.counted[1] = true;
    promoted.counted_cut[1] = 3;
    promoted.counted_digest[1] = 7;
    promoted.provisional[1] = false;
    recorder.observe(&promoted);

    let mut committed = promoted;
    committed.phase = Some(CoordinatedDropTracePhase::Committed);
    committed.committed = true;
    committed.frozen[2] = true;
    committed.frozen_cut[2] = 3;
    recorder.observe(&committed);

    let actions: Vec<_> = recorder
        .result()
        .unwrap()
        .iter()
        .map(|event| event.action)
        .collect();
    assert!(matches!(
        actions[0],
        CoordinatedDropTraceAction::PrepareAdmitted { .. }
    ));
    assert!(actions.contains(&CoordinatedDropTraceAction::PhaseChanged {
        phase: CoordinatedDropTracePhase::Ready
    }));
    assert!(actions.contains(&CoordinatedDropTraceAction::CutSelected { cut: Frame::new(3) }));
    assert!(actions.contains(&CoordinatedDropTraceAction::DigestLocked {
        cut: Frame::new(3),
        digest: 7
    }));
    assert!(actions.contains(&CoordinatedDropTraceAction::ReadyCounted {
        participant: 0,
        cut: Frame::new(3),
        digest: 7,
        authority: true
    }));
    assert!(
        actions.contains(&CoordinatedDropTraceAction::ReadyProvisional {
            participant: 1,
            cut: Frame::new(3),
            digest: 7
        })
    );
    assert!(actions.contains(&CoordinatedDropTraceAction::ReadyCounted {
        participant: 1,
        cut: Frame::new(3),
        digest: 7,
        authority: false
    }));
    assert!(
        actions.contains(&CoordinatedDropTraceAction::CommitApplied {
            cut: Frame::new(3),
            digest: 7
        })
    );
    assert!(actions.contains(&CoordinatedDropTraceAction::TargetFrozen {
        handle: 2,
        cut: Frame::new(3)
    }));
}

#[test]
fn recorder_overflow_is_terminal() {
    let mut recorder = CoordinatedDropTraceRecorder::try_new(1).unwrap();
    recorder.observe(&active_state());
    let mut ready = active_state();
    ready.phase = Some(CoordinatedDropTracePhase::Ready);
    recorder.observe(&ready);

    assert_eq!(
        recorder.result().unwrap_err(),
        CoordinatedDropTraceOverflow {
            capacity: 1,
            recorded: 1,
        }
    );
}

#[test]
fn recorder_records_rejection_without_changing_state() {
    let mut recorder = CoordinatedDropTraceRecorder::try_new(2).unwrap();
    recorder.record_rejection(operation(), 1);
    let trace = recorder.result().unwrap();
    assert_eq!(trace.len(), 1);
    assert!(matches!(
        trace[0].action,
        CoordinatedDropTraceAction::PrepareRejected { targets: 1, .. }
    ));
    assert!(!trace[0].state.active);
}
#[test]
fn recorder_clears_attempt_local_state_but_keeps_frozen_targets() {
    let mut recorder = CoordinatedDropTraceRecorder::try_new(16).unwrap();
    let mut active = active_state();
    active.phase = Some(CoordinatedDropTracePhase::Committed);
    active.cut = Some(Frame::new(3));
    active.digest = Some(7);
    active.counted[0] = true;
    active.committed = true;
    active.frozen[3] = true;
    active.frozen_cut[3] = 3;
    recorder.observe(&active);

    recorder.observe(&CoordinatedDropTraceState::empty());

    let trace = recorder.result().unwrap();
    let event = trace.last().expect("clear transition is recorded");
    assert_eq!(event.action, CoordinatedDropTraceAction::AttemptCleared);
    assert!(!event.state.active);
    assert_eq!(event.state.operation, None);
    assert_eq!(event.state.phase, None);
    assert_eq!(event.state.local_participant, 0);
    assert_eq!(event.state.authority, 0);
    assert_eq!(event.state.quorum, 0);
    assert_eq!(event.state.participant_count, 0);
    assert_eq!(event.state.target_count, 0);
    assert_eq!(event.state.cut, None);
    assert_eq!(event.state.digest, None);
    assert_eq!(event.state.backfill_installed, 0);
    assert!(!event.state.committed);
    assert!(!event.state.counted.iter().any(|counted| *counted));
    assert!(!event.state.provisional.iter().any(|held| *held));
    assert!(event.state.frozen[3]);
    assert_eq!(event.state.frozen_cut[3], 3);
}

#[test]
fn recorder_resets_attempt_local_state_for_a_new_operation() {
    let mut recorder = CoordinatedDropTraceRecorder::try_new(16).unwrap();
    let mut first = active_state();
    first.phase = Some(CoordinatedDropTracePhase::Committed);
    first.cut = Some(Frame::new(3));
    first.digest = Some(7);
    first.counted[0] = true;
    first.committed = true;
    first.frozen[3] = true;
    first.frozen_cut[3] = 3;
    recorder.observe(&first);

    let mut second = active_state();
    second.operation = Some(CoordinatedDropTraceOperation {
        sequence: 2,
        ..operation()
    });
    second.frozen = first.frozen;
    second.frozen_cut = first.frozen_cut;
    recorder.observe(&second);

    let trace = recorder.result().unwrap();
    let event = trace
        .iter()
        .find(|event| {
            matches!(
                event.action,
                CoordinatedDropTraceAction::PrepareAdmitted { operation, .. }
                    if operation.sequence == 2
            )
        })
        .expect("second operation admission is recorded");
    let state = event.state;
    assert_eq!(state.cut, None);
    assert_eq!(state.digest, None);
    assert!(!state.committed);
    assert!(!state.counted.iter().any(|counted| *counted));
    assert!(state.frozen[3]);
}
