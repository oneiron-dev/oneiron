use super::*;

#[test]
fn an_act_that_asks_a_line_its_own_signature_does_not_meet_is_refused() {
    use core_decls::setting::ChangeSigner::Owner;
    let asks = Policy {
        signed_as: 2,
        ..Policy::default_of_the_build().next_revision()
    };
    assert_eq!(
        check_at_line(&[], Some(&asks.to_value()), Owner.signed_in(1))
            .unwrap_err()
            .word,
        words::POLICY_LINE_ABOVE_ITS_OWN
    );
    assert_eq!(
        check_at_line(&[], Some(&asks.to_value()), Owner.signed_in(2)),
        Ok(())
    );
    for signed_as in [1, 2] {
        let then = Policy { signed_as, ..asks.next_revision() };
        let line = Owner.signed_in(2);
        assert_eq!(check_at_line(&[asks.to_value()], Some(&then.to_value()), line), Ok(()));
    }
}

#[test]
fn the_act_that_ends_a_fork_keeps_what_any_head_counted_as_nothing_unless_it_is_made_for_the_lift()
{
    use core_decls::setting::ChangeSigner::Owner;
    let revision_2 = Policy::default_of_the_build().next_revision();
    let frodo = Policy {
        counted_as_nothing: vec![AlgorithmId::FRODO_KEM_1344_AES],
        ..revision_2.next_revision()
    };
    let hqc = Policy {
        counted_as_nothing: vec![AlgorithmId::HQC_5],
        ..revision_2.next_revision()
    };
    for head in [&frodo, &hqc] {
        assert_eq!(
            check(&[revision_2.to_value()], Some(&head.to_value()), Owner),
            Ok(()),
            "each head counts by itself"
        );
    }
    let heads = [frodo.to_value(), hqc.to_value()];
    let extends_hqc = hqc.next_revision();
    assert_eq!(
        check(&heads, Some(&extends_hqc.to_value()), Owner)
            .unwrap_err()
            .word,
        words::POLICY_LIFT_NOT_THE_OWNERS_ALONE
    );
    let mut both = vec![AlgorithmId::FRODO_KEM_1344_AES, AlgorithmId::HQC_5];
    both.sort();
    let keeps_both = Policy {
        counted_as_nothing: both,
        ..hqc.next_revision()
    };
    assert_eq!(
        check(&heads, Some(&keeps_both.to_value()), Owner),
        Ok(()),
        "the fork ends keeping both"
    );
}

#[test]
fn under_a_conflict_a_point_opens_only_where_every_head_covers_it() {
    let to = Keystore::in_memory().receiving_key().unwrap();
    let window = rewrap_window();
    let closed = end_rewrap(&window);
    let beside = window.next_revision();
    let acts = [
        act("window", &window.to_value(), &[], true),
        act("closed", &closed.to_value(), &["window"], true),
        act("beside", &beside.to_value(), &["window"], true),
    ];
    let forked = machine(&acts.iter().collect::<Vec<_>>());
    let common = policy_read(&forked);
    assert_eq!(
        (&common.value, common.standing),
        (&window.to_value(), PolicyStanding::Conflict),
        "the last common value, in conflict"
    );
    let at_1 = seal_for_machine(&PolicyRead::never_changed(), &to, T, b"thing", b"plain")
        .unwrap()
        .sealed()
        .unwrap()
        .into_parts()
        .0;
    let opens = |read: &PolicyRead| {
        at_1.every_capsule_point(&|point| read.reads(CapsuleClass::BetweenYourMachines, point))
    };
    assert_eq!(
        opens(&common),
        Some(true),
        "by the common value alone, A@1 opens again"
    );
    let heads = forked
        .values_replaced(&slot(), &keys(), &forked.heads(&slot()), &BTreeSet::new())
        .expect("a key of the table");
    assert_eq!(heads.len(), 2, "the value of each head");
    let with_heads = PolicyRead { heads, ..common };
    assert_eq!(
        opens(&with_heads),
        Some(false),
        "revision 3 closed it: it does not open while the fork stands"
    );
}
#[test]
fn an_act_beside_a_raise_that_meets_a_lower_line_reads_as_not_there_while_they_stand_apart() {
    let keys = KeyTable::build_with([(KEY_OWNER, key())], supplied_rules_by_verdict()).expect("the policy's key with the rule judged by verdict");
    let (none_before, no_rows) = (BTreeSet::new(), BTreeMap::new());
    let proofs = ActProofs { decider: Some(Actor::Person(id("owner"))), power_live: true, doubt: Doubt::None, kin: Kin::default() };
    let handed = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner: true, owner_grants: &[], ancestors: &none_before, rows: &no_rows, rootings_batch: false };
    let revision_1 = Policy::default_of_the_build();
    let raise = Policy { signed_as: 2, ..revision_1.next_revision() };
    let raised = act("the raise", &raise.to_value(), &[], true);
    let beside = act("beside, at line 1", &revision_1.next_revision().to_value(), &[], true);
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
    let below = act("an act at line 1 after both", &raise.next_revision().to_value(), &["the raise", "beside, at line 1"], true);
    SettingFold.fold_act_at_lines(&mut part, &below.parts, &handed_after, 1, 1).expect("the fold holds the act");
    assert_eq!(read(&part), (SlotRead::Value(raise.to_value()), SlotStanding::Settled), "a line-1 act after both: still no fork");
    let ends = act("the Owner's act after both", &raise.next_revision().to_value(), &["the raise", "beside, at line 1"], true);
    SettingFold.fold_act_at_lines(&mut part, &ends.parts, &handed_after, 2, 2).expect("the fold holds the act");
    assert_eq!(read(&part), (SlotRead::Value(raise.next_revision().to_value()), SlotStanding::Settled), "the Owner's act after both ends it at the higher line");
}

#[test]
fn a_close_names_its_drops_in_grammar_2_and_a_value_with_none_keeps_grammar_1() {
    let catalogue = crate::rule::catalogue_facts();
    let closed = Policy { closes: Some(Close::Anyway), ..Policy::default_of_the_build().next_revision() };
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
