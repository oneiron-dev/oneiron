//! Step 3 1.14, the second table: one try. A try stays on the executor's machine. Each move reads
//! a view, judges by [`TRY_LIFE`](crate::TRY_LIFE) and the invariants, and answers with one batch
//! whose expectations hold the rows exactly as read (the try, its work, the root of a child), so
//! that of two moves built from one view only one lands (RN-2, RN-3).
//!
//! Who may make a move (a person's pause, an Owner's write-off, the starter's cancel) is judged by
//! the Gate before the move is called; a holder's move here checks only that it names the try, its
//! fence number and its holder.

use crate::executor::{Home, fence_stands, renewed_or_taken_again, taken_again};
use crate::record::{end_owned, journal_says_started, spawn_key};
use crate::rows::{
    ClosedAs, EndHow, Executor, Holder, JournalEntry, Loaded, NewWork, RunRecord, StartedUnder, TryRef, TryRow, WorkOutcome, WorkRow,
    done_with_a_hold_draft, done_with_a_hold_key, governing, in_form, journal_key, load_root, load_try, load_work, open_draft,
    open_key, read_try, read_work,
    ready_draft, ready_key, state_of, try_draft, try_id_of, try_key, work_draft, work_key,
};
use crate::wait::{WaitFor, drop_wait, load_wait, put_wait, use_wait};
use crate::{
    EXECUTOR_LIFE, ExecutorMove, ExecutorState, Here, KIND_JOURNAL, KIND_SPAWN, TABLE_DONE_WITH_A_HOLD, TABLE_OPEN_TRY,
    TABLE_READY, TRY_LIFE, TryId, TryMove, TryState, WORK_ASK_STOP, WorkId, words,
};
use core_base::fingerprint::Id;
use crate::paid::may_claim_paid;
use core_line::{HoldId, HoldSummary};
use core_base::register::Refusal;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Expected, RowKey, View, Want};

pub(crate) fn later(now: Moment, ms: u64) -> Moment {
    Moment(now.0.saturating_add(ms))
}

// ---------------------------------------------------------------------------------------------
// Helpers shared with the executor's moves
// ---------------------------------------------------------------------------------------------

/// Makes the next try of a work in memory, under `executor`'s fence number, on this machine. Its
/// record takes the act and the Grant the work stands under and never swaps them (RN-10: the ones it
/// started under, or those of the later act that asked a pack's failed work again); a hold
/// is taken anew for each try (CHOICE C75).
pub(crate) fn new_try(work: &mut WorkRow, executor: Executor, here: &Here, goes_on_from: Option<TryId>) -> TryRow {
    let number = work.tries + 1;
    let id = try_id_of(work.work, executor.fence, here.machine, number);
    let tr = TryRow {
        id,
        work: work.work,
        number,
        fence: executor.fence,
        machine: here.machine,
        made_on: here.copy.storage,
        state: TryState::Ready,
        holder: None,
        lease_end: None,
        journal_entries: 0,
        started: false,
        closed_as: None,
        cancelled: false,
        written_off_by: None,
        goes_on_from,
        record: RunRecord {
            act: work.started_under.act,
            grant: work.started_under.grant,
            parent: work.parent,
            hold: None,
        },
        again: None,
        end_act: None,
        took: None,
        waited: None,
        next_not_before: None,
        answered_by_model: None,
        model_the_answer_named: None,
        handed_kit: None,
    };
    work.tries = number;
    work.open_try = Some(id);
    work.latest = Some(tr.status());
    tr
}

/// The batch steps of a new ready try: the try, which must not exist, its ready entry, and its
/// entry in the index of open tries.
pub(crate) fn put_new_try(batch: Batch, place: Place, tr: &TryRow) -> Result<Batch, Refusal> {
    Ok(batch
        .expect(try_key(tr.id), Expected::Absent)
        .put(try_draft(place, tr)?)
        .put(ready_draft(place, tr.id)?)
        .put(open_draft(place, tr.id)?))
}

/// Closes a try in memory, and gives the batch steps that end with it in the same commit: its
/// ready entry, its entry in the index of open tries, its wait, its list of owned rows (RN-17).
pub(crate) fn close_try(view: &dyn View, tr: &mut TryRow, closed_as: ClosedAs, batch: Batch) -> Result<Batch, Refusal> {
    let batch = release(view, tr, batch)?;
    tr.state = TryState::Closed;
    tr.closed_as = Some(closed_as);
    Ok(batch)
}

pub(crate) fn release(view: &dyn View, tr: &mut TryRow, mut batch: Batch) -> Result<Batch, Refusal> {
    if tr.state == TryState::Ready {
        batch = batch.delete(ready_key(tr.id));
    }
    batch = batch.delete(open_key(tr.id));
    if let Some(wait) = load_wait(view, tr.id)? {
        batch = drop_wait(batch, &wait);
    }
    tr.lease_end = None;
    Ok(end_owned(view, tr.id, batch))
}

/// The work's row after one of its tries closed.
pub(crate) fn after_close(work: &mut WorkRow, tr: &TryRow) {
    if work.open_try == Some(tr.id) {
        work.open_try = None;
    }
    status(work, tr);
}

pub(crate) fn status(work: &mut WorkRow, tr: &TryRow) {
    if work.latest.as_ref().is_none_or(|s| s.id == tr.id) {
        work.latest = Some(tr.status());
    }
}

/// A holder's move names its try, its fence number and its holder (RN-3).
pub(crate) fn holder_moves(loaded: &Loaded, at: TryRef, holder: &Holder, here: &Here) -> Result<Executor, Refusal> {
    let tr = &loaded.tr.value;
    if !tr.state.is_open() {
        return Err(Refusal::new(words::TRY_CLOSED, "a closed try changes nothing"));
    }
    if at.fence != tr.fence {
        return Err(Refusal::new(words::FENCE_STOOD_DOWN, "the move names another fence number than its try's"));
    }
    if tr.holder != Some(*holder) {
        return Err(Refusal::new(words::NOT_THE_HOLDER, "the move names a holder that is not the try's"));
    }
    fence_stands(&loaded.work.value, loaded.root.as_ref().map(|r| &r.value), tr, here.machine)
}

