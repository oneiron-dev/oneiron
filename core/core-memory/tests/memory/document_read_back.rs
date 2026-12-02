//! `MemoryCalls::read_document` through Memory's door for one reader: a document is read back whole or not at all.

use super::body_moves::{Vault, human, id, page, page_kind, record_kind, whole};
use core_memory::narrowed::{ScopeSeal, ScopedMemory};
use core_memory::*;
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Moment, ReaderScope, Window, level};
use core_rows::store::RowKey;
use core_scope::{ScopeValue, Sight};
use std::collections::BTreeMap;

fn reader(floor: u8) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }
}

/// The promise of the call: the whole text of an entity the reader is shown; `None` where one edit of the document
/// is not shown (the entity itself still is), where no entity stands, and for a scope Memory did not seal.
#[test]
fn a_door_reads_back_an_entitys_document_whole_or_not_at_all() {
    let mut v = Vault::new();
    let (entity, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(10), page("act-1/note", Some("the heron stands"), vec![])).expect("the note");
    v.apply(&human(10), batch);
    let door = |floor: u8| ScopedMemory::for_reader(ReaderScope::sealed(reader(floor)));
    assert_eq!(door(level::SENSITIVE).read_document(&v.view(), entity).as_deref(), Some("the heron stands"));

    // An edit whose words came from a record above the reader's band.
    let restricted = NewRecord { place: whole(), text: "seen at dusk".into(), fields: BTreeMap::new(), source: Source::UserStated, level: level::RESTRICTED, written_from: vec![], origin: b"act-2/1".to_vec() };
    let (source, batch) = put_record(&v.view(), &record_kind(), &human(20), restricted).expect("the record");
    v.apply(&human(20), batch);
    let change = DocumentChange { offset: 16, remove: 0, insert: " at dusk".into(), source: Source::UserStated, written_from: vec![record_key(source)] };
    let batch = edit_document(&v.view(), &page_kind(), &human(30), entity, change).expect("the edit");
    v.apply(&human(30), batch);

    assert!(door(level::SENSITIVE).read_row(&v.view(), &entity_key(entity)).is_some(), "the entity itself is still shown");
    assert_eq!(door(level::SENSITIVE).read_document(&v.view(), entity), None, "one edit the reader is not shown withholds the document whole, never a part of it");
    assert_eq!(door(level::RESTRICTED).read_document(&v.view(), entity).as_deref(), Some("the heron stands at dusk"));
    assert_eq!(door(level::RESTRICTED).read_document(&v.view(), EntityId::of(&[b"no such entity"])), None);
    let not_sealed_by_memory = ScopedMemory::for_reader(ReaderScope::holding(reader(level::RESTRICTED)));
    assert_eq!(not_sealed_by_memory.read_document(&v.view(), entity), None, "a scope Memory did not seal reads nothing");
}
