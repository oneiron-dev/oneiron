//! The pack's forms: the arguments and the output of each verb (postcard, fields in the order written here, inside
//! the core's frame `ActInput::args`), the rows of its own tables (the stored form by name: `Draft::in_form`,
//! `Row::read_in_form`), and the request and answer of its port. The core never reads them; their names in the
//! declaration are [`names`]. Those another pack sends or reads are written once, in the crate `forms-tasks`; they keep
//! their paths here.

pub use crate::ask_rule::{AskOption, AskSpec, AskSpecFirst, Decide, DefaultBranch, Rec, Settled};
pub use crate::facts::{Fact, TryDisposition};
pub use crate::state::{Outcome, ReportKind, TaskState};
pub use crate::tree::{Role, Streak};
pub use crate::table::{Entry, EntryCursor, EntryPage, EntryRow, Event, TableCut};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
pub use forms_tasks::{
    AskArgs, AskArgsFirst, AskSeen, Asked, Brief, ByOriginArgs, ByOriginSeen, CreateArgs, Created,
    DispatchQuery, DispatchSeen, ExpectedState, Judged, KeyedAskArgs, KeyedAsked, ListQuery,
    ListSeen, Moved, OriginTask, ResultRow,
    ResultSeen, ReviewSeen, ReviewedCreateArgs, ReviseArgs, Revised, SettlementRow, TaskRef,
    TaskReview, TaskSeen, TaskShortName, TaskWait, TrackerChanged, TrackerHow, TrackerTold, WaitSeen,
    WordSeen,
};

/// Reads a field added at the END of a published form. A caller's bytes from before end where the field would begin,
/// and postcard gives no default for a missing last field: here they read as the field's default, so the real type
/// reads every form from before by plain `postcard::from_bytes`. (Postcard reads no byte past a form either: a tail
/// that does not read is absent, as the bytes after a whole form are.) A self-describing reader stays strict.
pub(crate) fn tail<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    if d.is_human_readable() { T::deserialize(d) } else { Ok(T::deserialize(d).unwrap_or_default()) }
}

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const CREATE_ARGS: Name = Name::new("tasks.form.create_args");
    pub const CREATED: Name = Name::new("tasks.form.created");
    pub const TASK_REF: Name = Name::new("tasks.form.task_ref");
    pub const TAKE_ARGS: Name = Name::new("tasks.form.take_args");
    pub const ASSIGN_ARGS: Name = Name::new("tasks.form.assign_args");
    pub const NOTE_ARGS: Name = Name::new("tasks.form.note_args");
    pub const GIVE_BACK_ARGS: Name = Name::new("tasks.form.give_back_args");
    pub const PAUSE_ARGS: Name = Name::new("tasks.form.pause_args");
    pub const PAUSE_HANDED_IN_ARGS: Name = Name::new("tasks.form.pause_handed_in_args");
    pub const REPORT_ARGS: Name = Name::new("tasks.form.report_args");
    pub const FINISH_ARGS: Name = Name::new("tasks.form.finish_args");
    pub const MOVED: Name = Name::new("tasks.form.moved");
    pub const DISPATCH_ARGS: Name = Name::new("tasks.form.dispatch_args");
    pub const DISPATCHED: Name = Name::new("tasks.form.dispatched");
    pub const STEER_ARGS: Name = Name::new("tasks.form.steer_args");
    pub const STEERED: Name = Name::new("tasks.form.steered");
    pub const ASK_ARGS: Name = Name::new("tasks.form.ask_args");
    pub const CONSULT_ARGS: Name = Name::new("tasks.form.consult_args");
    pub const ASKED: Name = Name::new("tasks.form.asked");
    pub const ANSWER_ARGS: Name = Name::new("tasks.form.answer_args");
    pub const ANSWERED: Name = Name::new("tasks.form.answered");
    pub const WAIT_ARGS: Name = Name::new("tasks.form.wait_args");
    pub const CHECKIN_ARGS: Name = Name::new("tasks.form.checkin_args");
    pub const CHECKED_IN: Name = Name::new("tasks.form.checked_in");
    pub const TASK_SEEN: Name = Name::new("tasks.form.task_seen");
    pub const LIST_ARGS: Name = Name::new("tasks.form.list_args");
    pub const TREE_ARGS: Name = Name::new("tasks.form.tree_args");
    pub const TASKS_SEEN: Name = Name::new("tasks.form.tasks_seen");
    /// A job's verb takes the core's frame alone (`armed_about` reads the row it was armed for).
    pub const ARMED: Name = Name::new("tasks.form.armed");
    pub const HEARD: Name = Name::new("tasks.form.heard");
    pub const JOB_DONE: Name = Name::new("tasks.form.job_done");
    pub const TRACKER_CHANGED: Name = Name::new("tasks.form.tracker_changed");
    pub const TRACKER_TOLD: Name = Name::new("tasks.form.tracker_told");
    pub const REVISE_ARGS: Name = Name::new("tasks.form.revise_args");
    pub const REVISED: Name = Name::new("tasks.form.revised");
    pub const BRIEF_REF: Name = Name::new("tasks.form.brief_ref");
    pub const BRIEF_SEEN: Name = Name::new("tasks.form.brief_seen");
    pub const TRIES_SEEN: Name = Name::new("tasks.form.tries_seen");
    pub const QUESTIONS_ARGS: Name = Name::new("tasks.form.questions_args");
    pub const QUESTIONS_SEEN: Name = Name::new("tasks.form.questions_seen");
    pub const BY_ORIGIN_ARGS: Name = Name::new("tasks.form.by_origin_args");
    pub const BY_ORIGIN_SEEN: Name = Name::new("tasks.form.by_origin_seen");
}

