//! The verbs of other packs this body calls, with their forms. Those of `tasks.get` are the types of `forms-tasks`,
//! the crate the pack `tasks` publishes them in; those of `code.change.open` and `code.read` (the pack `code`) are the
//! types of `forms-code-history`.

use core_pack_api::base::register::Name;
pub use forms_code_history::{
    At as CodeAt, ChangeNamed, ChangeOpenArgs, ReadArgs as CodeReadArgs, ReadWhat as CodeReadWhat,
};
pub use forms_tasks::{TaskRef, TaskSeen};

pub const TASKS_GET: Name = Name::new("tasks.get");
pub const CODE_CHANGE_OPEN: Name = Name::new("code.change.open");
pub const CODE_READ: Name = Name::new("code.read");

/// The undo of a save: the change's withdrawal (`code.change.withdraw`).
pub const CODE_CHANGE_OPEN_UNDO: Name = Name::new("code.change.withdraw");
