//! Need G37: the text operations of a document, made apart on two machines, meet through `receive` as ordinary
//! rows: each machine takes the other's in, and both read one text and index one entry by Memory's ONE fold.

use crate::behind::units_for_peer;
use crate::tests::*;
use crate::unit::Unit;
use core_memory::text_ops::read_at;
use core_memory::{DocumentChange, edit_document, edit_text, entity_key, index, put_entity};
use core_rows::document::{DocumentId, TextChange};
use core_rows::memory::{EntityBody, EntityId, Source};
use core_rows::store::{RowKey, View};

fn send(from: &Copy, to: &mut Copy, v: &Vault) {
    let units = units_for_peer(&from.view(), &v.machines, &v.full(to.me), None);
    to.take_all(v, from.me, &units);
}

#[test]
fn text_operations_made_apart_meet_through_receive_and_fold_alike() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, true), Copy::new("b", true, true));
    let e = EntityId::of(&[b"page one"]);
    a.write(10, put_entity(&a.view(), &page_kind(), &a.cx(10), e, world("w1"), &EntityBody::new(PAGE, "a page"), &[]).expect("the entity"));
    let change = DocumentChange { offset: 0, remove: 0, insert: "the heron stands at the pond".into(), source: Source::UserStated, written_from: vec![] };
    a.write(11, edit_document(&a.view(), &page_kind(), &a.cx(11), e, change).expect("the first text"));
    send(&a, &mut b, &v);
    let doc = DocumentId::head(e);
    let start = read_at(&b.view(), doc, None).expect("B holds the page");
    assert_eq!(start, read_at(&a.view(), doc, None).expect("A holds the page"));

    // Apart: A replaces the start, B the end, both at the version both hold.
    let on_a = TextChange { from: start.cursor(0), to: start.cursor(3), insert: "a grey".into() };
    let on_b = TextChange { from: start.cursor(24), to: start.cursor(28), insert: "lake".into() };
    a.write(20, edit_text(&a.view(), &page_kind(), &a.cx(20), doc, &start.version, vec![on_a], Source::UserStated, &[]).expect("A's edit").1);
    b.write(21, edit_text(&b.view(), &page_kind(), &b.cx(21), doc, &start.version, vec![on_b], Source::UserStated, &[]).expect("B's edit").1);

    let entry = |c: &Copy| -> Option<index::RowEntries> { c.view().get(&RowKey::new(index::TABLE_ROW, index::encode_row_key(&entity_key(e))))?.read() };
    let b_before = entry(&b).map(|l| l.terms);
    let units = units_for_peer(&a.view(), &v.machines, &v.full(b.me), None);
    assert!(units.iter().any(|u| matches!(u, Unit::Row(r) if core_memory::text_ops::op_of_key(&r.key).is_some())), "an operation travels as a row");
    send(&a, &mut b, &v);
    send(&b, &mut a, &v);
    let (here, there) = (read_at(&a.view(), doc, None).expect("A reads"), read_at(&b.view(), doc, None).expect("B reads"));
    assert_eq!(here, there, "the same rows, the same fold: text, version and places");
    assert_eq!(here.text, "a grey heron stands at the lake");
    assert_eq!(entry(&a).map(|l| l.terms), entry(&b).map(|l| l.terms), "both index the page from the one fold");
    assert_ne!(entry(&b).map(|l| l.terms), b_before, "B's entry was made again with A's words");
}

/// The second reading's HIGH: an operation on A anchored on a character of the old door's text, and a replace of
/// the whole text through the old door on B, which holds no operation: once both take the other's rows through
/// `receive`, both read one text that holds both, and neither loses the document.
#[test]
fn an_operation_and_an_old_door_replace_made_apart_meet_and_both_read() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, true), Copy::new("b", true, true));
    let e = EntityId::of(&[b"page two"]);
    a.write(10, put_entity(&a.view(), &page_kind(), &a.cx(10), e, world("w1"), &EntityBody::new(PAGE, "a page"), &[]).expect("the entity"));
    let first = DocumentChange { offset: 0, remove: 0, insert: "hello".into(), source: Source::UserStated, written_from: vec![] };
    a.write(11, edit_document(&a.view(), &page_kind(), &a.cx(11), e, first).expect("the first text"));
    send(&a, &mut b, &v);
    let doc = DocumentId::head(e);
    let start = read_at(&a.view(), doc, None).expect("A holds the page");

    let on_a = TextChange { from: start.cursor(5), to: start.cursor(5), insert: " world".into() };
    a.write(20, edit_text(&a.view(), &page_kind(), &a.cx(20), doc, &start.version, vec![on_a], Source::UserStated, &[]).expect("A's operation").1);
    let replace = DocumentChange { offset: 0, remove: 5, insert: "bye".into(), source: Source::UserStated, written_from: vec![] };
    b.write(21, edit_document(&b.view(), &page_kind(), &b.cx(21), e, replace).expect("B's replace through the old door"));
    send(&a, &mut b, &v);
    send(&b, &mut a, &v);
    let (here, there) = (read_at(&a.view(), doc, None).expect("A reads"), read_at(&b.view(), doc, None).expect("B reads"));
    assert_eq!(here, there, "the same rows, the same fold");
    assert_eq!(here.text, "bye world", "the replace and the operation both stand");
}
