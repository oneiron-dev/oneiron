//! The verbs of other packs this body calls, with their forms spelt here (a pack's crate names no other pack's
//! crate): `tasks.get` (the pack `tasks`), `code.change.open` (the pack `code`). Each is compared byte for byte
//! with the real pack's in the tests.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

pub const TASKS_GET: Name = Name::new("tasks.get");
pub const CODE_CHANGE_OPEN: Name = Name::new("code.change.open");
pub const CODE_READ: Name = Name::new("code.read");

/// `tasks.get`: one task by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRef {
    pub task: Id,
}

/// The START of `tasks.get`'s answer (`TaskSeen`), as far as the open try and its holder. `role` and `state` are
/// enums of unit variants, whose postcard bytes are their index: read as that number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskHeld {
    pub task: Id,
    pub line: String,
    pub role: u32,
    pub state: u32,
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
}

/// `code.change.open`: a change against `base`; `intent` is the change's text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeOpenArgs {
    pub repository: Id,
    pub base: Id,
    pub intent: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeNamed {
    pub change: Id,
}

/// The undo of a save: the change's withdrawal (`code.change.withdraw`).
pub const CODE_CHANGE_OPEN_UNDO: Name = Name::new("code.change.withdraw");

/// `code.read`: the open reads the commit's tree in the caller's own act, so the commit is one of the repository's and
/// the caller may read it. The variants are spelt up to the ones used: postcard writes a variant's index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeReadArgs {
    pub repository: Id,
    pub at: CodeAt,
    pub what: CodeReadWhat,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeAt {
    Pointer(String),
    Commit(Id),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeReadWhat {
    Tree,
}
