// PORTED FROM crates/oneiron/src/context_board/capabilities.rs @ fc850abbb26
//! The section of found skills on the context board: the forms of the port `board.section`, spelt again from the
//! board's published names (a pack's crate names no other pack's crate), and the window of rows a section answers.
//! Kept from the old file: the skills a turn's message finds are shown for that turn. NOT KEPT: a loaded body that
//! stays for the session: the request names no run, so this section cannot tell which loads are the session's.
// NAMES[context-board]: every form below is the board's, in its field order; a test compares the bytes with the
// board's own forms.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The board's port and its one operation.
pub const PORT: Name = Name::new("board.section");
pub const FILL: Name = Name::new("board.section.fill");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    State,
    Query,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionRequest {
    pub part: Part,
    pub message: Option<String>,
    pub budget_tokens: u32,
    pub rows_max: u32,
    pub after: Option<RowKey>,
    pub layout: SectionLayoutState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionLayoutState {
    pub folded: bool,
    pub keep: Vec<RowKey>,
    pub who: Option<WhoFilter>,
    pub status: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhoFilter {
    Mine,
    Actor(Id),
    Class(ActorClass),
    Group(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActorClass {
    Human,
    Agent,
    System,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionAnswer {
    pub rows: Vec<TypedRow>,
    pub total: u64,
    pub counts: Vec<Count>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    pub label: String,
    pub count: u64,
    pub rows: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedRow {
    pub key: RowKey,
    pub cells: Vec<Cell>,
    pub verbs: Vec<Name>,
    pub pinned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub label: String,
    pub value: CellValue,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellValue {
    Text(String),
    Int(i64),
    Flag(bool),
    At(Moment),
    Row(RowKey),
    Person(Id),
    Word(Name),
}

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
