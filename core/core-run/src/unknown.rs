//! A new try of the same work after an unknown outcome (gate-g7-1, gate-g7-2, gate-g7-16).
//!
//! Step 3 1.14 reads, row by row: a try whose lease is over is closed as lapsed when its kind
//! "may be taken again" and marked unconfirmed when it may not (RN-9); "unconfirmed | a late
//! receipt; or a check | ... or the core asks the far side (GA-5) | the receipt | closed";
//! "unconfirmed | write off | an Owner"; "closed as failed; or written off | next try | ... always
//! after a write-off: the one who started the work, or a holder of the power over it, asks
//! again"; RN-4 "An unconfirmed try blocks the next try until a receipt or an Owner's write-off";
//! RN-5 "Only a kind of work declared 'may be taken again' gets a next try without a person". And
//! of a verb: "its effect outside the vault is idempotent, or it is not. The Gate reads it before
//! anything is sent a second time." So a next try after an unknown outcome rests on one of three
//! things, which [`AfterUnknown`] carries as data, and [`next_try_after_unknown`] is its one move.
//!
//! **An effect sent again under the same act's id is a NEW try**, by RN-1 ("A try starts at most
//! once") and the row "claimed | start | ... | "started" in its journal, before the work exists":
//! a send again is work again, and only a "started" entry of its own tells, after a crash in the
//! middle of it, that the second send may have left (RN-9). What stays the same is the act: the
//! new try's record names the act the work started under, which it "uses again and never swaps"
//! (RN-10; R7), and that id is what the far side recognises.

use crate::rows::{
    ClosedAs, EndHow, Executor, Holder, TryRef, WorkOutcome, WorkRow, governing, load_root, load_try, load_work, state_of,
    try_draft, work_draft,
};
use crate::tries::{after_close, close_try, holder_moves, lapse, later, new_try, put_new_try, release};
use crate::{EXECUTOR_LIFE, ExecutorMove, ExecutorState, Here, TRY_LIFE, TryId, TryMove, TryState, WorkId, words};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_rows::store::{Batch, View};
use serde::{Deserialize, Serialize};

/// What a next try after an unknown outcome rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AfterUnknown {
    /// The work's kind is declared "may be taken again": no person (RN-5). Everything it does
    /// outside goes through the Gate act by act, so each effect is guarded there.
    MayBeTakenAgain,
    /// The effect is declared idempotent (the verb's declaration, which the Gate read, GA-5): it
    /// is sent again under the same act's id, `act`, by a new try. No person.
    Idempotent { act: Id },
    /// Neither: an Owner answered the ask the Gate opened about the unknown send (GA-5: "the owner
    /// is asked once"); `ask` is the id of that settled ask, `owner` the Owner who answered. The
    /// Gate judged that the ask settled with a go and that `owner` holds the power over the work.
    PersonAnswered { ask: Id, owner: Id },
}

/// The holder says that its running try's effect outside has an unknown outcome (the port said
/// so). The try ends as RN-9 says for its kind: closed as lapsed with its next try ready when its
/// kind may be taken again (none for scheduled work: the Schedule's back-off fires it), else
/// unconfirmed, which blocks the next try (RN-4). Never "failed": unknown is never read as stopped.
/// Gives the next try, if one was made.
// CHOICE[T7]: step 3 marks a try unconfirmed only when its lease is over; a live holder that knows its outcome is unknown says so at once (gate-g7-16), by the same rows of the table.
pub fn outcome_unknown(view: &dyn View, here: &Here, at: TryRef, holder: &Holder) -> Result<(Option<TryId>, Batch), Refusal> {
    let loaded = crate::rows::Loaded::read(view, at.try_id)?;
    holder_moves(&loaded, at, holder, here)?;
    if !matches!(loaded.tr.value.state, TryState::Running | TryState::Stopping) {
        return Err(Refusal::new(words::NOT_RUNNING, "only a try that runs has an effect whose outcome can be unknown"));
    }
    lapse(view, &loaded, here)
}

