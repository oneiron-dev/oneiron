//! Need G48: the declared layout of a document. Marked text, map, a list whose children move, and a tree, folded by
//! ONE fold on every machine; an unknown or mismatched layout refused; a child taken out never brought back; an
//! erased word never read again through a container or an old version.

use super::body_moves::{Vault, human, page_kind};
use super::text_ops::{op_rows_of, read, two_machines};
use core_memory::layout_ops::{KIND_LAYOUT_OP, edit_layout, layout_op_key, read_layout};
use core_memory::words::{LAYOUT_MISMATCH, LAYOUT_NOT_DECLARED, NOT_SHOWN};
use core_memory::*;
use core_rows::document::{CharSpan, DocumentId, DocumentRead, OpId, Version};
use core_rows::layout::{CellValue, ChildPlace, ContainerId, DocumentLayout, LayoutChange, LayoutRead};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, View};
use std::collections::BTreeMap;

fn kind(layout: DocumentLayout) -> KindDecl {
    page_kind().laid_out_as(layout)
}

fn change(v: &mut Vault, at: u64, layout: DocumentLayout, doc: DocumentId, version: &Version, changes: Vec<LayoutChange>) -> (Version, Batch) {
    let (version, batch) = edit_layout(&v.view(), &kind(layout), &human(at), doc, version, changes, Source::UserStated, &[]).expect("the layout edit");
    v.apply(&human(at), batch.clone());
    (version, batch)
}

fn layout_of(v: &Vault, layout: DocumentLayout, doc: DocumentId) -> LayoutRead {
    read_layout(&v.view(), &kind(layout), doc, None, None).expect("the layout reads")
}

fn set(map: ContainerId, name: &str, value: Option<CellValue>) -> LayoutChange {
    LayoutChange::Set { map, name: name.into(), value }
}

fn value(s: &str) -> Option<CellValue> {
    Some(CellValue::Value(s.into()))
}

fn cells(read: &LayoutRead, map: ContainerId) -> BTreeMap<String, CellValue> {
    read.containers.get(&map).map(|c| c.cells.clone()).unwrap_or_default()
}

/// The characters `from..to` of a read, as the spans of the operations that inserted them.
fn spans(r: &DocumentRead, from: usize, to: usize) -> Vec<CharSpan> {
    let mut out: Vec<CharSpan> = Vec::new();
    for place in &r.places[from..to] {
        match out.last_mut() {
            Some(span) if span.op == place.op && span.to == place.index => span.to += 1,
            _ => out.push(CharSpan { op: place.op, from: place.index, to: place.index + 1 }),
        }
    }
    out
}

fn bold(r: &DocumentRead, from: usize, to: usize, on: bool) -> LayoutChange {
    LayoutChange::Mark { chars: spans(r, from, to), mark: core_base::register::Name::new("text.bold"), value: on.then(|| "yes".into()) }
}

/// The words of a read's marked runs, by the text read beside them.
fn marked_words(read: &LayoutRead) -> Vec<String> {
    let text = read.text.as_ref().expect("a marked text reads its text");
    read.marks.iter().map(|run| {
        let (from, to) = (text.offset(&core_rows::document::TextCursor { after: Some(run.from) }).unwrap() - 1, text.offset(&core_rows::document::TextCursor { after: Some(run.to) }).unwrap());
        text.text.chars().skip(from).take(to - from).collect()
    }).collect()
}

/// Every row a vault holds for a document, as one machine would carry them to another.
fn carried(batches: &[&Batch]) -> Vec<Batch> {
    batches.iter().map(|b| op_rows_of(b)).collect()
}

