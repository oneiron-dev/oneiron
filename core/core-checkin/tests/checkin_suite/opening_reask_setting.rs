use core_base::register::Name;
use core_checkin::{effects, keys, setting_change_reaches, setting_keys};
use core_setting::{
    ACT_SET, CompareRule, Direction, KeyTable, PlaceKind, SetBy, SettingActPayload, SettingPlace,
    SlotWrite, Value, ValueType, direction,
};
use std::collections::BTreeSet;

#[test]
fn opening_reask_setting() {
    let declarations = setting_keys()
        .into_iter()
        .map(|key| (Name::new("checkin"), key));
    let table = KeyTable::build(declarations).expect("valid, unique Check-in keys");
    assert_eq!(
        keys::OPENING_REASK_MS,
        Name::new("checkin.opening_reask_ms")
    );
    let key = table.require(&keys::OPENING_REASK_MS).unwrap();
    assert_eq!(key.places, [PlaceKind::Vault]);
    assert_eq!(key.set_by, SetBy::Risky);
    assert_eq!(key.value_type, ValueType::Int);
    assert_eq!(key.default, Value::Int(86_400_000));
    assert_eq!(key.rule, CompareRule::LargerIsStricter);
    assert_eq!(key.strictest, Value::Int(i64::MAX));

    // The existing setting.set act carries the change. Dropping the wait relaxes a risky Setting.
    let zero = Value::Int(0);
    let write = SlotWrite::set(key.name.clone(), SettingPlace::Vault, &zero, vec![]);
    let payload = SettingActPayload {
        writes: vec![write],
    };
    let change = direction(key.rule, &key.default, &zero);
    assert_eq!(
        SettingActPayload::values_written(&ACT_SET, &payload.encode(), &key.name),
        [zero]
    );
    assert_eq!(change, Direction::Loosens);
    assert_eq!(
        setting_change_reaches(key.set_by, change),
        BTreeSet::from([effects::SECURITY_CONTROL_OFF])
    );
}
