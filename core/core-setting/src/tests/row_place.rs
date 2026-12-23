//! Need G80, a Setting at a row: a key takes one value per row of a declared kind of its own pack (an account, a
//! room), and one per person at such a row. The rows here are of two made-up kinds.

use super::*;
use core_rows::store::RowKey;

pub(super) const ACCOUNT: Name = Name::new("test.account");
pub(super) const ROOM: Name = Name::new("test.room");
pub(super) const KEEP: Name = Name::new("test.copy_keep");
pub(super) const ROW_CAP: Name = Name::new("test.row_cap");
pub(super) const ROW_GUARD: Name = Name::new("test.row_guard");
pub(super) const ROOM_HOST: Name = Name::new("test.room_host");

pub(super) fn row_keys() -> KeyTable {
    use PlaceKind::*;
    let mut all = decls();
    let keep = KeyDecl::new(KEEP, text("default"), text("none"), CompareRule::NotComparable);
    all.push((CORE, keep.at(&[Vault, Project, Person, Machine, Row, PersonAtRow]).rows_of(&[ACCOUNT])));
    all.push((CORE, KeyDecl::new(ROW_CAP, Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter).at(&[Vault, Row]).rows_of(&[ACCOUNT])));
    all.push((CORE, KeyDecl::new(ROW_GUARD, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).at(&[Vault, Row]).rows_of(&[ACCOUNT]).risky()));
    all.push((CORE, KeyDecl::new(ROOM_HOST, text("nobody"), text("nobody"), CompareRule::NotComparable).at(&[Row]).rows_of(&[ROOM])));
    KeyTable::build(all).expect("the keys at a row hold together")
}

pub(super) fn opened_with_rows() -> (Store, WriteHandle, KeyTable) {
    let (store, mut w) = Store::open_in_memory();
    let keys = row_keys();
    apply(&mut w, first_commit(&keys), "first commit");
    (store, w, keys)
}

pub(super) fn key_of(kind: &Name, name: &str) -> RowKey {
    RowKey::new(kind.clone(), name.as_bytes().to_vec())
}

/// A pack's row of `kind` under the key `name` of the kind's table.
pub(super) fn make_row(w: &mut WriteHandle, kind: &Name, table: &Name, name: &str) {
    let draft = Draft::new(key_of(table, name), kind.clone(), Place::whole_world(id("world")), b"a pack's row".to_vec());
    apply(w, Batch::new().put(draft), "a pack's row");
}

/// The signed act that made each row of these tests: the rows stand for rows of a kind that travels as signed acts.
pub(super) fn made() -> Id {
    id("the act that made the row")
}

/// The place at a row, as the Gate makes it: from the row its view holds now and the act that made it.
pub(super) fn standing(store: &Store, kind: &Name, name: &str) -> Option<RowPlace> {
    let key = key_of(kind, name);
    row_place(kind, &key, store.snapshot().get(&key).as_ref(), Some(&made()))
}

/// A signed write at the account `name`, as the act that names the row and its making.
pub(super) fn at_account(act_name: &str, name: &str, write: SlotWrite) -> core_rows::act::ActParts {
    let named = RowWrite::naming(&ACCOUNT, &key_of(&ACCOUNT, name), &made(), write).expect("the write is at the account");
    parts(act_name, ACT_SET_AT_ROW, named.encode())
}

pub(super) fn reader(row: Option<RowPlace>) -> ReadAt {
    ReadAt { chain: chain(&[(0, "p")]), person: Some(id("agent")), machine: Some(id("m")), item: None, row }
}

// Fresh proofs must not raise a row write from a proposal to in force.
#[test]
fn a_recount_lowers_a_write_at_a_row_and_never_raises_it() {
    use core_rows::act::FoldRule;
    use std::collections::BTreeMap;
    let keys = row_keys();
    let row = row_place_id(&ACCOUNT, &key_of(&ACCOUNT, "a"), Some(&made()));
    let slot = SlotId { key: ROW_CAP, place: SettingPlace::Row(row) };
    let (proofs, none_before, proved) = (owner_proofs(), BTreeSet::new(), BTreeMap::from([(row, ACCOUNT)]));
    let owner = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner: true, owner_grants: &[], ancestors: &none_before, rows: &proved, rootings_batch: false };
    let mut part = SettingPart::new();
    for (name, value) in [("five", 5), ("three", 3)] {
        SettingFold.fold_act(&mut part, &at_account(name, "a", SlotWrite::set(ROW_CAP, slot.place, &Value::Int(value), vec![])), &owner).unwrap();
    }
    let read = |part: &SettingPart| part.read(&slot, &keys, &SlotRead::NoRow).unwrap();
    assert_eq!(read(&part), (SlotRead::Value(Value::Int(3)), SlotStanding::Settled));
    recount(&mut part, &id("three"), &ActProofs { power_live: false, ..owner_proofs() }, &keys).unwrap();
    assert_eq!(read(&part), (SlotRead::Value(Value::Int(5)), SlotStanding::Pending));
    recount(&mut part, &id("three"), &proofs, &keys).unwrap();
    assert_eq!(read(&part), (SlotRead::Value(Value::Int(5)), SlotStanding::Pending));
}
