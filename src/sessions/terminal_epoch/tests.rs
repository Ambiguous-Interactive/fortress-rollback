use super::*;

fn target(handle: u16, generation: u16) -> DropTarget {
    DropTarget { handle, generation }
}

fn record(
    coordinator: u16,
    coordinator_generation: u16,
    targets: &[DropTarget],
    next: u32,
    local_generation: u16,
    capacity: usize,
) -> TerminalEpochRecord {
    TerminalEpochRecord {
        coordinator,
        coordinator_generation,
        targets: targets.to_vec(),
        next,
        local_generation,
        capacity,
    }
}

#[test]
fn advance_next_keeps_the_higher_epoch() {
    assert_eq!(advance_next(0, 0), 0);
    assert_eq!(advance_next(3, 7), 7);
    assert_eq!(advance_next(7, 3), 7);
    assert_eq!(advance_next(7, 7), 7);
    assert_eq!(advance_next(0, u32::MAX), u32::MAX);
}

#[test]
fn canonicalize_handles_sorts_and_deduplicates() {
    let mut unsorted = [3, 1, 2, 1];
    let length = canonicalize_handles(&mut unsorted, 4);
    assert_eq!(unsorted.get(..length), Some(&[1_u16, 2, 3][..]));

    let mut empty: [u16; 0] = [];
    assert_eq!(canonicalize_handles(&mut empty, 0), 0);

    let mut single = [7];
    assert_eq!(canonicalize_handles(&mut single, 1), 1);
    assert_eq!(single.first(), Some(&7));

    let mut duplicates = [5, 5, 5];
    assert_eq!(canonicalize_handles(&mut duplicates, 3), 1);
    assert_eq!(duplicates.first(), Some(&5));

    let mut already_sorted = [1, 2, 3];
    assert_eq!(canonicalize_handles(&mut already_sorted, 3), 3);
    assert_eq!(already_sorted, [1, 2, 3]);

    let mut descending = [4, 3, 2, 1];
    let descending_length = canonicalize_handles(&mut descending, 4);
    assert_eq!(
        descending.get(..descending_length),
        Some(&[1_u16, 2, 3, 4][..])
    );

    // A length beyond the slice is clamped instead of indexing the tail.
    let mut short = [2, 1];
    assert_eq!(canonicalize_handles(&mut short, 5), 2);
    assert_eq!(short, [1, 2]);
}

#[test]
fn record_ignores_a_generation_outside_the_local_pair() {
    let targets = [target(4, 0)];
    let mut table = TerminalEpochTable::default();

    table
        .record(record(0, 2, &targets, 1, 0, 4), |_| true)
        .expect("a stale artifact is ignored rather than stored");
    assert!(!table.has_state(0, 2, &targets));
    assert_eq!(table.next(0, 2, &targets), 0);

    table
        .record(record(0, 0, &targets, 1, 0, 4), |_| true)
        .expect("the local generation is admissible");
    table
        .record(record(0, 1, &targets, 1, 0, 4), |_| true)
        .expect("the one-ahead generation is admissible");
    assert_eq!(
        table.len(),
        2,
        "only the local and one-ahead generations are retained"
    );
}

#[test]
fn target_generation_refresh_keeps_the_entry_handles_consistent() {
    let mut table = TerminalEpochTable::default();
    let initial = [target(1, 0), target(2, 0)];
    table
        .record(record(0, 0, &initial, 3, 0, 4), |_| true)
        .expect("the initial target generation is admissible");

    let refreshed = [target(1, 1), target(2, 1)];
    table
        .record(record(0, 0, &refreshed, 3, 0, 4), |_| true)
        .expect("a reactivated target generation keeps the same space");

    let stored = table
        .entry_targets(0, 0, &refreshed)
        .expect("the space is live");
    assert_eq!(
        stored
            .iter()
            .map(|target| target.handle)
            .collect::<Vec<_>>(),
        vec![1, 2],
        "the stored targets still name the key's handle set"
    );
    assert_eq!(
        stored
            .iter()
            .map(|target| target.generation)
            .collect::<Vec<_>>(),
        vec![1, 1],
        "the refreshed target generations are retained"
    );
}

#[test]
fn current_and_one_ahead_eras_keep_separate_epochs() {
    let targets = [target(4, 0)];
    let mut table = TerminalEpochTable::default();

    table
        .record(record(0, 1, &targets, 7, 0, 4), |_| true)
        .expect("the one-ahead era is admissible during a rejoin window");
    table
        .record(record(0, 0, &targets, 3, 0, 4), |_| true)
        .expect("the current era is a distinct space");

    assert_eq!(
        table.next(0, 0, &targets),
        3,
        "the one-ahead era must not swallow the current era's epoch"
    );
    assert_eq!(
        table.next(0, 1, &targets),
        7,
        "the one-ahead era keeps its own epoch"
    );
    assert_eq!(table.len(), 2);
}

