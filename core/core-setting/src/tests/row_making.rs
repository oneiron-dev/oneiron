//! Need G80, the mend after the second reading of the act at a row: a value at a row belongs to that row as it was
//! made. A row removed and made again under the same key is another place, whoever removed the old row and whether or
//! not a clear was signed, counted or refused; a row with no making holds no signed value, and an erase signs no act.

use super::row_act::signed;
use super::row_place::{ACCOUNT, KEEP, ROW_CAP, key_of, make_row, opened_with_rows, reader, row_keys};
use super::*;
use core_rows::act::FoldRule;
use std::collections::BTreeMap;

fn proved_at(place: Id) -> BTreeMap<Id, Name> {
    BTreeMap::from([(place, ACCOUNT)])
}

/// The promise: a row made again reads no value of the row before it. The door of the second reading: the remover is
/// a member who is not the Owner and holds no power to set, so the clear it signs counts for nothing; the old value
/// stays in the fold at the old row's place and the row made again, another place by its making, never reads it.
#[test]
fn a_row_made_again_reads_no_value_of_the_row_a_member_with_no_power_removed() {
    let (store, mut w, keys) = opened_with_rows();
    make_row(&mut w, &ACCOUNT, &ACCOUNT, "a");
    let a = key_of(&ACCOUNT, "a");
    let (first, second) = (id("the act that made the account"), id("the act that made it again"));
    let old = SettingPlace::Row(row_place_id(&ACCOUNT, &a, Some(&first)));
    let (owner, member, none_before) = (owner_proofs(), unproved(), BTreeSet::new());
    let proved = proved_at(old.row().unwrap());
    let by_owner = SettingHanded { keys: &keys, proofs: &owner, signer_is_owner: true, owner_grants: &[], ancestors: &none_before, rows: &proved, rootings_batch: false };
    let mut part = SettingPart::new();
    let set = RowWrite::naming(&ACCOUNT, &a, &first, SlotWrite::set(ROW_CAP, old, &Value::Int(4), vec![])).unwrap();
    SettingFold.fold_act(&mut part, &signed("the owner sets", &set), &by_owner).unwrap();
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "the fold's rows");
    // The member removes the account. Its clear is a proposal: the fold still holds the value at the old place.
    let (_, clears) = end_values_at_row(&store.snapshot(), &keys, Some(&part), &ACCOUNT, &a, Some(&first), RowLeaves::Removed);
    assert_eq!(clears.len(), 1);
    SettingFold.fold_act(&mut part, &signed("the member's clear", &clears[0]), &SettingHanded { proofs: &member, signer_is_owner: false, ..by_owner }).unwrap();
    assert_eq!(part.read(&SlotId { key: ROW_CAP, place: old }, &keys, &SlotRead::NoRow).unwrap().0, SlotRead::Value(Value::Int(4)));
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "the fold's rows after the clear");
    // The account is made again by another act: another place, in the fold and in the read in force.
    let held = store.snapshot().get(&a);
    let (again, slot) = slot_at_row(&keys, &ROW_CAP, &ACCOUNT, &a, held.as_ref(), Some(&second), None).unwrap();
    assert_ne!(slot, old);
    assert_eq!(part.read(&SlotId { key: ROW_CAP, place: slot }, &keys, &SlotRead::NoRow).unwrap(), (SlotRead::NoRow, SlotStanding::Empty));
    assert_eq!(read(&store, &keys, &ROW_CAP, &reader(Some(again))).value, Value::Int(10), "the default, not the old row's 4");
    assert!(values_at_row(&store.snapshot(), &ACCOUNT, &a, Some(&second)).is_empty());
}

/// The door: a write signed on a machine that had not seen the removal names the old row's making. Where the Gate
/// proves that row at the act's parents the write counts at the old place, beside the removal's clear; it does not
/// reach the row made again, and no payload names the new making for a write at the old place.
#[test]
fn a_write_signed_where_the_removal_was_not_seen_does_not_reach_the_row_made_again() {
    let keys = row_keys();
    let a = key_of(&ACCOUNT, "a");
    let (first, second) = (id("the act that made the account"), id("the act that made it again"));
    let place = |made: &Id| SettingPlace::Row(row_place_id(&ACCOUNT, &a, Some(made)));
    let (old, again) = (place(&first), place(&second));
    let (owner, none_before) = (owner_proofs(), BTreeSet::new());
    let (old_row, new_row) = (proved_at(old.row().unwrap()), proved_at(again.row().unwrap()));
    let at_old = SettingHanded { keys: &keys, proofs: &owner, signer_is_owner: true, owner_grants: &[], ancestors: &none_before, rows: &old_row, rootings_batch: false };
    let write = |value: i64, seen: Vec<Id>| RowWrite::naming(&ACCOUNT, &a, &first, SlotWrite::set(ROW_CAP, old, &Value::Int(value), seen)).unwrap();
    let late = write(7, vec![id("set")]);
    assert_eq!(RowWrite::naming(&ACCOUNT, &a, &second, late.write.clone()), None, "the old place does not answer the new making");
    assert_eq!(RowWrite::decode(&RowWrite { made: second, ..late.clone() }.encode()), None, "nor does a payload forged to name it");
    for late_first in [false, true] {
        let mut part = SettingPart::new();
        SettingFold.fold_act(&mut part, &signed("set", &write(4, vec![])), &at_old).unwrap();
        let clear = RowWrite::naming(&ACCOUNT, &a, &first, SlotWrite::clear(ROW_CAP, old, vec![id("set")])).unwrap();
        let mut beside = [("the removal's clear", &clear), ("a write that did not see it", &late)];
        if late_first {
            beside.reverse();
        }
        beside.iter().for_each(|(name, payload)| SettingFold.fold_act(&mut part, &signed(name, payload), &at_old).unwrap());
        // The late write folded where the Gate proves only the row made again: it is not at that row.
        SettingFold.fold_act(&mut part, &signed("the same write, the new row proved", &late), &SettingHanded { rows: &new_row, ..at_old }).unwrap();
        assert!(!part.slots().any(|slot| slot.place == again), "nothing is held at the row made again");
        assert_eq!(part.read(&SlotId { key: ROW_CAP, place: again }, &keys, &SlotRead::NoRow).unwrap(), (SlotRead::NoRow, SlotStanding::Empty));
    }
}

