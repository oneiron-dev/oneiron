//! The pack's forms: the arguments and the output of each verb (postcard, fields in the order written here, inside
//! the core's frame `ActInput::args`), the rows of its own tables (the stored form by name: `Draft::in_form`,
//! `Row::read_in_form`), and the request and answer of its port. The core never reads them; their names in the
//! declaration are [`names`].

pub use crate::ask_rule::{AskOption, AskSpec, AskSpecFirst, Decide, DefaultBranch, Rec, Settled};
pub use crate::facts::{Fact, TryDisposition};
pub use crate::state::{Outcome, ReportKind, TaskState};
pub use crate::tree::{Role, Streak};
pub use crate::table::{Entry, EntryCursor, EntryPage, EntryRow, Event, TableCut};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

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
}

// ---------------------------------------------------------------------------------------------
// The brief, and a task as it is written
// ---------------------------------------------------------------------------------------------

/// The brief of a task. It is kept as the text document of the task's entity and nowhere else; a change of it
/// (`tasks.revise`) is a new revision in that document.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Brief {
    pub objective: String,
    pub intent: String,
    pub limits: Vec<String>,
    /// Handles of what to read first, never pasted text.
    pub read_first: Vec<String>,
    pub done_means: Vec<String>,
    pub ask_when: Vec<String>,
}

/// `tasks.revise`: what changes of a task; `None` leaves a part as it is. Called AT THE TASK'S PLACE by the task's
/// owner. A change of any part of the brief makes a new revision; the line and the priority are replaced in place.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReviseArgs {
    pub task: Id,
    pub line: Option<String>,
    pub objective: Option<String>,
    pub intent: Option<String>,
    pub limits: Option<Vec<String>>,
    pub read_first: Option<Vec<String>>,
    pub done_means: Option<Vec<String>>,
    pub ask_when: Option<Vec<String>>,
    /// A small number a tracker gives (0: none). Kept, never read by this pack.
    pub priority: Option<u8>,
    /// The task's edit number the caller read (`Revised::edits`; every revise that writes bumps it). The body of
    /// the tracker's pack MUST name it, and a task that moved since is refused `tasks.moved_since_read`, nothing
    /// written; for the owner it is optional. (Added at the end of the form after its first publication: written
    /// only when set, so a value without it is the first form byte for byte; the first form reads as `None`.)
    #[serde(default, deserialize_with = "tail")]
    pub expected: Option<u32>,
    /// What the task waits on, set again (`None` keeps it): an import that opened a row before the row it depends
    /// on wires the two once both stand. By the owner only. (Added at the end of the form after its third
    /// publication, with `open_to_take`.)
    #[serde(default, deserialize_with = "tail")]
    pub waits_on: Option<Vec<Id>>,
    /// Whether the task is open to take, set again (`None` keeps it). By the owner only.
    #[serde(default, deserialize_with = "tail")]
    pub open_to_take: Option<bool>,
}

/// The tail of the form is written as far as its last field that is set, each field before it in its own place
/// (`None` too), so a form with none of them set is the first form byte for byte, and a wiring with no `expected`
/// does not read as one.
impl Serialize for ReviseArgs {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut form = to.serialize_struct("ReviseArgs", 12)?;
        form.serialize_field("task", &self.task)?;
        form.serialize_field("line", &self.line)?;
        form.serialize_field("objective", &self.objective)?;
        form.serialize_field("intent", &self.intent)?;
        form.serialize_field("limits", &self.limits)?;
        form.serialize_field("read_first", &self.read_first)?;
        form.serialize_field("done_means", &self.done_means)?;
        form.serialize_field("ask_when", &self.ask_when)?;
        form.serialize_field("priority", &self.priority)?;
        let set = [self.expected.is_some(), self.waits_on.is_some(), self.open_to_take.is_some()];
        let last = set.iter().rposition(|set| *set).map_or(0, |at| at + 1);
        if last > 0 { form.serialize_field("expected", &self.expected)? } else { form.skip_field("expected")? }
        if last > 1 { form.serialize_field("waits_on", &self.waits_on)? } else { form.skip_field("waits_on")? }
        if last > 2 { form.serialize_field("open_to_take", &self.open_to_take)? } else { form.skip_field("open_to_take")? }
        form.end()
    }
}

