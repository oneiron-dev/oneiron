//! Ready to drop property tests for current check-in once-yes behaviour.
//!
//! Property-based tests for OnceYesPart record/spend/index/oracle invariants.
//!
//! These tests pin behaviour that exists today in core-checkin. They do not
//! claim a policy var, a counter, or a combinator language, because no such
//! public API exists in the inspected tree. The surface under test is the
//! pure counted once-yes state: record at most once per act, ask, and held
//! act, then spend at most once, with every index agreeing after retries,
//! clashes, and unknown spends.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{AskId, OnceYes, OnceYesPart};
use core_grant::Reach;
use core_people::PersonId;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

const PURPOSE: Purpose = Purpose::new("test.policy_once_yes_packet");

fn id(label: &str, n: u64) -> Id {
    let b = n.to_be_bytes();
    Id::of(PURPOSE, &[label.as_bytes(), &b])
}

fn ask_id(n: u64) -> AskId {
    let b = n.to_be_bytes();
    AskId::of(&[b"ask", &b])
}

fn person(label: &str, n: u64) -> PersonId {
    let b = n.to_be_bytes();
    PersonId::of(&[label.as_bytes(), &b])
}

fn act_for(slot: u64) -> Id {
    id("act", slot)
}

fn approver_for(slot: u64) -> PersonId {
    person("approver", slot)
}

fn yes_for(slot: u64) -> OnceYes {
    OnceYes {
        ask: ask_id(slot),
        held_act: id("held", slot),
        effect: id("effect", slot),
        requester: person("requester", slot),
        verb: Name::new("test.policy_verb"),
        power: Name::new("test.policy_power"),
        opening_key: None,
        reach: Reach::Vault,
        target_digest: id("target", slot),
        program: false,
    }
}