/// The promise: an erase, and a removal of a row of a kind that does not travel as signed acts (a row with no
/// making), give no act to sign; the stored values at the row leave by hand in that commit, in a rooted vault too,
/// and nothing at another making is taken. The doors: no signed write answers a place with no making, and a write
/// there in an act of a kind of before makes no slot and keeps no act, the Owner's included.
#[test]
fn an_erase_and_a_row_with_no_making_give_no_act_to_sign() {
    let (store, mut w, keys) = opened_with_rows();
    make_row(&mut w, &ACCOUNT, &ACCOUNT, "a");
    let a = key_of(&ACCOUNT, "a");
    let first = id("the act that made the account");
    let held = store.snapshot().get(&a);
    let (plain, plain_slot) = slot_at_row(&keys, &KEEP, &ACCOUNT, &a, held.as_ref(), None, None).unwrap();
    let (_, signed_slot) = slot_at_row(&keys, &KEEP, &ACCOUNT, &a, held.as_ref(), Some(&first), None).unwrap();
    assert!(plain.made().is_none() && plain_slot != signed_slot);
    set_now(&store, &mut w, &keys, &KEEP, plain_slot, text("unsigned, at a row with no making"));
    set_now(&store, &mut w, &keys, &KEEP, signed_slot, text("at a row with a making"));
    assert_eq!(RowWrite::naming(&ACCOUNT, &a, &first, SlotWrite::clear(KEEP, plain_slot, vec![])), None);
    // An act of a kind of before that writes at the row, the Owner's and with the row handed: it counts for nothing.
    let (owner, none_before, rows) = (owner_proofs(), BTreeSet::new(), proved_at(plain_slot.row().unwrap()));
    let handed = SettingHanded { keys: &keys, proofs: &owner, signer_is_owner: true, owner_grants: &[], ancestors: &none_before, rows: &rows, rootings_batch: false };
    let before = act("a set of the kind of before", vec![SlotWrite::set(KEEP, plain_slot, &text("signed by the old kind"), vec![])]);
    let mut old_kind = SettingPart::new();
    SettingFold.fold_act(&mut old_kind, &parts("a set of the kind of before", before.kind, before.payload), &handed).unwrap();
    assert_eq!(old_kind, SettingPart::new(), "no slot and no act");
    assert_eq!(projection(&store.snapshot(), &old_kind, &keys), Batch::new(), "the projection of that state changes no row");
    // Rooted, a removal of the row with no making: no act, the batch takes its value and only its value.
    let part = SettingPart::from_rows(&store.snapshot());
    let (batch, acts) = end_values_at_row(&store.snapshot(), &keys, Some(&part), &ACCOUNT, &a, None, RowLeaves::Removed);
    assert!(acts.is_empty() && batch.wants.len() == 1);
    apply(&mut w, batch, "the unsigned value leaves with its row");
    assert!(values_at_row(&store.snapshot(), &ACCOUNT, &a, None).is_empty());
    assert_eq!(values_at_row(&store.snapshot(), &ACCOUNT, &a, Some(&first)), vec![SlotId { key: KEEP, place: signed_slot }]);
    // Rooted, an erase of the row with a making: no act names the erased row; a removal of it signs one clear.
    let (batch, acts) = end_values_at_row(&store.snapshot(), &keys, Some(&part), &ACCOUNT, &a, Some(&first), RowLeaves::Erased);
    assert!(acts.is_empty() && batch.wants.len() == 1);
    assert_eq!(end_values_at_row(&store.snapshot(), &keys, Some(&part), &ACCOUNT, &a, Some(&first), RowLeaves::Removed).1.len(), 1);
    apply(&mut w, batch, "the stored value leaves with the erased row");
    assert!(values_at_row(&store.snapshot(), &ACCOUNT, &a, Some(&first)).is_empty());
}
