//! Disconnect-witness provenance and freeze-frame convergence for
//! [`SpectatorSession`].
//!
//! Extracted from `p2p_spectator_session.rs` as a behavior-preserving module
//! split (#593). This module owns the spectator's per-host drop-witness table,
//! epoch watermark, freeze-frame convergence, and canonical snapshot commit. It
//! is an inherent-method module, so the public API does not change.

use super::*;

impl<T: Config> SpectatorSession<T> {
    /// Returns the dropped-slot freeze frame (`ConnectionStatus.last_frame`) that
    /// `host_index` reported for `player_index` in its staged snapshot at `frame`,
    /// or `None` if there is no matching snapshot, the host does not report that
    /// slot as disconnected there, or the report was stale on arrival: an
    /// earlier drop cycle than the host's own stream had already reported, whose
    /// freeze says nothing about the cycle at `frame` (#1101).
    fn snapshot_freeze_frame(
        &self,
        host_index: usize,
        frame: Frame,
        player_index: usize,
    ) -> Option<Frame> {
        let buffer_index = frame.buffer_index(self.buffer_size)?;
        let snapshot = self
            .host_snapshots
            .get(host_index)?
            .get(buffer_index)?
            .as_ref()?;
        if snapshot.frame != frame {
            return None;
        }
        let status = snapshot.status.get(player_index)?;
        if !status.disconnected || snapshot.stale.contains(player_index) {
            return None;
        }
        Some(status.last_frame)
    }

    /// Folds a dropped slot's freeze frame down to the global minimum reported by
    /// ANY connected host with a staged snapshot at `frame`, returning the
    /// converged status.
    ///
    /// This is the spectator analog of the mesh's asymmetric-loss convergence
    /// (c25fc1f): under packet loss two hosts can freeze the same dropped peer at
    /// DIFFERENT frames. The spectator replays a dropped slot from `self.inputs[F]`
    /// where `F` is the adopted freeze frame, so it must adopt the GLOBAL-MIN `F`
    /// across all hosts — that is the only frame every survivor confirmed the same
    /// value for. The existing [`merge_connection_status`] converges DOWN only when
    /// the host reporting the lower `F` becomes the canonical committer; if a host
    /// with the higher `F` is permanently canonical (e.g. always host index 0),
    /// the lower-`F` host's value is never folded in and the spectator replays a
    /// frozen value from the non-overlapping region that no other host vouched for.
    /// Pre-folding the canonical status against every connected host's staged
    /// freeze frame closes that gap regardless of canonical-host selection.
    fn converged_drop_status(
        &self,
        canonical_host_index: usize,
        frame: Frame,
        player_index: usize,
        canonical_status: ConnectionStatus,
    ) -> ConnectionStatus {
        if !canonical_status.disconnected {
            return canonical_status;
        }
        let mut converged = canonical_status;
        for other_host_index in 0..self.hosts.len() {
            if other_host_index == canonical_host_index {
                continue;
            }
            if self.host_is_disconnect_pending(other_host_index) {
                continue;
            }
            if let Some(other_freeze_frame) =
                self.snapshot_freeze_frame(other_host_index, frame, player_index)
            {
                converged.last_frame = std::cmp::min(converged.last_frame, other_freeze_frame);
            }
        }
        converged
    }

