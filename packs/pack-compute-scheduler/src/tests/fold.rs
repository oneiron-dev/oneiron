//! What a balance owes, against the count it was copied from and against a wide count of its own (CS-4).

use super::made_up::near;
use crate::ledger::fold::*;
use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::quote::credit as first;
use proptest::prelude::*;
use std::collections::BTreeMap;

const EFFECTS: [&str; 5] = ["e0", "e1", "e2", "e3", "e4"];

#[derive(Clone, Debug)]
struct Book {
    as_of: Moment,
    through: Moment,
    max_age_ms: u64,
    now: Moment,
    entries: Vec<(&'static str, Charge)>,
}

impl Book {
    fn statement(&self, entries: &[(&str, Charge)], through: Moment) -> Result<Statement, Denial> {
        statement((self.as_of, through), entries, self.max_age_ms, self.now)
    }
}

fn kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        Just(Kind::Own),
        Just(Kind::Independent),
        Just(Kind::Retained)
    ]
}

fn charge(through: u64) -> impl Strategy<Value = Charge> {
    prop_oneof![
        4 => (near(through), near(100)).prop_map(|(at, amount)| Charge::Settled { at: Moment(at), amount }),
        4 => (kind(), near(100)).prop_map(|(kind, bound)| Charge::Held { kind, bound }),
        1 => (kind(), prop::option::weighted(0.8, near(100))).prop_map(|(kind, cap)| Charge::Unreadable { kind, cap }),
    ]
}

fn book() -> impl Strategy<Value = Book> {
    let times = prop_oneof![
        8 => (1_000u64..2_000, 0u64..50, near(900)).prop_map(|(w, lag, age)| (w, w + lag, (w + lag).saturating_add(age))),
        2 => any::<(u64, u64, u64)>(),
    ];
    times.prop_flat_map(move |(through, as_of, now)| {
        let entry = (prop::sample::select(&EFFECTS[..]), charge(through));
        // Some entries stand twice, as a replay tells them.
        let entries = prop::collection::vec((entry, prop::bool::weighted(0.3)), 0..6);
        entries.prop_map(move |entries| Book {
            as_of: Moment(as_of),
            through: Moment(through),
            max_age_ms: 900,
            now: Moment(now),
            entries: entries
                .into_iter()
                .flat_map(|(one, twice)| vec![one; 1 + usize::from(twice)])
                .collect(),
        })
    })
}

/// The one it was copied from, asked the same: of one balance, with no floor and nothing to count beside.
fn by_the_first(book: &Book) -> Result<first::Statement, first::Denial> {
    let scope = first::Scope {
        project: "ws-a",
        account: "acct-promo",
        period: "one",
        unit: "usd",
    };
    let of = |kind| match kind {
        Kind::Own => first::Kind::Own,
        Kind::Independent => first::Kind::Independent,
        Kind::Retained => first::Kind::Retained,
    };
    let entry = |(effect, charge): &(&'static str, Charge)| first::Entry {
        scope,
        effect,
        charge: match *charge {
            Charge::Settled { at, amount } => first::Charge::Settled { at, amount },
            Charge::Held { kind, bound } => first::Charge::Held {
                kind: of(kind),
                bound,
                vcpus: 0,
            },
            Charge::Unreadable { kind, cap } => first::Charge::Unreadable {
                kind: of(kind),
                cap,
                vcpus: 0,
            },
        },
    };
    let snapshot = first::Snapshot {
        scope,
        as_of: book.as_of,
        through: book.through,
        ends_at: Moment(u64::MAX),
        credit: 0,
        vcpu_cap: 8,
    };
    let policy = first::Policy {
        max_age_ms: book.max_age_ms,
        margin_ms: 0,
        floor: 0,
        max_span_ms: 1,
    };
    let entries: Vec<_> = book.entries.iter().map(entry).collect();
    first::statement(&snapshot, &entries, policy, book.now)
}

/// The same count in numbers that hold any sum; `None`: it is denied, for one reason or another.
fn by_hand(book: &Book) -> Option<(u128, u128)> {
    let fresh = book.now >= book.as_of && book.now.0 - book.as_of.0 <= book.max_age_ms;
    let mut by_effect: BTreeMap<&str, (Option<Charge>, Option<Charge>)> = BTreeMap::new();
    let mut one_word = true;
    for (effect, charge) in &book.entries {
        let (held, settled) = by_effect.entry(effect).or_default();
        let slot = if matches!(charge, Charge::Settled { .. }) {
            settled
        } else {
            held
        };
        one_word &= slot.is_none_or(|before| before == *charge);
        *slot = Some(*charge);
    }
    let (mut spent, mut held) = (0u128, 0u128);
    for (hold, settled) in by_effect.values() {
        match settled.or(*hold)? {
            Charge::Settled { at, amount } if at > book.through => spent += u128::from(amount),
            Charge::Settled { .. } => {}
            Charge::Held { bound: amount, .. }
            | Charge::Unreadable {
                cap: Some(amount), ..
            } => held += u128::from(amount),
            Charge::Unreadable { cap: None, .. } => return None,
        }
    }
    let owed = spent + held;
    (fresh && one_word && owed <= u128::from(u64::MAX)).then_some((spent, owed))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn the_copy_says_what_the_first_says_and_what_a_wide_count_says(book in book(), turn in 0usize..8) {
        let said = book.statement(&book.entries, book.through);
        let first = by_the_first(&book);
        // A denial is the same one on both sides.
        prop_assert_eq!(
            said.as_ref().map_err(|d| format!("{d:?}")).err(),
            first.as_ref().map_err(|d| format!("{d:?}")).err()
        );
        if let (Ok(a), Ok(b)) = (&said, &first) {
            prop_assert_eq!(
                (a.spent, a.committed, a.independent, a.retained),
                (b.spent, b.committed, b.independent, b.retained)
            );
            prop_assert_eq!(i128::from(a.owed().unwrap()), -b.free);
        }
        let counted = said
            .as_ref()
            .ok()
            .map(|s| (u128::from(s.spent), u128::from(s.owed().unwrap())));
        prop_assert_eq!(counted, by_hand(&book));
        // The order of the entries is no part of it.
        let mut turned = book.entries.clone();
        turned.reverse();
        turned.rotate_left(turn.min(book.entries.len()));
        prop_assert_eq!(book.statement(&turned, book.through), said);
    }

    /// As the reading comes to hold more, what was posted moves into it: less is counted beside it, never more.
    #[test]
    fn a_later_reading_counts_no_charge_twice(book in book(), by in 0u64..3) {
        let now = book.statement(&book.entries, book.through);
        let then = book.statement(&book.entries, Moment(book.through.0.saturating_add(by)));
        if let (Ok(now), Ok(then)) = (now, then) {
            prop_assert!(then.spent <= now.spent);
            prop_assert_eq!(now.owed().unwrap() - then.owed().unwrap(), now.spent - then.spent);
        }
    }
}
