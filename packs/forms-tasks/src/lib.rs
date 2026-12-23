//! The forms of `tasks`' verbs and of its port `tasks.tracker`: a task, its brief and its states, an ask and its
//! settlement, the reads. Every other crate that sends or reads one names this crate: `pack-tasks` is the publisher,
//! and no other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Deserializer, Serialize};

/// Reads a field added at the END of a published form. A caller's bytes from before end where the field would begin,
/// and postcard gives no default for a missing last field: here they read as the field's default. A self-describing
/// reader stays strict.
fn tail<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    if d.is_human_readable() {
        T::deserialize(d)
    } else {
        Ok(T::deserialize(d).unwrap_or_default())
    }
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
    /// The person or agent the ask is about, when it is about one: the ask is written from that one's row and goes
    /// with its erase. A read gives the form without it. (Added at the end of the form after its first
    /// publication; the first form, which ends at `consult`, still calls and reads.)
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "tail"
    )]
    pub about: Option<Id>,
}

/// The first published form of [`AskSpec`], which ends at `consult`: what a caller built against it sends, what an
/// ask stored before the field holds, and what a read gives (a form inside a longer answer has no field to leave out).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskSpecFirst {
    pub what: String,
    pub options: Vec<AskOption>,
    pub rec: Option<Rec>,
    pub who: Vec<Id>,
    pub need: u16,
    pub decide: Option<Decide>,
    pub until: Option<Moment>,
    pub default: DefaultBranch,
    pub consult: bool,
}

/// How an ask settled. It holds no go for any effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Settled {
    Decided {
        option: String,
    },
    /// No rule: the counted words, by person, once they met the need.
    Collected {
        words: Vec<(Id, String)>,
    },
    /// The cutoff came first: the asker's default branch.
    ByDefault {
        branch: DefaultBranch,
    },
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

/// How one try was disposed. A fact about the try, never a state of the task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TryDisposition {
    /// The start was refused: the try did not go on as a model's start.
    RefusedStart,
    /// The try went on. Recording it does not release an open try.
    Continued,
    /// A receipt of a row for this try. A different reason is a different receipt.
    RowReceipt,
}

/// The brief of a task. It is kept as the text document of the task's entity and nowhere else; a change of it
/// (`tasks.revise`) is a new revision in that document.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brief {
    pub objective: String,
    pub intent: String,
    pub limits: Vec<String>,
    /// Handles of what to read first, never pasted text.
    pub read_first: Vec<String>,
    pub done_means: Vec<String>,
    pub ask_when: Vec<String>,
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
    /// ends at `origin`, still reads as the real type, through `tail`.) Always written, so that the field after it
    /// reads in its own place.
    #[serde(default, deserialize_with = "tail")]
    pub written_from: Vec<RowKey>,
    /// A caller's key, at most `ceilings::CALLER_KEY_BYTES` bytes: with it the task's id is made from the key, the
    /// place and the maker, not from the act, so one caller asking for "the one task of this" from two acts gets
    /// one task: a create that finds the task of that key standing writes nothing and answers it
    /// (`Created::already_stood`). `None`: every create makes a task, as before. (Added at the end of the form after
    /// its second publication; the forms that end at `origin` and at `written_from` still call.)
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "tail"
    )]
    pub caller_key: Option<Vec<u8>>,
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

/// `tasks.ask`: an ask as a child of `task` (`None`: an ask of the caller's own, with no parent). The form as first
/// published with `about` (written only when set); a caller's key travels in `KeyedAskArgs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskArgs {
    pub task: Option<Id>,
    pub spec: AskSpec,
}

