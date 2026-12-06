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

fn settled_at(revision: i64) -> (SlotRead, SlotStanding) {
    (SlotRead::Value(Value::Int(revision)), SlotStanding::Settled)
}

/// The promise: the rooting's batch act counts at the value its row stood at, which the check would refuse as a first
/// act; the act written after it is checked against that value, as every act is.
#[test]
fn the_rootings_batch_act_counts_at_a_value_the_check_refuses_as_a_first_act() {
    let keys = revision_table();
    let rooting = revision("rooting", ACT_BATCH, 5, &[]);
    let rooted = folded(&keys, &[(&rooting, &[], true)]);
    assert_eq!(revision_read(&rooted, &keys), settled_at(5));
    // The act after the rooting's moves one step from the rooting's value; one that skips a step does not count.
    let next = folded(&keys, &[(&rooting, &[], true), (&revision("next", ACT_SET, 6, &["rooting"]), &["rooting"], false)]);
    assert_eq!(revision_read(&next, &keys), settled_at(6));
    let skips = folded(&keys, &[(&rooting, &[], true), (&revision("skips", ACT_SET, 8, &["rooting"]), &["rooting"], false)]);
    assert_eq!(revision_read(&skips, &keys), settled_at(5));
    // The stricter side: the same act, not proved the rooting's by the Gate, is checked as a first act and does not count.
    let not_proved = folded(&keys, &[(&rooting, &[], false)]);
    assert_eq!(revision_read(&not_proved, &keys), (SlotRead::Value(Value::Int(1)), SlotStanding::Empty));
}

/// The door: an act goes unchecked only as the first act on its place, of the rooting's kind, proved by the Gate. A
/// second act that claims to be the rooting's (by its bytes; or handed as proved after the rooting's, or as one set)
/// is checked, in both orders of arrival.
#[test]
fn a_second_act_that_claims_to_be_the_rootings_does_not_go_unchecked() {
    let keys = revision_table();
    let rooting = revision("rooting", ACT_BATCH, 5, &[]);
    // By its bytes alone: a batch act that names nothing as seen, written beside the rooting's.
    let claims = revision("claims", ACT_BATCH, 9, &[]);
    let one = folded(&keys, &[(&rooting, &[], true), (&claims, &[], false)]);
    let other = folded(&keys, &[(&claims, &[], false), (&rooting, &[], true)]);
    assert_eq!(one, other, "the same acts, the same part");
    assert_eq!(revision_read(&one, &keys), settled_at(5));
    assert!(one.holds(&id("claims")), "the refused act is held, so a replay changes nothing");
    // Handed as proved, and written after the rooting's: it is not the first act on the place, whatever it names as seen.
    let second = folded(&keys, &[(&rooting, &[], true), (&claims, &["rooting"], true)]);
    assert_eq!(revision_read(&second, &keys), settled_at(5));
    // Handed as proved, and of the kind of one set: the rooting signs a batch act.
    let a_set = folded(&keys, &[(&revision("a set", ACT_SET, 9, &[]), &[], true)]);
    assert_eq!(revision_read(&a_set, &keys), (SlotRead::Value(Value::Int(1)), SlotStanding::Empty));
}

/// The promise the owning notion's check leans on: an ordinary first act on a place is put to the check with no
/// value before, so the check may hold it to one step from the declared default. One it refuses does not count, alone
/// and beside the rooting's batch act, in both orders of arrival.
#[test]
fn an_ordinary_first_act_the_check_refuses_does_not_count_in_both_orders_of_arrival() {
    let keys = revision_table();
    let jumps = revision("jumps", ACT_SET, 5, &[]);
    let alone = folded(&keys, &[(&jumps, &[], false)]);
    assert_eq!(revision_read(&alone, &keys), (SlotRead::Value(Value::Int(1)), SlotStanding::Empty));
    // One step from the declared default counts: the check is asked, and answers.
    let one_step = folded(&keys, &[(&revision("one step", ACT_SET, 2, &[]), &[], false)]);
    assert_eq!(revision_read(&one_step, &keys), settled_at(2));
    // Beside the rooting's batch act, which stands at 3: the rooting's counts and the jump does not.
    let rooting = revision("rooting", ACT_BATCH, 3, &[]);
    let one = folded(&keys, &[(&rooting, &[], true), (&jumps, &[], false)]);
    let other = folded(&keys, &[(&jumps, &[], false), (&rooting, &[], true)]);
    assert_eq!(one, other, "the same acts, the same part");
    assert_eq!(revision_read(&one, &keys), settled_at(3));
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
