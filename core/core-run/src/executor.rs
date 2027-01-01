//! Step 3 1.14, the first table: the executor of a piece of work, a fact on the work's row that
//! travels (RN-11). One machine is named; only it makes tries of the work, in its own Store; when
//! it gives the work up or its lease runs out, another machine named for the work takes it over
//! under the next fence number (ARCH-0023b `#handover-takeover-open`, his ruling of 19 Oct 2026).
//!
//! The lease end is a moment on the clock of the machine that wrote it; every other machine
//! compares it with its own clock. No invariant here rests on the two clocks agreeing: the fence
//! number does the fencing, the lease only says when another machine may try (`NOTES.md`, trial
//! point 2).

use crate::rows::{
    ClosedAs, Executor, Loaded, TryRow, WorkRow, governing, load_try, load_work, state_of, try_draft, work_draft,
};
use crate::tries::{after_close, close_try, new_try, open_tries, put_new_try};
use crate::wait::read_wait;
use crate::{
    EXECUTOR_LIFE, ExecutorMove, ExecutorState, Here, TRY_LIFE, TryId, TryMove, TryState, WORK_ASK_STOP, WorkId, words,
};
use core_machine::{MachineId, MachinePart};
use core_base::register::Refusal;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Row, View};

/// The state of the first table for a work's row at `now`.
pub fn executor_state(work: &WorkRow, now: Moment) -> ExecutorState {
    state_of(work.executor, now)
}

/// True when `machine` may run work of the vault: a machine that is in, or the one machine of a
/// vault whose part names none yet (step 2, 4.5 start C).
pub(crate) fn machine_in(machines: &MachinePart, machine: MachineId) -> bool {
    machines.everyone_in().is_empty() || machines.is_in(&machine)
}

/// RN-3: a move of a try changes something only while the try is open, is this machine's, and
/// runs under the fence number that stands for its work here. Gives the executor that stands.
pub(crate) fn fence_stands(work: &WorkRow, root: Option<&WorkRow>, tr: &TryRow, here: MachineId) -> Result<Executor, Refusal> {
    if !tr.state.is_open() {
        return Err(Refusal::new(words::TRY_CLOSED, "a closed try changes nothing"));
    }
    if tr.machine != here {
        return Err(Refusal::new(words::NOT_THE_EXECUTOR, "the try was made on another machine"));
    }
    let Some(executor) = governing(work, root) else {
        return Err(Refusal::new(words::NOT_THE_EXECUTOR, "the work names no executor"));
    };
    if executor.machine != here || executor.fence != tr.fence {
        return Err(Refusal::new(
            words::FENCE_STOOD_DOWN,
            format!("the try runs under fence {}; fence {} stands for its work", tr.fence, executor.fence),
        ));
    }
    Ok(executor)
}

/// RN-3 on the rows of a view, for the latest try of `work`, which may be claimed, running or
/// PARKED ([`may_act`] wants a running one): it is open, this machine's, and runs under the fence
/// number that stands for its work. What a caller asks before the body of a waiting try runs
/// again. A work that is not here, or has no try yet, is not stopped.
pub fn latest_try_stands(view: &dyn View, here: MachineId, work: crate::WorkId) -> Result<(), Refusal> {
    let Some(latest) = crate::rows::read_work(view, work).and_then(|w| w.latest().map(|t| t.id)) else { return Ok(()) };
    let loaded = Loaded::read(view, latest)?;
    fence_stands(&loaded.work.value, loaded.root.as_ref().map(|r| &r.value), &loaded.tr.value, here).map(|_| ())
}

/// RN-13, the check before every effect outside the vault: on this machine's own copy of the
/// rows, this machine is still the executor at the fence number of its try, the try is running,
/// and neither the executor's lease nor the claim's lease has run out by this machine's clock.
/// A refusal means: send nothing; stand down, or take the work again first.
pub fn may_act(work: &WorkRow, root: Option<&WorkRow>, tr: &TryRow, here: MachineId, now: Moment) -> Result<(), Refusal> {
    let executor = fence_stands(work, root, tr, here)?;
    if work.is_cancelled() {
        return Err(Refusal::new(words::CANCELLED, "the work was cancelled; a stop is asked for"));
    }
    if tr.state != TryState::Running {
        return Err(Refusal::new(words::NOT_RUNNING, format!("a try acts only while running; it is {:?}", tr.state)));
    }
    if !executor.lease_live(now) {
        return Err(Refusal::new(words::LEASE_OVER, "the executor's lease has run out"));
    }
    if tr.lease_end.is_some_and(|end| end <= now) {
        return Err(Refusal::new(words::LEASE_OVER, "the claim's lease has run out"));
    }
    Ok(())
}