#[test]
fn target_order_and_duplicates_share_one_epoch_space() {
    let ordered = [target(1, 0), target(2, 0)];
    let reordered = [target(2, 0), target(1, 0), target(2, 0)];
    let mut table = TerminalEpochTable::default();

    table
        .record(record(0, 0, &ordered, 5, 0, 4), |_| true)
        .expect("the first space is admissible");

    assert_eq!(table.next(0, 0, &reordered), 5);
    assert!(table.has_state(0, 0, &reordered));
}

#[test]
fn table_prunes_a_behind_era_when_the_local_view_advanced() {
    let targets = [target(4, 0)];
    let mut table = TerminalEpochTable::default();

    table
        .record(record(0, 0, &targets, 1, 0, 4), |_| true)
        .expect("seed the behind era");
    table
        .record(record(0, 1, &targets, 1, 1, 4), |_| true)
        .expect("the current era replaces the behind era");

    assert_eq!(table.next(0, 1, &targets), 1);
    assert_eq!(
        table.next(0, 0, &targets),
        0,
        "the behind era is pruned instead of lingering"
    );
    assert_eq!(table.len(), 1);
}

#[test]
fn table_never_holds_more_than_two_generations_for_one_target_set() {
    let targets = [target(4, 0)];
    let mut table = TerminalEpochTable::default();

    for generation in 0..8_u16 {
        table
            .record(record(0, generation, &targets, 1, generation, 64), |_| true)
            .expect("each current era is admissible");
        let generations = (0..=generation)
            .filter(|candidate| table.next(0, *candidate, &targets) != 0)
            .count();
        assert!(
            generations <= 2,
            "generation {generation} left {generations} live eras"
        );
    }
}

#[test]
fn capacity_reclaims_stale_target_sets_before_refusing() {
    let mut table = TerminalEpochTable::default();
    for handle in 5..10_u16 {
        table
            .record(record(0, 0, &[target(handle, 0)], 1, 0, 5), |_| false)
            .expect("fixture fills the bound");
    }
    assert_eq!(table.len(), 5);

    let current = [target(4, 0)];
    table
        .record(record(0, 0, &current, 1, 0, 5), |targets| {
            targets.iter().any(|target| target.handle == 4)
        })
        .expect("a current target set is admissible after reclamation");

    assert!(!table.contains_handle_set(&[5]));
    assert_eq!(table.next(0, 0, &current), 1);
}

#[test]
fn full_table_refuses_instead_of_reusing_an_epoch() {
    let mut table = TerminalEpochTable::default();
    table
        .record(record(0, 0, &[target(1, 0)], 1, 0, 1), |_| true)
        .expect("the first space fits");

    let result = table.record(record(0, 0, &[target(2, 0)], 1, 0, 1), |_| true);

    assert_eq!(result, Err(TerminalEpochTableFull));
    assert_eq!(
        table.next(0, 0, &[target(2, 0)]),
        0,
        "a refused operation records nothing"
    );
}

#[test]
fn admission_requires_empty_state_for_fallback_adoption() {
    assert_eq!(
        epoch_admission(true, 3, 5, false, true),
        EpochAdmission::Adopt
    );
    assert_eq!(
        epoch_admission(true, 3, 5, true, true),
        EpochAdmission::Reject,
        "an established space never adopts"
    );
    assert_eq!(
        epoch_admission(true, 5, 5, false, true),
        EpochAdmission::Admit,
        "exact equality wins over adoption"
    );
    assert_eq!(
        epoch_admission(true, 3, 5, false, false),
        EpochAdmission::Reject
    );
    assert_eq!(
        epoch_admission(false, 4, 5, false, false),
        EpochAdmission::Reject,
        "a participant discards a below-next replay"
    );
    assert_eq!(
        epoch_admission(false, 6, 5, false, false),
        EpochAdmission::Admit,
        "a participant admits the authority's at-or-above epoch"
    );
}

// Methods that only tests call. They live here because the package leaves this file out (#1269).

impl CanonicalTargetSet {
    /// The canonical handles in ascending order.
    fn as_slice(&self) -> &[u16] {
        &self.handles
    }
}

impl TerminalEpochKey {
    fn handles(&self) -> &[u16] {
        self.handles.as_slice()
    }
}

impl TerminalEpochTable {
    /// The number of live epoch spaces, used to pin the roster-derived bound.
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// The stored targets for one exact space, used to pin entry/key
    /// consistency across a target-generation refresh.
    pub(crate) fn entry_targets(
        &self,
        coordinator: u16,
        coordinator_generation: u16,
        targets: &[DropTarget],
    ) -> Option<&[DropTarget]> {
        self.entries
            .get(&TerminalEpochKey::from_targets(
                coordinator,
                coordinator_generation,
                targets,
            ))
            .map(|entry| entry.targets.as_slice())
    }

    /// Whether any live space is scoped to exactly `handles`.
    pub(crate) fn contains_handle_set(&self, handles: &[u16]) -> bool {
        self.entries.keys().any(|key| key.handles() == handles)
    }
}
