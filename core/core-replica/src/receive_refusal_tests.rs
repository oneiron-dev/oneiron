//! What `receive` never takes from a row that arrives: a roster, and a stale record of a hand-over
//! that is decided here. And what a set-aside record says when the same row is set aside again for
//! another reason.

use crate::receive::{Outcome, set_aside_rows};
use crate::copies::handover_arrival_tests::{arrives, signed};
use crate::copies::rows::handovers;
use crate::copies::HomeState;
use crate::tests::{Copy, Vault, mid, note_unit, thread_units};
use crate::unit::{CarriedRow, Unit};
use crate::{MergeRule, words};
use core_base::register::Name;
use core_rows::store::{Batch, Draft, RowKey, View};

/// A roster the Gate reads is made on every machine from counted acts (Scope's signed fold). A
/// roster row that travelled is neither installed where none is held nor merged into one.
#[test]
fn a_roster_row_that_arrives_is_neither_installed_nor_merged() {
    let v = Vault::of(&["a", "b", "c"]);
    let mut b = Copy::new("b", true, false);
    let (from_a, from_c) = thread_units();
    // A roster made here (by Scope's fold) is held under the key the arrivals name.
    let Unit::Row(arriving) = &from_a else { unreachable!() };
    b.write(1, Batch::new().put(Draft::of(arriving.key.clone(), arriving.row.kind.clone(), arriving.row.place, &"made here".to_string())));
    let made_here = b.view().get(&arriving.key).expect("held");
    for unit in [&from_a, &from_c, &from_a] {
        assert_eq!(b.take(&v, mid("a"), unit).unwrap_err().word, words::LOCAL_AUTHORITY);
    }
    assert_eq!(b.view().get(&arriving.key), Some(made_here), "the roster made here stands, unmerged");
    assert_eq!(b.view().scan(&core_scope::TABLE_THREAD, b"").len(), 1, "no other roster stands here from a row that arrived");
    let Unit::Row(note) = note_unit("a", 11, "n1", "x") else { unreachable!() };
    let room = CarriedRow::new(RowKey::new(core_scope::TABLE_ROOM, b"room".to_vec()), note.row, MergeRule::LaterStamp, Vec::new());
    assert_eq!(b.take(&v, mid("a"), &Unit::Row(room)).unwrap_err().word, words::LOCAL_AUTHORITY, "a room's roster as a thread's");
    assert!(b.view().scan(&core_scope::TABLE_ROOM, b"").is_empty());
}

/// A unit set aside for one reason and sent again in a form that fails for another keeps one
/// record, and the record names the reason of the last pass, not the obsolete one.
#[test]
fn a_row_set_aside_again_for_another_reason_names_the_new_reason() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let Unit::Row(mut bad) = note_unit("a", 11, "n2", "y") else { unreachable!() };
    bad.key = RowKey::new(Name::new("test.another_table"), b"n2".to_vec());
    assert_eq!(b.take(&v, mid("a"), &Unit::Row(bad.clone())).unwrap().0, Outcome::SetAside);
    assert_eq!(set_aside_rows(&b.view())[0].1.why, words::DIGEST_MISMATCH, "the key changed on the way");
    let resent = CarriedRow::new(bad.key, bad.row, MergeRule::LaterStamp, Vec::new());
    assert_eq!(b.take(&v, mid("a"), &Unit::Row(resent)).unwrap().0, Outcome::SetAside);
    let aside = set_aside_rows(&b.view());
    assert_eq!(aside.len(), 1, "one record for one row");
    assert_eq!(aside[0].1.why, words::WRONG_TABLE, "the reason of the last pass stands");
}

/// Card T26: the record of a hand-over travels as a row. The one that has gone further stands,
/// whatever the stamps say: a machine that took the cancel never holds the offer as open again
/// because the old home's "sealed" row, stamped later by a fast clock, arrived after; and a copy
/// that holds the sealed row takes the decided record though its stamp is earlier. Each record
/// carries the signed words of its steps (the door is `copies::arriving_handover_holds`).
#[test]
fn a_decided_hand_over_never_goes_back_to_sealed_on_a_stale_row_whatever_the_clocks_say() {
    let s = signed();
    let state = |c: &Copy| handovers(&c.view()).remove(0).state;
    let mut b = Copy::new("b", true, false);
    b.take(&s.v, mid("a"), &arrives("b", 5, &s.cancel_taken)).expect("b's own decision");
    b.take(&s.v, mid("a"), &arrives("a", 50, &s.left)).expect("the stale sealed row, stamped later");
    assert_eq!(state(&b), HomeState::HomeIsA, "the offer is not open again");
    let mut c = Copy::new("b", true, false);
    c.take(&s.v, mid("a"), &arrives("a", 50, &s.left)).expect("the sealed row");
    c.take(&s.v, mid("a"), &arrives("b", 5, &s.cancel_taken)).expect("the decision, stamped earlier");
    assert_eq!(state(&c), HomeState::HomeIsA, "the decision stands on every copy");
}
