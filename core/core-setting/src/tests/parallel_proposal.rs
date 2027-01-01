//! O-016, ARCH-0086 1.6. The proposal and the counted change saw the same predecessor.

use super::*;

#[test]
fn a_proposal_beside_a_counted_change_on_a_key_with_no_order_leaves_the_change_in_force_and_pending() {
    let keys = table();
    let acts = [
        (act("x0", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("x"), vec![])]), owner_proofs()),
        (act("y1", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("y"), vec![id("x0")])]), owner_proofs()),
        (act("p1", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("z"), vec![id("x0")])]), unproved()),
    ];
    for order in ORDERS {
        let mut part = SettingPart::new();
        for i in order {
            let (act, proofs) = &acts[i];
            fold(&mut part, act, proofs, &keys).expect("every act folds");
        }
        let read = part.read(&vault_slot(&MODEL), &keys, &SlotRead::Value(text("local"))).unwrap();
        assert_eq!(read, (SlotRead::Value(text("y")), SlotStanding::Pending), "arrival order {order:?}");
    }
}
