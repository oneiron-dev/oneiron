//! G80. Accounts and rooms share a pack but admit different settings.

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
    let keep = KeyDecl::new(KEEP, text("default"), text("none"), CompareRule::NotComparable);
    build_adding(vec![
        keep.at(&[Vault, Project, Person, Machine, Row, PersonAtRow]).rows_of(&[ACCOUNT]),
        KeyDecl::new(ROW_CAP, Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter).at(&[Vault, Row]).rows_of(&[ACCOUNT]),
        KeyDecl::new(ROW_GUARD, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).at(&[Vault, Row]).rows_of(&[ACCOUNT]).risky(),
        KeyDecl::new(ROOM_HOST, text("nobody"), text("nobody"), CompareRule::NotComparable).at(&[Row]).rows_of(&[ROOM]),
    ])
}

pub(super) fn account_key(name: &str) -> RowKey {
    RowKey::new(ACCOUNT, name.as_bytes().to_vec())
}

pub(super) fn make_account(w: &mut WriteHandle, name: &str) -> RowKey {
    let key = account_key(name);
    let draft = Draft::new(key.clone(), ACCOUNT, Place::whole_world(id("world")), b"a pack's row".to_vec());
    apply(w, Batch::new().put(draft), "a pack's row");
    key
}

pub(super) fn made() -> Id {
    id("the act that made the row")
}

pub(super) fn signed(name: &str, write: &RowWrite) -> ActParts {
    parts(name, ACT_SET_AT_ROW, write.encode())
}

pub(super) fn reader(row: RowPlace) -> ReadAt {
    ReadAt { chain: chain(&[(0, "p")]), person: Some(id("agent")), machine: Some(id("m")), item: None, row: Some(row) }
}

#[test]
fn a_recount_lowers_a_write_at_a_row_and_never_raises_it() {
    let keys = row_keys();
    let account = account_key("a");
    let row = row_place_id(&ACCOUNT, &account, Some(&made()));
    let slot = SlotId { key: ROW_CAP, place: SettingPlace::Row(row) };
    let proofs = owner_proofs();
    let owner = SettingHanded { rows: &BTreeMap::from([(row, ACCOUNT)]), ..owner_hand(&keys, &proofs) };
    let mut part = SettingPart::new();
    for (name, value) in [("five", 5), ("three", 3)] {
        let write = SlotWrite::set(ROW_CAP, slot.place, &Value::Int(value), vec![]);
        let named = RowWrite::naming(&ACCOUNT, &account, &made(), write).expect("the write is at the account");
        SettingFold.fold_act(&mut part, &signed(name, &named), &owner).unwrap();
    }
    let read = |part: &SettingPart| part.read(&slot, &keys, &SlotRead::NoRow).unwrap();
    assert_eq!(read(&part), (SlotRead::Value(Value::Int(3)), SlotStanding::Settled));
    recount(&mut part, &id("three"), &ActProofs { power_live: false, ..owner_proofs() }, &keys).unwrap();
    assert_eq!(read(&part), (SlotRead::Value(Value::Int(5)), SlotStanding::Pending));
    recount(&mut part, &id("three"), &proofs, &keys).unwrap();
    assert_eq!(read(&part), (SlotRead::Value(Value::Int(5)), SlotStanding::Pending));
}
