// PORTED FROM crates/oneiron/src/workspace_roster/rooms/history.rs, history/pages.rs, thread_history.rs @ fc850abbb26
//! A room read by time and id, never by walking the head, so no branch hides (TALK-Q1 A): the size a page is
//! served at, the cut of a page after a cursor, the seek past a moment, and the rule that drops a reply whose
//! answered turn the reader does not reach, with every turn under it.

use core_pack_api::base::Id;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The rows a page holds when its caller names no count and no ceiling is set: a first page, never a
/// ceiling. A call that names more gets it.
pub const FIRST_PAGE_ROWS: usize = 256;

/// The rows one room thread list renders at most.
pub const THREAD_LIST_ROWS: usize = 64;

/// Why a page is refused; `reason` is the old refusal's text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PageRefused {
    /// A zero ask: a page of no row serves nothing.
    ZeroRows,
    /// The cursor names no row of this list.
    CursorNotInList,
}

impl PageRefused {
    pub fn reason(self) -> &'static str {
        match self {
            Self::ZeroRows => "page limit must be positive",
            Self::CursorNotInList => "cursor is not a row of this list",
        }
    }
}

impl fmt::Display for PageRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason())
    }
}

/// The rows a page asking `asked` (none: `default`) is served at: a zero ask is refused, a larger one is served
/// `max` rows and the rest through the cursor. `max` is a Setting's value: a stored 0 or less reads as 1.
pub fn served_page_rows(asked: Option<u64>, default: usize, max: i64) -> Result<usize, PageRefused> {
    let max = usize::try_from(max.max(1)).unwrap_or(usize::MAX);
    match asked {
        Some(0) => Err(PageRefused::ZeroRows),
        Some(asked) => Ok(usize::try_from(asked).unwrap_or(usize::MAX).min(max)),
        None => Ok(default.max(1).min(max)),
    }
}

/// One page of a list: `rows[start..end]`, and the cursor of its next page when rows remain.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PageCut {
    pub start: usize,
    pub end: usize,
    pub next_after: Option<Id>,
}

/// The page of `rows` after the row whose id is `after` (none: from the first), at most `rows_max` long (at least
/// one). The cursor must name a row of the list; the next cursor names the page's last row.
pub fn cut_page_after<T>(
    rows: &[T],
    id_of: impl Fn(&T) -> Id,
    after: Option<Id>,
    rows_max: usize,
) -> Result<PageCut, PageRefused> {
    let start = match after {
        Some(after) => rows.iter().position(|row| id_of(row) == after).ok_or(PageRefused::CursorNotInList)? + 1,
        None => 0,
    };
    let end = start.saturating_add(rows_max.max(1)).min(rows.len());
    let next_after = (end < rows.len()).then(|| id_of(&rows[end - 1]));
    Ok(PageCut { start, end, next_after })
}

/// A room's history key: a turn by its time, then its id.
#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub struct RoomCursor {
    pub at: u64,
    pub turn: Id,
}

/// Up to `window` of `rows` (in history order) strictly after `start`: a seek, never a walk from the first row.
pub fn rows_after<T>(rows: &[T], key_of: impl Fn(&T) -> RoomCursor, start: Option<RoomCursor>, window: usize) -> &[T] {
    let from = start.map_or(0, |start| rows.partition_point(|row| key_of(row) <= start));
    &rows[from..from.saturating_add(window).min(rows.len())]
}

/// What a room turn answers: the turn it replies to, and the thread it hangs under.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TurnLinks {
    pub turn: Id,
    pub answers: Option<Id>,
    pub thread_of: Option<Id>,
}

