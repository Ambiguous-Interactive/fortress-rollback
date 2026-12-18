//! The connect-status each unacknowledged frame of a spectator link was
//! queued with (#1097).
//!
//! An `Input` carries one connect-status table for all its frames. A host
//! forwards each frame to a spectator with the status it had for that frame
//! (`P2PSession::fill_spectator_frame_status`). So when a re-send covers frames
//! queued under different statuses, such as frames below a reopened slot's
//! activation frame and frames from it on, the sender splits the batch where
//! the status changes. Each frame then reaches the spectator under its own
//! status, whichever packet delivers it.
//!
//! Frames whose statuses differ only in a slot's `last_frame` share a run: a
//! connected slot's `last_frame` advances every frame. A run's statuses are
//! the latest the host gave it. A slot that is still in the run's era (same
//! `disconnected` and `epoch`) is sent with the sender's current status, so a
//! freeze lowered since the run was queued reaches the spectator. While every
//! slot stays in the era of the unacknowledged frames there is one run, and a
//! re-send is byte-identical to one that stamps every frame with the current
//! status. After an era change, a re-send of frames queued before it keeps
//! their era: a spectator reads a status only from the frames it newly
//! receives, so those frames must carry their own.

use std::collections::VecDeque;

use crate::network::messages::ConnectionStatus;
use crate::Frame;

/// Consecutive queued frames that share every slot's connect-status era.
#[derive(Debug, Clone)]
struct StatusRun {
    /// The first frame queued under this run.
    first: Frame,
    /// The statuses the host gave the run's newest frame.
    status: Vec<ConnectionStatus>,
}

/// The status runs of a spectator link's unacknowledged frames, oldest
/// first. Bounded: each run but the newest holds at least one queued frame,
/// so there are at most `pending_output_limit + 1` runs.
#[derive(Debug, Default)]
pub(super) struct StatusRuns {
    runs: VecDeque<StatusRun>,
}

/// The run's statuses could not be stored.
#[derive(Debug)]
pub(super) struct StatusRunAllocationFailed;

