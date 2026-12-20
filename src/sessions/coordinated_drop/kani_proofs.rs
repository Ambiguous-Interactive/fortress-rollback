use super::*;

/// The failover authority is never the deterministic coordinator: with at
/// least two participants the fallback is exactly the second entry, and a
/// lone participant has no fallback.
///
/// The participant list is canonical and duplicate-free (each roster slot
/// appears once), so the two symbolic participants are assumed distinct.
/// That is the premise under which "never the coordinator" is meaningful.
#[kani::proof]
fn proof_coordinated_drop_fallback_is_not_the_coordinator() {
    let coordinator: u16 = kani::any();
    let fallback: u16 = kani::any();
    kani::assume(coordinator != fallback);

    assert_eq!(
        fallback_coordinator(&[coordinator, fallback]),
        Some(fallback)
    );
    assert_ne!(
        fallback_coordinator(&[coordinator, fallback]),
        Some(coordinator)
    );
    assert_eq!(fallback_coordinator(&[coordinator]), None);
}

/// The removal quorum is a strict majority of the pre-removal epoch
/// (`participants + 1` voters), so two witness sets of that size over one
/// epoch must overlap (#980), and it never needs the removed voter. A lone
/// survivor keeps the documented one-witness certificate.
#[kani::proof]
fn proof_removal_certificate_quorum_is_pre_removal_epoch_majority() {
    let participants: usize = kani::any();
    kani::assume(participants <= 4096);
    let quorum = removal_certificate_quorum(participants);
    if participants <= 1 {
        assert_eq!(quorum, 1);
    } else {
        let epoch = participants + 1;
        assert!(quorum * 2 > epoch);
        assert!(quorum <= participants);
        assert!(quorum > participants / 2);
    }
}

/// An adopted acting coordinator always wins over the deterministic one;
/// without an adoption the deterministic coordinator is unchanged.
#[kani::proof]
fn proof_coordinated_drop_effective_coordinator_precedence() {
    let acting: Option<u16> = kani::any();
    let deterministic: Option<u16> = kani::any();

    let effective = effective_coordinator(acting, deterministic);
    match acting {
        Some(coordinator) => assert_eq!(effective, Some(coordinator)),
        None => assert_eq!(effective, deterministic),
    }
}

/// Every frame in `[start, cut]` is covered by the planned chunk grid, the
/// chunk index fits the wire `u16`, and the frame width is exactly
/// `input_width * target_count`. These are the bounded-allocation
/// obligations of the donor and sender.
#[kani::proof]
fn proof_coordinated_drop_backfill_plan_covers_every_frame() {
    let input_width: usize = kani::any();
    let target_count: usize = kani::any();
    let start: i32 = kani::any();
    let cut: i32 = kani::any();
    kani::assume((1..=64).contains(&input_width));
    kani::assume((1..=8).contains(&target_count));
    kani::assume((0..=4096).contains(&start));
    kani::assume((start..=4096).contains(&cut));

    let plan = backfill_plan(
        input_width,
        target_count,
        Frame::new(start),
        Frame::new(cut),
    )
    .expect("bounded inputs fit the plan");
    assert!(plan.frames_per_chunk > 0);
    assert!(plan.chunk_count > 0);
    assert_eq!(plan.frame_width, input_width * target_count);
    assert_eq!(
        plan.frame_count,
        usize::try_from(cut - start).expect("non-negative") + 1
    );
    let chunk_count = u64::from(plan.chunk_count);
    let frames_per_chunk = u64::try_from(plan.frames_per_chunk).expect("frames per chunk fits u64");
    let frame_count = u64::try_from(plan.frame_count).expect("frame count fits");
    assert!(
        chunk_count * frames_per_chunk >= frame_count,
        "the chunk grid covers every frame in the inclusive range"
    );
    assert!(
        (chunk_count - 1) * frames_per_chunk < frame_count,
        "the chunk count is the exact ceiling"
    );
}
