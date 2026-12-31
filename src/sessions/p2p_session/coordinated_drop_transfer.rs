//! Donor selection, backfill transfer, and commit-certificate staging for
//! coordinated graceful drops.
//!
//! Extracted from `coordinated_drop.rs` as a behavior-preserving module split
//! (#593/#830). This module owns the donor/backfill handoff and the commit
//! certificate corroboration, staging, and acceptance path. It is an
//! inherent-method module, so the public API does not change.
//!
//! The module is a direct child of `p2p_session` rather than of
//! `coordinated_drop` so the moved `pub(super)` methods keep the same
//! visibility: the parent and its test module must both resolve them.

use super::*;

impl<T: Config> P2PSession<T> {
    pub(super) fn coordinated_drop_selected_donor(
        active: &CoordinatedDropAttempt<T::Address>,
        start: Frame,
        cut: Frame,
    ) -> Option<u16> {
        let trust = &active.trust;
        let mut trusted = active.participants.iter().copied();
        trusted.find(|participant| {
            !trust.distrusted.contains(participant)
                && !trust.disputed.contains(participant)
                && !trust.skipped.contains(participant)
                && active.reports.get(participant).is_some_and(|report| {
                    active.targets.iter().all(|target| {
                        report
                            .receipts
                            .iter()
                            .find(|receipt| receipt.target == target.handle)
                            .is_some_and(|receipt| {
                                receipt.available_from <= start && receipt.contiguous_through >= cut
                            })
                    })
                })
        })
    }

    /// Whether this participant's CURRENT retained history can serve the
    /// backfill range. Inventory reports are start-of-attempt snapshots, so a
    /// fast participant can satisfy the full range after reporting even though
    /// no report advertises it. The cut can exceed every snapshot, because it can
    /// be a frame that somebody confirmed; treating that transient state as "no
    /// donor" turned a recoverable certificate into a permanent MissingHistory
    /// fail-closed.
    pub(super) fn coordinated_drop_local_can_donate(
        &self,
        targets: &[DropTarget],
        start: Frame,
        cut: Frame,
    ) -> bool {
        targets.iter().all(|target| {
            let handle = PlayerHandle::new(usize::from(target.handle));
            self.sync_layer
                .retained_input_range(handle)
                .is_ok_and(|range| {
                    range.is_some_and(|range| range.first <= start && range.last >= cut)
                })
        })
    }

    pub(super) fn coordinated_drop_cut_digest(
        &self,
        targets: &[DropTarget],
        cut: Frame,
    ) -> Result<u64, DropAbortReason> {
        Self::coordinated_drop_digest_inputs(targets, |target| {
            self.sync_layer
                .confirmed_input(PlayerHandle::new(usize::from(target.handle)), cut)
                .map(|input| input.input)
                .map_err(|_error| DropAbortReason::MissingHistory)
        })
    }

    /// Hashes one input per target in target order: the canonical cut digest
    /// over whatever inputs `input_for` supplies.
    fn coordinated_drop_digest_inputs(
        targets: &[DropTarget],
        mut input_for: impl FnMut(&DropTarget) -> Result<T::Input, DropAbortReason>,
    ) -> Result<u64, DropAbortReason> {
        let mut hasher = crate::hash::DeterministicHasher::new();
        for target in targets {
            let input = input_for(target)?;
            let bytes = crate::network::codec::encode(&input)
                .map_err(|_error| DropAbortReason::ResourceLimit)?;
            hasher.write(&target.handle.to_le_bytes());
            hasher.write(&bytes);
        }
        Ok(hasher.finish())
    }

    pub(super) fn coordinated_drop_local_history_complete(
        &self,
        targets: &[DropTarget],
        cut: Frame,
    ) -> bool {
        targets.iter().all(|target| {
            self.sync_layer
                .confirmed_input(PlayerHandle::new(usize::from(target.handle)), cut)
                .is_ok()
        })
    }

    /// Computes the canonical chunk layout for `[start, cut]` across
    /// `target_count` fixed-width target inputs.
    ///
    /// Adapts this session's configured input width to the pure
    /// [`backfill_plan`] kernel shared by the donor announcement and the chunk
    /// sender.
    pub(super) fn coordinated_drop_backfill_plan(
        target_count: usize,
        start: Frame,
        cut: Frame,
    ) -> Result<CoordinatedDropBackfillPlan, DropAbortReason> {
        let input_width = crate::network::codec::encoded_len(&T::Input::default())
            .map_err(|_error| DropAbortReason::ResourceLimit)?;
        backfill_plan(input_width, target_count, start, cut)
    }

    pub(super) fn coordinated_drop_send_backfill(
        &mut self,
        start: Frame,
        cut: Frame,
    ) -> Result<(), DropAbortReason> {
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return Ok(());
        };
        let operation = active.operation;
        let local_participant = active.local_participant;
        let targets = active.targets.clone();
        let plan = Self::coordinated_drop_backfill_plan(targets.len(), start, cut)?;
        let CoordinatedDropBackfillPlan {
            input_width,
            frame_width,
            frames_per_chunk,
            frame_count,
            chunk_count,
        } = plan;
        let chunk_count_usize = usize::from(chunk_count);

