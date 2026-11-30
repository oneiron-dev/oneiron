//! Who ends a root's work and when its hold can be settled: the executor that stands, and only
//! after the end is recorded.

use super::*;

/// Old-fix property RN18: only the currently bound Run root settles its associated work, under the recorded authority and only after durably recording its own outcome.
#[test]
fn only_the_executor_that_stands_ends_a_roots_work_and_its_hold_is_settled_only_after_that_end_is_recorded() {
    for still_bound in [true, false] {
        let (mut a, mut b) = (Bench::a(), Bench::b());
        let (holder, held) = (worker(ma(), "boot 1"), hold(HoldState::Held, id("act")));
        let mut paid = new_work("root", retaken());
        paid.paid = true;
        let root = paid.work;
        let (t, batch) = enqueue_and_start(&a.view(), &a.here(0), paid, holder, LEASE, true, Some(&held)).expect("the hold is held");
        a.apply(Ok(batch), 0);
        // While the try runs no outcome is recorded, so there is nothing to settle.
        assert!(tries_with_a_hold(&a.view()).is_empty());
        assert_eq!(settled_in(&a.view(), held.hold, Batch::new()), Batch::new());
        if still_bound {
            a.apply(end(&a.view(), &a.here(1), a.tr(t).reference(), &holder, EndHow::Done), 1);
            // The settlement is of the hold the try recorded at its start, and of no other.
            let ended: Vec<_> = tries_with_a_hold(&a.view()).iter().map(|tr| (tr.id(), tr.record().hold)).collect();
            assert_eq!(ended, vec![(t, Some(held.hold))]);
            assert!(!settled_in(&a.view(), held.hold, Batch::new()).is_empty());
        } else {
            // Another machine took the root over and the rows met: the earlier executor ends nothing.
            carry(&a, &mut b, root, 1);
            let (_, batch) = take_over(&b.view(), &b.here(LEASE), root, &MachinePart::default(), 0, LEASE).expect("the lease is over");
            b.apply(Ok(batch), LEASE);
            carry(&b, &mut a, root, LEASE);
            assert_eq!(word(end(&a.view(), &a.here(LEASE + 1), a.tr(t).reference(), &holder, EndHow::Done)), words::FENCE_STOOD_DOWN);
            assert!(tries_with_a_hold(&a.view()).is_empty(), "an end that was refused leaves nothing to settle");
        }
    }
}