impl StatusRuns {
    /// Whether `a` and `b` give every slot the same era: the same
    /// `disconnected` flag and `epoch`.
    fn same_era(a: &[ConnectionStatus], b: &[ConnectionStatus]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(a, b)| a.disconnected == b.disconnected && a.epoch == b.epoch)
    }

    /// Records the statuses `frame` was queued with. Allocates only when the
    /// era of some slot changed since the previous frame.
    pub(super) fn record(
        &mut self,
        frame: Frame,
        status: &[ConnectionStatus],
    ) -> Result<(), StatusRunAllocationFailed> {
        if let Some(last) = self.runs.back_mut() {
            if Self::same_era(&last.status, status) {
                last.status.copy_from_slice(status);
                return Ok(());
            }
        }
        let mut copy = Vec::new();
        copy.try_reserve_exact(status.len())
            .map_err(|_err| StatusRunAllocationFailed)?;
        copy.extend_from_slice(status);
        self.runs
            .try_reserve(1)
            .map_err(|_err| StatusRunAllocationFailed)?;
        self.runs.push_back(StatusRun {
            first: frame,
            status: copy,
        });
        Ok(())
    }

    /// Forgets the runs whose frames were all acknowledged, given the oldest
    /// frame still queued (or the next frame to queue, when none is).
    pub(super) fn trim(&mut self, oldest_queued: Frame) {
        while self
            .runs
            .get(1)
            .is_some_and(|next| next.first <= oldest_queued)
        {
            self.runs.pop_front();
        }
    }

    /// Forgets every run, with the queue they described.
    #[cfg(feature = "hot-join")]
    pub(super) fn clear(&mut self) {
        self.runs.clear();
    }

    /// The index of the run `frame` was queued in, or `None` if it was queued
    /// before any recorded run (with no recorded status). The search starts
    /// at `from`, the run of an earlier frame (`None`: the first run), so a
    /// pass over increasing frames visits each run once.
    pub(super) fn run_from(&self, from: Option<usize>, frame: Frame) -> Option<usize> {
        let mut run = from;
        let mut next = from.unwrap_or(0);
        while self
            .runs
            .get(next)
            .is_some_and(|candidate| candidate.first <= frame)
        {
            run = Some(next);
            next = next.saturating_add(1);
        }
        run
    }

    /// The statuses to send run `run`'s frames with, given the sender's
    /// `current` statuses: per slot, `current` while the slot is still in the
    /// run's era, else the run's own. `current` alone when `run` is `None`.
    pub(super) fn effective_status(
        &self,
        run: Option<usize>,
        current: &[ConnectionStatus],
        out: &mut Vec<ConnectionStatus>,
    ) {
        out.clear();
        match run.and_then(|run| self.runs.get(run)) {
            Some(run) if run.status.len() == current.len() => {
                out.extend(run.status.iter().zip(current).map(|(stored, now)| {
                    if stored.disconnected == now.disconnected && stored.epoch == now.epoch {
                        *now
                    } else {
                        *stored
                    }
                }));
            },
            _ => out.extend_from_slice(current),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn status(disconnected: bool, last_frame: i32, epoch: u16) -> Vec<ConnectionStatus> {
        vec![
            ConnectionStatus::default(),
            ConnectionStatus {
                disconnected,
                last_frame: Frame::new(last_frame),
                epoch,
            },
        ]
    }

    #[test]
    fn a_connected_slot_advancing_stays_in_one_run() {
        let mut runs = StatusRuns::default();
        for frame in 0..10 {
            runs.record(Frame::new(frame), &status(false, frame, 0))
                .unwrap();
        }
        assert_eq!(runs.runs.len(), 1);
        assert_eq!(runs.runs[0].status, status(false, 9, 0));
        // A drop, then another after an unseen reopen: same flag, new epoch.
        runs.record(Frame::new(10), &status(true, 9, 1)).unwrap();
        runs.record(Frame::new(11), &status(true, 10, 3)).unwrap();
        assert_eq!(runs.runs.len(), 3);
    }

    #[test]
    fn an_era_change_starts_a_run_and_an_ack_trims_the_closed_one() {
        let mut runs = StatusRuns::default();
        for frame in 0..3 {
            runs.record(Frame::new(frame), &status(true, 0, 1)).unwrap();
        }
        for frame in 3..5 {
            runs.record(Frame::new(frame), &status(false, frame, 2))
                .unwrap();
        }
        assert_eq!(runs.run_from(None, Frame::new(2)), Some(0));
        assert_eq!(runs.run_from(None, Frame::new(3)), Some(1));
        assert_eq!(runs.run_from(Some(0), Frame::new(3)), Some(1));
        assert_eq!(runs.run_from(Some(1), Frame::new(4)), Some(1));
        assert_eq!(runs.run_from(None, Frame::new(-1)), None);
        runs.trim(Frame::new(2));
        assert_eq!(runs.runs.len(), 2, "frame 2 is still queued in run 0");
        runs.trim(Frame::new(3));
        assert_eq!(runs.runs.len(), 1);
        runs.trim(Frame::new(9));
        assert_eq!(runs.runs.len(), 1, "the newest run is kept");
        runs.runs.clear();
        assert!(runs.run_from(None, Frame::new(9)).is_none());
    }

    /// The runs describe the queue, so clearing the queue forgets them and a
    /// restarted queue starts with one run (#1104).
    #[test]
    #[cfg(feature = "hot-join")]
    fn clearing_forgets_every_run() {
        let mut runs = StatusRuns::default();
        runs.record(Frame::new(0), &status(true, 5, 1)).unwrap();
        runs.record(Frame::new(1), &status(false, 6, 2)).unwrap();
        runs.clear();
        assert!(runs.run_from(None, Frame::new(1)).is_none());
        runs.record(Frame::new(0), &status(false, 0, 2)).unwrap();
        assert_eq!(runs.runs.len(), 1, "a restarted queue starts one run");
    }

    /// A run recorded under a status table of another length is not applied:
    /// the current statuses go out as they are (#1104).
    #[test]
    fn a_run_of_another_table_length_is_ignored() {
        let mut runs = StatusRuns::default();
        runs.record(Frame::new(0), &status(true, 5, 1)).unwrap();
        let mut current = status(false, 8, 2);
        current.push(ConnectionStatus::default());
        let mut out = Vec::new();
        runs.effective_status(Some(0), &current, &mut out);
        assert_eq!(out, current);
    }

    #[test]
    fn a_slot_still_in_its_era_takes_the_current_status() {
        let mut runs = StatusRuns::default();
        runs.record(Frame::new(0), &status(true, 5, 1)).unwrap();
        runs.record(Frame::new(1), &status(false, 6, 2)).unwrap();
        let mut out = Vec::new();
        // The drop's freeze was lowered to 3 since run 0 was queued.
        runs.effective_status(Some(0), &status(true, 3, 1), &mut out);
        assert_eq!(out, status(true, 3, 1));
        // The slot reopened since: run 0 keeps its own era.
        runs.effective_status(Some(0), &status(false, 8, 2), &mut out);
        assert_eq!(out, status(true, 5, 1));
        // It dropped again since, in a later epoch: still not run 0's era.
        runs.effective_status(Some(0), &status(true, 8, 3), &mut out);
        assert_eq!(out, status(true, 5, 1));
        runs.effective_status(None, &status(false, 8, 2), &mut out);
        assert_eq!(out, status(false, 8, 2));
    }
}
