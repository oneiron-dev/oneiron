//! The one door of the receive: a roster row, or a record of a hand-over that does not prove its
//! steps, is refused on every path a row lands by (a row, a row that travels with it, a catalogue
//! row), and no peer's mark removes either.

use crate::copies::handover_arrival_tests::{arrives, signed};
use crate::copies::rows::{handover_key, handovers};
use crate::tests::{Copy, Vault, delete_mark_unit, mid, note_unit, row_by, world};
use crate::unit::{CarriedRow, CatalogueUnit, Unit};
use crate::{MergeRule, words};
use core_base::register::Name;
use core_rows::store::{RowKey, View};

#[test]
fn a_roster_row_is_refused_on_every_path_it_could_land_by() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let room = RowKey::new(core_scope::TABLE_ROOM, b"room".to_vec());
    let thread = RowKey::new(core_scope::TABLE_THREAD, b"thread".to_vec());
    let roster = row_by("a", 3, Name::new("test.roster"), world("w1"), "members");
    let Unit::Row(note) = note_unit("a", 11, "n1", "x") else { unreachable!() };
    let beside = CarriedRow::new(note.key.clone(), note.row.clone(), MergeRule::LaterStamp, vec![(room.clone(), roster.clone())]);
    assert_eq!(b.take(&v, mid("a"), &Unit::Row(beside)).unwrap_err().word, words::LOCAL_AUTHORITY, "a roster beside a row");
    let catalogue = CatalogueUnit::new(thread.clone(), roster);
    assert_eq!(b.take(&v, mid("a"), &Unit::Catalogue(catalogue)).unwrap_err().word, words::LOCAL_AUTHORITY, "a roster as a catalogue row");
    assert!(b.view().get(&note.key).is_none(), "the unit that carried a roster is refused whole");
    assert!(b.view().scan(&core_scope::TABLE_ROOM, b"").is_empty() && b.view().scan(&core_scope::TABLE_THREAD, b"").is_empty());
    for key in [&room, &thread] {
        assert_eq!(b.take(&v, mid("a"), &delete_mark_unit("a", 12, key, world("w1"))).unwrap_err().word, words::LOCAL_AUTHORITY, "a peer's mark on a roster");
    }
}

/// Card T26: a frozen home whose record a peer's mark could remove would serve again.
#[test]
fn a_record_of_a_hand_over_is_never_removed_by_a_peers_mark_nor_replaced_beside_another_row() {
    let s = signed();
    let mut a = Copy::new("a", true, false);
    a.take(&s.v, mid("b"), &arrives("a", 1, &s.left)).expect("the frozen offer");
    let key = handover_key(s.left.id);
    let mark = delete_mark_unit("b", 2, &key, crate::copies::rows::copies_place());
    assert_eq!(a.take(&s.v, mid("b"), &mark).unwrap_err().word, words::LOCAL_AUTHORITY);
    let Unit::Row(forged) = arrives("b", 3, &crate::copies::rows::HandOverRecord { adopted_by_to: None, ..s.adopted.clone() }) else { unreachable!() };
    let Unit::Row(note) = note_unit("b", 4, "n2", "y") else { unreachable!() };
    let beside = CarriedRow::new(note.key, note.row, MergeRule::LaterStamp, vec![(forged.key, forged.row)]);
    assert!(a.take(&s.v, mid("b"), &Unit::Row(beside)).is_err(), "an unproved decision beside a row");
    assert_eq!(handovers(&a.view()), vec![s.left.clone()], "the offer stays frozen here");
}
