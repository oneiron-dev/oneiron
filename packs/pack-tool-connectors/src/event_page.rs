//! Event-poll planning, pure: when a server's events are next asked for, and which entries of a page of events
//! are new. Nothing here keeps a history, reads a clock or guesses a field of an event from its extensions, and
//! nothing is forgotten because time passed: the caller holds the anchor and the history and hands them in.

use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeMap;

/// The moment the next poll is due, in milliseconds: the Owner interval `every` after `anchor`, raised to the
/// clock floor `floor` when that is longer.
///
/// A zero Owner interval (`every == 0`) is off and never due, whatever the floor; a moment past `u64::MAX`
/// (checked arithmetic overflow) is `None` too.
pub fn due_ms(anchor: u64, every: u64, floor: Option<u64>) -> Option<u64> {
    if every == 0 {
        return None;
    }
    anchor.checked_add(every.max(floor.unwrap_or(0)))
}

/// Why a page was rejected whole: the entry at `index` gives `key` the digest `offered`, and the key already holds
/// `held`, from the prior history or from an earlier entry of the same page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Conflict {
    /// The position in the page of the entry that disagrees.
    pub index: usize,
    /// Its scoped occurrence key.
    pub key: Id,
    /// The immutable content digest the key already holds.
    pub held: Id,
    /// The digest the entry at `index` gives the key.
    pub offered: Id,
}

/// The indices of the new entries of `page`, in page order. Each entry is `(scoped_occurrence_key,
/// immutable_content_digest)`. `prior` answers the digest an earlier page gave a key, or `None` for a key never
/// seen; it is asked only for the keys the page names, each at most once.
///
/// An entry is new when neither `prior` nor an earlier entry of the page holds its key: the first one is kept and
/// an identical repeat (the same key and the same digest, inside the page or across prior pages) is suppressed.
/// A key that appears with a different digest than it holds rejects the entire page: the [`Conflict`] names the
/// first such entry.
pub fn fresh_indices(
    page: &[(Id, Id)],
    mut prior: impl FnMut(Id) -> Option<Id>,
) -> Result<Vec<usize>, Conflict> {
    let mut seen: BTreeMap<Id, Id> = BTreeMap::new();
    let mut fresh = Vec::new();
    for (index, &(key, offered)) in page.iter().enumerate() {
        match seen.get(&key).copied().or_else(|| prior(key)) {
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
        seen.insert(key, offered);
    }
    Ok(fresh)
}
