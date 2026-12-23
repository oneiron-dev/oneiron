//! The forms of the `tasks` pack this pack calls and fills, spelled again from its published names
//! (shared names of `tasks`, commit 1d5cd406, section 3), byte for byte: a pack's crate names no other pack's crate.
//! `tests/linear/with_tasks.rs` reads this pack's `ReviseArgs` in the real pack's form, the real `TrackerChanged` in
//! this pack's (bare, and with a whole task in it: a field missing here shifts what stands after the task), and one
//! answer of the real `tasks.get` in this pack's `TaskSeen`.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Deserializer, Serialize};

/// A field added at the end of a form of `tasks`: bytes that end before it read as its default (as `tasks` reads it).
fn tail<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    if d.is_human_readable() { T::deserialize(d) } else { Ok(T::deserialize(d).unwrap_or_default()) }
}

/// The role of a task's row. One kind of row, six roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Role {
    Task,
    Goal,
    Milestone,
    Habit,
    /// One occurrence of a habit: a child done at once.
    Checkin,
    /// A question to people (or, as a consult, to an agent): a child task assigned to each one asked.
    Ask,
}

/// The state a task reads as. The last three are an ask's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TaskState {
    /// No one is assigned.
    Open,
    Assigned,
    /// Accepted or taken: a try is open.
    Taken,
    /// Taken, and its holder reported what it waits on.
    Blocked,
    /// A try lapsed and may not be taken again without a person.
    Unconfirmed,
    Done,
    Failed,
    Cancelled,
    /// Two Assigned facts name different people: closed, nobody is picked.
    Forked,
    /// An ask that waits for its answers.
    Asked,
    /// An ask with its one settlement.
    Settled,
    /// An ask its asker withdrew before it settled.
    Withdrawn,
}

/// How a result ends a try.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Outcome {
    Done,
    Failed,
}

/// One option of an ask: its stable id and what happens next if it is picked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskOption {
    pub id: String,
    pub then: String,
}

/// The option the asker recommends, with one line of why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rec {
    pub option: String,
    pub why: String,
}

/// The asker's branch when nobody answers by "until": never an approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DefaultBranch {
    Proceed,
    Hold,
    AskMe,
}

/// How an ask's words decide it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decide {
    /// The first counted word decides.
    First,
    /// Decided as `answer` when every one asked gave it; any other counted word decides it is not.
    All { answer: String },
    /// Decided as `answer` when at least `count` of those asked gave it.
    AtLeast { count: u16, answer: String },
}

/// The form of an ask.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskSpec {
    /// The question.
    pub what: String,
    pub options: Vec<AskOption>,
    pub rec: Option<Rec>,
    /// Who is asked. Each counts once.
    pub who: Vec<Id>,
    /// With no `decide`: how many counted words a collection needs (0 reads as every one asked).
    pub need: u16,
    pub decide: Option<Decide>,
    pub until: Option<Moment>,
    pub default: DefaultBranch,
    /// A consult: the answer is evidence, or "I cannot tell"; at "until" it settles as "no answer came".
    pub consult: bool,
}

/// How an ask settled. It holds no go for any effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Settled {
    Decided { option: String },
    /// No rule: the counted words, by person, once they met the need.
    Collected { words: Vec<(Id, String)> },
    /// The cutoff came first: the asker's default branch.
    ByDefault { branch: DefaultBranch },
    /// A consult's cutoff: no answer came.
    NoAnswer,
    /// The rule's answer was not given and can no longer be: one asked said otherwise (all of a set), or too few
    /// are left to reach the number (at least N).
    No,
    /// The words disagree past the rule: as many for the answer as against it (all of a set), or two options each
    /// reached the number (at least N). Nobody is picked.
    Conflict,
    /// The answer is the ask's closing result. No option was picked.
    InWords,
}

/// The brief of a task. It is kept as the text document of the task's entity; a change of it is a new revision of
/// that document.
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

/// The input of `tasks.get`, `tasks.accept`, `tasks.take` and `tasks.ask.withdraw` (the ask's id).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRef {
    pub task: Id,
}

/// Where "done means met" was judged: the revision of the brief it was judged against and who judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judged {
    pub brief_revision: u32,
    pub by: Id,
}

/// What a move answers: the task, the state it reads as after the move, and the try the move opened or acted on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub task: Id,
    pub state: TaskState,
    pub attempt: Option<Id>,
}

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
    pub spec: AskSpec,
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
    /// The task's place, when the task is there to read. (At the end of the form.)
    pub place: Option<Place>,
    /// The task's edit number now (0 when it is gone): named as `ReviseArgs::expected` in this pack's revise. A task
    /// that moves after it is told again. (At the end of the form.)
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

/// `tasks.revise` (NAMES[tasks]): a tracker's title is `line`; `None` leaves a part as it is. The tracker's body may
/// send the line only, with `expected`: its description, priority, assignee and status stay mirror fields of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviseArgs {
    pub task: Id,
    pub line: Option<String>,
    pub objective: Option<String>,
    pub intent: Option<String>,
    pub limits: Option<Vec<String>>,
    pub read_first: Option<Vec<String>>,
    pub done_means: Option<Vec<String>>,
    pub ask_when: Option<Vec<String>>,
    pub priority: Option<u8>,
    /// The task's edit number the caller was told (`TrackerChanged::edits`): a task that moved since is refused
    /// `tasks.moved_since_read`, nothing written. (At the end of the form; written only when set.)
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "tail")]
    pub expected: Option<u32>,
}

/// What `tasks.revise` answers (NAMES[tasks]): the task, the brief's newest revision and the task's edit number
/// after this revise, which the next revise of this pack names as `ReviseArgs::expected`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revised {
    pub task: Id,
    pub revision: u32,
    #[serde(default, deserialize_with = "tail")]
    pub edits: u32,
}

impl ReviseArgs {
    /// A revise of the line alone, at the edit number told.
    pub fn line(task: Id, line: String, expected: u32) -> ReviseArgs {
        ReviseArgs { task, line: Some(line), objective: None, intent: None, limits: None, read_first: None, done_means: None, ask_when: None, priority: None, expected: Some(expected) }
    }
}
