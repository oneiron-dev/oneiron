//! Properties the old engine's fixes stand for that had no test of their own here.

use super::*;

/// Old-fix property RN8: a Run stop request leaves the held lease's expiry unchanged, even when the request is repeated.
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

/// Old-fix property RN23: the Run distinguishes missing, erased, and malformed records without treating them as runnable, decoding erased bodies, or inventing contents.
#[test]
fn a_missing_try_and_a_try_that_does_not_read_are_told_apart_and_neither_is_run() {
    let mut a = Bench::a();
    let t = a.enqueue(new_work("w", effect()), 0);
    let holder = worker(ma(), "boot 1");
    let absent = TryId::of(&[b"no such try"]);
    assert_eq!(word(claim(&a.view(), &a.here(1), absent, holder, LEASE, None)), words::NO_SUCH_TRY);
    // The try's row with a body that does not read: nothing is made up for it.
    let broken = Draft { key: try_key(t), kind: KIND_TRY, place: place(), body: vec![0xff; 3], readers: None };
    a.try_apply(Batch::new().put(broken), 1).unwrap();
    assert_eq!(read_try(&a.view(), t), None);
    assert_eq!(word(claim(&a.view(), &a.here(2), t, holder, LEASE, None)), words::UNREADABLE_ROW);
    assert_eq!(word(lease_over(&a.view(), &a.here(LEASE + 1), t)), words::UNREADABLE_ROW);
    assert!(recover_after_restart(&a.view(), &a.here(2), id("boot 2")).is_empty());
}

/// The old job journal refused a record whose number was not above the last one. Here an entry's
/// number is its key, and a key is written once.
/// Old-fix property RN17: a Run resumes from a verified, locally bound durable checkpoint and never executes a step whose outcome it already recorded.
#[test]
fn a_journal_entry_is_written_once_of_two_renewals_built_from_one_view_only_one_lands() {
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    let holder = worker(ma(), "boot 1");
    let view = a.view();
    let first = renew(&view, &a.here(10), a.tr(t).reference(), &holder, LEASE).unwrap();
    let second = renew(&view, &a.here(11), a.tr(t).reference(), &holder, LEASE).unwrap();
    a.apply(Ok(first), 10);
    assert!(a.try_apply(second, 11).is_err(), "the entry's number is taken: the later renewal does not land");
    assert_eq!(renewals(&a.view(), t).len(), 1);
    // The journal's own guard: the next entry's key is taken while the try and its work stand as read.
    let third = renew(&a.view(), &a.here(12), a.tr(t).reference(), &holder, LEASE).unwrap();
    let taken = crate::rows::JournalEntry::Renewed { at: Moment(12), lease_end: Moment(12) };
    let entry_2 = crate::rows::in_form(crate::rows::journal_key(t, 2), KIND_JOURNAL, place(), &taken).unwrap();
    a.try_apply(Batch::new().put(entry_2), 12).unwrap();
    assert!(a.try_apply(third, 12).is_err(), "only the entry's key refuses this renewal");
}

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
