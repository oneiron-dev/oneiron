//! The ONE read of the values an act replaced (the switch's readings, SETTING-ONE-JUDGE): what Setting's judge hands a
//! supplied check is what [`SettingPart::values_replaced`] answers, through refused acts, so the Gate's early check of
//! an act on the crypto policy, which reads that answer, can never judge the act on other values.

use super::supplied_rule::{POLICY, folded_after, level};
use super::*;
use std::cell::RefCell;

thread_local! {
    /// What the recording check was handed: the values before and the value after, one line per question.
    static HANDED: RefCell<Vec<(Vec<Value>, Option<Value>)>> = const { RefCell::new(Vec::new()) };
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