// ---------------------------------------------------------------------------------------------
// The brief, and a task as it is written
// ---------------------------------------------------------------------------------------------

/// The input of `tasks.brief`: the task and the revision asked (0: the newest).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefRef {
    pub task: Id,
    pub revision: u32,
}

/// What `tasks.brief` answers: one revision of the brief, the number of the newest, and the task's priority.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefSeen {
    pub task: Id,
    pub revision: u32,
    pub newest: u32,
    pub brief: Brief,
    pub priority: Option<u8>,
}

/// The first published form of [`CreateArgs`], which a caller built against it still sends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateArgsFirst {
    pub line: String,
    pub role: Role,
    pub brief: Brief,
    pub parent: Option<Id>,
    pub waits_on: Vec<Id>,
    pub due: Option<Moment>,
    pub type_ref: Option<Id>,
    pub assignee: Option<Id>,
    pub open_to_take: Option<bool>,
    pub watch: bool,
    pub origin: Option<Id>,
}

impl From<CreateArgsFirst> for CreateArgs {
    fn from(first: CreateArgsFirst) -> CreateArgs {
        let CreateArgsFirst { line, role, brief, parent, waits_on, due, type_ref, assignee, open_to_take, watch, origin } = first;
        CreateArgs { line, role, brief, parent, waits_on, due, type_ref, assignee, open_to_take, watch, origin, written_from: Vec::new(), caller_key: None }
    }
}

/// The second published form of [`CreateArgs`], which ends at `written_from`: a caller built against it still sends.
/// The input's encoding writes a struct's fields one after the other, so the first form inside reads the same bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateArgsSecond {
    pub first: CreateArgsFirst,
    pub written_from: Vec<RowKey>,
}

impl From<CreateArgsSecond> for CreateArgs {
    fn from(second: CreateArgsSecond) -> CreateArgs {
        CreateArgs { written_from: second.written_from, ..second.first.into() }
    }
}

/// The walked `tasks.form.task_ref`: a [`TaskRef`] and a page only `tasks.tries` reads.
/// Without a page the bytes are exactly a `TaskRef`'s. A move refuses a page; `tasks.get`
/// passes over any tail but its dispatch byte, as it always has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriesArgs {
    pub task: Id,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "tail")]
    pub page: Option<EntryPage>,
}

/// `tasks.assign` and `tasks.reassign`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssignArgs {
    pub task: Id,
    pub to: Id,
}

/// `tasks.dispatch`: each task and the one it is given to, in one act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchArgs {
    pub gives: Vec<AssignArgs>,
}

/// What `tasks.dispatch` answers: each task given, in the order named, with the state it reads as after the act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dispatched {
    pub moved: Vec<Moved>,
}

/// Publication is evidence supplied with the verdict, not a program landing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verdict {
    pub repo: String,
    pub branch: String,
    pub head: String,
    pub hand_in_seq: Option<u64>,
    pub commit: String,
    pub detail: String,
}

// A check follows the complete legacy bytes. Its marker is neither an
// Option tag (caller_key or attempt) nor a tries page. The entry reads
// this suffix strictly, never through `tail`.
pub(crate) const CHECK: u8 = 2;

fn write_expected<S: Serializer>(value: &Option<ExpectedState>, to: S) -> Result<S::Ok, S::Error> {
    match value {
        Some(expected) if !to.is_human_readable() => (CHECK, expected).serialize(to),
        _ => value.serialize(to),
    }
}

// Keep the named fields at top level and leave Rust callers of the old
// structs (including the other verbs using TaskRef and NoteArgs) alone.
macro_rules! request {
    ($name:ident { $($field:tt)* }) => {
        #[derive(Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        struct $name {
            $($field)*
            #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "write_expected")]
            expected: Option<ExpectedState>,
        }
    };
}

request!(TakeRequest {
    task: Id,
    // Previously walked as TriesArgs: a supplied page still reaches the
    // move as a page (and is refused), never as a checkpoint.
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<EntryPage>,
});
request!(GiveBackRequest {
    task: Id,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    attempt: Option<Id>,
});
request!(PauseRequest {
    task: Id,
    attempt: Id,
    reason: String,
    head: String,
    session: String,
    session_id: String,
    via: String,
    hand_in_seq: Option<u64>,
});

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateRequest {
    line: String,
    role: Role,
    brief: Brief,
    parent: Option<Id>,
    waits_on: Vec<Id>,
    due: Option<Moment>,
    type_ref: Option<Id>,
    assignee: Option<Id>,
    open_to_take: Option<bool>,
    watch: bool,
    origin: Option<Id>,
    #[serde(default)]
    written_from: Vec<RowKey>,
    caller_key: Option<Vec<u8>>,
    reviewer: Option<Id>,
    accept_after_ms: Option<u64>,
    /// `ReviewedCreateArgs::short_name`, written before the check; left out, the task has none.
    short_name: Option<String>,
    expected: Option<ExpectedState>,
}

