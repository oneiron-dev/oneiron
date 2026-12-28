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

const CAP_OPEN: Name = Name::new("test.cap_open");
const SET_OPEN: Name = Name::new("test.set_open");

fn open_pin_keys() -> KeyTable {
    build_adding(vec![
        KeyDecl::new(
            CAP_OPEN,
            Value::Int(100),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project]),
        KeyDecl::new(
            SET_OPEN,
            list(&["a", "b"]),
            list(&[]),
            CompareRule::SubsetIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project]),
    ])
}

fn opened_with(keys: &KeyTable) -> (Store, WriteHandle) {
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(keys), "first commit");
    (store, w)
}

fn put_raw_slot(
    w: &mut WriteHandle,
    rk: RowKey,
    place: SettingPlace,
    key: Name,
    value: Value,
    basis: &str,
) {
    let row = ValueRow {
        key,
        place,
        value: RowValue::Set(value),
        standing: SlotStanding::Settled,
    };
    apply(
        w,
        Batch::new().put(Draft::of(rk, KIND_VALUE, store_place(&place), &row)),
        basis,
    );
}

#[test]
fn unbacked_pin_widening_past_signed_vault_or_ancestor_is_removed_with_exact_place() {
    let keys = open_pin_keys();

    // 1. SmallerIsStricter default 100, signed Vault Value 10, unbacked Pin 50 at Project(P)
    //    -> Pin removed, TABLE_CHANGE records place == Project(P), read yields 10.
    {
        let (store, mut w) = opened_with(&keys);
        let mut part = SettingPart::new();
        fold(
            &mut part,
            &act(
                "vault-cap",
                vec![SlotWrite::set(
                    CAP_OPEN,
                    SettingPlace::Vault,
                    &Value::Int(10),
                    vec![],
                )],
            ),
            &owner_proofs(),
            &keys,
        )
        .unwrap();
        put_raw_slot(
            &mut w,
            pin_value_row_key(&CAP_OPEN, &project("P")),
            project("P"),
            CAP_OPEN,
            Value::Int(50),
            "unbacked pin",
        );
        let before = entries(&store);
        apply(
            &mut w,
            projection_at_open(&store.snapshot(), &part, &keys, true),
            "open",
        );
        assert!(
            store
                .snapshot()
                .get(&pin_value_row_key(&CAP_OPEN, &project("P")))
                .is_none()
        );
        let written = entries_since(&store, &before);
        assert_eq!(written.len(), 1);
        assert_eq!(
            written[0],
            ChangeRow {
                key: CAP_OPEN,
                of: ChangeOf::Value {
                    place: project("P"),
                    from: Some(Value::Int(50)),
                    to: None,
                    direction: Direction::Tightens,
                },
                under: None,
            }
        );
        let got = read(&store, &keys, &CAP_OPEN, &at(&[(0, "P")]));
        assert_eq!((got.value, got.source), (Value::Int(10), Source::Row(SettingPlace::Vault)));
    }

    // 2. SubsetIsStricter default {a, b}, signed Vault Value {a}, unbacked Pin {b} at Project(P)
    //    -> Pin removed, TABLE_CHANGE records place == Project(P), read yields {a}.
    {
        let (store, mut w) = opened_with(&keys);
        let mut part = SettingPart::new();
        fold(
            &mut part,
            &act(
                "vault-set",
                vec![SlotWrite::set(
                    SET_OPEN,
                    SettingPlace::Vault,
                    &list(&["a"]),
                    vec![],
                )],
            ),
            &owner_proofs(),
            &keys,
        )
        .unwrap();
        put_raw_slot(
            &mut w,
            pin_value_row_key(&SET_OPEN, &project("P")),
            project("P"),
            SET_OPEN,
            list(&["b"]),
            "unbacked pin",
        );
        let before = entries(&store);
        apply(
            &mut w,
            projection_at_open(&store.snapshot(), &part, &keys, true),
            "open",
        );
        assert!(
            store
                .snapshot()
                .get(&pin_value_row_key(&SET_OPEN, &project("P")))
                .is_none()
        );
        let written = entries_since(&store, &before);
        assert_eq!(written.len(), 1);
        assert_eq!(
            written[0],
            ChangeRow {
                key: SET_OPEN,
                of: ChangeOf::Value {
                    place: project("P"),
                    from: Some(list(&["b"])),
                    to: None,
                    direction: Direction::CannotCompare,
                },
                under: None,
            }
        );
        let got = read(&store, &keys, &SET_OPEN, &at(&[(0, "P")]));
        assert_eq!((got.value, got.source), (list(&["a"]), Source::Row(SettingPlace::Vault)));
    }

    // 3. SmallerIsStricter signed ancestor Project(A) Value 10, unbacked Pin 50 at Project(P)
    //    -> Pin removed.
    {
        let (store, mut w) = opened_with(&keys);
        let mut part = SettingPart::new();
        fold(
            &mut part,
            &act(
                "anc-cap",
                vec![SlotWrite::set(
                    CAP_OPEN,
                    project("A"),
                    &Value::Int(10),
                    vec![],
                )],
            ),
            &owner_proofs(),
            &keys,
        )
        .unwrap();
        put_raw_slot(
            &mut w,
            pin_value_row_key(&CAP_OPEN, &project("P")),
            project("P"),
            CAP_OPEN,
            Value::Int(50),
            "unbacked pin",
        );
        let before = entries(&store);
        apply(
            &mut w,
            projection_at_open(&store.snapshot(), &part, &keys, true),
            "open",
        );
        assert!(
            store
                .snapshot()
                .get(&pin_value_row_key(&CAP_OPEN, &project("P")))
                .is_none()
        );
        let written = entries_since(&store, &before);
        assert_eq!(written.len(), 1);
        assert_eq!(
            written[0].of,
            ChangeOf::Value {
                place: project("P"),
                from: Some(Value::Int(50)),
                to: None,
                direction: Direction::Tightens,
            }
        );
        let got = read(&store, &keys, &CAP_OPEN, &at(&[(0, "P"), (1, "A")]));
        assert_eq!((got.value, got.source), (Value::Int(10), Source::Row(project("A"))));
    }

    // 4. SmallerIsStricter signed Vault Value 10, unbacked Pin 5 (stricter) at Project(P) stays;
    //    unreadable unbacked Pin also stays.
    {
        let (store, mut w) = opened_with(&keys);
        let mut part = SettingPart::new();
        fold(
            &mut part,
            &act(
                "vault-cap",
                vec![SlotWrite::set(
                    CAP_OPEN,
                    SettingPlace::Vault,
                    &Value::Int(10),
                    vec![],
                )],
            ),
            &owner_proofs(),
            &keys,
        )
        .unwrap();
        put_raw_slot(
            &mut w,
            pin_value_row_key(&CAP_OPEN, &project("P")),
            project("P"),
            CAP_OPEN,
            Value::Int(5),
            "stricter unbacked pin",
        );
        let corrupt_rk = pin_value_row_key(&CAP_OPEN, &project("Q"));
        apply(
            &mut w,
            Batch::new().put(Draft::new(
                corrupt_rk.clone(),
                KIND_VALUE,
                store_place(&project("Q")),
                b"corrupt-pin".to_vec(),
            )),
            "corrupt unbacked pin",
        );
        let before = entries(&store);
        apply(
            &mut w,
            projection_at_open(&store.snapshot(), &part, &keys, true),
            "open",
        );
        assert!(entries_since(&store, &before).is_empty());
        assert!(
            store
                .snapshot()
                .get(&pin_value_row_key(&CAP_OPEN, &project("P")))
                .is_some()
        );
        assert!(store.snapshot().get(&corrupt_rk).is_some());
        let got_p = read(&store, &keys, &CAP_OPEN, &at(&[(0, "P")]));
        assert_eq!((got_p.value, got_p.source), (Value::Int(5), Source::Pin(project("P"))));
        let got_q = read(&store, &keys, &CAP_OPEN, &at(&[(0, "Q")]));
        assert_eq!((got_q.value, got_q.standing), (Value::Int(0), SlotStanding::Unreadable));
    }

    // 5. Same-batch unbacked Value (200) + unbacked Pin (300) at SAME (key, SettingPlace::Vault)
    //    -> BOTH removed and TWO distinct TABLE_CHANGE entries recorded (no collision).
    {
        let (store, mut w) = opened_with(&keys);
        let part = SettingPart::new();
        put_raw_slot(
            &mut w,
            value_row_key(&CAP_OPEN, &SettingPlace::Vault),
            SettingPlace::Vault,
            CAP_OPEN,
            Value::Int(200),
            "unbacked val",
        );
        put_raw_slot(
            &mut w,
            pin_value_row_key(&CAP_OPEN, &SettingPlace::Vault),
            SettingPlace::Vault,
            CAP_OPEN,
            Value::Int(300),
            "unbacked pin",
        );
        let before = entries(&store);
        apply(
            &mut w,
            projection_at_open(&store.snapshot(), &part, &keys, true),
            "open",
        );
        let snap = store.snapshot();
        assert!(snap.get(&value_row_key(&CAP_OPEN, &SettingPlace::Vault)).is_none());
        assert!(snap.get(&pin_value_row_key(&CAP_OPEN, &SettingPlace::Vault)).is_none());
        let written = entries_since(&store, &before);
        assert_eq!(written.len(), 2, "distinct TABLE_CHANGE keys with no collision");
        let places_and_froms: BTreeSet<(SettingPlace, Option<Value>)> = written
            .iter()
            .map(|c| match &c.of {
                ChangeOf::Value { place, from, to, direction } => {
                    assert_eq!(*to, None);
                    assert_eq!(*direction, Direction::Tightens);
                    (*place, from.clone())
                }
                other => panic!("unexpected change: {other:?}"),
            })
            .collect();
        assert_eq!(
            places_and_froms,
            BTreeSet::from([
                (SettingPlace::Vault, Some(Value::Int(200))),
                (SettingPlace::Vault, Some(Value::Int(300))),
            ])
        );
    }

    // 6. Same-batch unbacked Value at Vault + unbacked Pin at Project(P)
    //    -> BOTH removed with TWO distinct TABLE_CHANGE entries naming their respective places.
    {
        let (store, mut w) = opened_with(&keys);
        let part = SettingPart::new();
        put_raw_slot(
            &mut w,
            value_row_key(&CAP_OPEN, &SettingPlace::Vault),
            SettingPlace::Vault,
            CAP_OPEN,
            Value::Int(200),
            "unbacked val",
        );
        put_raw_slot(
            &mut w,
            pin_value_row_key(&CAP_OPEN, &project("P")),
            project("P"),
            CAP_OPEN,
            Value::Int(300),
            "unbacked pin",
        );
        let before = entries(&store);
        apply(
            &mut w,
            projection_at_open(&store.snapshot(), &part, &keys, true),
            "open",
        );
        let snap = store.snapshot();
        assert!(snap.get(&value_row_key(&CAP_OPEN, &SettingPlace::Vault)).is_none());
        assert!(snap.get(&pin_value_row_key(&CAP_OPEN, &project("P"))).is_none());
        let written = entries_since(&store, &before);
        assert_eq!(written.len(), 2);
        let places_and_froms: BTreeSet<(SettingPlace, Option<Value>)> = written
            .iter()
            .map(|c| match &c.of {
                ChangeOf::Value { place, from, to, direction } => {
                    assert_eq!(*to, None);
                    assert_eq!(*direction, Direction::Tightens);
                    (*place, from.clone())
                }
                other => panic!("unexpected change: {other:?}"),
            })
            .collect();
        assert_eq!(
            places_and_froms,
            BTreeSet::from([
                (SettingPlace::Vault, Some(Value::Int(200))),
                (project("P"), Some(Value::Int(300))),
            ])
        );
    }
}
