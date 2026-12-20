//! Authority-scoped terminal-attempt epoch table for coordinated drops.
//!
//! Protocol v3 carries a monotone terminal epoch in every coordinated-drop
//! operation identity. The authority admits only the epoch it expects next for
//! one canonical target handle set; a participant follows the authority and
//! discards an epoch below its own next value as a terminal replay. Admission
//! consumes the epoch, so a delayed artifact from an older attempt can never
//! reopen a terminal operation even after the bounded exact-identity window has
//! evicted it (issue #516).
//!
//! Epoch spaces are keyed by the canonical target handle set **and** the
//! coordinator generation. A participant can legitimately hold the current era
//! and the next era during a rejoin window; sharing one entry would let the
//! one-ahead era swallow the current era's guard (issue #525). Target-generation
//! changes stay in the same space because the handle set is the identity: a
//! reactivated slot must not reuse an old epoch.
//!
//! The table is bounded: at most two coordinator generations per target handle
//! set and at most twice the roster overall. Pruning runs only when a new space
//! is inserted; a live epoch is never evicted to make room, and a full table
//! refuses the operation instead of reusing an epoch.

use crate::network::messages::DropTarget;
use std::collections::BTreeMap;

/// Inclusive upper bound on the first epoch a fresh acting fallback adopts.
///
/// A fallback that hot-joined after the original coordinator's operations has
/// no local epoch state for that generation. The retained candidate is its only
/// evidence, so a bounded first epoch is adopted rather than retrying forever.
/// A value above this bound is a hostile future proposal and stays discarded.
pub(crate) const MAX_ADOPTED_EPOCH: u32 = 1_000_000;

/// Advances one epoch space's next acceptable epoch after an admitted
/// operation. The proposed value is the consumed epoch plus one.
pub(crate) fn advance_next(current: u32, proposed: u32) -> u32 {
    std::cmp::max(current, proposed)
}

/// Whether an existing coordinator generation stays acceptable when the local
/// view is `local_generation`.
///
/// The coordinator may be one generation ahead (it observed its own rejoin
/// first), so exactly the local and local+1 eras are current.
pub(crate) const fn epoch_generation_is_current(
    existing_generation: u16,
    local_generation: u16,
) -> bool {
    existing_generation == local_generation
        || existing_generation == local_generation.wrapping_add(1)
}

/// Coordinator identity component of one epoch space.
///
/// This is a field of [`TerminalEpochKey`], so its derived equality and order
/// are part of the key identity the `BTreeMap` compares. It is a separate type
/// so Kani can prove the generation distinction without constructing a
/// heap-backed handle set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct EpochSpaceIdentity {
    coordinator: u16,
    coordinator_generation: u16,
}

impl EpochSpaceIdentity {
    /// Creates the identity of one coordinator generation.
    pub(crate) const fn new(coordinator: u16, coordinator_generation: u16) -> Self {
        Self {
            coordinator,
            coordinator_generation,
        }
    }
}

/// Whether a stored epoch space survives inserting a new space for the same
/// canonical target set.
///
/// A coordinator change starts a fresh space; only its own current and
/// one-ahead generations remain. This keeps at most two generations per target
/// set in the bounded table.
pub(crate) const fn epoch_space_is_retained(
    existing: EpochSpaceIdentity,
    inserted: EpochSpaceIdentity,
    local_generation: u16,
) -> bool {
    existing.coordinator == inserted.coordinator
        && epoch_generation_is_current(existing.coordinator_generation, local_generation)
}

/// Sorts `handles[..len]` ascending and removes duplicates in place, returning
/// the canonical length. Entries beyond the returned length are unspecified.
///
/// Target sets are bounded by the roster, so the O(len^2) insertion sort is
/// cheaper than allocating and sorting a second buffer. Only the safe subset of
/// slice operations is used, so the same function is proofable without the
/// heap.
pub(crate) fn canonicalize_handles(handles: &mut [u16], len: usize) -> usize {
    let len = len.min(handles.len());
    // Insertion sort: the first `sorted` entries are already ascending.
    for sorted in 0..len {
        let mut index = sorted;
        while index > 0 {
            let previous = handles.get(index - 1).copied();
            let current = handles.get(index).copied();
            let (Some(previous), Some(current)) = (previous, current) else {
                break;
            };
            if previous <= current {
                break;
            }
            if let Some(slot) = handles.get_mut(index - 1) {
                *slot = current;
            }
            if let Some(slot) = handles.get_mut(index) {
                *slot = previous;
            }
            index -= 1;
        }
    }
    // Compact equal neighbours: the first `write` entries stay canonical.
    if len == 0 {
        return 0;
    }
    let mut write = 1;
    for read in 1..len {
        let current = handles.get(read).copied();
        let last = handles.get(write - 1).copied();
        if let (Some(current), Some(last)) = (current, last) {
            if current != last {
                if let Some(slot) = handles.get_mut(write) {
                    *slot = current;
                }
                write += 1;
            }
        }
    }
    write
}

