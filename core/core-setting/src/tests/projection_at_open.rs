//! The rows of Setting at the open of a rooted vault under a table of keys that may be new (the read of the whole
//! core before the fan-out, finding H18).

use super::*;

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

/// The door: the same open, in its one commit with the default of a key new in the build. The promise: a value the
/// Owner set before the root for a key this machine's build did not know then, stricter than the default the later
/// build declares, is still in force after the open under that build: it is compared with the default that commit
/// writes, not with the default that is not there yet. The same row looser than that default is removed, with its entry.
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
