use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{AskId, CountedOnceYes, OnceYes, OnceYesPart, words};
use core_grant::Reach;
use core_people::PersonId;
use proptest::prelude::*;
use proptest::test_runner::TestCaseResult;

const PURPOSE: Purpose = Purpose::new("test.policy_once_yes_packet");

fn id(label: &str, n: u64) -> Id {
    Id::of(PURPOSE, &[label.as_bytes(), &n.to_be_bytes()])
}

fn packet(slot: u64) -> CountedOnceYes {
    let tag = slot.to_be_bytes();
    CountedOnceYes {
        act: id("act", slot),
        approver: PersonId::of(&[b"approver", &tag]),
        approver_is_owner: slot % 2 == 0,
        approver_step_up: slot % 3 == 0,
        spent_by: None,
        yes: OnceYes {
            ask: AskId::of(&[b"ask", &tag]),
            held_act: id("held", slot),
            effect: id("effect", slot),
            requester: PersonId::of(&[b"requester", &tag]),
            verb: Name::new("test.policy_verb"),
            power: Name::new("test.policy_power"),
            opening_key: None,
            reach: Reach::Vault,
            target_digest: id("target", slot),
            program: false,
        },
    }
}

fn record(part: &mut OnceYesPart, entry: &CountedOnceYes) -> Result<(), Refusal> {
    part.record(
        entry.act, entry.approver, entry.approver_is_owner, entry.approver_step_up, entry.yes.clone(),
    )
}

fn populated(count: u64) -> Result<OnceYesPart, TestCaseError> {
    let mut part = OnceYesPart::default();
    for slot in 0..count {
        prop_assert!(record(&mut part, &packet(slot)).is_ok());
    }
    Ok(part)
}

