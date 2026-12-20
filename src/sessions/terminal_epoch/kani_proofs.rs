use super::*;
use std::cmp::Ordering;

/// Recording an epoch only advances a space; it never lowers `next`.
#[kani::proof]
fn proof_terminal_epoch_next_is_monotone() {
    let current: u32 = kani::any();
    let proposed: u32 = kani::any();

    let advanced = advance_next(current, proposed);
    assert!(advanced >= current, "an epoch space never moves backwards");
    assert!(
        advanced >= proposed,
        "the consumed epoch is always admitted"
    );
    assert_eq!(
        advance_next(advanced, proposed),
        advanced,
        "a duplicate proposal is idempotent"
    );
    assert_eq!(
        advance_next(advanced, current),
        advanced,
        "an older proposal cannot lower the space"
    );
    assert_eq!(
        advance_next(current, current),
        current,
        "an equal proposal keeps the value"
    );
}

/// The production [`EpochSpaceIdentity`] — the authority component of
/// [`TerminalEpochKey`] — distinguishes consecutive generations in both
/// derived equality and order. A one-ahead era therefore cannot collapse
/// into the current era's map entry (the #525 regression). The full key
/// composition and `BTreeMap` lookup are table-tested; this harness covers
/// the production identity type the map compares.
#[kani::proof]
fn proof_terminal_epoch_one_ahead_does_not_swallow_current() {
    let coordinator: u16 = kani::any();
    let current_generation: u16 = kani::any();
    let current = EpochSpaceIdentity::new(coordinator, current_generation);
    let ahead = EpochSpaceIdentity::new(coordinator, current_generation.wrapping_add(1));

    assert_ne!(
        current, ahead,
        "a differing generation must not share an epoch space"
    );
    assert_eq!(
        current,
        EpochSpaceIdentity::new(coordinator, current_generation),
        "the same generation is the same space"
    );
    assert_ne!(
        current.cmp(&ahead),
        Ordering::Equal,
        "the map order must distinguish generations"
    );

    let other_coordinator: u16 = kani::any();
    kani::assume(other_coordinator != coordinator);
    let other = EpochSpaceIdentity::new(other_coordinator, current_generation);
    assert_ne!(
        current, other,
        "a differing coordinator must not share an epoch space"
    );
    assert_ne!(
        current.cmp(&other),
        Ordering::Equal,
        "the map order must distinguish coordinators"
    );
}

/// A retained space is always scoped to the inserted coordinator and to
/// one of exactly two generations, so a target set holds at most two
/// acceptable generations.
#[kani::proof]
fn proof_terminal_epoch_at_most_two_generations_per_target_set() {
    let local_generation: u16 = kani::any();
    let existing_coordinator: u16 = kani::any();
    let existing_generation: u16 = kani::any();
    let inserted_coordinator: u16 = kani::any();

    let existing = EpochSpaceIdentity::new(existing_coordinator, existing_generation);
    let inserted = EpochSpaceIdentity::new(inserted_coordinator, existing_generation);
    let retained = epoch_space_is_retained(existing, inserted, local_generation);
    if retained {
        assert!(
            existing.coordinator == inserted.coordinator,
            "a coordinator change prunes the old coordinator's spaces"
        );
        assert!(
            existing.coordinator_generation == local_generation
                || existing.coordinator_generation == local_generation.wrapping_add(1),
            "a retained generation is the local or the one-ahead era"
        );
    }

    // The retained set is a subset of a two-element set, so it can never
    // hold a third generation.
    assert!(epoch_generation_is_current(
        local_generation,
        local_generation
    ));
    assert!(epoch_generation_is_current(
        local_generation.wrapping_add(1),
        local_generation
    ));
    assert!(!epoch_generation_is_current(
        local_generation.wrapping_sub(1),
        local_generation
    ));
    assert!(!epoch_generation_is_current(
        local_generation.wrapping_add(2),
        local_generation
    ));

    kani::assume(existing_coordinator != inserted_coordinator);
    assert!(
        !epoch_space_is_retained(
            EpochSpaceIdentity::new(existing_coordinator, local_generation),
            EpochSpaceIdentity::new(inserted_coordinator, local_generation),
            local_generation
        ),
        "a new coordinator retains none of the old spaces"
    );
}