impl ReviseArgs {
    /// A revision of this task that changes nothing yet.
    pub fn of(task: Id) -> ReviseArgs {
        ReviseArgs { task, line: None, objective: None, intent: None, limits: None, read_first: None, done_means: None, ask_when: None, priority: None, expected: None, waits_on: None, open_to_take: None }
    }
}

/// What `tasks.revise` answers: the task and the number of the brief's newest revision. Never words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revised {
    pub task: Id,
    pub revision: u32,
    /// The task's edit number after this revise: name it as `ReviseArgs::expected` in the next one. (Added at the
    /// end after the form's first publication: a caller's copy that ends at `revision` reads the answer.)
    #[serde(default, deserialize_with = "tail")]
    pub edits: u32,
}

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

/// `tasks.create`. The task is made at the call's place (call it at the project).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateArgs {
    /// The one line.
    pub line: String,
    /// Any role but `Ask` (an ask is made by `tasks.ask`) and `Checkin` (by `tasks.checkin`).
    pub role: Role,
    pub brief: Brief,
    pub parent: Option<Id>,
    /// The tasks it waits on: it is ready when each has a result.
    pub waits_on: Vec<Id>,
    pub due: Option<Moment>,
    /// Its type: an id of the pack `task-types`. Kept, never read by this pack.
    pub type_ref: Option<Id>,
    /// Someone on the project's roster; `None` leaves it open.
    pub assignee: Option<Id>,
    /// `None` reads the key `tasks.open_to_take`.
    pub open_to_take: Option<bool>,
    /// A watcher: at `due` the pack writes its result, and what waits on it is ready.
    pub watch: bool,
    /// The thread or message it was made from, when it was.
    pub origin: Option<Id>,
    /// The rows of Memory the task is made from (a repository, a finding): its entity is written from them, Memory
    /// refuses one the caller is not shown, and an erase of one takes the task and every row that hangs on it. At
    /// most `ceilings::SOURCES`. (Added at the end of the form after its first publication; the first form, which
    /// ends at `origin`, still reads as the real type, through [`tail`].) Always written, so that the field after it
    /// reads in its own place.
    #[serde(default, deserialize_with = "tail")]
    pub written_from: Vec<RowKey>,
    /// A caller's key, at most `ceilings::CALLER_KEY_BYTES` bytes: with it the task's id is made from the key, the
    /// place and the maker, not from the act, so one caller asking for "the one task of this" from two acts gets
    /// one task: a create that finds the task of that key standing writes nothing and answers it
    /// (`Created::already_stood`). `None`: every create makes a task, as before. (Added at the end of the form after
    /// its second publication; the forms that end at `origin` and at `written_from` still call.)
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "tail")]
    pub caller_key: Option<Vec<u8>>,
}

impl CreateArgs {
    /// A task of one line and nothing else.
    pub fn line(line: &str) -> CreateArgs {
        CreateArgs { line: line.to_string(), role: Role::Task, brief: Brief::default(), parent: None, waits_on: Vec::new(), due: None, type_ref: None, assignee: None, open_to_take: None, watch: false, origin: None, written_from: Vec::new(), caller_key: None }
    }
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

/// What `tasks.create` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Created {
    pub task: Id,
    pub state: TaskState,
    /// True when the create named a caller's key whose task stood already: nothing was made, and `task` and `state`
    /// are the standing task's. (Added at the end after the form's first publication: a caller's copy that ends at
    /// `state` reads the answer, as postcard leaves trailing bytes unread; a reader of THIS form does not read an
    /// answer made before it: postcard gives no default for a missing last field; `default` serves a
    /// self-describing reader only.)
    #[serde(default, deserialize_with = "tail")]
    pub already_stood: bool,
}

/// The input of `tasks.get`, `tasks.accept`, `tasks.take` and `tasks.ask.withdraw` (the ask's id).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRef {
    pub task: Id,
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

