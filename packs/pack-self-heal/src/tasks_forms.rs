//! The forms of `tasks` this pack calls, from the crate the pack `tasks` publishes them in (`forms-tasks`): the read
//! of a task, and the ask a case is handed with.
// NAMES[tasks]

pub use forms_tasks::{
    AskArgs, AskOption, AskSpec, Asked, DefaultBranch, Outcome, TaskRef, TaskSeen,
};
