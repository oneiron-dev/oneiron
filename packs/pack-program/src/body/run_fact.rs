//! One observation per receipt phase. All fragments refer to the same source:
//! the RECEIPT_ROW named by ReceiptRow.receipt (the original send, even on a
//! late outcome). Nothing here identifies the Gate receipt or proves a task.

use super::{
    CoreCalls, Id, ProgramBody, ReceiptRow, Required, RunArgs, RunRow, State, lines_of, out, passed,
};
use crate::forms::Tree;
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::run_evidence::{AttemptRef, FinishFact, ProducerFact, StartFact};

const LOCATOR: Purpose = Purpose::new("program.run.receipt");
const OPERATION: Purpose = Purpose::new("program.run.operation");
const REQUEST: Purpose = Purpose::new("program.run.request");
const REQUIREMENT: Purpose = Purpose::new("program.run.requirement");
const ACTION: Purpose = Purpose::new("program.run.action");
const RESULT: Purpose = Purpose::new("program.run.result");
const FAILURE: Purpose = Purpose::new("program.run.failure");

/// For Program observations `attempt` is the source locator and `generation`
/// tags the fragment, not a Run lease. `plan` (Start) and `result` (Finish)
/// carry its digest. Program supplies neither core work nor spend.
#[repr(u64)]
pub(super) enum Part {
    Request = 1,
    Requirement = 2,
    Action = 3,
    Result = 4,
    Cut = 5,
    NotStarted = 6,
    Ordinary = 7,
    CandidatePassed = 8,
    CandidateFailed = 9,
}

struct Source {
    locator: Id,
    task: Option<Id>,
}

impl Source {
    fn of(receipt: &ReceiptRow) -> Self {
        Self {
            locator: Id::of(LOCATOR, &[receipt.receipt.as_bytes()]),
            task: ProgramBody::task_named(&receipt.run.asked.work),
        }
    }

    fn fragment(&self, part: Part) -> AttemptRef {
        AttemptRef {
            attempt: self.locator,
            work: None,
            generation: part as u64,
        }
    }
}

/// The actual process inputs from the intent, before any check normalization.
fn operation(asked: &RunArgs) -> Id {
    Id::of_secret(
        OPERATION,
        &[
            asked.worktree.as_bytes(),
            asked.command.as_bytes(),
            &out(&asked.env),
        ],
    )
}

pub(super) fn start(core: &dyn CoreCalls, receipt: &ReceiptRow) {
    let source = Source::of(receipt);
    let note = |part, digest| {
        core.note_run_fact(ProducerFact::Start(StartFact {
            attempt: source.fragment(part),
            task: source.task,
            plan: Some(digest),
        }));
    };
    let asked = &receipt.run.asked;
    note(
        Part::Request,
        Id::of_secret(
            REQUEST,
            &[&operation(asked).to_stored(), asked.expect.as_bytes()],
        ),
    );

    // Required::is_run_of accepts the command alone and every suffix of
    // the normalized lines. Extend the shorter digest to keep this linear.
    let Some(command) = Required::command(&asked.command) else {
        return;
    };
    let mut check = Id::of_secret(REQUIREMENT, &[command.as_bytes()]);
    note(Part::Requirement, check);
    for line in lines_of(&asked.expect).into_iter().rev() {
        check = Id::of_secret(REQUIREMENT, &[&check.to_stored(), line.as_bytes()]);
        note(Part::Requirement, check);
    }
}

/// Only the clean tree reported for this run captures what the command ran on.
fn action(asked: &RunArgs, tree: Option<&Tree>) -> Option<Id> {
    let tree = tree.filter(|t| !t.changed && !t.commit.trim().is_empty())?;
    Some(Id::of(
        ACTION,
        &[&operation(asked).to_stored(), tree.commit.as_bytes()],
    ))
}

/// `receipt` is the matched intent; `run` and `tree` are its replacement values.
/// Only a join to the requirement pinned at Start can turn a candidate verdict
/// into a check. Neither a cut nor a refusal has a terminal process result.
pub(super) fn finish(
    core: &dyn CoreCalls,
    receipt: &ReceiptRow,
    run: &RunRow,
    tree: Option<&Tree>,
) {
    if receipt.run.state != State::Running {
        return;
    }
    let source = Source::of(receipt);
    let note = |part, result| {
        core.note_run_fact(ProducerFact::Finish(FinishFact {
            attempt: source.fragment(part),
            task: source.task,
            result,
            spent: None,
        }));
    };
    if run.state != State::Ended {
        return note(Part::Cut, None);
    }
    if run.not_started.is_some() {
        return note(Part::NotStarted, None);
    }

    note(Part::Action, action(&run.asked, tree));
    let result = Id::of_secret(
        RESULT,
        &[&out(&(run.exit, &run.last_lines, &run.last_error_lines))],
    );
    note(Part::Result, Some(result));
    if source.task.is_none() || Required::command(&run.asked.command).is_none() {
        note(Part::Ordinary, None);
    } else if passed(run) {
        note(Part::CandidatePassed, None);
    } else {
        note(
            Part::CandidateFailed,
            Some(Id::of(FAILURE, &[&result.to_stored()])),
        );
    }
}
