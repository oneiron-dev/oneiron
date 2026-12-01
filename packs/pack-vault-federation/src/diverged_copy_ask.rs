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
