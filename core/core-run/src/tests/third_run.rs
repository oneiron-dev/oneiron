//! The third run of the core wave: the index that the late settlement of a hold reads, a park and
//! the end of the feed's page, and a row that has no stored form.

use super::second_run::Counted;
use super::*;

/// A paid try that runs with its hold, held by a worker of boot 1.
pub(super) fn paid_running(a: &mut Bench, name: &str, held: &HoldSummary) -> TryId {
    let mut paid = new_work(name, effect());
    paid.paid = true;
    let t = a.enqueue(paid, 0);
    let holder = worker(ma(), "boot 1");
    a.apply(claim(&a.view(), &a.here(0), t, holder, LEASE, Some(held)), 0);
    match start(&a.view(), &a.here(0), a.tr(t).reference(), &holder, true, Some(held)).expect("the start is allowed") {
        Started::Running(batch) => a.apply(Ok(batch), 0),
        Started::Revoked(_) => panic!("the Grant is live in this test"),
    }
    t
}

#[test]
fn rn_12_the_late_settlement_of_a_hold_reads_only_the_tries_that_ended_done_with_a_hold_and_a_settled_hold_leaves_the_index() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot 1");
    let held = hold(HoldState::Held, id("act"));
    // Tries the late settlement has nothing to do with: done without a hold, failed with one, open with one.
    for n in 0..5 {
        let free = a.running(new_work(&format!("free {n}"), effect()), 0);
        a.apply(end(&a.view(), &a.here(1), a.tr(free).reference(), &holder, EndHow::Done), 1);
    }
    let failed = paid_running(&mut a, "paid and failed", &held);
    a.apply(end(&a.view(), &a.here(1), a.tr(failed).reference(), &holder, EndHow::Failed { cause: Name::new("test.broke") }), 1);
    let open = paid_running(&mut a, "paid and open", &held);
    // The two ways a try ends done: its end, and a late receipt for an unconfirmed try.
    let done = paid_running(&mut a, "paid and done", &held);
    a.apply(end(&a.view(), &a.here(1), a.tr(done).reference(), &holder, EndHow::Done), 1);
    let late = paid_running(&mut a, "paid and confirmed late", &held);
    let (_, lapse) = lease_over(&a.view(), &a.here(LEASE + 1), late).expect("the lease is over");
    a.apply(Ok(lapse), LEASE + 1);
    assert_eq!(a.tr(late).state(), TryState::Unconfirmed);
    assert!(tries_with_a_hold(&a.view()).iter().all(|tr| tr.id() != late), "an unconfirmed try has not ended done");
    a.apply(confirm(&a.view(), &a.here(LEASE + 2), late, EndHow::Done), LEASE + 2);

    let snapshot = a.view();
    let counted = Counted::new(&snapshot);
    let found: BTreeSet<TryId> = tries_with_a_hold(&counted).iter().map(|tr| tr.id()).collect();
    assert_eq!(found, BTreeSet::from([done, late]));
    assert!(!found.contains(&failed) && !found.contains(&open));
    assert!(!counted.scanned(TABLE_TRY), "the tries are not scanned");
    assert_eq!(counted.got(TABLE_TRY).into_iter().collect::<BTreeSet<_>>(), BTreeSet::from([try_key(done), try_key(late)]));
    // Each of them carries its hold and ended done: what the settlement asks of a try.
    for tr in tries_with_a_hold(&snapshot) {
        assert_eq!((tr.record().hold, tr.closed_as()), (Some(held.hold), Some(&ClosedAs::Ended(EndHow::Done))));
    }
    // The hold of one is settled: that try leaves the index in the commit, and the move made again changes nothing.
    a.apply(Ok(hold_settled(&a.view(), done)), LEASE + 3);
    assert_eq!(tries_with_a_hold(&a.view()).iter().map(|tr| tr.id()).collect::<Vec<_>>(), vec![late]);
    assert_eq!(hold_settled(&a.view(), done), Batch::new());
}

#[test]
fn rn_8_a_park_is_woken_only_by_a_change_after_its_own_commit_wherever_the_page_of_the_feed_ends() {
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    let (held, kind) = (RowKey::new(Name::new("gate.held"), b"h".to_vec()), Name::new("gate.held"));
    let wait = crate::wait::wait_key(t);
    let judged_on = a.view().seq();
    a.apply(park(&a.view(), &a.here(1), a.tr(t).reference(), WaitFor::Row(held.clone())), 1);
    let change = |seq: u64| FeedEntry { seq, key: held.clone(), kind: kind.clone(), deleted: false };
    let parked = |seq: u64| FeedEntry { seq, key: wait.clone(), kind: KIND_WAIT, deleted: false };
    // The feed: the awaited row changes after the view the park was judged on, then the park
    // lands, then the row changes again.
    let (early, own, release) = (change(judged_on + 1), parked(judged_on + 2), change(judged_on + 3));
    let woken = vec![(t, WaitFor::Row(held.clone()))];
    let view = a.view();
    // The page ends before the park's commit, and at it: its own earlier signal does not wake it.
    assert!(waking(&view, &[early.clone()], Moment(2)).is_empty(), "the page ends before the park");
    assert!(waking(&view, &[early.clone(), own.clone()], Moment(2)).is_empty(), "the page ends at the park");
    // The release wakes it, whether the page holds the park's commit, begins at it or begins after it.
    assert_eq!(waking(&view, &[early, own.clone(), release.clone()], Moment(2)), woken);
    assert_eq!(waking(&view, &[own, release.clone()], Moment(2)), woken);
    assert_eq!(waking(&view, &[release.clone()], Moment(2)), woken);
    // Woken and parked again, the second park beyond the page: the page ends with the use of the
    // first wait and a change after it, and neither is the second park's release.
    a.apply(wake_held_by(&a.view(), &a.here(3), t, &WaitFor::Row(held.clone()), LEASE, worker(ma(), "boot 1")), 3);
    let judged_again_on = a.view().seq();
    a.apply(park(&a.view(), &a.here(4), a.tr(t).reference(), WaitFor::Row(held.clone())), 4);
    let page = [parked(judged_again_on), change(judged_again_on + 1)];
    assert!(waking(&a.view(), &page, Moment(5)).is_empty(), "the second park is beyond the page");
}

#[test]
fn a_row_with_no_stored_form_is_refused_by_its_word_and_the_process_goes_on() {
    struct NoBytes;
    impl serde::Serialize for NoBytes {
        fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
            Err(serde::ser::Error::custom("this value has no bytes"))
        }
    }
    let refused = crate::rows::in_form(try_key(TryId::of(&[b"a try"])), KIND_TRY, place(), &NoBytes);
    assert_eq!(word(refused), words::NO_STORED_FORM);
}