fn fence_only(loaded: &Loaded, at: TryRef, here: &Here) -> Result<Executor, Refusal> {
    if at.fence != loaded.tr.value.fence {
        return Err(Refusal::new(words::FENCE_STOOD_DOWN, "the move names another fence number than its try's"));
    }
    fence_stands(&loaded.work.value, loaded.root.as_ref().map(|r| &r.value), &loaded.tr.value, here.machine)
}

pub(crate) fn lease_live(executor: Executor, here: &Here) -> Result<(), Refusal> {
    if executor.lease_live(here.now) {
        Ok(())
    } else {
        Err(Refusal::new(words::LEASE_OVER, "the executor's lease has run out; take the work again first"))
    }
}

pub(crate) fn from_image(tr: &TryRow, here: &Here) -> Result<(), Refusal> {
    if !here.copy.joined && tr.made_on != here.copy.storage {
        return Err(Refusal::new(words::WAITS_FOR_JOIN, "the try came with the image and this copy has not joined (RP-12)"));
    }
    Ok(())
}

/// The hold a claim or a start of paid work carries: the one rule, [`may_claim_paid`].
fn check_hold(work: &WorkRow, tr: &TryRow, hold: Option<&HoldSummary>) -> Result<Option<HoldId>, Refusal> {
    may_claim_paid(work, tr, hold)
}

// ---------------------------------------------------------------------------------------------
// The moves
// ---------------------------------------------------------------------------------------------

/// The tries of this machine that wait for a worker, in key order.
pub fn ready(view: &dyn View) -> Vec<TryId> {
    view.scan(&TABLE_READY, &[]).into_iter().filter_map(|(_, row)| row.read_in_form().ok()).collect()
}

/// The tries in this machine's Store that are not closed, in key order: one scan of the index of
/// open tries (`run.open_try`), then each of them by its key. A closed try is not read, however
/// many the vault holds.
pub fn open_tries(view: &dyn View) -> Vec<TryRow> {
    view.scan(&TABLE_OPEN_TRY, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<TryId>().ok())
        .filter_map(|try_id| read_try(view, try_id))
        .collect()
}

/// The tries in this machine's Store that ended done and carry a hold whose settlement Run was
/// not told of, in key order: what the late settlement of a hold reads (a hold still held whose
/// try ended done). One scan of the index `run.done_with_a_hold`, then each of them by its key: a
/// try that is open, that ended another way or that carries no hold is not read, however many the
/// vault holds. Whether the hold is still held is Line's row, which the caller reads.
pub fn tries_with_a_hold(view: &dyn View) -> Vec<TryRow> {
    view.scan(&TABLE_DONE_WITH_A_HOLD, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<TryId>().ok())
        .filter_map(|try_id| read_try(view, try_id))
        .collect()
}

/// The hold of a try that ended done was settled (by Line, in the Gate's commit): the try leaves
/// the index that [`tries_with_a_hold`] reads. The batch is joined to the commit that settles the
/// hold. A try that is not in the index gives an empty batch, so the move may be made twice.
pub fn hold_settled(view: &dyn View, try_id: TryId) -> Batch {
    deleted_if_here(view, done_with_a_hold_key(try_id), Batch::new())
}

/// The one way an index entry of the Run leaves: deleted if the view holds it, and expected
/// exactly as it was read, so of two commits that take the same entry out one lands.
pub(crate) fn deleted_if_here(view: &dyn View, key: RowKey, batch: Batch) -> Batch {
    match view.get(&key) {
        Some(row) => batch.expect(key.clone(), Expected::Version(row.version())).delete(key),
        None => batch,
    }
}

/// The one call of a settlement: the batch that settles `hold`, handed through Run before it
/// lands, comes back with every try that carries the hold out of the index that
/// [`tries_with_a_hold`] reads. Two cases, and the caller need not know which holds: a try that
/// ended earlier has its entry in the view, and the entry is deleted in this commit; a try that
/// this same batch closes has its entry among the batch's own puts, and that put is taken out, so
/// the entry is never written. The Gate calls it wherever it lands Line's settlement: at the
/// outcome's commit, joined with the close, and at the late settlement of `tick`.
pub fn settled_in(view: &dyn View, hold: HoldId, mut settling: Batch) -> Batch {
    let entry_of = |want: &Want| match want {
        Want::Put(draft) if draft.key.table == TABLE_DONE_WITH_A_HOLD => core_rows::form::decode::<TryId>(&draft.body).ok(),
        _ => None,
    };
    // The try as this batch leaves it, else as the view holds it.
    let carries = |wants: &[Want], try_id: TryId| {
        let pending = wants.iter().find_map(|want| match want {
            Want::Put(draft) if draft.key == try_key(try_id) => core_rows::form::decode::<TryRow>(&draft.body).ok(),
            _ => None,
        });
        pending.or_else(|| read_try(view, try_id)).is_some_and(|tr| tr.record.hold == Some(hold))
    };
    let closed_here: Vec<TryId> = settling.wants.iter().filter_map(entry_of).filter(|t| carries(&settling.wants, *t)).collect();
    settling.wants.retain(|want| entry_of(want).is_none_or(|t| !closed_here.contains(&t)));
    for tr in tries_with_a_hold(view).into_iter().filter(|tr| tr.record.hold == Some(hold)) {
        settling = settling.and(hold_settled(view, tr.id));
    }
    settling
}

/// The step that ends with a try that ended done and carries a hold: its entry in the index of
/// such tries, in the commit of that end.
fn done_with_a_hold(steps: Batch, place: Place, tr: &TryRow, how: &EndHow) -> Result<Batch, Refusal> {
    if *how == EndHow::Done && tr.record.hold.is_some() {
        return Ok(steps.put(done_with_a_hold_draft(place, tr.id)?));
    }
    Ok(steps)
}

