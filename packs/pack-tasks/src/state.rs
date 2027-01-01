//! A task's state follows from its facts, reports and results. It has no separate stored row.

use crate::facts::Standing;
use crate::tree::Role;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
pub use forms_tasks::{Outcome, TaskState};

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
    /// The holder's result, handed in on a task with a reviewer (`on`: who it was put to): it waits for them and is no
    /// result of the task until it is accepted. (Added at the end of the form.)
    InReview,
    /// The review of the waiting result was handed on, to the one in `on`. (Added at the end of the form.)
    ReviewHandedOn,
    /// The pack's own line beside a report that put a result to its reviewer, on a task that names a time: the job that
    /// accepts the result then is armed about this row. (Added at the end of the form.)
    ReviewTimed,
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
    results.iter().filter_map(|result| result.attempt)
        .chain(reports.iter().filter_map(ReportSeen::released))
        .collect()
}

/// The tries a give-back or a refusal that gives back closed: a take all of whose tries were given back is spent.
pub fn given_back_tries(reports: &[ReportSeen]) -> BTreeSet<Id> {
    reports.iter().filter_map(ReportSeen::released).collect()
}

impl ReportSeen {
    pub(crate) fn released(&self) -> Option<Id> {
        self.attempt.filter(|_| matches!(self.kind, ReportKind::GivenBack | ReportKind::Refused))
    }
}

/// Of the results of one task, the one that closes it: "done" from a try whose Accepted counts, written by that
/// try's holder; or a result the owner wrote with no try (a close as failed, a watcher's result); never one a later
/// Assigned set aside (`set_aside`). A try that FAILED leaves the promise standing, so its result closes nothing.
/// The newest eligible result stands. A task's first cancellation cuts off later results. An ask's
/// closing answer is written with its settlement, which stands even if an earlier withdrawal arrives.
pub fn closing_result<'a>(standing: &Standing, results: &'a [ResultSeen], set_aside: &BTreeSet<Id>) -> Option<&'a ResultSeen> {
    closing_among(standing, results.iter(), set_aside)
}

pub(crate) fn closing_among<'a>(
    standing: &Standing,
    results: impl Iterator<Item = &'a ResultSeen>,
    set_aside: &BTreeSet<Id>,
) -> Option<&'a ResultSeen> {
    let closes = |result: &&ResultSeen| match result.attempt {
        Some(attempt) => result.outcome == Outcome::Done && standing.tries.iter().any(|holder| holder.attempt == attempt && holder.by == result.by),
        None => Some(result.by) == standing.owner || standing.closed_by_steering.contains(&(result.id, result.by)),
    };
    results
        .filter(|result| standing.is_ask || standing.cancelled_at.is_none_or(|at| result.at <= at))
        .filter(|result| !set_aside.contains(&result.id))
        .filter(closes)
        .max_by_key(|result| (result.at, result.id))
}

/// The state of one task. `settled`: an ask's settlement exists. A cancel wins over an assign or an accept that
/// did not see it, and over a fork; it does not undo a result that landed before it.
pub fn state_of(role: Role, standing: &Standing, results: &[ResultSeen], reports: &[ReportSeen], set_aside: &BTreeSet<Id>, settled: bool) -> TaskState {
    let closing = closing_result(standing, results, set_aside);
    state_with(role, standing, closing, reports.iter(), settled)
}

pub(crate) fn state_with<'a>(
    role: Role,
    standing: &Standing,
    result: Option<&ResultSeen>,
    reports: impl Iterator<Item = &'a ReportSeen>,
    settled: bool,
) -> TaskState {
    if role == Role::Ask {
        // An ask settles once; a withdrawal cannot undo its settlement.
        return if settled { TaskState::Settled } else if standing.cancelled { TaskState::Withdrawn } else { TaskState::Asked };
    }
    let ended = |result: &ResultSeen| if result.outcome == Outcome::Done { TaskState::Done } else { TaskState::Failed };
    // The cancel is tested BEFORE the fork: a fork its owner cancelled reads as cancelled (or as the result that
    // landed before the cancel), so that no read offers an assign on it and the cancel is not made again.
    if standing.cancelled {
        return result.map_or(TaskState::Cancelled, ended);
    }
    if standing.fork.is_some() {
        return TaskState::Forked;
    }
    if let Some(result) = result {
        return ended(result);
    }
    let Some(holder) = standing.holder else {
        return if standing.assignee.is_some() { TaskState::Assigned } else { TaskState::Open };
    };
    let mut newest: Option<&ReportSeen> = None;
    for report in reports.filter(|r| r.attempt == Some(holder.attempt)) {
        if report.kind == ReportKind::InReview {
            return TaskState::Blocked;
        }
        if matches!(report.kind, ReportKind::Progress | ReportKind::Blocked)
            && newest.is_none_or(|last| (report.at, report.id) >= (last.at, last.id))
        {
            newest = Some(report);
        }
    }
    if newest.is_some_and(|report| report.kind == ReportKind::Blocked) {
        TaskState::Blocked
    } else {
        TaskState::Taken
    }
}