/// The turns among `turns` whose answered turns are among them too, each chain followed to its end. A reply whose
/// own parent is read stays though that parent's ancestor is withheld; a reply under a turn the reader does not
/// reach goes, with every turn under it, so the thread fold meets no gap.
pub fn keep_answer_closed<T>(turns: Vec<T>, links_of: impl Fn(&T) -> TurnLinks) -> Vec<T> {
    let links: Vec<TurnLinks> = turns.iter().map(&links_of).collect();
    let held: BTreeSet<Id> = links.iter().map(|link| link.turn).collect();
    let mut answers = BTreeMap::<Id, Vec<Id>>::new();
    let mut cut = Vec::new();
    for link in &links {
        for parent in link.answers.iter().chain(&link.thread_of) {
            answers.entry(*parent).or_default().push(link.turn);
            if !held.contains(parent) {
                cut.push(link.turn);
            }
        }
    }
    let mut dropped = BTreeSet::new();
    while let Some(id) = cut.pop() {
        if dropped.insert(id) {
            cut.extend(answers.get(&id).into_iter().flatten().copied());
        }
    }
    turns.into_iter().zip(links).filter(|(_, link)| !dropped.contains(&link.turn)).map(|(turn, _)| turn).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("talk.test.turn");

    fn id(n: u32) -> Id {
        Id::of(TEST, &[&n.to_be_bytes()])
    }

    #[test]
    fn a_zero_ask_is_refused_a_large_one_served_the_most_and_a_stored_zero_reads_as_one() {
        assert_eq!(served_page_rows(Some(0), 256, 256), Err(PageRefused::ZeroRows));
        assert_eq!(served_page_rows(Some(10_000), 256, 256), Ok(256));
        assert_eq!(served_page_rows(None, 256, 64), Ok(64));
        assert_eq!(served_page_rows(Some(5), 256, 0), Ok(1));
        assert_eq!(served_page_rows(None, 256, 256), Ok(256));
        // No ceiling is set: the caller's count stands, and a call that names none gets a first page.
        assert_eq!(
            served_page_rows(Some(10_000), FIRST_PAGE_ROWS, i64::MAX),
            Ok(10_000)
        );
        assert_eq!(served_page_rows(None, FIRST_PAGE_ROWS, i64::MAX), Ok(256));
    }

    #[test]
    fn a_reply_under_a_turn_out_of_reach_goes_with_every_turn_under_it() {
        let link = |turn, answers: Option<u32>, thread_of: Option<u32>| TurnLinks {
            turn: id(turn),
            answers: answers.map(id),
            thread_of: thread_of.map(id),
        };
        let turns = vec![
            link(1, None, None),
            link(2, Some(1), None),
            link(3, Some(9), None),
            link(4, Some(3), None),
            link(5, None, Some(4)),
        ];
        let kept: Vec<Id> = keep_answer_closed(turns, |turn| *turn).into_iter().map(|turn| turn.turn).collect();
        assert_eq!(kept, vec![id(1), id(2)]);
    }

    proptest! {
        #[test]
        fn pages_cover_every_row_once_in_order(count in 0u32..40, rows_max in 1usize..9) {
            let mut rows: Vec<_> = (0..count).map(|n| RoomCursor { at: u64::from(n / 2), turn: id(n) }).collect();
            rows.sort();
            let cut = |after| cut_page_after(&rows, |r| r.turn, after, rows_max);
            prop_assert_eq!(cut(Some(id(99))), Err(PageRefused::CursorNotInList));
            // Test even the cursors a page of this size wouldn't naturally end on.
            for start in 0..=rows.len() {
                let cursor = start.checked_sub(1).map(|i| rows[i]);
                let page = cut(cursor.map(|r| r.turn)).unwrap();
                let chunk = rows[start..].chunks(rows_max).next().unwrap_or_default();
                let next = chunk.last().filter(|&last| Some(last) != rows.last()).map(|r| r.turn);
                prop_assert_eq!((page.start, page.end, page.next_after), (start, start + chunk.len(), next));
                prop_assert_eq!(rows_after(&rows, |r| *r, cursor, rows_max), chunk);
            }
            let between = RoomCursor { at: 1, turn: id(99) };
            let tail: Vec<_> = rows.iter().copied().filter(|&r| r > between).take(rows_max).collect();
            prop_assert_eq!(rows_after(&rows, |r| *r, Some(between), rows_max), tail);
        }
    }
}
