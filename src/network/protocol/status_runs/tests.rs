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
