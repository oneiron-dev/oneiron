//! The **context board**: it builds what an agent sees of the vault's present state before a model call (typed
//! lines in sections, and their rendered text) and keeps a record of that frame.
//!
//! A host adds the pack with [`declaration`] and [`body`]. Every name the pack declares is a constant of this file;
//! the forms of its verbs and of its port are in [`forms`].

mod body;
mod declaration;
pub mod delta;
pub mod drift;
mod fork_layout;
pub mod forms;
pub mod frame;
pub mod layout;
pub mod presets;

#[cfg(test)]
mod tests;

pub use body::{BoardBody, count_tokens};
pub use declaration::{VERSION, declaration};
pub use drift::{
    CitationVerdict, DriftEvent, DriftOptions, DriftReport, LiveSource, Lockfile, SourceLock,
    compute_drift, render_drift_append, verify_citations_fresh,
};

/// Every form this pack's declaration names, once each, with its Rust type
/// (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("board");

/// Its kinds of row; each sits in a table of its own of the same name.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One kept frame: what a step of a run was served.
    pub const FRAME: Name = Name::new("board.frame");
    /// One agent's own layout: shares, folded sections, filters, and the edits that wait for the next turn.
    pub const LAYOUT: Name = Name::new("board.layout");
    /// A reader's personal pin.
    pub const PIN: Name = Name::new("board.pin");
    /// A room's shared pin, with the reason and the member who pinned it.
    pub const ROOM_PIN: Name = Name::new("board.room_pin");
    /// A room's restriction on who can change shared pins.
    pub const ROOM_PIN_POLICY: Name = Name::new("board.room_pin_policy");
    /// A view of a turn: the blocks an agent sees before a model call, a definition of its author's own.
    pub const TURN_VIEW: Name = Name::new("board.turn");
    /// A view of a start: what is asked when work starts, and how much of the answers it carries.
    pub const START_VIEW: Name = Name::new("board.start");
}

/// The reads of the board's own that a query block names. Every other name is a verb that reads.
pub mod reads {
    use core_pack_api::base::register::Name;
    /// The reader's pins.
    pub const PINS: Name = Name::new("board.pins");
    /// The worlds the reader's scope reaches.
    pub const WORLDS: Name = Name::new("board.worlds");
    /// The section of another pack, through the port of this name: of the pack the block's one argument
    /// names, or, with none, of the one the call names.
    pub const SECTION: Name = super::port::SECTION;
}

/// The verb of another pack that the board's own Grant names.
pub mod outside {
    use core_pack_api::base::register::Name;
    /// Code Mode's read of a program: that of a block, and that of a plan of recall's, which runs as every pack on its
    /// way.
    pub const CODEMODE_VIEW: Name = Name::new("codemode.view");
    /// The dispatcher's read of the forks a being runs, for the `you:` line.
    pub const DISPATCH_FORKS_LIST: Name = Name::new("dispatch.forks.list");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const FRAME_BUILD: Name = Name::new("board.frame.build");
    pub const FRAME_PEEK: Name = Name::new("board.frame.peek");
    pub const FRAME_READ: Name = Name::new("board.frame.read");
    pub const FRAME_FOLD: Name = Name::new("board.frame.fold");
    pub const FRAME_DROP: Name = Name::new("board.frame.drop");
    pub const EXPAND: Name = Name::new("board.expand");
    pub const LAYOUT_SET: Name = Name::new("board.layout.set");
    pub const PIN_PUT: Name = Name::new("board.pin.put");
    pub const PIN_DROP: Name = Name::new("board.pin.drop");
    pub const ROOM_PIN_PUT: Name = Name::new("board.room_pin.put");
    pub const ROOM_PIN_DROP: Name = Name::new("board.room_pin.drop");
    pub const ROOM_PIN_READ: Name = Name::new("board.room_pin.read");
    pub const ROOM_PIN_POLICY_SET: Name = Name::new("board.room_pin_policy.set");
    pub const ROOM_PIN_POLICY_READ: Name = Name::new("board.room_pin_policy.read");
}

/// The port other packs fill with a section of the frame, and its one operation.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const SECTION: Name = Name::new("board.section");
    /// One section's rows for one reader: request [`crate::forms::SectionRequest`], answer [`crate::forms::SectionAnswer`].
    pub const FILL: Name = Name::new("board.section.fill");
}