/// The work's row and its first try, in memory, with the expectations and the spawn row. A root's
/// executor is named here, at fence 1: a try is named by its fence number, so the machine that
/// makes the first try is the one that first claims it.
pub(crate) fn first_try(view: &dyn View, here: &Here, new: NewWork, lease_ms: u64) -> Result<(WorkRow, TryRow, Batch), Refusal> {
    if !new.named.contains(&here.machine) {
        return Err(Refusal::new(words::NOT_NAMED, "this machine is not named for the work"));
    }
    let mut batch = Batch::new().expect(work_key(new.work), Expected::Absent);
    let (executor, governs) = match new.root {
        None => {
            // TRIAL[run-1]: step 3 names the executor at the first claim; built at the first try, which only the executor's machine makes.
            EXECUTOR_LIFE.go(ExecutorState::NoExecutor, ExecutorMove::NameTheExecutor, ExecutorState::Held)?;
            let executor = Executor { machine: here.machine, fence: 1, lease_end: later(here.now, lease_ms) };
            (Some(executor), executor)
        }
        Some(root) => {
            let stored = load_work(view, root)?;
            let Some(executor) = stored.value.executor.filter(|_| stored.value.root.is_none()) else {
                return Err(Refusal::new(words::CHILD_HAS_NO_EXECUTOR, "a child's root is a root with an executor"));
            };
            if executor.machine != here.machine {
                return Err(Refusal::new(words::NOT_THE_EXECUTOR, "a child is made on its root's executor"));
            }
            lease_live(executor, here)?;
            batch = stored.expect_unchanged(batch).put(crate::tree::child_draft(new.place, root, new.work)?);
            (None, executor)
        }
    };
    TRY_LIFE.go(TryState::None, TryMove::Enqueue, TryState::Ready)?;
    let mut work = WorkRow {
        work: new.work,
        kind: new.kind,
        paid: new.paid,
        named: new.named,
        root: new.root,
        started_under: new.started_under,
        parent: new.parent,
        executor,
        tries: 0,
        open_try: None,
        latest: None,
        outcome: None,
        handed_on: None,
        signed_end: None,
    };
    let tr = new_try(&mut work, governs, here, None);
    if let Some(parent) = new.parent {
        batch = batch.put(in_form(spawn_key(parent.agent), KIND_SPAWN, new.place, &parent)?);
    }
    Ok((work, tr, batch))
}

/// Enqueue: the work's row (it travels), try 1 (it stays) and its ready entry. The same work
/// enqueued twice returns the run that exists and an empty batch.
pub fn enqueue(view: &dyn View, here: &Here, new: NewWork, lease_ms: u64) -> Result<(TryId, Batch), Refusal> {
    if let Some(existing) = read_work(view, new.work) {
        return existing
            .open_try
            .or(existing.latest.as_ref().map(|s| s.id))
            .map(|id| (id, Batch::new()))
            .ok_or_else(|| Refusal::new(words::UNREADABLE_ROW, "a work row with no try"));
    }
    let place = new.place;
    let (work, tr, batch) = first_try(view, here, new, lease_ms)?;
    Ok((tr.id, put_new_try(batch, place, &tr)?.put(work_draft(place, &work)?)))
}

/// The claim, judged in memory: on the executor's machine, under the fence that stands, not for
/// work that came with an image on a copy that has not joined (RP-12), for paid work only with a
/// hold that is held, and only while the Grant the work started under stands (`grant_stands`, the
/// Gate's look-up; RN-10: "a yes that is live at the claim"). The one place of that rule: every
/// claim passes here.
pub(crate) fn claim_in_memory(
    work: &mut WorkRow,
    root: Option<&WorkRow>,
    tr: &mut TryRow,
    here: &Here,
    holder: Holder,
    lease_ms: u64,
    grant_stands: bool,
    hold: Option<&HoldSummary>,
) -> Result<Executor, Refusal> {
    // OPEN[B2-01]: a cutoff per attempt would be one more field of the claim, armed before the start; no RN invariant needs it.
    from_image(tr, here)?;
    if holder.machine != here.machine {
        return Err(Refusal::new(words::NOT_THE_EXECUTOR, "a try is claimed by a worker of its executor's machine"));
    }
    let executor = fence_stands(work, root, tr, here.machine)?;
    if work.is_cancelled() {
        return Err(Refusal::new(words::CANCELLED, "the work was cancelled (RN-14)"));
    }
    if let Some(outcome) = &work.outcome {
        return Err(Refusal::new(words::HAS_OUTCOME, format!("the work has an outcome: {outcome:?}")));
    }
    lease_live(executor, here)?;
    TRY_LIFE.go(tr.state, TryMove::Claim, TryState::Claimed)?;
    if !grant_stands {
        return Err(Refusal::new(words::GRANT_GONE, "the Grant the work started under does not stand at its claim (RN-10)"));
    }
    // The hold is checked last: a claim asked with no hold is refused for the hold only when nothing else refuses it.
    let hold = check_hold(work, tr, hold)?;
    tr.state = TryState::Claimed;
    tr.holder = Some(holder);
    // A try that a human does has a claim with no lease (step 3 1.14).
    tr.lease_end = (!holder.person).then(|| later(here.now, lease_ms));
    tr.record.hold = hold;
    status(work, tr);
    Ok(executor)
}

/// Claim: the holder and the lease end; the ready entry removed; one transaction. Of two claims
/// built from one view exactly one lands: both expect the try as it was read (RN-2). The Gate
/// looks up the Grant the work started under and hands in whether it stands; a claim under a
/// Grant that does not stand is refused (`run.grant_gone`) and the try stays ready.
pub fn claim_under_grant(
    view: &dyn View,
    here: &Here,
    try_id: TryId,
    holder: Holder,
    lease_ms: u64,
    grant_stands: bool,
    hold: Option<&HoldSummary>,
) -> Result<Batch, Refusal> {
    let loaded = Loaded::read(view, try_id)?;
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    let root = loaded.root.as_ref().map(|r| &r.value);
    claim_in_memory(&mut work, root, &mut tr, here, holder, lease_ms, grant_stands, hold)?;
    Ok(loaded
        .expect_unchanged(Batch::new())
        .expect(ready_key(try_id), Expected::Present)
        .put(try_draft(loaded.tr.place(), &tr)?)
        .delete(ready_key(try_id))
        .put(work_draft(loaded.work.place(), &work)?))
}

