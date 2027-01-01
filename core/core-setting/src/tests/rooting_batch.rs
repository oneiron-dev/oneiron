//! The Gate vouches for a rooting batch, which bypasses the supplied revision check.

use super::supplied_rule::larger_is_no_wider;
use super::*;
use core_rows::act::{ActParts, FoldRule};

const REVISION: Name = Name::new("test.revision");
const REVISION_RULE: Name = Name::new("test.revision_rule");
const REFUSED: Name = Name::new("test.revision_refused");

fn one_step(before: &[Value], after: Option<&Value>, _: ChangeSigner) -> Result<(), core_base::register::Refusal> {
    let from = match before {
        [] => Some(1),
        [one] => one.as_int(),
        _ => None,
    };
    match after.and_then(Value::as_int).zip(from) {
        Some((to, from)) if to == from + 1 => Ok(()),
        _ => Err(core_base::register::Refusal::new(REFUSED, "a change moves the revision by one step".to_string())),
    }
}

#[test]
fn two_acts_handed_as_the_rootings_beside_each_other_read_in_conflict_at_the_strictest() {
    let key = KeyDecl::new(REVISION, Value::Int(1), Value::Int(i64::MAX), CompareRule::OrderedNeverMerged).supplied_rule(REVISION_RULE).risky();
    let mut all = decls();
    all.push((CORE, key));
    let rule = SuppliedRule { no_wider: larger_is_no_wider, check: one_step, check_signed: None };
    let keys = KeyTable::build_with(all, [(CORE, REVISION_RULE, rule)]).expect("the revision key holds together");
    let revision = |name: &str, value| {
        let write = SlotWrite::set(REVISION, SettingPlace::Vault, &Value::Int(value), vec![]);
        parts(name, ACT_BATCH, SettingActPayload { writes: vec![write] }.encode())
    };
    let proofs = owner_proofs();
    let handed = SettingHanded { rootings_batch: true, ..owner_hand(&keys, &proofs) };
    let folded = |acts: [&ActParts; 2]| {
        let mut part = SettingPart::new();
        for act in acts {
            SettingFold.fold_act(&mut part, act, &handed).expect("the fold holds the act");
        }
        part
    };
    let (rooting, other) = (revision("rooting", 5), revision("other", 9));
    let one = folded([&rooting, &other]);
    assert_eq!(one, folded([&other, &rooting]), "the same acts, the same part");
    let read = one.read(&vault_slot(&REVISION), &keys, &SlotRead::Value(Value::Int(1))).unwrap();
    assert_eq!(read, (SlotRead::Value(Value::Int(i64::MAX)), SlotStanding::Conflict));
}
