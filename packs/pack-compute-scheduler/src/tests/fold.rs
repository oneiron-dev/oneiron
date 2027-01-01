//! The statement of a balance, against the one it was copied from and against a wide count of its own (CS-4).

use super::made_up::near;
use crate::ledger::fold::*;
use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::quote::credit as first;
use proptest::prelude::*;
use std::collections::BTreeMap;

const SCOPE: Scope<'static> = Scope {
    project: "ws-a",
    account: "acct-promo",
    period: "one",
    unit: "usd",
};
const EFFECTS: [&str; 5] = ["e0", "e1", "e2", "e3", "e4"];

#[derive(Clone, Debug)]
struct Book {
    snapshot: Snapshot<'static>,
    policy: Policy,
    now: Moment,
    entries: Vec<Entry<'static>>,
}

fn kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        Just(Kind::Own),
        Just(Kind::Independent),
        Just(Kind::Retained)
    ]
}

fn charge(through: u64) -> impl Strategy<Value = Charge> {
    let vcpus = || prop_oneof![9 => 0u32..4, 1 => Just(u32::MAX)];
    prop_oneof![
        4 => (near(through), near(100)).prop_map(|(at, amount)| Charge::Settled { at: Moment(at), amount }),
        4 => (kind(), near(100), vcpus()).prop_map(|(kind, bound, vcpus)| Charge::Held { kind, bound, vcpus }),
        1 => (kind(), prop::option::weighted(0.8, near(100)), vcpus())
            .prop_map(|(kind, cap, vcpus)| Charge::Unreadable { kind, cap, vcpus }),
    ]
}

fn book() -> impl Strategy<Value = Book> {
    let times = prop_oneof![
        8 => (1_000u64..2_000, 0u64..50, near(900), near(5_000)).prop_map(|(w, lag, age, left)| {
            let as_of = w + lag;
            let now = as_of.saturating_add(age);
            (w, as_of, now, now.saturating_add(left))
        }),
        2 => any::<(u64, u64, u64, u64)>(),
    ];
    let scope = prop_oneof![
        30 => Just(SCOPE),
        1 => Just(Scope { unit: "jpy", ..SCOPE }),
        1 => Just(Scope { account: "acct-other", ..SCOPE }),
    ];
    times.prop_flat_map(move |(through, as_of, now, ends_at)| {
        let entry = (
            scope.clone(),
            prop::sample::select(&EFFECTS[..]),
            charge(through),
        )
            .prop_map(|(scope, effect, charge)| Entry {
                scope,
                effect,
                charge,
            });
        // Some entries stand twice, as a replay tells them.
        let entries = prop::collection::vec((entry, prop::bool::weighted(0.3)), 0..6);
        let bounds = (Just(900u64), near(4_000), near(50), near(1_000));
        (entries, bounds).prop_map(
            move |(entries, (max_age_ms, margin_ms, floor, credit))| Book {
                snapshot: Snapshot {
                    scope: SCOPE,
                    as_of: Moment(as_of),
                    through: Moment(through),
                    ends_at: Moment(ends_at),
                    credit,
                    vcpu_cap: 8,
                },
                policy: Policy {
                    max_age_ms,
                    margin_ms,
                    floor,
                },
                now: Moment(now),
                entries: entries
                    .into_iter()
                    .flat_map(|(one, twice)| vec![one; 1 + usize::from(twice)])
                    .collect(),
            },
        )
    })
}

/// The one it was copied from, asked the same.
fn by_the_first(book: &Book) -> Result<first::Statement, first::Denial> {
    let scope = |s: Scope<'static>| first::Scope {
        project: s.project,
        account: s.account,
        period: s.period,
        unit: s.unit,
    };
    let kind = |kind| match kind {
        Kind::Own => first::Kind::Own,
        Kind::Independent => first::Kind::Independent,
        Kind::Retained => first::Kind::Retained,
    };
    let entry = |one: &Entry<'static>| first::Entry {
        scope: scope(one.scope),
        effect: one.effect,
        charge: match one.charge {
            Charge::Settled { at, amount } => first::Charge::Settled { at, amount },
            Charge::Held {
                kind: k,
                bound,
                vcpus,
            } => first::Charge::Held {
                kind: kind(k),
                bound,
                vcpus,
            },
            Charge::Unreadable {
                kind: k,
                cap,
                vcpus,
            } => first::Charge::Unreadable {
                kind: kind(k),
                cap,
                vcpus,
            },
        },
    };
    let s = &book.snapshot;
    let snapshot = first::Snapshot {
        scope: scope(s.scope),
        as_of: s.as_of,
        through: s.through,
        ends_at: s.ends_at,
        credit: s.credit,
        vcpu_cap: s.vcpu_cap,
    };
    let Policy {
        max_age_ms,
        margin_ms,
        floor,
    } = book.policy;
    let policy = first::Policy {
        max_age_ms,
        margin_ms,
        floor,
        max_span_ms: 1,
    };
    let entries: Vec<_> = book.entries.iter().map(entry).collect();
    first::statement(&snapshot, &entries, policy, book.now)
}

