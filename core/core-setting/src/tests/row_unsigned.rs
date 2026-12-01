//! Need G80, the path a pack's key takes: a value at a row with no making (a row of the pack's own kind, which
//! travels by the replica's merge). It is stored unsigned on the machine where it was set, no signed act reaches
//! it, and it leaves by hand with its row, by whatever commit the row leaves this machine's view.

use super::row_place::{ACCOUNT, KEEP, ROW_CAP, key_of, make_row, opened_with_rows, reader};
use super::*;
use core_rows::act::FoldRule;
use core_rows::store::RowKey;
use std::collections::BTreeMap;

/// The slot of `key` at the account `name`, a row with no making, as the Gate makes it from the row its view holds.
fn at_account(store: &Store, keys: &KeyTable, key: &Name, name: &str) -> (RowPlace, SettingPlace) {
    let row = key_of(&ACCOUNT, name);
    slot_at_row(keys, key, &ACCOUNT, &row, store.snapshot().get(&row).as_ref(), None, None).expect("the account stands")
}

fn set_unsigned(store: &Store, w: &mut WriteHandle, keys: &KeyTable, key: &Name, slot: SettingPlace, value: Value) {
    apply(w, set_as(&store.snapshot(), keys, key, slot, value, ChangeSigner::Owner, None).expect("the set is well formed"), "a value at a row, unsigned");
}

/// The door of the third reading: a cap is stored unsigned at an account; then a signed act names that slot, of each
/// kind of Setting act, by a member with no power and by the Owner, with the place handed as proved and not. The fold
/// makes no slot and keeps no act, so the projection of that state changes no row, and the stored value stands and is
/// read. An act of the kind that names a row in clear cannot name the place at all: its payload does not decode.
#[test]
fn no_signed_act_touches_a_value_stored_at_a_row_with_no_making() {
    let (store, mut w, keys) = opened_with_rows();
    make_row(&mut w, &ACCOUNT, &ACCOUNT, "a");
    let (account, cap) = at_account(&store, &keys, &ROW_CAP, "a");
    let (_, keep) = at_account(&store, &keys, &KEEP, "a");
    set_unsigned(&store, &mut w, &keys, &ROW_CAP, cap, Value::Int(4));
    let loosen = SlotWrite::set(ROW_CAP, cap, &Value::Int(9), vec![]);
    let a = key_of(&ACCOUNT, "a");
    let forged = RowWrite { write: loosen.clone(), kind: ACCOUNT, table: a.table.clone(), row: a.key.clone(), made: id("a making the row never had") };
    let of_before = |name: &str, kind: Name, writes: Vec<SlotWrite>| parts(name, kind, SettingActPayload { writes }.encode());
    let acts = [
        of_before("a set", ACT_SET, vec![loosen.clone()]),
        of_before("a clear", ACT_SET, vec![SlotWrite::clear(ROW_CAP, cap, vec![])]),
        of_before("a batch", ACT_BATCH, vec![loosen.clone(), SlotWrite::set(KEEP, keep, &text("signed"), vec![])]),
    ];
    let (none_before, not_proved, proved) = (BTreeSet::new(), BTreeMap::new(), BTreeMap::from([(cap.row().unwrap(), ACCOUNT)]));
    for (proofs, signer_is_owner) in [(unproved(), false), (owner_proofs(), true)] {
        for rows in [&not_proved, &proved] {
            let handed = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner, owner_grants: &[], ancestors: &none_before, rows, rootings_batch: false };
            let mut part = SettingPart::new();
            acts.iter().for_each(|act| SettingFold.fold_act(&mut part, act, &handed).unwrap());
            let names_the_row = SettingFold.fold_act(&mut part, &parts("the act at a row", ACT_SET_AT_ROW, forged.encode()), &handed);
            assert_eq!(names_the_row.unwrap_err().word, words::ACT_UNREADABLE);
            apply(&mut w, projection(&store.snapshot(), &part, &keys), "the fold's rows");
            assert_eq!(read(&store, &keys, &ROW_CAP, &reader(Some(account.clone()))).value, Value::Int(4), "the stored cap stands");
            assert_eq!(part, SettingPart::new(), "no slot and no act");
            assert_eq!(recount(&mut part, &id("a set"), &owner_proofs(), &keys).unwrap_err().word, words::ACT_NOT_HELD);
        }
    }
}

/// The promise (line A10 of the wave's join list): a value stored at a row is gone with the row, by whatever commit
/// the row leaves this machine's view. Here the removal arrives from another machine through the replica's merge:
/// Setting is asked by the row's kind and key alone, after the row is gone, with a folded part at hand or none, and
/// gives one batch and no act to sign. The account made again under the same key reads the default, not the old
/// value; another account's value stays.
#[test]
fn a_value_at_a_row_that_left_through_a_merge_is_not_read_when_the_row_is_made_again() {
    let (store, mut w, keys) = opened_with_rows();
    ["a", "b"].iter().for_each(|name| make_row(&mut w, &ACCOUNT, &ACCOUNT, name));
    for (name, value) in [("a", 4), ("b", 6)] {
        let (_, slot) = at_account(&store, &keys, &ROW_CAP, name);
        set_unsigned(&store, &mut w, &keys, &ROW_CAP, slot, Value::Int(value));
    }
    let a: RowKey = key_of(&ACCOUNT, "a");
    apply(&mut w, Batch::new().delete(a.clone()), "the account's removal arrives from another machine");
    let rooted = SettingPart::from_rows(&store.snapshot());
    let (batch, acts) = end_values_at_row(&store.snapshot(), &keys, Some(&rooted), &ACCOUNT, &a, None, RowLeaves::Removed);
    assert!(acts.is_empty() && batch.wants.len() == 1);
    assert_eq!(end_values_at_row(&store.snapshot(), &keys, None, &ACCOUNT, &a, None, RowLeaves::Erased), (batch.clone(), Vec::new()));
    apply(&mut w, batch, "the value leaves with its row");
    make_row(&mut w, &ACCOUNT, &ACCOUNT, "a");
    let cap_at = |name: &str| read(&store, &keys, &ROW_CAP, &reader(Some(at_account(&store, &keys, &ROW_CAP, name).0))).value;
    assert_eq!((cap_at("a"), cap_at("b")), (Value::Int(10), Value::Int(6)), "the default at the account made again");
}
