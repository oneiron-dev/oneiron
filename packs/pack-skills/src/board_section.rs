// PORTED FROM crates/oneiron/src/context_board/capabilities.rs @ fc850abbb26
//! The section of found skills on the context board: the forms of the port `board.section`, from the crate of the forms
//! the pack `context-board` publishes, and the window of rows a section answers.
//! Kept from the old file: the skills a turn's message finds are shown for that turn. NOT KEPT: a loaded body that
//! stays for the session: the request names no run, so this section cannot tell which loads are the session's.
// NAMES[context-board]: the port and its operation. A test compares both names with the board's own.

use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
pub use forms_board::{
    Cell, CellValue, Count, Part, SectionAnswer, SectionLayoutState, SectionRequest, TypedRow,
    WhoFilter,
};

/// The board's port and its one operation.
pub const PORT: Name = Name::new("board.section");
pub const FILL: Name = Name::new("board.section.fill");

/// The state token of this section's rows: only versions in use are shown.
pub const STATUS_IN_USE: &str = "in_use";

/// The rows of a section's window: of the keys in the section's own order, those the reader's fold keeps (every
/// key when the section is not folded), then those after `after`, at most `rows_max`.
pub fn window(keys: Vec<RowKey>, request: &SectionRequest) -> Vec<RowKey> {
    let kept = keys.into_iter().filter(|key| !request.layout.folded || request.layout.keep.contains(key));
    let after = request.after.as_ref();
    let mut passed = after.is_none();
    kept.filter(|key| {
        let shown = passed;
        passed = passed || Some(key) == after;
        shown
    })
    .take(request.rows_max as usize)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> RowKey {
        RowKey::new(Name::new("skills.test"), vec![n])
    }

    fn request(rows_max: u32, after: Option<RowKey>, folded: bool, keep: Vec<RowKey>) -> SectionRequest {
        SectionRequest { part: Part::Query, message: None, budget_tokens: 0, rows_max, after, layout: SectionLayoutState { folded, keep, ..SectionLayoutState::default() } }
    }

    #[test]
    fn a_window_follows_the_cursor_keeps_what_a_fold_keeps_and_ends_at_the_most_rows() {
        let keys = vec![key(1), key(2), key(3), key(4)];
        assert_eq!(window(keys.clone(), &request(2, None, false, Vec::new())), [key(1), key(2)]);
        assert_eq!(window(keys.clone(), &request(9, Some(key(2)), false, Vec::new())), [key(3), key(4)]);
        assert_eq!(window(keys.clone(), &request(9, Some(key(9)), false, Vec::new())), Vec::<RowKey>::new(), "a cursor that is no row of the section: nothing follows it");
        assert_eq!(window(keys.clone(), &request(9, None, true, vec![key(3)])), [key(3)], "a folded section answers only the rows kept open");
        assert_eq!(window(keys, &request(0, None, false, Vec::new())), Vec::<RowKey>::new());
    }
}