#[test]
fn marks_over_a_text_follow_its_characters_and_meet_alike_on_two_machines() {
    let (mut a, mut b, doc) = two_machines("the heron stands at the pond");
    let text = read(&a, doc, None);
    let marked = DocumentLayout::MarkedText;
    let (_, on_a) = change(&mut a, 20, marked, doc, &Version::default(), vec![bold(&text, 4, 9, true)]);
    let (_, on_b) = change(&mut b, 21, marked, doc, &Version::default(), vec![bold(&text, 24, 28, true)]);
    assert_eq!(marked_words(&layout_of(&a, marked, doc)), vec!["heron"]);
    for batch in carried(&[&on_a]) {
        b.apply(&human(30), batch);
    }
    for batch in carried(&[&on_b]) {
        a.apply(&human(30), batch);
    }
    let (here, there) = (layout_of(&a, marked, doc), layout_of(&b, marked, doc));
    assert_eq!(here, there, "the same rows, the same fold");
    assert_eq!(marked_words(&here), vec!["heron", "pond"]);
    change(&mut a, 40, marked, doc, &here.version, vec![bold(&text, 4, 6, false)]);
    assert_eq!(marked_words(&layout_of(&a, marked, doc)), vec!["ron", "pond"], "a later mark takes it off the characters it names only");
}

#[test]
fn cells_set_apart_on_two_machines_both_stand_and_one_cell_set_twice_keeps_one_value_on_both() {
    let (mut a, mut b, doc) = two_machines("workbook");
    let map = DocumentLayout::Map;
    let root = ContainerId::root(doc.entity);
    let (_, a1) = change(&mut a, 20, map, doc, &Version::default(), vec![set(root, "A1", value("12")), set(root, "C1", value("from a"))]);
    let (_, b1) = change(&mut b, 21, map, doc, &Version::default(), vec![set(root, "B1", value("7")), set(root, "C1", value("from b"))]);
    for batch in carried(&[&a1]) {
        b.apply(&human(30), batch);
    }
    for batch in carried(&[&b1]) {
        a.apply(&human(30), batch);
    }
    let (here, there) = (layout_of(&a, map, doc), layout_of(&b, map, doc));
    assert_eq!(here, there, "the same rows, the same fold");
    let got = cells(&here, root);
    assert_eq!((got.get("A1"), got.get("B1")), (value("12").as_ref(), value("7").as_ref()), "both cells stand");
    assert!(matches!(got.get("C1"), Some(CellValue::Value(v)) if v == "from a" || v == "from b"), "one cell written twice holds ONE whole value, not a merge");
}

#[test]
fn a_cell_whose_map_is_replaced_whole_never_brings_its_old_words_back() {
    let mut v = Vault::new();
    let doc = super::text_ops::a_page(&mut v, "act-1/book", "book");
    let map = DocumentLayout::Map;
    let root = ContainerId::root(doc.entity);
    let sheet = ContainerId::named(root, "sheet");
    let (v1, _) = change(&mut v, 20, map, doc, &Version::default(), vec![set(root, "sheet", Some(CellValue::Map)), set(sheet, "A1", value("secret"))]);
    assert_eq!(cells(&layout_of(&v, map, doc), sheet).get("A1"), value("secret").as_ref());
    let (v2, _) = change(&mut v, 21, map, doc, &v1, vec![set(root, "sheet", value("flat")), set(root, "sheet", Some(CellValue::Map))]);
    let now = layout_of(&v, map, doc);
    assert_eq!(now.version, v2);
    assert!(cells(&now, sheet).is_empty(), "the map set again starts empty: the replaced cell's words do not come back");
}

