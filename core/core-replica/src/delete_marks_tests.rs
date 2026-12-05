//! A plain delete in a body's batch travels by Replica's delete mark once the Gate's commit door
//! hands the batch through `deletes_that_travel` (RP-3): the peer that held the row removes it, and
//! a late copy of the row does not bring it back. Run's owed outcome leaves its index this way.

use crate::behind::units_for_peer;
use crate::tests::{Copy, NOTE, RECEIPT, TAG, Vault, note_key, world};
use crate::unit::mark_key_in;
use crate::{TABLE_DELETE_MARK, deletes_that_travel, words};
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

    let batch = deletes_that_travel(&a.view(), &a.kinds, deleted_by_a_body(&a, &note), Moment(20)).expect("a plain delete passes");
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
    let local = deletes_that_travel(&a.view(), &a.kinds, deleted_by_a_body(&a, &tag), Moment(20));
    assert_eq!(local, Ok(deleted_by_a_body(&a, &tag)), "a local row's delete stays as the body wrote it");
    let note = note_key("n1");
    let marked = crate::mark_delete(&a.view(), &note, Moment(20)).expect("Replica's own move");
    assert_eq!(deletes_that_travel(&a.view(), &a.kinds, marked.clone(), Moment(20)), Ok(marked), "a batch that holds the mark gets no second");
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

    // The same delete handed through the commit door's `deletes_that_travel`: the mark is made in the
    // delete's own commit, travels as its own unit, and the row is gone on both and stays gone.
    let marked = deletes_that_travel(&a.view(), &a.kinds, deleted_by_a_body(&a, &note), Moment(30)).expect("a plain delete passes");
    a.write(30, marked);
    assert!(units_for_peer(&a.view(), &v.machines, &v.full(b.me), None).iter().any(|u| matches!(u, crate::Unit::DeleteMark(m) if m.marked() == Some(note.clone()))), "the mark is sent as a delete");
    exchange(&a, &mut b);
    assert!(b.view().get(&note).is_none(), "once the mark is made the row is gone on the second machine");
    exchange(&b, &mut a);
    assert!(a.view().get(&note).is_none() && b.view().get(&note).is_none(), "and no exchange brings it back");
}

/// `key` deleted and put again by one batch with the body `text`, as a body writes it.
fn put_again(key: &RowKey, kind: core_base::register::Name, text: &str) -> Batch {
    Batch::new().delete(key.clone()).put(Draft::of(key.clone(), kind, world("w1"), &text.to_string()))
}

#[test]
fn a_record_deleted_and_put_again_with_another_content_is_refused_and_the_same_content_passes() {
    let mut a = Copy::new("a", true, false);
    // A receipt: a kind that travels and is joined by identity (one identity, one content).
    let key = RowKey::new(RECEIPT, b"r1".to_vec());
    a.write(10, Batch::new().put(Draft::of(key.clone(), RECEIPT, world("w1"), &"the receipt, first reading".to_string())));
    let refused = deletes_that_travel(&a.view(), &a.kinds, put_again(&key, RECEIPT, "the receipt, read again"), Moment(20)).expect_err("another content under the record's identity");
    assert_eq!(refused.word, words::RECORD_CONTENT_CHANGED, "a word of its own");
    assert!(refused.why.contains("write a new record") && refused.why.contains("plain row"), "the refusal says what to do in its place: {}", refused.why);
    // Another place or another kind under the same identity is another content too.
    let moved = Batch::new().delete(key.clone()).put(Draft::of(key.clone(), RECEIPT, world("w2"), &"the receipt, first reading".to_string()));
    assert_eq!(deletes_that_travel(&a.view(), &a.kinds, moved, Moment(20)).map_err(|r| r.word), Err(words::RECORD_CONTENT_CHANGED));
    // The same content put again (new large bytes for a row are given that way) passes as written, with no mark.
    let same = put_again(&key, RECEIPT, "the receipt, first reading");
    assert_eq!(deletes_that_travel(&a.view(), &a.kinds, same.clone(), Moment(20)), Ok(same));
    // A record this machine does not hold is a new record: nothing to change.
    let new = put_again(&RowKey::new(RECEIPT, b"r2".to_vec()), RECEIPT, "another receipt");
    assert_eq!(deletes_that_travel(&a.view(), &a.kinds, new.clone(), Moment(20)), Ok(new));
}