        for chunk_index in 0..chunk_count_usize {
            let offset = chunk_index
                .checked_mul(frames_per_chunk)
                .ok_or(DropAbortReason::ResourceLimit)?;
            let this_frames = std::cmp::min(frames_per_chunk, frame_count.saturating_sub(offset));
            let offset_i32 =
                i32::try_from(offset).map_err(|_error| DropAbortReason::ResourceLimit)?;
            let chunk_start = Frame::new(
                start
                    .as_i32()
                    .checked_add(offset_i32)
                    .ok_or(DropAbortReason::ResourceLimit)?,
            );
            let mut bytes = Vec::new();
            let byte_count = this_frames
                .checked_mul(frame_width)
                .ok_or(DropAbortReason::ResourceLimit)?;
            // alloc-bound: each wire backfill chunk is capped at the fixed
            // 1024-byte payload budget computed above.
            bytes
                // reserve-in-loop: one bounded payload per retransmitted chunk.
                .try_reserve_exact(byte_count)
                .map_err(|_error| DropAbortReason::ResourceLimit)?;
            for frame_offset in 0..this_frames {
                let frame_offset =
                    i32::try_from(frame_offset).map_err(|_error| DropAbortReason::ResourceLimit)?;
                let frame = Frame::new(
                    chunk_start
                        .as_i32()
                        .checked_add(frame_offset)
                        .ok_or(DropAbortReason::ResourceLimit)?,
                );
                for target in &targets {
                    let input = self
                        .sync_layer
                        .confirmed_input(PlayerHandle::new(usize::from(target.handle)), frame)
                        .map_err(|_error| DropAbortReason::MissingHistory)?;
                    let encoded = crate::network::codec::encode(&input.input)
                        .map_err(|_error| DropAbortReason::ResourceLimit)?;
                    if encoded.len() != input_width {
                        return Err(DropAbortReason::ConflictingHistory);
                    }
                    bytes.extend_from_slice(&encoded);
                }
            }
            self.coordinated_drop_broadcast(
                DropControlMessage::Backfill(DropBackfill {
                    operation,
                    donor: local_participant,
                    range_start: start,
                    chunk_index: u16::try_from(chunk_index)
                        .map_err(|_error| DropAbortReason::ResourceLimit)?,
                    chunk_count,
                    start_frame: chunk_start,
                    frame_count: u16::try_from(this_frames)
                        .map_err(|_error| DropAbortReason::ResourceLimit)?,
                    bytes,
                }),
                &targets,
            );
        }
        Ok(())
    }

    /// Whether no reported participant holds any history for `target`.
    ///
    /// Every report carries one receipt per target; an absent receipt counts
    /// as held so a malformed attempt never takes the stand-in path.
    fn coordinated_drop_target_unheld(
        active: &CoordinatedDropAttempt<T::Address>,
        target: &DropTarget,
    ) -> bool {
        active.reports.values().all(|report| {
            report.receipts.iter().any(|receipt| {
                receipt.target == target.handle && receipt.contiguous_through.is_null()
            })
        })
    }

    /// Writes `Input::default()` as frame 0 for each target that no reported
    /// participant holds any history for, under a cut of frame 0.
    ///
    /// Nobody can backfill such a target, and every participant writes the
    /// same default, so the Ready digest still covers one shared frame 0.
    /// `coordinated_drop_required_start` skips these targets. A target held
    /// by any participant is backfilled from its real frame 0 instead (#947).
    ///
    /// The stand-in cannot be undone, so it is written only from a view that
    /// cannot miss a holder's report: the effective coordinator's, which
    /// certified the cut; a view holding every participant's report; or one
    /// whose stand-in digest equals the authority's locked digest, which at a
    /// cut of 0 covers exactly the targets' frame 0. Otherwise the node keeps
    /// waiting for a report or chunk from a holder.
    ///
    /// The coordinator also writes it if it believes no holder any more. The
    /// others may still wait for that holder, so they get frame 0 as backfill.
    pub(super) fn coordinated_drop_install_pristine_stand_ins(
        &mut self,
        targets: &[DropTarget],
    ) -> Result<(), DropAbortReason> {
        let Some(active) = self.coordinated_drop.active.as_ref() else {
            return Ok(());
        };
        let leads = active.effective_coordinator() == Some(active.local_participant);
        let decided = leads
            || active
                .participants
                .iter()
                .all(|participant| active.reports.contains_key(participant))
            || active.ready.digest().is_some_and(|locked| {
                Self::coordinated_drop_digest_inputs(targets, |target| {
                    let handle = PlayerHandle::new(usize::from(target.handle));
                    match self.sync_layer.confirmed_input(handle, Frame::new(0)) {
                        Ok(input) => Ok(input.input),
                        Err(_error) if Self::coordinated_drop_target_unheld(active, target) => {
                            Ok(T::Input::default())
                        },
                        Err(_error) => Err(DropAbortReason::MissingHistory),
                    }
                })
                .is_ok_and(|digest| digest == locked)
            });
        if !decided {
            return Ok(());
        }
        for target in targets {
            let unheld = Self::coordinated_drop_target_unheld(active, target)
                || (leads && self.removal_only_liars_hold(active, target));
            if !unheld {
                continue;
            }
            let handle = PlayerHandle::new(usize::from(target.handle));
            if self
                .sync_layer
                .confirmed_input(handle, Frame::new(0))
                .is_ok()
            {
                continue;
            }
            self.sync_layer
                .install_missing_backfill(
                    handle,
                    &[PlayerInput::new(Frame::new(0), T::Input::default())],
                )
                .map_err(|_error| DropAbortReason::MissingHistory)?;
        }
        Ok(())
    }

    pub(super) fn coordinated_drop_required_start(
        active: &CoordinatedDropAttempt<T::Address>,
        cut: Frame,
    ) -> Result<Option<Frame>, DropAbortReason> {
        Self::coordinated_drop_start_for(active, active.reports.values(), cut)
    }

    /// The first frame that one of the authors of `reports` lacks.
    pub(super) fn coordinated_drop_start_for<'a>(
        active: &CoordinatedDropAttempt<T::Address>,
        reports: impl Iterator<Item = &'a DropReport>,
        cut: Frame,
    ) -> Result<Option<Frame>, DropAbortReason> {
        let mut start = None;
        for report in reports {
            for target in &active.targets {
                let receipt = report
                    .receipts
                    .iter()
                    .find(|receipt| receipt.target == target.handle)
                    .ok_or(DropAbortReason::MissingHistory)?;
                if receipt.contiguous_through.is_null() {
                    // An empty receipt backfills the target's real history
                    // from frame 0, with no overlap to compare. Under a cut of
                    // frame 0 with nobody holding the target, every
                    // participant writes the same stand-in instead; see
                    // `coordinated_drop_install_pristine_stand_ins` (#947).
                    if cut != Frame::new(0) || !Self::coordinated_drop_target_unheld(active, target)
                    {
                        start = Some(Frame::new(0));
                    }
                    continue;
                }
                if receipt.contiguous_through < cut {
                    // A receipt ending at frame 0 may still be a pristine
                    // stand-in that an earlier attempt wrote under a cut of
                    // frame 0 (see `coordinated_drop_install_pristine_stand_ins`).
                    // A cut above 0 means another participant reported the
                    // target's real history through the cut, so re-send frame 0
                    // too. The
                    // receiver's overlap check then installs the range only if
                    // the stand-in equals the real frame 0, and fails closed
                    // with `ConflictingHistory` otherwise. A donor that no longer
                    // retains frame 0 cannot cover this start, so the attempt
                    // fails closed rather than certify an unchecked stand-in.
                    let missing = if receipt.contiguous_through == Frame::new(0) {
                        Frame::new(0)
                    } else {
                        receipt
                            .contiguous_through
                            .as_i32()
                            .checked_add(1)
                            .map(Frame::new)
                            .ok_or(DropAbortReason::ResourceLimit)?
                    };
                    start = Some(start.map_or(missing, |current| std::cmp::min(current, missing)));
                }
            }
        }
        Ok(start)
    }

    /// Records a participant's announcement that it can currently serve a
    /// backfill range.
    ///
    /// The announcement is validated against the operation, the participant
    /// set, the already-agreed cut, and the canonical chunk layout for the
    /// announced range. It only widens which chunks a receiver may attribute;
    /// every installed value is still verified against the cut digest before
    /// Ready.
    pub(super) fn coordinated_drop_accept_backfill(
        &mut self,
        source_participant: u16,
        backfill: DropBackfill,
    ) -> Result<(), DropAbortReason> {
        let now = self.coordinated_drop_now();
        self.removal_note_proof(source_participant, &backfill);
        let Some(active) = self.coordinated_drop.active.as_mut() else {
            return Ok(());
        };
        if active.operation != backfill.operation {
            return Ok(());
        }
        if active.phase == CoordinatedDropPhase::Committed {
            return Ok(());
        }
        let Some(cut) = active.cut else {
            return Ok(());
        };
        // What this session lacks does not depend on the word of others.
        let own = active.reports.get(&active.local_participant).into_iter();
        let own_start = Self::coordinated_drop_start_for(active, own, cut)?;
        let required_start = match own_start {
            None => Self::coordinated_drop_required_start(active, cut)?,
            own_start => own_start,
        };
        let Some(start) = required_start else {
            return Ok(());
        };
        // Every chunk names the donor that produced it and the start of that
        // donor's whole range. Attribution therefore survives relaying and does
        // not depend on the chunk layout alone: two donors can share a layout
        // while disagreeing about the earlier inputs in the range.
        let range_start = backfill.range_start;
        if !range_start.is_valid() {
            // An invalid range identifier cannot describe any canonical grid.
            return Ok(());
        }
        if range_start > start {
            // A chunk from the donor's superseded (higher-start) grid. A
            // delayed report lowered the required start; the donor retries from
            // there. Never abort the removal on the stale copy.
            return Ok(());
        }
        // The cut may be a false one that is too far away.
        let plan = Self::coordinated_drop_backfill_plan(active.targets.len(), range_start, cut);
        let Ok(plan) = plan else {
            return Ok(());
        };
        let chunk_offset = usize::from(backfill.chunk_index)
            .checked_mul(plan.frames_per_chunk)
            .ok_or(DropAbortReason::ResourceLimit)?;
        let chunk_offset_i32 =
            i32::try_from(chunk_offset).map_err(|_error| DropAbortReason::ResourceLimit)?;
        let Some(expected_start) = range_start
            .as_i32()
            .checked_add(chunk_offset_i32)
            .map(Frame::new)
        else {
            return Err(DropAbortReason::ResourceLimit);
        };
        if backfill.start_frame != expected_start {
            // A chunk that does not sit at its index in the announced grid is
            // stale or from another layout; the donor retries the canonical one.
            return Ok(());
        }
        if !active.participants.contains(&backfill.donor)
            || active.trust.distrusted.contains(&backfill.donor)
            || active.trust.disputed.contains(&backfill.donor)
            || (source_participant != backfill.donor
                && !Self::removal_waited(active.trust.cut_at, now)
                && Self::removal_hears(&self.player_reg, backfill.donor, now))
        {
            // Only an operation participant can donate its history.
            return Ok(());
        }

        // Validate the whole chunk BEFORE any grid reset or donor change. A
        // malformed chunk from the wrong donor must not erase chunks this
        // receiver already accepted from a valid donor (PR #508 review).
        if backfill.chunk_count == 0 || plan.chunk_count != backfill.chunk_count {
            Self::coordinated_drop_discard_artifact(
                "backfill",
                DropAbortReason::ConflictingHistory,
            );
            return Ok(());
        }
        if backfill.frame_count == 0 || backfill.start_frame > cut {
            Self::coordinated_drop_discard_artifact(
                "backfill",
                DropAbortReason::ConflictingHistory,
            );
            return Ok(());
        }
        let expected_frames = std::cmp::min(
            plan.frames_per_chunk,
            plan.frame_count.saturating_sub(chunk_offset),
        );
        if usize::from(backfill.frame_count) != expected_frames {
            Self::coordinated_drop_discard_artifact(
                "backfill",
                DropAbortReason::ConflictingHistory,
            );
            return Ok(());
        }
        let input_width = crate::network::codec::encoded_len(&T::Input::default())
            .map_err(|_error| DropAbortReason::ResourceLimit)?;
        let frame_width = input_width
            .checked_mul(active.targets.len())
            .filter(|width| *width > 0)
            .ok_or(DropAbortReason::ResourceLimit)?;
        let expected_bytes = frame_width
            .checked_mul(usize::from(backfill.frame_count))
            .ok_or(DropAbortReason::ResourceLimit)?;
        if backfill.bytes.len() != expected_bytes {
            Self::coordinated_drop_discard_artifact(
                "backfill",
                DropAbortReason::ConflictingHistory,
            );
            return Ok(());
        }
        for frame_offset in 0..usize::from(backfill.frame_count) {
            for target_index in 0..active.targets.len() {
                let offset = frame_offset
                    .checked_mul(frame_width)
                    .and_then(|base| {
                        target_index
                            .checked_mul(input_width)
                            .and_then(|target_offset| base.checked_add(target_offset))
                    })
                    .ok_or(DropAbortReason::ResourceLimit)?;
                let end = offset
                    .checked_add(input_width)
                    .ok_or(DropAbortReason::ResourceLimit)?;
                let Some(encoded) = backfill.bytes.get(offset..end) else {
                    Self::coordinated_drop_discard_artifact(
                        "backfill",
                        DropAbortReason::ConflictingHistory,
                    );
                    return Ok(());
                };
                if let Err(reason) =
                    decode_coordinated_drop_backfill_input::<T::Input>(encoded, input_width)
                {
                    Self::coordinated_drop_discard_artifact("backfill", reason);
                    return Ok(());
                }
            }
        }

        // The donor must be the deterministic choice: the inventory-selected
        // donor when it is still reachable, otherwise the lowest participant
        // that announced a range covering the required start. An inventory
        // donor that has stopped responding no longer blocks a current-history
        // donor, so a peer that became able after the inventory snapshot can
        // still supply the range before the deadline.
        let inventory_donor = Self::coordinated_drop_selected_donor(active, start, cut)
            .filter(|donor| !Self::coordinated_drop_donor_unreachable(&self.player_reg, *donor));
        let announced_donor = active
            .donor_announcements
            .iter()
            .filter(|(participant, announcement)| {
                announcement.start_frame <= start
                    && !Self::coordinated_drop_donor_unreachable(&self.player_reg, **participant)
            })
            .map(|(&participant, announcement)| (participant, *announcement))
            .min_by_key(|(participant, _)| *participant);
        let announced_shape_matches =
            active
                .donor_announcements
                .get(&backfill.donor)
                .is_some_and(|announcement| {
                    announcement.start_frame == range_start
                        && announcement.chunk_count == backfill.chunk_count
                });
        let selected_announced =
            announced_donor.is_some_and(|(handle, _)| backfill.donor == handle);
        // Survivors keep independent views of which endpoints are responsive.
        // A survivor that still considers the selected donor reachable must not
        // discard the only chunks that are actually arriving: before any donor
        // has locked a grid, a valid announcement may supply the initial one.
        // Once a grid is locked, that donor alone owns it, so two donors can
        // never be interleaved. Installed values are canonical confirmed
        // inputs and each attempt still verifies the certified cut digest
        // before Ready, so the fallback changes availability, not history.
        let no_grid_locked = active.backfill_donor.is_none()
            && active.expected_backfill_chunks.is_none()
            && active.backfill_chunks.is_empty()
            && active.backfill_grid_source.is_none();
        let grid_source = if let Some(selected) = inventory_donor {
            if backfill.donor == selected {
                Some(BackfillGridSource::Inventory)
            } else if announced_shape_matches && no_grid_locked {
                Some(BackfillGridSource::Announced)
            } else {
                // A chunk from a non-selected inventory donor; its grid may be
                // self-consistent but is not the deterministic choice.
                return Ok(());
            }
        } else if announced_shape_matches && (selected_announced || no_grid_locked) {
            Some(BackfillGridSource::Announced)
        } else {
            None
        };
        let Some(grid_source) = grid_source else {
            // The donor set is computed from inventory reports and announced
            // ranges, and a donor's chunks can be reordered ahead of either.
            // The chunk cannot be attributed yet, but discarding it here is
            // safe: the donor retransmits every poll while the attempt is
            // active. Failing the certificate on this reorder converted a
            // transient ordering into a permanent fail-closed (N=3 lossy
            // retirement).
            return Ok(());
        };

        // The chunk is fully valid. Now a delayed inventory report that lowered
        // the required start, a different grid source, or a different donor may
        // replace the uninstalled grid; installed values stay subject to the
        // normal overlap check.
        if active
            .expected_backfill_start
            .is_some_and(|locked| locked > start)
            || active
                .backfill_grid_source
                .is_some_and(|existing| existing != grid_source)
            || active
                .backfill_donor
                .is_some_and(|locked| locked != backfill.donor)
        {
            reset_backfill_grid(active);
        }
        if active
            .expected_backfill_chunks
            .is_some_and(|expected| expected != backfill.chunk_count)
        {
            // A chunk from a different grid than the one this receiver already
            // locked belongs to a racing donor; discard it instead of failing
            // the certificate. The selected donor's chunks still arrive.
            return Ok(());
        }
        if active
            .expected_backfill_start
            .is_some_and(|expected| expected != range_start)
        {
            return Ok(());
        }
        // Install the donor/grid locks only after every shape check passed, so
        // a discarded malformed chunk cannot pin the receiver to that donor.
        active.backfill_donor = Some(backfill.donor);
        active
            .expected_backfill_chunks
            .get_or_insert(backfill.chunk_count);
        active.expected_backfill_start.get_or_insert(range_start);
        active.backfill_grid_source = Some(grid_source);
        if let Some(existing) = active.backfill_chunks.get(&backfill.chunk_index) {
            if existing != &backfill {
                Self::coordinated_drop_discard_artifact(
                    "backfill",
                    DropAbortReason::ConflictingHistory,
                );
                return Ok(());
            }
            return Ok(());
        }
        if active.backfill_chunks.len() >= usize::from(backfill.chunk_count) {
            return Err(DropAbortReason::ResourceLimit);
        }
        let relay_message = backfill.clone();
        let relay = match active.relayed_backfill.get(&backfill.chunk_index) {
            Some(existing) if existing != &backfill => {
                Self::coordinated_drop_discard_artifact(
                    "backfill",
                    DropAbortReason::ConflictingHistory,
                );
                return Ok(());
            },
            Some(_) => false,
            None => {
                active
                    .relayed_backfill
                    .insert(backfill.chunk_index, backfill.clone());
                true
            },
        };
        let relay_targets = active.targets.clone();
        active.trust.grid_from.insert(source_participant);
        active
            .backfill_chunks
            .insert(backfill.chunk_index, backfill);
        if relay {
            self.coordinated_drop_broadcast(
                DropControlMessage::Backfill(relay_message),
                &relay_targets,
            );
        }
        self.coordinated_drop_install_backfill()
    }

    /// Installs the chunks once all are here and somebody else vouches for them.
    pub(super) fn coordinated_drop_install_backfill(&mut self) -> Result<(), DropAbortReason> {
        if !self.removal_inputs_are_vouched()? {
            return Ok(());
        }
        loop {
            let (chunk, targets, announced_grid) = {
                let Some(active) = self.coordinated_drop.active.as_mut() else {
                    return Ok(());
                };
                let Some(chunk) = active.backfill_chunks.remove(&active.next_backfill_chunk) else {
                    break;
                };
                (
                    chunk,
                    active.targets.clone(),
                    active.backfill_grid_source == Some(BackfillGridSource::Announced),
                )
            };
            let input_width = crate::network::codec::encoded_len(&T::Input::default())
                .map_err(|_error| DropAbortReason::ResourceLimit)?;
            let frame_width = input_width
                .checked_mul(targets.len())
                .filter(|width| *width > 0)
                .ok_or(DropAbortReason::ResourceLimit)?;
            let expected_bytes = frame_width
                .checked_mul(usize::from(chunk.frame_count))
                .ok_or(DropAbortReason::ResourceLimit)?;
            if chunk.bytes.len() != expected_bytes {
                Self::coordinated_drop_discard_artifact(
                    "backfill",
                    DropAbortReason::ConflictingHistory,
                );
                return Ok(());
            }
            for (target_index, target) in targets.iter().enumerate() {
                let mut inputs = Vec::new();
                // alloc-bound: frame_count is bounded by the 1024-byte wire
                // chunk divided by the nonzero fixed frame width.
                inputs
                    // reserve-in-loop: one bounded target-local vector for atomic install.
                    .try_reserve_exact(usize::from(chunk.frame_count))
                    .map_err(|_error| DropAbortReason::ResourceLimit)?;
                for frame_offset in 0..usize::from(chunk.frame_count) {
                    let offset = frame_offset
                        .checked_mul(frame_width)
                        .and_then(|base| {
                            target_index
                                .checked_mul(input_width)
                                .and_then(|target_offset| base.checked_add(target_offset))
                        })
                        .ok_or(DropAbortReason::ResourceLimit)?;
                    let end = offset
                        .checked_add(input_width)
                        .ok_or(DropAbortReason::ResourceLimit)?;
                    let Some(encoded) = chunk.bytes.get(offset..end) else {
                        Self::coordinated_drop_discard_artifact(
                            "backfill",
                            DropAbortReason::ConflictingHistory,
                        );
                        return Ok(());
                    };
                    let input = match decode_coordinated_drop_backfill_input::<T::Input>(
                        encoded,
                        input_width,
                    ) {
                        Ok(input) => input,
                        Err(reason) => {
                            Self::coordinated_drop_discard_artifact("backfill", reason);
                            return Ok(());
                        },
                    };
                    let frame_offset = i32::try_from(frame_offset)
                        .map_err(|_error| DropAbortReason::ResourceLimit)?;
                    let frame = Frame::new(
                        chunk
                            .start_frame
                            .as_i32()
                            .checked_add(frame_offset)
                            .ok_or(DropAbortReason::ResourceLimit)?,
                    );
                    inputs.push(PlayerInput::new(frame, input));
                }
                let handle = PlayerHandle::new(usize::from(target.handle));
                match self.sync_layer.install_missing_backfill(handle, &inputs) {
                    Ok(installed) => {
                        if let Some(first) = Self::removal_first_new_frame(&chunk, installed) {
                            self.removal_note_handed_over(handle, first);
                        }
                    },
                    // This session has other inputs from the player itself. Another donor may agree.
                    Err(crate::sync_layer::TransactionalHistoryError::Queue {
                        source: crate::input_queue::RetainedHistoryError::ConflictingOverlap { .. },
                        ..
                    }) => {
                        self.removal_reject_donor(chunk.donor);
                        return Ok(());
                    },
                    Err(_) => return Err(DropAbortReason::MissingHistory),
                }
            }
            self.coordinated_drop_backfill_chunks =
                self.coordinated_drop_backfill_chunks.saturating_add(1);
            if announced_grid {
                self.coordinated_drop_announced_backfill_chunks = self
                    .coordinated_drop_announced_backfill_chunks
                    .saturating_add(1);
            }
            let Some(active) = self.coordinated_drop.active.as_mut() else {
                return Ok(());
            };
            active.next_backfill_chunk = active
                .next_backfill_chunk
                .checked_add(1)
                .ok_or(DropAbortReason::ResourceLimit)?;
        }
        Ok(())
    }

    /// Whether an unseen certificate has been corroborated by enough distinct
    /// endpoints that it must be applied.
    ///
    /// A commit body names no participant set and carries no signature, so an
    /// uninvolved receiver cannot fully verify it. Agreement from a second
    /// endpoint is the available certificate evidence: the real certificate is
    /// broadcast by every survivor, while one peer (or one faulty relay) must
    /// not be able to halt the session alone.
    ///
    /// The threshold counts the other members of the current membership epoch,
    /// not configured roster slots (#985). An epoch with only one other member
    /// has no second endpoint to corroborate: a two-player session, a
    /// three-slot roster after a certified drop, or one with a reserved
    /// hot-join slot. There the sole other member is enough. Otherwise this
    /// would ignore every copy of a certificate that removed this session, and
    /// a still-running target would keep playing on a history that already
    /// dropped it until its own `disconnect_timeout`. Only epoch members other
    /// than this session count as sources, so a reserved joiner or a departed
    /// endpoint is never evidence.
    ///
    /// The epoch is this session's own view, and it can differ from a peer's
    /// while an N-peer reactivation is half-applied (#1006). A target whose
    /// view still excludes the rejoined slot and has only one other member
    /// accepts that member's copy alone, as it did a moment earlier. A
    /// session whose view already counts the slot needs two copies, so it
    /// does not apply a lone certificate from a survivor still on the
    /// two-member epoch (see [`Self::coordinated_drop_membership_epoch`]).
    pub(super) fn coordinated_drop_unseen_commit_corroborated(
        &mut self,
        commit: DropCommit,
        source: Option<u16>,
    ) -> bool {
        let Some(source) = source else {
            // Internal/test copies come from this session's own validated path.
            return true;
        };
        let local_participant = self
            .player_reg
            .local_player_handles_iter()
            .filter_map(|handle| u16::try_from(handle.as_usize()).ok())
            .min();
        // Only another member of the current epoch is certificate evidence. A
        // reserved hot-join joiner can already reach this path over a running
        // link, and it must not halt a member on its own (#985 review).
        let epoch = self.coordinated_drop_membership_epoch();
        if Some(source) == local_participant || !epoch.contains(&source) {
            return false;
        }
        let other_members = epoch
            .iter()
            .filter(|member| Some(**member) != local_participant)
            .count();
        let needed = if other_members <= 1 { 1 } else { 2 };
        if !self
            .coordinated_drop
            .unseen_commits
            .iter()
            .any(|evidence| evidence.commit == commit)
        {
            while self.coordinated_drop.unseen_commits.len() >= self.num_players {
                self.coordinated_drop.unseen_commits.pop_front();
            }
            // alloc-bound: the journal is trimmed to `num_players` entries
            // immediately above.
            self.coordinated_drop
                .unseen_commits
                .push_back(UnseenCommitEvidence {
                    commit,
                    sources: std::collections::BTreeSet::new(),
                });
        }
        let Some(evidence) = self
            .coordinated_drop
            .unseen_commits
            .iter_mut()
            .find(|evidence| evidence.commit == commit)
        else {
            return false;
        };
        // The source set is bounded by the endpoint handles the transport can
        // attribute; the evidence journal itself is bounded by `num_players`.
        evidence.sources.insert(source);
        // Re-check recorded sources against the current epoch: a source that
        // has since been certified dropped no longer corroborates (#985
        // review round 2). O(sources × epoch), both at most `num_players`.
        let corroborating = evidence
            .sources
            .iter()
            .filter(|recorded| Some(**recorded) != local_participant && epoch.contains(recorded))
            .count();
        let corroborated = corroborating >= needed;
        if corroborated {
            self.coordinated_drop
                .unseen_commits
                .retain(|evidence| evidence.commit != commit);
        }
        corroborated
    }

    /// Records the highest cut applied for one operation identity.
    pub(super) fn coordinated_drop_record_closed_cut(&mut self, commit: &DropCommit) {
        let key = Self::coordinated_drop_operation_identity(commit.operation);
        if let Some((_, cut)) = self
            .coordinated_drop
            .closed_commit_cuts
            .iter_mut()
            .find(|(existing, _)| *existing == key)
        {
            *cut = std::cmp::max(*cut, commit.cut);
            return;
        }
        while self.coordinated_drop.closed_commit_cuts.len() >= self.num_players {
            self.coordinated_drop.closed_commit_cuts.pop_front();
        }
        // alloc-bound: the watermark journal is trimmed to `num_players`
        // entries immediately above.
        self.coordinated_drop
            .closed_commit_cuts
            .push_back((key, commit.cut));
    }

    /// Retains an applied certificate so a participant that missed the initial
    /// commit burst can recover when it retries its Ready report after every
    /// survivor closed the operation.
    pub(super) fn coordinated_drop_record_closed_commit(&mut self, closed: ClosedCommit) {
        if self
            .coordinated_drop
            .closed_commits
            .iter()
            .any(|existing| existing.commit == closed.commit)
        {
            return;
        }
        while self.coordinated_drop.closed_commits.len() >= self.num_players {
            self.coordinated_drop.closed_commits.pop_front();
        }
        // alloc-bound: the commit journal is trimmed to `num_players` entries
        // immediately above.
        self.coordinated_drop.closed_commits.push_back(closed);
    }

    /// Whether an operation identity has already committed at or above this
    /// cut. Such a commit is a delayed duplicate, not a new certificate.
    pub(super) fn coordinated_drop_commit_is_stale(&self, commit: &DropCommit) -> bool {
        let key = (
            commit.operation.coordinator,
            commit.operation.coordinator_generation,
            commit.operation.target_set_digest,
            commit.operation.participant_set_digest,
        );
        self.coordinated_drop
            .closed_commit_cuts
            .iter()
            .find(|(existing, _)| *existing == key)
            .is_some_and(|(_, cut)| commit.cut <= *cut)
    }

    /// Stages an authoritative commit on an active attempt.
    ///
    /// A commit can overtake the cut announcement and Ready round under loss.
    /// Adopt its certified cut and re-enter backfill so the local history is
    /// verified at the same cut before applying; a reporter that has already
    /// committed also counts as its ready transcript. Returns whether new
    /// information should be relayed.
    pub(super) fn coordinated_drop_stage_commit_locked(
        active: &mut CoordinatedDropAttempt<T::Address>,
        commit: DropCommit,
        reporter: Option<u16>,
    ) -> Result<bool, DropAbortReason> {
        if !commit.cut.is_valid() {
            return Err(DropAbortReason::ConflictingHistory);
        }
        let mut relay = false;
        if let Some(cut) = active.cut {
            if cut != commit.cut {
                return Err(DropAbortReason::ConflictingHistory);
            }
        } else {
            active.cut = Some(commit.cut);
            active.phase = CoordinatedDropPhase::Backfill;
            relay = true;
        }
        active
            .ready
            .adopt_digest(commit.cut, commit.cut_digest)
            .map_err(|_conflict| DropAbortReason::ConflictingHistory)?;
        if let Some(reporter) = reporter {
            if active.participants.contains(&reporter) {
                relay |= active
                    .ready
                    .record_locked(reporter, commit.cut, commit.cut_digest)
                    .map_err(|_conflict| DropAbortReason::ConflictingHistory)?;
            }
        }
        active.pending_commit = Some(commit);
        Ok(relay)
    }

    /// Caps what this session reports once halted at the cut of a certificate it did not apply.
    /// The mesh dropped the target there, so frames past the cut are not the mesh's (#1138).
    fn cap_at_unapplied_cut(&mut self, commit: &DropCommit) {
        if commit.cut.is_valid() && !self.coordinated_drop_applied(commit) {
            self.cap_halted_confirmation(commit.cut);
        }
    }

    /// Whether this session itself applied the removal `commit` certifies.
    fn coordinated_drop_applied(&self, commit: &DropCommit) -> bool {
        self.coordinated_drop
            .committed
            .values()
            .any(|fence| fence.operation == commit.operation)
            || self.coordinated_drop_commit_is_stale(commit)
    }

    /// Hears a certificate after this session halted: the survivors' cut can arrive last (#1138).
    ///
    /// A cut below what the session can still report needs the same evidence that would halt a
    /// running session, or one peer could pull the reported frame back. Until it has that evidence
    /// it does not acknowledge, because the ack stops the other members' copies.
    pub(super) fn coordinated_drop_hear_commit_while_halted(
        &mut self,
        commit: DropCommit,
        source: u16,
    ) {
        if self.coordinated_drop_applied(&commit) {
            return;
        }
        let coordinator = PlayerHandle::new(usize::from(commit.operation.coordinator));
        let lowers_cap = self
            .halt_confirmed_ceiling
            .into_iter()
            .chain(self.halt_final_frame)
            .all(|limit| commit.cut < limit)
            && self.coordinated_drop_target_generation_acceptable(
                coordinator,
                commit.operation.coordinator_generation,
            );
        if lowers_cap {
            if !self.coordinated_drop_unseen_commit_corroborated(commit, Some(source)) {
                return;
            }
            self.cap_at_unapplied_cut(&commit);
        }
        if !self.coordinated_drop_knows_operation(commit.operation) {
            self.coordinated_drop_ack_unknown_commit(commit);
        }
    }

    /// Halts on a certificate that removed or omitted this session.
    fn coordinated_drop_halt_on_unknown_commit(&mut self, commit: DropCommit) {
        self.cap_at_unapplied_cut(&commit);
        self.enter_fail_closed_disconnect_state_at(self.confirmed_frame_fold());
        self.coordinated_drop_ack_unknown_commit(commit);
    }

    pub(super) fn coordinated_drop_accept_commit(
        &mut self,
        commit: DropCommit,
        source: Option<u16>,
    ) -> Result<(), DropAbortReason> {
        if self
            .coordinated_drop
            .committed
            .values()
            .any(|fence| fence.operation == commit.operation && fence.cut == commit.cut)
        {
            return Ok(());
        }
        if self
            .coordinated_drop
            .committed
            .values()
            .any(|fence| fence.operation == commit.operation && fence.cut != commit.cut)
        {
            // Two different cuts for one operation can never both be applied. One member alone may
            // lie about it (#1305).
            return if self.coordinated_drop_unseen_commit_corroborated(commit, source) {
                Err(DropAbortReason::ConflictingHistory)
            } else {
                Ok(())
            };
        }
        // An unknown certificate carries no participant or target set to
        // verify, so the operation's embedded coordinator and that handle's
        // membership generation are the only authority a receiver can check.
        // A certificate naming a coordinator generation this endpoint has
        // already moved past is stale (for example a departed hot-join
        // generation or an operation from before the current membership era)
        // and must not halt the live session. Internal copies bypass the
        // fence: they are this session's own validated attempt.
        if source.is_some() {
            let coordinator = PlayerHandle::new(usize::from(commit.operation.coordinator));
            if !self.coordinated_drop_target_generation_acceptable(
                coordinator,
                commit.operation.coordinator_generation,
            ) {
                return Ok(());
            }
        }
        // A delayed duplicate for an identity whose committed cut the closed
        // journal already forgot is still stale, never a new certificate.
        let known_operation = self.coordinated_drop_knows_operation(commit.operation);
        if known_operation {
            // Known operations keep their validated ordering rules below.
        } else if self.coordinated_drop_commit_is_stale(&commit) {
            return Ok(());
        }
        // An operation this endpoint never observed can only be treated as a
        // removal certificate when more than one endpoint agrees on it. Known
        // operations keep their validated ordering rules below. A commit body
        // names no participant set and carries no signature, so even the named
        // coordinator's copy is unverifiable on its own; the real certificate
        // is broadcast by every survivor. Without signatures, a colluding
        // strict majority is indistinguishable from a real certificate; the
        // session trust model already assumes cooperative peers (the same
        // assumption as input exchange). Corroboration keeps a single faulty or
        // hostile peer from halting a live session.
        if !self.coordinated_drop_knows_operation(commit.operation)
            && !self.coordinated_drop_unseen_commit_corroborated(commit, source)
        {
            return Ok(());
        }
        // A committed certificate for an operation this endpoint has never
        // observed can only be one that removed this session (as a target) or
        // omitted it. That verdict applies even while ANOTHER attempt is active:
        // a live target with its own concurrent operation must not keep Running
        // on a history that already dropped it. Operations this endpoint HAS
        // observed (active, deferred, rejected, or closed) keep the ordering
        // rules below instead.
        let active_operation = self
            .coordinated_drop
            .active
            .as_ref()
            .map(|active| active.operation);
        if matches!(
            (
                active_operation,
                self.coordinated_drop_knows_operation(commit.operation)
            ),
            (Some(active), false) if active != commit.operation
        ) {
            if self.removal_adopt_certificate(commit) {
                return Ok(());
            }
            self.coordinated_drop_halt_on_unknown_commit(commit);
            return Ok(());
        }
        let Some(active_operation) = self
            .coordinated_drop
            .active
            .as_ref()
            .map(|active| active.operation)
        else {
            // An unknown one has the word of two members already. One alone must not halt this
            // session, or make it join (#1305).
            if known_operation && !self.coordinated_drop_unseen_commit_corroborated(commit, source)
            {
                return Ok(());
            }
            if self.removal_join_certificate(commit) {
                return Ok(());
            }
            // The commit is for an operation this session never observed. It is
            // either a stale retransmission (already closed) or this session was
            // omitted from the certificate (including being the drop target).
            // Continuing Running in the latter case would fork the confirmed
            // history, so cap confirmation here. Acknowledge so the survivors
            // can stop retransmitting; a repeated commit re-acknowledges.
            if self
                .coordinated_drop
                .closed
                .iter()
                .any(|closed| *closed == commit.operation)
            {
                return Ok(());
            }
            self.coordinated_drop_halt_on_unknown_commit(commit);
            return Ok(());
        };
        if active_operation != commit.operation {
            let same_removal = Self::coordinated_drop_operation_identity(commit.operation)
                == Self::coordinated_drop_operation_identity(active_operation);
            if same_removal {
                if self.coordinated_drop_unseen_commit_corroborated(commit, source)
                    && !self.removal_adopt_certificate(commit)
                {
                    self.cap_at_unapplied_cut(&commit);
                    return Err(DropAbortReason::ParticipantLost);
                }
                return Ok(());
            }
            if Self::coordinated_drop_operation_cmp(commit.operation, active_operation)
                == std::cmp::Ordering::Less
            {
                return Ok(());
            }
            // A commit for a different known operation can only make this
            // attempt yield when it carries the same evidence a certificate
            // needs; one peer must not fail-close an active attempt.
            if self.coordinated_drop_unseen_commit_corroborated(commit, source) {
                self.cap_at_unapplied_cut(&commit);
                return Err(DropAbortReason::ParticipantLost);
            }
            return Ok(());
        }
        let Some(phase) = self
            .coordinated_drop
            .active
            .as_ref()
            .map(|active| active.phase)
        else {
            return Ok(());
        };
        if phase == CoordinatedDropPhase::Committed {
            return Ok(());
        }
        if source == Some(commit.operation.coordinator) {
            // A commit from the real coordinator is proof it is alive even when
            // the cut/Ready messages were lost; refresh the failover silence
            // window before borrowing the attempt mutably.
            self.coordinated_drop_record_coordinator_heard(commit.operation);
        }
        // A lone participant that is not the authority could halt the others with a false
        // certificate while the authority is still there to send the true one (#1305).
        let corroborated = self.coordinated_drop_unseen_commit_corroborated(commit, source);
        let trusted = corroborated || self.removal_source_may_decide(source);
        let Some(active) = self.coordinated_drop.active.as_mut().filter(|_| trusted) else {
            return Ok(());
        };
        // This session confirmed more, so it cannot apply the cut. Two members that hold the
        // certificate play on without it, though, and then it must halt.
        if commit.cut < active.held_at {
            if corroborated {
                self.cap_at_unapplied_cut(&commit);
                return Err(DropAbortReason::ConflictingHistory);
            }
            return Ok(());
        }
        if corroborated {
            active.trust.certified = Some((commit.cut, commit.cut_digest));
        }
        // The transport source may be a relay rather than the committer, so it
        // is not counted as a ready witness here. Ready/Committed *reports*
        // carry their participant identity and supply the quorum evidence.
        if Self::coordinated_drop_stage_commit_locked(active, commit, None).is_ok() {
            return Ok(());
        }
        // The latest word of an authority counts until this session has voted. A certificate that
        // two members hold is final, whatever this session voted for.
        if corroborated {
            Self::removal_reset_cut(active);
        } else if !Self::removal_forget_cut(active) {
            Self::coordinated_drop_discard_artifact("commit", DropAbortReason::ConflictingHistory);
            return Ok(());
        }
        Self::coordinated_drop_stage_commit_locked(active, commit, None).map(|_relay| ())
    }
}