/// The bytes of [`ReviewedCreateArgs`], then the check.
impl Serialize for CreateRequest {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let asked = self.clone();
        let create = CreateArgs {
            line: asked.line,
            role: asked.role,
            brief: asked.brief,
            parent: asked.parent,
            waits_on: asked.waits_on,
            due: asked.due,
            type_ref: asked.type_ref,
            assignee: asked.assignee,
            open_to_take: asked.open_to_take,
            watch: asked.watch,
            origin: asked.origin,
            written_from: asked.written_from,
            caller_key: asked.caller_key,
        };
        let args = ReviewedCreateArgs {
            create,
            reviewer: asked.reviewer,
            accept_after_ms: asked.accept_after_ms,
            short_name: asked.short_name,
        };
        match asked.expected {
            Some(expected) => (args, CHECK, expected).serialize(to),
            None => args.serialize(to),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FinishRequest {
    task: Id,
    attempt: Option<Id>,
    result: String,
    behind: Option<Id>,
    judged: Option<Judged>,
    expected: Option<ExpectedState>,
    verdict: Option<Verdict>,
}

impl Serialize for FinishRequest {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let prefix = (self.task, self.attempt, &self.result, self.behind, self.judged);
        match self.expected {
            Some(expected) => (prefix, CHECK, expected, &self.verdict).serialize(to),
            None if self.verdict.is_none() => prefix.serialize(to),
            None => Err(serde::ser::Error::custom("a verdict requires a checkpoint")),
        }
    }
}

/// `tasks.steer` (row m3-steer-table-inside): ONE act on a table's rows by the one who steers it, the holder of the
/// giving power `tasks.dispatch` (the Owner, or his gift by name). The rows are the tasks at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum SteerArgs {
    /// A new row, made as `tasks.create` makes a task, its maker the steering one.
    Add(SteerRow),
    /// A change of a row one need not own: its line, its piece (the brief's objective), its done command and what
    /// is expected (the brief's done means) or its wiring; `None` leaves a part as it is.
    Change(SteerChange),
    /// The row put first, last, before or after another, in the order of the place's rows that have not ended.
    Order { task: Id, to: Placing },
    /// The row closed with its reason: it reads as done, the reason its result under the steering one's name.
    Close { task: Id, reason: String },
    /// A closed row opened again with what is left: its closing result set aside, what is left a report of it.
    Reopen { task: Id, left: String },
    /// A builder's question on a row answered (row m3-question-rows-inside): the ask `ask` at the call's place, still
    /// open, settles with `text` under the steering one's name and time. Only a single-option ask picks that
    /// option. (Added at the end of the form after its first publication.)
    Answer { ask: Id, text: String },
    /// A new row placed in the active order in the same act. The anchor must already stand.
    AddAt { row: SteerRow, to: Placing },
    /// A disposition of one counted try. Added at the end so the tags of the variants above stay.
    DisposeTry { task: Id, attempt: Id, kind: TryDisposition, reason: String },
    Resume { task: Id, pause: Id },
    CloseWithDone { task: Id, reason: String, done_means: Vec<String> },
    /// A q-numbered legacy question of the lane's table answered (row record-and-project-lane-questions): the task
    /// `task`, its line `q` and a number, its brief's objective the question and its done means the default and the
    /// answer, open and held for nobody, answered in ONE act against the brief revision the caller read
    /// (`expected_revision`: `newest` of `tasks.brief`). The act writes the next revision, every part as it stood but
    /// the answer, and the close, its result "answered: " and the answer whole, both under the steering one's name.
    /// Any other revision, 0 too, is refused `tasks.moved_since_read` and writes nothing. It settles no ask, and
    /// `Answer` settles no such task. (Added at the end of the form: its tag is 10, the tags above stay.)
    AnswerLegacyQuestion {
        task: Id,
        expected_revision: u32,
        answer: String,
    },
    /// Carry a source's events in as evidence only, against the cut `expected` read at the task's place: the
    /// task's state, admission and holder stay as its native rows make them. (Added at the end of the form so the
    /// tags above stay.)
    Carry { task: Id, expected: TableCut, source: Id, events: Vec<Event> },
    /// Exactly one of the original actions, under the joint checkpoint.
    Checked { expected: ExpectedState, change: SteerAction },
}

/// No nested checks. The order here is the published order of `SteerArgs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum SteerAction {
    Add(SteerRow),
    Change(SteerChange),
    Order { task: Id, to: Placing },
    Close { task: Id, reason: String },
    Reopen { task: Id, left: String },
    Answer { ask: Id, text: String },
    AddAt { row: SteerRow, to: Placing },
    DisposeTry { task: Id, attempt: Id, kind: TryDisposition, reason: String },
    Resume { task: Id, pause: Id },
    CloseWithDone { task: Id, reason: String, done_means: Vec<String> },
    AnswerLegacyQuestion { task: Id, expected_revision: u32, answer: String },
    Carry { task: Id, expected: TableCut, source: Id, events: Vec<Event> },
}

/// `tasks.questions` (row m3-question-rows-inside): the questions asked at the call's place (the asks there), each
/// with the row it is about. `asker`: only the asks of this person; `open_only`: only those still open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionsArgs {
    pub asker: Option<Id>,
    pub open_only: bool,
}

/// The answer to a question: its text in full, who answered and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionAnswer {
    pub text: String,
    pub by: Id,
    pub at: Moment,
}

