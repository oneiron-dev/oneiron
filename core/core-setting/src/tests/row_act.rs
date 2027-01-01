//! G80. A signed `setting.set_at_row` names the row in clear.

use super::row_place::{ACCOUNT, KEEP, ROOM, ROOM_HOST, ROW_CAP, account_key, made, make_account, reader, row_keys, signed};
use super::*;
use core_rows::act::FoldRule;
use core_rows::store::RowKey;
use std::collections::BTreeMap;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("two hex digits")).collect()
}

/// These `setting.set` and `setting.batch` bytes come from the commit before `setting.set_at_row`.
#[test]
fn the_stored_bytes_of_a_set_act_and_a_batch_act_are_those_of_before_the_act_at_a_row() {
    const SET: &str = "0108746573742e636170000002010a00";
    const BATCH: &str = "0208746573742e636170022101d9d18989f773e2558305e85a0ce08c74a7c9a372227e98a89fdfbebc247f8493000201060008746573742e6361700521015709ea78b35ae116c260ff606519a351263fe3059d2c23cbc94892a02f6411610101210139b8054443e6a8d4ab7d0e0a9c7884bb79b6eab3ef25795ecf97831b29542dfa";
    let set = SettingActPayload { writes: vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(5), vec![])] };
    let batch = SettingActPayload {
        writes: vec![
            SlotWrite::set(CAP, SettingPlace::Person(id("p")), &Value::Int(3), vec![]),
            SlotWrite::clear(CAP, SettingPlace::Row(id("r")), vec![id("seen")]),
        ],
    };
    for (payload, fixed) in [(&set, SET), (&batch, BATCH)] {
        assert_eq!(payload.encode(), hex(fixed));
        assert_eq!(SettingActPayload::decode(&hex(fixed)).as_ref(), Some(payload));
    }
    let keys = table();
    let proofs = owner_proofs();
    let handed = owner_hand(&keys, &proofs);
    let mut part = SettingPart::new();
    SettingFold.fold_act(&mut part, &parts("a set of before", ACT_SET, hex(SET)), &handed).unwrap();
    assert_eq!(part.read(&vault_slot(&CAP), &keys, &SlotRead::NoRow).unwrap(), (SlotRead::Value(Value::Int(5)), SlotStanding::Settled));
    let as_the_new_kind = SettingFold.fold_act(&mut part, &parts("old bytes, new kind", ACT_SET_AT_ROW, hex(SET)), &handed);
    assert_eq!(as_the_new_kind.unwrap_err().word, words::ACT_UNREADABLE);
    assert_eq!(row_named(&ACT_SET, &hex(SET)), None, "an act of before names no row in clear");
}

