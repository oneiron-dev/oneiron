//! The two crash cases gate-g7-tick found, by step 3's tables (`NOTES.md`, second pass, item 7).
//!
//! 1. A crash after the claim and before the start: the try is claimed, its journal holds no
//!    "started". Nothing ran (RN-1: "started" is written before the work exists). The move the
//!    table supports is the row "reclaim" ("this try is closed as 'lapsed': it may write nothing
//!    more. The next try is ready"): [`reclaim_unstarted`]. For scheduled work the next try is the
//!    Schedule's next firing (SC-9: "also a start that was cut short" backs off), which
//!    [`answer_for_started`](crate::answer_for_started) asks for and `claim_due` then allows.
//! 2. A crash after the start: the try started and has no end. RN-9: "closed as lapsed when its
//!    kind may be taken again, unconfirmed when it may not". The move the table supports for rows
//!    that stand unconfirmed while the kind in force may be taken again (its declaration changed,
//!    or the row's copy of it is old) is [`take_again_unconfirmed`]: closed as lapsed, the next try
//!    without a person.

use crate::record::journal_says_started;
use crate::rows::{ClosedAs, Loaded, TryRow, WorkKind, try_draft, work_draft};
use crate::tries::{after_close, close_try, lapse, new_try, put_new_try};
use crate::unknown::executor_for_next;
use crate::executor::fence_stands;
use crate::{Here, TABLE_TRY, TRY_LIFE, TryId, TryMove, TryState, words};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_rows::store::{Batch, View};

/// A claim that lapsed before its start: the claimed try of this machine whose claim's lease is
/// over by this machine's clock, or whose holder is a worker of an earlier boot than `boot`, and
/// whose journal holds no "started". It is closed as lapsed, and its work goes back to ready: the
/// next try is made at once, of any kind, unless the work is scheduled (the Schedule fires it), was
/// cancelled or has an outcome. A person's claim has no lease and never lapses. Gives the next try.
// TRIAL[run-20]: the table reclaims only a kind that may be taken again and marks any other unconfirmed; a claim with no "started" entry did nothing, so every kind goes back to ready, as the row "give back" does.
pub fn reclaim_unstarted(view: &dyn View, here: &Here, try_id: TryId, boot: Id) -> Result<(Option<TryId>, Batch), Refusal> {
    let loaded = Loaded::read(view, try_id)?;
    let executor = fence_stands(&loaded.work.value, loaded.root.as_ref().map(|r| &r.value), &loaded.tr.value, here.machine)?;
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    if tr.state != TryState::Claimed {
        return Err(Refusal::new(words::NOT_CLAIMED, format!("only a claimed try lapses before its start; it is {:?}", tr.state)));
    }
    if tr.started || journal_says_started(view, tr.id) {
        return Err(Refusal::new(words::HAS_STARTED, "the journal holds \"started\": the try may have acted (RN-9)"));
    }
    let lapsed = match tr.holder {
        Some(holder) if holder.person => false,
        Some(holder) => holder.boot != boot || tr.lease_end.is_some_and(|end| end <= here.now),
        None => false,
    };
    if !lapsed {
        return Err(Refusal::new(words::LEASE_LIVE, "the claim's lease has not run out and its holder's process still runs"));
    }
    TRY_LIFE.go(tr.state, TryMove::Reclaim, TryState::Closed)?;
    let mut batch = close_try(view, &mut tr, ClosedAs::Lapsed, loaded.expect_unchanged(Batch::new()))?;
    after_close(&mut work, &tr);
    batch = batch.put(try_draft(loaded.tr.place(), &tr));
    let mut next = None;
    if work.outcome.is_none() && !work.kind.by_the_schedule() {
        TRY_LIFE.go(TryState::Closed, TryMove::NextTry, TryState::Ready)?;
        let made = new_try(&mut work, executor, here, Some(tr.id));
        batch = put_new_try(batch, loaded.tr.place(), &made);
        next = Some(made.id);
    }
    Ok((next, batch.put(work_draft(loaded.work.place(), &work))))
}

/// An unconfirmed try of this machine whose kind, as declared now (`kind`, the declaration in
/// force: a `JobDecl`'s "may be taken again" or a pack's kind of work), may be taken again: closed
/// as lapsed, as RN-9 says for that kind, and the next try made without a person (RN-5), under
/// the next fence number when the executor's own lease ran out meanwhile. The work row's copy of
/// the kind becomes the declaration in force. Scheduled work makes no next try here: the
/// Schedule's back-off fires it, and `claim_due` makes it. Never after a cancel (RN-14). Gives the
/// next try.
// TRIAL[run-21]: RN-4 says an unconfirmed try blocks until a receipt or an Owner's write-off; for a kind declared "may be taken again" RN-9 says the try is lapsed, not unconfirmed, so the declaration in force ends it without either.
pub fn take_again_unconfirmed(
    view: &dyn View,
    here: &Here,
    try_id: TryId,
    kind: &WorkKind,
    lease_ms: u64,
) -> Result<(Option<TryId>, Batch), Refusal> {
    let loaded = Loaded::read(view, try_id)?;
    fence_stands(&loaded.work.value, loaded.root.as_ref().map(|r| &r.value), &loaded.tr.value, here.machine)?;
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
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
    TRY_LIFE.go(tr.state, TryMove::Reclaim, TryState::Closed)?;
    work.kind = kind.clone();
    let mut batch = close_try(view, &mut tr, ClosedAs::Lapsed, loaded.expect_unchanged(Batch::new()))?;
    after_close(&mut work, &tr);
    batch = batch.put(try_draft(loaded.tr.place(), &tr));
    let mut next = None;
    if work.outcome.is_none() && !work.kind.by_the_schedule() {
        let root = loaded.root.as_ref().map(|r| &r.value);
        let executor = executor_for_next(&mut work, root, here, lease_ms)?;
        TRY_LIFE.go(TryState::Closed, TryMove::NextTry, TryState::Ready)?;
        let made = new_try(&mut work, executor, here, Some(tr.id));
        batch = put_new_try(batch, loaded.tr.place(), &made);
        next = Some(made.id);
    }
    Ok((next, batch.put(work_draft(loaded.work.place(), &work))))
}

/// After a restart, by the table: as [`after_restart`](crate::after_restart) (every try of this
/// machine that a worker of an earlier boot held), but a claim whose journal holds no "started"
/// goes back to ready through [`reclaim_unstarted`] instead of lapsing with no next try (run-2).
/// A try that started and has no end is handled as `after_restart` handles it (RN-9).
pub fn recover_after_restart(view: &dyn View, here: &Here, boot: Id) -> Vec<(TryId, Result<(Option<TryId>, Batch), Refusal>)> {
    view.scan(&TABLE_TRY, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<TryRow>())
        .filter(|tr| tr.machine == here.machine)
        .filter(|tr| matches!(tr.state, TryState::Claimed | TryState::Running | TryState::Stopping))
        .filter(|tr| tr.holder.is_some_and(|h| !h.person && h.boot != boot))
        .map(|tr| {
            let answer = if tr.state == TryState::Claimed && !tr.started && !journal_says_started(view, tr.id) {
                reclaim_unstarted(view, here, tr.id, boot)
            } else {
                Loaded::read(view, tr.id).and_then(|loaded| lapse(view, &loaded, here))
            };
            (tr.id, answer)
        })
        .collect()
}
