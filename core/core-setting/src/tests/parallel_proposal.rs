//! A pending proposal does not change the value (ARCH-0086 1.6, "What the act then counts for": a proposal "has no
//! effect"), on every path that reads a slot: a proposal written BESIDE an act that counts, which did not see it,
//! leaves that act's value in force and the slot reads `Pending`, in every order of arrival (the core audit's second
//! reading, O-016).

use super::*;

const ORDERS_OF_THREE: [[usize; 3]; 6] = ORDERS;

/// Folds `acts` in every order, each with its proofs, and gives the read of the vault's slot of `key` each time.
fn read_in_every_order(keys: &KeyTable, key: &Name, acts: &[(TestAct, ActProofs)], empty: &SlotRead) -> Vec<(SlotRead, SlotStanding)> {
    ORDERS_OF_THREE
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

#[test]
fn a_proposal_beside_a_counted_first_act_does_not_turn_the_slot_to_its_strictest() {
    let keys = table();
    let acts = [
        (act("y0", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("y"), vec![])]), owner_proofs()),
        (act("p0", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("z"), vec![])]), unproved()),
        (act("q0", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("w"), vec![id("p0")])]), unproved()),
    ];
    for read in read_in_every_order(&keys, &MODEL, &acts, &SlotRead::Value(text("local"))) {
        assert_eq!(read, (SlotRead::Value(text("y")), SlotStanding::Pending), "a chain of proposals beside it is still no conflict");
    }
}

#[test]
fn a_proposal_beside_a_counted_loosening_on_a_key_with_an_order_does_not_meet_it_back_down() {
    let keys = table();
    let acts = [
        (act("c0", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(10), vec![])]), owner_proofs()),
        (act("c1", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(20), vec![id("c0")])]), owner_proofs()),
        (act("p1", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(40), vec![id("c0")])]), unproved()),
    ];
    for read in read_in_every_order(&keys, &CAP, &acts, &SlotRead::Value(Value::Int(10))) {
        assert_eq!(read, (SlotRead::Value(Value::Int(20)), SlotStanding::Pending));
    }
}

#[test]
fn a_proposal_still_gives_what_it_replaced_where_no_counted_act_stands_beside_it() {
    let keys = table();
    let acts = [
        (act("m0", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("x"), vec![])]), owner_proofs()),
        (act("m1", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("y"), vec![id("m0")])]), owner_proofs()),
        (act("m2", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("z"), vec![id("m0")])]), owner_proofs()),
    ];
    let mut part = SettingPart::new();
    acts.iter().for_each(|(a, proofs)| fold(&mut part, a, proofs, &keys).unwrap());
    // A proposal that saw both sides of the conflict is the only head: the conflict's value stays, and it is pending.
    fold(&mut part, &act("p3", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("w"), vec![id("m1"), id("m2")])]), &unproved(), &keys).unwrap();
    assert_eq!(part.read(&vault_slot(&MODEL), &keys, &SlotRead::NoRow).unwrap(), (SlotRead::Value(text("x")), SlotStanding::Pending));
}

#[test]
fn the_gates_question_before_it_signs_leaves_out_a_proposal_beside_a_counted_act() {
    let keys = supplied_rule::policy_table();
    let mut part = SettingPart::new();
    let at = |name: &str, level: i64, seen: &[&str]| {
        act(name, vec![SlotWrite::set(supplied_rule::POLICY, SettingPlace::Vault, &Value::Int(level), seen.iter().map(|s| id(s)).collect())])
    };
    fold(&mut part, &at("k0", 7, &[]), &owner_proofs(), &keys).unwrap();
    fold(&mut part, &at("k1", 9, &["k0"]), &owner_proofs(), &keys).unwrap();
    fold(&mut part, &at("p1", 12, &["k0"]), &unproved(), &keys).unwrap();
    // An act that saw both heads replaces the value in force, 9 (the proposal's 7 was not in force): one value, so a
    // change under a Grant that tightens from 9 is no end of a conflict and passes the made-up check.
    let slot = vault_slot(&supplied_rule::POLICY);
    assert!(part.check_next(&slot, &keys, Some(&Value::Int(10)), ChangeSigner::UnderGrant).is_ok());
}
