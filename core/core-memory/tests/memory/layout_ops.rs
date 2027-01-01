use super::fixture::{Vault, human, page_kind, register};
use super::text_ops::{a_page, op_rows_of, read, two_machines};
use core_base::register::{Name, Refusal};
use core_memory::layout_ops::{KIND_LAYOUT_OP, edit_layout, layout_op_key, read_layout};
use core_memory::words::{LAYOUT_MISMATCH, LAYOUT_NOT_DECLARED, NOT_SHOWN};
use core_memory::*;
use core_rows::document::{CharSpan, DocumentId, DocumentRead, OpId, TextCursor, Version};
use core_rows::layout::{
    CellValue, ChildPlace, ContainerId, DocumentLayout, LayoutChange, LayoutRead,
};
use core_rows::store::{Batch, Draft, KindDecl, Shape, View};

#[derive(Clone, Copy)]
pub(super) struct Line {
    pub doc: DocumentId,
    pub layout: DocumentLayout,
}

impl Line {
    pub fn page(v: &mut Vault, layout: DocumentLayout, text: &str) -> Self {
        Self {
            doc: a_page(v, "act-1/page", text),
            layout,
        }
    }

    pub fn copies(layout: DocumentLayout, text: &str) -> (Vault, Vault, Self) {
        let (a, b, doc) = two_machines(text);
        (a, b, Self { doc, layout })
    }

    pub fn kind(self) -> KindDecl {
        page_kind().laid_out_as(self.layout)
    }

    pub fn root(self) -> ContainerId {
        ContainerId::root(self.doc.entity)
    }

    pub fn at(self, v: &Vault, version: Option<&Version>) -> Result<LayoutRead, Refusal> {
        read_layout(&v.view(), &self.kind(), self.doc, version, None)
    }

    pub fn now(self, v: &Vault) -> LayoutRead {
        self.at(v, None).unwrap()
    }

    pub fn change(
        self,
        v: &mut Vault,
        moment: u64,
        base: &Version,
        changes: Vec<LayoutChange>,
    ) -> (Version, Batch) {
        let cx = human(moment);
        let made = edit_layout(
            &v.view(),
            &self.kind(),
            &cx,
            self.doc,
            base,
            changes,
            Source::UserStated,
            &[],
        );
        let (version, batch) = made.unwrap();
        v.apply(&cx, batch.clone());
        (version, batch)
    }

    pub fn exchange(
        self,
        a: &mut Vault,
        b: &mut Vault,
        at: u64,
        ours: Batch,
        theirs: Batch,
    ) -> LayoutRead {
        a.apply(&human(at), op_rows_of(&theirs));
        b.apply(&human(at), op_rows_of(&ours));
        let here = self.now(a);
        assert_eq!(here, self.now(b));
        here
    }
}

pub(super) fn set(map: ContainerId, name: &str, value: Option<CellValue>) -> LayoutChange {
    LayoutChange::Set {
        map,
        name: name.into(),
        value,
    }
}

pub(super) fn child(parent: ContainerId, after: Option<OpId>) -> LayoutChange {
    LayoutChange::Insert {
        at: ChildPlace { parent, after },
    }
}

fn value(s: &str) -> Option<CellValue> {
    Some(CellValue::Value(s.into()))
}

fn bold(r: &DocumentRead, from: usize, to: usize, on: bool) -> LayoutChange {
    let mut chars: Vec<CharSpan> = Vec::new();
    for p in &r.places[from..to] {
        match chars.last_mut() {
            Some(s) if s.op == p.op && s.to == p.index => s.to += 1,
            _ => chars.push(CharSpan {
                op: p.op,
                from: p.index,
                to: p.index + 1,
            }),
        }
    }
    LayoutChange::Mark {
        chars,
        mark: Name::new("text.bold"),
        value: on.then(|| "yes".into()),
    }
}

fn marked_words(layout: &LayoutRead) -> Vec<String> {
    let text = layout.text.as_ref().unwrap();
    let offset = |ch| text.offset(&TextCursor { after: Some(ch) }).unwrap();
    layout
        .marks
        .iter()
        .map(|run| {
            let first = offset(run.from) - 1;
            text.text
                .chars()
                .skip(first)
                .take(offset(run.to) - first)
                .collect()
        })
        .collect()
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
    use super::text_ops::{edit, empty_the_operation, replace};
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
    let marked_text = Line {
        doc,
        layout: DocumentLayout::MarkedText,
    };
    marked_text.change(&mut v, 60, &Version::default(), vec![marked]);
    compare(&v);
    empty_the_operation(&mut v, doc, &last);
    compare(&v);
}

#[test]
fn marks_follow_their_characters_across_copies() {
    let (mut a, mut b, line) =
        Line::copies(DocumentLayout::MarkedText, "the heron stands at the pond");
    let text = read(&a, line.doc, None);
    let empty = Version::default();
    let (_, ours) = line.change(&mut a, 20, &empty, vec![bold(&text, 4, 9, true)]);
    let (_, theirs) = line.change(&mut b, 21, &empty, vec![bold(&text, 24, 28, true)]);
    assert_eq!(marked_words(&line.now(&a)), ["heron"]);
    let both = line.exchange(&mut a, &mut b, 30, ours, theirs);
    assert_eq!(marked_words(&both), ["heron", "pond"]);
    line.change(&mut a, 40, &both.version, vec![bold(&text, 4, 6, false)]);
    assert_eq!(marked_words(&line.now(&a)), ["ron", "pond"]);
}

