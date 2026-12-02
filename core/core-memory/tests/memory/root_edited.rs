//! A plain source whose own source was written again in place (PIECE 3 of c-memory-8's order; needs
//! CRIT-DERIVED-SOURCE, SKILL-N1, BCACHE-N6): a row derived from a derived row is made after the root is edited,
//! as the reader is shown the root now; a root deleted refuses it still.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, whole};
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::{MemoryCalls, NewEntity};
use core_rows::scope::{Moment, Place, ReaderScope, Window, level};
use core_rows::store::{Batch, Draft, RowKey, View};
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

/// MED 15 of the reading of c-memory-9, the door "a stored reading of an older version of a root is handed only to a
/// reader whose window held it": the first card is made from the note at 10; the note is written again at 30. A
/// reader whose window opens at 25 is shown the note now and the first card (judged as the Gate's door judges a row:
/// by its own place and moment), and never the note as it stood at 10. Deriving from the first card would hand it
/// that reading: refused with the one word by the form that judges no reader and by the judged form with that
/// reader; the judged form with a reader whose window held 10 makes the row.
#[test]
fn a_stored_reading_of_a_roots_older_version_is_not_handed_to_a_reader_whose_window_began_later() {
    use core_scope::ScopeValueRules;
    let mut v = Vault::new();
    let root = put_note(&mut v, 10, "the heron stands");
    let first = card("first");
    let batch = put_table_row(&v.view(), SideRows(&v.view()), &|_: &RowKey| true, &card_kind(), &human(26), draft(&first), &[root.clone()]).expect("the first card");
    v.apply(&human(26), batch);
    put_note(&mut v, 30, "the heron flew");
    let vault = v.view();
    let late = ScopeValue { reader: id("a reader who joined at 25"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window { from: Some(Moment(25)), until: None }, floor: level::RESTRICTED }] };
    let shown = |key: &RowKey| vault.get(key).is_some_and(|row| late.admits(&row.place, row.stamp.when, level::UNSTAMPED));
    let own = |kind: &Name| kind.is_under(&Name::new("test"));
    let put = |sees: SeesReading<'_>, name: &str| {
        let made = put_table_row_in_batch_judged(&vault, SideRows(&vault), &shown, &|_| true, &|_, _| true, sees, &own, &card_kind(), &human(40), draft(&card(name)), &[first.clone()], &Batch::new());
        made.err().map(|refused| refused.word)
    };
    let unjudged = put_table_row_in_batch(&vault, SideRows(&vault), &shown, &|_| true, &own, &card_kind(), &human(40), draft(&card("unjudged")), &[first.clone()], &Batch::new());
    assert_eq!(unjudged.err().map(|refused| refused.word), Some(w::SOURCE_NOT_SHOWN), "the form that judges no reader hands no older reading");
    assert_eq!(put(&|place: &Place, at: Moment, band: u8| late.admits(place, at, band), "late"), Some(w::SOURCE_NOT_SHOWN), "the reading at 10 lies before its window");
    let always = reader();
    assert_eq!(put(&|place: &Place, at: Moment, band: u8| always.admits(place, at, band), "always"), None, "a reader whose window held 10 is handed it");
}