/// The first published form of [`AskArgs`] (its form ends at `consult`), which a caller built against it still sends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskArgsFirst {
    pub task: Option<Id>,
    pub spec: AskSpecFirst,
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTold {
    /// False when the filler keeps no mirror of this task.
    pub mirrored: bool,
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
    /// Two Assigned facts name different people (two of the owner, or two takes that met): nobody is picked, both
    /// are named, and the task's owner resolves it by `assign` or `reassign`. A result either wrote is kept.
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

/// `T`, a cut of the task table at one exact place of the bound vault, compared only under the same authorized view.
/// `stamp` is opaque: a digest of the place and every standing row of the table by key, with its version
/// and the act that wrote it. `revision` counts those rows and the tasks' entity edits; `through` is the highest
/// carried source ordinal. Neither is a clock, and neither stands in for the stamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableCut {
    pub stamp: Id,
    pub revision: u64,
    pub through: u64,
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

impl From<AskSpecFirst> for AskSpec {
    fn from(first: AskSpecFirst) -> AskSpec {
        let AskSpecFirst {
            what,
            options,
            rec,
            who,
            need,
            decide,
            until,
            default,
            consult,
        } = first;
        AskSpec {
            what,
            options,
            rec,
            who,
            need,
            decide,
            until,
            default,
            consult,
            about: None,
        }
    }
}

impl From<AskSpec> for AskSpecFirst {
    fn from(spec: AskSpec) -> AskSpecFirst {
        let AskSpec {
            what,
            options,
            rec,
            who,
            need,
            decide,
            until,
            default,
            consult,
            about: _,
        } = spec;
        AskSpecFirst {
            what,
            options,
            rec,
            who,
            need,
            decide,
            until,
            default,
            consult,
        }
    }
}

impl CreateArgs {
    /// A task of one line and nothing else.
    pub fn line(line: &str) -> CreateArgs {
        CreateArgs {
            line: line.to_string(),
            role: Role::Task,
            brief: Brief::default(),
            parent: None,
            waits_on: Vec::new(),
            due: None,
            type_ref: None,
            assignee: None,
            open_to_take: None,
            watch: false,
            origin: None,
            written_from: Vec::new(),
            caller_key: None,
        }
    }
}

impl From<AskArgsFirst> for AskArgs {
    fn from(first: AskArgsFirst) -> AskArgs {
        AskArgs {
            task: first.task,
            spec: first.spec.into(),
        }
    }
}

impl TaskState {
    /// True for a state no move leaves but a redo: done, failed, cancelled, settled, withdrawn. A fork is no end:
    /// its owner resolves it, or cancels the task.
    pub fn is_end(self) -> bool {
        matches!(
            self,
            TaskState::Done
                | TaskState::Failed
                | TaskState::Cancelled
                | TaskState::Settled
                | TaskState::Withdrawn
        )
    }

    /// The state's word (`open`, `assigned`, `taken`, `blocked`, `unconfirmed`, `done`, `failed`, `cancelled`,
    /// `forked`, `asked`, `settled`, `withdrawn`).
    pub fn word(self) -> &'static str {
        match self {
            TaskState::Open => "open",
            TaskState::Assigned => "assigned",
            TaskState::Taken => "taken",
            TaskState::Blocked => "blocked",
            TaskState::Unconfirmed => "unconfirmed",
            TaskState::Done => "done",
            TaskState::Failed => "failed",
            TaskState::Cancelled => "cancelled",
            TaskState::Forked => "forked",
            TaskState::Asked => "asked",
            TaskState::Settled => "settled",
            TaskState::Withdrawn => "withdrawn",
        }
    }
}

impl Role {
    /// The role's word, as a row's field and a refusal spell it (`task`, `goal`, `milestone`, `habit`, `checkin`, `ask`).
    pub fn word(self) -> &'static str {
        match self {
            Role::Task => "task",
            Role::Goal => "goal",
            Role::Milestone => "milestone",
            Role::Habit => "habit",
            Role::Checkin => "checkin",
            Role::Ask => "ask",
        }
    }

    /// The role a word spells; `None` for any other word.
    pub fn from_word(word: &str) -> Option<Role> {
        [
            Role::Task,
            Role::Goal,
            Role::Milestone,
            Role::Habit,
            Role::Checkin,
            Role::Ask,
        ]
        .into_iter()
        .find(|role| role.word() == word)
    }
}
