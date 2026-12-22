//! The encryption switch's seams 1 and 2 (its design, part 8), with a made-up key and a made-up rule: a key ordered
//! and never merged, whose order and whose check of a change are supplied by the notion that owns it.

use super::*;
use core_rows::act::FoldRule;
use std::collections::BTreeMap;

pub(super) const POLICY: Name = Name::new("test.policy");
const POLICY_RULE: Name = Name::new("test.policy_rule");
const REFUSED: Name = Name::new("test.policy_refused");

/// The made-up order: the larger level is the stricter.
pub(super) fn larger_is_no_wider(a: &Value, b: &Value) -> bool {
    matches!((a.as_int(), b.as_int()), (Some(a), Some(b)) if a >= b)
}

/// The made-up check. A clear never counts. Two or more values before are a conflict: only the Owner ends it, with a
/// level above both. Under a Grant a change may only tighten, from the default level 5 when nothing stood before.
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

/// [`policy_table`] with `rule` as the policy's supplied rule.
pub(super) fn policy_table_with(rule: SuppliedRule) -> KeyTable {
    let mut all = decls();
    all.push((CORE, policy_key()));
    KeyTable::build_with(all, [(CORE, POLICY_RULE, rule)]).expect("the policy key holds together")
}

pub(super) fn level(name: &str, level: i64, seen: &[&str]) -> core_rows::act::ActParts {
    let write = act(name, vec![SlotWrite::set(POLICY, SettingPlace::Vault, &Value::Int(level), seen.iter().map(|s| id(s)).collect())]);
    parts(name, write.kind, write.payload)
}

/// Folds each act as the Owner's (`true`) or as one under a Grant of the Owner's that names the policy. An act's
/// ancestors are handed as the Gate proves them: here, the acts it names as seen and theirs.
pub(super) fn folded(keys: &KeyTable, acts: &[(&core_rows::act::ActParts, bool)]) -> SettingPart {
    let named_only: Vec<_> = acts.iter().map(|(act, by_owner)| (*act, *by_owner, &[][..])).collect();
    folded_after(keys, &named_only)
}

/// As [`folded`], each act written after the acts of its third value as well, named as seen or not. The ancestry is
/// worked out from all the acts, so it is the same in whatever order they are folded.
pub(super) fn folded_after(keys: &KeyTable, acts: &[(&core_rows::act::ActParts, bool, &[&str])]) -> SettingPart {
    folded_at_lines(keys, acts, &BTreeMap::new())
}

/// As [`folded_after`], an act named in `lines` folded with the line its own signature meets
/// ([`SettingFold::fold_act_at_line`]), as the Gate's fold hands it; any other with none.
pub(super) fn folded_at_lines(keys: &KeyTable, acts: &[(&core_rows::act::ActParts, bool, &[&str])], lines: &BTreeMap<Id, u8>) -> SettingPart {
    let proofs = owner_proofs();
    let names_policy = [OwnerGrant { grant: id("grant for the policy"), keys: vec![POLICY] }];
    let parents: BTreeMap<Id, Vec<Id>> = acts
        .iter()
        .map(|(act, _, unnamed)| {
            let named = SettingActPayload::decode(&act.payload).expect("a test act decodes").writes.into_iter().flat_map(|w| w.seen);
            (act.id, named.chain(unnamed.iter().map(|s| id(s))).collect())
        })
        .collect();
    let mut part = SettingPart::new();
    for (act, by_owner, _) in acts {
        let (mut ancestors, mut todo) = (BTreeSet::new(), vec![act.id]);
        while let Some(next) = todo.pop() {
            todo.extend(parents.get(&next).into_iter().flatten().filter(|p| ancestors.insert(**p)));
        }
        let handed = SettingHanded { keys, proofs: &proofs, signer_is_owner: *by_owner, owner_grants: &names_policy, ancestors: &ancestors, rows: &BTreeMap::new(), rootings_batch: false };
        match lines.get(&act.id) {
            Some(line) => SettingFold.fold_act_at_line(&mut part, act, &handed, *line),
            None => SettingFold.fold_act(&mut part, act, &handed),
        }
        .expect("the fold holds the act");
    }
    part
}

/// Every order of `n` things.
fn orders(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    orders(n - 1).into_iter().flat_map(|o| (0..n).map(move |at| [&o[..at], &[n - 1], &o[at..]].concat())).collect()
}

pub(super) fn policy_read(part: &SettingPart, keys: &KeyTable) -> (SlotRead, SlotStanding) {
    part.read(&vault_slot(&POLICY), keys, &SlotRead::Value(Value::Int(5))).expect("the policy is a key of this build")
}

/// The door: a key that names a rule the table of keys was not handed is refused when the table is put together,
/// never passed with no check; so is a key ordered and never merged that names no rule.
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
