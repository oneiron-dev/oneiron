//! The pure parts of an event poll: when the next one is due, and which entries of a page are new.

use core_pack_api::base::fingerprint::{Id, Purpose};
use pack_tool_connectors::event_page::{Conflict, due_ms, fresh_indices};
use std::collections::{BTreeMap, BTreeSet};

fn id(text: &str) -> Id {
    Id::of(Purpose::new("tools.event_page_test"), &[text.as_bytes()])
}

/// The Owner's interval after the anchor, raised to the clock's floor; a zero interval is off, and a moment past the
/// last is none.
#[test]
fn piece() {
    assert_eq!(due_ms(1_000, 60_000, Some(30_000)), Some(61_000));
    assert_eq!(due_ms(1_000, 5_000, Some(30_000)), Some(31_000));
    assert_eq!(due_ms(1_000, 0, Some(30_000)), None);
    let edges = [
        0,
        1,
        30_000,
        u64::MAX / 2,
        u64::MAX - 30_000,
        u64::MAX - 1,
        u64::MAX,
    ];
    for (anchor, every) in edges.into_iter().flat_map(|a| edges.map(|e| (a, e))) {
        for floor in [None, Some(0), Some(30_000), Some(u64::MAX)] {
            let wide = u128::from(anchor) + u128::from(every.max(floor.unwrap_or(0)));
            let due = u64::try_from(wide).ok().filter(|_| every > 0);
            assert_eq!(
                due_ms(anchor, every, floor),
                due,
                "{anchor} {every} {floor:?}"
            );
        }
    }
}

/// Every page of up to three entries over three keys and two digests, against every history of those keys: an entry
/// seen before with its digest is left out, one with another digest rejects the page, and each key is read once.
#[test]
fn a_page_plans_its_new_entries_and_an_equal_key_with_another_digest_rejects_it() {
    let keys = ["a", "b", "c"].map(id);
    let digests = ["one", "two"].map(id);
    let entries: Vec<(Id, Id)> = keys
        .iter()
        .flat_map(|&key| digests.map(|d| (key, d)))
        .collect();
    let mut pages: Vec<Vec<(Id, Id)>> = vec![Vec::new()];
    for start in [0, 1, 7] {
        let longest = pages[start..].to_vec();
        let longer = |page: &Vec<_>| {
            entries
                .iter()
                .map(|entry| [page.as_slice(), &[*entry]].concat())
                .collect::<Vec<_>>()
        };
        pages.extend(longest.iter().flat_map(longer));
    }
    assert_eq!(pages.len(), 1 + 6 + 36 + 216);
    for choice in 0..27usize {
        let held = |place: usize| (choice / 3usize.pow(place as u32) % 3).checked_sub(1);
        let history: BTreeMap<Id, Id> = (0..3)
            .filter_map(|place| Some((keys[place], digests[held(place)?])))
            .collect();
        for page in &pages {
            let mut asked = Vec::new();
            let planned = fresh_indices(page, |key| {
                asked.push(key);
                history.get(&key).copied()
            });
            assert_eq!(
                planned,
                by_the_rule(page, &history),
                "{page:?} against {history:?}"
            );
            let once: BTreeSet<Id> = asked.iter().copied().collect();
            assert!(
                once.len() == asked.len()
                    && once.iter().all(|key| page.iter().any(|(k, _)| k == key))
            );
        }
    }
}

/// The rule read naively.
fn by_the_rule(page: &[(Id, Id)], history: &BTreeMap<Id, Id>) -> Result<Vec<usize>, Conflict> {
    let (mut known, mut fresh) = (history.clone(), Vec::new());
    for (index, &(key, offered)) in page.iter().enumerate() {
        match known.insert(key, offered) {
            None => fresh.push(index),
            Some(held) if held != offered => {
                return Err(Conflict {
                    index,
                    key,
                    held,
                    offered,
                });
            }
            Some(_) => {}
        }
    }
    Ok(fresh)
}
