// Included at the same module paths in both crates so downstream code
// can still implement traits separately for the two Frame types.
/// The output of `board.frame.build`, `board.frame.peek` and `board.frame.read`. A call that asked something of the view
/// is answered more behind the last byte of it (the board's own `FrameAnswer`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    /// The kept frame's id; `None` from a peek, and when there was nothing to read.
    pub frame: Option<Id>,
    /// True: the caller has nothing to read here (`board.none`): no section, no text, no row.
    pub none: bool,
    /// The typed sections, in the frame's order.
    pub sections: Vec<FrameSection>,
    /// The rendered state part.
    pub state_text: String,
    /// The rendered query part, when a section rides it.
    pub query_text: Option<String>,
    /// The fingerprint of the rendered text (the state part, then a line feed and the query part).
    pub text_hash: Id,
    /// `Some`: the lines that changed against the base the caller named; `None`: this is a full frame.
    pub delta: Option<Delta>,
    /// The cap that held, and what the text counts, in tokens.
    pub budget_tokens: u32,
    pub rendered_tokens: u32,
    /// What the cap cost.
    pub cut: Cut,
}

/// The lines that changed against a base frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delta {
    pub base: Id,
    pub lines: Vec<DeltaLine>,
}

/// One changed line of a delta: the line's key in the frame and its new text.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DeltaLine {
    pub key: String,
    pub line: String,
}

/// What the cap cost a frame. A frame is never refused for its size: it is cut, and it says so here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cut {
    /// The steps of the collapse order that were applied, in order, by their names in `board.collapse_order`.
    pub collapsed: Vec<String>,
    /// Rows below a pinned floor cut from the end, by section key, last rendered first. No pin's row is cut: under
    /// `pins` it is how many of them carry fewer of their words than their reader asks for.
    pub rows_cut: Vec<RowsCut>,
    /// The shares of `board.budget.section` summed past the cap and were scaled down in proportion.
    pub shares_scaled: bool,
    /// The pinned floor alone is over the cap: nothing more could be cut.
    pub floor_exceeds_cap: bool,
    /// Sections of other packs that were left out (the filler absent, off, refused, or its rows refused), by key.
    pub sections_left_out: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowsCut {
    pub section: String,
    pub rows: u32,
}