/// Ready: everything the task waits on has a result (a task done, an ask settled). `None` is a dependency the
/// reader cannot see, which counts as not done. A task that waits on nothing is ready.
pub fn ready(waits_on: &[Option<TaskState>]) -> bool {
    waits_on.iter().copied().all(satisfied)
}

pub(crate) fn satisfied(state: Option<TaskState>) -> bool {
    matches!(state, Some(TaskState::Done | TaskState::Settled))
}

#[cfg(test)]
mod tests {
    use super::{Moment, TaskState};
    use crate::forms::{
        AskArgs, AskOption, AskSpec, Asked, CreateArgs, Created, Decide, DefaultBranch, NoteArgs,
        QuestionAnswer, QuestionsArgs, QuestionsSeen, Settled, SteerArgs, TaskRef, TaskSeen,
    };
    use crate::{body, declaration, verbs};
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::store::{Change, Stamp};
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id, stamp};
    use proofs_host::{Build, Vault, log_place};

    #[test]
    fn settled_ask_keeps_closing_answer_when_earlier_withdrawal_meets_it() {
        let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
        vault.install(&declaration());
        let place = log_place();
        let owner = Holder::person(vault.owner_person());
        let steering = Holder::person(id("steering"));
        let spec = AskSpec {
            what: "Which route?".into(),
            options: ["east", "west"]
                .map(|id| AskOption { id: id.into(), then: format!("go {id}") })
                .into(),
            rec: None,
            who: vec![steering.id],
            need: 0,
            decide: Some(Decide::First),
            until: None,
            default: DefaultBranch::Hold,
            consult: false,
            about: None,
        };
        let Asked { ask, .. } = vault.owner(verbs::ASK, &AskArgs { task: None, spec }, place);
        let Created { task, .. } = vault.owner(verbs::CREATE, &CreateArgs::line("go"), place);
        let text = "take the ferry";
        let answer = SteerArgs::Answer { ask, text: text.into() };
        let close = SteerArgs::Close { task, reason: text.into() };

        // Both writers read the same open rows. Deliver the earlier cancellations last.
        let rows = Rows(vault.stored_rows().into_iter().collect());
        {
            let (_store, mut writer) = vault.machine.closed_store_with_writer();
            let body = body();
            let cx = call_of_a_person(place, 7, Default::default());
            let mut peer = BodyAlone::new(&body, cx, rows, []);
            for (label, actor, at, verb, args) in [
                ("answer", steering, 7, verbs::STEER, encode(&answer)),
                ("close", steering, 7, verbs::STEER, encode(&close)),
                ("withdraw", owner, 5, verbs::ASK_WITHDRAW, encode(&TaskRef { task: ask })),
                ("cancel", owner, 5, verbs::CANCEL, encode(&NoteArgs::new(task, ""))),
            ] {
                let stamp = Stamp { who: actor.id, when: Moment(at), ..stamp(label) };
                peer.cx.actor = actor;
                peer.cx.for_whom = actor;
                peer.cx.at = stamp.when;
                peer.cx.act = stamp.basis;
                let batch = peer.call(&verb, args).unwrap().batch;
                writer.apply(Change::from_batch(batch, &stamp)).unwrap();
            }
        }
        vault.reopen();
        let got: TaskSeen = vault.owner(verbs::GET, &TaskRef { task: ask }, place);
        assert_eq!(got.state, TaskState::Settled);
        assert_eq!(got.ask.unwrap().settlement, Some(Settled::InWords));
        assert_eq!(got.result.unwrap().text, text);
        let all = QuestionsArgs { asker: None, open_only: false };
        let listed: QuestionsSeen = vault.owner(verbs::QUESTIONS, &all, place);
        let question = listed.questions.iter().find(|q| q.ask == ask).unwrap();
        assert_eq!(question.state, TaskState::Settled);
        let expected = QuestionAnswer { text: text.into(), by: steering.id, at: Moment(7) };
        assert_eq!(question.answer.as_ref(), Some(&expected));

        let got: TaskSeen = vault.owner(verbs::GET, &TaskRef { task }, place);
        assert_eq!(got.state, TaskState::Cancelled);
        assert!(got.result.is_none());
    }
}
