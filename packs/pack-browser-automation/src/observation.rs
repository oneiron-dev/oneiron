// PORTED FROM crates/oneiron-browser/src/observation.rs @ fc850abbb26
//! The observation contract both drivers answer (AB-001, AB-002).
//!
//! A row carries two names. Its `ref` is a live handle: a browser mints one
//! per DOM node of one document, from a counter the session never resets,
//! so a handle never names a node it did not name before. Its `locator` is
//! the semantic name built from its role, its accessible name and its named
//! ancestors, which a replay program stores and resolves on the page as it
//! is then. A desktop window has no live handles: its rows' `ref` is their
//! locator.
//!
//! An observation is whole, or an ordered edit of an earlier observation of
//! the same scope that the caller holds whole: `splice` names the base's
//! rows it replaces with `rows`. An act whose handle no longer stands acts
//! on the row its locator names now and says so, as `rebound`.

//!
//! Changes against the old file: the forms derive no JSON schema; `rows_named` finds its targets through an index of
//! the rows built once (the old file scanned every row for every target, quadratic in a call that names many), and a
//! call that names more than [`TARGETS_CEILING`] targets is refused by name; `match_target` keeps the old scan.

use crate::row::Row;
use crate::secret_fields::SecretKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The most targets one call may name.
pub const TARGETS_CEILING: usize = 4096;

/// A call that names more than [`TARGETS_CEILING`] targets: no row is matched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooManyTargets {
    pub count: usize,
    pub ceiling: usize,
}

/// An observation a caller holds whole, which a later answer may edit: its
/// `scope` and `seq`, as that observation named them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationBase {
    pub scope: String,
    pub seq: u64,
}

/// One ordered edit of a base observation's rows: the `delete_count` rows
/// from `start` on give way to the answer's `rows`. The rows read now are
/// `base[..start] + rows + base[start + delete_count..]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowSplice {
    pub start: u64,
    pub delete_count: u64,
}

/// How a target a call named resolved when no row carried it exactly: the
/// live handle `old` no longer stood (its node detached, was replaced, or
/// its document gave way), and the call took `new`, the row its `locator`
/// names now; or the locator `old` named several rows, and the call took
/// the first in the outline, as `ambiguous` and `candidates` say. The old
/// handle keeps naming its own node: it is never moved onto the new one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rebound {
    /// The handle, or the locator, the call named.
    pub old: String,
    /// The handle of the row the call took.
    pub new: String,
    /// The scope the old handle was last read in; none for a locator.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_scope: Option<String>,
    pub new_scope: String,
    pub locator: String,
    /// More than one row carries the locator: the call took the first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ambiguous: bool,
    /// The handles of every row the locator names, when ambiguous.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
}

/// A batch step's target that resolved by its locator, by the step's index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRebound {
    pub step: usize,
    pub rebound: Rebound,
}

/// What a session knows of a live handle it minted: its row's locator, the
/// scope it was last read in, and the kind of secret its row showed then
/// (FIX 8028), when it showed one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandleInfo {
    pub locator: String,
    pub scope: String,
    pub secret: Option<SecretKind>,
}

/// Whether `target` has a live handle's form, `h<token>:<n>`. A locator
/// never does: a browser's starts `e`, a desktop's `d`.
#[must_use]
pub fn is_live_handle(target: &str) -> bool {
    target
        .strip_prefix('h')
        .and_then(|rest| rest.split_once(':'))
        .is_some_and(|(token, n)| {
            !token.is_empty()
                && token.bytes().all(|b| b.is_ascii_hexdigit())
                && !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
        })
}

/// The row of `rows` that `target` names, by its index, and how it rebound:
/// the row carrying the live handle exactly; else, for a handle `known`
/// describes, the first row carrying its locator, rebound; else, for a
/// locator, the first row carrying it. Several rows with the locator mark
/// the choice ambiguous. None for an unknown handle, or no match.
pub fn match_target(
    target: &str,
    rows: &[Row],
    scope: &str,
    known: Option<&HandleInfo>,
) -> Option<(usize, Option<Rebound>)> {
    let exact = rows.iter().position(|row| row.target == target);
    matched(target, rows, scope, known, exact, |locator| {
        rows.iter().enumerate().filter(|(_, row)| row.locator == locator).map(|(at, _)| at).collect()
    })
}

