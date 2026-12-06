//! The fourth run of the core wave: the wake by a row's commit number, the settlement's one call
//! on the index of tries done with a hold, the outcome owed to a pack as work (card T12), and a
//! refusal that names the kind of row and nothing of what it holds.

use super::third_run::paid_running;
use super::*;
use core_rows::store::{Expected, WholeView};

fn other_row(name: &[u8]) -> Draft {
    Draft::in_form(RowKey::new(Name::new("test.held"), name.to_vec()), Name::new("test.held"), place(), &1u8).expect("a number has a form")
}

/// Old-fix property RN5: a parked Run records its exact wait, wakes only once on a verified matching release, and retires only that wait.
#[test]
fn rn_8_a_park_judged_on_a_view_older_than_the_page_is_woken_only_by_a_change_after_its_own_commit() {
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    let held = other_row(b"h").key;
    let change = |seq: u64| FeedEntry { seq, key: held.clone(), kind: Name::new("test.held"), deleted: false };
    // The park is judged on a view; three commits change the awaited row before the park lands.
    let judged_on = a.view().seq();
    let parks = park(&a.view(), &a.here(1), a.tr(t).reference(), WaitFor::Row(held.clone()));
    for now in 1..=3 {
        a.apply(Ok(Batch::new().put(other_row(b"h"))), now);
    }
    a.apply(parks, 4);
    let view = a.view();
    let own = view.written_at(&crate::wait::wait_key(t)).expect("the Store says which commit wrote the wait");
    assert_eq!(own, judged_on + 4, "the park landed after the three changes");
    // A page that begins two commits after the park's view and ends before the park's commit:
    // none of its changes is the park's release. The reading without commit numbers takes the
    // park for one before the page; the reading by the commit does not.
    let page = [change(judged_on + 2), change(judged_on + 3)];
    assert_eq!(waking(&view, &page, Moment(5)).len(), 1, "the old reading, kept for a narrowed view");
    assert!(waking_by_commit(&view, &page, Moment(5)).is_empty(), "no change before the park's own commit wakes it");
    assert!(waking_by_commit(&view, &[change(own)], Moment(5)).is_empty(), "nor one of that commit");
    // The change after the park's commit wakes it, in whatever page it comes.
    let woken = vec![(t, WaitFor::Row(held.clone()))];
    assert_eq!(waking_by_commit(&view, &[change(own + 1)], Moment(5)), woken);
    assert_eq!(waking_by_commit(&view, &[change(judged_on + 3), change(own + 1)], Moment(5)), woken);
}

/// The same door through the Store's own feed, read in capped pages by a reader that began one
/// commit after the view the park was judged on.
#[test]
fn rn_8_over_the_stores_own_pages_a_park_is_woken_by_the_page_that_holds_its_release_and_by_no_earlier_one() {
    use core_rows::store::Op;
    const READER: &[u8] = b"test.waits";
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    let held = other_row(b"h").key;
    let parks = park(&a.view(), &a.here(1), a.tr(t).reference(), WaitFor::Row(held.clone()));
    a.apply(Ok(Batch::new().put(other_row(b"h"))), 1);
    let from = a.view().seq();
    a.write.apply(Change { expects: vec![], ops: vec![Op::Resync { reader: READER.to_vec(), through: from, at: Moment(1) }] }).expect("the reader takes its place");
    for now in 2..=3 {
        a.apply(Ok(Batch::new().put(other_row(b"h"))), now);
    }
    a.apply(parks, 4);
    let own = a.view().written_at(&crate::wait::wait_key(t)).expect("the wait's commit");
    a.apply(Ok(Batch::new().put(other_row(b"h"))), 5);
    let view = a.view();
    let (mut pages, mut woke_on, mut the_page_reading_woke_early) = (0, Vec::new(), false);
    loop {
        let page = a.store.read_feed(READER, 2).expect("the reader has a place");
        if page.items.is_empty() {
            break;
        }
        let entries: Vec<FeedEntry> = page.items.iter().map(|i| i.entry.clone()).collect();
        let release_in_page = entries.iter().any(|e| e.key == held && e.seq > own);
        assert_eq!(!waking_by_commit(&view, &entries, Moment(6)).is_empty(), release_in_page, "page {pages}: {entries:?}");
        if release_in_page {
            woke_on.push(pages);
        }
        the_page_reading_woke_early |= !release_in_page && !waking(&view, &entries, Moment(6)).is_empty();
        a.write.apply(Change { expects: vec![], ops: vec![Op::Acknowledge { reader: READER.to_vec(), through: page.through, at: Moment(6) }] }).expect("acknowledged");
        pages += 1;
    }
    assert!(pages >= 2, "the feed came in more than one page");
    assert_eq!(woke_on.len(), 1, "exactly the page with the release wakes the try");
    assert!(the_page_reading_woke_early, "the reading without commit numbers wakes on a page before the park");
}