/// The tests' shim of the claim: it hands no value for the Grant and says "it stands". A path
/// that runs work hands the Gate's look-up to [`claim_under_grant`].
pub fn claim(
    view: &dyn View,
    here: &Here,
    try_id: TryId,
    holder: Holder,
    lease_ms: u64,
    hold: Option<&HoldSummary>,
) -> Result<Batch, Refusal> {
    claim_under_grant(view, here, try_id, holder, lease_ms, true, hold)
}

/// What a start gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Started {
    /// "started" is in the batch, before the work exists. Apply it, then do the work.
    Running(Batch),
    /// The Grant was gone at the start: the try is closed as revoked and nothing starts (RN-10).
    Revoked(Batch),
}

/// Start: the holder, with the Grant looked up again by the Gate (`grant_live`). The journal's
/// "started" is entry 0 of the try and must be absent, so a try starts at most once (RN-1), and
/// the batch lands before the work exists. It stays on this machine.
pub fn start(
    view: &dyn View,
    here: &Here,
    at: TryRef,
    holder: &Holder,
    grant_live: bool,
    hold: Option<&HoldSummary>,
) -> Result<Started, Refusal> {
    let loaded = Loaded::read(view, at.try_id)?;
    let executor = holder_moves(&loaded, at, holder, here)?;
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    from_image(&tr, here)?;
    let batch = loaded.expect_unchanged(Batch::new());
    if !grant_live {
        TRY_LIFE.go(tr.state, TryMove::Start, TryState::Closed)?;
        let batch = close_try(view, &mut tr, ClosedAs::Revoked, batch)?;
        after_close(&mut work, &tr);
        return Ok(Started::Revoked(
            batch.put(try_draft(loaded.tr.place(), &tr)?).put(work_draft(loaded.work.place(), &work)?),
        ));
    }
    let entry = start_in_memory(&mut work, &mut tr, executor, here, holder, hold)?;
    let key = journal_key(tr.id, 0);
    Ok(Started::Running(
        batch
            .expect(key.clone(), Expected::Absent)
            .put(in_form(key, KIND_JOURNAL, loaded.tr.place(), &entry)?)
            .put(try_draft(loaded.tr.place(), &tr)?)
            .put(work_draft(loaded.work.place(), &work)?),
    ))
}

/// The start, judged in memory, for a claimed try whose Grant the Gate found live: not after a
/// cancel, under a live executor's lease and a live claim, with the paid work's hold. Gives the
/// journal's "started" entry, which the batch must expect absent (RN-1).
pub(crate) fn start_in_memory(
    work: &mut WorkRow,
    tr: &mut TryRow,
    executor: Executor,
    here: &Here,
    holder: &Holder,
    hold: Option<&HoldSummary>,
) -> Result<JournalEntry, Refusal> {
    if work.is_cancelled() {
        return Err(Refusal::new(words::CANCELLED, "the work was cancelled (RN-14)"));
    }
    lease_live(executor, here)?;
    if tr.lease_end.is_some_and(|end| end <= here.now) {
        return Err(Refusal::new(words::LEASE_OVER, "the claim's lease has run out"));
    }
    tr.record.hold = check_hold(work, tr, hold)?;
    TRY_LIFE.go(tr.state, TryMove::Start, TryState::Running)?;
    tr.state = TryState::Running;
    tr.started = true;
    tr.journal_entries = 1;
    status(work, tr);
    Ok(JournalEntry::Started { at: here.now, machine: here.machine, boot: holder.boot })
}

/// Renew: the holder; the same try, a later lease end, journalled at the moment it is judged
/// (#10501). The executor's lease on the work's row moves with it. A lease that has run out is
/// not renewed: the table then reclaims or marks unconfirmed.
pub fn renew(view: &dyn View, here: &Here, at: TryRef, holder: &Holder, lease_ms: u64) -> Result<Batch, Refusal> {
    let loaded = Loaded::read(view, at.try_id)?;
    let executor = holder_moves(&loaded, at, holder, here)?;
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    TRY_LIFE.go(tr.state, TryMove::Renew, TryState::Running)?;
    lease_live(executor, here)?;
    let Some(end) = tr.lease_end else {
        return Err(Refusal::new(words::NOT_THE_HOLDER, "a person's claim has no lease to renew"));
    };
    if end <= here.now {
        return Err(Refusal::new(words::LEASE_OVER, "the claim's lease has run out"));
    }
    // TRIAL[run-11]: step 3 names two leases (the executor's on the row that travels, the claim's on the try); one renewal moves both.
    let lease_end = end.max(later(here.now, lease_ms));
    let entry = tr.journal_entries;
    tr.journal_entries += 1;
    tr.lease_end = Some(lease_end);
    if work.root.is_none()
        && let Some(own) = work.executor.as_mut()
    {
        EXECUTOR_LIFE.go(state_of(Some(*own), here.now), ExecutorMove::Renew, ExecutorState::Held)?;
        own.lease_end = own.lease_end.max(lease_end);
    }
    let key = journal_key(tr.id, entry);
    Ok(loaded
        .expect_unchanged(Batch::new())
        .expect(key.clone(), Expected::Absent)
        .put(in_form(key, KIND_JOURNAL, loaded.tr.place(), &JournalEntry::Renewed { at: here.now, lease_end })?)
        .put(try_draft(loaded.tr.place(), &tr)?)
        .put(work_draft(loaded.work.place(), &work)?))
}

