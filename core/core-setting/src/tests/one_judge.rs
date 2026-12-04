//! The ONE read of the values an act replaced (the switch's readings, SETTING-ONE-JUDGE): what Setting's judge hands a
//! supplied check is what [`SettingPart::values_replaced`] answers, through refused acts, so the Gate's early check of
//! an act on the crypto policy, which reads that answer, can never judge the act on other values.

use super::supplied_rule::{POLICY, folded_after, larger_is_no_wider, level, made_up_check, policy_table_with};
use super::*;
use std::cell::RefCell;

thread_local! {
    /// What the recording check was handed: the values before and the value after, one line per question.
    static HANDED: RefCell<Vec<(Vec<Value>, Option<Value>)>> = const { RefCell::new(Vec::new()) };
}

fn recording_check(before: &[Value], after: Option<&Value>, signer: ChangeSigner) -> Result<(), core_base::register::Refusal> {
    HANDED.with(|handed| handed.borrow_mut().push((before.to_vec(), after.cloned())));
    made_up_check(before, after, signer)
}

const RECORDING: SuppliedRule = SuppliedRule { no_wider: larger_is_no_wider, check: recording_check, check_signed: None };

#[test]
fn the_values_an_act_replaced_are_read_through_a_refused_act_as_the_judge_reads_them() {
    let keys = policy_table_with(RECORDING);
    let (k0, r1, k2, n3) = (level("k0", 7, &[]), level("r1", 3, &["k0"]), level("k2", 8, &["k0"]), level("n3", 11, &["r1"]));
    // r1 loosens under a Grant: the check refuses it. k2 is the Owner's, beside it. n3 names r1 alone, and was written
    // after k2 as well.
    let before_n3 = [(&k0, true, &[][..]), (&r1, false, &[][..]), (&k2, true, &[][..])];
    let part = folded_after(&keys, &before_n3);
    let ancestors: BTreeSet<Id> = ["k0", "r1", "k2"].iter().map(|n| id(n)).collect();
    let replaced = part.values_replaced(&vault_slot(&POLICY), &keys, &[id("r1")], &ancestors);
    // Through the refused r1 to k0, which k2 replaced: 8 alone; never r1's own 3, and never 7 beside 8.
    assert_eq!(replaced, Some(vec![Value::Int(8)]));
    HANDED.with(|handed| handed.borrow_mut().clear());
    folded_after(&keys, &[before_n3[0], before_n3[1], before_n3[2], (&n3, true, &["k2"][..])]);
    let judged: Vec<Vec<Value>> =
        HANDED.with(|handed| handed.borrow().iter().filter(|(_, after)| *after == Some(Value::Int(11))).map(|(before, _)| before.clone()).collect());
    assert!(!judged.is_empty() && judged.iter().all(|before| Some(before) == replaced.as_ref()), "the judge was handed {judged:?}");
}

#[test]
fn a_key_this_build_does_not_know_has_no_values_replaced() {
    let keys = table();
    let unknown = SlotId { key: Name::new("test.not_declared"), place: SettingPlace::Vault };
    assert_eq!(SettingPart::new().values_replaced(&unknown, &keys, &[], &BTreeSet::new()), None);
}

/// The Gate's early check refuses an act outright, once: what it reads must not hang on an act the act was not written
/// after. Here an Owner's act beside an act under a Grant overrules it at a read; the act that followed the Grant's act
/// alone is handed the Grant's value on a machine that holds the Owner's act and on one that does not yet.
#[test]
fn the_values_an_act_replaced_are_the_same_whatever_act_beside_its_ancestry_is_held() {
    let keys = supplied_rule::policy_table();
    let (k0, g1, o1) = (level("k0", 7, &[]), level("g1", 9, &["k0"]), level("o1", 8, &["k0"]));
    let ancestors: BTreeSet<Id> = ["k0", "g1"].iter().map(|n| id(n)).collect();
    let without = folded_after(&keys, &[(&k0, true, &[]), (&g1, false, &[])]);
    let with = folded_after(&keys, &[(&k0, true, &[]), (&g1, false, &[]), (&o1, true, &[])]);
    let slot = vault_slot(&POLICY);
    assert_eq!(without.values_replaced(&slot, &keys, &[id("g1")], &ancestors), Some(vec![Value::Int(9)]));
    assert_eq!(with.values_replaced(&slot, &keys, &[id("g1")], &ancestors), Some(vec![Value::Int(9)]));
}
