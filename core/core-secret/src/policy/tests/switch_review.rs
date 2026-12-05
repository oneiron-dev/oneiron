//! The lines of the switch review (a second reader's reading of the switch's design against the landed code) that the
//! policy's own check answers. Each test walks the review's sequence.

use super::*;

/// The first HIGH: nobody raises a line they cannot themselves meet. An act whose own signature meets format 1 (a key
/// with no pins, which the Gate signs classically) and that asks format 2 of the next act is refused (under a Grant
/// condition 8 refuses any change of the line already); before the mend the Owner's counted, and every later act of
/// his was refused below the line for good. A dual record that meets the line may ask it; an act at line 2 may keep
/// it or lower it.
#[test]
fn an_act_that_asks_a_line_its_own_signature_does_not_meet_is_refused() {
    use core_decls::setting::ChangeSigner::Owner;
    let asks = Policy { signed_as: 2, ..next(&Policy::default_of_the_build()) };
    assert_eq!(check_at_line(&[], Some(&asks.to_value()), Owner.signed_in(1)).unwrap_err().word, words::POLICY_LINE_ABOVE_ITS_OWN);
    assert_eq!(check_at_line(&[], Some(&asks.to_value()), Owner.signed_in(2)), Ok(()));
    let keeps = Policy { signed_as: 2, ..next(&asks) };
    let lowers = Policy { signed_as: 1, ..next(&asks) };
    assert_eq!(check_at_line(&[asks.to_value()], Some(&keeps.to_value()), Owner.signed_in(2)), Ok(()));
    assert_eq!(check_at_line(&[asks.to_value()], Some(&lowers.to_value()), Owner.signed_in(2)), Ok(()));
}

/// The fork-end MED: in the Owner's act that ends a fork, whatever ANY head counted as nothing counts as lifted, and
/// the lift is judged against every head. The review's sequence: revision 3 counts FrodoKEM as nothing; a second act
/// on revision 2 (another Owner, a restored copy) counts HQC-5 as nothing; the Owner's revision 4 extends that second
/// head. Before the mend it was judged against the head it extends alone and counted, and FrodoKEM counted again
/// with no act made for the lift. Now it is refused; the act that keeps what both heads counted as nothing counts.
#[test]
fn the_act_that_ends_a_fork_keeps_what_any_head_counted_as_nothing_unless_it_is_made_for_the_lift() {
    use core_decls::setting::ChangeSigner::Owner;
    let revision_2 = next(&Policy::default_of_the_build());
    let frodo = Policy { counted_as_nothing: vec![AlgorithmId::FRODO_KEM_1344_AES], ..next(&revision_2) };
    let hqc = Policy { counted_as_nothing: vec![AlgorithmId::HQC_5], ..next(&revision_2) };
    for head in [&frodo, &hqc] {
        assert_eq!(check(&[revision_2.to_value()], Some(&head.to_value()), Owner), Ok(()), "each head counts by itself");
    }
    let heads = [frodo.to_value(), hqc.to_value()];
    let extends_hqc = next(&hqc);
    assert_eq!(check(&heads, Some(&extends_hqc.to_value()), Owner).unwrap_err().word, words::POLICY_LIFT_NOT_THE_OWNERS_ALONE);
    let mut both = vec![AlgorithmId::FRODO_KEM_1344_AES, AlgorithmId::HQC_5];
    both.sort();
    let keeps_both = Policy { counted_as_nothing: both, ..next(&hqc) };
    assert_eq!(check(&heads, Some(&keeps_both.to_value()), Owner), Ok(()), "the fork ends keeping both");
}