    /// Folds `host_index`'s raw forwarded connect-status report into the per-host
    /// epoch watermark ([`Self::host_status_epoch`]) and disconnect-witness table
    /// ([`Self::host_drop_witness`]).
    ///
    /// For every slot: a report is stale unless its [`ConnectionStatus::epoch`]
    /// is at or after the host's epoch high-water ([`epoch_at_or_after`]): a
    /// reordered earlier-cycle packet, or one exactly half the epoch space away,
    /// which serial order cannot place. A report that is not stale, connected
    /// or disconnected, sets the high-water to its epoch. Then, for a slot the
    /// host reports **disconnected** whose report is not stale (i.e. it is the
    /// current cycle), record/refresh the witness: a strictly newer
    /// epoch resets it to the new drop cycle; the same epoch max-merges the freeze
    /// (retransmits / pre-convergence-high views). A drop report at a strictly
    /// older epoch is a reordered earlier-cycle packet and is ignored — closing
    /// the cross-cycle stale-re-arm fail-open that a freeze-only witness could not
    /// discriminate.
    ///
    /// Returns the slots whose report was stale, which the staged snapshot keeps
    /// so that freeze convergence ignores them too (#1101), or `None` if a stale
    /// slot could not be recorded: the caller then drops the host rather than
    /// fold a stale freeze, and this function has changed nothing, since it marks
    /// every stale slot before it touches a witness or high-water. Epochs are
    /// ordered by [`epoch_newer`], which holds across the `u16` wrap (#1119).
    pub(super) fn witness_host_status_reports(
        &mut self,
        host_index: usize,
        status_snapshot: &[ConnectionStatus],
    ) -> Option<StaleSlots> {
        let mut stale = StaleSlots::default();
        if let Some(epoch_row) = self.host_status_epoch.get(host_index) {
            for (player_index, (status, seen)) in status_snapshot.iter().zip(epoch_row).enumerate()
            {
                let is_stale = seen.is_some_and(|seen| !epoch_at_or_after(status.epoch, seen));
                if is_stale && !stale.mark(player_index) {
                    report_violation_to!(
                        &self.violation_observer,
                        ViolationSeverity::Error,
                        ViolationKind::InternalError,
                        "spectator could not record host {}'s stale status for player {}; dropping the host",
                        host_index,
                        player_index
                    );
                    return None;
                }
            }
        }
        let (Some(witness_row), Some(epoch_row)) = (
            self.host_drop_witness.get_mut(host_index),
            self.host_status_epoch.get_mut(host_index),
        ) else {
            return Some(stale);
        };
        for (player_index, status) in status_snapshot.iter().enumerate() {
            let Some(seen) = epoch_row.get_mut(player_index) else {
                continue;
            };
            if stale.contains(player_index) {
                continue;
            }
            *seen = Some(status.epoch);
            if !status.disconnected {
                continue;
            }
            let Some(slot) = witness_row.get_mut(player_index) else {
                continue;
            };
            *slot = Some(match *slot {
                // Strictly newer cycle: reset to this drop.
                Some(witness) if epoch_newer(status.epoch, witness.epoch) => DropWitness {
                    freeze: status.last_frame,
                    epoch: status.epoch,
                },
                // Same cycle: max-merge the freeze.
                Some(witness) if status.epoch == witness.epoch => DropWitness {
                    freeze: witness.freeze.max(status.last_frame),
                    epoch: witness.epoch,
                },
                // Neither newer nor the same: a report that is not stale gets
                // here only if the witness lags it by half the epoch space or
                // more (serial order is not transitive), which takes about 16k
                // unseen drops. Keep the older witness, the safe direction.
                Some(witness) => witness,
                None => DropWitness {
                    freeze: status.last_frame,
                    epoch: status.epoch,
                },
            });
        }
        Some(stale)
    }

    /// Classifies whether a `disconnected -> connected` report from
    /// `host_index` for `player_index` may be followed as a genuine
    /// reactivation.
    ///
    /// `Witnessed` iff the spectator's slot is currently latched disconnected,
    /// AND `host_index`'s own gossip has reported that slot disconnected at a
    /// freeze frame `>=` the latched freeze (since the last followed reactivation
    /// consumed the witness for this player — [`Self::consume_drop_witnesses`]),
    /// AND the `incoming_epoch` of the connected report being merged is `>=` that
    /// witnessed drop's [`ConnectionStatus::epoch`].
    ///
    /// The freeze comparison accepts every genuine current-drop witness once the
    /// latch has converged at or below that host's view (the host reported the
    /// drop at its own possibly-higher view; the latch converges DOWN). The
    /// EPOCH comparison is what discriminates drop CYCLES, which the freeze
    /// cannot: an earlier cycle's pre-convergence-high freeze can numerically
    /// cover a later drop's converged (global-min) freeze (a rejoin re-bases
    /// `last_frame` to `activation_frame - 1`). A genuine reactivation bumps the
    /// generation strictly past the drop it re-opens, so its connected report
    /// carries `epoch > witnessed.epoch`; a reordered PRE-drop connected snapshot
    /// carries the older pre-drop epoch (`< witnessed.epoch`) and is rejected
    /// (the within-cycle fail-open). Paired with the witness's own stale-drop
    /// rejection in [`Self::witness_host_status_reports`], a reordered earlier
    /// drop can no longer re-arm consumed provenance either (the cross-cycle
    /// fail-open). `>=` (not `>`) is deliberate: in the legacy uniform-epoch
    /// world every report shares epoch `0`, so the comparison is inert and the
    /// gate reduces to the freeze-only behavior — no regression for peers that
    /// do not arm the epoch.
    ///
    /// One transient micro-window still fails closed (the safe direction,
    /// self-correcting): a genuine witness whose own freeze sits BELOW a
    /// still-unconverged latch — possible only when all its drop-era arrivals
    /// are retransmits masked by first-writer staging — is blocked until its next
    /// fresh drop-bearing packet converges the latch down. When the slot is not
    /// latched disconnected the returned value is inert (only the
    /// `(disconnected, connected)` merge arm consults it).
    pub(super) fn reactivation_provenance(
        &self,
        host_index: usize,
        player_index: usize,
        incoming_epoch: u16,
    ) -> ReactivationProvenance {
        let witness = self
            .host_drop_witness
            .get(host_index)
            .and_then(|row| row.get(player_index))
            .copied()
            .flatten();
        let Some(witness) = witness else {
            return ReactivationProvenance::Unwitnessed;
        };
        match self.host_connect_status.get(player_index) {
            Some(current)
                if current.disconnected
                    && witness.freeze >= current.last_frame
                    && epoch_at_or_after(incoming_epoch, witness.epoch) =>
            {
                ReactivationProvenance::Witnessed
            },
            Some(_) | None => ReactivationProvenance::Unwitnessed,
        }
    }

