//! The fourth run of the core wave: the wake by a row's commit number, the settlement's one call
//! on the index of tries done with a hold, the outcome owed to a pack as work (card T12), and a
//! refusal that names the kind of row and nothing of what it holds.

use super::third_run::paid_running;
use super::*;
use core_rows::store::{WholeView};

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
