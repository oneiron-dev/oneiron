//! A plain delete in a body's batch travels by Replica's delete mark once the Gate's commit door
//! hands the batch through `with_delete_marks` (RP-3): the peer that held the row removes it, and
//! a late copy of the row does not bring it back. Run's owed outcome leaves its index this way.

use crate::behind::units_for_peer;
use crate::tests::{Copy, NOTE, TAG, Vault, note_key, world};
use crate::unit::mark_key_in;
use crate::{TABLE_DELETE_MARK, with_delete_marks};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};

fn deleted_by_a_body(c: &Copy, key: &RowKey) -> Batch {
    let held = c.view().get(key).expect("the row is held");
    Batch::new().expect(key.clone(), Expected::Version(held.version())).delete(key.clone())
}

#[test]
fn a_plain_delete_of_a_travelling_row_travels_by_its_mark_and_the_row_does_not_come_back() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let note = note_key("n1");
    a.write(10, Batch::new().put(Draft::of(note.clone(), NOTE, world("w1"), &"a note".to_string())));
    b.take_all(&v, a.me, &units_for_peer(&a.view(), &v.machines, &v.full(b.me), None));
    assert!(b.view().get(&note).is_some(), "b holds the note");

    let batch = with_delete_marks(&a.view(), &a.kinds, deleted_by_a_body(&a, &note), Moment(20));
    a.write(20, batch);
    let mark = mark_key_in(TABLE_DELETE_MARK, &note);
    assert!(a.view().get(&note).is_none() && a.view().get(&mark).is_some(), "a deleted the note and holds its mark");

    b.take_all(&v, a.me, &units_for_peer(&a.view(), &v.machines, &v.full(b.me), None));
    assert!(b.view().get(&note).is_none(), "the delete travelled by its mark");
    a.take_all(&v, b.me, &units_for_peer(&b.view(), &v.machines, &v.full(a.me), None));
    assert!(a.view().get(&note).is_none(), "and no copy brings the note back");
}

#[test]
fn a_row_of_a_kind_that_stays_on_one_machine_gets_no_mark_and_a_mark_is_never_put_twice() {
    let a = {
        let mut a = Copy::new("a", true, false);
        a.write(10, Batch::new().put(Draft::of(RowKey::new(TAG, b"t1".to_vec()), TAG, world("w1"), &"a tag".to_string())));
        a.write(11, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"a note".to_string())));
        a
    };
    let tag = RowKey::new(TAG, b"t1".to_vec());
    let local = with_delete_marks(&a.view(), &a.kinds, deleted_by_a_body(&a, &tag), Moment(20));
    assert_eq!(local, deleted_by_a_body(&a, &tag), "a local row's delete stays as the body wrote it");
    let note = note_key("n1");
    let marked = crate::mark_delete(&a.view(), &note, Moment(20)).expect("Replica's own move");
    assert_eq!(with_delete_marks(&a.view(), &a.kinds, marked.clone(), Moment(20)), marked, "a batch that holds the mark gets no second");
}

#[test]
fn a_plain_delete_reaches_a_second_machine_only_once_its_mark_is_made() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let note = note_key("n1");
    let put = |c: &mut Copy, at: u64| c.write(at, Batch::new().put(Draft::of(note.clone(), NOTE, world("w1"), &"a note".to_string())));
    let exchange = |from: &Copy, to: &mut Copy| to.take_all(&v, from.me, &units_for_peer(&from.view(), &v.machines, &v.full(to.me), None));
    put(&mut a, 10);
    exchange(&a, &mut b);
    assert!(b.view().get(&note).is_some(), "b holds the note");

    // The body's delete applied as the body wrote it, with no mark: nothing of it is sent, the row
    // stays on the second machine, and the next exchange brings it back to the first.
    a.write(20, deleted_by_a_body(&a, &note));
    assert!(a.view().get(&note).is_none());
    assert!(units_for_peer(&a.view(), &v.machines, &v.full(b.me), None).iter().all(|u| !matches!(u, crate::Unit::DeleteMark(_))), "no unit says the row went");
    exchange(&a, &mut b);
    assert!(b.view().get(&note).is_some(), "a delete without its mark does not travel");
    exchange(&b, &mut a);
    assert!(a.view().get(&note).is_some(), "and the row comes back");

    // The same delete handed through the commit door's `with_delete_marks`: the mark is made in the
    // delete's own commit, travels as its own unit, and the row is gone on both and stays gone.
    let marked = with_delete_marks(&a.view(), &a.kinds, deleted_by_a_body(&a, &note), Moment(30));
    a.write(30, marked);
    assert!(units_for_peer(&a.view(), &v.machines, &v.full(b.me), None).iter().any(|u| matches!(u, crate::Unit::DeleteMark(m) if m.marked() == Some(note.clone()))), "the mark is sent as a delete");
    exchange(&a, &mut b);
    assert!(b.view().get(&note).is_none(), "once the mark is made the row is gone on the second machine");
    exchange(&b, &mut a);
    assert!(a.view().get(&note).is_none() && b.view().get(&note).is_none(), "and no exchange brings it back");
}
