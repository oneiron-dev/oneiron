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
use core_rows::store::{Batch, Draft, KindDecl, View};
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

// Observe only the calling thread, and only allocations made after the Store handed
// the document rows to the reader. The store's own copy of each row is not decoding.
thread_local! {
    static LARGEST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct Measuring;

// SAFETY: pass the pointer and layout unchanged to System. The counter is a const TLS
// cell with no destructor and makes no allocations of its own.
#[allow(unsafe_code)]
unsafe impl std::alloc::GlobalAlloc for Measuring {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        LARGEST.with(|largest| largest.set(largest.get().max(layout.size())));
        unsafe { std::alloc::System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Measuring = Measuring;

#[test]
fn head_edited_matches_the_full_document_without_allocating_its_text() {
    use super::text_ops::{a_page, edit, empty_the_operation, replace};
    use core_memory::shapes::TABLE_DOCUMENT;
    use core_memory::text_ops::{head_edited, head_edited_scanned};

    let mut v = Vault::new();
    let large = "pond ".repeat(8_000);
    let doc = a_page(&mut v, "page", &large);
    let compare = |v: &Vault| {
        let view = v.view();
        let full = read(v, doc, None);
        let expected = (
            Some(full.version),
            core_memory::moves::document_edited(&view, doc.entity),
        );
        assert_eq!(head_edited(&view, doc.entity), expected);
        let rows = view.scan(&TABLE_DOCUMENT, &doc.entity.0.to_stored());
        LARGEST.set(0);
        let result = head_edited_scanned(&view, doc.entity, Some(rows));
        let largest = LARGEST.get();
        assert_eq!(result, expected);
        assert!(
            largest < large.len(),
            "allocated {largest} bytes for a head"
        );
    };
    compare(&v); // the birth edit is stored in the legacy form
    let base = read(&v, doc, None);
    let replacement = replace(&base, 1, large.len(), &large);
    let (at, _) = edit(&mut v, 20, doc, &base.version, vec![replacement]);
    let (fork, batch) = fork_document(&v.view(), &page_kind(), &human(30), doc, &at).unwrap();
    v.apply(&human(30), batch);
    let forked = read(&v, fork, None);
    edit(
        &mut v,
        40,
        fork,
        &forked.version,
        vec![replace(&forked, 0, 1, "branch")],
    );
    let text = read(&v, doc, None);
    let (last, _) = edit(&mut v, 50, doc, &at, vec![replace(&text, 1, 2, "short")]);
    compare(&v);
    let marked = bold(&read(&v, doc, None), 0, 1, true);
    change(
        &mut v,
        60,
        DocumentLayout::MarkedText,
        doc,
        &Version::default(),
        vec![marked],
    );
    compare(&v);
    empty_the_operation(&mut v, doc, &last);
    compare(&v);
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
fn stored_head_follows_the_document_and_the_order_across_arrivals_and_reopening() {
    use super::body_moves::whole;
    use super::text_ops::{edit, replace};
    use core_base::register::RegisterBuilder;
    use core_memory::index::{
        DocumentHeadSummary, TABLE_ORDER_ROW, doc_head_key, order_built_key, order_owed,
    };
    use core_memory::shapes::TABLE_DOCUMENT;
    use core_memory::text_ops::{head_edited_scanned, op_key};

    let (mut a, mut b, doc) = two_machines("pond");
    let entity = doc.entity;
    let key = entity_key(entity);
    let head = doc_head_key(entity);
    let compare = |v: &Vault, plain| {
        let snap = v.view();
        let saved = snap
            .get(&head)
            .unwrap()
            .read::<DocumentHeadSummary>()
            .unwrap();
        let rows = snap.scan(&TABLE_DOCUMENT, &entity.0.to_stored());
        assert_eq!(saved.of.row, key);
        assert_eq!(saved.uniform_plain, plain);
        assert_eq!(saved.doc_row_count as usize, rows.len());
        let moments = rows.iter().map(|(_, row)| row.stamp.when);
        assert_eq!(Some(saved.min_when), moments.clone().min());
        assert_eq!(Some(saved.max_when), moments.max());
        assert_eq!(
            (saved.version, saved.edited),
            head_edited_scanned(&snap, entity, Some(rows)),
        );
    };
    compare(&a, true);
    let base = read(&a, doc, None);
    let changes = vec![replace(&base, 0, 1, "b"), replace(&base, 3, 4, "e")];
    let (at, edits) = edit(&mut a, 20, doc, &base.version, changes);
    compare(&a, true);
    let (_, fork) = fork_document(&a.view(), &page_kind(), &human(30), doc, &at).unwrap();
    a.apply(&human(30), fork.clone());
    compare(&a, true);
    let marked = bold(&read(&a, doc, None), 0, 1, true);
    change(
        &mut a,
        40,
        DocumentLayout::MarkedText,
        doc,
        &Version::default(),
        vec![marked],
    );
    compare(&a, true);

    let mut kinds = RegisterBuilder::new("kinds");
    let page = page_kind();
    kinds
        .declare(&page.name, page.name.clone(), page.clone())
        .unwrap();
    let kinds = kinds.close();
    b.apply(&human(20), op_rows_of(&edits));
    let op = op_key(entity, at.heads[0]);
    b.apply(&human(21), index_arrived(&b.view(), &op, &kinds));
    compare(&b, true);
    b.apply(&human(30), op_rows_of(&fork));
    let arrived: Vec<_> = document_rows(&b.view(), entity)
        .into_iter()
        .map(|r| r.0)
        .collect();
    b.apply(&human(31), index_arrived_many(&b.view(), &arrived, &kinds));
    compare(&b, true);

    a.apply(&human(50), archive(&a.view(), &human(50), &key).unwrap());
    assert!(a.view().get(&head).is_none());
    a.apply(&human(60), restore(&a.view(), &key).unwrap());
    compare(&a, true);
    let old = stored::draft(order_built_key(), TABLE_ORDER_ROW, whole(), &3u8);
    a.apply(&human(61), Batch::new().delete(head.clone()).put(old));
    a.apply(&human(62), order_owed(&a.view(), whole().world));
    compare(&a, true);
    assert_eq!(
        a.view().get(&order_built_key()).unwrap().read::<u8>(),
        Some(4)
    );
    assert!(order_owed(&a.view(), whole().world).is_empty());
    let op_kind = core_memory::kinds()
        .into_iter()
        .find(|k| k.name == core_memory::text_ops::KIND_DOCUMENT_OP)
        .unwrap();
    let redacted =
        core_memory::moves::redact(&a.view(), &op_kind, &human(70), &op, "x".into()).unwrap();
    a.apply(&human(70), redacted);
    compare(&a, false);
    let (_, erase) = erase_begin(&a.view(), &human(80), &key).unwrap();
    a.apply(&human(80), erase);
    assert!(a.view().get(&head).is_none());
}

#[test]
fn doc_head_skips_entities_without_document_rows_across_arrival_and_order_owed() {
    use super::body_moves::{page, whole};
    use super::erased_with::register;
    use super::text_ops::{edit, replace};
    use core_memory::index::{DocumentHeadSummary, doc_head_key, order_owed};
    use core_memory::text_ops::op_key;
    use core_rows::store::Want;

    let (mut a, mut b) = (Vault::new(), Vault::new());
    let kinds = register(vec![page_kind()]);
    let mut send = |new| {
        let (id, birth) =
            put_entity_with_document(&a.view(), &|_| true, &page_kind(), &human(10), new).unwrap();
        // Only the entity and its edits travel. B builds its own index.
        let edits = op_rows_of(&birth);
        a.apply(&human(10), birth);
        let (row, body) = read_entity(&a.view(), &id).unwrap();
        b.apply(&human(10), edits.put(entity_draft(id, row.place, &body)));
        b.apply(&human(11), index_arrived(&b.view(), &entity_key(id), &kinds));
        id
    };
    let empty = doc_head_key(send(page("empty", None, vec![])));
    let entity = send(page("notes", Some("pond"), vec![]));
    assert!(a.view().get(&empty).is_none());
    assert!(b.view().get(&empty).is_none());

    let doc = DocumentId::head(entity);
    let head = doc_head_key(entity);
    let saved = |v: &Vault| {
        v.view()
            .get(&head)
            .unwrap()
            .read::<DocumentHeadSummary>()
            .unwrap()
    };
    let base = read(&a, doc, None);
    assert_eq!(saved(&a).version.as_ref(), Some(&base.version));
    assert_eq!(saved(&b), saved(&a));

    let changes = vec![replace(&base, 0, 1, "b")];
    let (version, edits) = edit(&mut a, 20, doc, &base.version, changes);
    let op = op_key(entity, version.heads[0]);
    assert_eq!(saved(&a).version, Some(version));
    b.apply(&human(20), op_rows_of(&edits));
    b.apply(&human(21), index_arrived(&b.view(), &op, &kinds));
    assert_eq!(saved(&b), saved(&a));

    b.apply(&human(30), Batch::new().delete(head.clone()));
    let owed = order_owed(&b.view(), whole().world);
    assert!(
        !owed
            .wants
            .iter()
            .any(|w| matches!(w, Want::Delete(k) if k == &empty))
    );
    b.apply(&human(31), owed);
    assert!(b.view().get(&empty).is_none());
    assert_eq!(saved(&b), saved(&a));

    let removed = document_rows(&b.view(), entity)
        .into_iter()
        .fold(Batch::new(), |batch, (key, _)| batch.delete(key));
    b.apply(&human(40), removed);
    assert!(b.view().get(&head).is_some());
    b.apply(&human(41), index_arrived(&b.view(), &op, &kinds));
    assert!(b.view().get(&head).is_none());
}