/// G80 A5, A6, A11. A missing row and an unreachable row must give the same refusal.
#[test]
fn a_slot_at_a_row_takes_a_row_within_reach_and_an_act_made_at_the_rows_own_place() {
    let (store, mut w, keys) = opened_with(row_keys());
    let [a, b] = ["a", "b"].map(|name| make_account(&mut w, name));
    let (held, held_b) = (store.snapshot().get(&a), store.snapshot().get(&b));
    let refused = |key: &Name, kind: &Name, held: Option<&core_rows::store::Row>| slot_at_row(&keys, key, kind, &a, held, Some(&made()), None).unwrap_err().word;
    assert_eq!(refused(&KEEP, &ACCOUNT, None), words::NO_ROW_THERE, "out of the caller's reach");
    assert_eq!(refused(&KEEP, &ROOM, held.as_ref()), words::NO_ROW_THERE, "a row of another kind stands there");
    assert_eq!(refused(&ROOM_HOST, &ACCOUNT, held.as_ref()), words::PLACE_NOT_ADMITTED, "a kind the key did not declare");
    let (account, at_row) = slot_at_row(&keys, &KEEP, &ACCOUNT, &a, held.as_ref(), Some(&made()), None).unwrap();
    let (_, mine) = slot_at_row(&keys, &KEEP, &ACCOUNT, &a, held.as_ref(), Some(&made()), Some(id("agent"))).unwrap();
    let (other, _) = slot_at_row(&keys, &KEEP, &ACCOUNT, &b, held_b.as_ref(), Some(&made()), None).unwrap();
    let (rows_place, elsewhere) = (Place::whole_world(id("world")), Place::whole_world(id("another world")));
    assert_eq!(account.place(), &rows_place);
    let act = ActAt { place: &rows_place, actor: id("agent"), for_whom: id("agent"), machine: id("m"), row: Some(&account) };
    assert!(slot_fits(&act, &at_row) && slot_fits(&act, &mine));
    assert!(!slot_fits(&ActAt { place: &elsewhere, ..act }, &at_row), "an act at another place");
    assert!(!slot_fits(&ActAt { row: None, ..act }, &at_row), "an act that names no row");
    assert!(!slot_fits(&ActAt { row: Some(&other), ..act }, &at_row), "an act that names another row");
    assert!(!slot_fits(&ActAt { actor: id("helper"), for_whom: id("someone else"), ..act }, &mine), "another person's slot at the row");
    assert!(slot_fits(&ActAt { actor: id("helper"), ..act }, &mine), "the slot of the one the act is for");
    assert!(slot_fits(&act, &SettingPlace::Vault) && slot_fits(&act, &SettingPlace::Machine(id("m"))) && slot_fits(&act, &SettingPlace::Person(id("agent"))));
    assert!(!slot_fits(&act, &SettingPlace::Person(id("someone else"))) && !slot_fits(&act, &project("p")) && !slot_fits(&act, &SettingPlace::Machine(id("n"))));
    let who = reader(account);
    for (place, value) in [(SettingPlace::Vault, "the vault's"), (at_row, "the account's"), (mine, "mine at the account")] {
        set_now(&store, &mut w, &keys, &KEEP, place, text(value));
        let in_force = read(&store, &keys, &KEEP, &who);
        assert_eq!((in_force.value, in_force.source), (text(value), Source::Row(place)));
    }
}

