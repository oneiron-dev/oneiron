//! Before journal entry zero no work ran. After it, only work declared safe to
//! repeat can be reclaimed without a receipt or an Owner's write-off (RN-4, RN-9).
//! The Schedule owns retries of scheduled work, including after a crash.

use crate::record::journal_says_started;
use crate::rows::{ClosedAs, Executor, Loaded, WorkKind, WorkRow, try_draft, work_draft};
use crate::tries::{after_close, close_try, lapse, new_try, of_an_earlier_boot, put_new_try};
use crate::unknown::executor_for_next;
use crate::executor::fence_stands;
use crate::{Here, TRY_LIFE, TryId, TryMove, TryState, words};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_rows::store::{Batch, View};

/// A worker's claim lapses at lease expiry or on the next boot. Without a start
/// entry even a non-repeatable operation is safe to claim again (`CHOICE[T7]`).
/// A person's claim has no lease.
pub fn reclaim_unstarted(view: &dyn View, here: &Here, try_id: TryId, boot: Id) -> Result<(Option<TryId>, Batch), Refusal> {
    reclaim_claim(view, here, Loaded::read(view, try_id)?, boot)
}

fn reclaim_claim(
    view: &dyn View,
    here: &Here,
    loaded: Loaded,
    boot: Id,
) -> Result<(Option<TryId>, Batch), Refusal> {
    let tr = &loaded.tr.value;
    let root = loaded.root.as_ref().map(|r| &r.value);
    let executor = fence_stands(&loaded.work.value, root, tr, here.machine)?;
    if tr.state != TryState::Claimed {
        return Err(Refusal::new(words::NOT_CLAIMED, format!("only a claimed try lapses before its start; it is {:?}", tr.state)));
    }
    if tr.started || journal_says_started(view, tr.id) {
        return Err(Refusal::new(words::HAS_STARTED, "the journal holds \"started\": the try may have acted (RN-9)"));
    }
    let lapsed = tr.holder.is_some_and(|holder| {
        !holder.person && (holder.boot != boot || tr.lease_end.is_some_and(|end| end <= here.now))
    });
    if !lapsed {
        return Err(Refusal::new(words::LEASE_LIVE, "the claim's lease has not run out and its holder's process still runs"));
    }
    reclaim(view, here, loaded, |_, _| Ok(executor))
}

/// The current declaration decides whether a started but unconfirmed try may
/// run again (RN-9, `CHOICE[T7]`). Cancellation still blocks its successor (RN-14).
pub fn take_again_unconfirmed(
    view: &dyn View,
    here: &Here,
    try_id: TryId,
    kind: &WorkKind,
    lease_ms: u64,
) -> Result<(Option<TryId>, Batch), Refusal> {
    let mut loaded = Loaded::read(view, try_id)?;
    let tr = &loaded.tr.value;
    let work = &mut loaded.work.value;
    let root = loaded.root.as_ref().map(|r| &r.value);
    fence_stands(work, root, tr, here.machine)?;
    if tr.state != TryState::Unconfirmed {
        return Err(Refusal::new(words::NOT_UNCONFIRMED, format!("the try is {:?}, not unconfirmed", tr.state)));
    }
    if kind.name != work.kind.name {
        return Err(Refusal::new(words::ANOTHER_KIND, format!("the declaration is of {}, the work is of {}", kind.name, work.kind.name)));
    }
    if !kind.may_be_taken_again {
        return Err(Refusal::new(words::NEEDS_A_PERSON, "the kind is not declared \"may be taken again\": a receipt or an Owner's write-off (RN-4)"));
    }
    if tr.cancelled || work.is_cancelled() {
        return Err(Refusal::new(words::CANCELLED, "a cancel reached the try: no try follows it (RN-14)"));
    }
    work.kind = kind.clone();
    reclaim(view, here, loaded, |work, root| executor_for_next(work, root, here, lease_ms))
}

/// Resolve the executor only if this commit actually creates a successor.
/// A scheduled retry has to wait for the Schedule's next firing.
fn reclaim(
    view: &dyn View,
    here: &Here,
    mut loaded: Loaded,
    executor: impl FnOnce(&mut WorkRow, Option<&WorkRow>) -> Result<Executor, Refusal>,
) -> Result<(Option<TryId>, Batch), Refusal> {
    let batch = loaded.expect_unchanged(Batch::new());
    let tr = &mut loaded.tr.value;
    let work = &mut loaded.work.value;
    TRY_LIFE.go(tr.state, TryMove::Reclaim, TryState::Closed)?;
    let mut batch = close_try(view, tr, ClosedAs::Lapsed, batch)?;
    after_close(work, tr);
    let previous = tr.id;
    batch = batch.put(try_draft(loaded.tr.place(), &loaded.tr.value)?);
    let next = if work.outcome.is_none() && !work.kind.by_the_schedule() {
        let executor = executor(work, loaded.root.as_ref().map(|r| &r.value))?;
        TRY_LIFE.go(TryState::Closed, TryMove::NextTry, TryState::Ready)?;
        let made = new_try(work, executor, here, Some(previous));
        batch = put_new_try(batch, loaded.tr.place(), &made)?;
        Some(made.id)
    } else {
        None
    };
    Ok((next, batch.put(work_draft(loaded.work.place(), &loaded.work.value)?)))
}

/// After a restart, by the table: as [`after_restart`](crate::after_restart) (every try of this
/// machine that a worker of an earlier boot held), but a claim whose journal holds no "started"
/// goes back to ready through [`reclaim_unstarted`] instead of lapsing with no next try (run-2).
/// A try that started and has no end is handled as `after_restart` handles it (RN-9).
pub fn recover_after_restart(view: &dyn View, here: &Here, boot: Id) -> Vec<(TryId, Result<(Option<TryId>, Batch), Refusal>)> {
    of_an_earlier_boot(view, here, boot)
        .map(|tr| {
            let answer = Loaded::read(view, tr.id).and_then(|loaded| {
                crate::unknown::matching_try(&loaded.work.value, &tr)?;
                if tr.state == TryState::Claimed && !tr.started && !journal_says_started(view, tr.id) {
                    reclaim_claim(view, here, loaded, boot)
                } else {
                    lapse(view, &loaded, here)
                }
            });
            (tr.id, answer)
        })
        .collect()
}