/// [`may_act`] on the rows of a view, for the try and the fence number a holder names.
pub fn fence_check(view: &dyn View, here: &Here, at: crate::TryRef) -> Result<(), Refusal> {
    let loaded = Loaded::read(view, at.try_id)?;
    if at.fence != loaded.tr.value.fence {
        return Err(Refusal::new(words::FENCE_STOOD_DOWN, "the move names another fence number than its try's"));
    }
    may_act(&loaded.work.value, loaded.root.as_ref().map(|r| &r.value), &loaded.tr.value, here.machine, here.now)
}

/// Whether this machine is the home in force (cards T13 and T26), handed in as a value: the Gate
/// reads it from Machine's fold at the moment of the tick. A caller that hands nothing hands "no".
/// The home that a hand-over has frozen is not in force until the next home has adopted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Home {
    /// Another machine is the home, this home is frozen by a hand-over, or nothing was handed in.
    #[default]
    NotThisMachine,
    ThisMachine,
}

/// Authority for a new claim or renewal is separate from the two leases checked
/// by `may_act`. In particular, expiring a lease never creates authority. The
/// delegation deadline is on the authority clock, not the executor's clock.
pub fn may_act_here(
    view: &dyn View,
    here: &Here,
    home: Home,
    delegated_until: Option<Moment>,
    authority_now: Moment,
    running: Option<crate::TryRef>,
) -> Result<(), Refusal> {
    if home != Home::ThisMachine && delegated_until.is_none_or(|end| end <= authority_now) {
        return Err(Refusal::new(
            words::HOME_MACHINE_ONLY,
            "neither Home in force nor a current delegation",
        ));
    }
    if let Some(at) = running {
        fence_check(view, here, at)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Here, Home, MachineId, Moment, may_act_here};

    #[test]
    fn elapsed_recording_time_cannot_create_or_extend_a_delegation() {
        let (store, _) = core_store::Store::open_in_memory();
        let machine = MachineId::of(&[b"leaf"]);
        let here = Here {
            machine,
            copy: core_rows::replica::CopyState {
                storage: machine.0,
                joined: true,
            },
            now: Moment(u64::MAX),
        };
        let eligible = |home, end, at| {
            may_act_here(&store.snapshot(), &here, home, end, Moment(at), None).is_ok()
        };
        assert!(eligible(Home::ThisMachine, None, 10));
        assert!(!eligible(Home::NotThisMachine, None, 10));
        assert!(eligible(Home::NotThisMachine, Some(Moment(11)), 10));
        assert!(!eligible(Home::NotThisMachine, Some(Moment(11)), 11));
    }
}

/// Card T13: work wanted once (the outcome owed to a pack, card T12) is taken by the home machine
/// and by no other, whatever this machine's copy of the lease says. The home moves only by the
/// hand-over, so two machines never both name themselves under the next fence number.
pub(crate) fn home_takes(work: &WorkRow, home: Home) -> Result<(), Refusal> {
    if work.kind.name == crate::KIND_OUTCOME_OWED_WORK && home != Home::ThisMachine {
        return Err(Refusal::new(words::HOME_MACHINE_ONLY, "work wanted once is taken by the home machine in force, and this is not it"));
    }
    Ok(())
}

fn root_only(work: &WorkRow) -> Result<(), Refusal> {
    match work.root {
        Some(root) => Err(Refusal::new(
            words::CHILD_HAS_NO_EXECUTOR,
            format!("a child runs under its root {root}; only a root has an executor of its own"),
        )),
        None => Ok(()),
    }
}

