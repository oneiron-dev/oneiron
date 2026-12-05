//! Need G48, the second reading of the layout (four MED lines, one root): a layout operation's row is a row of its
//! entity's document by its key, and it is one by its BODY too, wherever a document row is recognised so
//! (`keys::entity_of_document_row`): the scoped read of one row, its level, the index entry of its entity, and the
//! entry owed when a sealed row goes.

use super::body_moves::{Vault, everyone, human, id, page, page_kind, record, record_kind, whole};
use super::text_ops::{read, replace};
use super::erased_with::register;
use core_memory::layout_ops::{KIND_LAYOUT_OP, LayoutOpRow, edit_layout, layout_op_key, layout_op_of_key, read_layout};
use core_memory::narrowed::ScopedMemory;
use core_memory::*;
use core_rows::document::{DocumentId, Version};
use core_rows::layout::{CellValue, ContainerId, DocumentLayout, LayoutChange, LayoutOp};
use core_rows::memory::{MemoryCalls, Query};
use core_rows::scope::{Moment, ReaderScope, Window, level};
use core_rows::store::{Batch, KindDecl, RowKey, View, Want};
use core_scope::{ScopeValue, Sight};

fn map_kind() -> KindDecl {
    page_kind().laid_out_as(DocumentLayout::Map)
}

/// A reader who joined at moment 15: given what was written from then on, and nothing before.
fn late() -> ScopeValue {
    ScopeValue { reader: id("late"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window { from: Some(Moment(15)), until: None }, floor: level::RESTRICTED }] }
}

/// A page at `entity_level` put at moment 20 whose text reads "the heron stands", then one layout operation on it at
/// moment 30 written from `source`. Answers the document, the operation's key, and the batch that wrote it.
fn page_with_a_layout_op(v: &mut Vault, entity_level: u8, source: &RowKey) -> (DocumentId, RowKey, Batch) {
    let new = NewEntity { level: entity_level, ..page("act-2/sheet", Some("the heron stands"), vec![]) };
    let (entity, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &map_kind(), &human(20), new).expect("the page");
    v.apply(&human(20), batch);
    let doc = DocumentId::head(entity);
    let set = LayoutChange::Set { map: ContainerId::root(entity), name: "A1".into(), value: Some(CellValue::Value("12".into())) };
    let (_, batch) = edit_layout(&v.view(), &map_kind(), &human(30), doc, &Version::default(), vec![set], Source::UserStated, std::slice::from_ref(source)).expect("the layout edit");
    v.apply(&human(30), batch.clone());
    let key = batch.wants.iter().find_map(|want| match want {
        Want::Put(d) if layout_op_of_key(&d.key).is_some() => Some(d.key.clone()),
        _ => None,
    });
    (doc, key.expect("the layout operation's row"), batch)
}

fn found(v: &Vault, scope: &ScopeValue, word: &str) -> Vec<RowKey> {
    plain_search(&v.view(), scope, &Query { words: Some(word.into()), limit: 5, ..Query::default() }).into_iter().map(|f| f.hit.row).collect()
}

/// MED 1 (layout_ops.rs, `edit_layout`): a reader not given the sources of a layout operation is not given the
/// document (`read_layout`), and finds the entity by none of its text's words either, here and on a machine the
/// operation's rows ARRIVE at. A reader given them still finds it.
#[test]
fn a_reader_not_given_a_layout_operations_sources_finds_its_entity_by_no_word() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a sighting", "act-1/1");
    let (doc, key, batch) = page_with_a_layout_op(&mut v, 0, &source);
    assert!(found(&v, &late(), "heron").is_empty(), "a reader not given the layout operation's source finds the entity by no word");
    assert_eq!(found(&v, &everyone(), "heron"), [entity_key(doc.entity)], "a reader given it still finds the entity");

    // The same rows arriving at a second machine that holds the page and the source.
    let mut b = Vault::new();
    record(&mut b, 10, "a sighting", "act-1/1");
    let new = page("act-2/sheet", Some("the heron stands"), vec![]);
    let (_, put) = put_entity_with_document(&b.view(), &|_: &RowKey| true, &map_kind(), &human(20), new).expect("the page there");
    b.apply(&human(20), put);
    assert_eq!(found(&b, &late(), "heron"), [entity_key(doc.entity)], "before the operation arrives, the late reader finds the page there");
    let carried = batch.wants.iter().fold(Batch::new(), |b, want| match want {
        Want::Put(d) if !d.key.table.is_under(&index::INDEX_PREFIX) => b.put(d.clone()),
        _ => b,
    });
    b.apply(&human(30), carried);
    let kinds = register(kinds().into_iter().chain([map_kind()]).collect());
    let built = index_arrived_many(&b.view(), std::slice::from_ref(&key), &kinds);
    b.apply(&human(31), built);
    assert!(found(&b, &late(), "heron").is_empty(), "where the operation arrives, its entity's entry is built again with it as a source");
    assert_eq!(found(&b, &everyone(), "heron"), [entity_key(doc.entity)]);
}

