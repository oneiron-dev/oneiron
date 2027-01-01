use super::*;
use core_setting::{RowValue, SettingPlace, SlotStanding, ValueRow};

#[test]
fn a_cap_row_in_conflict_at_any_place_of_the_chain_reads_zero() {
    for bad_at_vault in [true, false] {
        let mut w = World::new();
        let line = w.open(usd(), None);
        let item = cap_place(&line);
        let vault = SettingPlace::Vault;
        let (bad, healthy) = if bad_at_vault { (vault, item) } else { (item, vault) };
        w.put_cap_at(healthy, Some(10));
        let row = ValueRow {
            key: KEY_CAP,
            place: bad,
            value: RowValue::Set(Value::Int(500)),
            standing: SlotStanding::Conflict,
        };
        w.apply(Batch::new().put(cap_row_at(bad, &row)), w.a).unwrap();
        assert_eq!(w.cap(&line), Cap::AtMost(0), "conflict at {bad:?}");
        assert_eq!(word(w.hold_act(&line, 1)), words::OVER_CAP);
    }
}