pub(crate) fn own_executor(work: &WorkRow, here: MachineId) -> Result<Executor, Refusal> {
    match work.executor {
        Some(e) if e.machine == here => Ok(e),
        Some(_) => Err(Refusal::new(words::NOT_THE_EXECUTOR, "another machine is the executor")),
        None => Err(Refusal::new(words::NOT_THE_EXECUTOR, "the work names no executor")),
    }
}

fn renewed_until(old: u64, now: u64, lease_ms: u64) -> u64 {
    old.max(now.saturating_add(lease_ms))
}

/// Renew (the first table): the executor, and only it, moves its lease end later. A lease that
/// has run out is not renewed: the executor takes the work again under the next fence number.
/// The Gate's `tick` calls it for the work this machine executes, also while its try is parked
/// (RN-15: what runs out when the machine is gone is this lease).
pub fn renew_executor(view: &dyn View, here: &Here, work: WorkId, lease_ms: u64) -> Result<Batch, Refusal> {
    let stored = load_work(view, work)?;
    let mut row = stored.value.clone();
    root_only(&row)?;
    let mut executor = own_executor(&row, here.machine)?;
    let state = state_of(row.executor, here.now);
    if state == ExecutorState::Free {
        return Err(Refusal::new(words::LEASE_OVER, "the executor's lease has run out; take the work again"));
    }
    EXECUTOR_LIFE.go(state, ExecutorMove::Renew, ExecutorState::Held)?;
    executor.lease_end = Moment(renewed_until(executor.lease_end.0, here.now.0, lease_ms));
    row.executor = Some(executor);
    Ok(stored.expect_unchanged(Batch::new()).put(work_draft(stored.place(), &row)?))
}

/// Give up (the first table): the executor closes its try first, a parked one too, and sets the
/// lease end to now. The wait a parked try was on is handed on on the row, so the next
/// executor's try parks again on it.
pub fn give_up(view: &dyn View, here: &Here, work: WorkId) -> Result<Batch, Refusal> {
    let stored = load_work(view, work)?;
    let mut row = stored.value.clone();
    root_only(&row)?;
    let mut executor = own_executor(&row, here.machine)?;
    let state = state_of(row.executor, here.now);
    let mut batch = stored.expect_unchanged(Batch::new());
    if let Some(open) = row.open_try {
        let found = load_try(view, open)?;
        let mut tr = found.value.clone();
        match tr.state {
            TryState::Unconfirmed => {
                return Err(Refusal::new(words::UNCONFIRMED, "an unconfirmed try is never read as stopped (RN-4)"));
            }
            TryState::Stopping => {
                return Err(Refusal::new(words::OPEN_TRY, "a stop is asked for; the try ends first"));
            }
            _ => {}
        }
        TRY_LIFE.go(tr.state, TryMove::GiveBack, TryState::Closed)?;
        if tr.state == TryState::Parked {
            row.handed_on = read_wait(view, open).map(|w| w.waits_for);
        }
        batch = close_try(view, &mut tr, ClosedAs::GivenBack, found.expect_unchanged(batch))?;
        after_close(&mut row, &tr);
        batch = batch.put(try_draft(found.place(), &tr)?);
    }
    EXECUTOR_LIFE.go(state, ExecutorMove::GiveUp, ExecutorState::Free)?;
    executor.lease_end = here.now;
    row.executor = Some(executor);
    Ok(batch.put(work_draft(stored.place(), &row)?))
}

/// Take over (the first table): a machine named for the work, for a kind that may be taken again,
/// once the executor gave it up or its lease end has passed by `wait_ms` on this machine's
/// clock. One local write: it expects the exact old row, checks that the work has no outcome,
/// names itself, raises the fence number and makes a new try that names what it goes on from
/// (RN-7). `wait_ms` is this machine's place in the order of who goes first, a Setting the Gate
/// reads.
pub fn take_over(
    view: &dyn View,
    here: &Here,
    work: WorkId,
    machines: &MachinePart,
    wait_ms: u64,
    lease_ms: u64,
) -> Result<(TryId, Batch), Refusal> {
    take_over_as(view, here, Home::default(), work, machines, wait_ms, lease_ms)
}

