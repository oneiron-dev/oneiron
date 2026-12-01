//! Three things the joins lean on: a body that hands the very row that stands unseen at a key, an erase of a
//! held row whose kind is not in the register in force, and the read that admits an archived row to a scope.

use super::body_moves::{Vault, human, id, whole};
use super::third_reading::{record_at, room};
use core_memory::*;
use core_rows::scope::{Axis, Moment, Place, ScopeValue, Sight, Window, level};
use core_rows::store::{RowKey, View};

/// A reader who sees one place, up to the restricted band.
fn sees(place: Place) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place, window: Window::ALWAYS, floor: level::RESTRICTED }] }
}
fn another_room() -> Place {
    Place { relationship: Axis::One(id("another room")), ..whole() }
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
