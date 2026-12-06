//! The forms of the pack's verbs and rows (postcard inside the core's frame; JSON at the door).

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

pub mod names {
    use core_pack_api::base::register::Name;
    pub const RUN_ARGS: Name = Name::new("program.form.run_args");
    pub const STARTED: Name = Name::new("program.form.started");
    pub const WORK: Name = Name::new("program.form.work");
    pub const RUN_SEEN: Name = Name::new("program.form.run_seen");
    pub const OUTCOME: Name = Name::new("program.form.outcome");
    pub const NOTHING: Name = Name::new("program.form.nothing");
    pub const REQUEST: Name = Name::new("program.form.request");
    pub const ANSWER: Name = Name::new("program.form.answer");
}

/// `program.run`: the caller's plain work id, the worktree (a folder on the machine whose door is asked), the command
/// (one line for `sh -c`), the expected output, and the environment pairs passed through to the program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunArgs {
    pub work: String,
    pub worktree: String,
    pub command: String,
    pub expect: String,
    pub env: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Running,
    Ended,
    Cut,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    pub work: String,
    pub state: State,
}

/// The kept run: the row under its work id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRow {
    pub asked: RunArgs,
    /// Who asked: the proved caller of `program.run`.
    pub who: Id,
    /// The machine the run was asked and started on: read from the stamp of the asking row when its outcome is kept.
    pub machine: Option<Id>,
    pub state: State,
    /// The exit code; none for a program a signal ended, or one that could not be started.
    pub exit: Option<i32>,
    pub millis: u64,
    /// The last lines of the standard output and of the standard error.
    pub last_lines: Vec<String>,
    pub last_error_lines: Vec<String>,
    /// Why it did not run, when the host could not start it.
    pub not_started: Option<String>,
}

/// The first line that differs: its number among the expected lines (1 first), what was expected, what was printed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Differs {
    pub line: u32,
    pub expected: String,
    pub printed: String,
}

/// What `program.read` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSeen {
    pub work: String,
    pub who: Id,
    pub machine: Option<Id>,
    pub worktree: String,
    pub command: String,
    pub expect: String,
    pub state: State,
    pub exit: Option<i32>,
    pub seconds: u64,
    pub millis: u64,
    pub last_lines: Vec<String>,
    pub last_error_lines: Vec<String>,
    /// `done command passed`, `did not print what it should`, `cut` or `running`.
    pub reads: String,
    pub differs: Option<Differs>,
    pub not_started: Option<String>,
}

/// The request to the host's process port (the body of the request frame, as JSON).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessRequest {
    pub worktree: String,
    pub command: String,
    pub env: Vec<(String, String)>,
    /// How many last lines of each output the host keeps.
    pub keep: u32,
}

/// The host's answer (the body of the far answer, as JSON).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessAnswer {
    pub exit: Option<i32>,
    pub millis: u64,
    pub out: Vec<String>,
    pub err: Vec<String>,
}

pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<RunArgs>(names::RUN_ARGS);
    w.form::<Started>(names::STARTED);
    w.form::<String>(names::WORK);
    w.form::<RunSeen>(names::RUN_SEEN);
    w.form::<core_pack_api::OutcomeTold>(names::OUTCOME);
    w.form::<()>(names::NOTHING);
    w.bytes(names::REQUEST);
    w.bytes(names::ANSWER);
}