/// [`take_over`] with the home handed in: work wanted once is taken over by the home in force only.
pub fn take_over_as(
    view: &dyn View,
    here: &Here,
    home: Home,
    work: WorkId,
    machines: &MachinePart,
    wait_ms: u64,
    lease_ms: u64,
) -> Result<(TryId, Batch), Refusal> {
    let stored = load_work(view, work)?;
    let mut row = stored.value.clone();
    root_only(&row)?;
    home_takes(&row, home)?;
    if !row.named.contains(&here.machine) || !machine_in(machines, here.machine) {
        return Err(Refusal::new(words::NOT_NAMED, "this machine is not named for the work"));
    }
    refuse_if_over(&row)?;
    if !row.kind.may_be_taken_again {
        return Err(Refusal::new(words::NEEDS_A_PERSON, "this kind of work keeps manual take-over (RN-5)"));
    }
    if row.latest.as_ref().is_some_and(|s| s.state == TryState::Unconfirmed) {
        return Err(Refusal::new(words::UNCONFIRMED, "the latest try is unconfirmed (RN-4)"));
    }
    if row.executor.is_some_and(|e| e.machine == here.machine) {
        return Err(Refusal::new(words::ALREADY_THE_EXECUTOR, "this machine is the executor; it takes the work again"));
    }
    let judged_at = Moment(here.now.0.saturating_sub(wait_ms));
    let state = state_of(row.executor, judged_at);
    if state == ExecutorState::Held {
        return Err(Refusal::new(words::LEASE_LIVE, "the executor's lease has not run out for this machine yet"));
    }
    EXECUTOR_LIFE.go(state, ExecutorMove::TakeOver, ExecutorState::Held)?;
    let fence = row.executor.map_or(0, |e| e.fence) + 1;
    let executor = Executor { machine: here.machine, fence, lease_end: Moment(here.now.0.saturating_add(lease_ms)) };
    row.executor = Some(executor);
    TRY_LIFE.go(TryState::None, TryMove::Enqueue, TryState::Ready)?;
    let goes_on_from = row.latest.as_ref().map(|s| s.id);
    let tr = new_try(&mut row, executor, here, goes_on_from);
    let batch = put_new_try(stored.expect_unchanged(Batch::new()), stored.place(), &tr)?.put(work_draft(stored.place(), &row)?);
    Ok((tr.id, batch))
}

/// Take again (the first table): the executor's own lease ran out and nobody took the work. Its
/// open try is closed as lapsed, then the next fence number and a new try. A kind that may not be
/// taken again is refused: its try goes to [`lease_over`](crate::lease_over) first, which marks it
/// unconfirmed (RN-5). Gives the new try, if one was made.
pub fn take_again(view: &dyn View, here: &Here, work: WorkId, lease_ms: u64) -> Result<(Option<TryId>, Batch), Refusal> {
    take_again_as(view, here, Home::default(), work, lease_ms)
}

/// [`take_again`] with the home handed in: work wanted once is taken again by the home in force
/// only, so an earlier home never names itself again on a copy that has not seen the hand-over.
pub fn take_again_as(view: &dyn View, here: &Here, home: Home, work: WorkId, lease_ms: u64) -> Result<(Option<TryId>, Batch), Refusal> {
    let stored = load_work(view, work)?;
    let mut row = stored.value.clone();
    let executor = taken_again(&row, here, home, lease_ms)?;
    let mut batch = stored.expect_unchanged(Batch::new());
    let mut made = None;
    if let Some(open) = row.open_try {
        let found = load_try(view, open)?;
        let mut tr = found.value.clone();
        if tr.state == TryState::Unconfirmed {
            return Err(Refusal::new(words::UNCONFIRMED, "an unconfirmed try blocks the next try (RN-4)"));
        }
        // A try that never started ran nothing: it is closed and the next one made for any kind, as a claim that
        // lapsed before its start is ([`reclaim_unstarted`](crate::reclaim_unstarted)). RN-5 guards a try that started.
        if !row.kind.may_be_taken_again && tr.started {
            return Err(Refusal::new(words::NEEDS_A_PERSON, "this kind of work is not taken again without a person (RN-5)"));
        }
        TRY_LIFE.go(tr.state, TryMove::Reclaim, TryState::Closed)?;
        if tr.state == TryState::Parked {
            row.handed_on = read_wait(view, open).map(|w| w.waits_for);
        }
        batch = close_try(view, &mut tr, ClosedAs::Lapsed, found.expect_unchanged(batch))?;
        after_close(&mut row, &tr);
        batch = batch.put(try_draft(found.place(), &tr)?);
        TRY_LIFE.go(TryState::Closed, TryMove::NextTry, TryState::Ready)?;
        let next = new_try(&mut row, executor, here, Some(tr.id));
        batch = put_new_try(batch, stored.place(), &next)?;
        made = Some(next.id);
    }
    row.executor = Some(executor);
    Ok((made, batch.put(work_draft(stored.place(), &row)?)))
}

