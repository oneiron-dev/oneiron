//! A plain source whose own source was written again in place (PIECE 3 of c-memory-8's order; needs
//! CRIT-DERIVED-SOURCE, SKILL-N1, BCACHE-N6): a row derived from a derived row is made after the root is edited,
//! as the reader is shown the root now; a root deleted refuses it still.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, whole};
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::{MemoryCalls, NewEntity};
use core_rows::scope::{Moment, ReaderScope, Window, level};
use core_rows::store::{Batch, Draft, RowKey};
use core_scope::{ScopeValue, Sight};

fn note(document: &str) -> NewEntity {
    page("act-1/note", Some(document), vec![])
}
fn put_note(v: &mut Vault, at: u64, document: &str) -> RowKey {
    let (eid, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(at), note(document)).expect("the note is put");
    v.apply(&human(at), batch);
    entity_key(eid)
}
fn card(name: &str) -> RowKey {
    RowKey::new(card_kind().table, name.as_bytes())
}
fn draft(key: &RowKey) -> Draft {
    Draft::of(key.clone(), card_kind().name, whole(), &"a card".to_string())
}
fn reader() -> ScopeValue {
    ScopeValue { reader: id("a second reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor: level::RESTRICTED }] }
}

/// The promise "a row derived from a derived row is made as long as its reader is shown every source as it stands":
/// derive a card from the note, derive a second card from the first, edit the note in place; a second reader then
/// derives from the first card through the door. When the note is deleted, the same put refuses.
#[test]
fn a_row_derived_from_a_derived_row_is_made_after_its_root_was_edited_and_not_after_it_was_deleted() {
    let mut v = Vault::new();
    let root = put_note(&mut v, 10, "the heron stands");
    let first = card("first");
    let batch = put_table_row(&v.view(), SideRows(&v.view()), &|_: &RowKey| true, &card_kind(), &human(20), draft(&first), &[root.clone()]).expect("the first card");
    v.apply(&human(20), batch);
    let vault = v.view();
    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(reader()), SideRows(&vault), Name::new("test"));
    let batch = door.put_table_row_in_batch(&vault, &card_kind(), &human(21), draft(&card("second")), &[first.clone()], &Batch::new()).expect("the second card");
    v.apply(&human(21), batch);

    put_note(&mut v, 30, "the heron flew");
    let vault = v.view();
    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(reader()), SideRows(&vault), Name::new("test"));
    let made = door.put_table_row_in_batch(&vault, &card_kind(), &human(40), draft(&card("third")), &[first.clone()], &Batch::new());
    assert_eq!(made.err(), None, "the root edited in place is shown as it stands");

    let batch = delete(&v.view(), &human(50), &root, DeleteCause::Asked).expect("the delete");
    v.apply(&human(50), batch);
    let vault = v.view();
    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(reader()), SideRows(&vault), Name::new("test"));
    let word = |r: Result<Batch, core_base::register::Refusal>| r.err().map(|refused| refused.word);
    assert_eq!(word(door.put_table_row_in_batch(&vault, &card_kind(), &human(60), draft(&card("fourth")), &[first.clone()], &Batch::new())), Some(w::SOURCE_NOT_SHOWN), "a deleted root still refuses");
}