fn check_indexes(part: &OnceYesPart, entry: &CountedOnceYes) -> TestCaseResult {
    prop_assert_eq!(part.get(&entry.act), Some(entry));
    prop_assert_eq!(part.for_ask(&entry.yes.ask), Some(entry));
    prop_assert_eq!(part.for_held(&entry.yes.held_act), Some(entry));
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Record(u64),
    Spend(u64, u64),
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0u64..6).prop_map(Op::Record),
        (0u64..6, 0u64..4).prop_map(|(slot, tag)| Op::Spend(slot, tag)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn distinct_records_agree_across_all_three_indexes(count in 1u64..13) {
        let part = populated(count)?;
        let mut expected: Vec<_> = (0..count).map(packet).collect();
        expected.sort_by_key(|entry| entry.act);
        prop_assert!(part.all().eq(expected.iter()));
        for entry in &expected {
            check_indexes(&part, entry)?;
        }
    }

    #[test]
    fn clashing_records_are_refused_and_change_nothing(base in 0u64..1000, other in 0u64..1000) {
        prop_assume!(base != other);
        for opening in [false, true] {
            let mut original = packet(base);
            let mut second = packet(other);
            if opening {
                for e in [&mut original, &mut second] {
                    e.approver = PersonId(id("owner", 0));
                    e.approver_is_owner = true;
                    e.approver_step_up = true;
                    e.yes.requester = PersonId(id("agent", 0));
                    e.yes.verb = Name::new("scope.add_to_room");
                    e.yes.power = Name::new("setting.key.scope.owner_open.add_to_room");
                    e.yes.opening_key = Some(Name::new("scope.owner_open.add_to_room"));
                }
            }
            let mut part = OnceYesPart::default();
            prop_assert!(record(&mut part, &original).is_ok());
            let before = part.clone();
            let mut same_act = second.clone();
            same_act.act = original.act;
            let mut same_ask = second.clone();
            same_ask.yes.ask = original.yes.ask;
            let mut same_held = second;
            same_held.yes.held_act = original.yes.held_act;
            if !opening {
                same_ask.yes = OnceYes { held_act: id("held-other", other), ..original.yes.clone() };
                same_held.yes = OnceYes { ask: same_held.yes.ask, ..original.yes.clone() };
                same_act.approver_is_owner = true;
                same_act.approver_step_up = false;
                same_ask.approver_is_owner = false;
                same_ask.approver_step_up = true;
                same_held.approver_is_owner = false;
                same_held.approver_step_up = false;
            }
            for clash in [&same_act, &same_ask, &same_held, &original] {
                prop_assert_eq!(record(&mut part, clash).unwrap_err().word, words::ALREADY_SETTLED);
                prop_assert_eq!(&part, &before);
            }
            let same = |e: &CountedOnceYes| e.yes == original.yes;
            prop_assert_eq!(part.find_unspent(|_| true), Some(original.act));
            prop_assert_eq!(part.find_unspent(same), Some(original.act));
            let first = id("target", 1);
            prop_assert!(part.spend(original.act, first));
            prop_assert!(!part.spend(original.act, id("target", 2)));
            prop_assert_eq!(part.find_unspent(same), None);
            check_indexes(&part, &CountedOnceYes { spent_by: Some(first), ..original })?;
        }
    }

    #[test]
    fn first_spender_wins_and_unknown_spend_changes_nothing(
        (count, victim) in (2u64..10).prop_flat_map(|n| (Just(n), 0..n)),
        seed in any::<u64>(),
    ) {
        let mut part = populated(count)?;
        let first = id("spender-one", seed);
        let second = id("spender-two", seed);
        let before = part.clone();
        prop_assert!(!part.spend(id("unknown-act", seed), first));
        prop_assert_eq!(&part, &before);
        let entry = CountedOnceYes { spent_by: Some(first), ..packet(victim) };
        prop_assert!(part.spend(entry.act, first));
        check_indexes(&part, &entry)?;
        prop_assert!(!part.spend(entry.act, second));
        check_indexes(&part, &entry)?;
        prop_assert_ne!(part.find_unspent(|_| true), Some(entry.act));
        prop_assert!(part.spend(id("act", (victim + 1) % count), second));
    }

    #[test]
    fn find_unspent_is_smallest_unspent_matching_entry(count in 1u64..13) {
        let mut part = populated(count)?;
        let mut owners: Vec<_> = (0..count).step_by(2).map(|slot| id("act", slot)).collect();
        owners.sort();
        prop_assert_eq!(part.find_unspent(|_| false), None);
        for act in owners {
            prop_assert_eq!(part.find_unspent(|e| e.approver_is_owner), Some(act));
            prop_assert!(part.spend(act, id("spender", 7)));
        }
        prop_assert_eq!(part.find_unspent(|e| e.approver_is_owner), None);
    }

    #[test]
    fn retry_history_matches_oracle(ops in proptest::collection::vec(op_strategy(), 0..48)) {
        let mut part = OnceYesPart::default();
        let mut history: Vec<CountedOnceYes> = Vec::new();
        for op in ops {
            match op {
                Op::Record(slot) => {
                    let next = packet(slot);
                    let result = record(&mut part, &next);
                    if history.iter().any(|e| e.act == next.act ||
                        e.yes.ask == next.yes.ask || e.yes.held_act == next.yes.held_act)
                    {
                        prop_assert_eq!(result.unwrap_err().word, words::ALREADY_SETTLED);
                    } else {
                        prop_assert!(result.is_ok());
                        history.push(next);
                        history.sort_by_key(|e| e.act);
                    }
                }
                Op::Spend(slot, tag) => {
                    let act = id("act", slot);
                    let spender = id("spender-tag", tag);
                    let pending = history.iter_mut().find(|e| e.act == act && e.spent_by.is_none());
                    prop_assert_eq!(part.spend(act, spender), pending.is_some());
                    if let Some(e) = pending {
                        e.spent_by = Some(spender);
                    }
                }
            }
            prop_assert!(part.all().eq(history.iter()), "after {:?}", op);
            for entry in &history {
                check_indexes(&part, entry)?;
            }
        }
    }
}