/// One question as `tasks.questions` gives it: the ask, the row it is about (its id and line), the question in
/// full, who asked it and when, what the asker does meanwhile (the ask's default), its state, and its answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionSeen {
    pub ask: Id,
    pub row: Option<Id>,
    pub row_line: Option<String>,
    pub question: String,
    pub asker: Option<Id>,
    pub asked_at: Option<Moment>,
    pub meanwhile: DefaultBranch,
    pub state: TaskState,
    pub answer: Option<QuestionAnswer>,
    pub until: Option<Moment>,
}

/// What `tasks.questions` answers, in the order of the asks' ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionsSeen {
    pub questions: Vec<QuestionSeen>,
}

/// A row `tasks.steer` adds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteerRow {
    pub line: String,
    pub brief: Brief,
    pub waits_on: Vec<Id>,
    pub open_to_take: bool,
}

/// What `tasks.steer` changes of a row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteerChange {
    pub task: Id,
    pub line: Option<String>,
    pub objective: Option<String>,
    pub done_means: Option<Vec<String>>,
    pub waits_on: Option<Vec<Id>>,
    pub open_to_take: Option<bool>,
    /// The row's short name, set again: `None` keeps the one it has; a name is kept trimmed and replaces it; one
    /// that is blank once trimmed (`Some("")`) takes it away. The rules of `ReviewedCreateArgs::short_name` hold: over
    /// 40 characters is refused `tasks.input_too_large`, a control character `tasks.input_unreadable`, and nothing is
    /// written. (Added at the end of the form on 29 Dec 2026: written only when set, so a change without it is the
    /// form before, byte for byte, and the form before reads as `None`.)
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "tail")]
    pub short_name: Option<String>,
}

/// Where `tasks.steer` puts a row in the order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Placing {
    First,
    Last,
    Before(Id),
    After(Id),
}

/// What `tasks.steer` answers: the row, the state it reads as after the act, and every row whose place in the order
/// the act wrote (an order), each with its number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Steered {
    pub task: Id,
    pub state: TaskState,
    pub ordered: Vec<(Id, Option<u8>)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PauseArgs {
    pub task: Id,
    pub attempt: Id,
    pub reason: String,
    pub head: String,
    pub session: String,
    pub session_id: String,
    pub via: String,
    pub hand_in_seq: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PauseHandedInArgs {
    pub task: Id,
    pub attempt: Id,
    pub reason: String,
    pub head: String,
    pub session: String,
    pub session_id: String,
    pub via: String,
    pub hand_in_seq: u64,
    pub expected: ExpectedState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PauseSeen {
    pub id: Id,
    pub task: Id,
    pub attempt: Id,
    pub by: Id,
    pub at: Moment,
    pub reason: String,
    pub head: String,
    pub session: String,
    pub session_id: String,
    pub via: String,
    pub resumes: Option<Id>,
}

/// Evidence of a non-holder handed-in pause (`tasks.pause_handed_in`), binding adapter actor,
/// original counted holder, released attempt, hand-in proof id and ordinal, and reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandedInPauseSeen {
    pub id: Id,
    pub task: Id,
    pub by: Id,
    pub holder: Id,
    pub attempt: Id,
    pub hand_in: Id,
    pub hand_in_seq: u64,
    pub at: Moment,
    pub reason: String,
    pub head: String,
    pub session: String,
    pub session_id: String,
    pub via: String,
}

/// `tasks.decline`, `tasks.give_back`, `tasks.refuse`, `tasks.redo`, `tasks.fail`, `tasks.cancel`: the task and one
/// text (the reason).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteArgs {
    pub task: Id,
    pub text: String,
    /// `tasks.give_back` alone: the try the hand-back was written for, as `tasks.accept` or `tasks.take` answered it
    /// (`None`: the caller's open try, unless an earlier try of the caller was set aside by another's hand; see
    /// `give_back`). The other verbs of this form do not read it. (Added at the end of the form after its first
    /// publication: written only when set, so a form without it is the first form byte for byte.)
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "tail")]
    pub attempt: Option<Id>,
}

impl NoteArgs {
    /// The task and its text, naming no try.
    pub fn new(task: Id, text: impl Into<String>) -> NoteArgs {
        NoteArgs { task, text: text.into(), attempt: None }
    }
}

/// `tasks.report`: progress, or with `blocked_on` a block and on what.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportArgs {
    pub task: Id,
    pub text: String,
    pub blocked_on: Vec<Id>,
}

/// `tasks.finish`: the result of the caller's open try.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinishArgs {
    pub task: Id,
    /// The try the caller holds, as `tasks.accept` answered it; `None`: the caller's open try.
    pub attempt: Option<Id>,
    pub result: String,
    /// The ask or the review that stood behind this settlement, when one did.
    pub behind: Option<Id>,
    pub judged: Option<Judged>,
}

// ---------------------------------------------------------------------------------------------
// The ask
// ---------------------------------------------------------------------------------------------

/// `tasks.consult`: an ask between agents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsultArgs {
    pub task: Option<Id>,
    pub what: String,
    /// Handles of what the one asked should read.
    pub context: Vec<Id>,
    pub who: Id,
    pub until: Option<Moment>,
}

/// `tasks.answer`: one word. For a consult the option is `answer` (with evidence) or `cannot_tell`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerArgs {
    pub ask: Id,
    pub option: String,
    pub evidence: Vec<Id>,
    /// An answer in words instead of an option: `option` must be empty. Only for non-consult `Decide::First` asks.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "tail")]
    pub text: Option<String>,
}