/// Opt in to a length-delimited dispatch projection after the normal `tasks.get` answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchQuery {
    pub task: Id,
    pub dispatch_view: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchSeen {
    pub task: Id,
    pub place: Place,
    pub given: Id,
    pub by: Id,
    pub to: Id,
    pub attempt: Option<Id>,
    pub revision: u32,
    pub digest: [u8; 32],
    pub versions: Vec<(RowKey, Id)>,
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

/// A checkpoint of both exact-place tables. An absent identity must be
/// explicit, not a missing field. Program's cut has the same wire shape as T.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedState {
    pub tasks: TableCut,
    pub program: TableCut,
    #[serde(deserialize_with = "Option::deserialize")]
    pub holder: Option<Id>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub attempt: Option<Id>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub hand_in: Option<Id>,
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
request!(CreateRequest {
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
    #[serde(skip_serializing_if = "Option::is_none")]
    caller_key: Option<Vec<u8>>,
});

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

/// Where "done means met" was judged: the revision of the brief it was judged against and who judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judged {
    pub brief_revision: u32,
    pub by: Id,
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

/// What a move answers: the task, the state it reads as after the move, and the try the move opened or acted on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub task: Id,
    pub state: TaskState,
    pub attempt: Option<Id>,
}

// ---------------------------------------------------------------------------------------------
// The ask
// ---------------------------------------------------------------------------------------------

/// `tasks.ask`: an ask as a child of `task` (`None`: an ask of the caller's own, with no parent). The form as first
/// published with `about` (written only when set); a caller's key travels in [`KeyedAskArgs`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskArgs {
    pub task: Option<Id>,
    pub spec: AskSpec,
}

/// The input of `tasks.ask` with a caller's key, at most `ceilings::CALLER_KEY_BYTES` bytes: with it the ask's id is
/// made from the key, the place, the asker and the calling pack, not from the act, so one asker asking "the one ask
/// of this" from two acts gets one ask: an ask that finds the ask of that key standing writes nothing and answers it
/// (`KeyedAsked::already_stood`). Without a key it is written as [`AskArgs`], byte for byte; with one, `about` is
/// written with its tag, then the key. Every form of `tasks.ask` reads as this (a missing tail is absent).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyedAskArgs {
    pub ask: AskArgs,
    pub caller_key: Option<Vec<u8>>,
}

impl Serialize for KeyedAskArgs {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Some(key) = &self.caller_key else { return self.ask.serialize(s) };
        (self.ask.task, AskSpecFirst::from(self.ask.spec.clone()), self.ask.spec.about, Some(key)).serialize(s)
    }
}

impl<'de> Deserialize<'de> for KeyedAskArgs {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<KeyedAskArgs, D::Error> {
        #[derive(Deserialize)]
        struct Written {
            task: Option<Id>,
            spec: AskSpecFirst,
            #[serde(default, deserialize_with = "tail")]
            about: Option<Id>,
            #[serde(default, deserialize_with = "tail")]
            caller_key: Option<Vec<u8>>,
        }
        let Written { task, spec, about, caller_key } = Written::deserialize(d)?;
        Ok(KeyedAskArgs { ask: AskArgs { task, spec: AskSpec { about, ..spec.into() } }, caller_key })
    }
}

/// The first published form of [`AskArgs`] (its form ends at `consult`), which a caller built against it still sends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskArgsFirst {
    pub task: Option<Id>,
    pub spec: AskSpecFirst,
}

impl From<AskArgsFirst> for AskArgs {
    fn from(first: AskArgsFirst) -> AskArgs {
        AskArgs { task: first.task, spec: first.spec.into() }
    }
}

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

/// What `tasks.ask` and `tasks.consult` answer, at once: the handle. (The answer is a [`KeyedAsked`]; this form is
/// its head, as first published.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub ask: Id,
    pub state: TaskState,
}

