//! A pending proposal does not change the value (ARCH-0086 1.6, "What the act then counts for": a proposal "has no
//! effect"), on every path that reads a slot: a proposal written BESIDE an act that counts, which did not see it,
//! leaves that act's value in force and the slot reads `Pending`, in every order of arrival (the core audit's second
//! reading, O-016).

use super::*;

/// Folds `acts` in every order, each with its proofs, and gives the read of the vault's slot of `key` each time.
fn read_in_every_order(keys: &KeyTable, key: &Name, acts: &[(ActParts, ActProofs)], empty: &SlotRead) -> Vec<(SlotRead, SlotStanding)> {
    ORDERS
        .iter()
        .map(|order| {
            let mut part = SettingPart::new();
            for i in order {
                let (a, proofs) = &acts[*i];
                fold(&mut part, a, proofs, keys).expect("every act folds");
            }
            part.read(&vault_slot(key), keys, empty).expect("a key of this build")
        })
        .collect()
}

#[test]
fn a_proposal_beside_a_counted_change_on_a_key_with_no_order_leaves_the_change_in_force_and_pending() {
    let keys = table();
    let acts = [
        (act("x0", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("x"), vec![])]), owner_proofs()),
        (act("y1", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("y"), vec![id("x0")])]), owner_proofs()),
        (act("p1", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("z"), vec![id("x0")])]), unproved()),
    ];
    for read in read_in_every_order(&keys, &MODEL, &acts, &SlotRead::Value(text("local"))) {
        assert_eq!(read, (SlotRead::Value(text("y")), SlotStanding::Pending), "the proposal neither forks nor undoes the Owner's change");
    }
}