/// Canonical identity of one target handle set.
///
/// Handles are sorted and deduplicated, so payloads that name the same slots in
/// a different order share one epoch space. Target generations are excluded
/// deliberately: a generation change carries `next` forward for the same
/// handle set, so a reactivated slot cannot reuse an old epoch.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CanonicalTargetSet {
    handles: Vec<u16>,
}

impl CanonicalTargetSet {
    /// Canonicalizes the handles named by one target list.
    pub(crate) fn from_targets(targets: &[DropTarget]) -> Self {
        Self::from_handles(targets.iter().map(|target| target.handle))
    }

    /// Canonicalizes an arbitrary handle order into one sorted, unique set.
    pub(crate) fn from_handles(handles: impl IntoIterator<Item = u16>) -> Self {
        // alloc-bound: one entry per target handle; a target set is validated
        // against the roster before it reaches the epoch table.
        let mut handles: Vec<u16> = handles.into_iter().collect();
        let len = handles.len();
        let canonical_len = canonicalize_handles(&mut handles, len);
        handles.truncate(canonical_len);
        Self { handles }
    }

    /// The canonical handles in ascending order.
    #[cfg(test)]
    fn as_slice(&self) -> &[u16] {
        &self.handles
    }
}

/// Identity of one authority-scoped terminal-epoch space.
///
/// The coordinator generation is part of the space: the current era and the
/// next era can coexist during a rejoin window, and neither may swallow the
/// other. The key ordering is structural, so iteration stays deterministic.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct TerminalEpochKey {
    handles: CanonicalTargetSet,
    authority: EpochSpaceIdentity,
}

impl TerminalEpochKey {
    fn from_targets(coordinator: u16, coordinator_generation: u16, targets: &[DropTarget]) -> Self {
        Self {
            handles: CanonicalTargetSet::from_targets(targets),
            authority: EpochSpaceIdentity::new(coordinator, coordinator_generation),
        }
    }

    #[cfg(test)]
    fn handles(&self) -> &[u16] {
        self.handles.as_slice()
    }
}

/// One authority-generation-scoped, monotone terminal-attempt epoch.
#[derive(Clone, Debug)]
pub(crate) struct TerminalEpochEntry {
    /// Canonical target handles and the generations `next` applies to.
    targets: Vec<DropTarget>,
    /// The next acceptable terminal epoch. Never decreases for one space.
    next: u32,
}

/// The values one admitted operation contributes to the epoch table.
#[derive(Clone, Debug)]
pub(crate) struct TerminalEpochRecord {
    /// Smallest player handle owned by the coordinating endpoint.
    pub(crate) coordinator: u16,
    /// Connected-era generation of the coordinator when the attempt opened.
    pub(crate) coordinator_generation: u16,
    /// Canonical target handles belonging to the departing endpoint.
    pub(crate) targets: Vec<DropTarget>,
    /// The epoch consumed by this operation plus one.
    pub(crate) next: u32,
    /// This endpoint's current generation for the coordinating slot.
    pub(crate) local_generation: u16,
    /// The roster-derived bound on live epoch spaces.
    pub(crate) capacity: usize,
}

/// The bounded table could not grow without evicting a live epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TerminalEpochTableFull;

/// Decision for one prepare at the terminal-epoch gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EpochAdmission {
    /// The authority's exact next epoch, or a participant's at-or-above epoch.
    Admit,
    /// A fresh acting fallback adopts the retained candidate's first epoch.
    Adopt,
    /// A stale or future artifact: discard it, or answer it with `Superseded`.
    Reject,
}

/// Pure admission rule for one prepare at the terminal-epoch gate.
///
/// The authority requires exact equality. A fresh acting fallback may adopt a
/// bounded first epoch only while it has no local state for the exact space, so
/// it cannot walk an established epoch backwards or forward. A participant
/// follows the authority: an epoch below its own next value is a terminal
/// replay, while an at-or-above epoch may be admitted (the participant's state
/// can legitimately lag the authority).
pub(crate) fn epoch_admission(
    local_is_authority: bool,
    requested: u32,
    authority_next: u32,
    has_local_state: bool,
    acting_fallback: bool,
) -> EpochAdmission {
    if !local_is_authority {
        return if requested < authority_next {
            EpochAdmission::Reject
        } else {
            EpochAdmission::Admit
        };
    }
    if requested == authority_next {
        return EpochAdmission::Admit;
    }
    if acting_fallback && !has_local_state && requested <= MAX_ADOPTED_EPOCH {
        EpochAdmission::Adopt
    } else {
        EpochAdmission::Reject
    }
}

