//! The lines of the switch review (a second reader's reading of the switch's design against the landed code) that the
//! policy's own check answers. Each test walks the review's sequence.

use super::*;

/// The MED on a fork at an older line (crypto_policy.rs:65-103 with policy.rs:645-659): an act is judged by the line
/// of the heads among its OWN ancestors, so an Owner-grade signer could fork the policy at an older, lower line by
/// naming older parents, and a Conflict stopped every seal. The review's sequence, in Setting's fold with the line
/// each act meets and asks as the Gate hands them: the Owner's raise to format 2 (a dual record, line 2) and, beside
/// it, another Owner-grade act on revision 1 that meets line 1. The act beside the raise reads as not there while the
/// two stand apart, in both orders: the raise is in force, Settled. Once the Owner's act is written after both, the
/// fork is judged as before (that act stands on both, at the higher line).
#[test]
fn an_act_beside_a_raise_that_meets_a_lower_line_reads_as_not_there_while_they_stand_apart() {
    let keys = KeyTable::build_with([(KEY_OWNER, key())], supplied_rules_by_verdict()).expect("the policy's key with the rule judged by verdict");
    let (none_before, no_rows) = (BTreeSet::new(), BTreeMap::new());
    let proofs = ActProofs { decider: Some(Actor::Person(id("owner"))), power_live: true, doubt: Doubt::None, kin: Kin::default() };
    let handed = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner: true, owner_grants: &[], ancestors: &none_before, rows: &no_rows, rootings_batch: false };
    let revision_1 = Policy::default_of_the_build();
    let raise = Policy { signed_as: 2, ..next(&revision_1) };
    let raised = act("the raise", &raise.to_value(), &[], true);
    let beside = act("beside, at line 1", &next(&revision_1).to_value(), &[], true);
    let fold = |order: [&Act; 2]| {
        let mut part = SettingPart::new();
        for act in order {
            let (line, asks) = if act.name == "the raise" { (2, 2) } else { (1, 1) };
            SettingFold.fold_act_at_lines(&mut part, &act.parts, &handed, line, asks).expect("the fold holds the act");
        }
        part
    };
    let read = |part: &SettingPart| part.read(&slot(), &keys, &SlotRead::Value(revision_1.to_value())).expect("a key of the table");
    for order in [[&raised, &beside], [&beside, &raised]] {
        assert_eq!(read(&fold(order)), (SlotRead::Value(raise.to_value()), SlotStanding::Settled), "the act beside the raise is not there");
    }
    let mut part = fold([&raised, &beside]);
    let mut handed_after = handed;
    let after_both: BTreeSet<Id> = [id("the raise"), id("beside, at line 1")].into();
    handed_after.ancestors = &after_both;
    // An act below the line written after both (refused by the line itself) does not bring the fork back.
    let below = act("an act at line 1 after both", &next(&raise).to_value(), &["the raise", "beside, at line 1"], true);
    SettingFold.fold_act_at_lines(&mut part, &below.parts, &handed_after, 1, 1).expect("the fold holds the act");
    assert_eq!(read(&part), (SlotRead::Value(raise.to_value()), SlotStanding::Settled), "a line-1 act after both: still no fork");
    let ends = act("the Owner's act after both", &next(&raise).to_value(), &["the raise", "beside, at line 1"], true);
    SettingFold.fold_act_at_lines(&mut part, &ends.parts, &handed_after, 2, 2).expect("the fold holds the act");
    assert_eq!(read(&part), (SlotRead::Value(next(&raise).to_value()), SlotStanding::Settled), "the Owner's act after both ends it at the higher line");
}

/// Grammar 2 (the switch review's close MED): a close that names its drops writes grammar 2 with a `drops` entry and
/// reads back whole; a value with no drop keeps grammar 1 and its bytes; `drops` beside no close, an empty list, and
/// ids out of order are not the one way a value is written, and do not read.
#[test]
fn a_close_names_its_drops_in_grammar_2_and_a_value_with_none_keeps_grammar_1() {
    let catalogue = crate::rule::catalogue_facts();
    let closed = Policy { closes: Some(Close::Anyway), ..next(&Policy::default_of_the_build()) };
    let grammar = |value: &Value| value.as_map().and_then(|map| map.get("grammar")).and_then(Value::as_int);
    assert_eq!(grammar(&closed.to_value()), Some(crate::rule::GRAMMAR_V1), "no drop: grammar 1, as before");
    let (a, b) = (core_base::fingerprint::Id::of(core_base::Purpose::new("test.drops"), &[b"a"]), core_base::fingerprint::Id::of(core_base::Purpose::new("test.drops"), &[b"b"]));
    let named = Policy { drops: vec![a, b], ..closed.clone() };
    let value = named.to_value();
    assert_eq!(grammar(&value), Some(crate::policy::GRAMMAR_DROPS));
    let back = Policy::read(&value, &catalogue).expect("grammar 2 reads back");
    assert_eq!(back.drops.len(), 2);
    assert_eq!(back.to_value(), value, "one way to write it");
    let with = |entry: Value, closes: bool| {
        let Value::Map(mut map) = value.clone() else { unreachable!("a policy is a map") };
        map.insert("drops".into(), entry);
        if !closes {
            map.remove("closes");
        }
        Value::Map(map)
    };
    let Some(Value::List(ids)) = value.as_map().and_then(|map| map.get("drops")).cloned() else { panic!("drops is a list") };
    assert!(Policy::read(&with(Value::List(ids.clone()), false), &catalogue).is_err(), "drops beside no close");
    assert!(Policy::read(&with(Value::List(Vec::new()), true), &catalogue).is_err(), "an empty list");
    assert!(Policy::read(&with(Value::List(ids.into_iter().rev().collect()), true), &catalogue).is_err(), "ids out of order");
}
