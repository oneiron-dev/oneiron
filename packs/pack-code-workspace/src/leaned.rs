//! The verbs of other packs this body calls, with their forms. Those of `tasks.get` are the types of `forms-tasks`,
//! the crate the pack `tasks` publishes them in. Those of `code.change.open` and `code.read` (the pack `code`) are
//! spelt here; the tests compare `code.change.open`'s byte for byte with the real pack's.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
pub use forms_tasks::{TaskRef, TaskSeen};
use serde::{Deserialize, Serialize};

pub const TASKS_GET: Name = Name::new("tasks.get");
pub const CODE_CHANGE_OPEN: Name = Name::new("code.change.open");
pub const CODE_READ: Name = Name::new("code.read");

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