/// The proposal MED: a write of the policy by a signer with standing but no power over the risky key (a member, a
/// machine of the vault, a hosted vault's root once the Owner's key is bound) was kept as a Proposal; a valid
/// tightening became the head, the slot read Pending, and every seal to a public key waited until an Owner's act
/// replaced it. The review's sequence: the Owner's revision 2 counts; a signer with no power writes revision 3 after
/// it. Now that write reads as not there: revision 2 stays in force, Settled, and seals go on.
#[test]
fn a_write_of_the_policy_by_a_signer_with_no_power_over_it_reads_as_not_there() {
    let keys = KeyTable::build_with([(KEY_OWNER, key())], supplied_rules_by_verdict()).expect("the policy's key with the rule judged by verdict");
    let (none_before, no_rows) = (BTreeSet::new(), BTreeMap::new());
    let proofs = ActProofs { decider: Some(Actor::Person(id("owner"))), power_live: true, doubt: Doubt::None, kin: Kin::default() };
    let mut part = SettingPart::new();
    let revision_2 = next(&Policy::default_of_the_build());
    let owners = act("owner's revision 2", &revision_2.to_value(), &[], true);
    let powerless = act("revision 3 by a signer with no power", &next(&revision_2).to_value(), &["owner's revision 2"], false);
    for (act, owner_grants) in [(&owners, &[][..]), (&powerless, &[][..])] {
        let handed = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner: act.by_owner, owner_grants, ancestors: &none_before, rows: &no_rows, rootings_batch: false };
        SettingFold.fold_act_at_line(&mut part, &act.parts, &handed, crate::SIGNATURE_FORMAT).expect("the fold holds the act");
    }
    let read = part.read(&slot(), &keys, &SlotRead::Value(Policy::default_of_the_build().to_value())).expect("a key of the table");
    assert_eq!(read, (SlotRead::Value(revision_2.to_value()), SlotStanding::Settled), "the powerless write is not there: no Pending");
}

/// The conflict MED: under a Conflict only the points EVERY head covers open. The review's sequence: revision 2 puts
/// A@1 (between your machines) under "leaving"; revision 3 closes anyway; a second act on revision 2 makes 3 and 3'
/// the heads; Setting reads revision 2 in force, and A@1 opened again until the Owner ended the fork. The Gate now
/// hands the value of every head beside it (`ReadState::crypto_policy`: Setting's counted values of the heads, as
/// here), and a point a head closed does not open.
#[test]
fn under_a_conflict_a_point_opens_only_where_every_head_covers_it() {
    let to = Keystore::in_memory().receiving_key().unwrap();
    let default = Policy::default_of_the_build();
    let again = || class(two(), A, &[(A, 2, 2)], &[(A, 1, 1)]);
    let window = Policy { classes: [next(&default).classes[0].clone(), again(), again()], ..next(&default) };
    let after = |from: u64| class(two(), A, &[(A, from, 3)], &[]);
    let closed = Policy { classes: [after(1), after(2), after(2)], closes: Some(Close::Anyway), ..next(&window) };
    let beside = next(&window);
    let acts = [act("window", &window.to_value(), &[], true), act("closed", &closed.to_value(), &["window"], true), act("beside", &beside.to_value(), &["window"], true)];
    let forked = machine(&acts.iter().collect::<Vec<_>>());
    let common = policy_read(&forked);
    assert_eq!((&common.value, common.standing), (&window.to_value(), PolicyStanding::Conflict), "the last common value, in conflict");
    let at_1 = seal_for_machine(&PolicyRead::never_changed(), &to, T, b"thing", b"plain").unwrap().sealed().unwrap().into_parts().0;
    let opens = |read: &PolicyRead| at_1.every_capsule_point(&|point| read.reads(CapsuleClass::BetweenYourMachines, point));
    assert_eq!(opens(&common), Some(true), "by the common value alone, A@1 opens again");
    let heads = forked.values_replaced(&slot(), &keys(), &forked.heads(&slot()), &BTreeSet::new()).expect("a key of the table");
    assert_eq!(heads.len(), 2, "the value of each head");
    let with_heads = PolicyRead { heads, ..common };
    assert_eq!(opens(&with_heads), Some(false), "revision 3 closed it: it does not open while the fork stands");
}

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