#[test]
fn an_unknown_or_mismatched_layout_is_refused_never_read_as_a_weaker_form() {
    let mut v = Vault::new();
    let doc = super::text_ops::a_page(&mut v, "act-1/book", "book");
    let root = ContainerId::root(doc.entity);
    change(&mut v, 20, DocumentLayout::Map, doc, &Version::default(), vec![set(root, "A1", value("1"))]);
    for other in [DocumentLayout::MarkedText, DocumentLayout::MovableList, DocumentLayout::Tree] {
        let refused = read_layout(&v.view(), &kind(other), doc, None, None).expect_err("a row of the map layout read under another");
        assert_eq!(refused.word, LAYOUT_MISMATCH, "{other:?}");
    }
    assert_eq!(read_layout(&v.view(), &page_kind(), doc, None, None).expect_err("no layout declared").word, LAYOUT_NOT_DECLARED);
    let not_text = KindDecl { shape: core_rows::store::Shape::Entity { document: None }, ..kind(DocumentLayout::Map) };
    assert_eq!(read_layout(&v.view(), &not_text, doc, None, None).expect_err("a layout that does not fit the shape").word, LAYOUT_NOT_DECLARED);
    let wrong = edit_layout(&v.view(), &kind(DocumentLayout::Map), &human(30), doc, &Version::default(), vec![LayoutChange::Remove { child: root }], Source::UserStated, &[]).expect_err("a change the map does not hold");
    assert_eq!(wrong.word, LAYOUT_MISMATCH);

    // A row under a layout key whose bytes are a layout this build does not know.
    let place = v.view().get(&entity_key(doc.entity)).expect("the page").place;
    let key = layout_op_key(doc.entity, OpId::of(&[b"from a later build"]));
    v.apply(&human(40), Batch::new().put(Draft { key, kind: KIND_LAYOUT_OP, place, body: vec![0, 9, 9, 9], readers: None }));
    let refused = read_layout(&v.view(), &kind(DocumentLayout::Map), doc, None, None).expect_err("an unknown layout");
    assert_eq!(refused.word, LAYOUT_MISMATCH, "not read as the map without that row");
}

fn list_insert(root: ContainerId, after: Option<OpId>) -> LayoutChange {
    LayoutChange::Insert { at: ChildPlace { parent: root, after } }
}

fn children(read: &LayoutRead, of: ContainerId) -> Vec<ContainerId> {
    read.containers.get(&of).map(|c| c.children.clone()).unwrap_or_default()
}

/// A list of three slides on two machines: A, B, C.
fn three_slides(layout: DocumentLayout) -> (Vault, Vault, DocumentId, Version, [OpId; 3]) {
    let (mut a, mut b, doc) = two_machines("deck");
    let root = ContainerId::root(doc.entity);
    let (v1, b1) = change(&mut a, 20, layout, doc, &Version::default(), vec![list_insert(root, None)]);
    let s1 = v1.heads[0];
    let (v2, b2) = change(&mut a, 21, layout, doc, &v1, vec![list_insert(root, Some(s1))]);
    let s2 = v2.heads[0];
    let (v3, b3) = change(&mut a, 22, layout, doc, &v2, vec![list_insert(root, Some(s2))]);
    for batch in carried(&[&b1, &b2, &b3]) {
        b.apply(&human(23), batch);
    }
    (a, b, doc, v3.clone(), [s1, s2, v3.heads[0]])
}

#[test]
fn a_list_child_moved_on_one_machine_and_edited_on_another_stands_moved_and_edited() {
    let list = DocumentLayout::MovableList;
    let (mut a, mut b, doc, v, [s1, s2, s3]) = three_slides(list);
    let root = ContainerId::root(doc.entity);
    let [x, y, z] = [s1, s2, s3].map(ContainerId::made_by);
    assert_eq!(children(&layout_of(&a, list, doc), root), vec![x, y, z]);
    let (_, moved) = change(&mut a, 30, list, doc, &v, vec![LayoutChange::Move { child: x, at: ChildPlace { parent: root, after: Some(s3) } }]);
    let (_, edited) = change(&mut b, 31, list, doc, &v, vec![set(x, "title", value("first slide"))]);
    for batch in carried(&[&moved]) {
        b.apply(&human(40), batch);
    }
    for batch in carried(&[&edited]) {
        a.apply(&human(40), batch);
    }
    let (here, there) = (layout_of(&a, list, doc), layout_of(&b, list, doc));
    assert_eq!(here, there);
    assert_eq!(children(&here, root), vec![y, z, x], "the child stands where it was moved");
    assert_eq!(cells(&here, x).get("title"), value("first slide").as_ref(), "with the edit made apart");
}