/// Park: the try waits for one signal. Made by the holder, by a person with the power over the
/// work (a pause, `WaitFor::Person`), or by the core (a hold); the Gate judges who. A parked try
/// needs no worker and has no lease that runs out on its own machine (RN-15).
// CHOICE[C52]: a pause and a core hold park the try; its own machine never reclaims it; the executor's lease can still run out.
pub fn park(view: &dyn View, here: &Here, at: TryRef, waits_for: WaitFor) -> Result<Batch, Refusal> {
    let loaded = Loaded::read(view, at.try_id)?;
    fence_only(&loaded, at, here)?;
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    TRY_LIFE.go(tr.state, TryMove::Park, TryState::Parked)?;
    tr.state = TryState::Parked;
    tr.lease_end = None;
    status(&mut work, &tr);
    let batch = loaded.expect_unchanged(Batch::new());
    let batch = match load_wait(view, tr.id)? {
        Some(old) => old.expect_unchanged(batch),
        None => batch.expect(crate::wait::wait_key(tr.id), Expected::Absent),
    };
    Ok(put_wait(batch, loaded.tr.place(), tr.id, &waits_for, view.seq())?
        .put(try_draft(loaded.tr.place(), &tr)?)
        .put(work_draft(loaded.work.place(), &work)?))
}

/// Wake: `signal` is the one thing the try waits for (from [`waking`](crate::waking), or the
/// person who paused it). The wait is marked used in the same batch, so it wakes once (RN-8).
/// Made by the worker of this process that goes on with the try. The woken try is that worker's
/// from here on, so the recovery of an earlier boot's tries ([`after_restart`]) leaves a try that
/// this process woke after a reopen. The try, its number, its record (the act and the Grant) and
/// its journal stay as they were: it resumes as the same act and is not started again (RN-1). A
/// person's claim stays the person's.
pub fn wake_held_by(
    view: &dyn View,
    here: &Here,
    try_id: TryId,
    signal: &WaitFor,
    lease_ms: u64,
    worker: Holder,
) -> Result<Batch, Refusal> {
    if worker.machine != here.machine || worker.person {
        return Err(Refusal::new(words::NOT_THE_EXECUTOR, "a woken try goes on with a worker of its executor's machine"));
    }
    let loaded = Loaded::read(view, try_id)?;
    let executor = fence_only(&loaded, loaded.tr.value.reference(), here)?;
    lease_live(executor, here)?;
    let wait = load_wait(view, try_id)?
        .ok_or_else(|| Refusal::new(words::NOT_ITS_SIGNAL, "the try waits for nothing"))?;
    if wait.value.used || !wait.value.waits_for.matched_by(signal, here.now) {
        return Err(Refusal::new(words::NOT_ITS_SIGNAL, "that is not what the try waits for, or its wait was used"));
    }
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    TRY_LIFE.go(tr.state, TryMove::Wake, TryState::Running)?;
    tr.state = TryState::Running;
    if tr.holder.is_some_and(|h| !h.person) {
        tr.holder = Some(worker);
    }
    tr.lease_end = tr.holder.filter(|h| !h.person).map(|_| later(here.now, lease_ms));
    status(&mut work, &tr);
    Ok(use_wait(loaded.expect_unchanged(Batch::new()), &wait)?
        .put(try_draft(loaded.tr.place(), &tr)?)
        .put(work_draft(loaded.work.place(), &work)?))
}

/// Give back: the holder; this try is closed as given back and the next try is ready on this
/// machine, unless the work was cancelled or has an outcome. Gives the next try.
pub fn give_back(view: &dyn View, here: &Here, at: TryRef, holder: &Holder) -> Result<(Option<TryId>, Batch), Refusal> {
    let loaded = Loaded::read(view, at.try_id)?;
    let executor = holder_moves(&loaded, at, holder, here)?;
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    TRY_LIFE.go(tr.state, TryMove::GiveBack, TryState::Closed)?;
    let batch = close_try(view, &mut tr, ClosedAs::GivenBack, loaded.expect_unchanged(Batch::new()))?;
    after_close(&mut work, &tr);
    let mut batch = batch.put(try_draft(loaded.tr.place(), &tr)?);
    let mut next = None;
    if work.outcome.is_none() {
        TRY_LIFE.go(TryState::Closed, TryMove::NextTry, TryState::Ready)?;
        let made = new_try(&mut work, executor, here, Some(tr.id));
        batch = put_new_try(batch, loaded.tr.place(), &made)?;
        next = Some(made.id);
    }
    Ok((next, batch.put(work_draft(loaded.work.place(), &work)?)))
}

/// End: the holder's machine, and only the machine that ran the work (RN-6). The receipt that
/// says how it ended is the Gate's, signed by this machine. A failure whose cause the kind
/// declared as tried again leaves the work without an outcome, so the core may make the next try.
pub fn end(view: &dyn View, here: &Here, at: TryRef, holder: &Holder, how: EndHow) -> Result<Batch, Refusal> {
    ended(view, here, at, holder, how).and_then(Closing::batch)
}

/// A try's rows as a closing move leaves them, before they are put: the batch holds its
/// expectations and the rows that end with the try; `batch()` puts the two rows.
pub(crate) struct Closing {
    pub steps: Batch,
    pub work: WorkRow,
    pub tr: TryRow,
    pub work_place: Place,
    pub try_place: Place,
}

impl Closing {
    pub fn batch(self) -> Result<Batch, Refusal> {
        Ok(self.steps.put(try_draft(self.try_place, &self.tr)?).put(work_draft(self.work_place, &self.work)?))
    }
}

/// The end, in memory (`end`, `end_signed`, `close_and_answer`).
pub(crate) fn ended(view: &dyn View, here: &Here, at: TryRef, holder: &Holder, how: EndHow) -> Result<Closing, Refusal> {
    let loaded = Loaded::read(view, at.try_id)?;
    if loaded.tr.value.machine != here.machine || holder.machine != here.machine {
        return Err(Refusal::new(words::NOT_THE_RUNNING_MACHINE, "a try's end is signed by the machine that ran it"));
    }
    holder_moves(&loaded, at, holder, here)?;
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    TRY_LIFE.go(tr.state, TryMove::End, TryState::Closed)?;
    let steps = close_try(view, &mut tr, ClosedAs::Ended(how.clone()), loaded.expect_unchanged(Batch::new()))?;
    let steps = done_with_a_hold(steps, loaded.tr.place(), &tr, &how)?;
    after_close(&mut work, &tr);
    work.outcome = work.outcome_after(&how);
    Ok(Closing { steps, work, tr, work_place: loaded.work.place(), try_place: loaded.tr.place() })
}