/// What `tasks.answer` answers. `counted` is false for a word after the settlement and for a second word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answered {
    pub ask: Id,
    pub state: TaskState,
    pub counted: bool,
}

/// `tasks.wait`: the caller's task waits on these (asks or tasks).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitArgs {
    pub task: Id,
    pub on: Vec<Id>,
}

/// `tasks.checkin`: one occurrence of a habit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckinArgs {
    pub habit: Id,
    pub note: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckedIn {
    pub checkin: Id,
    pub streak: Streak,
    /// True when the habit holds more check-ins than one streak is made from: `streak` is then made from a part
    /// and is not stored. (Added at the end of the form.)
    pub partial: bool,
}

// ---------------------------------------------------------------------------------------------
// The reads
// ---------------------------------------------------------------------------------------------

/// How a try ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TryEnd {
    /// Its holder's result: done.
    Done,
    /// Its holder's result: failed.
    Failed,
    /// Given back (by its holder, with the reason; by an assign over it, with none).
    GivenBack,
    /// Its holder refused the task (the dial at veto or full).
    Refused,
    /// Closed by no row: its holder stands no more (an owner's assign that met a take).
    SetAside,
}

/// The end of a try: how, when (`None` for one no row closed), and the words left: the result's text, the reason
/// of the give-back or the refusal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TryEnded {
    pub how: TryEnd,
    pub at: Option<Moment>,
    pub text: String,
}

/// One try of a task: who held it, from when, its number, and its end (`None`: it is the open try).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrySeen {
    pub attempt: Id,
    pub number: u32,
    pub by: Id,
    pub at: Moment,
    pub ended: Option<TryEnded>,
}

/// What `tasks.tries` answers: every try of the task whose Accepted fact counts, in the order of their numbers, and
/// who made the task and when (its Owner fact that counts: the add of the table's views; `None` with no owner proved).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TriesSeen {
    pub task: Id,
    pub state: TaskState,
    pub tries: Vec<TrySeen>,
    pub made_by: Option<Id>,
    pub made_at: Option<Moment>,
    /// Every result written for the task, in the order of their moments (row m3-done-task-opens-again): a Done that
    /// a reopen set aside stays readable here, with who wrote it, when and why, and who opened the task again, when
    /// and why. (Added at the end of the form after its first publication: the first form reads as none.)
    #[serde(default, deserialize_with = "tail")]
    pub results: Vec<ResultEntry>,
    /// Every declined report written by the calling actor for this task, sorted by `(at, report)`.
    /// (Added at the end of the form after its second publication: earlier forms read as none.)
    #[serde(default, deserialize_with = "tail")]
    pub declined: Vec<DeclinedReport>,
    /// Every try disposition of this task. A refused start and a continuation are one each per
    /// try; each row receipt is kept. Ordered by `(at, id)`. (Added at the end of the form after
    /// its third publication: earlier forms read as none.)
    #[serde(default, deserialize_with = "tail")]
    pub dispositions: Vec<TryDispositionSeen>,
    #[serde(default, deserialize_with = "tail")]
    pub pauses: Vec<PauseSeen>,
    /// Of a live task repeated after `tasks.redo` or a steering reopen (row tasks-repeat-shows-result-and-check): the
    /// check recorded with its kept result, the newest Done result of a real try that was set aside and closes
    /// nothing now (the greatest `(at, result)` of those in `results`). `None`: no result is so. (Added at the end
    /// of the form after its fifth publication: earlier forms read as none.)
    #[serde(default, deserialize_with = "tail")]
    pub prior_check: Option<PriorCheck>,
    /// The task's carried entries by source ordinal, then the act that wrote each: every one, or the opt-in page.
    /// No entries in a prior store is not proof of a completed import. (Added at the end of the form after its sixth
    /// publication: earlier forms read as none.)
    #[serde(default, deserialize_with = "tail")]
    pub entries: Vec<Entry>,
    /// With a page: where the next page goes on, when more entries follow.
    #[serde(default, deserialize_with = "tail")]
    pub next: Option<EntryCursor>,
}

// An old store still gives the published bytes. Named replies always show the empty entries list.
impl Serialize for TriesSeen {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let with_entries =
            to.is_human_readable() || !self.entries.is_empty() || self.next.is_some();
        let mut form = to.serialize_struct("TriesSeen", if with_entries { 12 } else { 10 })?;
        form.serialize_field("task", &self.task)?;
        form.serialize_field("state", &self.state)?;
        form.serialize_field("tries", &self.tries)?;
        form.serialize_field("made_by", &self.made_by)?;
        form.serialize_field("made_at", &self.made_at)?;
        form.serialize_field("results", &self.results)?;
        form.serialize_field("declined", &self.declined)?;
        form.serialize_field("dispositions", &self.dispositions)?;
        form.serialize_field("pauses", &self.pauses)?;
        form.serialize_field("prior_check", &self.prior_check)?;
        if with_entries {
            form.serialize_field("entries", &self.entries)?;
            form.serialize_field("next", &self.next)?;
        }
        form.end()
    }
}

/// How a result that waited for its reviewer was accepted: by whom, or, with nobody (`by` is `None`), by the rule the
/// task names (`accept_after_ms`: no word came for that long).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptedSeen {
    /// The result, as `results` names it.
    pub result: Id,
    pub at: Moment,
    pub by: Option<Id>,
    pub accept_after_ms: Option<u64>,
}

