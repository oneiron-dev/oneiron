//! The **budget** pack (budget presets): as a line runs low it says so. At each level of the line's cap it gives the
//! working agent the level's words (`plan`, `land`) and tells the people the level names, once in a period. A level
//! only tells: the hold, the count and the cap are Line's, and work is refused by the cap alone.
//!
//! A host adds it with [`declaration`], [`body`] and [`forms`]. Every name it declares is a constant here.
//!
//! It also keeps the Owner's signed provider limits ([`policy`]) in the vault: `budget.limits.change` takes one
//! direct, signed change into the append-only table `budget.limits`, and `budget.limits.read` and
//! [`limits_snapshot`] give back every entry kept, in the order they were accepted.

mod body;
mod declaration;
pub mod forms;
pub mod ladder;
mod limits;
pub mod policy;

#[cfg(test)]
mod tests;

pub use body::BudgetBody;
pub use declaration::{VERSION, declaration};
pub use limits::limits_snapshot;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("budget");

/// Its kinds and the tables of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// That a level of a line was told in a period: when and to whom; no amount, no word of content. It travels, so
    /// that another machine does not tell again. Keyed by line, period, cap and level ([`crate::forms::told_key`]).
    pub const TOLD: Name = Name::new("budget.told");
    pub const TABLE_TOLD: Name = Name::new("budget.told");
    /// One change of the provider limits as [`crate::policy::import`] accepted it: a [`crate::policy::Entry`], who
    /// signed it, when, and the change word for word. Append only: no body deletes or replaces a row of it. Keyed
    /// by its place in the history ([`crate::forms::limits_key`]).
    pub const LIMITS: Name = Name::new("budget.limits");
    pub const TABLE_LIMITS: Name = Name::new("budget.limits");
}

/// Its verbs. The brief's read `budget.left` (what is left of the line the caller's own work is paid on) is not
/// declared: the core gives a body no read of that line (need G151), and a verb no code ends in is a promise not kept.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// The entry of the pack's one kind of work, of the same name: the hook enqueues a piece and only the core
    /// runs it. It writes the marks of the levels newly passed, in one commit. Nobody calls it by hand.
    pub const TELL: Name = Name::new("budget.tell");
    /// One signed change of the provider limits, under its own power: a person's own direct call, for themselves.
    /// A [`crate::policy::Change`] in, the [`crate::policy::Entry`] kept out.
    pub const LIMITS_CHANGE: Name = Name::new("budget.limits.change");
    /// The provider limits the vault keeps, under its own power: nothing in, the [`crate::policy::Snapshot`] out.
    pub const LIMITS_READ: Name = Name::new("budget.limits.read");
}

/// Its Setting key, NORMAL: the pack stands before none of the four losses (the brief's ruling (a)). The brief's
/// second key, `budget.show` (whether an agent is shown what is left of its line at each turn), is not declared: no
/// code can read it until a turn is told to a pack (need BUDGET-N3); a key no code reads is a promise not kept.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The levels: a list, each entry a share of the cap in percent, a word and who is told.
    pub const LEVELS: Name = Name::new("budget.levels");
}

/// The hook after the host moment `BudgetHit` (after a hold and after a settle).
pub const HOOK_LEVEL: Name = Name::new("budget.level");

/// The one effect `budget.tell` reaches: the rows of `budget.told` change. Unguarded.
pub const EFFECT_TOLD_ROWS: Name = Name::new("budget.told_rows");

/// The one effect `budget.limits.change` reaches: a row is added to `budget.limits`. Unguarded.
pub const EFFECT_LIMITS_ROWS: Name = Name::new("budget.limits_rows");

/// The words the receipt of a telling ends in: the words the agent was given, or `budget.told` for a mark with none.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const PLAN: Name = Name::new("budget.plan");
    pub const LAND: Name = Name::new("budget.land");
    pub const TOLD: Name = Name::new("budget.told");
    pub const ALL: &[Name] = &[PLAN, LAND, TOLD];
}

/// The refusals the pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The bytes handed to `budget.tell` are not a telling the hook made.
    pub const INPUT_UNREADABLE: Name = Name::new("budget.input_unreadable");
    /// The hook was handed a point that is not the moment `BudgetHit` with a line's numbers.
    pub const HOOK_POINT_UNREADABLE: Name = Name::new("budget.hook_point_unreadable");
    /// The body was called with a name that is not one of its verbs or hooks.
    pub const NO_SUCH_ENTRY: Name = Name::new("budget.no_such_entry");
    /// A change of the limits that is not the direct, signed word of the person who calls, for themselves
    /// (`policy::Error::Unauthenticated`): an act for someone else, a call another body made, a caller who is not
    /// a person, or an act the evidence of this act does not vouch for.
    pub const LIMITS_UNAUTHENTICATED: Name = Name::new("budget.limits_unauthenticated");
    /// A change, or a stored entry, that does not read or does not hold (`policy::Error::Invalid`).
    pub const LIMITS_INVALID: Name = Name::new("budget.limits_invalid");
    /// A change that is not the next revision of the document it replaces (`policy::Error::Conflict`).
    pub const LIMITS_CONFLICT: Name = Name::new("budget.limits_conflict");
    /// A change of someone who is not an Owner that does not only tighten (`policy::Error::Widening`).
    pub const LIMITS_WIDENING: Name = Name::new("budget.limits_widening");
    /// A change that swaps the unit of a line (`policy::Error::WrongUnit`).
    pub const LIMITS_WRONG_UNIT: Name = Name::new("budget.limits_wrong_unit");
    /// A change whose numbers do not fit (`policy::Error::Overflow`).
    pub const LIMITS_OVERFLOW: Name = Name::new("budget.limits_overflow");
    pub const ERRORS: &[Name] = &[
        INPUT_UNREADABLE,
        HOOK_POINT_UNREADABLE,
        NO_SUCH_ENTRY,
        LIMITS_UNAUTHENTICATED,
        LIMITS_INVALID,
        LIMITS_CONFLICT,
        LIMITS_WIDENING,
        LIMITS_WRONG_UNIT,
        LIMITS_OVERFLOW,
    ];
}

/// The pack's files, word for word from the old templates (COPY of `crates/oneiron-model/src/llm/budget/templates.rs`).
pub mod texts {
    /// The words of `plan` (old id `budget.plan.80`).
    pub const PLAN: &str = include_str!("../texts/plan.txt");
    /// The words of `land` (old id `budget.land.95`).
    pub const LAND: &str = include_str!("../texts/land.txt");
    /// The owner's digest at a stop; who reads it is Run's. CHOICE[digest-words].
    pub const OWNER_DIGEST: &str = include_str!("../texts/owner_digest.txt");
    /// The resume preamble; who reads it is Run's. CHOICE[digest-words].
    pub const RESUME_PREAMBLE: &str = include_str!("../texts/resume_preamble.txt");
    /// The short text that tells an agent how to read its line.
    pub const HOW_TO_READ_A_LINE: &str = include_str!("../texts/how_to_read_a_line.txt");
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> BudgetBody {
    BudgetBody::new()
}

/// Every form this pack's declaration names, once each, with its Rust type (the FormWalker seam):
/// [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}