/// Who asks for a next try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asker {
    /// The core, for a failure whose cause the kind declared as tried again, or a lapse, of a kind
    /// that may be taken again (RN-5).
    Core,
    /// The one who started the work, or a holder of the power over it, as the Gate judged. For a pack's failed
    /// work asked again by an enqueue it is the actor of the act that enqueues: a person, or the pack itself in
    /// an act of its own job or entry. RN-5's "a person asks again" is then the pack asking on its own timer, also
    /// for a kind not taken again: spaced by the refused try's back-off, and only after a try that landed nothing.
    Person(Id),
}

/// Next try: try n+1, which names the try it goes on from, made only after try n is closed (RN-2),
/// never while try n is unconfirmed (RN-4), never after a cancel (RN-14), and by the core only as
/// RN-5 allows. Always a person after a write-off.
pub fn next_try(view: &dyn View, here: &Here, work: WorkId, asker: Asker) -> Result<(TryId, Batch), Refusal> {
    next_try_as(view, here, work, asker, None)
}

/// [`next_try`], and for an ask that is an act of its own (`ask`: its act and Grant, and the lease's length; a
/// pack's failed work enqueued again): the work stands under that later act from here on, so the try's record
/// names it. The executor's lease is set for the ask in this one batch: its own running lease renewed, one that
/// ran out taken again first, under the checks of [`take_again`](crate::take_again).
pub(crate) fn next_try_as(view: &dyn View, here: &Here, work: WorkId, asker: Asker, ask: Option<(StartedUnder, u64)>) -> Result<(TryId, Batch), Refusal> {
    let stored = load_work(view, work)?;
    let root = load_root(view, &stored.value)?;
    let mut row = stored.value.clone();
    if let Some((under, lease_ms)) = ask {
        row.started_under = under;
        row.executor = Some(match row.executor.filter(|e| e.machine == here.machine) {
            Some(own) => renewed_or_taken_again(&row, own, here, lease_ms)?,
            None => taken_again(&row, here, Home::default(), lease_ms)?,
        });
    }
    if row.is_cancelled() {
        return Err(Refusal::new(words::CANCELLED, "a cancel is never followed by a next try (RN-14)"));
    }
    if row.outcome == Some(WorkOutcome::Done) {
        return Err(Refusal::new(words::HAS_OUTCOME, "the work is done"));
    }
    if let Some(open) = row.open_try {
        let unconfirmed = row.latest.as_ref().is_some_and(|s| s.id == open && s.state == TryState::Unconfirmed);
        return Err(if unconfirmed {
            Refusal::new(words::UNCONFIRMED, "an unconfirmed try blocks the next try (RN-4)")
        } else {
            Refusal::new(words::OPEN_TRY, "try n+1 is made only after try n is closed (RN-2)")
        });
    }
    let executor = governing(&row, root.as_ref().map(|r| &r.value))
        .filter(|e| e.machine == here.machine)
        .ok_or_else(|| Refusal::new(words::NOT_THE_EXECUTOR, "only the executor's machine makes tries of the work"))?;
    lease_live(executor, here)?;
    let latest = row.latest.clone().ok_or_else(|| Refusal::new(words::NO_SUCH_TRY, "the work has no try"))?;
    match asker {
        Asker::Core => {
            if row.kind.by_the_schedule() {
                return Err(Refusal::new(words::RETRIED_BY_THE_SCHEDULE, "the Schedule's back-off fires the next try"));
            }
            let tried_again = match &latest.closed_as {
                Some(ClosedAs::Ended(EndHow::Failed { cause })) => row.kind.tries_again(cause),
                Some(ClosedAs::Lapsed) => true,
                _ => false,
            };
            if !row.kind.may_be_taken_again || latest.state == TryState::WrittenOff || !tried_again {
                return Err(Refusal::new(words::NEEDS_A_PERSON, "the core makes no next try of this (RN-5); a person asks again"));
            }
        }
        // "Nothing is started again unless somebody asks again" (ARCH-0085 4.7): this is the ask.
        Asker::Person(_) => row.outcome = None,
    }
    TRY_LIFE.go(latest.state, TryMove::NextTry, TryState::Ready)?;
    let tr = new_try(&mut row, executor, here, Some(latest.id));
    let batch = match &root {
        Some(root) => root.expect_unchanged(stored.expect_unchanged(Batch::new())),
        None => stored.expect_unchanged(Batch::new()),
    };
    Ok((tr.id, put_new_try(batch, stored.place(), &tr)?.put(work_draft(stored.place(), &row)?)))
}

/// The claim's lease is over (`tick`, by this machine's clock). A stopping try is closed as
/// cancelled and nothing follows (RN-14). A claimed or running try of a kind that may be taken
/// again is reclaimed: closed as lapsed, the next try ready. Of a kind that may not, a try that
/// started is unconfirmed and nothing follows (RN-4, RN-5). A parked try has no lease here
/// (RN-15). Gives the next try, if one was made.
pub fn lease_over(view: &dyn View, here: &Here, try_id: TryId) -> Result<(Option<TryId>, Batch), Refusal> {
    let loaded = Loaded::read(view, try_id)?;
    let Some(end) = loaded.tr.value.lease_end else {
        return Err(Refusal::new(words::LEASE_LIVE, "no lease runs out: a person's claim, or a parked try (RN-15)"));
    };
    if end > here.now {
        return Err(Refusal::new(words::LEASE_LIVE, "the claim's lease has not run out"));
    }
    lapse(view, &loaded, here)
}

