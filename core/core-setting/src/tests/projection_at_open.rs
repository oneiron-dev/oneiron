//! The rows of Setting at the open of a rooted vault under a table of keys that may be new (the read of the whole
//! core before the fan-out, finding H18).

use super::*;

const LATER: Name = Name::new("test.later");

/// The table of a later build: the test keys and one more, a cap whose default is 4.
fn later_build() -> KeyTable {
    let later = KeyDecl::new(LATER, Value::Int(4), Value::Int(0), CompareRule::SmallerIsStricter).at(&[PlaceKind::Vault, PlaceKind::Person]);
    KeyTable::build(decls().into_iter().chain([(CORE, later)]).collect::<Vec<_>>()).expect("the keys hold together")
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
    apply(&mut w, keys_new_in_build(&view, &new).unwrap().and(projection_at_open(&view, &part, &new)), "the open under the new build");
    let at_vault = read(&store, &new, &LATER, &ReadAt::vault());
    assert_eq!((at_vault.value, at_vault.source), (Value::Int(2), Source::Row(SettingPlace::Vault)));
    assert_eq!(read(&store, &new, &LATER, &ReadAt { person: Some(id("ana")), ..ReadAt::vault() }).value, Value::Int(1));
    assert!(projection_at_open(&store.snapshot(), &part, &new).is_empty(), "the same part and table write nothing more");
}

/// The door: the same open. The promise: in a rooted vault the stored values and marks of the keys that travel are
/// those the fold gives and no other, so a row that no signed act backs (left from before the root under a build
/// that did not know its key, or landed beside what another machine sent) is in force on no machine. What the fold
/// never writes stays: a machine's own choice, a value at a row of a pack's kind, a row of a key this build does not
/// know.
#[test]
fn a_stored_value_and_a_stored_mark_that_no_signed_act_backs_are_removed_at_the_open() {
    let (store, mut w, keys) = marked();
    let mut part = SettingPart::new();
    fold(&mut part, &act("backed", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(4), vec![])]), &owner_proofs(), &keys).unwrap();
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "the fold's step");
    // Rows no act of the part backs: a looser switch at the vault and at a person, and the risky guard marked normal.
    set_now(&store, &mut w, &keys, &SWITCH, SettingPlace::Vault, Value::Bool(false));
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Person(id("ana")), Value::Int(1));
    apply(&mut w, move_mark(&store.snapshot(), &keys, &GUARD, SetBy::Normal, &owner()).unwrap(), "a mark with no move behind it");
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
    assert_eq!(mark_in_force(&store.snapshot(), &keys, &GUARD).unwrap(), SetBy::Normal);

    apply(&mut w, projection_at_open(&store.snapshot(), &part, &keys), "the open");
    let view = store.snapshot();
    let switch = read(&store, &keys, &SWITCH, &ReadAt::vault());
    assert_eq!((switch.value, switch.source), (Value::Bool(true), Source::Default));
    assert!(view.get(&value_row_key(&CAP, &SettingPlace::Person(id("ana")))).is_none());
    assert_eq!(mark_in_force(&view, &keys, &GUARD).unwrap(), SetBy::Risky, "the declared mark again");
    assert_eq!(read(&store, &keys, &CAP, &ReadAt::vault()).value, Value::Int(4), "the row an act backs stays");
    assert!(view.get(&value_row_key(&RESIDENCE, &SettingPlace::Machine(id("m")))).is_some(), "a machine's own choice stays");
    assert!(stays.iter().all(|row| view.get(&value_row_key(&row.key, &row.place)).is_some()), "a value at a row and a row of an unknown key stay");
    assert!(projection_at_open(&view, &part, &keys).is_empty());
}