#[test]
fn a_plain_row_deleted_and_put_again_with_another_content_passes_and_the_later_row_stands_on_both_machines() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let exchange = |from: &Copy, to: &mut Copy| to.take_all(&v, from.me, &units_for_peer(&from.view(), &v.machines, &v.full(to.me), None));
    // A note: a kind joined by its later stamp (a row written in place).
    let note = note_key("n1");
    a.write(10, Batch::new().put(Draft::of(note.clone(), NOTE, world("w1"), &"a note".to_string())));
    exchange(&a, &mut b);
    let again = put_again(&note, NOTE, "the note, written again");
    let passed = deletes_that_travel(&a.view(), &a.kinds, again.clone(), Moment(20));
    assert_eq!(passed, Ok(again), "the batch passes as the body wrote it, with no mark");
    a.write(20, passed.expect("passed"));
    exchange(&a, &mut b);
    assert_eq!(b.view().get(&note), a.view().get(&note), "the later row stands on the second machine");
    assert!(crate::receive::set_aside_rows(&b.view()).is_empty(), "and nothing is set aside");
    exchange(&b, &mut a);
    assert_eq!(a.view().get(&note).map(|r| r.read::<String>()), Some(Some("the note, written again".to_string())), "and on its writer");
}

#[test]
fn a_plain_put_over_a_record_that_stands_with_another_content_is_refused_and_the_same_content_passes() {
    let mut a = Copy::new("a", true, false);
    // A receipt: a kind that travels and is joined by identity (one identity, one content).
    let key = RowKey::new(RECEIPT, b"r1".to_vec());
    let put = |place, text: &str| Batch::new().put(Draft::of(key.clone(), RECEIPT, place, &text.to_string()));
    let judged = |a: &Copy, batch: Batch| deletes_that_travel(&a.view(), &a.kinds, batch, Moment(20));
    a.write(10, put(world("w1"), "the receipt, first reading"));
    // No delete before it: the put alone, over the record held here.
    let refused = judged(&a, put(world("w1"), "the receipt, read again")).expect_err("another content over the record that stands");
    assert_eq!(refused.word, words::RECORD_CONTENT_CHANGED, "the word of the delete and put again");
    assert!(refused.why.contains("write a new record") && refused.why.contains("plain row"), "the refusal says what to do in its place: {}", refused.why);
    assert!(refused.why.contains(RECEIPT.as_str()) && !refused.why.contains("114"), "it names the table and never the key's bytes: {}", refused.why);
    assert_eq!(judged(&a, put(world("w2"), "the receipt, first reading")).map_err(|r| r.word), Err(words::RECORD_CONTENT_CHANGED), "another place is another content");
    // The same content put again passes as the body wrote it.
    let same = put(world("w1"), "the receipt, first reading");
    assert_eq!(judged(&a, same.clone()), Ok(same.clone()));
    // The LAST want about a key is what stands when the batch has landed: it alone is judged.
    let ends_same = put(world("w1"), "the receipt, read again").and(same.clone());
    assert_eq!(judged(&a, ends_same.clone()), Ok(ends_same));
    let ends_changed = same.and(put(world("w1"), "the receipt, read again"));
    assert_eq!(judged(&a, ends_changed).map_err(|r| r.word), Err(words::RECORD_CONTENT_CHANGED));
    // A record this machine does not hold is a new record, and a plain row (joined by its later stamp) is written in place.
    let new = Batch::new().put(Draft::of(RowKey::new(RECEIPT, b"r2".to_vec()), RECEIPT, world("w1"), &"another receipt".to_string()));
    assert_eq!(judged(&a, new.clone()), Ok(new));
    a.write(11, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"a note".to_string())));
    let note_again = Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"the note, written again".to_string()));
    assert_eq!(judged(&a, note_again.clone()), Ok(note_again));
}
