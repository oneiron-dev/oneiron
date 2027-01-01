//! A supplied order in which larger levels are stricter and only an owner may end a conflict.

use super::*;

pub(super) const POLICY: Name = Name::new("test.policy");
const POLICY_RULE: Name = Name::new("test.policy_rule");
const REFUSED: Name = Name::new("test.policy_refused");

pub(super) fn larger_is_no_wider(a: &Value, b: &Value) -> bool {
    matches!((a.as_int(), b.as_int()), (Some(a), Some(b)) if a >= b)
}

pub(super) fn made_up_check(before: &[Value], after: Option<&Value>, signer: ChangeSigner) -> Result<(), core_base::register::Refusal> {
    let refuse = |why: &str| Err(core_base::register::Refusal::new(REFUSED, why.to_string()));
    let Some(after) = after.and_then(Value::as_int) else { return refuse("the policy is never cleared") };
    let highest = before.iter().filter_map(Value::as_int).max().unwrap_or(5);
    match (before.len() > 1, signer) {
        (true, ChangeSigner::UnderGrant) => refuse("only the Owner ends a conflict"),
        (true, ChangeSigner::Owner) if after <= highest => refuse("the act that ends a conflict stands above both"),
        (false, ChangeSigner::UnderGrant) if after < highest => refuse("under a Grant a change only tightens"),
        _ => Ok(()),
    }
}

const RULE: SuppliedRule = SuppliedRule { no_wider: larger_is_no_wider, check: made_up_check, check_signed: None };

fn policy_key() -> KeyDecl {
    KeyDecl::new(POLICY, Value::Int(5), Value::Int(i64::MAX), CompareRule::OrderedNeverMerged).supplied_rule(POLICY_RULE).risky()
}

pub(super) fn policy_table() -> KeyTable {
    policy_table_with(RULE)
}

pub(super) fn policy_table_with(rule: SuppliedRule) -> KeyTable {
    let mut all = decls();
    all.push((CORE, policy_key()));
    KeyTable::build_with(all, [(CORE, POLICY_RULE, rule)]).expect("the policy key holds together")
}

pub(super) fn level(name: &str, level: i64, seen: &[&str]) -> ActParts {
    act(name, vec![SlotWrite::set(POLICY, SettingPlace::Vault, &Value::Int(level), seen.iter().map(|s| id(s)).collect())])
}

#[test]
fn a_key_that_names_a_supplied_rule_the_table_was_not_handed_is_refused() {
    let refused = |decl: KeyDecl, supplied: Vec<(Name, Name, SuppliedRule)>| KeyTable::build_with(vec![(CORE, decl)], supplied).unwrap_err();
    assert_eq!(KeyTable::build(vec![(CORE, policy_key())]).unwrap_err().word, words::DECLARATION_INVALID);
    let other_name = refused(policy_key(), vec![(CORE, Name::new("test.another_rule"), RULE)]);
    assert!(other_name.to_string().contains("test.policy_rule"), "{other_name}");
    let no_name = KeyDecl::new(POLICY, Value::Int(5), Value::Int(9), CompareRule::OrderedNeverMerged);
    assert_eq!(refused(no_name, vec![(CORE, POLICY_RULE, RULE)]).word, words::DECLARATION_INVALID);
    assert_eq!(refused(policy_key(), vec![(CORE, POLICY_RULE, RULE), (CORE, POLICY_RULE, RULE)]).word, words::DECLARED_TWICE);
    // A rule is found by its owner and its name: the key of another owner (a pack's) cannot name a notion's rule.
    let anothers = KeyTable::build_with(vec![(GRANT, policy_key())], [(CORE, POLICY_RULE, RULE)]).unwrap_err();
    assert_eq!(anothers.word, words::DECLARATION_INVALID);
    assert!(anothers.to_string().contains("not handed by grant"), "{anothers}");
}
