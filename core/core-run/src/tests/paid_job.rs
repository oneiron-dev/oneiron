//! A job whose declaration says that money may leave for it (card T17).

use super::*;

#[test]
fn a_job_declared_paid_fires_only_with_a_hold_that_is_held_for_its_firing_and_nobody_says_paid_by_hand() {
    let mut a = Bench::a();
    let job = job("test.paid_upkeep").paid();
    arm_job(&mut a, &job, 0);
    let items = due_now(&a, 1_000);
    // The Gate hands "not paid", as its tick does today: the declaration decides.
    let claim_with = |a: &Bench, hold: Option<&HoldSummary>| {
        let start = DueStart { hold, ..due_start(ma()) };
        claim_due(&a.view(), &a.here(1_000), &items[0], &job, &MachinePart::default(), start).map(|c| (c.work, c.try_id, c.batch))
    };
    assert_eq!(word(claim_with(&a, None)), words::HOLD_NOT_HELD);
    assert_eq!(word(claim_with(&a, Some(&hold(HoldState::Held, id("another act"))))), words::HOLD_NOT_HELD);
    let held = hold(HoldState::Held, id("firing"));
    let (work, try_id, batch) = claim_with(&a, Some(&held)).unwrap();
    a.apply(Ok(batch), 1_000);
    assert!(a.work(work).paid());
    assert_eq!(a.tr(try_id).record().hold, Some(held.hold));
}
