//! The pure parts of an event poll, through the public functions alone: the clock floor, the off switch, overflow
//! and the exact fit of `due_ms`; `fresh_indices` over pages replayed across a history the caller keeps, and an
//! equal key that comes back with a different digest.

use core_pack_api::base::fingerprint::{Id, Purpose};
use pack_tool_connectors::event_page::{Conflict, due_ms, fresh_indices};
use std::collections::{BTreeMap, BTreeSet};

const TEST: Purpose = Purpose::new("tools.event_page_test");

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

#[test]
fn piece() {
    clock_floors_off_overflow_and_exact_fit();
    replay_across_pages();
    equal_key_with_a_different_digest_rejects_the_page();
    every_small_page_against_every_small_history();
}

/// The Owner interval after the anchor, raised to the clock floor when that is longer; a zero interval is off; a
/// moment past `u64::MAX` is none.
fn clock_floors_off_overflow_and_exact_fit() {
    // The interval alone, and clock floors that do not bind: shorter, equal, zero.
    assert_eq!(due_ms(1_000, 60_000, None), Some(61_000));
    assert_eq!(due_ms(1_000, 60_000, Some(30_000)), Some(61_000));
    assert_eq!(due_ms(1_000, 30_000, Some(30_000)), Some(31_000));
    assert_eq!(due_ms(1_000, 60_000, Some(0)), Some(61_000));
    // A clock floor longer than the interval raises it.
    assert_eq!(due_ms(1_000, 5_000, Some(30_000)), Some(31_000));
    // Off: a zero Owner interval is never due, whatever the floor.
    assert_eq!(due_ms(1_000, 0, None), None);
    assert_eq!(due_ms(1_000, 0, Some(30_000)), None);
    // Exact fit: the moment is `u64::MAX` itself, by the interval or by the floor.
    assert_eq!(due_ms(u64::MAX - 60_000, 60_000, None), Some(u64::MAX));
    assert_eq!(
        due_ms(u64::MAX - 30_000, 5_000, Some(30_000)),
        Some(u64::MAX)
    );
    // Overflow: one millisecond past, by the interval or by the floor.
    assert_eq!(due_ms(u64::MAX - 59_999, 60_000, None), None);
    assert_eq!(due_ms(u64::MAX - 29_999, 5_000, Some(30_000)), None);
    assert_eq!(due_ms(u64::MAX, 1, None), None);
    // Around every edge, against a sum that cannot overflow.
    let edges = [
        0,
        1,
        29_999,
        30_000,
        u64::MAX / 2,
        u64::MAX - 30_000,
        u64::MAX - 1,
        u64::MAX,
    ];
    let floors = [
        None,
        Some(0),
        Some(1),
        Some(30_000),
        Some(u64::MAX - 1),
        Some(u64::MAX),
    ];
    for (anchor, every) in edges.into_iter().flat_map(|a| edges.map(|e| (a, e))) {
        for floor in floors {
            let wide = u128::from(anchor) + u128::from(every.max(floor.unwrap_or(0)));
            let expected = if every == 0 {
                None
            } else {
                u64::try_from(wide).ok()
            };
            assert_eq!(
                due_ms(anchor, every, floor),
                expected,
                "due_ms({anchor}, {every}, {floor:?})"
            );
        }
    }
}

/// The history a caller keeps between pages, and the keys `fresh_indices` read of it on the last plan.
#[derive(Default)]
struct History {
    held: BTreeMap<Id, Id>,
    asked: Vec<Id>,
}

impl History {
    fn plan(&mut self, page: &[(Id, Id)]) -> Result<Vec<usize>, Conflict> {
        let (held, asked) = (&self.held, &mut self.asked);
        asked.clear();
        fresh_indices(page, |key| {
            asked.push(key);
            held.get(&key).copied()
        })
    }

    /// What a caller does with a planned page: it keeps the new entries.
    fn keep(&mut self, page: &[(Id, Id)], fresh: &[usize]) {
        self.held.extend(fresh.iter().map(|&index| page[index]));
    }
}

/// Replay across pages: an entry seen before with the same digest, inside the page or on a page before, is
/// suppressed; only the keys a page names are read, each once.
fn replay_across_pages() {
    let (a, b, c) = (id("event a"), id("event b"), id("event c"));
    let (da, db, dc) = (id("content a"), id("content b"), id("content c"));
    let mut history = History::default();

    let first = [(a, da), (b, db), (a, da)];
    let fresh = history
        .plan(&first)
        .expect("a first page holds no conflict");
    assert_eq!(
        fresh,
        [0, 1],
        "the identical repeat of `a` inside the page is suppressed"
    );
    assert_eq!(
        history.asked,
        [a, b],
        "only the keys the page names are read, each once"
    );
    history.keep(&first, &fresh);
    assert!(
        history.plan(&first).unwrap().is_empty(),
        "the same page again is all replay"
    );

    let second = [(b, db), (c, dc), (a, da), (c, dc)];
    let fresh = history.plan(&second).unwrap();
    assert_eq!(fresh, [1], "only `c` is new, at its first entry");
    assert_eq!(history.asked, [b, c, a]);
    history.keep(&second, &fresh);
    assert!(
        history.plan(&second).unwrap().is_empty(),
        "the second page again is all replay"
    );

    assert!(
        history.plan(&[]).unwrap().is_empty(),
        "an empty page plans nothing"
    );
    assert!(history.asked.is_empty(), "and reads nothing");

    let same = id("the same content");
    let twins = [(id("event d"), same), (id("event e"), same)];
    assert_eq!(
        history.plan(&twins).unwrap(),
        [0, 1],
        "two keys with one digest are two occurrences"
    );
}

