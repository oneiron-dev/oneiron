//! The **judge** pack (slug `typed-judgments`): scorers of typed questions. Below the core's one path of a typed
//! decision, it gives a typed question its score: which rungs score it (a rule, a head, the decision wire, the
//! precision rung, a label read, the large model), in which order under the call's clock, and how a rung's raw number
//! becomes a chance (the fit). Whether an act goes ahead, asks or is refused is the core's, and so is every question
//! to a person: this pack keeps no question to a person.
//!
//! A host adds it with [`declaration`] and [`body`]. Every name it declares is a constant here.
//!
//! What it declares:
//! - the kind [`kinds::FIT`]: one row per question, version, answer route, model and policy revision; numbers only;
//! - the verbs [`verbs::RUNGS`], [`verbs::FIT_READ`] and the job's verb [`verbs::FIT_RUN`];
//! - the Setting keys of [`keys`] that something reads today (`judge.rungs`, `judge.head`, `judge.fit.every`,
//!   `judge.side.ask_up_permille`), every one NORMAL; the others are named there and declared when the entry that reads
//!   them exists;
//! - the words [`words::ANSWERED`] and [`words::ABSTAINED`] (receipts) and its refusals.
//!
//! The pure parts: [`values`] (the value types, copied), [`walk`] (the order of the rungs and the one step up),
//! [`rung_read`] (a rung as a provider), [`generated`] (the generating rung), [`note`] (the note beside an answer), [`tournament`] (wide choices), [`fit`] (isotonic fit of raw chances), [`state`] (a state cut to a size).

mod body;
mod declaration;
pub mod fit;
pub mod forms;
pub mod generated;
pub mod model_forms;
pub mod note;
pub mod rung_read;
pub mod start;
pub mod state;
pub mod tournament;
pub mod values;
pub mod walk;

#[cfg(test)]
mod tests;

pub use body::JudgeBody;
pub use declaration::{VERSION, declaration, defaults};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("judge");

/// Its kind of row and the table of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A fitted map from raw chance to fitted chance for one question, version, answer route, model and policy
    /// revision. Derived from labelled answers; it keeps numbers only (no label's text, no answer's words, no key
    /// of a row it was fitted on).
    pub const FIT: Name = Name::new("judge.fit");
    pub const TABLE_FIT: Name = Name::new("judge.fit");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Which rungs are seated for the call's place: the rungs tried, in order, and whether each has an offer bound.
    pub const RUNGS: Name = Name::new("judge.rungs");
    /// The fits of one question at the call's place.
    pub const FIT_READ: Name = Name::new("judge.fit.read");
    /// The job's verb: fit each question and answer route that has enough labelled answers.
    pub const FIT_RUN: Name = Name::new("judge.fit.run");
    /// The read of the label rows of the pack `standing-questions` (its names page): the fit's one source.
    pub const STANDQ_LABELS: Name = Name::new("standq.labels");
}

