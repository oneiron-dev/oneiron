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

/// The door: `Gate::open` of a rooted vault on a machine whose build was updated. The promise (SG-1): a signed value
/// of a key that this machine's build learns later is in force here from the first open under that build, as on the
/// machine where the Owner set it, also when the open's one commit writes the key's default too.
#[test]
fn a_signed_value_of_a_key_a_later_build_learns_gets_its_row_at_the_open_under_that_build() {
    let (store, mut w, old) = opened();
    let ana = ActProofs { decider: Some(Actor::Person(id("ana"))), power_live: false, doubt: Doubt::None, kin: Kin::default() };
    let mut part = SettingPart::new();
    // Folded under the build that does not know the key: held, and no row is written. The Owner's act counts as a
    // safe move (its carrier raced its own removal), so its row is the stricter of its value and the default.
    let in_doubt = ActProofs { doubt: Doubt::Entry, ..owner_proofs() };
    fold(&mut part, &act("the Owner tightens", vec![SlotWrite::set(LATER, SettingPlace::Vault, &Value::Int(2), vec![])]), &in_doubt, &old).unwrap();
    fold(&mut part, &act("ana narrows her own", vec![SlotWrite::set(LATER, SettingPlace::Person(id("ana")), &Value::Int(1), vec![])]), &ana, &old).unwrap();
    apply(&mut w, projection(&store.snapshot(), &part, &old), "the fold's step under the old build");
    assert!(store.snapshot().get(&value_row_key(&LATER, &SettingPlace::Vault)).is_none());
    // The open under the build that declares it: one commit of the new key's default and of the rows.
    let new = later_build();
    let view = store.snapshot();
    apply(&mut w, keys_new_in_build(&view, &new).unwrap().and(projection_at_open(&view, &part, &new, true)), "the open under the new build");
    let at_vault = read(&store, &new, &LATER, &ReadAt::vault());
    assert_eq!((at_vault.value, at_vault.source), (Value::Int(2), Source::Row(SettingPlace::Vault)));
    assert_eq!(read(&store, &new, &LATER, &ReadAt { person: Some(id("ana")), ..ReadAt::vault() }).value, Value::Int(1));
    assert!(projection_at_open(&store.snapshot(), &part, &new, true).is_empty(), "the same part and table write nothing more");
}

/// The door: the same open. The promise (the ruling on this piece's second reading): the open loosens nothing in
/// silence. A stored value or mark that no signed act backs (left from before the root under a build that did not
/// know its key, or landed beside what another machine sent) stays and is read as it stands where it is the stricter
/// side; where it is not, it is removed and the removal is an entry of the list of changes. What the fold never
/// writes stays: a machine's own choice, a value at a row of a pack's kind, a row of a key this build does not know.
#[test]
fn a_stored_row_that_no_signed_act_backs_stays_where_it_is_stricter_and_is_removed_with_its_entry_where_it_is_not() {
    let (store, mut w, keys) = marked();
    let mut part = SettingPart::new();
    fold(&mut part, &act("backed", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(4), vec![])]), &owner_proofs(), &keys).unwrap();
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "the fold's step");
    // Rows no act of the part backs, the stricter side: the switch off at the vault (its default is on), a bound of a
    // person's below the vault, and a normal key marked risky.
    set_now(&store, &mut w, &keys, &SWITCH, SettingPlace::Vault, Value::Bool(false));
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Person(id("ana")), Value::Int(1));
    apply(&mut w, move_mark(&store.snapshot(), &keys, &WAIT, SetBy::Risky, &owner()).unwrap(), "a stricter mark with no move behind it");
    // And the other side: a shorter wait than the default, another value of a key with no order, the risky guard marked normal.
    set_now(&store, &mut w, &keys, &WAIT, SettingPlace::Vault, Value::Int(30));
    set_now(&store, &mut w, &keys, &MODEL, SettingPlace::Vault, text("another"));
    apply(&mut w, move_mark(&store.snapshot(), &keys, &GUARD, SetBy::Normal, &owner()).unwrap(), "a looser mark with no move behind it");
    // Rows the fold never writes.
    set_now(&store, &mut w, &keys, &RESIDENCE, SettingPlace::Machine(id("m")), text("partial"));
    let at_a_row = SettingPlace::Row(id("a row of a pack's kind"));
    let unknown = Name::new("test.of_a_pack_not_in_this_build");
    let stays = [
        ValueRow { key: CAP, place: at_a_row, value: RowValue::Set(Value::Int(2)), standing: SlotStanding::Settled },
        ValueRow { key: unknown.clone(), place: SettingPlace::Vault, value: RowValue::Set(Value::Int(2)), standing: SlotStanding::Settled },
    ];
    let drafts = stays.iter().map(|row| Draft::of(value_row_key(&row.key, &row.place), KIND_VALUE, store_place(&row.place), row));
    apply(&mut w, drafts.fold(Batch::new(), Batch::put), "rows the fold never writes");
    let before = entries(&store);
    assert!(projection_at_open(&store.snapshot(), &part, &keys, false).is_empty(), "with no root the rows are the state: nothing is removed");

    apply(&mut w, projection_at_open(&store.snapshot(), &part, &keys, true), "the open");
    let view = store.snapshot();
    let in_force = |key: &Name, at: &ReadAt| {
        let read = read(&store, &keys, key, at);
        (read.value, read.source)
    };
    assert_eq!(in_force(&SWITCH, &ReadAt::vault()), (Value::Bool(false), Source::Row(SettingPlace::Vault)), "the stricter value stays in force");
    assert_eq!(in_force(&CAP, &ReadAt { person: Some(id("ana")), ..ReadAt::vault() }).0, Value::Int(1), "a bound below the vault stays");
    assert_eq!(mark_in_force(&view, &keys, &WAIT).unwrap(), SetBy::Risky, "the stricter mark stays");
    assert_eq!(in_force(&WAIT, &ReadAt::vault()), (Value::Int(60), Source::Default));
    assert_eq!(in_force(&MODEL, &ReadAt::vault()), (text("local"), Source::Default));
    assert_eq!(mark_in_force(&view, &keys, &GUARD).unwrap(), SetBy::Risky, "the declared mark again");
    let removed = |key: Name, from: Value, direction| ChangeRow { key, of: ChangeOf::Value { place: SettingPlace::Vault, from: Some(from), to: None, direction }, under: None };
    let written = entries_since(&store, &before);
    let expected = [
        removed(WAIT, Value::Int(30), Direction::Tightens),
        removed(MODEL, text("another"), Direction::Changed),
        ChangeRow { key: GUARD, of: ChangeOf::Mark { from: SetBy::Normal, to: SetBy::Risky }, under: None },
    ];
    assert!(written.len() == 3 && expected.iter().all(|entry| written.contains(entry)), "one entry for each removal and no other: {written:?}");
    assert_eq!(in_force(&CAP, &ReadAt::vault()).0, Value::Int(4), "the row an act backs stays");
    assert!(view.get(&value_row_key(&RESIDENCE, &SettingPlace::Machine(id("m")))).is_some(), "a machine's own choice stays");
    assert!(stays.iter().all(|row| view.get(&value_row_key(&row.key, &row.place)).is_some()), "a value at a row and a row of an unknown key stay");
    assert!(projection_at_open(&view, &part, &keys, true).is_empty());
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

