//! The **call-volume** pack (name `volume`): the question on an unusual volume of calls.
//!
//! A crossing (one caller's tally, or one verb's, past its threshold in a window) opens ONE question for its
//! subject and kind; a new crossing of that subject and kind folds into it as a count. The pack's job answers each open question in
//! order: a rule (a known caller under a Grant that covers the verb: a valid burst), then the typed path (need G9,
//! not built: no rung here), then a question of the pack `tasks` to the role that may answer. A threshold is a point at
//! which to ask and never a limit: no verb here slows, holds or refuses a call.
//!
//! Every name the pack declares is a constant here.

mod body;
mod declaration;
pub mod forms;
pub mod ladder;

#[cfg(test)]
mod tests;

pub use body::{VolumeBody, question_key};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("volume");

/// Its kinds and their tables.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One question about one subject (a caller or a verb) and one kind of crossing: counts, names and states, no
    /// content of a call. A caller's question is kept under the caller's id and goes with the erase of the caller.
    pub const QUESTION: Name = Name::new("volume.question");
    pub const TABLE_QUESTION: Name = Name::new("volume.question");
    /// Where the sweep at one place stopped: the key of the last question it took.
    pub const SWEEP_PLACE: Name = Name::new("volume.sweep_place");
    pub const TABLE_SWEEP_PLACE: Name = Name::new("volume.sweep_place");
    /// The core's kind of a person or an agent: a caller's question goes with its erase.
    pub const PERSON: Name = Name::new("people.person");
}

/// The kinds of crossing. One question per subject and kind; another pack that reports names its own kind.
pub mod crossing {
    use core_pack_api::base::register::Name;
    /// A tally of calls past `volume.per_caller` or `volume.per_verb`: the one kind the Grant rule may answer.
    pub const CALLS: Name = Name::new("volume.calls");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Opens (or counts into) the question of one crossing.
    pub const REPORT: Name = Name::new("volume.report");
    /// The job's act: the rule, else the typed question, else a question to a person, for each open question.
    pub const SWEEP: Name = Name::new("volume.sweep");
    /// The entry that hears the erase of a person or an agent: only the core calls it.
    pub const HEARD: Name = Name::new("volume.heard");
    /// An Owner's or an Admin's later word: a bot, or a valid burst.
    pub const LABEL: Name = Name::new("volume.label");
    pub const QUESTIONS: Name = Name::new("volume.questions");
    pub const GET: Name = Name::new("volume.get");
}

/// Its Setting keys (the brief, section 2). Every one is NORMAL (ruling (a)).
pub mod keys {
    use core_pack_api::base::register::Name;
    pub const ON: Name = Name::new("volume.on");
    pub const WINDOW: Name = Name::new("volume.window");
    pub const PER_VERB: Name = Name::new("volume.per_verb");
    pub const PER_CALLER: Name = Name::new("volume.per_caller");
    pub const SWEEP_EVERY: Name = Name::new("volume.sweep.every");
    pub const SWEEP_PAGE: Name = Name::new("volume.sweep.page");
    pub const ANSWER_COVERS_SECONDS: Name = Name::new("volume.answer.covers_seconds");
    pub const OUTCOME_HORIZON_SECONDS: Name = Name::new("volume.outcome.horizon_seconds");
    pub const QUESTION_MAX_NAMES: Name = Name::new("volume.question.max_names");
}

/// The one effect its writes reach: the rows of its questions change. Unguarded.
pub const EFFECT_QUESTION_ROWS: Name = Name::new("volume.question_rows");

/// The verbs of other packs it calls from its own job (names published by `tasks`).
pub mod outside {
    use core_pack_api::base::register::Name;
    // NAMES[tasks]
    pub const TASKS_ASK: Name = Name::new("tasks.ask");
    /// The withdrawal of an ask the pack made, when an erase scrubs the question it asked about.
    pub const TASKS_ASK_WITHDRAW: Name = Name::new("tasks.ask.withdraw");
    /// The table of `tasks` the sweep reads an ask's settlement from (key `<ask>/settlement`). NAMES[tasks], section 4.
    pub const TASKS_SETTLEMENT: Name = Name::new("tasks.settlement");
    /// The read of an ask's state, when the sweep waited past `volume.answer.covers_seconds` on its settlement.
    pub const TASKS_GET: Name = Name::new("tasks.get");
    /// The words of `tasks` that refuse a withdrawal because the ask no longer stands: settled, withdrawn by
    /// another (the Owner's cancel), or gone. Any other refusal (the Gate's) keeps the withdrawal owed.
    pub const TASKS_ASK_ENDED: [Name; 2] = [Name::new("tasks.not_in_that_state"), Name::new("tasks.no_such_task")];
}

/// Refusal words. The pack declares no receipt word: no act of its ends in one.
pub mod words {
    use core_pack_api::base::register::Name;

    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("volume.input_unreadable");
    /// A stored question does not read in its form.
    pub const ROW_UNREADABLE: Name = Name::new("volume.row_unreadable");
    /// No question with that id at the call's place (or not shown to the caller).
    pub const NO_SUCH_QUESTION: Name = Name::new("volume.no_such_question");
    /// A report at a place the standing question of its subject and kind is not inside.
    pub const QUESTION_STANDS_ELSEWHERE: Name = Name::new("volume.question_stands_elsewhere");
    /// A label past the key `volume.outcome.horizon_seconds`.
    pub const PAST_HORIZON: Name = Name::new("volume.past_horizon");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("volume.no_such_entry");
    pub const ERRORS: &[Name] = &[INPUT_UNREADABLE, ROW_UNREADABLE, NO_SUCH_QUESTION, QUESTION_STANDS_ELSEWHERE, PAST_HORIZON, NO_SUCH_ENTRY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> VolumeBody {
    VolumeBody::new()
}