/// The rule of [`match_target`] over a row found by its handle (`exact`) and the rows a locator names (`named`, in
/// outline order).
fn matched(
    target: &str,
    rows: &[Row],
    scope: &str,
    known: Option<&HandleInfo>,
    exact: Option<usize>,
    named: impl FnOnce(&str) -> Vec<usize>,
) -> Option<(usize, Option<Rebound>)> {
    if let Some(at) = exact {
        return Some((at, None));
    }
    let (locator, old_scope) = match known {
        Some(info) => (info.locator.as_str(), Some(info.scope.clone())),
        None if is_live_handle(target) => return None,
        None => (target, None),
    };
    let named = named(locator);
    let first = *named.first()?;
    let ambiguous = named.len() > 1;
    let rebound = (known.is_some() || ambiguous).then(|| Rebound {
        old: target.to_owned(),
        new: rows[first].target.clone(),
        old_scope,
        new_scope: scope.to_owned(),
        locator: locator.to_owned(),
        ambiguous,
        candidates: if ambiguous {
            named.iter().map(|&at| rows[at].target.clone()).collect()
        } else {
            Vec::new()
        },
    });
    Some((first, rebound))
}

/// The rows of `rows` some target of `targets` names, in outline order, as
/// [`match_target`] matches each, and every rebinding the matches took.
/// `known` describes the live handles the session minted.
pub fn rows_named(
    targets: &[String],
    rows: &[Row],
    scope: &str,
    known: impl Fn(&str) -> Option<HandleInfo>,
) -> Result<(Vec<Row>, Vec<Rebound>), TooManyTargets> {
    if targets.len() > TARGETS_CEILING {
        return Err(TooManyTargets { count: targets.len(), ceiling: TARGETS_CEILING });
    }
    let mut by_target: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_locator: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (at, row) in rows.iter().enumerate() {
        by_target.entry(row.target.as_str()).or_insert(at);
        by_locator.entry(row.locator.as_str()).or_default().push(at);
    }
    let mut keep = vec![false; rows.len()];
    let mut rebindings = Vec::new();
    for target in targets {
        let info = known(target);
        let exact = by_target.get(target.as_str()).copied();
        let named = |locator: &str| by_locator.get(locator).cloned().unwrap_or_default();
        if let Some((at, rebound)) = matched(target, rows, scope, info.as_ref(), exact, named) {
            keep[at] = true;
            rebindings.extend(rebound);
        }
    }
    let named = rows
        .iter()
        .zip(keep)
        .filter(|(_, keep)| *keep)
        .map(|(row, _)| row.clone())
        .collect();
    Ok((named, rebindings))
}