/// Its Setting keys. Those that shaped the board are read from its views now (`presets`): their names still
/// reach the same values through the verbs of Setting (`Declaration::retired_keys`).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The most tokens a view may take, and any block of it. Unset: there is no such limit.
    pub const CONTEXT_CEILING: Name = Name::new("board.context.ceiling");
    /// The most bytes of a pinned row's own words that a pin's line carries. Unset: all of them. 0: none, the line is
    /// the row's handle and the pin's reason.
    pub const PINS_TEXT_BYTES: Name = Name::new("board.pins.text_bytes");
    pub const RECALL_PUSH_FLOOR: Name = Name::new("board.recall.push_floor");
    pub const START_COUNT: Name = Name::new("board.start.count");
    pub const START_BYTES: Name = Name::new("board.start.bytes");
    pub const START_DEADLINE_MS: Name = Name::new("board.start.deadline_ms");
    pub const START_RANK_MS: Name = Name::new("board.start.rank_ms");
    pub const START_RANKING: Name = Name::new("board.start.ranking");
    pub const START_JUDGE: Name = Name::new("board.start.judge");
    pub const START_FIT: Name = Name::new("board.start.fit");
    pub const START_LABELS_MIN: Name = Name::new("board.start.labels_min");
    /// The total cap of a frame, in tokens.
    pub const BUDGET_TOTAL: Name = Name::new("board.budget.total");
    /// The share of the cap each section may take, by section key, in percent.
    pub const BUDGET_SECTION: Name = Name::new("board.budget.section");
    /// The most rows a section shows, by section key; the rest is behind a cursor.
    pub const ROWS_SECTION: Name = Name::new("board.rows.section");
    /// The order in which sections collapse under the cap.
    pub const COLLAPSE_ORDER: Name = Name::new("board.collapse_order");
    /// The Owner's default layout: the layout of a reader who has set none. A Map from a section key to a Map
    /// with `share` (Int, percent) and `folded` (Bool).
    pub const LAYOUT_DEFAULT: Name = Name::new("board.layout.default");
    /// The Owner's override: its sections are laid over a reader's own layout. The same Map.
    pub const LAYOUT_OVERRIDE: Name = Name::new("board.layout.override");
    /// The rows a fold line names beside one count before it adds `+N`.
    pub const FOLD_ATTENTION_ROWS: Name = Name::new("board.fold.attention_rows");
    /// RISKY. True: the text of a row is escaped, quoted data inside a fence.
    pub const OUTSIDE_TEXT_FENCED_AS_DATA: Name = Name::new("board.outside_text.fenced_as_data");
}

/// The effects its writes reach: rows of its own kinds. Unguarded.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const FRAME_ROWS: Name = Name::new("board.frame_rows");
    pub const LAYOUT_ROWS: Name = Name::new("board.layout_rows");
    pub const PIN_ROWS: Name = Name::new("board.pin_rows");
}

/// The words of its answers and refusals.
pub mod words {
    use core_pack_api::base::register::Name;
    /// A receipt word: the caller has nothing to read here; no frame and no row.
    pub const NONE: Name = Name::new("board.none");
    /// No kept frame of that id at the call's place.
    pub const FRAME_GONE: Name = Name::new("board.frame_gone");
    /// A source of the kept frame is missing or hidden from today's reader: the whole frame is refused.
    pub const SOURCE_HIDDEN: Name = Name::new("board.source_hidden");
    /// The line asked for is of an older frame than the reader's last.
    pub const STALE_FRAME: Name = Name::new("board.stale_frame");
    /// The frame's turn was folded: its hash stands, its lines are gone.
    pub const BEYOND_FOLD: Name = Name::new("board.beyond_fold");
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("board.input_unreadable");
    /// A layout edit breaks a rule of the layout (a key, a share, a bound).
    pub const LAYOUT_REFUSED: Name = Name::new("board.layout_refused");
    /// No current room membership at this place for the requested pin.
    pub const NOT_IN_ROOM: Name = Name::new("board.not_in_room");
    /// Only the room's owner or an admin may make this change.
    pub const NOT_ROOM_MANAGER: Name = Name::new("board.not_room_manager");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("board.no_such_entry");

    pub const ERRORS: &[Name] = &[
        FRAME_GONE,
        SOURCE_HIDDEN,
        STALE_FRAME,
        BEYOND_FOLD,
        INPUT_UNREADABLE,
        LAYOUT_REFUSED,
        NOT_IN_ROOM,
        NOT_ROOM_MANAGER,
        NO_SUCH_ENTRY,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> BoardBody {
    BoardBody::new()
}
