//! The **standq** pack (standing questions): a typed question kept as a row and asked of every unit of a set; each
//! answer is a claim about its unit, asked again when the unit changes or when due, and labelled by the later fact the
//! question's binding names. It scores nothing and learns nothing: scoring is `typed-judgments`' (it reads the labels
//! through [`verbs::LABELS`]), learning from the labels is `experiment-loop`'s.
//!
//! Design: the pack design "standing-questions" (designed, read, revised); its brief, sections 2, 3 and 6.
//!
//! What it declares:
//! - the kinds [`kinds::QUESTION`] (an entity of Memory's for each version, its claims beside it, and a row of its
//!   ids written from it), [`kinds::ANSWER`] (a claim of
//!   Memory's about its unit), [`kinds::LABEL`] and [`kinds::WINDOW`] (rows of tables of its own, derived);
//! - the verbs of [`verbs`], each the power a caller's Grant names;
//! - the Setting keys of [`keys`], every one NORMAL;
//! - the jobs `standq.refresh` (on a cadence) and `standq.close` (armed for one answer);
//! - its words ([`words`]).
//!
//! The pure rules ported from the old code sit in modules of their own (`PORTED.md`).

mod body;
pub mod criteria;
mod declaration;
pub mod forms;
pub mod outcome_binding;
pub mod outcome_label;
pub mod question_definition;
pub mod read_frontier;
pub mod refresh_plan;
pub mod unit_context;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_sweep;

pub use body::StandqBody;
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("standq");

/// Its kinds and the tables of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One version of a question: an entity of Memory's, its label the question's words (so the core's search finds
    /// it), with its answer type, options and criteria as claims about it of the kinds below. The first version's id
    /// is the question's id; a later version names the first as its source, so an erase of the first takes it.
    pub const QUESTION: Name = Name::new("standq.question");
    /// What a version keeps of ids, selectors, numbers and moments: its units, joins, binding, keeping, writer and
    /// the ids of its claims. A row of a table of its own, written from the version's entity in the same batch.
    pub const VERSION: Name = Name::new("standq.version");
    pub const TABLE_VERSION: Name = Name::new("standq.version");
    /// The claims about a version's entity: its answer type, a choice's options, and its three lists of criteria.
    pub const ANSWER_TYPE: Name = Name::new("standq.answer_type");
    pub const OPTION: Name = Name::new("standq.option");
    pub const YES_IF_ALL: Name = Name::new("standq.yes_if_all");
    pub const NO_IF_ANY: Name = Name::new("standq.no_if_any");
    pub const NOT_A_REASON_TO_SAY_NO: Name = Name::new("standq.not_a_reason_to_say_no");
    /// One answer: a claim about its unit, with the question's version and the rows it was read from as sources.
    pub const ANSWER: Name = Name::new("standq.answer");
    /// One label of one answer by one fact (or by silence). A row of a table of its own, read by the readers of
    /// its sources (the answer, and the fact where there is one).
    pub const LABEL: Name = Name::new("standq.label");
    pub const TABLE_LABEL: Name = Name::new("standq.label");
    /// The window of one answer: closed or not, when, and whether a fact came. Read by the readers of its answer.
    pub const WINDOW: Name = Name::new("standq.window");
    pub const TABLE_WINDOW: Name = Name::new("standq.window");
    /// The state of one question across its versions (current version, paused, ended, last refresh, retry):
    /// ids, states and moments only, written from the first version's entity.
    pub const HEAD: Name = Name::new("standq.head");
    pub const TABLE_HEAD: Name = Name::new("standq.head");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// A question with its answers, labels and windows, as far as the caller may read its units.
    pub const READ: Name = Name::new("standq.read");
    /// The questions of the place.
    pub const LIST: Name = Name::new("standq.list");
    /// The label rows of a question (and version), with a cursor: the read `typed-judgments` fits on.
    pub const LABELS: Name = Name::new("standq.labels");
    pub const CREATE: Name = Name::new("standq.create");
    /// Writes a new version; the edit back writes one more.
    pub const EDIT: Name = Name::new("standq.edit");
    pub const PAUSE: Name = Name::new("standq.pause");
    pub const RESUME: Name = Name::new("standq.resume");
    pub const END: Name = Name::new("standq.end");
    /// One typed decision for each unit of the question's current version; a unit not evaluated lands nothing.
    pub const ASK: Name = Name::new("standq.ask");
    /// Withdraws what an ask landed.
    pub const WITHDRAW: Name = Name::new("standq.withdraw");
    /// The job's own verb: units that changed and questions that are due, each unit asked again as a new act.
    pub const REFRESH: Name = Name::new("standq.refresh");
    /// The entry that hears the kinds a binding names: writes a label and closes the window.
    pub const PROJECT: Name = Name::new("standq.project");
    /// The job armed for one answer at its window's end: writes the window, and a label by silence when bound so.
    pub const CLOSE: Name = Name::new("standq.close");
}

