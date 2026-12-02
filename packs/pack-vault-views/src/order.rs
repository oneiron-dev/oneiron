//! The pure part: who an item is delivered to, whether a reader's mark hides it, how a page is filled and how its
//! lines become groups. Values in, values out; no row is read here.
//!
//! Ported from old `crates/oneiron/src/inbox/list.rs` (`inbox_list`: a page is read in the order of the keys past an
//! exclusive cursor and stops at its count of ROWS; a page of zero is refused; no ceiling cuts the ask, #5059; `next`
//! only when a row lies past the page), `unified.rs` (FIX 3026: groups newest first, then by group key), `model.rs`
//! and `traversal.rs` (FIX 9873: a cursor is a position that names no authority and expires nothing),
//! `root_group.rs` (FIX 9871: a group is served complete, never cut inside) and `notification.rs` (an item that
//! names no recipient is delivered to everyone who may read it).

use crate::forms::{Exception, Mark, ViewGroup, ViewItem};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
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

/// Whether a mark hides an item whose thread's newest event was written at `newest_event`, read at `now`. Nothing
/// is scheduled: "later" is compared at each read; "done" and "later" give way to a newer event on the item's
/// thread (an event written after the mark was set).
pub fn hides(mark: &MarkInForce, newest_event: Moment, now: Moment) -> bool {
    let newer_event = newest_event > mark.set_at;
    match mark.mark {
        Mark::Seen | Mark::Unmarked => false,
        Mark::Done => !newer_event,
        Mark::Later => !newer_event && mark.until.is_none_or(|until| now < until),
    }
}

/// One line before grouping: the item and the group (thread) it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub group: Id,
    pub item: ViewItem,
}

/// A page being filled with the reader's lines, offered in the order of their keys (the lines of one thread stand
/// together there). It counts ROWS, and ends at the first thread boundary at or past its count.
#[derive(Clone, Debug)]
pub struct PageFill {
    rows: usize,
    lines: Vec<Line>,
    more: bool,
}

impl PageFill {
    pub fn new(rows: usize) -> PageFill {
        PageFill { rows, lines: Vec::new(), more: false }
    }

    /// Takes the next line; false: the page is full, this line lies past it and no further line is wanted.
    pub fn offer(&mut self, line: Line) -> bool {
        if self.lines.len() >= self.rows && self.lines.last().is_some_and(|last| last.group != line.group) {
            self.more = true;
            return false;
        }
        self.lines.push(line);
        true
    }

    /// The page's lines, and the cursor to read on from when a line lies past them: the key of the last line.
    pub fn finish(self) -> (Vec<Line>, Option<RowKey>) {
        let next = if self.more { self.lines.last().map(|line| line.item.key.clone()) } else { None };
        (self.lines, next)
    }
}

/// Where a group stands on its page: newest first, then the group's id.
fn position(group: &ViewGroup) -> (Reverse<Moment>, Id) {
    let newest = group.items.iter().map(|item| item.at).max().unwrap_or(Moment(0));
    (Reverse(newest), group.group)
}

/// A page's lines into groups (newest first, then the group's id). Inside a group, with `exceptions_first`,
/// exceptions stand first; then newest first, then by key. The order hangs on the lines alone, not on their arrival.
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
    out.sort_by_cached_key(position);
    out
}
