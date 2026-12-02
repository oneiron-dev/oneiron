//! The pack's input and output forms (postcard, inside the core's frame `ActInput::args`) and the stored form of
//! its one row (by name: `Draft::in_form`, read with `Row::read_in_form`). Enum variants are numbered in the order
//! written, from 0. A question holds counts, names and states: never what a call carried.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const REPORT_ARGS: Name = Name::new("volume.form.report_args");
    pub const REPORTED: Name = Name::new("volume.form.reported");
    pub const SWEEP_ARGS: Name = Name::new("volume.form.sweep_args");
    pub const SWEPT: Name = Name::new("volume.form.swept");
    /// The core's frame of heard changes (`HeardChanges`).
    pub const HEARD: Name = Name::new("volume.form.heard");
    pub const SCRUBBED: Name = Name::new("volume.form.scrubbed");
    pub const LABEL_ARGS: Name = Name::new("volume.form.label_args");
    pub const MOVED: Name = Name::new("volume.form.moved");
    pub const QUESTIONS_ARGS: Name = Name::new("volume.form.questions_args");
    pub const QUESTIONS_SEEN: Name = Name::new("volume.form.questions_seen");
    pub const QUESTION_REF: Name = Name::new("volume.form.question_ref");
    pub const QUESTION_SEEN: Name = Name::new("volume.form.question_seen");
}

/// The fingerprint purpose of a verb's subject id (a caller's subject id is the caller's own id).
pub const PURPOSE_VERB_SUBJECT: Purpose = Purpose::new("volume.verb_subject");

/// The fingerprint purpose of a question's place in the sweep's order (`ladder::sweep_order`, of its whole key).
pub const PURPOSE_SWEEP_ORDER: Purpose = Purpose::new("volume.sweep_order");

/// What a question is about: one caller's calls, or one verb's.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Subject {
    Caller(Id),
    Verb(Name),
}

impl Subject {
    /// The subject's id: the caller's own id (a question about a caller is kept under it and goes with the erase
    /// of that caller), or a fingerprint of the verb's name.
    pub fn id(&self) -> Id {
        match self {
            Subject::Caller(id) => *id,
            Subject::Verb(verb) => Id::of(PURPOSE_VERB_SUBJECT, &[verb.as_str().as_bytes()]),
        }
    }
}

/// The two answers of the typed question, and of a label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Verdict {
    ValidBurst,
    ABot,
}

impl Verdict {
    /// The option's id in the question of `tasks`.
    pub fn option(self) -> &'static str {
        match self {
            Verdict::ValidBurst => "valid_burst",
            Verdict::ABot => "bot",
        }
    }
    pub fn from_option(option: &str) -> Option<Verdict> {
        match option {
            "valid_burst" => Some(Verdict::ValidBurst),
            "bot" => Some(Verdict::ABot),
            _ => None,
        }
    }
}

/// Who or what gave an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnsweredBy {
    /// The rule: a known caller under a Grant that covers the verb.
    Rule,
    /// The person who answered the question of `tasks`.
    Person(Id),
    /// A person who answered and was erased since: the answer stands, the id is gone.
    ErasedPerson,
}

/// Where a question stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestionState {
    /// Kept and not asked yet: the next sweep takes it.
    Open,
    /// Asked of a person: the ask of `tasks` it waits on. `None`: the ask was made and its id was not read back;
    /// the sweep does not ask again, a person's label is the question's later word, and the question lapses
    /// `volume.answer.covers_seconds` after its last crossing (`ladder::covers`).
    Asked { ask: Option<Id> },
    /// Answered; the answer covers a later crossing of its subject for `volume.answer.covers_seconds`.
    Answered { verdict: Verdict, by: AnsweredBy, at: Moment },
    /// Still asked, and its ask is OWED a withdrawal (an erase scrubbed the names it carried, or a caller not named
    /// before made it a new check): the one ask stands until the sweep withdraws it; then the question is open.
    /// Added at the end: an earlier row reads as before.
    Withdrawing { ask: Id },
}

/// A later word on a question: what happened next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    pub verdict: Verdict,
    /// Who labelled; `None` once that person was erased.
    pub by: Option<Id>,
    pub at: Moment,
}

/// One name a crossing names: a verb the caller called, or a caller of the verb, with its count in the window.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Named {
    pub name: Subject,
    pub count: u64,
}

/// The answer and the label of the question that stood before this one for the same subject and kind: a new
/// crossing after the answer's cover opens a new question and the earlier decision is kept on it (the old
/// decision "outlives the check").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Earlier {
    pub verdict: Verdict,
    pub by: AnsweredBy,
    pub at: Moment,
    pub label: Option<Label>,
}

/// A row of `volume.question` (stored by name). Key: the subject's id (33 stored bytes), then `/question/`, then
/// the kind's name: one question per subject and kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionRow {
    pub subject: Subject,
    /// The kind of crossing (`crossing::CALLS` for the core's tally; every other owner reports its own kind).
    pub kind: Name,
    /// The tally of the first crossing, and the window it was counted in.
    pub tally: u64,
    pub window_seconds: u64,
    /// The machine whose tally crossed, as the reporter named it (data, not proof).
    pub machine: Option<Id>,
    /// At most `volume.question.max_names` names, the largest counts first.
    pub names: Vec<Named>,
    /// Crossings this question covers, the first included.
    pub crossings: u64,
    pub first_raised: Moment,
    pub last_raised: Moment,
    pub state: QuestionState,
    /// In the first form (no skip: the row also travels positionally inside `QuestionSeen`).
    pub label: Option<Label>,
    /// The answer and label of the question before this one, when there was one (the last answer only).
    pub earlier: Option<Earlier>,
    /// How often this question was asked of a person, and when last (`ladder::ASKS_AT_MOST`). Added with a
    /// default and no skip: the row travels positionally inside `QuestionSeen`.
    #[serde(default)]
    pub asks: u32,
    #[serde(default)]
    pub last_asked: Option<Moment>,
}

