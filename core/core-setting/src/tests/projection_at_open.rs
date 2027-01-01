//! The rows of Setting at the open of a rooted vault under a table of keys that may be new (the read of the whole
//! core before the fan-out, finding H18).

use super::*;
use core_rows::store::RowKey;

const LATER: Name = Name::new("test.later");

/// The table of a later build: the test keys and one more, a cap whose default is 4.
fn later_build() -> KeyTable {
    build_adding(vec![KeyDecl::new(LATER, Value::Int(4), Value::Int(0), CompareRule::SmallerIsStricter).at(&[PlaceKind::Vault, PlaceKind::Person])])
}

fn entries(store: &Store) -> BTreeSet<Vec<u8>> {
    store.snapshot().scan(&TABLE_CHANGE, b"").into_iter().map(|(key, _)| key).collect()
}

/// The entries of the list of changes written since `before`.
fn entries_since(store: &Store, before: &BTreeSet<Vec<u8>>) -> Vec<ChangeRow> {
    store.snapshot().scan(&TABLE_CHANGE, b"").into_iter().filter(|(key, _)| !before.contains(key)).map(|(_, row)| row.read_in_form().unwrap()).collect()
}

#[test]
fn a_stored_value_of_a_key_new_in_the_build_is_compared_with_the_default_the_open_writes() {
    for (stored, in_force, entries_written) in [(2, (Value::Int(2), Source::Row(SettingPlace::Vault)), 0), (9, (Value::Int(4), Source::Default), 1)] {
        let (store, mut w, _) = opened();
        let row = ValueRow { key: LATER, place: SettingPlace::Vault, value: RowValue::Set(Value::Int(stored)), standing: SlotStanding::Settled };
        apply(&mut w, Batch::new().put(Draft::of(value_row_key(&LATER, &SettingPlace::Vault), KIND_VALUE, store_place(&SettingPlace::Vault), &row)), "a row from before the root");
        let (new, view, before) = (later_build(), store.snapshot(), entries(&store));
        apply(&mut w, keys_new_in_build(&view, &new).unwrap().and(projection_at_open(&view, &SettingPart::new(), &new, true)), "the open under the new build");
        let read = read(&store, &new, &LATER, &ReadAt::vault());
        assert_eq!((read.value, read.source), in_force, "a stored {stored} against the default 4");
        assert_eq!(entries_since(&store, &before).len(), entries_written);
    }
}

const CAP_OPEN: Name = Name::new("test.cap_open");
const SET_OPEN: Name = Name::new("test.set_open");

fn raw_slot(key: Name, row: RowKey, place: SettingPlace, value: Value) -> Batch {
    let body = ValueRow { key, place, value: RowValue::Set(value), standing: SlotStanding::Settled };
    Batch::new().put(Draft::of(row, KIND_VALUE, store_place(&place), &body))
}

#[test]
fn unbacked_pin_widening_past_signed_vault_or_ancestor_is_removed_with_exact_place() {
    use Direction::{CannotCompare, Tightens};
    use SettingPlace::Vault;
    let places = [PlaceKind::Vault, PlaceKind::Project];
    let keys = build_adding(vec![
        KeyDecl::new(CAP_OPEN, Value::Int(100), Value::Int(0), CompareRule::SmallerIsStricter).at(&places),
        KeyDecl::new(SET_OPEN, list(&["a", "b"]), list(&[]), CompareRule::SubsetIsStricter).at(&places),
    ]);
    let p = project("P");
    let signed = |key, place, value: &Value| {
        let mut part = SettingPart::new();
        let write = SlotWrite::set(key, place, value, vec![]);
        fold(&mut part, &act("signed", vec![write]), &owner_proofs(), &keys).unwrap();
        part
    };
    let project_open = |s: &mut Settings, part: &SettingPart| {
        let before = entries(&s.store);
        s.apply(projection_at_open(&s.store.snapshot(), part, &keys, true));
        entries_since(&s.store, &before)
    };
    let removal = |key, place, from, direction| ChangeRow {
        key, under: None, of: ChangeOf::Value { place, from: Some(from), to: None, direction },
    };
    for (key, source, value, pin, direction) in [
        (CAP_OPEN, Vault, Value::Int(10), Value::Int(50), Tightens),
        (SET_OPEN, Vault, list(&["a"]), list(&["b"]), CannotCompare),
        (CAP_OPEN, project("A"), Value::Int(10), Value::Int(50), Tightens),
    ] {
        let mut s = Settings::new(&keys);
        let part = signed(key.clone(), source, &value);
        let row = pin_value_row_key(&key, &p);
        s.apply(raw_slot(key.clone(), row.clone(), p, pin.clone()));
        let written = project_open(&mut s, &part);
        assert_eq!(written, [removal(key.clone(), p, pin, direction)]);
        assert!(s.store.snapshot().get(&row).is_none());
        let reader = if source == Vault { at(&[(0, "P")]) } else { at(&[(0, "P"), (1, "A")]) };
        let got = s.read(key, &reader);
        assert_eq!((got.value, got.source), (value, Source::Row(source)));
    }

    // A tightening Pin and an unreadable Pin both survive the projection.
    let mut s = Settings::new(&keys);
    let part = signed(CAP_OPEN, Vault, &Value::Int(10));
    let valid = pin_value_row_key(&CAP_OPEN, &p);
    let broken = pin_value_row_key(&CAP_OPEN, &project("Q"));
    s.apply(raw_slot(CAP_OPEN, valid.clone(), p, Value::Int(5)));
    let draft = Draft::new(broken.clone(), KIND_VALUE, store_place(&project("Q")), b"corrupt-pin".to_vec());
    s.apply(Batch::new().put(draft));
    assert!(project_open(&mut s, &part).is_empty());
    let snap = s.store.snapshot();
    assert!(snap.get(&valid).is_some());
    assert_eq!(snap.get(&broken).unwrap().body, b"corrupt-pin");
    let good = s.read(CAP_OPEN, &at(&[(0, "P")]));
    let bad = s.read(CAP_OPEN, &at(&[(0, "Q")]));
    assert_eq!((good.value, good.source), (Value::Int(5), Source::Pin(p)));
    assert_eq!((bad.value, bad.standing), (Value::Int(0), SlotStanding::Unreadable));

    // Value and Pin removals need distinct records even at the same place.
    for pin_at in [Vault, p] {
        let mut s = Settings::new(&keys);
        let value = value_row_key(&CAP_OPEN, &Vault);
        let pin = pin_value_row_key(&CAP_OPEN, &pin_at);
        s.apply(raw_slot(CAP_OPEN, value.clone(), Vault, Value::Int(200)));
        s.apply(raw_slot(CAP_OPEN, pin.clone(), pin_at, Value::Int(300)));
        let written = project_open(&mut s, &SettingPart::new());
        let snap = s.store.snapshot();
        assert!(snap.get(&value).is_none() && snap.get(&pin).is_none());
        assert_eq!(written.len(), 2);
        assert!(written.contains(&removal(CAP_OPEN, Vault, Value::Int(200), Tightens)));
        assert!(written.contains(&removal(CAP_OPEN, pin_at, Value::Int(300), Tightens)));
    }
}
