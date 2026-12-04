//! Need G37, the reading of run 3: an erase of one edit of the old door never takes the operations made after it
//! out of the head, and a write at a pinned version indexes the head as it will read.

use super::body_moves::{everyone, human, page_kind};
use super::text_ops::{a_page, edit, op_rows_of, read, replace, two_machines};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::*;
use core_memory::shapes::{Writer, WriterClass};
use core_rows::memory::Query;
use core_rows::store::{Batch, RowKey, View};

/// The key of the one edit of the old door a page holds.
fn the_old_door_edit(v: &super::body_moves::Vault, entity: EntityId) -> RowKey {
    let keys: Vec<RowKey> = v.view().scan(&TABLE_DOCUMENT, &entity.0.to_stored()).into_iter().map(|(k, _)| RowKey::new(TABLE_DOCUMENT, k)).filter(|k| core_memory::keys::document_key_parts(k).is_some()).collect();
    assert_eq!(keys.len(), 1, "one edit of the old door");
    keys[0].clone()
}

/// HIGH of the reading of run 3: the page's text came by one edit of the old door, operations were made on it, and
/// that edit is erased (then its row purged). Every operation stays in the head; one anchored on an erased character
/// is left out and named; the String read gives the same text; the next write of the old door builds on it.
#[test]
fn an_erase_of_the_old_door_edit_under_operations_leaves_them_in_the_head() {
    let mut v = super::body_moves::Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the heron stands");
    let r = read(&v, doc, None);
    edit(&mut v, 20, doc, &r.version, vec![replace(&r, 0, 0, "grey ")]);
    let r = read(&v, doc, None);
    edit(&mut v, 21, doc, &r.version, vec![replace(&r, 5, 5, "old ")]);
    let r = read(&v, doc, None);
    let (on_erased, _) = edit(&mut v, 22, doc, &r.version, vec![replace(&r, r.text.chars().count(), r.text.chars().count(), " still")]);
    assert_eq!(read(&v, doc, None).text, "grey old the heron stands still");

    let key = the_old_door_edit(&v, doc.entity);
    let (_, begun) = erase_begin(&v.view(), &human(89), &key).expect("the erase begins");
    v.apply(&human(89), begun);
    for purged in [false, true] {
        if purged {
            let stamp = core_rows::store::Stamp { who: super::body_moves::id("alder"), when: core_rows::scope::Moment(95), basis: super::body_moves::id("act"), machine: super::body_moves::id("machine") };
            v.handle.apply(core_rows::store::Change::from_batch(Batch::new().delete(key.clone()), &stamp)).expect("the row goes");
        }
        let head = read(&v, doc, None);
        assert_eq!(head.text, "grey old ", "the operations stand without the erased words (purged: {purged})");
        assert!(head.waiting.is_empty(), "no operation waits for the erased edit (purged: {purged})");
        assert_eq!(head.skipped, on_erased.heads, "the operation anchored on an erased character is named (purged: {purged})");
        assert_eq!(document_text(&v.view(), doc.entity), head.text, "the String read gives the same head (purged: {purged})");
    }
    let change = DocumentChange { offset: 0, remove: 0, insert: "an ".into(), source: Source::UserStated, written_from: vec![] };
    let batch = edit_document(&v.view(), &page_kind(), &human(100), doc.entity, change).expect("the old door's next write");
    v.apply(&human(100), batch);
    assert_eq!(read(&v, doc, None).text, "an grey old ", "the old door builds on the head, not on the erased text");
}

/// MED of the reading of run 3: a pack read V, a whole save of the old door arrived from a machine without
/// operations and took out the characters around a place, and the pack writes at V on that place. The index entry
/// made by the write holds the words just written, as every later read does.
#[test]
fn a_write_at_a_pin_on_a_place_a_later_old_door_edit_took_out_is_found_at_once() {
    let (mut a, mut b, doc) = two_machines("the heron stands at the pond");
    let r = read(&a, doc, None);
    let (v1, _) = edit(&mut a, 20, doc, &r.version, vec![replace(&r, 0, 0, "x")]);
    let change = DocumentChange { offset: 16, remove: 12, insert: String::new(), source: Source::UserStated, written_from: vec![] };
    let late = edit_document(&b.view(), &page_kind(), &human(30), doc.entity, change).expect("the old door on a machine without operations");
    b.apply(&human(30), late.clone());
    a.apply(&human(40), op_rows_of(&late));
    let pinned = read(&a, doc, Some(&v1));
    assert_eq!(pinned.text, "xthe heron stands at the pond", "the pin reads as it was");

    edit(&mut a, 50, doc, &v1, vec![replace(&pinned, 25, 25, " quiet ")]);
    assert!(read(&a, doc, None).text.contains("quiet"), "the head holds the words");
    let found = plain_search(&a.view(), &everyone(), &Query { words: Some("quiet".into()), limit: 5, ..Query::default() });
    assert!(found.iter().any(|f| f.hit.row == entity_key(doc.entity)), "the write's index entry holds the words it wrote");
}

/// A writer other than the pages' own whose old-door edit at a number the pages' writer also used sorts BEFORE that
/// writer's edit: an edit made by a machine that is behind lands in the middle of the old door's order.
fn a_writer_sorting_first(entity: EntityId, number: u64) -> WriteContext {
    let own = core_memory::shapes::document_key(entity, number, super::body_moves::id("alder"));
    let names = ["birch", "cedar", "elm", "fir", "oak", "pine", "rowan", "willow"];
    let name = names.into_iter().find(|n| core_memory::shapes::document_key(entity, number, super::body_moves::id(n)).key < own.key).expect("one of eight sorts first");
    WriteContext { writer: Writer { id: super::body_moves::id(name), class: WriterClass::Human }, at: core_rows::scope::Moment(30) }
}

/// HALF of the reading of run 3: a version pinned on A (an edit of the old door, then an operation) reads as it did
/// after an edit of the old door that B made behind A arrives and sorts before A's edit.
#[test]
fn a_late_old_door_edit_in_the_middle_of_the_order_leaves_a_pin_as_it_was() {
    let (mut a, mut b, doc) = two_machines("the heron stands");
    let on_a = edit_document(&a.view(), &page_kind(), &human(20), doc.entity, DocumentChange { offset: 16, remove: 0, insert: " still".into(), source: Source::UserStated, written_from: vec![] }).expect("A's edit of the old door");
    a.apply(&human(20), on_a);
    let r = read(&a, doc, None);
    let (v1, _) = edit(&mut a, 21, doc, &r.version, vec![replace(&r, 0, 3, "a")]);
    let pinned = read(&a, doc, Some(&v1));
    assert_eq!(pinned.text, "a heron stands still");

    let cx = a_writer_sorting_first(doc.entity, 1);
    let late = edit_document(&b.view(), &page_kind(), &cx, doc.entity, DocumentChange { offset: 0, remove: 0, insert: "see ".into(), source: Source::UserStated, written_from: vec![] }).expect("B's edit, behind A");
    b.apply(&cx, late.clone());
    a.apply(&human(40), op_rows_of(&late));
    assert_eq!(read(&a, doc, Some(&v1)), pinned, "the pinned version reads as it did: its text, places and all");
    let head = read(&a, doc, None).text;
    assert!(head.contains("see ") && head.contains("still"), "the head takes the late edit beside its own: {head:?}");
}