/// The `TriesSeen` prefix followed, only when handed-in pauses exist, by `handed_in_pauses`, and, only when a result
/// that waited for its reviewer was accepted, by `accepted`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TriesWire {
    pub task: Id,
    pub state: TaskState,
    pub tries: Vec<TrySeen>,
    pub made_by: Option<Id>,
    pub made_at: Option<Moment>,
    #[serde(default, deserialize_with = "tail")]
    pub results: Vec<ResultEntry>,
    #[serde(default, deserialize_with = "tail")]
    pub declined: Vec<DeclinedReport>,
    #[serde(default, deserialize_with = "tail")]
    pub dispositions: Vec<TryDispositionSeen>,
    #[serde(default, deserialize_with = "tail")]
    pub pauses: Vec<PauseSeen>,
    #[serde(default, deserialize_with = "tail")]
    pub prior_check: Option<PriorCheck>,
    #[serde(default, deserialize_with = "tail")]
    pub entries: Vec<Entry>,
    #[serde(default, deserialize_with = "tail")]
    pub next: Option<EntryCursor>,
    #[serde(default, deserialize_with = "tail")]
    pub handed_in_pauses: Vec<HandedInPauseSeen>,
    #[serde(default, deserialize_with = "tail")]
    pub accepted: Vec<AcceptedSeen>,
}

impl TriesWire {
    pub(crate) fn with_handed_in(base: TriesSeen, handed_in_pauses: Vec<HandedInPauseSeen>) -> Self {
        Self {
            task: base.task,
            state: base.state,
            tries: base.tries,
            made_by: base.made_by,
            made_at: base.made_at,
            results: base.results,
            declined: base.declined,
            dispositions: base.dispositions,
            pauses: base.pauses,
            prior_check: base.prior_check,
            entries: base.entries,
            next: base.next,
            handed_in_pauses,
            accepted: Vec::new(),
        }
    }
}

// Tasks without handed-in pauses and accepted reviews preserve exact `TriesSeen` bytes and JSON fields. In bytes the
// fields before a written one are written too, each in its own place.
impl Serialize for TriesWire {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let with_accepted = !self.accepted.is_empty();
        let with_handed_in =
            !self.handed_in_pauses.is_empty() || (with_accepted && !to.is_human_readable());
        let with_entries =
            to.is_human_readable() || !self.entries.is_empty() || self.next.is_some() || with_handed_in;
        let len = 10
            + 2 * usize::from(with_entries)
            + usize::from(with_handed_in)
            + usize::from(with_accepted);
        let mut form = to.serialize_struct("TriesSeen", len)?;
        form.serialize_field("task", &self.task)?;
        form.serialize_field("state", &self.state)?;
        form.serialize_field("tries", &self.tries)?;
        form.serialize_field("made_by", &self.made_by)?;
        form.serialize_field("made_at", &self.made_at)?;
        form.serialize_field("results", &self.results)?;
        form.serialize_field("declined", &self.declined)?;
        form.serialize_field("dispositions", &self.dispositions)?;
        form.serialize_field("pauses", &self.pauses)?;
        form.serialize_field("prior_check", &self.prior_check)?;
        if with_entries {
            form.serialize_field("entries", &self.entries)?;
            form.serialize_field("next", &self.next)?;
        }
        if with_handed_in {
            form.serialize_field("handed_in_pauses", &self.handed_in_pauses)?;
        }
        if with_accepted {
            form.serialize_field("accepted", &self.accepted)?;
        }
        form.end()
    }
}

/// The check recorded with a kept result (row tasks-repeat-shows-result-and-check): the result, as `results` names
/// it; the ask or the review that stood behind it; where "done means met" was judged (the brief's revision, and who
/// judged); and the done means of THAT revision of the brief, word for word: empty when nothing was judged or that
/// revision does not read. What its finish recorded, never a later revision's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriorCheck {
    pub result: Id,
    pub behind: Option<Id>,
    pub judged: Option<Judged>,
    pub done_means: Vec<String>,
}

/// One declined report written by the calling actor for this task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclinedReport {
    pub report: Id,
    pub at: Moment,
    pub text: String,
}

/// One try disposition as `tasks.tries` gives it: the fact, the try, how it was disposed, who wrote
/// it and when, and the reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TryDispositionSeen {
    pub id: Id,
    pub attempt: Id,
    pub kind: TryDisposition,
    pub by: Id,
    pub at: Moment,
    pub reason: String,
}

/// One result of a task as its history gives it: the try it came from (`None`: a close with no try, the steering
/// close's), done or failed, who wrote it and when, its text; whether it is the result that closes the task now; and,
/// when a reopen (or a redo) set it aside, by whom, when and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultEntry {
    pub result: Id,
    pub attempt: Option<Id>,
    pub outcome: Outcome,
    pub by: Id,
    pub at: Moment,
    pub text: String,
    pub closes: bool,
    pub set_aside: Option<SetAsideSeen>,
}

/// Who set a result aside, when and why: a steering reopen with its words (what is left), or a redo with the reason
/// its owner gave (empty when none was given).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetAsideSeen {
    pub by: Id,
    pub at: Moment,
    pub why: String,
}

