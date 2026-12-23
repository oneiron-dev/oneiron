//! The forms of the pack `tasks` this pack calls and fills, from the crate `tasks` publishes them in (`forms-tasks`):
//! the read of a task, the revise of its line, and the request and the answer of the port `tasks.tracker`.
//!
//! A tracker's title is a task's `line`. The tracker's body may send the line only, with `expected`, the edit number
//! it was told (`TrackerChanged::edits`): a task that moved since is refused `tasks.moved_since_read`, nothing
//! written. The description, the priority, the assignee and the status stay mirror fields of this pack's own.

pub use forms_tasks::{
    ReviseArgs, Revised, TaskRef, TaskSeen, TaskState, TrackerChanged, TrackerHow, TrackerTold,
};
