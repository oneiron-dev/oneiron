//! Need G37, the two MED lines of the fourth reading of the text layer: the index entry that the ERASE of an old-door
//! edit itself writes holds the words of every operation that stays in the head; and a link's cause is the one its
//! edit's row stores, so ONE writer's late old-door edit from a second machine leaves a pin as it was.

use super::body_moves::{everyone, human};
use super::body_moves::page_kind;
use super::text_ops::{a_page, edit, op_rows_of, read, replace, two_machines};
use core_memory::shapes::{Writer, WriterClass};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::*;
use core_rows::memory::Query;
use core_rows::store::{RowKey, View};

fn found(v: &super::body_moves::Vault, word: &str) -> bool {
    !plain_search(&v.view(), &everyone(), &Query { words: Some(word.into()), limit: 5, ..Query::default() }).is_empty()
}

#[test]
fn the_erase_of_an_old_door_edit_indexes_the_operations_that_stay() {
    let mut v = super::body_moves::Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the heron stands");
    let r = read(&v, doc, None);
    edit(&mut v, 20, doc, &r.version, vec![replace(&r, 0, 0, "grey ")]);
    let r = read(&v, doc, None);
    edit(&mut v, 21, doc, &r.version, vec![replace(&r, 5, 5, "old ")]);
    assert!(found(&v, "grey"), "the operation's word is found before the erase");
    let keys: Vec<RowKey> = v.view().scan(&TABLE_DOCUMENT, &doc.entity.0.to_stored()).into_iter().map(|(k, _)| RowKey::new(TABLE_DOCUMENT, k)).filter(|k| core_memory::keys::document_key_parts(k).is_some()).collect();
    let (_, begun) = erase_begin(&v.view(), &human(89), &keys[0]).expect("the erase begins");
    v.apply(&human(89), begun);
    assert_eq!(read(&v, doc, None).text, "grey old ");
    assert!(found(&v, "grey") && found(&v, "old"), "the words of the operations that stay are found right after the erase");
    assert!(!found(&v, "heron"), "the erased words are not found");
}

/// One person on two machines with another writer between: A holds (0,P), (1,Q), (2,P) and an operation pinned on them;
/// B, behind at (0,P), saves through the old door as (1,P). When B's edit arrives on A, the pin reads as it did.
#[test]
fn one_writers_late_old_door_edit_from_a_second_machine_leaves_a_pin_as_it_was() {
    let (mut a, mut b, doc) = two_machines("the heron stands");
    let other = WriteContext { writer: Writer { id: super::body_moves::id("cedar"), class: WriterClass::Human }, at: core_rows::scope::Moment(19) };
    let q = edit_document(&a.view(), &page_kind(), &other, doc.entity, DocumentChange { offset: 0, remove: 0, insert: "see ".into(), source: Source::UserStated, written_from: vec![] }).expect("Q's edit on A");
    a.apply(&other, q);
    let p = edit_document(&a.view(), &page_kind(), &human(20), doc.entity, DocumentChange { offset: 20, remove: 0, insert: " still".into(), source: Source::UserStated, written_from: vec![] }).expect("P's edit on A");
    a.apply(&human(20), p);
    let r = read(&a, doc, None);
    let (v1, _) = edit(&mut a, 21, doc, &r.version, vec![replace(&r, 0, 0, "now ")]);
    let pinned = read(&a, doc, Some(&v1));
    assert_eq!(pinned.text, "now see the heron stands still");

    let late = edit_document(&b.view(), &page_kind(), &human(30), doc.entity, DocumentChange { offset: 4, remove: 6, insert: "crane".into(), source: Source::UserStated, written_from: vec![] }).expect("P's edit on B, behind A");
    b.apply(&human(30), late.clone());
    a.apply(&human(40), op_rows_of(&late));
    assert_eq!(read(&a, doc, Some(&v1)), pinned, "the pinned version reads as it did: its text, places and all");
    assert!(read(&a, doc, None).text.contains("crane"), "the head takes the late edit");
}