#[test]
fn a_settlement_takes_every_try_that_carries_its_hold_out_of_the_index_also_the_try_its_own_batch_closes() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot 1");
    let held = hold(HoldState::Held, id("act"));
    let other = HoldSummary { hold: HoldId::of(&[b"another hold"]), ..hold(HoldState::Held, id("act")) };
    // Ended done earlier with the hold; ended done with another hold; still running with the hold.
    let earlier = paid_running(&mut a, "ended earlier", &held);
    a.apply(end(&a.view(), &a.here(1), a.tr(earlier).reference(), &holder, EndHow::Done), 1);
    let unlike = paid_running(&mut a, "another hold", &other);
    a.apply(end(&a.view(), &a.here(1), a.tr(unlike).reference(), &holder, EndHow::Done), 1);
    let closing = paid_running(&mut a, "closed by the settling batch", &held);
    let indexed = |a: &Bench| tries_with_a_hold(&a.view()).iter().map(|tr| tr.id()).collect::<BTreeSet<_>>();
    assert_eq!(indexed(&a), BTreeSet::from([earlier, unlike]));
    // The commit of the outcome: the close of the try and the settlement of its hold in one batch.
    let close = end(&a.view(), &a.here(2), a.tr(closing).reference(), &holder, EndHow::Done).expect("the end is allowed");
    assert!(close.wants.iter().any(|w| matches!(w, Want::Put(d) if d.kind == KIND_DONE_WITH_A_HOLD)), "alone, the close writes its entry");
    a.apply(Ok(settled_in(&a.view(), held.hold, close)), 2);
    assert_eq!(a.tr(closing).closed_as(), Some(&ClosedAs::Ended(EndHow::Done)));
    assert_eq!(indexed(&a), BTreeSet::from([unlike]), "no try of the settled hold is read at the next tick");
    // The late settlement of the other hold: the same call on Line's batch alone; again, nothing.
    a.apply(Ok(settled_in(&a.view(), other.hold, Batch::new())), 3);
    assert!(indexed(&a).is_empty());
    assert_eq!(settled_in(&a.view(), other.hold, Batch::new()), Batch::new());
}

fn owed<'a>(request_key: &'a [u8]) -> OwedOutcome<'a> {
    OwedOutcome {
        request_key,
        place: place(),
        named: BTreeSet::from([ma(), mb()]),
        started_under: StartedUnder { act: id("act"), grant: Some(id("the pack's grant")) },
    }
}

/// The entry's own batch: one row of the pack's, written once per delivery that lands.
fn entry_batch(n: u8) -> Batch {
    Batch::new().expect(other_row(b"told").key, Expected::Absent).put(other_row(&[b't', n])).put(other_row(b"told"))
}

