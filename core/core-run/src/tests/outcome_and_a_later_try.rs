//! Audit M23: an outcome follows the try it was written after. One that a person may clear (failed, written off)
//! is outranked by a later try when two copies of the work's row settle; a cancel and a done are never lost.

use super::*;

/// Try 1 of work that is not tried again, ended failed on A, and the row carried to B, which stores it at `stored_at`.
fn failed_once_on_a_and_carried(a: &mut Bench, b: &mut Bench, stored_at: u64) -> (WorkId, TryId) {
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", effect()), 0);
    let holder = worker(ma(), "boot 1");
    a.apply(end(&a.view(), &a.here(1), a.tr(t1).reference(), &holder, EndHow::Failed { cause: Name::new("test.refused") }), 1);
    assert_eq!(a.work(work).outcome(), Some(&WorkOutcome::Failed { cause: Name::new("test.refused") }));
    carry(a, b, work, stored_at);
    (work, t1)
}

/// The door of "nothing is started again unless somebody asks again": the ask clears the failure and makes try 2;
/// the older copy on the other machine does not put the failure back, in either order of meeting, and the try the
/// person asked for is claimed.
#[test]
fn an_ask_again_is_not_undone_by_an_older_copy() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let (work, _) = failed_once_on_a_and_carried(&mut a, &mut b, 2);
    let (t2, batch) = next_try(&a.view(), &a.here(3), work, Asker::Person(id("ann"))).unwrap();
    a.apply(Ok(batch), 3);
    let (row_a, row_b) = (a.view().get(&work_key(work)).unwrap(), b.view().get(&work_key(work)).unwrap());
    for settled in [settle(&row_b, &row_a, Moment(4)).unwrap(), settle(&row_a, &row_b, Moment(4)).unwrap()] {
        assert_eq!((settled.outcome(), settled.open_try(), settled.tries()), (None, Some(t2), 2), "the later try outranks the older copy's failure");
    }
    // The exchange, there and back: both machines hold the row as the person left it, and try 2 is claimed.
    carry(&a, &mut b, work, 4);
    carry(&b, &mut a, work, 5);
    assert_eq!((a.work(work).outcome(), b.work(work).outcome()), (None, None));
    a.claim(t2, worker(ma(), "boot 1"), 6);
    assert_eq!(a.tr(t2).state(), TryState::Claimed);
}

/// The twins. A failure of the LATER try stands over the older copy; a cancel made on the older copy is never
/// lost to a later try (RN-14); and a failure beside no later try stays as it was.
#[test]
fn a_later_trys_own_failure_stands_and_a_cancel_on_the_older_copy_is_never_lost() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let (work, _) = failed_once_on_a_and_carried(&mut a, &mut b, 2);
    let same = |one: &Bench, other: &Bench| {
        let (x, y) = (one.view().get(&work_key(work)).unwrap(), other.view().get(&work_key(work)).unwrap());
        let (xy, yx) = (settle(&x, &y, Moment(9)).unwrap(), settle(&y, &x, Moment(9)).unwrap());
        assert_eq!(xy.outcome(), yx.outcome(), "the same outcome in either order of meeting");
        xy.outcome().cloned()
    };
    assert_eq!(same(&a, &b), Some(WorkOutcome::Failed { cause: Name::new("test.refused") }), "no later try: the failure stands");
    // Asked again on A; B cancels on its older copy.
    let (t2, batch) = next_try(&a.view(), &a.here(3), work, Asker::Person(id("ann"))).unwrap();
    a.apply(Ok(batch), 3);
    b.apply(cancel(&b.view(), &b.here(3), work), 3);
    assert_eq!(same(&a, &b), Some(WorkOutcome::Cancelled), "a cancel is never lost");
    // Without the cancel: try 2 fails in its turn, and its failure stands over the older copy's.
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let (work, _) = failed_once_on_a_and_carried(&mut a, &mut b, 2);
    let (t2_again, batch) = next_try(&a.view(), &a.here(3), work, Asker::Person(id("ann"))).unwrap();
    a.apply(Ok(batch), 3);
    assert_eq!(t2, t2_again);
    let holder = worker(ma(), "boot 1");
    a.claim(t2, holder, 4);
    a.start(t2, holder, 5);
    a.apply(end(&a.view(), &a.here(6), a.tr(t2).reference(), &holder, EndHow::Failed { cause: Name::new("test.again") }), 6);
    let (x, y) = (a.view().get(&work_key(work)).unwrap(), b.view().get(&work_key(work)).unwrap());
    assert_eq!(settle(&y, &x, Moment(9)).unwrap().outcome(), Some(&WorkOutcome::Failed { cause: Name::new("test.again") }));
    assert_eq!(settle(&x, &y, Moment(9)).unwrap().outcome(), Some(&WorkOutcome::Failed { cause: Name::new("test.again") }));
}

/// The same ask, when the OLDER copy carries the later stamp (the other machine's clock runs ahead, or it stored
/// the row late): of two copies under one fence the one that knows the later try stands whole, so the work's row
/// still names the try the person asked for and no second try is made beside it (RN-2).
#[test]
fn the_copy_that_knows_the_later_try_stands_also_under_an_earlier_stamp() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let (work, _) = failed_once_on_a_and_carried(&mut a, &mut b, 50);
    let (t2, batch) = next_try(&a.view(), &a.here(3), work, Asker::Person(id("ann"))).unwrap();
    a.apply(Ok(batch), 3);
    let (row_a, row_b) = (a.view().get(&work_key(work)).unwrap(), b.view().get(&work_key(work)).unwrap());
    assert!(row_b.stamp.when > row_a.stamp.when, "the older copy is stamped later");
    for settled in [settle(&row_b, &row_a, Moment(60)).unwrap(), settle(&row_a, &row_b, Moment(60)).unwrap()] {
        assert_eq!((settled.outcome(), settled.open_try(), settled.latest().map(|latest| latest.number)), (None, Some(t2), Some(2)));
    }
    carry(&a, &mut b, work, 60);
    carry(&b, &mut a, work, 61);
    assert_eq!(word(next_try(&a.view(), &a.here(62), work, Asker::Person(id("ann")))), words::OPEN_TRY, "try 2 is open: no try 3 beside it");
}
