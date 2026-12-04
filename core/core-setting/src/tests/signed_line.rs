//! The line an act's own signature meets, kept by Setting and judged again at every fold (the root of the second
//! readings' HIGH of the encryption switch's join 2), with the made-up key of `supplied_rule`: a level of 10 or more
//! asks the NEXT act for a signature that meets line 2. Setting works out what an act replaced (an act its check
//! refuses passes through to what it saw), so the line is judged against that, the same in every order of arrival.

use super::supplied_rule::{POLICY, folded_at_lines, larger_is_no_wider, level, made_up_check, policy_read, policy_table_with};
use super::*;
use std::collections::BTreeMap;

/// The made-up check of a judged signature: the made-up check, and below a level of 10 or more an act signed below
/// line 2 does not count.
fn made_up_signed_check(before: &[Value], after: Option<&Value>, signed: core_decls::setting::ChangeSignature) -> Result<(), core_base::register::Refusal> {
    made_up_check(before, after, signed.signer)?;
    match before.iter().filter_map(Value::as_int).any(|level| level >= 10) && signed.format < 2 {
        true => Err(core_base::register::Refusal::new(Name::new("test.policy_signed_below"), "the value before asks line 2")),
        false => Ok(()),
    }
}

/// The promise: an act signed at line 1 that saw only an act the check refused (a clear, which never counts) is
/// judged against what THAT act saw, the level 10 that asks line 2, and does not count, in both orders of the two
/// acts of one moment; an act at line 2 after it counts. Before Setting kept the line, the act counted.
#[test]
fn an_act_below_the_line_of_what_it_replaced_through_a_refused_act_does_not_count_in_both_orders() {
    let keys = policy_table_with(SuppliedRule { no_wider: larger_is_no_wider, check: made_up_check, check_signed: Some(made_up_signed_check) });
    let cleared = {
        let write = act("cleared", vec![SlotWrite::clear(POLICY, SettingPlace::Vault, vec![id("first")])]);
        parts("cleared", write.kind, write.payload)
    };
    let (first, below, beside) = (level("first", 10, &[]), level("below", 11, &["cleared"]), level("beside", 12, &["first"]));
    let lines = BTreeMap::from([(id("first"), 1), (id("cleared"), 2), (id("below"), 1), (id("beside"), 2)]);
    let one = folded_at_lines(&keys, &[(&first, true, &[]), (&cleared, true, &[]), (&below, true, &[]), (&beside, true, &[])], &lines);
    let other = folded_at_lines(&keys, &[(&first, true, &[]), (&beside, true, &[]), (&cleared, true, &[]), (&below, true, &[])], &lines);
    assert_eq!(one, other, "the same acts, the same part");
    assert_eq!(policy_read(&one, &keys), (SlotRead::Value(Value::Int(12)), SlotStanding::Settled), "the act below the line counts for nothing");
    let without_beside = folded_at_lines(&keys, &[(&first, true, &[]), (&cleared, true, &[]), (&below, true, &[])], &lines);
    assert_eq!(policy_read(&without_beside, &keys), (SlotRead::Value(Value::Int(10)), SlotStanding::Settled), "the first act stands");
}