#[test]
fn one_outcome_is_delivered_once_across_a_restart_and_a_change_of_executor() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let key = b"act 1, request 0".as_slice();
    let work = owed_work(key);
    // The commit that records the outcome makes the owed work; recorded again, nothing more.
    let (t1, batch) = owe_outcome(&a.view(), &a.here(0), owed(key), LEASE).expect("the outcome is owed");
    a.apply(Ok(batch), 0);
    assert_eq!(outcomes_owed(&a.view()), vec![(key.to_vec(), work)]);
    assert_eq!(owe_outcome(&a.view(), &a.here(0), owed(key), LEASE).expect("owed already"), (t1, Batch::new()));
    // The delivery starts; the machine stops before the entry's commit lands.
    let boot_1 = worker(ma(), "boot 1");
    a.claim(t1, boot_1, 1);
    a.start(t1, boot_1, 1);
    let lost = deliver_outcome(&a.view(), &a.here(2), Home::ThisMachine, key, a.tr(t1).reference(), &boot_1).expect("built before the stop").and(entry_batch(1));
    let mut t2 = None;
    for (_, answer) in after_restart(&a.view(), &a.here(10), id("boot 2")) {
        let (next, batch) = answer.expect("the try of the earlier process is handled");
        a.apply(Ok(batch), 10);
        t2 = t2.or(next);
    }
    let t2 = t2.expect("the owed work is taken again without a person");
    assert_eq!(outcomes_owed(&a.view()), vec![(key.to_vec(), work)], "a stop leaves the outcome owed");
    assert!(a.try_apply(lost, 11).is_err(), "the delivery of the earlier process does not land");
    // The executor changes: the work's row and the index entry travel, the next machine takes over.
    carry(&a, &mut b, work, 12);
    let entry = a.view().scan(&TABLE_OUTCOME_OWED, &[]).pop().expect("the entry travels").1;
    b.apply(Ok(Batch::new().put(Draft { key: RowKey::new(TABLE_OUTCOME_OWED, key.to_vec()), kind: entry.kind.clone(), place: entry.place, body: entry.body.clone(), readers: None })), 12);
    let (t3, batch) = take_over_as(&b.view(), &b.here(500), Home::ThisMachine, work, &MachinePart::default(), 0, LEASE).expect("the lease is over");
    b.apply(Ok(batch), 500);
    carry(&b, &mut a, work, 501);
    let boot_2 = worker(ma(), "boot 2");
    assert_eq!(word(claim(&a.view(), &a.here(502), t2, boot_2, LEASE, None)), words::FENCE_STOOD_DOWN, "the old executor delivers nothing");
    // The new executor delivers: the entry's batch and the end of the owed work are one commit.
    let on_b = worker(mb(), "boot 1");
    b.claim(t3, on_b, 503);
    b.start(t3, on_b, 503);
    let delivery = deliver_outcome(&b.view(), &b.here(504), Home::ThisMachine, key, b.tr(t3).reference(), &on_b).expect("the fence stands").and(entry_batch(2));
    b.apply(Ok(delivery.clone()), 504);
    assert!(outcomes_owed(&b.view()).is_empty(), "the mark ended with the entry's commit");
    assert_eq!(b.work(work).outcome(), Some(&WorkOutcome::Done));
    // One delivery: the same commit again, a second end, and a later let-go change nothing.
    assert!(b.try_apply(delivery, 505).is_err());
    assert_eq!(word(deliver_outcome(&b.view(), &b.here(505), Home::ThisMachine, key, b.tr(t3).reference(), &on_b)), words::TRY_CLOSED);
    assert_eq!(outcome_no_longer_owed(&b.view(), &b.here(506), key).expect("nothing is owed"), Batch::new());
    let told: Vec<_> = b.view().scan(&Name::new("test.held"), b"t").into_iter().map(|(k, _)| k).collect();
    assert_eq!(told, vec![vec![b't', 2], b"told".to_vec()], "the pack heard its outcome once");
}

/// Old-fix property RN24: Run writes keep their originating try and fence across execution boundaries rather than using the receiving worker's context.
#[test]
fn an_executor_whose_lease_ran_out_delivers_nothing_also_before_it_has_seen_the_take_over() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let key = b"act 1, request 0".as_slice();
    let (t1, batch) = owe_outcome(&a.view(), &a.here(0), owed(key), LEASE).expect("the outcome is owed");
    a.apply(Ok(batch), 0);
    let on_a = worker(ma(), "boot 1");
    a.claim(t1, on_a, 1);
    a.start(t1, on_a, 1);
    // The row travels; the first machine falls silent with its delivery running; the second takes over and delivers.
    carry(&a, &mut b, owed_work(key), 2);
    let (t2, batch) = take_over_as(&b.view(), &b.here(500), Home::ThisMachine, owed_work(key), &MachinePart::default(), 0, LEASE).expect("the lease is over");
    b.apply(Ok(batch), 500);
    let on_b = worker(mb(), "boot 1");
    b.claim(t2, on_b, 501);
    b.start(t2, on_b, 501);
    b.apply(deliver_outcome(&b.view(), &b.here(502), Home::ThisMachine, key, b.tr(t2).reference(), &on_b), 502);
    // The first machine has seen nothing of it: on its own rows its try runs under the fence that
    // stands there. Its lease ran out by its own clock, and that alone stops its delivery.
    assert_eq!(a.tr(t1).state(), TryState::Running);
    assert_eq!(word(deliver_outcome(&a.view(), &a.here(503), Home::ThisMachine, key, a.tr(t1).reference(), &on_a)), words::LEASE_OVER);
    // While its lease was live it could deliver: the refusal is the lease, not the try.
    assert!(deliver_outcome(&a.view(), &a.here(50), Home::ThisMachine, key, a.tr(t1).reference(), &on_a).is_ok());
}

