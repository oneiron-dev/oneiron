//! The rooting's one batch act is put to no supplied check, and every other act is (the encryption switch's design,
//! part 8, seam 2). With a made-up key whose check is strict about a first act: a place moves by exactly one step, from
//! the declared default when it held no value.

use super::supplied_rule::larger_is_no_wider;
use super::*;
use core_rows::act::{ActParts, FoldRule};
use std::collections::BTreeMap;

const REVISION: Name = Name::new("test.revision");
const REVISION_RULE: Name = Name::new("test.revision_rule");
const REFUSED: Name = Name::new("test.revision_refused");

/// The made-up check: a change moves the revision by one step, from the declared default 1 when no value stood before.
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

fn revision_table() -> KeyTable {
    let key = KeyDecl::new(REVISION, Value::Int(1), Value::Int(i64::MAX), CompareRule::OrderedNeverMerged).supplied_rule(REVISION_RULE).risky();
    let mut all = decls();
    all.push((CORE, key));
    KeyTable::build_with(all, [(CORE, REVISION_RULE, SuppliedRule { no_wider: larger_is_no_wider, check: one_step, check_signed: None })]).expect("the revision key holds together")
}

/// One act of `kind` that writes the revision at the vault.
fn revision(name: &str, kind: Name, to: i64, seen: &[&str]) -> ActParts {
    let write = SlotWrite::set(REVISION, SettingPlace::Vault, &Value::Int(to), seen.iter().map(|s| id(s)).collect());
    parts(name, kind, SettingActPayload { writes: vec![write] }.encode())
}

/// Folds each act as the Owner's, with the acts it was written after and whether the Gate proved it the rooting's.
fn folded(keys: &KeyTable, acts: &[(&ActParts, &[&str], bool)]) -> SettingPart {
    let proofs = owner_proofs();
    let mut part = SettingPart::new();
    for (act, after, rootings_batch) in acts {
        let ancestors: BTreeSet<Id> = after.iter().map(|a| id(a)).collect();
        let handed = SettingHanded { keys, proofs: &proofs, signer_is_owner: true, owner_grants: &[], ancestors: &ancestors, rows: &BTreeMap::new(), rootings_batch: *rootings_batch };
        SettingFold.fold_act(&mut part, act, &handed).expect("the fold holds the act");
    }
    part
}

fn revision_read(part: &SettingPart, keys: &KeyTable) -> (SlotRead, SlotStanding) {
    part.read(&vault_slot(&REVISION), keys, &SlotRead::Value(Value::Int(1))).expect("the revision is a key of this build")
}

/// The door behind the Gate's proof: the fold keeps no count of rootings, and two acts handed as the rooting's, written
/// beside each other at differing values, bring neither value in force: the slot reads in conflict at the key's
/// strictest, in both orders of arrival.
#[test]
fn two_acts_handed_as_the_rootings_beside_each_other_read_in_conflict_at_the_strictest() {
    let keys = revision_table();
    let (rooting, other) = (revision("rooting", ACT_BATCH, 5, &[]), revision("other", ACT_BATCH, 9, &[]));
    let one = folded(&keys, &[(&rooting, &[], true), (&other, &[], true)]);
    assert_eq!(one, folded(&keys, &[(&other, &[], true), (&rooting, &[], true)]), "the same acts, the same part");
    assert_eq!(revision_read(&one, &keys), (SlotRead::Value(Value::Int(i64::MAX)), SlotStanding::Conflict));
}