/// MED 2 (read.rs, `edit_shown`): a layout operation's row is shown to a reader given its entity and its sources, so a
/// body's put of the entity WITH a text is not refused once the document holds one, and a `written_from` naming the
/// layout row is taken where it is shown. The door's two refusals of a layout write (the LOW line on the door): a
/// reader not given the document (`memory.not_shown`), and a source the reader is not shown (`memory.source_not_shown`).
#[test]
fn a_body_puts_an_entity_with_a_text_and_names_a_layout_row_as_a_source_once_the_document_holds_one() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a sighting", "act-1/1");
    let (doc, key, _) = page_with_a_layout_op(&mut v, 0, &source);
    let door = ScopedMemory::for_reader(ReaderScope::sealed(everyone()));
    let again = page("act-2/sheet", Some("the heron flies"), vec![]);
    let (entity, batch) = door.put_entity(&v.view(), &map_kind(), &human(40), again).expect("a body's put with a text, past a layout operation");
    assert_eq!(entity, doc.entity);
    v.apply(&human(40), batch);
    assert_eq!(document_text(&v.view(), entity), "the heron flies");

    let r = read(&v, doc, None);
    let (_, batch) = door.edit(&v.view(), &map_kind(), &human(50), doc, &r.version, vec![replace(&r, 0, 3, "a")], Source::UserStated, std::slice::from_ref(&key)).expect("a source that is a layout row, shown");
    v.apply(&human(50), batch);
    assert_eq!(document_text(&v.view(), entity), "a heron flies");

    // A second page the late reader is given (written at 20), and the late door's writes.
    let (other, put) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &map_kind(), &human(20), page("act-2/other", Some("a wren"), vec![])).expect("a second page");
    v.apply(&human(20), put);
    let (other, late_door, view) = (DocumentId::head(other), ScopedMemory::for_reader(ReaderScope::sealed(late())), v.view());
    let cell = |doc: DocumentId| vec![LayoutChange::Set { map: ContainerId::root(doc.entity), name: "B1".into(), value: None }];
    let r = read(&v, other, None);
    let (w, source_not_shown) = (super::body_moves::word, words::SOURCE_NOT_SHOWN);
    assert_eq!(w(late_door.edit(&view, &map_kind(), &human(60), other, &r.version, vec![replace(&r, 0, 1, "the")], Source::UserStated, std::slice::from_ref(&key))), source_not_shown, "a text edit naming a layout row the reader is not shown");
    assert_eq!(w(late_door.edit_layout(&view, &map_kind(), &human(60), other, &Version::default(), cell(other), Source::UserStated, std::slice::from_ref(&key))), source_not_shown, "a layout edit naming a row the reader is not shown");
    assert_eq!(w(late_door.edit_layout(&view, &map_kind(), &human(60), doc, &Version::default(), cell(doc), Source::UserStated, &[])), words::NOT_SHOWN, "a layout edit of a document the reader is not given whole");
    late_door.edit_layout(&view, &map_kind(), &human(60), other, &Version::default(), cell(other), Source::UserStated, &[]).expect("the same reader writes the layout of a document it is given, from nothing it is not shown");
}