#[test]
fn an_owed_outcome_ends_when_the_pack_is_removed_or_a_holder_lets_it_go_and_no_delivery_lands_after() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot 1");
    // Let go while the delivery runs: the running try is asked to stop and its commit cannot land.
    let running = b"act 1, request 0".as_slice();
    let (t, batch) = owe_outcome(&a.view(), &a.here(0), owed(running), LEASE).expect("owed");
    a.apply(Ok(batch), 0);
    a.claim(t, holder, 1);
    a.start(t, holder, 1);
    let delivery = deliver_outcome(&a.view(), &a.here(2), Home::ThisMachine, running, a.tr(t).reference(), &holder).expect("built before the let-go").and(entry_batch(1));
    // Let go before any worker took it (the pack was removed): the ready try is closed.
    let waiting = b"act 1, request 1".as_slice();
    let (ready_try, batch) = owe_outcome(&a.view(), &a.here(2), owed(waiting), LEASE).expect("owed");
    a.apply(Ok(batch), 2);
    for key in [running, waiting] {
        a.apply(let_outcome_go(&a.view(), &a.here(3), Home::ThisMachine, key).map(LetGo::batch), 3);
        assert_eq!(a.work(owed_work(key)).outcome(), Some(&WorkOutcome::Cancelled));
        assert_eq!(outcome_no_longer_owed(&a.view(), &a.here(4), key).expect("ended already"), Batch::new(), "the move made again changes nothing");
    }
    assert!(outcomes_owed(&a.view()).is_empty(), "neither outcome is owed any more");
    assert_eq!((a.tr(t).state(), a.tr(ready_try).state()), (TryState::Stopping, TryState::Closed));
    assert!(a.try_apply(delivery, 5).is_err(), "a delivery built before the let-go does not land");
    assert_eq!(word(next_try(&a.view(), &a.here(6), owed_work(waiting), Asker::Core)), words::CANCELLED, "no try follows");
}

#[test]
fn a_refusal_for_a_row_that_does_not_read_names_the_kind_of_row_and_nothing_of_its_content() {
    use core_rows::form::FormError;
    const CONTENT: &str = "words of the row";
    for error in [FormError::Unreadable(CONTENT.into()), FormError::NoCanonicalBytes(CONTENT.into()), FormError::OtherVersion(9)] {
        let refusal = crate::rows::unreadable("try", &error);
        assert_eq!(refusal.word, words::UNREADABLE_ROW);
        assert!(refusal.why.contains("try") && !refusal.why.contains(CONTENT) && !refusal.why.contains(&error.to_string()), "{}", refusal.why);
    }
    // Through the moves: a try, a work row and a wait whose stored bytes do not read.
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    a.apply(park(&a.view(), &a.here(1), a.tr(t).reference(), WaitFor::Kind(Name::new("test.held"))), 1);
    let mut body = vec![core_rows::form::FORM_V1];
    body.extend_from_slice(CONTENT.as_bytes());
    let spoiled = |key: RowKey, kind: Name| Batch::new().put(Draft { key, kind, place: place(), body: body.clone(), readers: None });
    a.apply(Ok(spoiled(crate::wait::wait_key(t), KIND_WAIT)), 2);
    let no_wait = wake_held_by(&a.view(), &a.here(3), t, &WaitFor::Kind(Name::new("test.held")), LEASE, worker(ma(), "boot 1")).expect_err("the wait does not read");
    a.apply(Ok(spoiled(try_key(t), KIND_TRY)), 3);
    let no_try = fence_check(&a.view(), &a.here(4), TryRef { try_id: t, fence: 1 }).expect_err("the try does not read");
    let row = a.view().get(&try_key(t)).expect("the spoiled row");
    let no_work = settle(&row, &row, Moment(4)).expect_err("the work row does not read");
    for (refusal, kind) in [(no_wait, "wait"), (no_try, "try"), (no_work, "work row")] {
        assert_eq!(refusal.word, words::UNREADABLE_ROW);
        assert!(refusal.why.contains(kind) && !refusal.why.contains(CONTENT), "{}", refusal.why);
    }
    // The writer's door: a value with no stored form is refused by the kind of row, without the encoder's text.
    struct NoBytes;
    impl serde::Serialize for NoBytes {
        fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
            Err(serde::ser::Error::custom(CONTENT))
        }
    }
    let refused = crate::rows::in_form(try_key(t), KIND_TRY, place(), &NoBytes).expect_err("no stored form");
    assert!(refused.why.contains("run.try") && !refused.why.contains(CONTENT), "{}", refused.why);
}
