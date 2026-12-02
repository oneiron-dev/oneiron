//! The **budget** pack (budget presets): as a line runs low it says so. At each level of the line's cap it gives the
//! working agent the level's words (`plan`, `land`) and tells the people the level names, once in a period. A level
//! only tells: the hold, the count and the cap are Line's, and work is refused by the cap alone.
//!
//! A host adds it with [`declaration`] and [`body`]. Every name it declares is a constant here.

mod body;
mod declaration;
pub mod forms;
pub mod ladder;

#[cfg(test)]
mod tests;

pub use body::BudgetBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("budget");

/// Its one kind and the table of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// That a level of a line was told in a period: when and to whom; no amount, no word of content. It travels, so
    /// that another machine does not tell again. Keyed by line, period, cap and level ([`crate::forms::told_key`]).
    pub const TOLD: Name = Name::new("budget.told");
    pub const TABLE_TOLD: Name = Name::new("budget.told");
}

/// Its one verb. The brief's read `budget.left` (what is left of the line the caller's own work is paid on) is not
/// declared: the core gives a body no read of that line (need G151), and a verb no code ends in is a promise not kept.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// The entry of the pack's one kind of work, of the same name: the hook enqueues a piece and only the core
    /// runs it. It writes the marks of the levels newly passed, in one commit. Nobody calls it by hand.
    pub const TELL: Name = Name::new("budget.tell");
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
    /// The value of `budget.levels` in force is not a list of levels.
    pub const LEVELS_UNREADABLE: Name = Name::new("budget.levels_unreadable");
    /// The hook was handed a point that is not the moment `BudgetHit` with a line's numbers.
    pub const HOOK_POINT_UNREADABLE: Name = Name::new("budget.hook_point_unreadable");
    /// The body was called with a name that is not one of its verbs or hooks.
    pub const NO_SUCH_ENTRY: Name = Name::new("budget.no_such_entry");
    pub const ERRORS: &[Name] = &[INPUT_UNREADABLE, LEVELS_UNREADABLE, HOOK_POINT_UNREADABLE, NO_SUCH_ENTRY];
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