    /// Consumes every host's disconnect witness for `player_index` after a
    /// reactivation FOLLOW: provenance for the drop that was just re-opened
    /// must not survive into the next drop cycle, because a host's own
    /// (possibly pre-convergence-high) view of THIS drop can numerically cover
    /// the NEXT drop's converged freeze and would otherwise authorize
    /// resurrecting it. A live host that witnesses the next drop
    /// re-establishes its witness on its next drop-bearing packet (gossip
    /// rides every packet); a host whose drop reports all arrived before the
    /// follow fails closed at the frozen label, the safe direction — except
    /// when the spectator itself authors the next freeze by committing that
    /// host's stale staged drop snapshot, in which case the commit re-arms the
    /// committing host ([`Self::witness_adopted_drop`]) so the freeze stays
    /// re-openable.
    fn consume_drop_witnesses(&mut self, player_index: usize) {
        for witness in &mut self.host_drop_witness {
            if let Some(slot) = witness.get_mut(player_index) {
                *slot = None;
            }
        }
    }

    /// Re-arms the COMMITTING host's disconnect witness at the adopted freeze
    /// frame and generation (mirroring [`Self::witness_host_status_reports`]'s
    /// newer-resets / same-max-merges policy) when the `(connected,
    /// disconnected)` ADOPT arm of [`merge_connection_status`] fires at commit
    /// time.
    ///
    /// Needed because witnessing is otherwise arrival-time only
    /// ([`Self::handle_host_input`]) while adoption happens at COMMIT time: a
    /// followed reactivation can consume the witness table between the two, so
    /// a stale STAGED drop snapshot that then commits would re-freeze the slot
    /// with the committing host's witness left `None` — a spectator-authored
    /// freeze that the host's own later connected gossip could never re-open
    /// (permanent freeze). Re-arming the committing host at the freeze it just
    /// latched keeps the spectator's adopt self-consistent: per-host in-order
    /// delivery guarantees that host's later connected report postdates this
    /// drop in its own stream, so following it merely undoes the spectator's
    /// own adopt. See the adopt-arm interaction notes on
    /// [`merge_connection_status`] for the analyzed soundness cost.
    pub(super) fn witness_adopted_drop(
        &mut self,
        host_index: usize,
        player_index: usize,
        freeze: Frame,
        epoch: u16,
    ) {
        if let Some(slot) = self
            .host_drop_witness
            .get_mut(host_index)
            .and_then(|witness| witness.get_mut(player_index))
        {
            *slot = Some(match *slot {
                Some(witness) if epoch_newer(epoch, witness.epoch) => DropWitness { freeze, epoch },
                Some(witness) if epoch == witness.epoch => DropWitness {
                    freeze: witness.freeze.max(freeze),
                    epoch: witness.epoch,
                },
                Some(witness) => witness,
                None => DropWitness { freeze, epoch },
            });
        }
    }

    pub(super) fn try_commit_ready_frames(&mut self) {
        self.try_commit_ready_frames_with_pending_host(None);
    }

    pub(super) fn try_commit_ready_frames_with_pending_host(
        &mut self,
        pending_host_to_include: Option<usize>,
    ) {
        loop {
            if self.spectator_divergence.is_some() {
                return;
            }

            let Some(next_frame) = self.last_recv_frame.checked_add(1) else {
                return;
            };
            let canonical_host_index = (0..self.hosts.len())
                .find(|&index| !self.host_is_disconnect_pending(index))
                .or(pending_host_to_include);
            let Some(canonical_host_index) = canonical_host_index else {
                return;
            };
            if !self.snapshot_is_complete(canonical_host_index, next_frame) {
                return;
            }

            if self.detect_snapshot_disagreement(
                canonical_host_index,
                next_frame,
                !self.has_surviving_host(),
            ) {
                return;
            }

            self.commit_canonical_snapshot(canonical_host_index, next_frame);
        }
    }

    fn detect_snapshot_disagreement(
        &mut self,
        canonical_host_index: usize,
        frame: Frame,
        compare_disconnect_pending: bool,
    ) -> bool {
        let primary_addr = match self.hosts.get(canonical_host_index) {
            Some(host) => host.peer_addr(),
            None => return false,
        };

        for host_index in 0..self.hosts.len() {
            if host_index == canonical_host_index {
                continue;
            }
            if self.host_is_disconnect_pending(host_index) && !compare_disconnect_pending {
                continue;
            }
            let conflicting_addr = match self.hosts.get(host_index) {
                Some(host) => host.peer_addr(),
                None => continue,
            };

            for player_index in 0..self.num_players {
                let Some(primary_input) =
                    self.snapshot_input(canonical_host_index, frame, player_index)
                else {
                    continue;
                };
                let Some(conflicting_input) = self.snapshot_input(host_index, frame, player_index)
                else {
                    continue;
                };
                if !primary_input.equal(&conflicting_input, true) {
                    self.latch_spectator_divergence(
                        frame,
                        PlayerHandle::new(player_index),
                        primary_addr,
                        conflicting_addr,
                    );
                    return true;
                }
            }
        }

        false
    }