/// The ordered edit that makes `base` into `now`: the longest equal prefix
/// and then the longest equal suffix of what is left (whole-row equality)
/// stay, and the rows between are replaced. Rows that only moved change it.
pub fn splice_of(base: &[Row], now: &[Row]) -> (RowSplice, Vec<Row>) {
    let prefix = base
        .iter()
        .zip(now)
        .take_while(|(was, is)| was == is)
        .count();
    let room = base.len().min(now.len()) - prefix;
    let suffix = base
        .iter()
        .rev()
        .zip(now.iter().rev())
        .take(room)
        .take_while(|(was, is)| was == is)
        .count();
    let splice = RowSplice {
        start: prefix as u64,
        delete_count: (base.len() - prefix - suffix) as u64,
    };
    (splice, now[prefix..now.len() - suffix].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(target: &str, locator: &str) -> Row {
        Row {
            quote: None,
            item_id: None,
            item_from: None,
            target: target.to_owned(),
            locator: locator.to_owned(),
            role: "button".to_owned(),
            name: locator.to_owned(),
            value: None,
            states: Vec::new(),
            depth: 0,
            href: None,
            level: None,
            datetimes: Vec::new(),
            unavailable: Vec::new(),
            secret: None,
        }
    }

    fn info(locator: &str) -> HandleInfo {
        HandleInfo { locator: locator.to_owned(), scope: "s0".to_owned(), secret: None }
    }

    #[test]
    fn a_live_handle_has_its_form_and_a_locator_never_does() {
        assert!(is_live_handle("hA0f:12"));
        assert!(!is_live_handle("h:12"));
        assert!(!is_live_handle("hzz:1"));
        assert!(!is_live_handle("h0f:"));
        assert!(!is_live_handle("e0123456789ab"));
        assert!(!is_live_handle("d01"));
    }

    #[test]
    fn a_target_matches_its_handle_then_its_locator_and_says_how_it_rebound() {
        let rows = vec![row("h1:1", "eA"), row("h1:2", "eB"), row("h1:3", "eB")];
        assert_eq!(match_target("h1:2", &rows, "s1", None), Some((1, None)));
        assert_eq!(match_target("h1:9", &rows, "s1", None), None, "an unknown live handle matches nothing");
        let (at, rebound) = match_target("h1:9", &rows, "s1", Some(&info("eA"))).expect("rebinds");
        let rebound = rebound.expect("a known handle that no longer stands rebinds");
        assert_eq!((at, rebound.new.as_str(), rebound.old_scope.as_deref(), rebound.ambiguous), (0, "h1:1", Some("s0"), false));
        assert_eq!(match_target("eA", &rows, "s1", None), Some((0, None)), "a locator alone is no rebinding");
        let (at, rebound) = match_target("eB", &rows, "s1", None).expect("matches");
        let rebound = rebound.expect("an ambiguous locator says so");
        assert_eq!((at, rebound.ambiguous, rebound.candidates), (1, true, vec!["h1:2".to_owned(), "h1:3".to_owned()]));
        assert_eq!(match_target("eZ", &rows, "s1", None), None);
    }

    #[test]
    fn rows_named_keeps_outline_order_and_matches_as_match_target_does() {
        let rows = vec![row("h1:1", "eA"), row("h1:2", "eB"), row("h1:3", "eB"), row("h1:4", "eC")];
        let targets = vec!["eC".to_owned(), "h1:9".to_owned(), "eB".to_owned(), "h1:1".to_owned(), "h1:8".to_owned()];
        let known = |t: &str| (t == "h1:9").then(|| info("eC"));
        let (named, rebindings) = rows_named(&targets, &rows, "s1", known).expect("within the ceiling");
        let order: Vec<&str> = named.iter().map(|r| r.target.as_str()).collect();
        assert_eq!(order, vec!["h1:1", "h1:2", "h1:4"]);
        let expected: Vec<Rebound> = targets
            .iter()
            .filter_map(|t| match_target(t, &rows, "s1", known(t).as_ref()).and_then(|(_, r)| r))
            .collect();
        assert_eq!(rebindings, expected);
        let many = vec!["eA".to_owned(); TARGETS_CEILING + 1];
        assert_eq!(
            rows_named(&many, &rows, "s1", |_| None).err(),
            Some(TooManyTargets { count: TARGETS_CEILING + 1, ceiling: TARGETS_CEILING })
        );
    }

    #[test]
    fn a_splice_keeps_the_equal_prefix_and_suffix_and_a_moved_row_changes_it() {
        let a = row("h1:1", "eA");
        let b = row("h1:2", "eB");
        let c = row("h1:3", "eC");
        let d = row("h1:4", "eD");
        let (splice, rows) = splice_of(&[a.clone(), b.clone(), c.clone()], &[a.clone(), d.clone(), c.clone()]);
        assert_eq!((splice, rows), (RowSplice { start: 1, delete_count: 1 }, vec![d.clone()]));
        let (splice, rows) = splice_of(&[a.clone(), b.clone()], &[a.clone(), b.clone()]);
        assert_eq!((splice, rows.len()), (RowSplice { start: 2, delete_count: 0 }, 0));
        let (splice, rows) = splice_of(&[a.clone(), b.clone()], &[b.clone(), a.clone()]);
        assert_eq!((splice, rows), (RowSplice { start: 0, delete_count: 2 }, vec![b.clone(), a.clone()]));
        let (splice, rows) = splice_of(&[a.clone(), a.clone()], &[a.clone()]);
        assert_eq!((splice, rows.len()), (RowSplice { start: 1, delete_count: 1 }, 0), "prefix and suffix never overlap");
    }
}