#[test]
fn resetting_a_map_discards_its_cells() {
    let mut v = Vault::new();
    let map = Line::page(&mut v, DocumentLayout::Map, "book");
    let sheet = ContainerId::named(map.root(), "sheet");
    let put_sheet = || set(map.root(), "sheet", Some(CellValue::Map));
    let first = vec![put_sheet(), set(sheet, "A1", value("secret"))];
    let (v1, _) = map.change(&mut v, 20, &Version::default(), first);
    assert_eq!(
        map.now(&v).containers[&sheet].cells.get("A1"),
        value("secret").as_ref()
    );
    let reset = vec![set(map.root(), "sheet", value("flat")), put_sheet()];
    let (v2, _) = map.change(&mut v, 21, &v1, reset);
    let now = map.now(&v);
    assert_eq!(now.version, v2);
    assert!(
        now.containers
            .get(&sheet)
            .is_none_or(|s| s.cells.is_empty())
    );
}

#[test]
fn unknown_or_mismatched_layouts_fail_closed() {
    use DocumentLayout::*;
    let mut v = Vault::new();
    let map = Line::page(&mut v, Map, "book");
    let root = map.root();
    let empty = Version::default();
    map.change(&mut v, 20, &empty, vec![set(root, "A1", value("1"))]);
    for layout in [MarkedText, MovableList, Tree] {
        let line = Line { layout, ..map };
        assert_eq!(line.at(&v, None).unwrap_err().word, LAYOUT_MISMATCH);
    }
    let no_text = KindDecl {
        shape: Shape::Entity { document: None },
        ..map.kind()
    };
    for kind in [page_kind(), no_text] {
        let refused = read_layout(&v.view(), &kind, map.doc, None, None);
        assert_eq!(refused.unwrap_err().word, LAYOUT_NOT_DECLARED);
    }
    let wrong = vec![LayoutChange::Remove { child: root }];
    let view = v.view();
    let invalid = edit_layout(
        &view,
        &map.kind(),
        &human(30),
        map.doc,
        &empty,
        wrong,
        Source::UserStated,
        &[],
    );
    assert_eq!(invalid.unwrap_err().word, LAYOUT_MISMATCH);
    let entity = map.doc.entity;
    let place = view.get(&entity_key(entity)).unwrap().place;
    let future = layout_op_key(entity, OpId::of(&[b"from a later build"]));
    let row = Draft::new(future, KIND_LAYOUT_OP, place, vec![0, 9, 9, 9]);
    v.apply(&human(40), Batch::new().put(row));
    assert_eq!(map.at(&v, None).unwrap_err().word, LAYOUT_MISMATCH);
}

#[test]
fn removal_beats_a_concurrent_list_move_and_cell_edit() {
    let (mut a, mut b, list) = Line::copies(DocumentLayout::MovableList, "deck");
    let root = list.root();
    let mut version = Version::default();
    let [first, _, last] = [20, 21, 22].map(|moment| {
        let changes = vec![child(root, version.pin())];
        let (next, rows) = list.change(&mut a, moment, &version, changes);
        b.apply(&human(23), op_rows_of(&rows));
        version = next;
        version.pin().unwrap()
    });
    let x = ContainerId::made_by(first);
    let at = ChildPlace {
        parent: root,
        after: Some(last),
    };
    let edit = vec![
        LayoutChange::Move { child: x, at },
        set(x, "title", value("moved and kept")),
    ];
    let (_, moved) = list.change(&mut a, 30, &version, edit);
    let delete = vec![LayoutChange::Remove { child: x }];
    let (_, removed) = list.change(&mut b, 31, &version, delete);
    let met = list.exchange(&mut a, &mut b, 40, moved, removed);
    assert!(!met.containers[&root].children.contains(&x));
    assert!(!met.containers.contains_key(&x));
}

#[test]
fn an_erased_operation_hides_every_version_that_depends_on_it() {
    let mut v = Vault::new();
    let map = Line::page(&mut v, DocumentLayout::Map, "book");
    let put = |s| vec![set(map.root(), "A1", value(s))];
    let (first, _) = map.change(&mut v, 20, &Version::default(), put("the secret word"));
    let (next, _) = map.change(&mut v, 21, &first, put("public"));
    let key = layout_op_key(map.doc.entity, first.pin().unwrap());
    let (_, begun) = erase_begin(&v.view(), &human(30), &key).unwrap();
    v.apply(&human(30), begun);
    for version in [&first, &next] {
        assert_eq!(map.at(&v, Some(version)).unwrap_err().word, NOT_SHOWN);
    }
    let head = map.now(&v);
    assert!(!format!("{head:?}").contains("secret"));
    assert_eq!(head.waiting, next.heads);
}

#[test]
fn stored_head_follows_the_document_and_the_order_across_arrivals_and_reopening() {
    use super::fixture::whole;
    use super::text_ops::{edit, replace};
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
    let marked_text = Line {
        doc,
        layout: DocumentLayout::MarkedText,
    };
    marked_text.change(&mut a, 40, &Version::default(), vec![marked]);
    compare(&a, true);

    let kinds = register(vec![page_kind()]);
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
    use super::fixture::{page, whole};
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
        b.apply(
            &human(11),
            index_arrived(&b.view(), &entity_key(id), &kinds),
        );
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
