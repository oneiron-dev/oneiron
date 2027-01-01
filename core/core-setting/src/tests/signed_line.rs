//! A refused clear cannot hide the signature level required by its predecessor.

use super::supplied_rule::{POLICY, larger_is_no_wider, level, made_up_check, policy_table_with};
use super::*;

fn signed_check(before: &[Value], after: Option<&Value>, signed: core_decls::setting::ChangeSignature) -> Result<(), core_base::register::Refusal> {
    made_up_check(before, after, signed.signer)?;
    if signed.format < 2 && before.iter().filter_map(Value::as_int).any(|level| level >= 10) {
        return Err(core_base::register::Refusal::new(Name::new("test.policy_signed_below"), "the value before asks line 2"));
    }
    Ok(())
}

#[test]
fn an_act_below_the_line_of_what_it_replaced_through_a_refused_act_does_not_count_in_both_orders() {
    let keys = policy_table_with(SuppliedRule { no_wider: larger_is_no_wider, check: made_up_check, check_signed: Some(signed_check) });
    let proofs = owner_proofs();
    let owner = owner_hand(&keys, &proofs);
    let first = level("first", 10, &[]);
    let cleared = act("cleared", vec![SlotWrite::clear(POLICY, SettingPlace::Vault, vec![first.id])]);
    let below = level("below", 11, &["cleared"]);
    let beside = level("beside", 12, &["first"]);
    let next = SettingHanded { ancestors: &BTreeSet::from([first.id]), ..owner };
    let last = SettingHanded { ancestors: &BTreeSet::from([first.id, cleared.id]), ..owner };
    let steps = [(&first, 1, owner), (&cleared, 2, next), (&below, 1, last), (&beside, 2, next)];
    let replay = |order: &[usize], expected| {
        let mut part = SettingPart::new();
        for &index in order {
            let (act, line, hand) = steps[index];
            SettingFold.fold_act_at_line(&mut part, act, &hand, line).unwrap();
        }
        let got = part.read(&vault_slot(&POLICY), &keys, &SlotRead::Value(Value::Int(5))).unwrap();
        assert_eq!(got, (SlotRead::Value(Value::Int(expected)), SlotStanding::Settled));
        part
    };
    assert_eq!(replay(&[0, 1, 2, 3], 12), replay(&[0, 3, 1, 2], 12));
    replay(&[0, 1, 2], 10);
}