/// A fallback adopts only while it has no local state, and only a bounded
/// first epoch. An established space never takes the adoption path.
#[kani::proof]
fn proof_terminal_epoch_fallback_adoption_is_bounded_and_only_when_empty() {
    let requested: u32 = kani::any();
    let authority_next: u32 = kani::any();
    let has_local_state: bool = kani::any();
    let acting_fallback: bool = kani::any();

    let decision = epoch_admission(
        true,
        requested,
        authority_next,
        has_local_state,
        acting_fallback,
    );
    if requested == authority_next {
        assert_eq!(decision, EpochAdmission::Admit);
    } else if acting_fallback && !has_local_state && requested <= MAX_ADOPTED_EPOCH {
        assert_eq!(decision, EpochAdmission::Adopt);
    } else {
        assert_eq!(decision, EpochAdmission::Reject);
    }
    if decision == EpochAdmission::Adopt {
        assert!(
            acting_fallback && !has_local_state,
            "adoption requires a fresh acting fallback"
        );
        assert!(
            requested <= MAX_ADOPTED_EPOCH,
            "the adopted first epoch is bounded"
        );
    }
    if has_local_state || !acting_fallback {
        assert_ne!(
            decision,
            EpochAdmission::Adopt,
            "an established space never adopts"
        );
    }

    assert_eq!(
        epoch_admission(true, MAX_ADOPTED_EPOCH, 0, false, true),
        EpochAdmission::Adopt,
        "the adoption bound is inclusive"
    );
    assert_eq!(
        epoch_admission(true, MAX_ADOPTED_EPOCH.wrapping_add(1), 0, false, true),
        EpochAdmission::Reject,
        "an unbounded future proposal stays discarded"
    );
}

/// The canonical handle sequence is deterministic, strictly ascending, and
/// retains every distinct input handle.
///
/// `TerminalEpochTable::record` builds the key and stores the entry from the
/// same target list, so this canonicalization is what makes an entry's
/// targets match its key's handles for a target-generation change.
#[kani::proof]
#[kani::unwind(5)]
fn proof_terminal_epoch_entry_targets_match_key_handles() {
    let first: u16 = kani::any();
    let second: u16 = kani::any();
    let third: u16 = kani::any();
    let original = [first, second, third];
    let mut canonical = original;
    let mut repeated = original;

    let length = canonicalize_handles(&mut canonical, original.len());
    let repeated_length = canonicalize_handles(&mut repeated, original.len());
    assert_eq!(length, repeated_length, "canonicalization is deterministic");

    let mut index = 0;
    while index < length {
        assert_eq!(
            canonical.get(index),
            repeated.get(index),
            "the same targets always produce the same handles"
        );
        index += 1;
    }

    index = 1;
    while index < length {
        let previous = canonical.get(index - 1).copied();
        let current = canonical.get(index).copied();
        assert!(
            matches!((previous, current), (Some(previous), Some(current)) if previous < current),
            "the canonical sequence is strictly ascending"
        );
        index += 1;
    }

    let mut input_index = 0;
    while input_index < original.len() {
        let handle = original.get(input_index).copied();
        let mut found = false;
        let mut output_index = 0;
        while output_index < length {
            if canonical.get(output_index).copied() == handle {
                found = true;
            }
            output_index += 1;
        }
        assert!(found, "canonicalization never loses a distinct handle");
        input_index += 1;
    }

    index = 0;
    while index < length {
        let handle = canonical.get(index).copied();
        let mut found = false;
        let mut input_index = 0;
        while input_index < original.len() {
            if original.get(input_index).copied() == handle {
                found = true;
            }
            input_index += 1;
        }
        assert!(found, "canonicalization never invents a handle");
        index += 1;
    }
}