/// An equal key with a different digest, against the prior history or against an earlier entry of the same
/// page, rejects the entire page: no index of it is planned.
fn equal_key_with_a_different_digest_rejects_the_page() {
    let (a, b, c) = (id("event a"), id("event b"), id("event c"));
    let (da, db, dc) = (id("content a"), id("content b"), id("content c"));
    let changed = id("changed content");
    let mut history = History::default();
    history.held.insert(a, da);

    // Against the prior history: the new `c` before it is rejected with the page.
    let against_prior = history.plan(&[(c, dc), (a, changed)]);
    assert_eq!(against_prior, rejected(1, a, da, changed));
    // Against an earlier entry of the same page.
    let inside_the_page = history.plan(&[(b, db), (c, dc), (b, changed)]);
    assert_eq!(inside_the_page, rejected(2, b, db, changed));
    // After an identical replay of the key in the page, and before one.
    let after_a_replay = history.plan(&[(a, da), (a, changed)]);
    assert_eq!(after_a_replay, rejected(1, a, da, changed));
    let changed_first = history.plan(&[(a, changed), (a, da)]);
    assert_eq!(changed_first, rejected(0, a, da, changed));

    let shown = format!("{:?}", against_prior.unwrap_err());
    assert!(shown.starts_with("Conflict"), "{shown}");
    let without_the_change = history.plan(&[(c, dc), (a, da)]);
    assert_eq!(
        without_the_change.unwrap(),
        [0],
        "the history was only read"
    );
}

/// The whole page rejected at the entry `index`, whose `key` holds `held` and is offered `offered`.
fn rejected(index: usize, key: Id, held: Id, offered: Id) -> Result<Vec<usize>, Conflict> {
    Err(Conflict {
        index,
        key,
        held,
        offered,
    })
}

/// Every page of up to four entries over three keys and two digests, against each of the 27 histories of those
/// keys: the plan is the rule read naively, only the keys the page names are read, and each of them once.
fn every_small_page_against_every_small_history() {
    let keys = [id("key 0"), id("key 1"), id("key 2")];
    let digests = [id("digest 0"), id("digest 1")];
    let entries: Vec<(Id, Id)> = keys.iter().flat_map(|&k| digests.map(|d| (k, d))).collect();
    let mut pages = vec![Vec::new()];
    let mut longest = vec![Vec::new()];
    for _ in 0..4 {
        longest = longest
            .iter()
            .flat_map(|page| entries.iter().map(move |&e| extended(page, e)))
            .collect();
        pages.extend(longest.iter().cloned());
    }
    // Each key is unseen, or held with one of the two digests.
    let histories = (0..27usize).map(|choice| {
        let pick = |place: usize| choice / 3usize.pow(place as u32) % 3;
        let held = keys
            .iter()
            .enumerate()
            .filter(|&(place, _)| pick(place) > 0);
        held.map(|(place, &key)| (key, digests[pick(place) - 1]))
            .collect::<BTreeMap<Id, Id>>()
    });
    for held in histories {
        for page in &pages {
            let mut asked = Vec::new();
            let planned = fresh_indices(page, |key| {
                asked.push(key);
                held.get(&key).copied()
            });
            assert_eq!(
                planned,
                by_the_rule(page, &held),
                "{page:?} against {held:?}"
            );
            let named = |key: &Id| page.iter().any(|(named, _)| named == key);
            assert!(
                asked.iter().all(named),
                "only the named keys are read: {asked:?} for {page:?}"
            );
            let distinct = asked.iter().collect::<BTreeSet<_>>().len();
            assert_eq!(
                distinct,
                asked.len(),
                "each key is read at most once: {asked:?}"
            );
        }
    }
}

fn extended(page: &[(Id, Id)], entry: (Id, Id)) -> Vec<(Id, Id)> {
    let mut longer = page.to_vec();
    longer.push(entry);
    longer
}

/// The rule read naively: an entry conflicts when the history or an earlier entry of the page gives its key a
/// different digest, and the first such entry rejects the page; otherwise an entry is new when neither holds
/// its key.
fn by_the_rule(page: &[(Id, Id)], held: &BTreeMap<Id, Id>) -> Result<Vec<usize>, Conflict> {
    let mut fresh = Vec::new();
    for (index, &(key, offered)) in page.iter().enumerate() {
        let earlier = page[..index]
            .iter()
            .filter(|(k, _)| *k == key)
            .map(|&(_, d)| d);
        let before: Vec<Id> = held.get(&key).copied().into_iter().chain(earlier).collect();
        if let Some(&other) = before.iter().find(|&&d| d != offered) {
            return Err(Conflict {
                index,
                key,
                held: other,
                offered,
            });
        }
        if before.is_empty() {
            fresh.push(index);
        }
    }
    Ok(fresh)
}
