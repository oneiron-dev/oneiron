//! Properties the old engine's fixes stand for that had no test of their own here.

use super::*;

#[test]
fn a_stop_asked_of_a_running_try_leaves_its_lease_end_as_it_was_also_when_it_is_asked_again() {
    let mut a = Bench::a();
    let work = WorkId::of(&[b"w"]);
    let t = a.running(new_work("w", effect()), 0);
    let (lease, executor) = (a.tr(t).lease_end(), a.work(work).executor());
    a.apply(cancel(&a.view(), &a.here(7), work), 7);
    assert_eq!((a.tr(t).state(), a.tr(t).lease_end(), a.work(work).executor()), (TryState::Stopping, lease, executor));
    assert_eq!(cancel(&a.view(), &a.here(9), work), Ok(Batch::new()), "asked again: nothing is written");
    assert_eq!(a.store.markers(&WORK_ASK_STOP).len(), 1, "one stop is asked for, once");
}

#[test]
fn a_missing_try_and_a_try_that_does_not_read_are_told_apart_and_neither_is_run() {
    let mut a = Bench::a();
    let t = a.enqueue(new_work("w", effect()), 0);
    let holder = worker(ma(), "boot 1");
    let absent = TryId::of(&[b"no such try"]);
    assert_eq!(word(claim(&a.view(), &a.here(1), absent, holder, LEASE, None)), words::NO_SUCH_TRY);
    // The try's row with a body that does not read: nothing is made up for it.
    let broken = Draft { key: try_key(t), kind: KIND_TRY, place: place(), body: vec![0xff; 3] };
    a.try_apply(Batch::new().put(broken), 1).unwrap();
    assert_eq!(read_try(&a.view(), t), None);
    assert_eq!(word(claim(&a.view(), &a.here(2), t, holder, LEASE, None)), words::UNREADABLE_ROW);
    assert_eq!(word(lease_over(&a.view(), &a.here(LEASE + 1), t)), words::UNREADABLE_ROW);
    assert!(recover_after_restart(&a.view(), &a.here(2), id("boot 2")).is_empty());
}