/// The door: the same open. The promise (the ruling "stricter: the row stays", for a key with NO order): the open
/// never moves a key from its declared strictest to its default by itself. A stored row no signed act backs that
/// holds the key's strictest, or that cannot be read (it reads the strictest, SG-2), stays, at the vault and below
/// it, and no entry is written; the same row holding the accepted default is no bound of its own and goes with its entry.
#[test]
fn a_stored_row_of_a_key_with_no_order_that_reads_the_strictest_stays_at_the_open() {
    let other = Name::new("test.other_model");
    let keys = build_adding(vec![KeyDecl::new(other.clone(), text("local"), text("none"), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Project])]);
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    let unreadable = |key: &Name, place: SettingPlace| {
        let body = ValueRow { key: key.clone(), place, value: RowValue::Set(text("another")), standing: SlotStanding::Unreadable };
        Batch::new().put(crate::row::value_draft(keys.get(key).unwrap(), &body))
    };
    // The vault's row holds the declared strictest; a project's row of the same key cannot be read.
    set_now(&store, &mut w, &keys, &MODEL, SettingPlace::Vault, text("none"));
    apply(&mut w, unreadable(&MODEL, project("p")), "a project's row that cannot be read");
    // The vault's row of the other key cannot be read; a project's row of it holds the strictest, another the default.
    apply(&mut w, unreadable(&other, SettingPlace::Vault), "the vault's row that cannot be read");
    set_now(&store, &mut w, &keys, &other, project("p"), text("none"));
    set_now(&store, &mut w, &keys, &other, project("q"), text("local"));
    let before = entries(&store);

    apply(&mut w, projection_at_open(&store.snapshot(), &SettingPart::new(), &keys, true), "the open");
    let in_force = |key: &Name, at: &ReadAt| {
        let read = read(&store, &keys, key, at);
        (read.value, read.source)
    };
    assert_eq!(in_force(&MODEL, &ReadAt::vault()), (text("none"), Source::Row(SettingPlace::Vault)), "the strictest at the vault stays");
    assert_eq!(in_force(&MODEL, &at(&[(0, "p")])), (text("none"), Source::Unreadable(Some(project("p")))), "a row below the vault that cannot be read stays");
    assert_eq!(in_force(&other, &ReadAt::vault()), (text("none"), Source::Unreadable(Some(SettingPlace::Vault))), "the vault's row that cannot be read stays");
    assert_eq!(in_force(&other, &at(&[(0, "p")])), (text("none"), Source::Row(project("p"))), "the strictest below the vault stays");
    let gone = ChangeRow { key: other.clone(), of: ChangeOf::Value { place: project("q"), from: Some(text("local")), to: None, direction: Direction::Changed }, under: None };
    assert_eq!(entries_since(&store, &before), vec![gone], "one entry, for the one row that is not the strictest");
    assert!(projection_at_open(&store.snapshot(), &SettingPart::new(), &keys, true).is_empty(), "a second open writes nothing");
}
