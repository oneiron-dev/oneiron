//! Properties the old engine's fixes stand for that had no test of their own here.

use super::*;

#[test]
fn rn_8_a_change_that_landed_before_the_park_does_not_wake_the_try_and_one_after_it_does() {
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    let (held, kind) = (RowKey::new(Name::new("gate.held"), b"h".to_vec()), Name::new("gate.held"));
    let wait = crate::wait::wait_key(t);
    let entry = |seq: u64, key: &RowKey, kind: &Name| FeedEntry { seq, key: key.clone(), kind: kind.clone(), deleted: false };
    for waits_for in [WaitFor::Row(held.clone()), WaitFor::Kind(kind.clone())] {
        a.apply(park(&a.view(), &a.here(1), a.tr(t).reference(), waits_for.clone()), 1);
        // One page of the feed: the awaited row is written (5), then the try parks on it (6).
        let page = [entry(5, &held, &kind), entry(6, &wait, &KIND_WAIT)];
        assert!(waking(&a.view(), &page, Moment(2)).is_empty(), "written before the park: not its release");
        // The release lands after the park.
        let page = [entry(5, &held, &kind), entry(6, &wait, &KIND_WAIT), entry(7, &held, &kind)];
        assert_eq!(waking(&a.view(), &page, Moment(2)), vec![(t, waits_for.clone())]);
        // A page that does not hold the park: the wait is older than every entry of it.
        assert_eq!(waking(&a.view(), &[entry(9, &held, &kind)], Moment(2)), vec![(t, waits_for.clone())]);
        a.apply(wake_held_by(&a.view(), &a.here(3), t, &waits_for, LEASE, worker(ma(), "boot 1")), 3);
    }
}