/// The executor's own machine (`old`) goes on with work it holds no open try of: its lease renewed while it runs,
/// never moved earlier, else the work taken again under the next fence number with the checks of [`taken_again`]
/// (the first table's "renew" and "take again"). The one place of that choice: a job fired again, and an ask again
/// of a pack's failed work.
pub(crate) fn renewed_or_taken_again(row: &WorkRow, old: Executor, here: &Here, lease_ms: u64) -> Result<Executor, Refusal> {
    if !old.lease_live(here.now) {
        return taken_again(row, here, Home::default(), lease_ms);
    }
    EXECUTOR_LIFE.go(ExecutorState::Held, ExecutorMove::Renew, ExecutorState::Held)?;
    Ok(Executor { lease_end: Moment(renewed_until(old.lease_end.0, here.now.0, lease_ms)), ..old })
}

/// The checks of "take again" and the executor it names: this machine again, under the next fence number. The
/// one way a machine takes its own work again ([`take_again_as`], and an ask again of a pack's failed work).
pub(crate) fn taken_again(row: &WorkRow, here: &Here, home: Home, lease_ms: u64) -> Result<Executor, Refusal> {
    root_only(row)?;
    home_takes(row, home)?;
    let old = own_executor(row, here.machine)?;
    if row.is_cancelled() {
        return Err(Refusal::new(words::CANCELLED, "the work was cancelled (RN-14)"));
    }
    let state = state_of(row.executor, here.now);
    if state == ExecutorState::Held {
        return Err(Refusal::new(words::LEASE_LIVE, "the lease has not run out; renew it"));
    }
    EXECUTOR_LIFE.go(state, ExecutorMove::TakeAgain, ExecutorState::Held)?;
    Ok(Executor { fence: old.fence + 1, lease_end: Moment(here.now.0.saturating_add(lease_ms)), ..old })
}

fn refuse_if_over(row: &WorkRow) -> Result<(), Refusal> {
    match &row.outcome {
        Some(crate::WorkOutcome::Cancelled) => Err(Refusal::new(words::CANCELLED, "the work was cancelled (RN-14)")),
        Some(outcome) => Err(Refusal::new(words::HAS_OUTCOME, format!("the work has an outcome: {outcome:?}"))),
        None => Ok(()),
    }
}