/// The whole answer of `tasks.ask` and `tasks.consult`: [`Asked`], then `already_stood`: true when the ask named a
/// caller's key whose ask stood already: nothing was made, and the handle is the standing ask's. A caller's copy that
/// ends at `state` reads the answer, as postcard leaves trailing bytes unread.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyedAsked {
    pub asked: Asked,
    #[serde(default, deserialize_with = "tail")]
    pub already_stood: bool,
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

/// The result that closed a task, as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultSeen {
    pub outcome: Outcome,
    pub text: String,
    pub attempt: Option<Id>,
    pub by: Id,
    pub behind: Option<Id>,
    pub judged: Option<Judged>,
}

/// One word on an ask, as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordSeen {
    pub by: Id,
    pub option: String,
    pub evidence: Vec<Id>,
    pub counted: bool,
}

/// An ask, as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskSeen {
    pub asker: Id,
    /// The form as first published: a read does not give `about`, so a reader's copy from before it reads every ask.
    pub spec: AskSpecFirst,
    pub words: Vec<WordSeen>,
    pub settlement: Option<Settled>,
}

/// One task as a read gives it: its row, and what its facts, results and reports say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSeen {
    pub task: Id,
    pub line: String,
    pub role: Role,
    pub state: TaskState,
    /// Everything it waits on has a result. A dependency the reader cannot see counts as not done.
    pub ready: bool,
    pub parent: Option<Id>,
    pub waits_on: Vec<Id>,
    pub due: Option<Moment>,
    pub type_ref: Option<Id>,
    pub owner: Option<Id>,
    pub assignee: Option<Id>,
    /// The holder of the open try, and the try.
    pub holder: Option<Id>,
    pub attempt: Option<Id>,
    pub partner: Option<Id>,
    pub open_to_take: bool,
    pub watch: bool,
    /// What its holder reported it waits on, while blocked.
    pub blocked_on: Vec<Id>,
    /// Both people named, when two Assigned facts name different ones.
    pub fork: Option<(Id, Id)>,
    /// `tasks.get` gives the brief; `tasks.list` and `tasks.tree` leave it out.
    pub brief: Option<Brief>,
    pub result: Option<ResultSeen>,
    /// For the role `Ask`.
    pub ask: Option<AskSeen>,
    pub key: RowKey,
    pub done_at: Option<Moment>,
}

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

/// The `TriesSeen` prefix followed, only when handed-in pauses exist, by `handed_in_pauses`.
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
        }
    }
}

// Tasks without handed-in pauses preserve exact `TriesSeen` bytes and JSON fields.
impl Serialize for TriesWire {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let with_handed_in = !self.handed_in_pauses.is_empty();
        let with_entries =
            to.is_human_readable() || !self.entries.is_empty() || self.next.is_some() || with_handed_in;
        let len = if with_handed_in {
            13
        } else if with_entries {
            12
        } else {
            10
        };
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

/// `tasks.list` with the optional cut flags. The original `ListArgs` remains
/// constructible by callers that spell out every field of the published form.
#[derive(Clone, Debug, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct ListQuery {
    pub asked: Option<Id>,
    pub origin: Option<Id>,
    pub role: Option<Role>,
    pub live_only: bool,
    pub count: u32,
    #[serde(default, deserialize_with = "tail")]
    pub after: Option<Id>,
    #[serde(default, deserialize_with = "tail")]
    pub ready_only: bool,
    /// Include a cut of the whole table. Only for an unfiltered page.
    #[serde(default, deserialize_with = "tail")]
    pub cut: bool,
    /// A peer's local stamp read. Returns the same cut without loading a reply page.
    #[serde(default, deserialize_with = "tail")]
    pub stamp_only: bool,
    /// The newest made first, in place of the order of their ids (and, with `ready_only`, in place of the order their
    /// owner gave). Every task asked for is put in this order before the page is cut; `next` goes on in it.
    #[serde(default, deserialize_with = "tail")]
    pub newest_first: bool,
}

