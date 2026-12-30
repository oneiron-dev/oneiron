// PORTED FROM crates/oneiron/src/inbox/outbox_ask.rs @ fc850abbb26
//! FIX 11074: a carrier keeps a copy its origin no longer agrees on (the origin retired the agreed
//! version), and each live Owner is asked once, "remove or keep". The ask's identity is
//! `<copy>:<owner>`: raising it again finds the same ask. It closes, for each Owner, once an Owner
//! answered or the copy went. Here: the identity, and which open asks are settled. Raising and
//! closing the asks (rows, notices) are the spine's.

use std::collections::BTreeSet;

/// The identity of the ask about `copy` raised for `owner`.
#[must_use]
pub fn ask_event(copy: &str, owner: &str) -> String {
    format!("{copy}:{owner}")
}

/// The copy an ask's identity names, for the Owner it was raised for.
#[must_use]
pub fn copy_of_ask_event<'a>(event: &'a str, owner: &str) -> &'a str {
    event
        .strip_suffix(owner)
        .and_then(|rest| rest.strip_suffix(':'))
        .unwrap_or(event)
}

/// One open ask, as its row reads: its identity, the Owner it was raised for, and whether that Owner
/// acknowledged it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenAsk {
    pub event: String,
    pub owner: Option<String>,
    pub acknowledged: bool,
}

/// The positions in `open` of the asks to close: unacknowledged, raised for an Owner, and whose copy
/// is not among the copies still `waiting` (it was answered or went while nobody looked). One pass
/// over `open`, one look-up in a set of `waiting` each.
#[must_use]
pub fn settled_asks(open: &[OpenAsk], waiting: &[String]) -> Vec<usize> {
    let waiting: BTreeSet<&str> = waiting.iter().map(String::as_str).collect();
    open.iter()
        .enumerate()
        .filter_map(|(at, ask)| {
            let owner = ask.owner.as_deref()?;
            (!ask.acknowledged && !waiting.contains(copy_of_ask_event(&ask.event, owner))).then_some(at)
        })
        .collect()
}

/// Producer fence identifying diverged-copy owner asks raised by federation (FIX 11074).
pub const DIVERGED_COPY_PRODUCER: &str = "fed.diverged_copy";

/// Producer-fenced, length-delimited ask identity: `"{producer}|{copy_len}:{copy}|{owner}"`.
///
/// Framing `copy` by its exact byte length prevents `:` or `|` characters inside `copy` from
/// colliding with other `(copy, owner)` pairs, and fencing by `producer` ensures unrelated
/// producers' ask events are never confused with diverged-copy asks.
#[must_use]
pub fn ask_event_typed(producer: &str, copy: &str, owner: &str) -> String {
    format!("{producer}|{}:{copy}|{owner}", copy.len())
}

/// Parses a producer-fenced ask identity produced by [`ask_event_typed`], returning
/// `(producer, copy, owner)` or `None` for untyped/malformed strings.
#[must_use]
pub fn parse_ask_event_typed(event: &str) -> Option<(&str, &str, &str)> {
    let (producer, rest) = event.split_once('|')?;
    if producer.is_empty() {
        return None;
    }
    let (len_str, after_colon) = rest.split_once(':')?;
    if len_str.is_empty()
        || !len_str.bytes().all(|b| b.is_ascii_digit())
        || (len_str.len() > 1 && len_str.starts_with('0'))
    {
        return None;
    }
    let copy_len: usize = len_str.parse().ok()?;
    let copy = after_colon.get(..copy_len)?;
    let owner = after_colon.get(copy_len..)?.strip_prefix('|')?;
    if owner.is_empty() {
        return None;
    }
    Some((producer, copy, owner))
}

/// Positions in `open` of unacknowledged asks owned strictly by `producer` whose encoded owner
/// matches `ask.owner` and whose `copy` is no longer in `waiting`.
///
/// Legacy untyped events and asks belonging to any other producer are never returned.
#[must_use]
pub fn settled_asks_for_producer(
    open: &[OpenAsk],
    waiting: &[String],
    producer: &str,
) -> Vec<usize> {
    if producer.is_empty() || producer.contains('|') {
        return Vec::new();
    }
    let waiting: BTreeSet<&str> = waiting.iter().map(String::as_str).collect();
    open.iter()
        .enumerate()
        .filter_map(|(at, ask)| {
            if ask.acknowledged {
                return None;
            }
            let owner = ask.owner.as_deref()?;
            let (ev_producer, copy, ev_owner) = parse_ask_event_typed(&ask.event)?;
            (ev_producer == producer && ev_owner == owner && !waiting.contains(copy)).then_some(at)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_11074_an_ask_closes_once_its_copy_no_longer_waits() {
        let ask = |copy: &str, owner: &str, acknowledged| OpenAsk { event: ask_event(copy, owner), owner: Some(owner.into()), acknowledged };
        let open = vec![
            ask("copy-a", "owner-1", false),
            ask("copy-b", "owner-1", false),
            ask("copy-b", "owner-2", true),
            OpenAsk { event: "copy-c:owner-1".into(), owner: None, acknowledged: false },
        ];
        assert_eq!(settled_asks(&open, &["copy-a".to_owned()]), vec![1]);
        assert_eq!(copy_of_ask_event("a:b:owner-1", "owner-1"), "a:b");
        assert_eq!(copy_of_ask_event("plain", "owner-1"), "plain");
    }
}