/// Settle (the first table; RN-12): two copies of one work's row meet, and every machine keeps
/// the same one. The higher fence number stands; of two equal numbers, the copy that knows the later try, then
/// the row's own merge, here the later stamp, then the higher machine id, then the higher version. Taken from both: the
/// count of tries, and the stronger outcome (a cancel is never lost, RN-14), where a failure or a write-off
/// that the other copy's later try came after does not count (audit M23). Replica calls it for
/// rows of `run.work` and writes the answer; it reads nothing and writes nothing.
// CHOICE[C50]: on sync the higher fence number wins and a tie goes to the row's own merge; only the loser's open try ends (`stand_down`).
// TRIAL[run-9]: a kind's declaration has no merge rule and "the row's own merge" is not defined; Replica must call this for `run.work`.
pub fn settle(local: &Row, arriving: &Row, now: Moment) -> Result<WorkRow, Refusal> {
    let unreadable = |e: core_rows::form::FormError| crate::rows::unreadable("work row to settle", &e);
    let a: WorkRow = local.read_in_form().map_err(unreadable)?;
    let b: WorkRow = arriving.read_in_form().map_err(unreadable)?;
    if a.work != b.work {
        return Err(Refusal::new(words::UNREADABLE_ROW, "two rows of different work cannot be settled"));
    }
    // The try a copy's state follows: its latest, by fence and number.
    let after = |row: &WorkRow| row.latest.as_ref().map_or((0, 0), |latest| (latest.fence, latest.number));
    // Under one fence the copy that knows the later try is the later state of the work, whatever the two machines'
    // clocks stamped (audit M23): tries are made one after another, by the executor's machine alone.
    let order = |row: &WorkRow, stored: &Row| {
        (row.executor.map_or(0, |e| e.fence), after(row), stored.stamp.when, stored.stamp.machine, stored.version())
    };
    let (winner, loser) = if order(&b, arriving) > order(&a, local) { (&b, &a) } else { (&a, &b) };
    let mut out = winner.clone();
    out.tries = a.tries.max(b.tries);
    // An outcome follows the try it was written after (audit M23). One that a person may clear by asking again
    // (failed, written off) is outranked by a later try on the other copy, so an older copy never undoes the ask
    // nor puts its cause over the later try's own. A cancel and a done are never lost, whatever the tries.
    let standing = |row: &WorkRow, other: &WorkRow| match &row.outcome {
        Some(crate::WorkOutcome::Failed { .. } | crate::WorkOutcome::WrittenOff) if after(other) > after(row) => None,
        outcome => outcome.clone(),
    };
    out.outcome = standing(&a, &b).max(standing(&b, &a));
    if let (Some(w), Some(l)) = (winner.executor, loser.executor)
        && w.machine == l.machine
        && w.fence == l.fence
    {
        out.executor = Some(Executor { lease_end: w.lease_end.max(l.lease_end), ..w });
    }
    // The pointer to a signed end is kept from either copy while it names the latest try (RN-6).
    out.signed_end = winner
        .signed_end
        .or(loser.signed_end)
        .filter(|signed| out.latest.as_ref().is_some_and(|latest| latest.id == signed.try_id));
    EXECUTOR_LIFE.go(state_of(a.executor, now), ExecutorMove::Settle, state_of(out.executor, now))?;
    Ok(out)
}

/// The tries of this machine that lost (RN-12): open, not unconfirmed, and under a fence number
/// that no longer stands for their work here. `tick` closes each with [`stand_down`]. Only the
/// open tries are read.
pub fn stood_down(view: &dyn View, here: MachineId) -> Vec<TryId> {
    open_tries(view)
        .into_iter()
        .filter(|tr| tr.machine == here && tr.state.is_open() && tr.state != TryState::Unconfirmed)
        .filter(|tr| {
            Loaded::read(view, tr.id).is_ok_and(|l| {
                fence_stands(&l.work.value, l.root.as_ref().map(|r| &r.value), &l.tr.value, here)
                    .is_err_and(|r| r.word == words::FENCE_STOOD_DOWN)
            })
        })
        .map(|tr| tr.id)
        .collect()
}

/// Stand down (the first table's "settle"; RN-12): the loser closes its open try of that work,
/// and no other try. A running one is also asked to stop. The work's row is not written: it names
/// the executor that stands. An unconfirmed try is never stood down (RN-4).
pub fn stand_down(view: &dyn View, here: &Here, try_id: TryId) -> Result<Batch, Refusal> {
    let loaded = Loaded::read(view, try_id)?;
    let mut tr = loaded.tr.value.clone();
    if tr.state == TryState::Unconfirmed {
        return Err(Refusal::new(words::UNCONFIRMED, "an unconfirmed try is never read as stopped (RN-4)"));
    }
    match fence_stands(&loaded.work.value, loaded.root.as_ref().map(|r| &r.value), &tr, here.machine) {
        Ok(_) => return Err(Refusal::new(words::FENCE_STANDS, "the try's fence still stands here")),
        Err(r) if r.word != words::FENCE_STOOD_DOWN => return Err(r),
        Err(_) => {}
    }
    let was_running = tr.state == TryState::Running;
    TRY_LIFE.go(tr.state, TryMove::StandDown, TryState::Closed)?;
    let batch = close_try(view, &mut tr, ClosedAs::StoodDown, loaded.expect_unchanged(Batch::new()))?;
    let batch = batch.put(try_draft(loaded.tr.place(), &tr)?);
    Ok(if was_running { batch.owe(WORK_ASK_STOP, try_id.0.to_stored().to_vec()) } else { batch })
}
