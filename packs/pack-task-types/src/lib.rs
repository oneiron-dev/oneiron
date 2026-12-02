//! The **tasktype** pack: the learned tree of task types (ARCH-0079 `#task-type`). It answers one question once,
//! for every reader: what kind of task is this? It keeps the world's tree of types, with its versions and a project's fork,
//! and places each task and each spawn in it.
//!
//! - [`tree`]: the tree's vocabulary and its upkeep rules (a split, a merge, a fork, a promotion), values in and
//!   values out. Old `task_type/mod.rs`, `split.rs`, `promote.rs`.
//! - [`placement`]: the options a placement chooses from (the tree's live types) and the rule rung's keyword
//!   reading, under the law "missing is invalid, and unsure uses the root". Old `task_type/placement.rs`.
//! - [`body`]: the verbs over Memory's rows; [`declaration`]: the data the core carries the pack by.

mod body;
mod declaration;
pub mod forms;
pub mod placement;
pub mod tree;

#[cfg(test)]
mod tests;

pub use body::TaskTypesBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("tasktype");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One version of a tree (a world's, or one project's fork): a row of the pack's own table, written once.
    pub const TREE: Name = Name::new("tasktype.tree");
    /// This task or this spawn is of this type in this version of the tree, by a judgment or by a person's pin. A
    /// row of the pack's own table that names the placed row as its source: read by the readers of that row, and
    /// erased with it.
    pub const PLACEMENT: Name = Name::new("tasktype.placement");
}

/// Its verbs. Each is also the power a caller's Grant must name (a power is a verb's name).
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const PLACE: Name = Name::new("tasktype.place");
    pub const PIN: Name = Name::new("tasktype.pin");
    pub const UNPIN: Name = Name::new("tasktype.unpin");
    pub const PROPOSE: Name = Name::new("tasktype.tree.propose");
    pub const OF: Name = Name::new("tasktype.of");
    pub const TREE_READ: Name = Name::new("tasktype.tree.read");
    pub const PATH: Name = Name::new("tasktype.path");
}

/// Its Setting keys: three of the four numbers the old code held as constants, each with today's value. The fourth
/// (old `HINT_PROBABILITY`, the rule rung's chance for a kind hint alone) is declared when a judgment reads it (G9).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Runs each winner needs before a disagreement can split a type (old `SPLIT_MIN_RUNS_PER_WINNER`, 3).
    pub const SPLIT_MIN_RUNS_PER_WINNER: Name = Name::new("tasktype.split.min_runs_per_winner");
    /// Held-out runs a fork's leaf needs before it may take the upstream name (old `PROMOTE_MIN_HELD_OUT_RUNS`, 8).
    pub const PROMOTE_MIN_HELD_OUT_RUNS: Name = Name::new("tasktype.promote.min_held_out_runs");
    /// Below this many receipts a leaf borrows its parent's numbers (old `THIN_LEAF_MIN_RECEIPTS`, 8).
    pub const THIN_LEAF_MIN_RECEIPTS: Name = Name::new("tasktype.thin_leaf.min_receipts");
}

/// The one effect its writes reach: the pack's rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("tasktype.rows");

/// The words of its receipts and its refusals.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The words a done act's receipt ends in: a placement made, a pin set, a new version of a tree, a fork made.
    pub const PLACED: Name = Name::new("tasktype.placed");
    pub const PINNED: Name = Name::new("tasktype.pinned");
    pub const RESHAPED: Name = Name::new("tasktype.reshaped");
    pub const FORKED: Name = Name::new("tasktype.forked");
    pub const RECEIPTS: &[Name] = &[PLACED, PINNED, RESHAPED, FORKED];

    /// A type that is not a live type of the tree in force (or of the version asked).
    pub const UNKNOWN_TYPE: Name = Name::new("tasktype.unknown_type");
    /// The input's arguments do not decode as the verb's form.
    pub const INPUT_UNREADABLE: Name = Name::new("tasktype.input_unreadable");
    /// The input is over a ceiling of the code (named in the refusal's text).
    pub const INPUT_TOO_LARGE: Name = Name::new("tasktype.input_too_large");
    /// No version of the tree under that name at the call's place.
    pub const NO_SUCH_VERSION: Name = Name::new("tasktype.no_such_version");
    /// A proposal read from a version that is no longer the newest at the call's place.
    pub const VERSION_MOVED: Name = Name::new("tasktype.version_moved");
    /// A proposed change the tree's rules refuse (the text names the rule, and the key when a key would let it in).
    pub const CHANGE_REFUSED: Name = Name::new("tasktype.change_refused");
    /// The placed row is not there, or the caller is not shown it.
    pub const NO_SUCH_ROW: Name = Name::new("tasktype.no_such_row");
    /// A row a proposal rests on is not proved to be a run's outcome. Only the read verb of the pack that owns the
    /// outcomes of runs says so; until one is published, every proposal that rests on rows is refused with this.
    pub const NOT_A_RUN: Name = Name::new("tasktype.not_a_run");
    /// A stored row of the pack does not read as its form.
    pub const ROW_UNREADABLE: Name = Name::new("tasktype.row_unreadable");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("tasktype.no_such_entry");
    pub const ERRORS: &[Name] = &[
        UNKNOWN_TYPE, INPUT_UNREADABLE, INPUT_TOO_LARGE, NO_SUCH_VERSION, VERSION_MOVED, CHANGE_REFUSED, NO_SUCH_ROW,
        NOT_A_RUN, ROW_UNREADABLE, NO_SUCH_ENTRY,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> TaskTypesBody {
    TaskTypesBody::new()
}

/// The start of a text, at most `at_most` bytes, cut on a character's edge.
pub(crate) fn cut(text: &str, at_most: usize) -> &str {
    let mut end = text.len().min(at_most);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
