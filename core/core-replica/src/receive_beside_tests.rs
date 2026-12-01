//! A row that rides beside a unit's own row (`CarriedRow::with`) is that row's lineage and nothing
//! else, and it passes the checks of a row: the sender's Grant, this machine's Grant, the removal
//! cut. The same holds for a fresh state of a part (`take_replacement`).

use crate::behind::{move_copy, take_replacement};
use crate::life::{BehindMove, BehindState};
use crate::holding::Carriage;
use crate::tests::{Copy, NOTE, TAG, Vault, mid, note_key, row_by, world};
use crate::unit::{CarriedRow, Unit};
use crate::{MergeRule, words};
use core_base::register::Name;
use core_memory::{Lineage, lineage_key, lineage_of};
use core_rows::memory::KIND_LINEAGE;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Row, RowKey, View};
use std::collections::BTreeSet;

/// The note "n" of machine A at world w1, with `with` beside it.
fn note_with(with: Vec<(RowKey, Row)>) -> Unit {
    Unit::Row(CarriedRow::new(note_key("n"), row_by("a", 1, NOTE, world("w1"), "x"), MergeRule::LaterStamp, with))
}

/// A lineage row as machine `machine` would send it, at `place`.
fn lineage_row(machine: &str, at: u64, place: Place) -> Row {
    let mut row = row_by(machine, at, KIND_LINEAGE, place, "");
    row.body = postcard::to_allocvec(&Lineage::default()).expect("a lineage encodes");
    row
}

/// One row of each table a peer must not write beside its own row, stamped far ahead: a kind that
/// stays on one machine, a secret's custody, a Setting's value and its mark, a view of the fold, an
/// act no frame verified, a plain row of another key, and the lineage of another row.
fn rows_that_may_not_ride() -> Vec<(RowKey, Row)> {
    let ahead = 9_000_000;
    let by_table = |table: &'static str| {
        let name = Name::new(table);
        (RowKey::new(name.clone(), b"k".to_vec()), row_by("a", ahead, name, world("w1"), "theirs"))
    };
    vec![
        (RowKey::new(TAG, b"t".to_vec()), row_by("a", ahead, TAG, world("w1"), "theirs")),
        by_table("secret.custody"),
        by_table("setting.value"),
        by_table("setting.mark"),
        by_table("grant.grant"),
        (RowKey::new(core_vault::log::TABLE_ACT, b"k".to_vec()), row_by("a", ahead, Name::new("vault.act"), core_vault::log::log_place(), "theirs")),
        (note_key("other"), row_by("a", ahead, NOTE, world("w1"), "theirs")),
        (lineage_key(&note_key("other")), lineage_row("a", ahead, world("w1"))),
    ]
}

#[test]
fn a_row_that_lands_with_a_unit_passes_the_checks_of_a_row() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let tag = RowKey::new(TAG, b"t".to_vec());
    b.write(1, Batch::new().put(Draft::of(tag.clone(), TAG, world("w1"), &"mine".to_string())));
    for (key, row) in rows_that_may_not_ride() {
        let refused = b.take(&v, mid("a"), &note_with(vec![(key.clone(), row)]));
        assert_eq!(refused.map_err(|r| r.word), Err(words::NOT_ITS_LINEAGE), "a row of {} beside a note", key.table);
        assert!(b.view().get(&note_key("n")).is_none(), "the unit is refused whole");
        assert_eq!(b.view().get(&key).is_some(), key == tag, "nothing of {} landed", key.table);
    }
    assert_eq!(b.view().get(&tag).unwrap().read::<String>().unwrap(), "mine", "the row held here stands");
}

#[test]
fn the_lineage_beside_a_row_passes_the_grants_and_the_removal_cut() {
    let own = lineage_key(&note_key("n"));
    // Neither machine's Grant admits the place the lineage row names.
    let mut v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    v.carries.insert(mid("a"), Carriage::at(&[world("w1")]));
    let elsewhere = note_with(vec![(own.clone(), lineage_row("a", 2, world("w2")))]);
    assert_eq!(b.take(&v, mid("a"), &elsewhere).unwrap_err().word, words::SENDER_MAY_NOT_CARRY);
    v.carries.insert(mid("a"), Carriage::whole_vault());
    v.carries.insert(mid("b"), Carriage::at(&[world("w1")]));
    assert_eq!(b.take(&v, mid("a"), &elsewhere).unwrap_err().word, words::NOT_CARRIED_HERE);
    // A removed machine wrote it after the point its remover saw.
    let mut v = Vault::of(&["a", "b", "c"]);
    v.removed_through.insert(mid("c"), Moment(5));
    let late = note_with(vec![(own.clone(), lineage_row("c", 6, world("w1")))]);
    assert_eq!(b.take(&v, mid("a"), &late).unwrap_err().word, words::WRITTEN_AFTER_REMOVAL);
    assert!(b.view().get(&note_key("n")).is_none() && b.view().get(&own).is_none(), "nothing of the three units landed");
    // The row's own lineage, inside both Grants, lands with it as before.
    let whole = note_with(vec![(own.clone(), lineage_row("a", 2, world("w1")))]);
    b.take(&Vault::of(&["a", "b"]), mid("a"), &whole).expect("a row with its own lineage");
    assert_eq!(lineage_of(&b.view(), &note_key("n")), Some(Lineage::default()));
}

/// The twin of the fault: a fresh state of a part lands the rows of its units, and took whatever
/// rode beside one.
#[test]
fn a_fresh_state_lands_beside_a_row_only_that_rows_lineage() {
    let mut b = Copy::new("b", true, false);
    let tag = RowKey::new(TAG, b"t".to_vec());
    b.write(1, Batch::new().put(Draft::of(tag.clone(), TAG, world("w1"), &"mine".to_string())));
    for (at, by, to) in [(2, BehindMove::Fill, BehindState::Behind), (3, BehindMove::FallBehindErase, BehindState::BehindErase)] {
        let moved = move_copy(&b.view(), mid("a"), by, to, None).expect("the copy falls behind an erase");
        b.write(at, moved);
    }
    let own = (lineage_key(&note_key("n")), lineage_row("a", 2, world("w1")));
    let mut with = rows_that_may_not_ride();
    with.push(own.clone());
    let taken = take_replacement(&b.view(), mid("a"), &Carriage::whole_vault(), &[note_with(with)], &BTreeSet::new()).expect("a fresh state");
    let stamp = b.stamp(50);
    b.handle.apply(taken.into_change(&stamp)).expect("the fresh state lands");
    assert_eq!(b.view().get(&tag).unwrap().read::<String>().unwrap(), "mine", "the row held here stands");
    for (key, _) in rows_that_may_not_ride() {
        assert_eq!(b.view().get(&key).is_some(), key == tag, "nothing of {} landed", key.table);
    }
    assert!(b.view().get(&note_key("n")).is_some() && b.view().get(&own.0).is_some(), "the row and its own lineage landed");
}