/// Authority-scoped monotone terminal-attempt epochs for coordinated drops.
///
/// The map is bounded by the roster: one authority has at most two acceptable
/// coordinator generations per target handle set, and a target handle set is
/// the fixed handle set of one remote endpoint.
#[derive(Debug, Default)]
pub(crate) struct TerminalEpochTable {
    entries: BTreeMap<TerminalEpochKey, TerminalEpochEntry>,
}

impl TerminalEpochTable {
    /// The next acceptable epoch for one authority generation and target set.
    ///
    /// Returns zero when this endpoint has no state for the exact space: a
    /// fresh coordinator generation, a new coordinator after a removal, or the
    /// first operation in the era. A different generation is a different space,
    /// not a lower value for this one.
    pub(crate) fn next(
        &self,
        coordinator: u16,
        coordinator_generation: u16,
        targets: &[DropTarget],
    ) -> u32 {
        self.entries
            .get(&TerminalEpochKey::from_targets(
                coordinator,
                coordinator_generation,
                targets,
            ))
            .map_or(0, |entry| entry.next)
    }

    /// Whether this endpoint has ever recorded an epoch in the exact space.
    pub(crate) fn has_state(
        &self,
        coordinator: u16,
        coordinator_generation: u16,
        targets: &[DropTarget],
    ) -> bool {
        self.entries.contains_key(&TerminalEpochKey::from_targets(
            coordinator,
            coordinator_generation,
            targets,
        ))
    }

    /// Records that an authority epoch was consumed by an admitted operation.
    ///
    /// The same space only advances `next`, and the target generations are
    /// refreshed so a reactivated slot carries the epoch forward. A new space
    /// first drops older coordinators and generations for the same target set,
    /// then reclaims entries whose endpoint or handle set is no longer current.
    /// The table refuses the operation rather than evicting a live epoch.
    pub(crate) fn record(
        &mut self,
        record: TerminalEpochRecord,
        target_set_is_current: impl Fn(&[DropTarget]) -> bool,
    ) -> Result<(), TerminalEpochTableFull> {
        // The session fences the generation before calling, but enforce the
        // same rule here so the two-generation bound is a table invariant
        // rather than only a caller contract. A delayed artifact from a
        // generation this endpoint has moved past must not create a space.
        if !epoch_generation_is_current(record.coordinator_generation, record.local_generation) {
            return Ok(());
        }
        let key = TerminalEpochKey::from_targets(
            record.coordinator,
            record.coordinator_generation,
            &record.targets,
        );
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.next = advance_next(entry.next, record.next);
            entry.targets = record.targets;
            return Ok(());
        }
        // A target set has one current coordinator and at most two acceptable
        // generations (local and local+1). Drop older coordinators and
        // generations so a long-lived session cannot fill the bounded map with
        // dead spaces. A coordinator change starts a fresh space; the
        // coordinator-generation fence rejects its predecessor's artifacts.
        let local_generation = record.local_generation;
        self.entries.retain(|existing, _entry| {
            existing.handles != key.handles
                || epoch_space_is_retained(existing.authority, key.authority, local_generation)
        });
        if self.entries.len() >= record.capacity {
            // A canonical target set is the fixed handle set of one remote
            // endpoint, so reclaim entries whose endpoint or handle set is no
            // longer current. The live map is then bounded by the roster;
            // twice that leaves headroom before refusing the operation rather
            // than evicting a live epoch.
            self.entries
                .retain(|_key, entry| target_set_is_current(&entry.targets));
        }
        if self.entries.len() >= record.capacity {
            return Err(TerminalEpochTableFull);
        }
        self.entries.insert(
            key,
            TerminalEpochEntry {
                targets: record.targets,
                next: record.next,
            },
        );
        Ok(())
    }

    /// The number of live epoch spaces, used to pin the roster-derived bound.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// The stored targets for one exact space, used to pin entry/key
    /// consistency across a target-generation refresh.
    #[cfg(test)]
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
    #[cfg(test)]
    pub(crate) fn contains_handle_set(&self, handles: &[u16]) -> bool {
        self.entries.keys().any(|key| key.handles() == handles)
    }
}

#[cfg(kani)]
#[cfg_attr(any(), mutants::skip)]
mod kani_proofs;

#[cfg(test)]
mod tests;