/// The executor the next try runs under: the one that stands, or, when its own lease ran out and
/// nobody took the work, this machine again under the next fence number (the first table's row
/// "take again": "Every effect the old try may have been making is checked first (GA-5)", which is
/// what brought the caller here). Writes the row's executor.
pub(crate) fn executor_for_next(
    row: &mut WorkRow,
    root: Option<&WorkRow>,
    here: &Here,
    lease_ms: u64,
) -> Result<Executor, Refusal> {
    let old = governing(row, root)
        .filter(|e| e.machine == here.machine)
        .ok_or_else(|| Refusal::new(words::NOT_THE_EXECUTOR, "only the executor's machine makes tries of the work"))?;
    match state_of(Some(old), here.now) {
        ExecutorState::Held => Ok(old),
        state => {
            if row.root.is_some() {
                return Err(Refusal::new(words::LEASE_OVER, "the root's executor lease ran out; its root is taken again first"));
            }
            EXECUTOR_LIFE.go(state, ExecutorMove::TakeAgain, ExecutorState::Held)?;
            let executor = Executor { fence: old.fence + 1, lease_end: later(here.now, lease_ms), ..old };
            row.executor = Some(executor);
            Ok(executor)
        }
    }
}

/// A travelling work row can have advanced past this machine's private try
/// even when its executor is unchanged. Only the current act and try can
/// supply evidence for recovery or a retry.
pub(crate) fn matching_try(work: &WorkRow, tr: &crate::TryRow) -> Result<(), Refusal> {
    if tr.work != work.work || tr.record.act != work.started_under.act {
        return Err(Refusal::new(
            words::NOT_THE_SAME_ACT,
            "the try belongs to another act",
        ));
    }
    if work.open_try != Some(tr.id) || work.latest.as_ref() != Some(&tr.status()) {
        return Err(Refusal::new(
            words::FENCE_STOOD_DOWN,
            "the work moved past this try",
        ));
    }
    Ok(())
}