/// Its Setting keys. Every one NORMAL (brief section 9, ruling (a)). DECLARED today: [`keys::RUNGS`], [`keys::HEAD`],
/// [`keys::FIT_EVERY`] and [`keys::SIDE_ASK_UP_PERMILLE`], the four something reads. The others are the names the brief
/// gives; each is declared, with today's number as its default, when the entry that fills `checkin.sure_model` reads it
/// (need G1).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// List of rung names (see [`super::rungs`]): the rungs tried, in order.
    pub const RUNGS: Name = Name::new("judge.rungs");
    /// Map question name -> the role of `model.roles` its head is bound under (set by `train.bind`).
    pub const HEAD: Name = Name::new("judge.head");
    /// false: fits are made and shown, the raw chance is used.
    pub const FIT_USE: Name = Name::new("judge.fit.use");
    /// The cadence of `judge.fit.run`.
    pub const FIT_EVERY: Name = Name::new("judge.fit.every");
    /// At or above it, the side chance "think more" steps the question up once.
    pub const SIDE_MORE_THOUGHT_PERMILLE: Name = Name::new("judge.side.more_thought_permille");
    /// At or above it, the answer is `judge.abstained` so that the core asks up.
    pub const SIDE_ASK_UP_PERMILLE: Name = Name::new("judge.side.ask_up_permille");
    /// The band inside which a first answer steps up once: its low end.
    pub const BAND_LOW_PERMILLE: Name = Name::new("judge.band.low_permille");
    /// Its high end.
    pub const BAND_HIGH_PERMILLE: Name = Name::new("judge.band.high_permille");
    /// Options one read of a rung takes; wider choices run as a tournament.
    pub const OPTIONS_MAX: Name = Name::new("judge.options.max");
    /// The fewest options a chunk of a tournament holds.
    pub const TOURNAMENT_CHUNK_MIN: Name = Name::new("judge.tournament.chunk_min");
    /// The most bytes of a question's text. No code reads or declares it: no question is dropped for its length.
    pub const QUESTION_TEXT_MAX_BYTES: Name = Name::new("judge.question.text_max_bytes");
    /// A state over it is cut to fit, not refused.
    pub const STATE_MAX_BYTES: Name = Name::new("judge.state.max_bytes");
    /// The most bytes of a score's level name.
    pub const SCORE_LEVEL_MAX_BYTES: Name = Name::new("judge.score_level.max_bytes");
    /// A note later than this many milliseconds is the template's.
    pub const NOTE_BUDGET_MS: Name = Name::new("judge.note.budget_ms");
    /// The most bytes of a note's task. No code reads or declares it: a note's task goes whole.
    pub const NOTE_TASK_MAX_BYTES: Name = Name::new("judge.note.task_max_bytes");
}

/// The names of the rungs, as the values of the list `judge.rungs` spell them.
pub mod rungs {
    pub const RULE: &str = "judge.rung.rule";
    pub const HEAD: &str = "judge.rung.head";
    pub const DECISION_WIRE: &str = "judge.rung.decision_wire";
    pub const PRECISION: &str = "judge.rung.precision";
    pub const LABEL_READ: &str = "judge.rung.label_read";
    pub const LARGE: &str = "judge.rung.large";
}

/// The job that fits; also the verb [`verbs::FIT_RUN`].
pub const JOB_FIT_RUN: Name = verbs::FIT_RUN;

/// The one effect its writes reach: the rows of `judge.fit` change. Unguarded.
pub const EFFECT_FIT_ROWS: Name = Name::new("judge.fit_rows");

/// The words of this pack.
pub mod words {
    use core_pack_api::base::register::Name;
    /// Receipt: a rung answered (with the rung and the model).
    pub const ANSWERED: Name = Name::new("judge.answered");
    /// Receipt: no rung answered (why: no rung fits, late, the rung refused).
    pub const ABSTAINED: Name = Name::new("judge.abstained");
    /// Receipt: a run of the fit whose read of the labelled answers was not served; it fitted and deleted nothing.
    pub const LABELS_NOT_SERVED: Name = Name::new("judge.labels_not_served");
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("judge.input_unreadable");
    /// The body was called with a name that is not one of its verbs or jobs.
    pub const NO_SUCH_ENTRY: Name = Name::new("judge.no_such_entry");
    /// A stored row of `judge.fit` does not read as its form.
    pub const ROW_UNREADABLE: Name = Name::new("judge.row_unreadable");

    /// More label rows than one run of the fit reads (a ceiling in code, `LABELS_READ_CEILING`).
    pub const LABELS_OVER_CEILING: Name = Name::new("judge.labels_over_ceiling");

    pub const RECEIPTS: &[Name] = &[ANSWERED, ABSTAINED, LABELS_NOT_SERVED];
    pub const ERRORS: &[Name] = &[INPUT_UNREADABLE, NO_SUCH_ENTRY, ROW_UNREADABLE, LABELS_OVER_CEILING];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> JudgeBody {
    JudgeBody::new()
}