/// What `tasks.get` answers, as one form: the fields of a [`TaskSeen`] followed, only for a task with a reviewer or a
/// short name, by those of a [`TaskReview`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TaskWire {
    pub task: Id,
    pub line: String,
    pub role: Role,
    pub state: TaskState,
    pub ready: bool,
    pub parent: Option<Id>,
    pub waits_on: Vec<Id>,
    pub due: Option<Moment>,
    pub type_ref: Option<Id>,
    pub owner: Option<Id>,
    pub assignee: Option<Id>,
    pub holder: Option<Id>,
    pub attempt: Option<Id>,
    pub partner: Option<Id>,
    pub open_to_take: bool,
    pub watch: bool,
    pub blocked_on: Vec<Id>,
    pub fork: Option<(Id, Id)>,
    pub brief: Option<Brief>,
    pub result: Option<ResultSeen>,
    pub ask: Option<AskSeen>,
    pub key: RowKey,
    pub done_at: Option<Moment>,
    #[serde(default, deserialize_with = "tail")]
    pub reviewer: Option<Id>,
    #[serde(default, deserialize_with = "tail")]
    pub accept_after_ms: Option<u64>,
    #[serde(default, deserialize_with = "tail")]
    pub wait: Option<WaitSeen>,
    #[serde(default, deserialize_with = "tail")]
    pub short_name: Option<String>,
}

// A task with no reviewer and no short name preserves exact `TaskSeen` bytes and JSON fields. In bytes a short name
// writes the three fields of the review before it, each in its own place; the named form says only those it has.
impl Serialize for TaskWire {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let named = self.short_name.is_some();
        let reviewed = self.reviewer.is_some() || (named && !to.is_human_readable());
        let len = 23 + 3 * usize::from(reviewed) + usize::from(named);
        let mut form = to.serialize_struct("TaskSeen", len)?;
        macro_rules! fields {
            ($($field:ident)*) => { $(form.serialize_field(stringify!($field), &self.$field)?;)* };
        }
        fields!(task line role state ready parent waits_on due type_ref owner assignee holder);
        fields!(attempt partner open_to_take watch blocked_on fork brief result ask key done_at);
        if reviewed {
            fields!(reviewer accept_after_ms wait);
        }
        if named {
            fields!(short_name);
        }
        form.end()
    }
}

/// `tasks.list`: the tasks at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ListArgs {
    /// Only what is still open with this person: the open asks that name them, and the open tasks assigned to them.
    pub asked: Option<Id>,
    /// Only the tasks made from this thread (who holds its open tasks).
    pub origin: Option<Id>,
    /// Only tasks of this role.
    pub role: Option<Role>,
    /// Leave out tasks that ended.
    pub live_only: bool,
    /// How many at most; 0 reads the key `tasks.list.default_count`.
    pub count: u32,
    /// Go on after this row: the `next` an earlier answer gave. (Added at the end of the form after its first
    /// publication; the first form, which ends at `count`, still reads.)
    #[serde(default, deserialize_with = "tail")]
    pub after: Option<Id>,
    /// Only what is next: the open tasks (taken by nobody, ended by nothing) whose every task waited on has a result,
    /// in the order their owner gave (the priority of `tasks.revise`, 1 first; none last), then the list's; the
    /// first `count` of them; `next` names the page's last task when more ready tasks follow, and `after` set to it
    /// goes on after it in this order. (Added at the end of the form after its second publication; the forms that end at
    /// `count` and at `after` still read, as false; written only when set, so a list without it is the form before,
    /// byte for byte.)
    #[serde(default, skip_serializing_if = "std::ops::Not::not", deserialize_with = "tail")]
    pub ready_only: bool,
}

/// The first published form of [`ListArgs`], which a caller built against it still sends.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ListArgsFirst {
    pub asked: Option<Id>,
    pub origin: Option<Id>,
    pub role: Option<Role>,
    pub live_only: bool,
    pub count: u32,
}

impl From<ListArgsFirst> for ListArgs {
    fn from(first: ListArgsFirst) -> ListArgs {
        ListArgs { asked: first.asked, origin: first.origin, role: first.role, live_only: first.live_only, count: first.count, after: None, ready_only: false }
    }
}

/// `tasks.tree`: a task and what hangs under it (`None`: every task at the call's place with no parent there).
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TreeArgs {
    pub root: Option<Id>,
    /// How many levels under the root; 0: the ceiling.
    pub depth: u32,
    /// Go on after this row: the `next` an earlier answer gave with `more`. (Added at the end of the form after its
    /// first publication; the first form, which ends at `depth`, still reads.)
    #[serde(default, deserialize_with = "tail")]
    pub after: Option<Id>,
}

/// The first published form of [`TreeArgs`], which a caller built against it still sends.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TreeArgsFirst {
    pub root: Option<Id>,
    pub depth: u32,
}

impl From<TreeArgsFirst> for TreeArgs {
    fn from(first: TreeArgsFirst) -> TreeArgs {
        TreeArgs { root: first.root, depth: first.depth, after: None }
    }
}

/// What `tasks.list` and `tasks.tree` answer. A tree is in depth-first order, each task after its parent, with its
/// depth under the root; a list has depth 0 throughout.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TasksSeen {
    pub tasks: Vec<(u32, TaskSeen)>,
    /// True when more tasks matched than were given.
    pub more: bool,
    /// How many rows of tasks at the place did not read as a task: counted, never dropped unsaid. (Added at the end
    /// of the form after its first publication.)
    pub unreadable: u32,
    /// With `more`: where the next `tasks.list` or `tasks.tree` goes on (its `after`), so that no task is hidden
    /// behind the ones before it. (Added at the end of the form.)
    pub next: Option<Id>,
}

