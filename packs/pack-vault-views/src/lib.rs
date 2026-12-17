//! The **views** pack (slug `vault-views`): it answers one question for a person or an agent, "what needs you, and
//! in which order". It composes that from rows the core and other packs keep (open asks, proposals a run left for
//! review, the ends of runs, activity items) and stores only a reader's marks and the activity items.
//!
//! The pack's brief: "Pack brief: vault-views", sections 2 (the declaration), 3 (the old code), 6 (the gate).
//! Every name the pack declares is a constant here.

mod body;
mod declaration;
pub mod forms;
pub mod order;


#[cfg(test)]
mod tests;

pub use body::ViewsBody;
pub use declaration::declaration;

/// Every form this pack's declaration names, once each, with its
/// Rust type (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("views");

/// Its kinds of row, each a table of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One reader's mark on one item (seen, later, done) and until when. Key: the reader's id, then the item's key.
    pub const MARK: Name = Name::new("views.mark");
    /// One activity item: what happened, the row it is about, who it concerns. It names the row it is about as its
    /// source, so the view gives it only to those who may read that row, and an erase of that row takes it.
    // NEED[G50]: the brief names a NOTIFICATION kind of the core's; the core declares none, so the item is a kind of
    // this pack's own.
    pub const ACTIVITY_ITEM: Name = Name::new("views.activity_item");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Open asks grouped by place, the most urgent first; proposals grouped by the run that made them.
    pub const NEEDS_YOU: Name = Name::new("views.needs_you");
    /// Activity items at the call's place, one line for each thread or run, newest first.
    pub const ACTIVITY: Name = Name::new("views.activity");
    /// One agent's slice of the rows `views.needs_you` and `views.activity` give, in the same order.
    // CHOICE[agent-inbox]: an agent's inbox is one view here, though its rows are mostly channel threads.
    pub const AGENT_INBOX: Name = Name::new("views.agent_inbox");
    /// Write one activity item; another pack calls it for an event of its own.
    pub const ACTIVITY_ADD: Name = Name::new("views.activity.add");
    /// The caller's own mark on an item.
    pub const MARK: Name = Name::new("views.mark");
    /// The filler's entry of `board.section` (the INBOX section of an agent's board).
    pub const BOARD_SECTION: Name = Name::new("views.board_section");
}

/// The section key of `board.section` this pack fills: its slug.
pub const SECTION_KEY: &str = "vault-views";

/// The port it fills: the context board's section.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const BOARD_SECTION: Name = Name::new("board.section");
    pub const BOARD_SECTION_FILL: Name = Name::new("board.section.fill");
}

/// Its Setting keys; every default is the old code's number.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// What `views.needs_you` shows first: `views.show.exceptions` or `views.show.everything`.
    pub const NEEDS_YOU_SHOW: Name = Name::new("views.needs_you.show");
    /// Rows read at once (old `INBOX_PAGE_DEFAULT`, 100).
    pub const PAGE_DEFAULT: Name = Name::new("views.page_default");
    /// Rows looked at in one window to fill a page past rows the reader is not delivered (old `INBOX_SCAN_WINDOW`, 256).
    pub const SCAN_WINDOW: Name = Name::new("views.scan_window");
    /// Bytes of an item's line quoted in one row of the board's section (old `REVIEW_REASON_SHOWN_BYTES`, 160).
    pub const SECTION_REASON_BYTES: Name = Name::new("views.section.reason_bytes");
    /// The two values of [`NEEDS_YOU_SHOW`].
    pub const SHOW_EXCEPTIONS: Name = Name::new("views.show.exceptions");
    pub const SHOW_EVERYTHING: Name = Name::new("views.show.everything");
}

/// The one effect its writes reach: its own rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("views.rows");

/// The words a receipt or a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// Receipt: a mark was set, changed or taken back (an act that left the mark as it was names no word).
    pub const MARKED: Name = Name::new("views.marked");
    /// Receipt: an activity item was written (a replay that found it written names no word).
    pub const NOTED: Name = Name::new("views.noted");
    /// A reader named another reader's mark.
    pub const NOT_YOUR_MARK: Name = Name::new("views.not_your_mark");
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("views.input_unreadable");
    /// The item named is not one the caller's view gives.
    pub const NO_SUCH_ITEM: Name = Name::new("views.no_such_item");
    /// An activity item or a mark over a bound of the code (the ceiling is named in the refusal's text).
    pub const TOO_LARGE: Name = Name::new("views.too_large");
    /// A page of no rows was asked (old `inbox_list`: "limit must be at least 1"; no ceiling cuts the ask).
    pub const PAGE_ZERO: Name = Name::new("views.page_zero");
    /// A mark "later" that names no moment: it would hide the item with no end, as "done" does.
    pub const LATER_NEEDS_UNTIL: Name = Name::new("views.later_needs_until");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("views.no_such_entry");

    pub const RECEIPTS: &[Name] = &[MARKED, NOTED];
    pub const ERRORS: &[Name] = &[NOT_YOUR_MARK, INPUT_UNREADABLE, NO_SUCH_ITEM, TOO_LARGE, PAGE_ZERO, LATER_NEEDS_UNTIL, NO_SUCH_ENTRY];
}

/// The purposes of the ids it makes.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// An activity item: its place, the producer that acted, what happened and the producer's event (old
    /// `NOTIFICATION_ID_DOMAIN`).
    pub const ACTIVITY_ITEM: Purpose = Purpose::new("views.activity_item");
    /// A reader's mark on one item.
    pub const MARK: Purpose = Purpose::new("views.mark");
    /// The group of the lines about one row (a thread, a run).
    pub const GROUP: Purpose = Purpose::new("views.group");
    pub const ALL: &[Purpose] = &[ACTIVITY_ITEM, MARK, GROUP];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> ViewsBody {
    ViewsBody
}