/// The next try of `work` after an unknown outcome, on `basis`, in ONE batch: the try n that is
/// unconfirmed is closed as its basis says, then try n+1 is ready, naming the try it goes on from
/// and the basis. A try n that is already closed (or written off) is left as it is.
///
/// - [`AfterUnknown::MayBeTakenAgain`]: only for a kind so declared (RN-5); an unconfirmed try n
///   is closed as lapsed (RN-9's end for its kind). Scheduled work is refused: the Schedule's
///   back-off fires its next try (schedule-10).
/// - [`AfterUnknown::Idempotent`]: `act` must be the act the work started under. An unconfirmed try
///   n is closed by "a check" whose finding is that the outcome is unknown
///   (`EndHow::Failed { cause: run.outcome_unknown }`); the work keeps no outcome.
/// - [`AfterUnknown::PersonAnswered`]: an unconfirmed try n is written off by that Owner (RN-4),
///   and the next try is that person's ask ("Nothing is started again unless somebody asks
///   again"); an outcome the work had is cleared, as `next_try` does for a person.
///
/// Never after a cancel (RN-14), never after "done".
pub fn next_try_after_unknown(
    view: &dyn View,
    here: &Here,
    work: WorkId,
    basis: AfterUnknown,
    lease_ms: u64,
) -> Result<(TryId, Batch), Refusal> {
    let stored = load_work(view, work)?;
    let root = load_root(view, &stored.value)?;
    let mut row = stored.value.clone();
    if row.is_cancelled() {
        return Err(Refusal::new(words::CANCELLED, "a cancel is never followed by a next try (RN-14)"));
    }
    if row.outcome == Some(WorkOutcome::Done) {
        return Err(Refusal::new(words::HAS_OUTCOME, "the work is done"));
    }
    match basis {
        AfterUnknown::MayBeTakenAgain => {
            if !row.kind.may_be_taken_again {
                return Err(Refusal::new(words::NEEDS_A_PERSON, "this kind of work is not declared \"may be taken again\" (RN-5)"));
            }
            if row.kind.by_the_schedule() {
                return Err(Refusal::new(words::RETRIED_BY_THE_SCHEDULE, "the Schedule's back-off fires the next try"));
            }
        }
        AfterUnknown::Idempotent { act } => {
            if act != row.started_under.act {
                return Err(Refusal::new(words::NOT_THE_SAME_ACT, "an idempotent effect is sent again only under the act's own id"));
            }
        }
        AfterUnknown::PersonAnswered { .. } => {}
    }
    let latest = row.latest.clone().ok_or_else(|| Refusal::new(words::NO_SUCH_TRY, "the work has no try"))?;
    let mut batch = stored.expect_unchanged(Batch::new());
    if let Some(root) = &root {
        batch = root.expect_unchanged(batch);
    }
    let mut from = latest.state;
    if let Some(open) = row.open_try {
        let found = load_try(view, open)?;
        let mut tr = found.value.clone();
        if tr.state != TryState::Unconfirmed {
            return Err(Refusal::new(words::OPEN_TRY, "try n+1 is made only after try n is closed (RN-2)"));
        }
        if tr.cancelled {
            return Err(Refusal::new(words::CANCELLED, "a cancel reached the unconfirmed try: no try follows it (RN-14)"));
        }
        if tr.machine != here.machine {
            return Err(Refusal::new(words::NOT_THE_EXECUTOR, "the unconfirmed try is another machine's"));
        }
        matching_try(&row, &tr)?;
        crate::executor::fence_stands(&row, root.as_ref().map(|r| &r.value), &tr, here.machine)?;
        batch = found.expect_unchanged(batch);
        batch = match basis {
            AfterUnknown::MayBeTakenAgain => {
                // CHOICE[T7]: an unconfirmed try of a kind that may be taken again ends as RN-9 says for that kind.
                TRY_LIFE.go(tr.state, TryMove::Reclaim, TryState::Closed)?;
                close_try(view, &mut tr, ClosedAs::Lapsed, batch)?
            }
            AfterUnknown::Idempotent { .. } => {
                // TRIAL[run-14]: the check that could not tell closes try n without a receipt and the core makes try n+1 of a kind not declared "may be taken again": RN-4 and RN-5 bent for an effect declared idempotent.
                TRY_LIFE.go(tr.state, TryMove::LateReceipt, TryState::Closed)?;
                close_try(view, &mut tr, ClosedAs::Ended(EndHow::Failed { cause: words::OUTCOME_UNKNOWN }), batch)?
            }
            AfterUnknown::PersonAnswered { owner, .. } => {
                // TRIAL[run-15]: the Owner's answer to the ask is the write-off and the ask again, in one batch; Run keeps the ask's id and cannot check it.
                TRY_LIFE.go(tr.state, TryMove::WriteOff, TryState::WrittenOff)?;
                let batch = release(view, &mut tr, batch)?;
                tr.state = TryState::WrittenOff;
                tr.written_off_by = Some(owner);
                batch
            }
        };
        after_close(&mut row, &tr);
        batch = batch.put(try_draft(found.place(), &tr)?);
        from = tr.state;
    } else if matches!(basis, AfterUnknown::MayBeTakenAgain | AfterUnknown::Idempotent { .. }) {
        // A try n closed already: only its unknown outcome (or a lapse) is a ground without a person.
        let ground = match &latest.closed_as {
            Some(ClosedAs::Lapsed) => true,
            Some(ClosedAs::Ended(EndHow::Failed { cause })) => *cause == words::OUTCOME_UNKNOWN,
            _ => false,
        };
        if !ground || latest.state == TryState::WrittenOff || row.outcome.is_some() {
            return Err(Refusal::new(words::NEEDS_A_PERSON, "the last try's outcome is not an unknown one: a person asks again"));
        }
    }
    if let AfterUnknown::PersonAnswered { .. } = basis {
        row.outcome = None;
    }
    let executor = executor_for_next(&mut row, root.as_ref().map(|r| &r.value), here, lease_ms)?;
    TRY_LIFE.go(from, TryMove::NextTry, TryState::Ready)?;
    let mut next = new_try(&mut row, executor, here, Some(latest.id));
    next.again = Some(basis);
    let batch = put_new_try(batch, stored.place(), &next)?.put(work_draft(stored.place(), &row)?);
    Ok((next.id, batch))
}