// Write through the last true flag, retaining intervening false tags in postcard.
impl Serialize for ListQuery {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let has_stamp = self.stamp_only || self.newest_first;
        let has_cut = self.cut || has_stamp;
        let has_ready = self.ready_only || has_cut;
        let tail = [has_ready, has_cut, has_stamp, self.newest_first];
        let len = 6 + tail.into_iter().filter(|written| *written).count();
        let mut form = to.serialize_struct("ListQuery", len)?;
        form.serialize_field("asked", &self.asked)?;
        form.serialize_field("origin", &self.origin)?;
        form.serialize_field("role", &self.role)?;
        form.serialize_field("live_only", &self.live_only)?;
        form.serialize_field("count", &self.count)?;
        form.serialize_field("after", &self.after)?;
        if has_ready {
            form.serialize_field("ready_only", &self.ready_only)?;
        }
        if has_cut {
            form.serialize_field("cut", &self.cut)?;
        }
        if has_stamp {
            form.serialize_field("stamp_only", &self.stamp_only)?;
        }
        if self.newest_first {
            form.serialize_field("newest_first", &true)?;
        }
        form.end()
    }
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

/// The `TasksSeen` prefix followed, for an unfiltered cut request only, by `cut`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ListSeen {
    pub tasks: Vec<(u32, TaskSeen)>,
    pub more: bool,
    pub unreadable: u32,
    pub next: Option<Id>,
    #[serde(default, deserialize_with = "tail")]
    pub cut: Option<TableCut>,
}

// Positional bytes without a cut end where the published `TasksSeen` ends; the named form always says `cut`.
impl Serialize for ListSeen {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let with_cut = self.cut.is_some() || to.is_human_readable();
        let mut form = to.serialize_struct("ListSeen", 4 + usize::from(with_cut))?;
        form.serialize_field("tasks", &self.tasks)?;
        form.serialize_field("more", &self.more)?;
        form.serialize_field("unreadable", &self.unreadable)?;
        form.serialize_field("next", &self.next)?;
        if with_cut {
            form.serialize_field("cut", &self.cut)?;
        }
        form.end()
    }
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

/// A row of `tasks.result`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultRow {
    pub task: Id,
    pub attempt: Option<Id>,
    pub outcome: Outcome,
    pub text: String,
    pub by: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judged: Option<Judged>,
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
}

/// A row of `tasks.answer`: one word of one person on one ask.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerRow {
    pub ask: Id,
    pub by: Id,
    pub option: String,
    pub evidence: Vec<Id>,
}

/// The one row of `tasks.settlement` of an ask.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettlementRow {
    pub ask: Id,
    pub how: Settled,
    /// The ids of the answers that settled it; empty when the cutoff did.
    pub answers: Vec<Id>,
}

/// The one row of `tasks.streak` of a habit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreakRow {
    pub habit: Id,
    pub streak: Streak,
}

// ---------------------------------------------------------------------------------------------
// The port `tasks.tracker`
// ---------------------------------------------------------------------------------------------

/// How a task changed, as the tracker's filler is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackerHow {
    /// The task, one of its facts, or one of its results was written or changed.
    Changed,
    /// The task was archived, deleted or erased: `seen` is `None`.
    Gone,
}

/// The request of `tasks.tracker.changed`: a changed task with what its facts say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerChanged {
    pub task: Id,
    pub how: TrackerHow,
    pub seen: Option<TaskSeen>,
    /// The task's place, when the task is there to read: a filler's row about the task sits at this place, and a
    /// change from outside is a call of this pack's verbs AT this place. (Added at the end of the form.)
    pub place: Option<Place>,
    /// The task's edit number now (0 when it is gone): the tracker names it as `ReviseArgs::expected` in its revise.
    /// A task that moves after it is told again. (Added at the end of the form; a filler's copy that ends at `place`
    /// or before reads the head.)
    #[serde(default, deserialize_with = "tail")]
    pub edits: u32,
}

/// The answer of `tasks.tracker.changed`. A change from outside does not come back here: the filler calls this
/// pack's verbs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TrackerTold {
    /// False when the filler keeps no mirror of this task.
    pub mirrored: bool,
}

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
    w.form::<TaskSeen>(names::TASK_SEEN);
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
