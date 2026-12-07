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

impl TaskState {
    /// True for a state no move leaves but a redo: done, failed, cancelled, settled, withdrawn. A fork is no end:
    /// its owner resolves it, or cancels the task.
    pub fn is_end(self) -> bool {
        matches!(self, TaskState::Done | TaskState::Failed | TaskState::Cancelled | TaskState::Settled | TaskState::Withdrawn)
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

/// The tries that are closed: each one a result names, and each one a give-back or a refusal that gives back names.
pub fn closed_tries(results: &[ResultSeen], reports: &[ReportSeen]) -> BTreeSet<Id> {
    results.iter().filter_map(|result| result.attempt).chain(given_back_tries(reports)).collect()
}

/// The tries a give-back or a refusal that gives back closed: a take all of whose tries were given back is spent.
pub fn given_back_tries(reports: &[ReportSeen]) -> BTreeSet<Id> {
    reports.iter().filter(|report| matches!(report.kind, ReportKind::GivenBack | ReportKind::Refused)).filter_map(|report| report.attempt).collect()
}

/// Of the results of one task, the one that closes it: "done" from a try whose Accepted counts, written by that
/// try's holder; or a result the owner wrote with no try (a close as failed, a watcher's result); never one a later
/// Assigned set aside (`set_aside`). A try that FAILED leaves the promise standing, so its result closes nothing.
/// Of several the newest stands, by an order over the rows themselves; another result is kept and changes nothing.
pub fn closing_result<'a>(standing: &Standing, results: &'a [ResultSeen], set_aside: &BTreeSet<Id>) -> Option<&'a ResultSeen> {
    let closes = |result: &&ResultSeen| match result.attempt {
        Some(attempt) => result.outcome == Outcome::Done && standing.tries.iter().any(|holder| holder.attempt == attempt && holder.by == result.by),
        None => Some(result.by) == standing.owner || standing.closed_by_steering.contains(&(result.id, result.by)),
    };
    results.iter().filter(|result| !set_aside.contains(&result.id)).filter(closes).max_by_key(|result| (result.at, result.id))
}

/// The state of one task. `settled`: an ask's settlement exists. A cancel wins over an assign or an accept that
/// did not see it, and over a fork; it does not undo a result that landed before it.
pub fn state_of(role: Role, standing: &Standing, results: &[ResultSeen], reports: &[ReportSeen], set_aside: &BTreeSet<Id>, settled: bool) -> TaskState {
    if role == Role::Ask {
        // An ask settles once; a withdrawal after the settlement changes nothing.
        return if settled { TaskState::Settled } else if standing.cancelled { TaskState::Withdrawn } else { TaskState::Asked };
    }
    let ended = |result: &ResultSeen| if result.outcome == Outcome::Done { TaskState::Done } else { TaskState::Failed };
    let result = closing_result(standing, results, set_aside);
    // The cancel is tested BEFORE the fork: a fork its owner cancelled reads as cancelled (or as the result that
    // landed before the cancel), so that no read offers an assign on it and the cancel is not made again.
    if standing.cancelled {
        return result.filter(|result| standing.cancelled_at.is_none_or(|cancelled| result.at <= cancelled)).map_or(TaskState::Cancelled, ended);
    }
    if standing.fork.is_some() {
        return TaskState::Forked;
    }
    if let Some(result) = result {
        return ended(result);
    }
    match standing.holder {
        // Blocked: the newest word of the open try's holder on its progress is a block.
        Some(holder) => {
            let newest = reports.iter().filter(|report| report.attempt == Some(holder.attempt) && matches!(report.kind, ReportKind::Progress | ReportKind::Blocked)).max_by_key(|report| (report.at, report.id));
            if newest.is_some_and(|report| report.kind == ReportKind::Blocked) { TaskState::Blocked } else { TaskState::Taken }
        }
        None if standing.assignee.is_some() => TaskState::Assigned,
        None => TaskState::Open,
    }
}

/// Ready: everything the task waits on has a result (a task done, an ask settled). `None` is a dependency the
/// reader cannot see, which counts as not done. A task that waits on nothing is ready.
pub fn ready(waits_on: &[Option<TaskState>]) -> bool {
    waits_on.iter().all(|state| matches!(state, Some(TaskState::Done | TaskState::Settled)))
}