/// The pack's one row of `volume.sweep_place` for each place a sweep ran at: the sweep order (`ladder::sweep_order`,
/// a fingerprint of the whole key) of the last question swept, so that the next sweep starts after it and no open
/// question waits behind a full page. It holds no caller's id.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SweepPlace {
    pub last: Vec<u8>,
}

/// `volume.report`: one crossing. The pack's job reports from the core's tally (G189, not built); until then a host
/// reports. The body compares `tally` with the threshold in force for the subject: below it nothing is opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportArgs {
    pub subject: Subject,
    /// The kind of crossing: one question per subject and kind, and an answer covers its own kind alone.
    pub kind: Name,
    pub tally: u64,
    pub machine: Option<Id>,
    pub names: Vec<Named>,
}

/// What `volume.report` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reported {
    /// The question (its subject's id; with the report's kind it is a `QuestionRef`); `None` when nothing was
    /// opened (below the threshold, or `volume.on` is off).
    pub question: Option<Id>,
    /// True when this report opened a new question; false when it counted into one (or opened none).
    pub opened: bool,
    pub crossings: u64,
}

/// `volume.sweep` (the job): no arguments of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SweepArgs {}

/// What one sweep did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Swept {
    pub passed_by_rule: u32,
    pub asked: u32,
    pub answered: u32,
    /// Questions left open (the ask was held or refused); the next sweep takes them again.
    pub left_open: u32,
}

/// What `volume.heard` answers: how many questions were written again without an erased id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Scrubbed {
    pub questions: u32,
}

/// `volume.label`: an Owner's or an Admin's later word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelArgs {
    pub question: QuestionRef,
    pub verdict: Verdict,
}

/// What `volume.label` answers: the question and its state, never content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub question: QuestionRef,
    pub state: QuestionState,
    pub label: Option<Label>,
}

/// One question: its subject's id and its kind. The input of `volume.get`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionRef {
    pub subject: Id,
    pub kind: Name,
}

/// `volume.questions`: the questions at the call's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QuestionsArgs {
    /// Only the questions not answered yet.
    pub open_only: bool,
    /// How many at most; 0 reads the key `volume.sweep.page`. Never more than `ladder::QUESTIONS_AT_MOST`.
    pub count: u32,
}

/// One question as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionSeen {
    pub question: QuestionRef,
    pub row: QuestionRow,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QuestionsSeen {
    pub questions: Vec<QuestionSeen>,
    pub more: bool,
}

// ---------------------------------------------------------------------------------------------
// The forms of `tasks` this pack sends and reads, spelt again (its crate is not named): the one place for them.
// NAMES[tasks]: pasted from the published names, section 3; the tests compare a request, an answer and a stored
// settlement with `pack_tasks::forms` byte for byte.
// ---------------------------------------------------------------------------------------------

pub mod tasks {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::rows::scope::Moment;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AskOption {
        pub id: String,
        pub then: String,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Rec {
        pub option: String,
        pub why: String,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum DefaultBranch {
        Proceed,
        Hold,
        AskMe,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Decide {
        First,
        All { answer: String },
        AtLeast { count: u16, answer: String },
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AskSpec {
        pub what: String,
        pub options: Vec<AskOption>,
        pub rec: Option<Rec>,
        pub who: Vec<Id>,
        pub need: u16,
        pub decide: Option<Decide>,
        pub until: Option<Moment>,
        pub default: DefaultBranch,
        pub consult: bool,
        /// The caller a question is about (its ask goes with that caller's erase); `None` for a verb's question.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub about: Option<Id>,
    }
    /// `tasks.form.ask_args`.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AskArgs {
        pub task: Option<Id>,
        pub spec: AskSpec,
    }
    /// `tasks.form.task_ref`: the input of `tasks.ask.withdraw` (the ask's id).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct TaskRef {
        pub task: Id,
    }
    /// `tasks.form.asked`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Asked {
        pub ask: Id,
        /// `TaskState`, by its number; this pack does not read it.
        pub state: u32,
    }
    /// `tasks.form.task_seen`, its head: the fields before the state (an encoding read from its start).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct TaskSeenHead {
        pub task: Id,
        pub line: String,
        /// `Role`, by its number.
        pub role: u32,
        /// `TaskState`, by its number.
        pub state: u32,
    }
    /// The number of `TaskState::Withdrawn`: an ask its asker withdrew, or the Owner cancelled, before it settled.
    pub const WITHDRAWN: u32 = 11;
    /// How an ask settled (the row `tasks.settlement`, stored by name).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Settled {
        Decided { option: String },
        Collected { words: Vec<(Id, String)> },
        ByDefault { branch: DefaultBranch },
        NoAnswer,
        No,
        Conflict,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SettlementRow {
        pub ask: Id,
        pub how: Settled,
        pub answers: Vec<Id>,
    }
}