/// G80 A10. Reusing a removed row's key must not resurrect anyone's settings.
#[test]
fn the_values_at_a_removed_row_are_ended_with_it_and_nothing_else_is() {
    let (store, mut w, keys) = opened_with(row_keys());
    let [a, b] = ["a", "b"].map(|name| make_account(&mut w, name));
    let slot = |row: &RowKey, key: &Name, person: Option<Id>| slot_at_row(&keys, key, &ACCOUNT, row, store.snapshot().get(row).as_ref(), Some(&made()), person).unwrap().1;
    let at_a = [(KEEP, slot(&a, &KEEP, None), text("the account's")), (KEEP, slot(&a, &KEEP, Some(id("agent"))), text("mine")), (ROW_CAP, slot(&a, &ROW_CAP, None), Value::Int(4))];
    let elsewhere = [(KEEP, slot(&b, &KEEP, None), text("the other account's")), (KEEP, SettingPlace::Vault, text("the vault's"))];
    for (key, place, value) in at_a.iter().chain(&elsewhere) {
        set_now(&store, &mut w, &keys, key, *place, value.clone());
    }
    apply(&mut w, Batch::new().delete(a.clone()), "the account is removed");
    let named: BTreeSet<SlotId> = values_at_row(&store.snapshot(), &ACCOUNT, &a, Some(&made())).into_iter().collect();
    assert_eq!(named, at_a.iter().map(|(key, place, _)| SlotId { key: key.clone(), place: *place }).collect());
    // Rooted: one clear per slot, each naming the removed row and the heads it saw; folded, no slot gives a value.
    let part = SettingPart::from_rows(&store.snapshot());
    let (by_hand, clears) = end_values_at_row(&store.snapshot(), &keys, Some(&part), &ACCOUNT, &a, Some(&made()), RowLeaves::Removed);
    assert_eq!(by_hand, Batch::new(), "every value at the row travels: the fold takes its row");
    assert_eq!(clears.iter().map(|c| SlotId { key: c.write.key.clone(), place: c.write.place }).collect::<BTreeSet<_>>(), named);
    assert!(clears.iter().all(|c| c.row_key() == a && c.kind == ACCOUNT && c.made == made() && c.write.value == Written::Clear));
    let proofs = owner_proofs();
    let row = row_place_id(&ACCOUNT, &a, Some(&made()));
    let handed = SettingHanded { rows: &BTreeMap::from([(row, ACCOUNT)]), ..owner_hand(&keys, &proofs) };
    let mut folded = part.clone();
    for (n, clear) in clears.iter().enumerate() {
        SettingFold.fold_act(&mut folded, &signed(&format!("clear {n}"), clear), &handed).unwrap();
    }
    assert!(named.iter().all(|s| folded.read(s, &keys, &SlotRead::NoRow).unwrap().0 == SlotRead::NoRow));
    // A slot whose counted read is already no row gets no second clear: its stored row is taken by hand.
    let (leftover, no_more) = end_values_at_row(&store.snapshot(), &keys, Some(&folded), &ACCOUNT, &a, Some(&made()), RowLeaves::Removed);
    assert!(no_more.is_empty() && leftover.wants.len() == named.len());
    let stays = SlotId { key: KEEP, place: elsewhere[0].1 };
    assert_eq!(folded.read(&stays, &keys, &SlotRead::NoRow).unwrap().0, SlotRead::Value(text("the other account's")));
    // With no root: one batch, and no act to sign.
    let (batch, no_clears) = end_values_at_row(&store.snapshot(), &keys, None, &ACCOUNT, &a, Some(&made()), RowLeaves::Removed);
    assert!(no_clears.is_empty());
    apply(&mut w, batch, "the values end with the row");
    assert!(values_at_row(&store.snapshot(), &ACCOUNT, &a, Some(&made())).is_empty());
    make_account(&mut w, "a");
    let at = |key| reader(row_place(&ACCOUNT, key, store.snapshot().get(key).as_ref(), Some(&made())).unwrap());
    let in_force = read(&store, &keys, &KEEP, &at(&a));
    assert_eq!((in_force.value, in_force.source), (text("the vault's"), Source::Row(SettingPlace::Vault)));
    assert_eq!(read(&store, &keys, &KEEP, &at(&b)).value, text("the other account's"));
}

// Guards against a signed write setting a value at a row the signer never reached.
#[test]
fn a_signed_write_at_a_row_counts_only_for_a_proved_row_of_a_declared_kind() {
    let keys = row_keys();
    let a = account_key("a");
    let place_id = row_place_id(&ACCOUNT, &a, Some(&made()));
    let at_a = SettingPlace::Row(place_id);
    let slot = SlotId { key: ROW_CAP, place: at_a };
    let five = RowWrite::naming(&ACCOUNT, &a, &made(), SlotWrite::set(ROW_CAP, at_a, &Value::Int(5), vec![])).unwrap();
    let proofs = owner_proofs();
    let (no_rows, wrong_kind, proved) = (
        BTreeMap::new(),
        BTreeMap::from([(place_id.clone(), ROOM.clone())]),
        BTreeMap::from([(place_id, ACCOUNT)]),
    );
    for rows in [&no_rows, &wrong_kind] {
        let handed = SettingHanded { rows, ..owner_hand(&keys, &proofs) };
        let mut part = SettingPart::new();
        SettingFold.fold_act(&mut part, &signed("five", &five), &handed).unwrap();
        assert_eq!(part, SettingPart::new(), "an unproved row or an undeclared kind holds nothing");
    }
    let handed = SettingHanded { rows: &proved, ..owner_hand(&keys, &proofs) };
    let mut part = SettingPart::new();
    SettingFold.fold_act(&mut part, &signed("five", &five), &handed).unwrap();
    assert_eq!(part.read(&slot, &keys, &SlotRead::NoRow).unwrap(), (SlotRead::Value(Value::Int(5)), SlotStanding::Settled));
}