    pub(super) fn commit_canonical_snapshot(&mut self, host_index: usize, frame: Frame) {
        let Some(buffer_index) = frame.buffer_index(self.buffer_size) else {
            return;
        };

        for player_index in 0..self.num_players {
            let Some(input) = self.snapshot_input(host_index, frame, player_index) else {
                return;
            };
            if let Some(slot) = self
                .inputs
                .get_mut(buffer_index)
                .and_then(|frame_inputs| frame_inputs.get_mut(player_index))
            {
                *slot = input;
            } else {
                report_violation_to!(
                    &self.violation_observer,
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "spectator: canonical input slot missing for player {} at frame {}",
                    player_index,
                    frame
                );
                return;
            }
        }

        for player_index in 0..self.num_players {
            // Re-borrow per player so `converged_drop_status` (which borrows
            // `&self.host_snapshots`/`&self.hosts`) does not conflict with the
            // mutable `host_connect_status` borrow below.
            let Some((canonical_status, stale)) = self
                .host_snapshots
                .get(host_index)
                .and_then(|host| host.get(buffer_index))
                .and_then(Option::as_ref)
                .and_then(|snapshot| {
                    snapshot
                        .status
                        .get(player_index)
                        .map(|status| (*status, snapshot.stale.contains(player_index)))
                })
            else {
                report_violation_to!(
                    &self.violation_observer,
                    ViolationSeverity::Error,
                    ViolationKind::InternalError,
                    "spectator: canonical status missing for player {} at frame {}",
                    player_index,
                    frame
                );
                return;
            };
            // The canonical host's own report for this slot is an earlier
            // cycle's, which its stream had already moved past: the latch
            // already holds what that host reported since (#1101).
            if stale {
                continue;
            }
            // Converge a dropped slot's freeze frame DOWN to the global minimum
            // across every connected host with a staged snapshot at this frame —
            // not just the canonical host. Without this, a host that permanently
            // holds the canonical role while reporting a HIGHER freeze frame makes
            // the spectator replay `self.inputs[F_high]`, a frozen value from the
            // non-overlapping region that the lower-`F` host never vouched for
            // (the c25fc1f asymmetric-loss desync, spectator-side).
            let status =
                self.converged_drop_status(host_index, frame, player_index, canonical_status);
            let provenance = self.reactivation_provenance(host_index, player_index, status.epoch);
            let prior_latch = self.host_connect_status.get(player_index).copied();
            let prior_freeze = prior_latch
                .filter(|slot| slot.disconnected)
                .map(|slot| slot.last_frame);
            let outcome = self.host_connect_status.get_mut(player_index).map_or(
                MergeOutcome::NoTransition,
                |slot| {
                    // Reactivation-safe merge rather than raw overwrite: the canonical
                    // host can oscillate across frames (redundant hosts failing over
                    // under asymmetric loss), so a later canonical host that reports a
                    // dropped slot disconnected at a HIGHER last_frame would otherwise
                    // raise this spectator's already-frozen freeze frame and push the
                    // input-status path back to `Confirmed` for frames the mesh already
                    // froze. The merge converges a dropped slot's freeze `last_frame`
                    // DOWN to the mesh global-min and never raises it — the spectator
                    // analog of the protocol `on_input` convergence (audit F4,
                    // Session 20). It still FOLLOWS a genuine disconnected->connected
                    // reactivation (so hot-join re-opens are tracked), but only from a
                    // canonical host whose own gossip has witnessed the latched drop
                    // (`reactivation_provenance`): a stale lagging host that never
                    // observed the drop and becomes canonical can no longer resurrect
                    // a permanently-dropped slot's label (the critic-#1 reactivation
                    // residual). A fresh drop is still adopted. The only consumer of
                    // `host_connect_status` that this affects is the `inputs_at_frame`
                    // input-status path: the spectator never fills `pending_output`
                    // for these host endpoints, so `host.poll` reads the slice but
                    // never transmits it.
                    merge_connection_status(slot, status, provenance)
                },
            );
            match outcome {
                MergeOutcome::FollowedReactivation => {
                    // The frames committed before this one inside the closed
                    // frozen era keep their frozen label (#1033).
                    if let Some(freeze) = prior_freeze {
                        self.record_frozen_era(player_index, freeze, frame);
                    }
                    // A follow consumes every host's witness for this player:
                    // the re-opened drop's provenance (possibly a
                    // pre-convergence-high view) must not be allowed to
                    // authorize re-opening the NEXT drop, whose converged
                    // freeze it can numerically cover.
                    self.consume_drop_witnesses(player_index);
                },
                MergeOutcome::AdoptedDrop => {
                    // An adopt re-arms the COMMITTING host's witness at the
                    // adopted freeze: the spectator just made this host's
                    // report the latch, so the host's own later connected
                    // report (which postdates the drop in its in-order stream)
                    // must stay able to undo the spectator's own adopt — even
                    // when a follow consumed the arrival-time witness between
                    // staging and commit (`witness_adopted_drop`).
                    self.witness_adopted_drop(
                        host_index,
                        player_index,
                        status.last_frame,
                        status.epoch,
                    );
                },
                MergeOutcome::NoTransition => {},
            }
            // An adopted drop, or a freeze lowered by this commit, relabels
            // the frames it froze (#1039).
            if self.latch_froze_more(player_index, prior_latch) {
                self.relabel_current_cycle(player_index);
            }
        }

        self.label_committed_frame(frame);

        if let Some(host) = self.hosts.get_mut(host_index) {
            host.update_local_frame_advantage(frame);
            if let Some(slot) = self.canonical_hosts.get_mut(buffer_index) {
                *slot = Some(CanonicalFrameHost {
                    frame,
                    addr: host.peer_addr(),
                });
            }
        }

        self.last_recv_frame = frame;
    }