fn record_slot(part: &mut OnceYesPart, slot: u64) -> Result<(), Refusal> {
    part.record(
        act_for(slot),
        approver_for(slot),
        slot % 2 == 0,
        slot % 3 == 0,
        yes_for(slot),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Snap {
    act: Id,
    ask: AskId,
    held: Id,
    approver: PersonId,
    owner: bool,
    step_up: bool,
    spent_by: Option<Id>,
}

fn snap(part: &OnceYesPart) -> Vec<Snap> {
    part.all()
        .map(|e| Snap {
            act: e.act,
            ask: e.yes.ask,
            held: e.yes.held_act,
            approver: e.approver,
            owner: e.approver_is_owner,
            step_up: e.approver_step_up,
            spent_by: e.spent_by,
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Record(u64),
    Spend(u64, u64),
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0u64..6).prop_map(Op::Record),
        ((0u64..6), (0u64..4)).prop_map(|(slot, tag)| Op::Spend(slot, tag)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Distinct acts, asks, and held acts all record, and the three
    /// indexes plus the act order agree on every entry.
    #[test]
    fn distinct_records_agree_across_all_three_indexes(count in 1usize..13) {
        let mut part = OnceYesPart::default();
        for raw in 0..count {
            let slot = raw as u64;
            prop_assert!(record_slot(&mut part, slot).is_ok());
        }
        prop_assert_eq!(part.all().count(), count);
        for raw in 0..count {
            let slot = raw as u64;
            let act = act_for(slot);
            let by_act_found = part.get(&act);
            prop_assert!(by_act_found.is_some(), "get must find a recorded act");
            let by_act = by_act_found.unwrap();
            prop_assert_eq!(by_act.yes.ask, ask_id(slot));
            prop_assert_eq!(by_act.yes.held_act, id("held", slot));
            prop_assert_eq!(by_act.approver, approver_for(slot));
            prop_assert_eq!(by_act.approver_is_owner, slot % 2 == 0);
            prop_assert_eq!(by_act.approver_step_up, slot % 3 == 0);
            prop_assert_eq!(by_act.spent_by, None);
            prop_assert_eq!(part.for_ask(&ask_id(slot)).map(|e| e.act), Some(act));
            prop_assert_eq!(part.for_held(&id("held", slot)).map(|e| e.act), Some(act));
        }
        let acts: Vec<Id> = part.all().map(|e| e.act).collect();
        let mut sorted = acts.clone();
        sorted.sort();
        prop_assert_eq!(acts, sorted, "all must walk acts in id order");
    }

    /// A clash on any one of act, ask, or held act is refused with the
    /// already-settled word, and the state before the clash is unchanged.
    /// An exact replay of the same record is refused the same way. This
    /// pins current behaviour: the pure API does not return the prior
    /// record as a success.
    #[test]
    fn clashing_records_are_refused_and_change_nothing(
        base in 0u64..1000,
        other in 0u64..1000,
    ) {
        prop_assume!(base != other);
        let mut part = OnceYesPart::default();
        prop_assert!(record_slot(&mut part, base).is_ok());
        let before = snap(&part);

        let clash_act = part.record(
            act_for(base),
            approver_for(other),
            true,
            false,
            yes_for(other),
        );
        prop_assert_eq!(
            clash_act.unwrap_err().word,
            core_checkin::words::ALREADY_SETTLED
        );
        prop_assert_eq!(snap(&part), before.clone());

        let mut same_ask = yes_for(base);
        same_ask.held_act = id("held-other", other);
        let clash_ask = part.record(act_for(other), approver_for(other), false, true, same_ask);
        prop_assert_eq!(
            clash_ask.unwrap_err().word,
            core_checkin::words::ALREADY_SETTLED
        );
        prop_assert_eq!(snap(&part), before.clone());

        let mut same_held = yes_for(base);
        same_held.ask = ask_id(other);
        let clash_held = part.record(act_for(other), approver_for(other), false, false, same_held);
        prop_assert_eq!(
            clash_held.unwrap_err().word,
            core_checkin::words::ALREADY_SETTLED
        );
        prop_assert_eq!(snap(&part), before.clone());

        let replay = record_slot(&mut part, base);
        prop_assert_eq!(
            replay.unwrap_err().word,
            core_checkin::words::ALREADY_SETTLED
        );
        prop_assert_eq!(snap(&part), before);
        prop_assert_eq!(part.find_unspent(|_| true), Some(act_for(base)));
    }

    /// The first spender wins. A second spend, by any spender, fails and
    /// leaves the first spender in place. Spending an unknown act fails
    /// and changes nothing. Other entries stay spendable.
    #[test]
    fn first_spender_wins_and_unknown_spend_changes_nothing(
        count in 2usize..10,
        victim_raw in 0usize..10,
        seed in any::<u64>(),
    ) {
        prop_assume!(victim_raw < count);
        let mut part = OnceYesPart::default();
        for raw in 0..count {
            prop_assert!(record_slot(&mut part, raw as u64).is_ok());
        }
        let victim = act_for(victim_raw as u64);
        let spender_one = id("spender-one", seed);
        let spender_two = id("spender-two", seed);

        let before = snap(&part);
        prop_assert!(!part.spend(id("unknown-act", seed), spender_one));
        prop_assert_eq!(snap(&part), before);

        prop_assert!(part.spend(victim, spender_one));
        prop_assert_eq!(part.get(&victim).and_then(|e| e.spent_by), Some(spender_one));
        prop_assert_eq!(
            part.for_ask(&ask_id(victim_raw as u64)).and_then(|e| e.spent_by),
            Some(spender_one)
        );
        prop_assert_eq!(
            part.for_held(&id("held", victim_raw as u64)).and_then(|e| e.spent_by),
            Some(spender_one)
        );

        prop_assert!(!part.spend(victim, spender_two));
        prop_assert_eq!(part.get(&victim).and_then(|e| e.spent_by), Some(spender_one));
        prop_assert_ne!(part.find_unspent(|_| true), Some(victim));

        let other_raw = (victim_raw + 1) % count;
        prop_assert!(part.spend(act_for(other_raw as u64), spender_two));
    }

    /// find_unspent returns the smallest act id among unspent entries
    /// that satisfy the predicate, and moves on after that entry is spent.
    #[test]
    fn find_unspent_is_smallest_unspent_matching_entry(count in 1usize..13) {
        let mut part = OnceYesPart::default();
        for raw in 0..count {
            prop_assert!(record_slot(&mut part, raw as u64).is_ok());
        }
        let owner_acts: Vec<Id> = (0..count as u64)
            .filter(|slot| slot % 2 == 0)
            .map(act_for)
            .collect();
        let expected_first = owner_acts.iter().copied().min();
        prop_assert_eq!(part.find_unspent(|e| e.approver_is_owner), expected_first);
        prop_assert_eq!(part.find_unspent(|_| false), None);

        if let Some(first) = expected_first {
            prop_assert!(part.spend(first, id("spender", 7)));
            let expected_next = owner_acts
                .iter()
                .copied()
                .filter(|act| *act != first)
                .min();
            prop_assert_eq!(part.find_unspent(|e| e.approver_is_owner), expected_next);
        }
    }

    /// A whole retry history matches a small oracle that mirrors the
    /// current rules: record succeeds only when act, ask, and held act
    /// are all unseen, spend succeeds only when known and unspent, and
    /// failed operations change nothing.
    #[test]
    fn retry_history_matches_oracle(ops in proptest::collection::vec(op_strategy(), 0..48)) {
        let mut part = OnceYesPart::default();
        let mut oracle: BTreeMap<Id, Snap> = BTreeMap::new();
        let mut asks: BTreeSet<AskId> = BTreeSet::new();
        let mut helds: BTreeSet<Id> = BTreeSet::new();

        for op in ops {
            match op {
                Op::Record(slot) => {
                    let act = act_for(slot);
                    let ask = ask_id(slot);
                    let held = id("held", slot);
                    let expected_ok = !oracle.contains_key(&act)
                        && !asks.contains(&ask)
                        && !helds.contains(&held);
                    let got = record_slot(&mut part, slot);
                    prop_assert_eq!(got.is_ok(), expected_ok);
                    if expected_ok {
                        oracle.insert(
                            act,
                            Snap {
                                act,
                                ask,
                                held,
                                approver: approver_for(slot),
                                owner: slot % 2 == 0,
                                step_up: slot % 3 == 0,
                                spent_by: None,
                            },
                        );
                        asks.insert(ask);
                        helds.insert(held);
                    } else {
                        prop_assert_eq!(
                            got.unwrap_err().word,
                            core_checkin::words::ALREADY_SETTLED
                        );
                    }
                }
                Op::Spend(slot, tag) => {
                    let act = act_for(slot);
                    let spender = id("spender-tag", tag);
                    let expected = oracle
                        .get(&act)
                        .is_some_and(|entry| entry.spent_by.is_none());
                    let got = part.spend(act, spender);
                    prop_assert_eq!(got, expected);
                    if expected {
                        if let Some(entry) = oracle.get_mut(&act) {
                            entry.spent_by = Some(spender);
                        }
                    }
                }
            }
            let expected_state: Vec<Snap> = oracle.values().copied().collect();
            prop_assert_eq!(snap(&part), expected_state);
        }

        for entry in oracle.values() {
            prop_assert_eq!(part.get(&entry.act).and_then(|e| e.spent_by), entry.spent_by);
            prop_assert_eq!(
                part.for_ask(&entry.ask).and_then(|e| e.spent_by),
                entry.spent_by
            );
            prop_assert_eq!(
                part.for_held(&entry.held).and_then(|e| e.spent_by),
                entry.spent_by
            );
        }
    }
}