// CHOICE[C51]: a lapse closes the try, which may write nothing more; work that goes on gets the next try.
pub(crate) fn lapse(view: &dyn View, loaded: &Loaded, here: &Here) -> Result<(Option<TryId>, Batch), Refusal> {
    let executor = fence_stands(&loaded.work.value, loaded.root.as_ref().map(|r| &r.value), &loaded.tr.value, here.machine)?;
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    let started = tr.started || journal_says_started(view, tr.id);
    let batch = loaded.expect_unchanged(Batch::new());
    let mut next = None;
    let batch = match tr.state {
        TryState::Stopping => {
            TRY_LIFE.go(tr.state, TryMove::StopConfirmed, TryState::Closed)?;
            let batch = close_try(view, &mut tr, ClosedAs::Cancelled, batch)?;
            after_close(&mut work, &tr);
            batch
        }
        TryState::Claimed | TryState::Running if work.kind.may_be_taken_again || !started => {
            // CHOICE[T7]: a claimed try whose "started" is not in this machine's journal never began; it lapses, and only RN-5 makes its next try (chapter 8, "A run survives a cut": only a call that may have run is not run again by itself).
            TRY_LIFE.go(tr.state, TryMove::Reclaim, TryState::Closed)?;
            let mut batch = close_try(view, &mut tr, ClosedAs::Lapsed, batch)?;
            after_close(&mut work, &tr);
            // Scheduled work lapses without a next try here: the Schedule's back-off fires it (schedule-10).
            if work.kind.may_be_taken_again && work.outcome.is_none() && !work.kind.by_the_schedule() {
                TRY_LIFE.go(TryState::Closed, TryMove::NextTry, TryState::Ready)?;
                let made = new_try(&mut work, executor, here, Some(tr.id));
                batch = put_new_try(batch, loaded.tr.place(), &made)?;
                next = Some(made.id);
            }
            batch
        }
        state => {
            TRY_LIFE.go(state, TryMove::MarkUnconfirmed, TryState::Unconfirmed)?;
            tr.state = TryState::Unconfirmed;
            tr.lease_end = None;
            status(&mut work, &tr);
            batch
        }
    };
    Ok((next, batch.put(try_draft(loaded.tr.place(), &tr)?).put(work_draft(loaded.work.place(), &work)?)))
}

/// After a restart (`open`, with this boot's id): every try of this machine that a worker of an
/// earlier boot held and that has no end is not started again (RN-9). The same boot's tries go
/// on. Each is handled as a lease that is over, whatever its lease end says. A person's claim
/// is kept. One answer per try: a batch, or why not. Only the open tries are read.
pub fn after_restart(view: &dyn View, here: &Here, boot: Id) -> Vec<(TryId, Result<(Option<TryId>, Batch), Refusal>)> {
    of_an_earlier_boot(view, here, boot)
        .map(|tr| (tr.id, Loaded::read(view, tr.id).and_then(|loaded| lapse(view, &loaded, here))))
        .collect()
}

/// The open tries of this machine that a worker of an earlier boot than `boot` claimed, runs or is
/// stopping: what a restart finds (`after_restart`, `recover_after_restart`).
pub(crate) fn of_an_earlier_boot(view: &dyn View, here: &Here, boot: Id) -> impl Iterator<Item = TryRow> {
    let machine = here.machine;
    open_tries(view)
        .into_iter()
        .filter(move |tr| tr.machine == machine)
        .filter(|tr| matches!(tr.state, TryState::Claimed | TryState::Running | TryState::Stopping))
        .filter(move |tr| tr.holder.is_some_and(|h| !h.person && h.boot != boot))
}

/// A late receipt, or a check of the far side (GA-5), says how an unconfirmed try ended: it is
/// closed, and the work goes on as after an end.
pub fn confirm(view: &dyn View, here: &Here, try_id: TryId, how: EndHow) -> Result<Batch, Refusal> {
    confirmed(view, here, try_id, how).and_then(Closing::batch)
}

/// The late receipt or the check, in memory (`confirm`, `confirm_signed`).
pub(crate) fn confirmed(view: &dyn View, here: &Here, try_id: TryId, how: EndHow) -> Result<Closing, Refusal> {
    let loaded = Loaded::read(view, try_id)?;
    if loaded.tr.value.machine != here.machine {
        return Err(Refusal::new(words::NOT_THE_RUNNING_MACHINE, "the try is another machine's"));
    }
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    TRY_LIFE.go(tr.state, TryMove::LateReceipt, TryState::Closed)?;
    let steps = close_try(view, &mut tr, ClosedAs::Ended(how.clone()), loaded.expect_unchanged(Batch::new()))?;
    let steps = done_with_a_hold(steps, loaded.tr.place(), &tr, &how)?;
    after_close(&mut work, &tr);
    work.outcome = work.outcome_after(&how);
    Ok(Closing { steps, work, tr, work_place: loaded.work.place(), try_place: loaded.tr.place() })
}

/// Write off: an Owner, as the Gate judged. The try is closed and nothing more is charged; it
/// says nothing about the process. Nothing is started again unless somebody asks again.
pub fn write_off(view: &dyn View, here: &Here, try_id: TryId, owner: Id) -> Result<Batch, Refusal> {
    let loaded = Loaded::read(view, try_id)?;
    if loaded.tr.value.machine != here.machine {
        return Err(Refusal::new(words::NOT_THE_EXECUTOR, "the try is another machine's"));
    }
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    TRY_LIFE.go(tr.state, TryMove::WriteOff, TryState::WrittenOff)?;
    let batch = release(view, &mut tr, loaded.expect_unchanged(Batch::new()))?;
    tr.state = TryState::WrittenOff;
    tr.written_off_by = Some(owner);
    after_close(&mut work, &tr);
    work.outcome = work.outcome.clone().max(Some(WorkOutcome::WrittenOff));
    Ok(batch.put(try_draft(loaded.tr.place(), &tr)?).put(work_draft(loaded.work.place(), &work)?))
}

