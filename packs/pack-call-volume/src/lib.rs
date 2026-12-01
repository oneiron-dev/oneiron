//! The **call-volume** pack (name `volume`): the question on an unusual volume of calls.
//!
//! A crossing (one caller's tally, or one verb's, past its threshold in a window) opens ONE question for its
//! subject; a new crossing of that subject folds into it as a count. The pack's job answers each open question in
//! order: a rule (a known caller under a Grant that covers the verb: a valid burst), then the typed path (need G9,
//! not built: skipped), then a question of the pack `tasks` to the role that may answer. A threshold is a point at
//! which to ask and never a limit: no verb here slows, holds or refuses a call.
//!
//! Every name the pack declares is a constant here.

mod body;
mod declaration;
pub mod forms;
pub mod ladder;

#[cfg(test)]
mod tests;

pub use body::VolumeBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("volume");

/// Its one kind and its table.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One question about one subject (a caller or a verb): counts, names and states, no content of a call.
    pub const QUESTION: Name = Name::new("volume.question");
    pub const TABLE_QUESTION: Name = Name::new("volume.question");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Opens (or counts into) the question of one crossing.
    pub const REPORT: Name = Name::new("volume.report");
    /// The job's act: the rule, else the typed question, else a question to a person, for each open question.
    pub const SWEEP: Name = Name::new("volume.sweep");
    /// The pack's own act when the question it asked of a person is settled.
    pub const ANSWER: Name = Name::new("volume.answer");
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
    // NAMES[tasks]
    pub const TASKS_GET: Name = Name::new("tasks.get");
}

/// Receipt words and refusal words.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const ASKED: Name = Name::new("volume.asked");
    pub const PASSED_BY_RULE: Name = Name::new("volume.passed_by_rule");
    pub const ANSWERED: Name = Name::new("volume.answered");
    pub const LABELLED: Name = Name::new("volume.labelled");
    pub const RECEIPTS: &[Name] = &[ASKED, PASSED_BY_RULE, ANSWERED, LABELLED];

    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("volume.input_unreadable");
    /// A stored question does not read in its form.
    pub const ROW_UNREADABLE: Name = Name::new("volume.row_unreadable");
    /// No question with that id at the call's place (or not shown to the caller).
    pub const NO_SUCH_QUESTION: Name = Name::new("volume.no_such_question");
    /// `volume.answer` is the pack's own act only.
    pub const NOT_OWN_ACT: Name = Name::new("volume.not_own_act");
    /// The asked question is not settled yet, or settled with no answer of the two.
    pub const NOT_SETTLED: Name = Name::new("volume.not_settled");
    /// A report names more names than the ceiling in code.
    pub const INPUT_TOO_LARGE: Name = Name::new("volume.input_too_large");
    /// A label past the key `volume.outcome.horizon_seconds`.
    pub const PAST_HORIZON: Name = Name::new("volume.past_horizon");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("volume.no_such_entry");
    pub const ERRORS: &[Name] = &[INPUT_UNREADABLE, ROW_UNREADABLE, NO_SUCH_QUESTION, NOT_OWN_ACT, NOT_SETTLED, INPUT_TOO_LARGE, PAST_HORIZON, NO_SUCH_ENTRY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> VolumeBody {
    VolumeBody::new()
}