    /// Stages one input `host_index` forwarded, with the connect-status
    /// snapshot it carried, and commits any frames it completes.
    ///
    /// Returns `false` when the host must be dropped: the input was already
    /// acked, so it will not be re-sent, but this spectator could not stage it
    /// (an allocation failed, or its slot still holds an unresolved frame,
    /// #1147), and its frame could never complete. Dropping the host makes that
    /// visible, as for an input without a snapshot.
    pub(super) fn handle_host_input<S>(
        &mut self,
        host_index: usize,
        input: PlayerInput<T::Input>,
        player: PlayerHandle,
        status_snapshot: S,
        addr: T::Address,
    ) -> bool
    where
        S: Into<Arc<[ConnectionStatus]>>,
    {
        let status_snapshot = status_snapshot.into();
        // Validate frame before using as index - negative frames would wrap around
        if input.frame.is_null() || input.frame.as_i32() < 0 {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::FrameSync,
                "Received input with invalid frame {:?} for player {} - ignoring",
                input.frame,
                player
            );
            return true;
        }

        // Validate player handle is in bounds
        if player.as_usize() >= self.num_players {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "Received input for player {} but only {} players configured - ignoring",
                player,
                self.num_players
            );
            return true;
        }

        // Record this host's own gossip into the per-host disconnect-witness
        // table BEFORE staging: every connect-status observation from a host
        // flows through this single chokepoint (staged snapshots are derived
        // from `status_snapshot`), so the table sees each host's stream
        // regardless of which host is canonical, of arrival order, and of the
        // first-writer-wins staged-snapshot policy below (which would mask a
        // retransmitted frame's newer status).
        let Some(stale) = self.witness_host_status_reports(host_index, &status_snapshot) else {
            return false;
        };

        let Some(frame_index) = input.frame.buffer_index(self.buffer_size) else {
            return true;
        };

        let mut same_host_conflict = false;
        {
            let Some(host_ring) = self.host_snapshots.get_mut(host_index) else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::InternalError,
                    "Received input from unknown host index {} - ignoring",
                    host_index
                );
                return true;
            };
            let Some(slot) = host_ring.get_mut(frame_index) else {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::InternalError,
                    "Failed to stage input at frame {} - frame index {} out of bounds",
                    input.frame,
                    frame_index
                );
                return true;
            };
            if !matches!(slot, Some(snapshot) if snapshot.frame == input.frame) {
                // The slot still holds a frame this spectator has not resolved:
                // this host ran a whole ring past `last_recv_frame` while a
                // silent canonical host held commits back. That frame was
                // acked and will not be re-sent, so overwriting it would wedge
                // the spectator once this host is promoted (#1147). A host
                // that far ahead of the stream cannot be followed: once
                // promoted, its frames would overwrite inputs not yet played
                // (`SpectatorTooFarBehind`). Drop it, which the user sees.
                // After a divergence latch nothing commits again and the
                // session is already terminal, so no host is dropped for it.
                if let Some(unresolved) = slot
                    .as_ref()
                    .map(|snapshot| snapshot.frame)
                    .filter(|&frame| frame > self.last_recv_frame)
                    .filter(|_| self.spectator_divergence.is_none())
                {
                    // A host already leaving this poll, such as one dropped for
                    // an earlier input of the same batch, is not reported again.
                    if !self.disconnecting_hosts.contains(&host_index) {
                        report_violation_to!(
                            &self.violation_observer,
                            ViolationSeverity::Warning,
                            ViolationKind::FrameSync,
                            "spectator: host {} sent frame {}, a whole buffer past its unresolved frame {} (last resolved {}); dropping the host",
                            host_index,
                            input.frame,
                            unresolved,
                            self.last_recv_frame
                        );
                    }
                    return false;
                }
                let Ok(snapshot) =
                    HostFrameSnapshot::new(input.frame, self.num_players, status_snapshot, stale)
                else {
                    report_violation_to!(
                        &self.violation_observer,
                        ViolationSeverity::Error,
                        ViolationKind::InternalError,
                        "spectator could not stage host {}'s frame {}; dropping the host",
                        host_index,
                        input.frame
                    );
                    return false;
                };
                *slot = Some(snapshot);
            }

            let Some(snapshot) = slot.as_mut() else {
                return true;
            };
            let Some(player_slot) = snapshot.inputs.get_mut(player.as_usize()) else {
                return true;
            };
            if let Some(existing_input) = player_slot {
                same_host_conflict = !existing_input.equal(&input, true);
            } else {
                *player_slot = Some(input);
            }
        }

        if same_host_conflict {
            self.latch_spectator_divergence(input.frame, player, addr.clone(), addr);
            return true;
        }

        let host_disconnect_pending = self.host_is_disconnect_pending(host_index);
        let compare_disconnect_pending = host_disconnect_pending && !self.has_surviving_host();
        if (!host_disconnect_pending || compare_disconnect_pending)
            && self.detect_staged_input_disagreement(
                host_index,
                input,
                player,
                addr,
                compare_disconnect_pending,
            )
        {
            return true;
        }

        // Late-arrival convergence: if this host's dropped-slot freeze frame is
        // LOWER than the freeze frame the spectator already latched (e.g. the
        // higher-`F` host raced ahead and committed first), converge DOWN so the
        // dropped slot replays the global-min frozen value. Commit-time
        // `converged_drop_status` only sees hosts already staged when the frame
        // commits; this closes the non-overlapping ordering where the lower-`F`
        // host arrives after the commit (the c25fc1f asymmetric-loss desync).
        if !host_disconnect_pending {
            self.converge_latched_drop_status(host_index, input.frame);
        }

        if input.frame > self.last_recv_frame {
            self.try_commit_ready_frames_with_pending_host(
                host_disconnect_pending.then_some(host_index),
            );
        }
        true
    }

    /// Records the frozen era a follow at `followed_at` closed, first
    /// discarding eras whose frames have all left the input ring.
    fn record_frozen_era(&mut self, player_index: usize, freeze: Frame, followed_at: Frame) {
        let window = i32::try_from(self.buffer_size).unwrap_or(i32::MAX);
        let unreadable_below = followed_at.as_i32().saturating_sub(window);
        let max_eras = self.buffer_size;
        let Some(FrozenEras {
            eras,
            pruned_follow,
        }) = self.frozen_eras.get_mut(player_index)
        else {
            return;
        };
        while let Some(pruned) = eras
            .front()
            .copied()
            .filter(|era| era.followed_at.as_i32() <= unreadable_below)
        {
            eras.pop_front();
            *pruned_follow = pruned.followed_at;
        }
        if eras
            .back()
            .is_some_and(|era| era.followed_at >= followed_at)
            || eras.len() >= max_eras
        {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::Invariant,
                "spectator frozen era for player {} at {} breaks the ordered, ring-bounded era list (len {})",
                player_index,
                followed_at,
                eras.len()
            );
            return;
        }
        if eras.try_reserve(1).is_err() {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "spectator could not record the frozen era of player {} at {}",
                player_index,
                followed_at
            );
            return;
        }
        eras.push_back(FrozenEra {
            freeze,
            followed_at,
        });
    }

    /// Converges the spectator's latched per-player freeze frame DOWN to a
    /// connected host's lower reported freeze frame for an already-observed frame.
    ///
    /// Mirrors [`Self::converged_drop_status`] for the late-arrival ordering: a
    /// host whose dropped-slot freeze frame is lower than the latched
    /// `host_connect_status` value lowers it (never raises), so the dropped slot
    /// replays the global-min frozen value regardless of canonical-host selection
    /// or arrival order. A report for a frame before the slot's latest followed
    /// reactivation belongs to a closed cycle: it lowers that cycle's frozen era
    /// (#1033), never the current latch. It never reactivates, re-drops, or
    /// raises a freeze frame.
    fn converge_latched_drop_status(&mut self, host_index: usize, frame: Frame) {
        for player_index in 0..self.num_players {
            let Some(host_freeze_frame) =
                self.snapshot_freeze_frame(host_index, frame, player_index)
            else {
                continue;
            };
            let closed = self
                .frozen_eras
                .get(player_index)
                .is_some_and(|eras| frame < eras.closed_until());
            if closed {
                self.converge_frozen_era(player_index, frame, host_freeze_frame);
            } else if let Some(slot) = self.host_connect_status.get_mut(player_index) {
                if slot.disconnected && host_freeze_frame < slot.last_frame {
                    slot.last_frame = host_freeze_frame;
                    self.relabel_current_cycle(player_index);
                }
            }
        }
    }

    /// Lowers the freeze of the closed era that holds `frame` to a late
    /// host's lower `host_freeze_frame`, even for an empty era, but never to
    /// or below the follow before it (kept or pruned): frames from there up
    /// to the era's freeze were live in that cycle.
    ///
    /// A report counts whether its own frame lies above or at or below the
    /// freeze it carries. A host that froze lower forwarded its frozen value
    /// for the frames above its freeze, which can disagree with the
    /// canonical host's, so its frames at or below the freeze may be the
    /// only ones that report it.
    fn converge_frozen_era(&mut self, player_index: usize, frame: Frame, host_freeze_frame: Frame) {
        let Some(eras) = self.frozen_eras.get_mut(player_index) else {
            return;
        };
        let index = eras.index_of(frame);
        let previous_follow = index
            .checked_sub(1)
            .and_then(|previous| eras.eras.get(previous))
            .map_or(eras.pruned_follow, |previous| previous.followed_at);
        let next_freeze = eras
            .eras
            .get(index.saturating_add(1))
            .map(|next| next.freeze);
        let Some(era) = eras.eras.get_mut(index) else {
            return;
        };
        if host_freeze_frame < era.freeze && previous_follow <= host_freeze_frame {
            let unfrozen_until = era.freeze;
            era.freeze = host_freeze_frame;
            let era = *era;
            self.relabel_frozen_era(player_index, era, next_freeze);
            self.hand_over_unfrozen_frames(player_index, era, unfrozen_until, next_freeze);
        }
    }

    /// After a closed era's freeze was lowered from `unfrozen_until`, hands
    /// the frames that were live in that era and now lie above a later
    /// drop's freeze to that drop: the next kept era's `next_freeze`, or a
    /// live drop's latched freeze. [`Self::relabel_frozen_era`] stops at that
    /// freeze, and the later drop relabelled only frames above the era's old
    /// freeze, so without this the labels of these frames would depend on
    /// whether the late report or the later drop arrived first. Visits at
    /// most `buffer_size` frames.
    fn hand_over_unfrozen_frames(
        &mut self,
        player_index: usize,
        era: FrozenEra,
        unfrozen_until: Frame,
        next_freeze: Option<Frame>,
    ) {
        let owner_freeze = next_freeze.or_else(|| {
            self.host_connect_status
                .get(player_index)
                .filter(|latch| latch.disconnected)
                .map(|latch| latch.last_frame)
        });
        let Some(owner_freeze) = owner_freeze else {
            return;
        };
        let owner_input = match next_freeze {
            Some(freeze) => self.committed_input_at(player_index, freeze),
            None => self.latched_frozen_input(player_index, owner_freeze),
        };
        let first = era
            .freeze
            .max(owner_freeze)
            .as_i32()
            .saturating_add(1)
            .max(self.oldest_ring_frame());
        let last = unfrozen_until
            .as_i32()
            .min(era.followed_at.as_i32().saturating_sub(1))
            .min(self.last_recv_frame.as_i32());
        self.relabel_stats.visit(first, last);
        for frame in first..=last {
            let frame = Frame::new(frame);
            if let Some(committed) = self.committed_input_at(player_index, frame) {
                self.write_label(
                    player_index,
                    FrameLabel {
                        frame,
                        input: owner_input.unwrap_or(committed),
                        status: InputStatus::Disconnected,
                    },
                );
            }
        }
    }

    /// Whether the latch of `player_index` now freezes frames it did not
    /// before this change: it adopted a drop, or lowered its freeze frame.
    fn latch_froze_more(&self, player_index: usize, prior: Option<ConnectionStatus>) -> bool {
        let Some(latch) = self.host_connect_status.get(player_index) else {
            return false;
        };
        latch.disconnected
            && prior.is_none_or(|prior| !prior.disconnected || latch.last_frame < prior.last_frame)
    }

    /// What `frame`, committed in the current cycle, plays for `player_index`
    /// under the latched status: the committed input, or past a latched
    /// freeze frame `F` the frozen value, `Disconnected`. `None` if `frame`
    /// is not in the input ring.
    ///
    /// Frozen-slot value convergence (audit finding F9). A host's player-side
    /// stream surfaces a dropped peer's input at the AGREED freeze frame `F`
    /// (`status.last_frame`), not the value it forwarded for the frame:
    /// `synchronized_inputs` and `confirmed_inputs` both return
    /// `last_confirmed_input()`, re-rolled to `F` by `set_frozen_value_at`
    /// each time gossip lowers `F`. The spectator stream is append-only (the
    /// host forwards each frame once and never re-sends one a later gossip
    /// lowered), so a host that froze high forwarded a stale value. The
    /// latched `F` converges down (`merge_connection_status`,
    /// `converge_latched_drop_status`), and the frozen value is the input
    /// the spectator committed at `F`, kept in
    /// [`Self::latched_frozen_inputs`] once `F` leaves the ring. When `F`
    /// had already left the ring when it was latched, the frame plays the
    /// forwarded value: the same `F`-evicted residual the host tolerates.
    pub(super) fn frame_label(
        &self,
        player_index: usize,
        frame: Frame,
    ) -> Option<FrameLabel<T::Input>> {
        let committed = self.committed_input_at(player_index, frame)?;
        let Some(status) = self.host_connect_status.get(player_index) else {
            // `host_connect_status` is sized to every host player by
            // construction; surface a shorter table rather than silently
            // labelling the input Confirmed.
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::InternalError,
                "spectator: host_connect_status missing for player_index {} (host_connect_status.len()={})",
                player_index,
                self.host_connect_status.len()
            );
            return Some(FrameLabel {
                frame,
                input: committed,
                status: InputStatus::Confirmed,
            });
        };
        if status.disconnected && status.last_frame < frame {
            let input = self
                .latched_frozen_input(player_index, status.last_frame)
                .unwrap_or(committed);
            return Some(FrameLabel {
                frame,
                input,
                status: InputStatus::Disconnected,
            });
        }
        Some(FrameLabel {
            frame,
            input: committed,
            status: InputStatus::Confirmed,
        })
    }

    /// The input at a latched freeze frame `freeze`: read from the ring, or
    /// the one kept when `freeze` was latched.
    fn latched_frozen_input(&self, player_index: usize, freeze: Frame) -> Option<T::Input> {
        self.committed_input_at(player_index, freeze).or_else(|| {
            self.latched_frozen_inputs
                .get(player_index)
                .copied()
                .flatten()
                .filter(|kept| kept.freeze == freeze)
                .map(|kept| kept.input)
        })
    }

    /// Re-reads the input at the latched freeze frame of `player_index`
    /// while it is still readable, and forgets it once the slot is live.
    fn refresh_latched_frozen_input(&mut self, player_index: usize) {
        let kept = self
            .host_connect_status
            .get(player_index)
            .filter(|status| status.disconnected)
            .and_then(|status| {
                self.latched_frozen_input(player_index, status.last_frame)
                    .map(|input| FrozenInput {
                        freeze: status.last_frame,
                        input,
                    })
            });
        if let Some(slot) = self.latched_frozen_inputs.get_mut(player_index) {
            *slot = kept;
        }
    }

    fn write_label(&mut self, player_index: usize, label: FrameLabel<T::Input>) {
        if let Some(slot) = label
            .frame
            .buffer_index(self.buffer_size)
            .and_then(|index| self.labels.get_mut(index))
            .and_then(|row| row.get_mut(player_index))
        {
            *slot = label;
        }
    }

    /// Labels `frame`, whose inputs this commit just wrote, for every player.
    pub(super) fn label_committed_frame(&mut self, frame: Frame) {
        for player_index in 0..self.num_players {
            self.refresh_latched_frozen_input(player_index);
            if let Some(label) = self.frame_label(player_index, frame) {
                self.write_label(player_index, label);
            }
        }
    }

    /// The oldest frame the input ring can still hold, given the newest
    /// committed frame.
    fn oldest_ring_frame(&self) -> i32 {
        let window = i32::try_from(self.buffer_size).unwrap_or(i32::MAX);
        self.last_recv_frame
            .as_i32()
            .saturating_sub(window)
            .saturating_add(1)
            .max(0)
    }

    /// Relabels the committed frames of `player_index` past its latched
    /// freeze frame, after a drop was adopted or the freeze lowered. Visits
    /// at most `buffer_size` frames.
    ///
    /// The new drop owns every frame above its freeze, including frames of
    /// the latest closed era: after a late follow (#1097) an honest freeze
    /// can lie inside that era, and the mesh plays the new freeze's value
    /// there. It never relabels the latest closed cycle's frames at or below
    /// that era's freeze, which were live
    /// ([`FrozenEras::current_cycle_floor`]).
    fn relabel_current_cycle(&mut self, player_index: usize) {
        self.relabel_stats.current_cycle_pass();
        self.refresh_latched_frozen_input(player_index);
        let Some(latch) = self
            .host_connect_status
            .get(player_index)
            .copied()
            .filter(|latch| latch.disconnected)
        else {
            return;
        };
        let floor = self
            .frozen_eras
            .get(player_index)
            .map_or(Frame::NULL, FrozenEras::current_cycle_floor);
        let first = latch
            .last_frame
            .as_i32()
            .saturating_add(1)
            .max(floor.as_i32())
            .max(self.oldest_ring_frame());
        self.relabel_stats
            .visit(first, self.last_recv_frame.as_i32());
        for frame in first..=self.last_recv_frame.as_i32() {
            if let Some(label) = self.frame_label(player_index, Frame::new(frame)) {
                self.write_label(player_index, label);
            }
        }
    }

    /// Relabels the frames of a closed era whose freeze was just lowered:
    /// each plays the input at the era's new freeze frame, or its own
    /// committed input when that frame has left the ring. Frames above a
    /// later drop's freeze stay with that drop: the next kept era's
    /// `next_freeze`, or a live drop's latched freeze. After a late follow
    /// (#1097) either can lie inside this era. Visits at most `buffer_size`
    /// frames.
    fn relabel_frozen_era(
        &mut self,
        player_index: usize,
        era: FrozenEra,
        next_freeze: Option<Frame>,
    ) {
        self.relabel_stats.era_pass();
        let frozen = self.committed_input_at(player_index, era.freeze);
        let later_drop_owns_above = next_freeze
            .or_else(|| {
                self.host_connect_status
                    .get(player_index)
                    .filter(|latch| latch.disconnected)
                    .map(|latch| latch.last_frame)
            })
            .map_or(i32::MAX, Frame::as_i32);
        let first = era
            .freeze
            .as_i32()
            .saturating_add(1)
            .max(self.oldest_ring_frame());
        let last = era
            .followed_at
            .as_i32()
            .saturating_sub(1)
            .min(later_drop_owns_above)
            .min(self.last_recv_frame.as_i32());
        self.relabel_stats.visit(first, last);
        for frame in first..=last {
            let frame = Frame::new(frame);
            if let Some(committed) = self.committed_input_at(player_index, frame) {
                self.write_label(
                    player_index,
                    FrameLabel {
                        frame,
                        input: frozen.unwrap_or(committed),
                        status: InputStatus::Disconnected,
                    },
                );
            }
        }
    }
}