/// The same count in numbers that hold any sum; `None`: it is denied, for one reason or another.
fn by_hand(book: &Book) -> Option<(i128, u128, u128)> {
    let s = &book.snapshot;
    let fresh = book.now >= s.as_of && book.now.0 - s.as_of.0 <= book.policy.max_age_ms;
    let ends = s.ends_at.0 >= book.policy.margin_ms;
    let ours = book.entries.iter().all(|one| one.scope == SCOPE);
    let mut by_effect: BTreeMap<&str, (Option<Charge>, Option<Charge>)> = BTreeMap::new();
    let mut one_word = true;
    for one in &book.entries {
        let (held, settled) = by_effect.entry(one.effect).or_default();
        let slot = if matches!(one.charge, Charge::Settled { .. }) {
            settled
        } else {
            held
        };
        one_word &= slot.is_none_or(|before| before == one.charge);
        *slot = Some(one.charge);
    }
    let (mut spent, mut held, mut vcpus) = (0u128, [0u128; 3], 0u128);
    for (hold, settled) in by_effect.values() {
        match settled.or(*hold)? {
            Charge::Settled { at, amount } => {
                spent += if at > s.through {
                    u128::from(amount)
                } else {
                    0
                }
            }
            Charge::Held {
                kind,
                bound: amount,
                vcpus: v,
            }
            | Charge::Unreadable {
                kind,
                cap: Some(amount),
                vcpus: v,
            } => {
                held[kind as usize] += u128::from(amount);
                vcpus += u128::from(v);
            }
            Charge::Unreadable { cap: None, .. } => return None,
        }
    }
    let owed = spent + held.iter().sum::<u128>();
    let whole = owed + u128::from(book.policy.floor) <= u128::from(u64::MAX)
        && vcpus <= u128::from(u32::MAX);
    let holds = fresh && ends && ours && one_word && whole;
    holds.then(|| {
        (
            i128::from(s.credit) - owed as i128 - i128::from(book.policy.floor),
            spent,
            owed,
        )
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn the_copy_says_what_the_first_says_and_what_a_wide_count_says(book in book(), turn in 0usize..8) {
        let said = statement(&book.snapshot, &book.entries, book.policy, book.now);
        let first = by_the_first(&book);
        prop_assert_eq!(said.as_ref().map_err(|d| format!("{d:?}")).err(), first.as_ref().map_err(|d| format!("{d:?}")).err());
        if let (Ok(a), Ok(b)) = (&said, &first) {
            prop_assert_eq!((a.credit, a.spent, a.committed, a.independent, a.retained, a.floor),
                            (b.credit, b.spent, b.committed, b.independent, b.retained, b.floor));
            prop_assert_eq!((a.free, a.used_vcpus, a.vcpu_cap, a.stop_at), (b.free, b.used_vcpus, b.vcpu_cap, b.stop_at));
        }
        let counted = said.as_ref().ok().map(|s| (s.free, u128::from(s.spent), u128::from(s.owed().unwrap())));
        prop_assert_eq!(counted, by_hand(&book));
        // The order of the entries is no part of it.
        let mut turned = book.entries.clone();
        turned.reverse();
        turned.rotate_left(turn.min(book.entries.len()));
        prop_assert_eq!(statement(&book.snapshot, &turned, book.policy, book.now).ok(), said.ok());
    }

    /// As the reading comes to hold more, what was posted moves into it: less is counted beside it, never more.
    #[test]
    fn a_later_reading_counts_no_charge_twice(book in book(), by in 0u64..3) {
        let later = Snapshot { through: Moment(book.snapshot.through.0.saturating_add(by)), ..book.snapshot };
        let now = statement(&book.snapshot, &book.entries, book.policy, book.now);
        let then = statement(&later, &book.entries, book.policy, book.now);
        if let (Ok(now), Ok(then)) = (now, then) {
            prop_assert!(then.spent <= now.spent);
            prop_assert_eq!(then.free - now.free, i128::from(now.spent) - i128::from(then.spent));
        }
    }
}