#[test]
fn a_list_child_moved_on_one_machine_and_taken_out_on_another_is_not_brought_back() {
    let list = DocumentLayout::MovableList;
    let (mut a, mut b, doc, v, [s1, _, s3]) = three_slides(list);
    let root = ContainerId::root(doc.entity);
    let x = ContainerId::made_by(s1);
    let (_, moved) = change(&mut a, 30, list, doc, &v, vec![LayoutChange::Move { child: x, at: ChildPlace { parent: root, after: Some(s3) } }, set(x, "title", value("moved and kept"))]);
    let (_, removed) = change(&mut b, 31, list, doc, &v, vec![LayoutChange::Remove { child: x }]);
    for batch in carried(&[&moved]) {
        b.apply(&human(40), batch);
    }
    for batch in carried(&[&removed]) {
        a.apply(&human(40), batch);
    }
    let (here, there) = (layout_of(&a, list, doc), layout_of(&b, list, doc));
    assert_eq!(here, there);
    assert!(!children(&here, root).contains(&x), "the taken-out child does not come back by the move");
    assert!(!here.containers.contains_key(&x), "nor do its cells, through any container");
}

#[test]
fn two_machines_that_take_the_same_operations_in_other_orders_hold_one_document() {
    let tree = DocumentLayout::Tree;
    let (mut a, mut b, doc, v, [s1, s2, s3]) = three_slides(tree);
    let root = ContainerId::root(doc.entity);
    let [x, y, z] = [s1, s2, s3].map(ContainerId::made_by);
    // Apart: A puts y under x and edits z; B puts x under y (a ring if both were taken as made) and takes z out.
    let (_, on_a) = change(&mut a, 30, tree, doc, &v, vec![LayoutChange::Move { child: y, at: ChildPlace { parent: x, after: None } }, set(z, "note", value("a"))]);
    let (_, on_b) = change(&mut b, 31, tree, doc, &v, vec![LayoutChange::Move { child: x, at: ChildPlace { parent: y, after: None } }, LayoutChange::Remove { child: z }]);
    for batch in carried(&[&on_b]) {
        a.apply(&human(60), batch);
    }
    for batch in carried(&[&on_a]) {
        b.apply(&human(60), batch);
    }
    // Two more copies take every layout row A holds, one row at a time, in two orders.
    let (mut c, mut d, _) = two_machines("deck");
    let table = core_memory::shapes::TABLE_DOCUMENT;
    let rows: Vec<Batch> = a.view().scan(&table, &doc.entity.0.to_stored()).into_iter()
        .filter(|(k, _)| core_memory::layout_ops::layout_op_of_key(&RowKey::new(table.clone(), k.clone())).is_some())
        .map(|(k, row)| Batch::new().put(Draft { key: RowKey::new(table.clone(), k), kind: row.kind, place: row.place, body: row.body, readers: None }))
        .collect();
    assert_eq!(rows.len(), 7, "three slides, two changes on each machine");
    for row in rows.iter() {
        c.apply(&human(50), row.clone());
    }
    for row in rows.iter().rev() {
        d.apply(&human(50), row.clone());
    }
    let reads = [layout_of(&c, tree, doc), layout_of(&d, tree, doc)];
    assert_eq!(reads[0], reads[1], "one document, whatever the order the rows came in");
    let (here, there) = (layout_of(&a, tree, doc), layout_of(&b, tree, doc));
    assert_eq!(here, there, "A and B too");
    assert_eq!(here.containers, reads[0].containers, "and the same as the copies");
    let top = children(&here, root);
    assert_eq!(top.len(), 1, "one of x and y stands under the root, the other under it: no ring");
    let under = children(&here, top[0]);
    assert_eq!(under.len(), 1);
    assert!(top[0] == x && under[0] == y || top[0] == y && under[0] == x);
    assert_eq!(here.skipped.len(), 1, "the move that would close a ring is left out and named");
    assert!(!here.containers.contains_key(&z), "the taken-out node stays out, edited apart or not");
}