// ---------------------------------------------------------------------------------------------
// The rows of the pack's own tables (the stored form by name)
// ---------------------------------------------------------------------------------------------

/// A row of `tasks.fact`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactRow {
    pub task: Id,
    pub fact: Fact,
}

/// A row of `tasks.report`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportRow {
    pub task: Id,
    pub attempt: Option<Id>,
    pub kind: ReportKind,
    pub text: String,
    pub on: Vec<Id>,
    pub by: Id,
    /// Of a result that waits for its reviewer (`ReportKind::InReview`): what its finish named beside the text, kept
    /// for the result it becomes. (Added at the end of the form, written only when set.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judged: Option<Judged>,
}

impl ReportRow {
    /// The result that waited in this report for its reviewer, as the row of `tasks.result` it becomes.
    pub(crate) fn as_result(&self) -> ResultRow {
        ResultRow { task: self.task, attempt: self.attempt, outcome: Outcome::Done, text: self.text.clone(), by: self.by, behind: self.behind, judged: self.judged }
    }
}

/// A row of `tasks.answer`: one word of one person on one ask.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerRow {
    pub ask: Id,
    pub by: Id,
    pub option: String,
    pub evidence: Vec<Id>,
}

/// The one row of `tasks.streak` of a habit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreakRow {
    pub habit: Id,
    pub streak: Streak,
}

// ---------------------------------------------------------------------------------------------
// The walk of every form the declaration names
// ---------------------------------------------------------------------------------------------

/// Walks every form the declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
/// `core_pack_api::forms`): an input is the `args` inside the core's frame, an output the answer's bytes. An ask is
/// read at the door in its form without a caller's key ([`AskArgs`]: its bytes are a [`KeyedAskArgs`] with none).
/// The jobs' frames and counts are walked as bytes: only the core calls them.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    use crate::board_forms::{SectionAnswer, SectionRequest};
    use crate::ports;
    w.form::<CreateRequest>(names::CREATE_ARGS);
    w.form::<Created>(names::CREATED);
    w.form::<TriesArgs>(names::TASK_REF);
    w.form::<TakeRequest>(names::TAKE_ARGS);
    w.form::<GiveBackRequest>(names::GIVE_BACK_ARGS);
    w.form::<AssignArgs>(names::ASSIGN_ARGS);
    w.form::<NoteArgs>(names::NOTE_ARGS);
    w.form::<PauseRequest>(names::PAUSE_ARGS);
    w.form::<PauseHandedInArgs>(names::PAUSE_HANDED_IN_ARGS);
    w.form::<ReportArgs>(names::REPORT_ARGS);
    w.form::<FinishRequest>(names::FINISH_ARGS);
    w.form::<Moved>(names::MOVED);
    w.form::<DispatchArgs>(names::DISPATCH_ARGS);
    w.form::<Dispatched>(names::DISPATCHED);
    w.form::<SteerArgs>(names::STEER_ARGS);
    w.form::<Steered>(names::STEERED);
    w.form::<AskArgs>(names::ASK_ARGS);
    w.form::<ConsultArgs>(names::CONSULT_ARGS);
    w.form::<KeyedAsked>(names::ASKED);
    w.form::<AnswerArgs>(names::ANSWER_ARGS);
    w.form::<Answered>(names::ANSWERED);
    w.form::<WaitArgs>(names::WAIT_ARGS);
    w.form::<CheckinArgs>(names::CHECKIN_ARGS);
    w.form::<CheckedIn>(names::CHECKED_IN);
    w.form::<TaskWire>(names::TASK_SEEN);
    w.form::<ListQuery>(names::LIST_ARGS);
    w.form::<TreeArgs>(names::TREE_ARGS);
    w.form::<ListSeen>(names::TASKS_SEEN);
    w.bytes(names::ARMED);
    w.bytes(names::HEARD);
    w.bytes(names::JOB_DONE);
    w.form::<TrackerChanged>(names::TRACKER_CHANGED);
    w.form::<TrackerTold>(names::TRACKER_TOLD);
    w.form::<ReviseArgs>(names::REVISE_ARGS);
    w.form::<Revised>(names::REVISED);
    w.form::<BriefRef>(names::BRIEF_REF);
    w.form::<BriefSeen>(names::BRIEF_SEEN);
    w.form::<TriesWire>(names::TRIES_SEEN);
    w.form::<QuestionsArgs>(names::QUESTIONS_ARGS);
    w.form::<QuestionsSeen>(names::QUESTIONS_SEEN);
    w.form::<ByOriginArgs>(names::BY_ORIGIN_ARGS);
    w.form::<ByOriginSeen>(names::BY_ORIGIN_SEEN);
    w.form::<SectionRequest>(ports::BOARD_FORM_REQUEST);
    w.form::<SectionAnswer>(ports::BOARD_FORM_ANSWER);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb's arguments as text through the form its declaration names: every form the declaration
    /// names is walked, none twice, and nothing is walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let count = walked.against(&crate::declaration()).unwrap_or_else(|why| panic!("{why}"));
        println!("forms walked: {count}");
    }
}