/// Its Setting keys: every one NORMAL (the brief's ruling (a)).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The cadence of the job `standq.refresh`: one day, at night.
    pub const REFRESH_EVERY: Name = Name::new("standq.refresh.every");
    /// Seconds a question waits after a refresh that failed (old `FAILED_REFRESH_HOLD_SECS`, 300).
    pub const REFRESH_RETRY: Name = Name::new("standq.refresh.retry");
    /// Seconds one ask over an artifact's units may take (old `ASK_DEADLINE`, 300). Not set by default: no deadline.
    pub const ASK_DEADLINE: Name = Name::new("standq.ask.deadline");
    /// Readable neighbours of a unit one answer may rest on (old `MAX_NEIGHBORS`, 16).
    pub const ASK_NEIGHBOURS: Name = Name::new("standq.ask.neighbours");
    /// Neighbours looked at to find them (old `MAX_NEIGHBOR_SCAN`, 4096). Not set by default: every one.
    pub const ASK_NEIGHBOUR_SCAN: Name = Name::new("standq.ask.neighbour_scan");
    /// Bytes of sources handed to one decision (old `MAX_SOURCE_BYTES`, 1048576). Not set by default: any size.
    pub const ASK_SOURCE_BYTES: Name = Name::new("standq.ask.source_bytes");
}

/// The effects its writes reach. Unguarded.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const QUESTION_ROWS: Name = Name::new("standq.question_rows");
    pub const ANSWERS: Name = Name::new("standq.answers");
    pub const LABEL_ROWS: Name = Name::new("standq.label_rows");
}

/// The forms of its verbs' inputs and outputs, by name (`forms.rs` holds them).
pub mod form_names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("standq.form.nothing");
    pub const QUESTION_AUTHORED: Name = Name::new("standq.form.question_authored");
    pub const QUESTION_EDITED: Name = Name::new("standq.form.question_edited");
    pub const QUESTION_NAMED: Name = Name::new("standq.form.question_named");
    pub const QUESTION_WRITTEN: Name = Name::new("standq.form.question_written");
    pub const QUESTION_ASKED: Name = Name::new("standq.form.question_asked");
    pub const QUESTION_SHOWN: Name = Name::new("standq.form.question_shown");
    pub const QUESTIONS_SHOWN: Name = Name::new("standq.form.questions_shown");
    pub const ASK_ASKED: Name = Name::new("standq.form.ask_asked");
    pub const ASK_DONE: Name = Name::new("standq.form.ask_done");
    pub const WITHDRAW_ASKED: Name = Name::new("standq.form.withdraw_asked");
    pub const WITHDRAWN: Name = Name::new("standq.form.withdrawn");
    pub const REFRESH_DONE: Name = Name::new("standq.form.refresh_done");
    pub const LABELS_ASKED: Name = Name::new("standq.form.labels_asked");
    pub const LABELS_SHOWN: Name = Name::new("standq.form.labels_shown");
    pub const LABELS_WRITTEN: Name = Name::new("standq.form.labels_written");
    pub const WINDOW_CLOSED: Name = Name::new("standq.form.window_closed");
    /// Stored forms.
    pub const VERSION_ROW: Name = Name::new("standq.form.version_row");
    pub const HEAD_ROW: Name = Name::new("standq.form.head_row");
    pub const ANSWER_VALUE: Name = Name::new("standq.form.answer_value");
    pub const LABEL_ROW: Name = Name::new("standq.form.label_row");
    pub const WINDOW_ROW: Name = Name::new("standq.form.window_row");
}

/// The words a receipt or a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// An answer landed.
    pub const LANDED: Name = Name::new("standq.landed");
    /// A label was written.
    pub const LABELLED: Name = Name::new("standq.labelled");
    /// A window closed with no fact.
    pub const CLOSED_NO_FACT: Name = Name::new("standq.closed_no_fact");
    /// An answer whose place its room no longer reads.
    pub const STALE_UNIT: Name = Name::new("standq.stale_unit");
    /// A unit that could not be evaluated: nothing landed and it is no "no".
    pub const NOT_EVALUATED: Name = Name::new("standq.not_evaluated");
    /// The input does not decode as the verb's form, or has bytes after it.
    pub const INPUT_UNREADABLE: Name = Name::new("standq.input_unreadable");
    /// The definition is not a valid one (the reason follows the word).
    pub const DEFINITION_REFUSED: Name = Name::new("standq.definition_refused");
    /// No question with that id (and version) is shown at this place.
    pub const NO_SUCH_QUESTION: Name = Name::new("standq.no_such_question");
    /// The question is ended, or the edit is not of its current version.
    pub const NOT_CURRENT: Name = Name::new("standq.not_current");
    /// A stored row does not read as its form.
    pub const ROW_UNREADABLE: Name = Name::new("standq.row_unreadable");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("standq.no_such_entry");
    /// A unit asked for is not one of the question's current version.
    pub const NOT_A_UNIT: Name = Name::new("standq.not_a_unit");
    /// `standq.close` was called by hand, or before the window's end: only the pack's own job closes a window, at
    /// its end.
    pub const WINDOW_NOT_DUE: Name = Name::new("standq.window_not_due");
    /// A question or an ask names one unit twice: each unit is asked once.
    pub const UNIT_NAMED_TWICE: Name = Name::new("standq.unit_named_twice");
    pub const RECEIPTS: &[Name] = &[LANDED, LABELLED, CLOSED_NO_FACT, STALE_UNIT, NOT_EVALUATED];
    pub const ERRORS: &[Name] = &[INPUT_UNREADABLE, DEFINITION_REFUSED, NO_SUCH_QUESTION, NOT_CURRENT, NOT_A_UNIT, ROW_UNREADABLE, NO_SUCH_ENTRY, WINDOW_NOT_DUE, UNIT_NAMED_TWICE];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> StandqBody {
    StandqBody::new()
}
