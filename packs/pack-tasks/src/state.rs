//! The state of a task as a READ: worked out from its standing (the fold of its facts), its results and its
//! reports, and stored nowhere. "Ready" is worked out here too. Pure: values in, values out.
// PORTED FROM crates/oneiron/src/task_verb/terminal_state.rs and crates/oneiron/src/task_verb/scheduling.rs @ fc850abbb26

use crate::facts::Standing;
use crate::tree::Role;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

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

impl TaskState {
    /// True for a state no move leaves but a redo: done, failed, cancelled, forked, settled, withdrawn.
    pub fn is_end(self) -> bool {
        todo!("pure module A: the state as a read")
    }
    /// The state's word (`open`, `assigned`, `taken`, `blocked`, `unconfirmed`, `done`, `failed`, `cancelled`,
    /// `forked`, `asked`, `settled`, `withdrawn`).
    pub fn word(self) -> &'static str {
        todo!("pure module A: the state as a read")
    }
}

/// How a result ends a try.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Outcome {
    Done,
    Failed,
}

/// What a report says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ReportKind {
    Progress,
    /// The holder waits on something (`on`).
    Blocked,
    /// The holder gave the task back: its try is closed, the promise stands.
    GivenBack,
    /// The assignee declined before accepting.
    Declined,
    /// The holder objected (dial at voice): the task goes on.
    Objected,
    /// The holder refused (dial at veto or full): the task is given back.
    Refused,
}

/// A result, as the state reads it (no word of its text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultSeen {
    pub id: Id,
    /// The try it came from; `None` for a result the owner wrote with no try (a close as failed, a watcher's).
    pub attempt: Option<Id>,
    pub outcome: Outcome,
    pub by: Id,
    pub at: Moment,
}

/// A report, as the state reads it (no word of its text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportSeen {
    pub id: Id,
    pub attempt: Option<Id>,
    pub kind: ReportKind,
    /// What a block waits on.
    pub on: Vec<Id>,
    pub by: Id,
    pub at: Moment,
}

/// The tries that are closed: each one a result or a give-back (a give-back, a refusal that gives back) names.
pub fn closed_tries(_results: &[ResultSeen], _reports: &[ReportSeen]) -> BTreeSet<Id> {
    todo!("pure module A: the state as a read")
}

/// Of the results of one task, the one that closes it: from the try whose Accepted counts, or one the owner wrote
/// with no try; not one a later Assigned set aside (`set_aside`). Another result is kept and changes nothing.
pub fn closing_result<'a>(_standing: &Standing, _results: &'a [ResultSeen], _set_aside: &BTreeSet<Id>) -> Option<&'a ResultSeen> {
    todo!("pure module A: the state as a read")
}

/// The state of one task. `settled`: an ask's settlement exists. A cancel wins over an assign or an accept that
/// did not see it; it does not undo a result that landed before it.
pub fn state_of(_role: Role, _standing: &Standing, _results: &[ResultSeen], _reports: &[ReportSeen], _set_aside: &BTreeSet<Id>, _settled: bool) -> TaskState {
    todo!("pure module A: the state as a read")
}

/// Ready: everything the task waits on has a result. `None` is a dependency the reader cannot see, which counts as
/// not done.
pub fn ready(_waits_on: &[Option<TaskState>]) -> bool {
    todo!("pure module A: the state as a read")
}