/// MED 3 (shapes.rs, `level_of`): a layout operation's row has its entity's level. Of a row of an entity at
/// RESTRICTED, a reader below that band is answered no counts of its sources, and the level a receipt records is
/// the entity's.
#[test]
fn a_layout_row_of_a_restricted_entity_is_judged_at_the_entitys_level() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a sighting", "act-1/1");
    let (_, key, _) = page_with_a_layout_op(&mut v, level::RESTRICTED, &source);
    let view = v.view();
    let row = view.get(&key).expect("the layout row");
    assert_eq!(shapes::level_of(&view, &key, &row), Some(level::RESTRICTED), "the layout row has its entity's level");
    let below = ScopeValue { sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor: level::SENSITIVE }], ..everyone() };
    assert!(sources_seen(SideRows(&view), &|_| true, [&below], &key).is_none(), "a reader below the entity's band is answered no counts");
    let seen = sources_seen(SideRows(&view), &|_| true, [&everyone()], &key).expect("a reader at the band is answered");
    assert_eq!(seen.shown, 1, "and counts its one source shown");
}

/// MED 4 (indexing.rs, `reindex_entities_losing_edits`): the seal of a layout row (its source redacted) takes its
/// entity's entry out; when that sealed row goes, by the erase of its source or a delete by its key, the commit owes
/// the entity's entry, and the tick builds it: the entity is found again.
#[test]
fn an_entity_whose_sealed_layout_row_goes_is_owed_its_index_entry_and_is_found_again() {
    let kinds = register(kinds().into_iter().chain([map_kind()]).collect());
    for by_erase in [true, false] {
        let mut v = Vault::new();
        let source = record(&mut v, 10, "a sighting", "act-1/1");
        let (doc, key, _) = page_with_a_layout_op(&mut v, 0, &source);
        let redacted = redact(&v.view(), &record_kind(), &human(40), &source, "taken back".into()).expect("the source is redacted");
        v.apply(&human(40), redacted);
        assert!(presence(&v.view(), &key) == Some(PresenceState::Sealed) && found(&v, &everyone(), "heron").is_empty(), "the layout row is sealed and its entity is out of the index");

        let gone = if by_erase { erase_taken_with(&v.view(), &kinds, &human(50), &source).expect("the erase").1 } else { delete_with(&v.view(), &kinds, &human(50), &key, DeleteCause::Asked).expect("the delete").1 };
        let owed = Want::Owe { work: index::WORK_INDEX_OWED, key: index::encode_row_key(&entity_key(doc.entity)) };
        assert!(gone.wants.contains(&owed), "the commit that takes the sealed layout row owes its entity's entry (by an erase: {by_erase})");
        v.apply(&human(50), gone);
        let built = index_arrived(&v.view(), &entity_key(doc.entity), &kinds);
        v.apply(&human(51), built);
        assert_eq!(found(&v, &everyone(), "heron"), [entity_key(doc.entity)], "the entity is found again (by an erase: {by_erase})");
    }
}

/// The LOW line on `layout_ops`: a row under a layout key whose id is NOT the hash of its content is no operation and is
/// left out, as the module says, even where it names another layout: it refuses no reader the document.
#[test]
fn a_row_whose_id_is_not_its_hash_is_no_operation_whatever_layout_it_names() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a sighting", "act-1/1");
    let (doc, key, _) = page_with_a_layout_op(&mut v, 0, &source);
    let place = v.view().get(&key).expect("the layout row").place;
    let change = LayoutChange::Set { map: ContainerId::root(doc.entity), name: "A1".into(), value: None };
    let forged = LayoutOpRow { op: LayoutOp { document: doc, layout: DocumentLayout::Tree, cause: Version::default(), change }, writer: human(40).writer, source: Source::UserStated, at: Moment(40) };
    let at = layout_op_key(doc.entity, core_rows::document::OpId::of(&[b"not the hash of the row"]));
    v.apply(&human(40), Batch::new().put(stored::draft(at, KIND_LAYOUT_OP, place, &forged)));
    let read = read_layout(&v.view(), &map_kind(), doc, None, None).expect("the map reads without the row that is no operation");
    assert_eq!(read.containers[&ContainerId::root(doc.entity)].cells.get("A1"), Some(&CellValue::Value("12".into())));
}