#[test]
fn an_erased_layout_operation_is_never_read_again_through_an_old_version() {
    let mut v = Vault::new();
    let doc = super::text_ops::a_page(&mut v, "act-1/book", "book");
    let map = DocumentLayout::Map;
    let root = ContainerId::root(doc.entity);
    let (v1, _) = change(&mut v, 20, map, doc, &Version::default(), vec![set(root, "A1", value("the secret word"))]);
    let (v2, _) = change(&mut v, 21, map, doc, &v1, vec![set(root, "A1", value("public"))]);
    let key = layout_op_key(doc.entity, v1.heads[0]);
    let (_, begun) = erase_begin(&v.view(), &human(30), &key).expect("the erase begins");
    v.apply(&human(30), begun);
    let old = read_layout(&v.view(), &kind(map), doc, Some(&v1), None).expect_err("a version that holds the erased operation");
    assert_eq!(old.word, NOT_SHOWN, "missing, never read without it");
    assert_eq!(read_layout(&v.view(), &kind(map), doc, Some(&v2), None).expect_err("a later version caused by it").word, NOT_SHOWN);
    let head = layout_of(&v, map, doc);
    assert!(!format!("{head:?}").contains("secret"), "the erased word is in no container of the head");
    assert_eq!(head.waiting, v2.heads, "the operation made on the erased one waits, and is named");
}

#[test]
fn the_erase_of_the_entity_takes_its_layout_rows() {
    let mut v = Vault::new();
    let doc = super::text_ops::a_page(&mut v, "act-1/book", "book");
    let root = ContainerId::root(doc.entity);
    let (v1, _) = change(&mut v, 20, DocumentLayout::Map, doc, &Version::default(), vec![set(root, "A1", value("the secret word"))]);
    let (_, begun) = erase_begin(&v.view(), &human(30), &entity_key(doc.entity)).expect("the erase begins");
    v.apply(&human(30), begun);
    let key = layout_op_key(doc.entity, v1.heads[0]);
    let row = v.view().get(&key);
    assert!(row.is_none_or(|row| row.body.is_empty()), "the layout row is taken with its entity");
    assert!(read_layout(&v.view(), &kind(DocumentLayout::Map), doc, Some(&v1), None).is_err(), "and no old version reads");
}

/// Through a reader's door: a layout operation whose words came from a record above the reader's band withholds the
/// whole document from that reader, its layout and its text; a reader of that band reads both.
#[test]
fn a_layout_row_the_reader_is_not_given_withholds_the_document_whole() {
    use core_memory::narrowed::{ReaderScope, ScopedMemory};
    use core_rows::memory::MemoryCalls;
    use core_rows::scope::{Moment, Sight, Window, level};
    let mut v = Vault::new();
    let doc = super::text_ops::a_page(&mut v, "act-1/book", "book");
    let root = ContainerId::root(doc.entity);
    let restricted = NewRecord { place: super::body_moves::whole(), text: "seen at dusk".into(), fields: BTreeMap::new(), source: Source::UserStated, level: level::RESTRICTED, written_from: vec![], origin: b"act-2/1".to_vec() };
    let (source, batch) = put_record(&v.view(), &super::body_moves::record_kind(), &human(20), restricted).expect("the record");
    v.apply(&human(20), batch);
    let (_, batch) = edit_layout(&v.view(), &kind(DocumentLayout::Map), &human(30), doc, &Version::default(), vec![set(root, "A1", value("at dusk"))], Source::UserStated, &[record_key(source)]).expect("the layout edit");
    v.apply(&human(30), batch);
    let door = |floor: u8| ScopedMemory::for_reader(ReaderScope::sealed(core_rows::scope::ScopeValue { reader: super::body_moves::id("reader"), at: Moment(1000), sights: vec![Sight { place: super::body_moves::whole(), window: Window::ALWAYS, floor }] }));
    let low = door(level::SENSITIVE).read_layout(&v.view(), &kind(DocumentLayout::Map), doc, None, None).expect_err("withheld");
    assert_eq!(low.word, NOT_SHOWN);
    assert_eq!(door(level::SENSITIVE).read_at(&v.view(), doc, None), None, "and its text with it, never a part of it");
    let high = door(level::RESTRICTED).read_layout(&v.view(), &kind(DocumentLayout::Map), doc, None, None).expect("a reader of the band reads it");
    assert_eq!(cells(&high, root).get("A1"), value("at dusk").as_ref());
}
