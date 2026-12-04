//! The forms of the pack `tasks` that this pack sends and reads, spelt again here from its published names (a
//! pack's crate names no other pack's crate): the input and the answer of `tasks.ask` with a caller's key, and
//! what `tasks.get` answers of an ask (its published spec, its words, its settlement). Postcard, fields and
//! variants in the published order. A test with the real pack compares the keyed request and the answer byte for
//! byte, and the doors read the real pack's answers through these forms.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The verb: an ask of the caller's own, with no parent task.
pub const ASK: Name = Name::new("tasks.ask");
/// The read of one task or ask by its id: input [`TaskRef`], answer [`TaskSeen`].
pub const GET: Name = Name::new("tasks.get");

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
    /// Left out when nobody is named: the bytes are then those of the first published form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskArgs {
    pub task: Option<Id>,
    pub spec: AskSpec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskState {
    Open,
    Assigned,
    Taken,
    Blocked,
    Unconfirmed,
    Done,
    Failed,
    Cancelled,
    Forked,
    Asked,
    Settled,
    Withdrawn,
}

/// `tasks.ask` with a caller's key: with it the ask's id is made from the key, the place, the asker and the calling
/// pack, and an ask of that key that stands is answered with nothing written. Without a key it is written as
/// [`AskArgs`], byte for byte; with one: `task`, the spec's first form, `about` WITH its tag, then the key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyedAskArgs {
    pub ask: AskArgs,
    pub caller_key: Option<Vec<u8>>,
}

impl Serialize for KeyedAskArgs {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Some(key) = &self.caller_key else { return self.ask.serialize(s) };
        let spec = self.ask.spec.clone();
        let first = AskSpecFirst { what: spec.what, options: spec.options, rec: spec.rec, who: spec.who, need: spec.need, decide: spec.decide, until: spec.until, default: spec.default, consult: spec.consult };
        (self.ask.task, first, spec.about, Some(key)).serialize(s)
    }
}

/// The head of what `tasks.ask` answers: the ask's handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub ask: Id,
    pub state: TaskState,
}

/// The whole answer of `tasks.ask`: the handle, then `already_stood`: true when the ask named a caller's key whose
/// ask stood already: nothing was made, and the handle is the standing ask's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyedAsked {
    pub asked: Asked,
    pub already_stood: bool,
}

/// The input of `tasks.get`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRef {
    pub task: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Task,
    Goal,
    Milestone,
    Habit,
    Checkin,
    Ask,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Brief {
    pub objective: String,
    pub intent: String,
    pub limits: Vec<String>,
    pub read_first: Vec<String>,
    pub done_means: Vec<String>,
    pub ask_when: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judged {
    pub brief_revision: u32,
    pub by: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultSeen {
    pub outcome: Outcome,
    pub text: String,
    pub attempt: Option<Id>,
    pub by: Id,
    pub behind: Option<Id>,
    pub judged: Option<Judged>,
}

/// One word on an ask, as a read gives it: who spoke, and whether it counted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordSeen {
    pub by: Id,
    pub option: String,
    pub evidence: Vec<Id>,
    pub counted: bool,
}

/// The spec of an ask as a read gives it: the first published form, without `about`.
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

/// How an ask settled.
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
pub struct AskSeen {
    pub asker: Id,
    pub spec: AskSpecFirst,
    pub words: Vec<WordSeen>,
    pub settlement: Option<Settled>,
}

/// One task as a read gives it. This pack reads the last field: the ask.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSeen {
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
}

/// The two options of the ask of a trade-off, by their ids.
pub const OPTION_CANDIDATE: &str = "candidate";
pub const OPTION_INCUMBENT: &str = "incumbent";

/// The key of the ONE ask of a verdict "trade-off": made from the campaign's id and the verdict's id and from
/// nothing a caller chooses. The pack `tasks` makes one ask for one key (by one asker at one place, for this
/// pack): an ask said again answers the ask that stands, whoever is asked today.
pub fn tradeoff_ask_key(campaign: Id, verdict: Id) -> Vec<u8> {
    [b"experiment.tradeoff.ask/".as_slice(), campaign.as_bytes(), verdict.as_bytes()].concat()
}

/// The ask of a verdict "trade-off", as the pack puts it. Its text names the verdict by its id and no candidate
/// and no word of a case: its reader opens the verdict under their own Grant. No ask is known by this text: the
/// pack's ask is the one `tasks.ask` answered under [`tradeoff_ask_key`], kept by its id on the verdict's row.
pub fn tradeoff_ask(verdict: Id, who: Vec<Id>) -> AskSpec {
    let option = |id: &str, then: &str| AskOption { id: id.into(), then: then.into() };
    AskSpec {
        what: format!("A verdict of an experiment campaign at this place is a trade-off: a gain on one axis of the goal against a loss on another. Read it with experiment.verdict.get and answer for the candidate or for the incumbent: your answer is the pick. Verdict {verdict}."),
        options: vec![option(OPTION_CANDIDATE, "the candidate is the pick"), option(OPTION_INCUMBENT, "the incumbent is the pick")],
        rec: None,
        who,
        need: 0,
        decide: Some(Decide::First),
        until: None,
        default: DefaultBranch::Hold,
        consult: false,
        about: None,
    }
}
