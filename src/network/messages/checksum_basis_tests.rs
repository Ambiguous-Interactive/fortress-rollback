use super::{ChecksumBasis, MAX_CHECKSUM_BASIS_EVENTS};
use crate::Frame;

#[test]
fn checksum_basis_validation_accepts_canonical_and_rejects_noncanonical() {
    assert!(ChecksumBasis::none().is_valid());
    assert!(ChecksumBasis {
        base: 7,
        floor: Frame::new(2),
        events: vec![(Frame::new(3), 1), (Frame::new(9), 2)],
    }
    .is_valid());
    assert!(
        ChecksumBasis {
            base: 0,
            floor: Frame::new(0),
            events: vec![(Frame::new(1), 1)],
        }
        .is_valid(),
        "frame zero is a valid fold floor"
    );
    assert!(
        ChecksumBasis {
            events: vec![(Frame::new(3), 1), (Frame::new(3), 2)],
            ..ChecksumBasis::none()
        }
        .is_valid(),
        "two slots may share one freeze floor"
    );
    assert!(
        !ChecksumBasis {
            base: 0,
            floor: Frame::new(-2),
            events: Vec::new(),
        }
        .is_valid(),
        "a negative non-null fold floor is invalid"
    );
    assert!(
        !ChecksumBasis {
            floor: Frame::new(2),
            events: vec![(Frame::new(2), 1)],
            ..ChecksumBasis::none()
        }
        .is_valid(),
        "an event at or below the folded floor is not canonical"
    );
    assert!(
        !ChecksumBasis {
            events: vec![(Frame::new(9), 1), (Frame::new(3), 2)],
            ..ChecksumBasis::none()
        }
        .is_valid(),
        "events must be sorted ascending by floor"
    );
    assert!(
        !ChecksumBasis {
            events: vec![(Frame::new(3), 2), (Frame::new(3), 1)],
            ..ChecksumBasis::none()
        }
        .is_valid(),
        "events sharing a floor must be sorted ascending by slot"
    );
    assert!(
        !ChecksumBasis {
            events: vec![(Frame::new(3), 1), (Frame::new(9), 1)],
            ..ChecksumBasis::none()
        }
        .is_valid(),
        "one slot must not carry two freeze floors"
    );
    assert!(
        !ChecksumBasis {
            events: vec![(Frame::new(-2), 1)],
            ..ChecksumBasis::none()
        }
        .is_valid(),
        "a negative event floor is not a freeze boundary even without a fold floor (#561)"
    );
    assert!(
        !ChecksumBasis {
            events: vec![(Frame::NULL, 1)],
            ..ChecksumBasis::none()
        }
        .is_valid(),
        "the null frame is not a freeze floor"
    );
    let oversized: Vec<(Frame, u32)> = (0..=MAX_CHECKSUM_BASIS_EVENTS)
        .map(|floor| {
            (
                Frame::new(i32::try_from(floor).expect("fits")),
                u32::try_from(floor).expect("fits"),
            )
        })
        .collect();
    assert!(
        !ChecksumBasis {
            events: oversized,
            ..ChecksumBasis::none()
        }
        .is_valid(),
        "the wire event cap is enforced"
    );
}

#[test]
fn checksum_basis_slots_must_be_inside_the_player_count() {
    let basis = ChecksumBasis {
        events: vec![(Frame::new(3), 0), (Frame::new(4), 2)],
        ..ChecksumBasis::none()
    };
    assert!(basis.slots_are_valid_for(3));
    assert!(!basis.slots_are_valid_for(2));
    assert!(!basis.slots_are_valid_for(0));
}
