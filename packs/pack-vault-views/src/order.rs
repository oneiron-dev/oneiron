//! The pure part: who an item is delivered to, whether a reader's mark hides it, and how lines become groups and a
//! page. Values in, values out; no row is read here.
//!
//! Ported from old `crates/oneiron/src/inbox/unified.rs` (the one inbox, FIX 3026: groups newest first, then by
//! sort, then by group key; the cursor names the last group served and the next page resumes past it), `model.rs`
//! and `traversal.rs` (FIX 9873: a cursor is a position that names no authority and expires nothing; a group held
//! back whole is passed over), `root_group.rs` (FIX 9871: a group is served complete, never cut inside),
//! `list.rs` (a page of zero is refused; no ceiling cuts the ask, #5059; `next` only when a row lies past the page)
//! and `notification.rs` (an item that names no recipient is delivered to everyone who may read it).

use crate::forms::{Exception, GroupCursor, Mark, ViewGroup, ViewItem};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use std::cmp::Reverse;

/// An item is delivered to a reader when it names nobody (everyone who may read the row it is about) or names them.
pub fn delivered_to(concerns: &[Id], reader: &Id) -> bool {
    concerns.is_empty() || concerns.contains(reader)
}

/// A reader's mark as it is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarkInForce {
    pub mark: Mark,
    pub until: Option<Moment>,
    /// When the mark was set (the act's moment).
    pub set_at: Moment,
}

/// Whether a mark hides an item last written at `item_at`, read at `now`. Nothing is scheduled: "later" is compared
/// at each read; "done" and "later" give way to a newer event on the item (a write after the mark was set).
pub fn hides(mark: &MarkInForce, item_at: Moment, now: Moment) -> bool {
    let newer_event = item_at > mark.set_at;
    match mark.mark {
        Mark::Seen | Mark::Unmarked => false,
        Mark::Done => !newer_event,
        Mark::Later => !newer_event && mark.until.is_none_or(|until| now < until),
    }
}

/// One line before grouping: the item and the group it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub group: Id,
    pub item: ViewItem,
}

/// Where a group stands in the order: newest first, then the group's id.
fn position(group: &ViewGroup) -> (Reverse<Moment>, Id) {
    let newest = group.items.iter().map(|item| item.at).max().unwrap_or(Moment(0));
    (Reverse(newest), group.group)
}

/// The cursor of a group: its position, nothing else.
pub fn cursor_of(group: &ViewGroup) -> GroupCursor {
    let (Reverse(at), group) = position(group);
    GroupCursor { at, group }
}

/// Lines into groups, in the page's order (newest first, then the group's id). Inside a group, with
/// `exceptions_first`, exceptions stand first; then newest first, then by key. Groups are ordered by position alone,
/// so a cursor finds every group again.
pub fn grouped(lines: Vec<Line>, exceptions_first: bool) -> Vec<ViewGroup> {
    let mut groups: std::collections::BTreeMap<Id, Vec<ViewItem>> = std::collections::BTreeMap::new();
    for line in lines {
        groups.entry(line.group).or_default().push(line.item);
    }
    let mut out: Vec<ViewGroup> = groups
        .into_iter()
        .map(|(group, mut items)| {
            items.sort_by(|a, b| {
                let ex = |i: &ViewItem| exceptions_first && i.exception != Exception::None;
                ex(b).cmp(&ex(a)).then(b.at.cmp(&a.at)).then(a.key.cmp(&b.key))
            });
            ViewGroup { group, items }
        })
        .collect();
    out.sort_by_key(position);
    out
}

/// The page past `after`: at most `size` whole groups, and the cursor to read on from when a group lies past it. A
/// cursor is a position in the order; it need not name a group that still stands.
pub fn page(groups: Vec<ViewGroup>, after: Option<GroupCursor>, size: usize) -> (Vec<ViewGroup>, Option<GroupCursor>) {
    let key = |c: &GroupCursor| (Reverse(c.at), c.group);
    let mut past: Vec<ViewGroup> = groups.into_iter().filter(|g| after.as_ref().is_none_or(|a| key(&cursor_of(g)) > key(a))).collect();
    past.sort_by_key(position);
    let more = past.len() > size;
    past.truncate(size);
    let next = if more { past.last().map(cursor_of) } else { None };
    (past, next)
}
