//! SG-2 and SG4, the two doors besides the ordered read: a stored row whose value is set and whose standing says it
//! cannot be read is unreadable for every reader, so neither the fold of a vault with no root nor the rooting's batch
//! act carries its raw value.

use super::*;

fn stored_unreadable(w: &mut WriteHandle, decl: &KeyDecl, value: Value) {
    let body = ValueRow { key: decl.name.clone(), place: SettingPlace::Vault, value: RowValue::Set(value), standing: SlotStanding::Unreadable };
    apply(w, Batch::new().put(crate::row::value_draft(decl, &body)), "a row flagged unreadable");
}

/// The fold of a vault with no root imports such a row as unreadable, never as usable bytes: a role table flagged
/// unreadable gives no role table.
#[test]
fn with_no_root_a_row_flagged_unreadable_folds_as_unreadable() {
    let (store, mut w, keys) = opened();
    let decl = keys.get(&ROLES).unwrap().clone();
    stored_unreadable(&mut w, &decl, roles(&[("admin", &["read", "write"])]));
    let rows = SettingPart::from_rows(&store.snapshot());
    let empty = SlotRead::Value(decl.default.clone());
    assert_eq!(rows.read(&vault_slot(&ROLES), &keys, &empty), Some((SlotRead::Unreadable, SlotStanding::Unreadable)));
}

/// The rooting signs such a row as what it reads as, the key's strictest: a cap that reads zero stays zero once rooted.
#[test]
fn the_rooting_signs_a_row_flagged_unreadable_as_the_strictest() {
    let (store, mut w, keys) = opened();
    let decl = keys.get(&CAP).unwrap().clone();
    stored_unreadable(&mut w, &decl, Value::Int(10));
    assert_eq!(read(&store, &keys, &CAP, &ReadAt::vault()).value, Value::Int(0), "the row reads as the strictest");
    let payload = rooting_payload(&store.snapshot(), &keys);
    let cap = payload.writes.iter().find(|w| w.key == CAP).unwrap();
    assert_eq!(cap.value, Written::Set(encode_value(&Value::Int(0))), "signed as the strictest, not the raw value");
    let mut part = SettingPart::new();
    fold(&mut part, &TestAct { id: id("rooting"), kind: ACT_BATCH, payload: payload.encode() }, &owner_proofs(), &keys).unwrap();
    assert_eq!(part.read(&vault_slot(&CAP), &keys, &SlotRead::Value(Value::Int(10))).unwrap().0, SlotRead::Value(Value::Int(0)));
}
