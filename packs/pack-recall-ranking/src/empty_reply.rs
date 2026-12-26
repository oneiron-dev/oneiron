// PORTED FROM crates/oneiron/src/context_pack/empty_pack.rs @ fc850abbb26
// lines 74 to 188 (the reason of an empty reply and its hint), with the checks of a reply's rows of
// crates/oneiron/src/context_pack/validation.rs (lines 25 to 30, 133 to 160 and 254 to 277).
//! Nothing found is an empty list with its reason and a hint, never an error; and the checks a reply's rows
//! pass before it is answered: no row twice, no time that runs backwards.

use std::collections::HashSet;
use std::hash::Hash;

/// Why a reply holds no row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyReason {
    /// Rows were considered and the filters or the floors left none.
    FilterMatchedNone,
    /// No row was considered.
    NoData,
    AllActivated,
    BelowThreshold,
    /// The reader's budget takes no optional memory: no ranked search ran (state `skipped`). It says
    /// nothing about rows.
    SkippedByReader,
}

/// Why rows were dropped from a reply that held some, when the cut left it empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DroppedFor {
    TokenBudget,
    ItemBudget,
}

/// The reason of an empty reply: the one a stage gave, else no data when no row was considered, else the
/// filters'. A reply with rows has none.
pub fn empty_reason(has_rows: bool, stage_reason: Option<EmptyReason>, rows_considered: usize) -> Option<EmptyReason> {
    if has_rows {
        return None;
    }
    Some(match stage_reason {
        Some(reason) => reason,
        None if rows_considered == 0 => EmptyReason::NoData,
        None => EmptyReason::FilterMatchedNone,
    })
}

/// The hint an empty reply carries: what the cut dropped for, when it dropped rows; else the reason's.
pub fn empty_hint(reason: EmptyReason, dropped: Option<DroppedFor>) -> &'static str {
    match (dropped, reason) {
        (Some(DroppedFor::TokenBudget), _) => {
            "Raise recall.reader_budget (or reader_token_budget) or request a less restrictive view to return context-pack results"
        }
        (Some(DroppedFor::ItemBudget), _) => {
            "Raise budget.max_item_tokens or request a less restrictive view to return context-pack results"
        }
        (None, EmptyReason::FilterMatchedNone) => "Try removing filters or widening the world, type, or time scope",
        (None, EmptyReason::NoData) => "Add data to the vault or broaden the query scope",
        (None, EmptyReason::AllActivated) => {
            "All matching items are already activated; allow activated results to revisit them"
        }
        (None, EmptyReason::BelowThreshold) => "Try broadening the query or lowering the result threshold",
        (None, EmptyReason::SkippedByReader) => {
            "The reader's profile takes no optional memory for this task; pinned rows still apply"
        }
    }
}

/// A reply's rows refused before it is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyRowRefused<I> {
    /// "conflicting duplicate id"
    DuplicateRow(I),
    /// "impossible time ordering"
    TimeRunsBackwards(I),
}

/// Refuses a reply that names one row twice, across its results and its neighbours.
pub fn check_rows_distinct<'a, I: Copy + Eq + Hash + 'a>(rows: impl IntoIterator<Item = &'a I>) -> Result<(), ReplyRowRefused<I>> {
    let mut seen = HashSet::new();
    for row in rows {
        if !seen.insert(*row) {
            return Err(ReplyRowRefused::DuplicateRow(*row));
        }
    }
    Ok(())
}

/// Refuses a row whose occurred range, or a claim's valid range, ends before it starts.
pub fn check_time_order<I>(row: I, occurred: (u64, u64), valid: Option<(u64, u64)>) -> Result<(), ReplyRowRefused<I>> {
    let backwards = occurred.0 > occurred.1 || valid.is_some_and(|(from, to)| from > to);
    if backwards { Err(ReplyRowRefused::TimeRunsBackwards(row)) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_reply_says_why_and_a_reply_with_rows_says_nothing() {
        assert_eq!(empty_reason(true, Some(EmptyReason::BelowThreshold), 3), None);
        assert_eq!(empty_reason(false, None, 0), Some(EmptyReason::NoData));
        assert_eq!(empty_reason(false, None, 3), Some(EmptyReason::FilterMatchedNone));
        assert_eq!(empty_reason(false, Some(EmptyReason::SkippedByReader), 0), Some(EmptyReason::SkippedByReader));
        assert!(
            empty_hint(EmptyReason::NoData, Some(DroppedFor::TokenBudget))
                .starts_with("Raise recall.reader_budget")
        );
        assert!(empty_hint(EmptyReason::NoData, None).starts_with("Add data"));
    }

    #[test]
    fn empty_hint_for_token_budget_names_recall_reader_budget() {
        let hint = empty_hint(EmptyReason::FilterMatchedNone, Some(DroppedFor::TokenBudget));
        assert!(hint.contains(crate::keys::READER_BUDGET.as_str()));
        assert!(hint.contains("reader_token_budget"));
        assert!(!hint.contains("budget.token_budget"));
    }

    #[test]
    fn a_row_named_twice_or_a_time_running_backwards_is_refused() {
        assert_eq!(check_rows_distinct(&[1_u32, 2, 3]), Ok(()));
        assert_eq!(check_rows_distinct([1_u32, 2].iter().chain(&[2])), Err(ReplyRowRefused::DuplicateRow(2)));
        assert_eq!(check_time_order(7_u32, (5, 5), Some((1, 2))), Ok(()));
        assert_eq!(check_time_order(7_u32, (6, 5), None), Err(ReplyRowRefused::TimeRunsBackwards(7)));
        assert_eq!(check_time_order(7_u32, (1, 5), Some((3, 2))), Err(ReplyRowRefused::TimeRunsBackwards(7)));
    }
}