/// Cancel: the starter, the project's lead or an Owner, as the Gate judged, on any machine. The
/// work's row says "cancelled" and travels; no try follows (RN-14). Where the open try is on this
/// machine: not yet started, or parked, it is closed as cancelled; running, it is stopping and a
/// stop is asked for; unconfirmed, it stays unconfirmed and is marked cancelled. The executor's
/// `tick` calls it again for a cancel that arrived; an empty batch means nothing is left to do.
// CHOICE[C31]: a cancelled run is never tried again, also when its lease runs out before the stop is confirmed.
pub fn cancel(view: &dyn View, here: &Here, work: WorkId) -> Result<Batch, Refusal> {
    let stored = load_work(view, work)?;
    let mut row = stored.value.clone();
    if row.outcome == Some(WorkOutcome::Done) {
        return Err(Refusal::new(words::HAS_OUTCOME, "the work is done; a result that landed stays"));
    }
    let mut changed = !row.is_cancelled();
    row.outcome = Some(WorkOutcome::Cancelled);
    let mut batch = stored.expect_unchanged(Batch::new());
    let here_try = match row.open_try {
        Some(open) => match load_try(view, open) {
            Ok(found) if found.value.machine == here.machine => Some(found),
            _ => None,
        },
        None => None,
    };
    if let Some(found) = here_try {
        let mut tr = found.value.clone();
        let tr_batch = found.expect_unchanged(Batch::new());
        let tr_batch = match tr.state {
            TryState::Ready | TryState::Claimed | TryState::Parked => {
                TRY_LIFE.go(tr.state, TryMove::Cancel, TryState::Closed)?;
                let b = close_try(view, &mut tr, ClosedAs::Cancelled, tr_batch)?;
                after_close(&mut row, &tr);
                Some(b)
            }
            TryState::Running => {
                TRY_LIFE.go(tr.state, TryMove::Cancel, TryState::Stopping)?;
                tr.state = TryState::Stopping;
                status(&mut row, &tr);
                Some(tr_batch.owe(WORK_ASK_STOP, tr.id.0.to_stored().to_vec()))
            }
            TryState::Unconfirmed if !tr.cancelled => {
                TRY_LIFE.go(tr.state, TryMove::Cancel, TryState::Unconfirmed)?;
                tr.cancelled = true;
                Some(tr_batch)
            }
            _ => None,
        };
        if let Some(tr_batch) = tr_batch {
            batch = batch.and(tr_batch).put(try_draft(found.place(), &tr)?);
            changed = true;
        }
    }
    if !changed {
        return Ok(Batch::new());
    }
    Ok(batch.put(work_draft(stored.place(), &row)?))
}

/// The stop asked for by a cancel is confirmed by the holder: closed as cancelled; no next try.
pub fn stop_confirmed(view: &dyn View, here: &Here, at: TryRef, holder: &Holder) -> Result<Batch, Refusal> {
    let loaded = Loaded::read(view, at.try_id)?;
    holder_moves(&loaded, at, holder, here)?;
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    TRY_LIFE.go(tr.state, TryMove::StopConfirmed, TryState::Closed)?;
    let batch = close_try(view, &mut tr, ClosedAs::Cancelled, loaded.expect_unchanged(Batch::new()))?;
    after_close(&mut work, &tr);
    Ok(batch.put(try_draft(loaded.tr.place(), &tr)?).put(work_draft(loaded.work.place(), &work)?))
}

/// The recheck of the Grant a try runs under, as a judgement on values: the Gate looks the Grant
/// up and hands "it stands: yes or no". While it stands nothing changes (an empty batch). Once it
/// does not, the claimed, running or parked try is ended by [`revoke`]. Who the starter is was
/// proved once; whether the Grant stands is live.
pub fn grant_rechecked(view: &dyn View, here: &Here, try_id: TryId, grant_stands: bool) -> Result<Batch, Refusal> {
    if grant_stands { Ok(Batch::new()) } else { revoke(view, here, try_id) }
}

/// Stop, when the Grant the try started under is taken back (the core, at the recheck before each
/// send and at each step; RN-10): a claimed, running or parked try is closed as revoked, a stop
/// asked for a running one. Its result does not land (RN-16); what it used is settled by Line.
pub fn revoke(view: &dyn View, here: &Here, try_id: TryId) -> Result<Batch, Refusal> {
    let loaded = Loaded::read(view, try_id)?;
    if loaded.tr.value.machine != here.machine {
        return Err(Refusal::new(words::NOT_THE_EXECUTOR, "the try is another machine's"));
    }
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    let was_running = tr.state == TryState::Running;
    TRY_LIFE.go(tr.state, TryMove::Stop, TryState::Closed)?;
    let batch = close_try(view, &mut tr, ClosedAs::Revoked, loaded.expect_unchanged(Batch::new()))?;
    after_close(&mut work, &tr);
    let batch = batch.put(try_draft(loaded.tr.place(), &tr)?).put(work_draft(loaded.work.place(), &work)?);
    Ok(if was_running { batch.owe(WORK_ASK_STOP, try_id.0.to_stored().to_vec()) } else { batch })
}

/// How the Grant a try started under stands when its result is to land, as the Gate found it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantNow {
    Live,
    /// It ran out by time; `giver` is the live Owner who gave it.
    RanOutByTime { giver: Id },
    TakenBack,
}

/// Where a try's result lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    UnderStarter,
    /// "the result lands under the live Owner who gave that Grant" (#10517).
    UnderOwnerWhoGave(Id),
    Nothing,
}

/// RN-16: the result of a try that ended by itself lands, also when its starter's Grant has run
/// out by time; a try that a take-back stopped, or that lapsed, stood down or was cancelled, lands
/// nothing.
// CHOICE[C31]: a take-back lands nothing; a result reached when the starter's Grant ran out by time lands under the Owner who gave it.
pub fn result_lands(tr: &TryRow, grant: GrantNow) -> Result<Landing, Refusal> {
    match (&tr.closed_as, grant) {
        (Some(ClosedAs::Ended(_)), GrantNow::Live) => Ok(Landing::UnderStarter),
        (Some(ClosedAs::Ended(_)), GrantNow::RanOutByTime { giver }) => {
            TRY_LIFE.go(tr.state, TryMove::LandTheResult, TryState::Closed)?;
            Ok(Landing::UnderOwnerWhoGave(giver))
        }
        _ => Ok(Landing::Nothing),
    }
}
