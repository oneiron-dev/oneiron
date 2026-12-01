//! Three things the joins lean on: a body that hands the very row that stands unseen at a key, an erase of a
//! held row whose kind is not in the register in force, and the read that admits an archived row to a scope.

use super::body_moves::{Vault, card_kind, human, id, whole};
use super::third_reading::{MadeUpView, card, card_draft, record_at, room};
use core_base::register::Name;
use core_memory::narrowed::{ScopeSeal, ScopedMemory};
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Axis, Moment, Place, ReaderScope, ScopeValue, Sight, Window, level};
use core_rows::store::{Batch, RowKey, View};

/// A reader who sees one place, up to the restricted band.
fn sees(place: Place) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place, window: Window::ALWAYS, floor: level::RESTRICTED }] }
}
fn another_room() -> Place {
    Place { relationship: Axis::One(id("another room")), ..whole() }
}

/// The door: whether the body's view "gives the row that stands" was judged by the row's bytes alone. A body that
/// hands those very bytes (kept from an earlier act, when its reader was shown the row) was answered a batch where
/// the row stands and its reader is not shown it, and the one word where the row was erased: the two were told
/// apart. The door judges the row that stands by its reader's sealed scope over the whole view.
#[test]
fn a_body_that_hands_the_very_row_that_stands_unseen_is_answered_as_for_an_erased_row() {
    let mut v = Vault::new();
    let inside = record_at(&mut v, room(), "said in the room", "act-1/1");
    let all = |_: &RowKey| true;
    let (seen, unseen, erased) = (card("stands"), card("stands unseen"), card("erased"));
    let batch = put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &human(20), card_draft(&seen), &[inside.clone()]).expect("the row is put");
    v.apply(&human(20), batch);
    // A card that names no source is read by the Owner alone (`ReaderRule::ReadersOfSources`): it has no lineage.
    v.apply(&human(20), Batch::new().put(card_draft(&unseen)).put(card_draft(&erased)));
    let very_row = v.view().get(&unseen).expect("the row stands");
    let (_, batch) = erase_taken(&v.view(), &human(21), &erased).expect("the erase");
    v.apply(&human(21), batch);

    let vault = v.view();
    let hands_the_very_row = MadeUpView(&vault, vec![(unseen.clone(), very_row.clone()), (erased.clone(), very_row)]);
    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(sees(room())), SideRows(&vault), Name::new("test"));
    let asks = |key: &RowKey| door.put_table_row(&hands_the_very_row, &card_kind(), &human(30), card_draft(key), &[inside.clone()]);
    let (for_the_unseen, for_the_erased) = (asks(&unseen).err(), asks(&erased).err());
    assert_eq!(for_the_erased.as_ref().map(|refused| &refused.word), Some(&w::NOT_SHOWN));
    assert_eq!(for_the_unseen, for_the_erased, "one answer for a row that stands unseen and an erased one");
    // The row its reader is shown is rewritten as before, and the core's own move (no reader) is not narrowed.
    assert!(asks(&seen).is_ok());
    assert!(put_table_row(&vault, SideRows(&vault), &all, &card_kind(), &human(30), card_draft(&unseen), &[inside.clone()]).is_ok());
}

/// A record written in the room, then archived.
fn an_archived_record() -> (Vault, RowKey) {
    let mut v = Vault::new();
    let key = record_at(&mut v, room(), "said in the room", "act-1/1");
    let batch = archive(&v.view(), &human(20), &key).expect("the archive");
    v.apply(&human(20), batch);
    (v, key)
}

/// The promise: "would this reader be given the row but for its archive?" is answered yes for an archived row the
/// reader may see, with the row as it stands, while the scoped read still gives no archived row.
#[test]
fn an_archived_row_the_reader_may_see_is_given_by_the_read_that_ignores_the_archive() {
    let (v, key) = an_archived_record();
    assert!(read_row(&v.view(), &sees(room()), &key).is_none(), "the scoped read gives no archived row");
    assert_eq!(read_row_ignoring_archive(&v.view(), &sees(room()), &key), v.view().get(&key));
    assert!(is_archived(&v.view(), &key), "the read lifts no mark");
}

/// The door: the read that ignores the archive ignores nothing else. A reader whose scope does not admit the row
/// is given nothing, as for a row never written.
#[test]
fn an_archived_row_the_reader_may_not_see_is_not_given_by_the_read_that_ignores_the_archive() {
    let (v, key) = an_archived_record();
    assert!(read_row_ignoring_archive(&v.view(), &sees(another_room()), &key).is_none());
    assert!(read_row_ignoring_archive(&v.view(), &ScopeValue { sights: Vec::new(), ..sees(room()) }, &key).is_none(), "a scope of no sight");
}

/// The door: an erased row is never given, archived or not, from the erase's first commit on (the row still
/// stands then, emptied, under its mark), and neither is a deleted one.
#[test]
fn an_erased_row_is_never_given_by_the_read_that_ignores_the_archive() {
    let (mut v, key) = an_archived_record();
    let (_, batch) = erase_begin(&v.view(), &human(30), &key).expect("the erase begins");
    v.apply(&human(30), batch);
    assert!(v.view().get(&key).is_some(), "the emptied row still stands at the erase's first commit");
    assert!(read_row_ignoring_archive(&v.view(), &sees(room()), &key).is_none(), "an erasing row");

    let (mut v, key) = an_archived_record();
    let (_, batch) = erase_taken(&v.view(), &human(30), &key).expect("the erase");
    v.apply(&human(30), batch);
    assert!(read_row_ignoring_archive(&v.view(), &sees(room()), &key).is_none(), "an erased row");

    let (mut v, key) = an_archived_record();
    let batch = delete(&v.view(), &human(30), &key, DeleteCause::Asked).expect("the delete");
    v.apply(&human(30), batch);
    assert!(read_row_ignoring_archive(&v.view(), &sees(room()), &key).is_none(), "a deleted row");
}
