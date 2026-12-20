use super::*;

fn status(disconnected: bool, last_frame: i32, epoch: u16) -> ConnectionStatus {
    ConnectionStatus {
        disconnected,
        last_frame: Frame::new(last_frame),
        epoch,
    }
}

#[test]
fn a_reopen_dates_each_frame_by_the_activation_and_a_later_drop() {
    let reopen = SpectatorReopen {
        activation: Frame::new(6),
        frozen: status(true, 2, 1),
        live: status(false, 5, 2),
    };
    let at = |frame: i32, current| status_for_frame(&[reopen], Frame::new(frame), current);
    let connected = status(false, 9, 2);
    assert_eq!(at(5, connected), reopen.frozen);
    assert_eq!(at(6, connected), connected);
    // The slot dropped again at 8 before the stream reached frame 6.
    let dropped = status(true, 8, 3);
    assert_eq!(at(5, dropped), reopen.frozen);
    for frame in [6, 8] {
        assert_eq!(
            at(frame, dropped),
            status(false, 8, 2),
            "frame {frame} was played live"
        );
    }
    assert_eq!(at(9, dropped), dropped);
}

/// Reopened at 6, dropped at 8, reopened at 12, all before the stream
/// reached frame 6: each frame takes its own era's status.
#[test]
fn a_second_reopen_keeps_the_first_eras_frames() {
    let first = SpectatorReopen {
        activation: Frame::new(6),
        frozen: status(true, 2, 1),
        live: status(false, 5, 2),
    };
    let second = SpectatorReopen {
        activation: Frame::new(12),
        frozen: status(true, 8, 3),
        live: status(false, 11, 4),
    };
    let current = status(false, 14, 4);
    let at = |frame: i32| status_for_frame(&[first, second], Frame::new(frame), current);
    assert_eq!(at(5), first.frozen);
    assert_eq!(at(6), status(false, 8, 2), "the first live era");
    assert_eq!(at(8), status(false, 8, 2), "the first live era");
    assert_eq!(at(9), second.frozen, "frozen under the second drop");
    assert_eq!(at(11), second.frozen, "frozen under the second drop");
    assert_eq!(at(12), current);
}
