//! The forms of the pack `tasks` that this pack sends and reads, spelt again here from its published names (a
//! pack's crate names no other pack's crate): the input and the answer of `tasks.ask`. Postcard, fields and variants
//! in the published order. A test with the real pack compares one request and one answer byte for byte.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The verb: an ask of the caller's own, with no parent task.
pub const ASK: Name = Name::new("tasks.ask");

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

/// What `tasks.ask` answers: the ask's handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub ask: Id,
    pub state: TaskState,
}
