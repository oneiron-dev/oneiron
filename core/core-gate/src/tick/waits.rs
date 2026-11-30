//! Steps 4 and 5 of the tick: waits that wake on their signal, and claims whose lease ran out
//! (DESIGN.md 3.15; step 3, 1.14 rows "wake", "reclaim", "mark unconfirmed", "settle"; RN-4,
//! RN-5, RN-8, RN-12, RN-13; ST-8).

use super::due::run_here;
use super::{CoreCommit, Pass, VERB_TICK, land};
use crate::Gate;
use core_grant::{GrantId, GrantState};
use core_machine::MachineId;
use core_run::{TryId, TryRow, TryState};
use core_rows::store::{Batch, Op, View};
use core_store::FeedPage;

/// The Gate's own reader of the Store's feed, for the waits (ST-8: a cursor per reader).
pub(crate) const FEED_READER: &[u8] = b"gate.tick.waits";

/// At most this many commits of the feed are read in one tick.
const FEED_PAGE: usize = 256;

/// Step 4. The feed since this reader's cursor goes to Run's `waking`; each try it names is woken
/// (`wake_held_by`: the wait marked used, so it wakes once, RN-8; the try is this process's worker's from then on) and the page is acknowledged in the same
/// commit. A reader with no cursor yet, or one in a gap (the feed was pruned past it, or a change
/// of the kinds known cut it, store-20), takes the newest state and resyncs to it.
///
/// A page is acknowledged only when every wake it gives was made: a page cut short by the budget
/// is read again next tick, and `waking` leaves out the waits already used. A page that holds only
/// the Gate's own receipts is not acknowledged by a commit of its own: that commit would write a
/// receipt, which the next tick would read, and the tick would feed itself.
// CHOICE[C60]: the Gate's reader takes each change at least once, or is told of a gap and resyncs.
pub(super) fn wake_waits(gate: &mut Gate, pass: &mut Pass<'_>) {
    let page = match gate.store.read_feed(FEED_READER, FEED_PAGE) {
        Ok(page) => page,
        Err(r) if r.word == core_rows::store::words::NO_CURSOR => return resync(gate, pass),
        Err(r) if r.word == core_rows::store::words::FEED_GAP => {
            // TRIAL[gate-g7-tick-11]: after a gap, a wait whose signal fell into the cut is not woken (Run's `waking` reads feed entries only); built: resync and go on, so such a try stays parked until its row changes again.
            pass.refuse(r);
            return resync(gate, pass);
        }
        Err(r) => return pass.refuse(r),
    };
    wake_from(gate, pass, page);
}

fn wake_from(gate: &mut Gate, pass: &mut Pass<'_>, page: FeedPage) {
    let view = gate.store.snapshot();
    let entries: Vec<core_rows::store::FeedEntry> = page.items.iter().map(|i| i.entry.clone()).collect();
    let here = run_here(gate, pass.now());
    let lease_ms = match super::lease_ms(gate) {
        Ok(ms) => ms,
        Err(r) => return pass.refuse(r),
    };
    // A woken try goes on with this process's worker, so the `after_restart` of this same tick
    // leaves it (gate G1 case 3: a held act goes on across a reopen).
    let worker = super::due::worker(gate);
    let mut batch = Batch::new();
    let mut woke = 0;
    let mut whole = true;
    for (try_id, signal) in core_run::waking(&view, &entries, pass.now()) {
        if !signalled_after_park(&entries, try_id, &signal) {
            continue;
        }
        if !pass.take() {
            whole = false;
            break;
        }
        match core_run::wake_held_by(&view, &here, try_id, &signal, lease_ms, worker) {
            Ok(b) => {
                batch = batch.and(b);
                woke += 1;
            }
            Err(r) => pass.refuse(r),
        }
    }
    drop(view);
    let only_own = page.items.iter().all(|i| i.entry.kind == crate::kinds::KIND_RECEIPT);
    if woke == 0 && (!whole || only_own) {
        return;
    }
    let mut c = CoreCommit::new(gate, VERB_TICK, FEED_READER).batch(batch);
    if whole {
        c.arrived.push(Op::Acknowledge { reader: FEED_READER.to_vec(), through: page.through, at: pass.times.recording });
    }
    match land(gate, c, pass.times) {
        Ok(done) => {
            pass.landed(done);
            pass.drained(woke);
        }
        Err(r) => pass.refuse(r),
    }
}

/// True when a feed entry that matches `signal` landed after the last commit of this page that
/// wrote the try's row (its park). Run's `waking` matches every entry of the page against the
/// waits as they stand now, so a row written in the same tick before the try parked on it (a
/// job's held act: the hold's commit, then the park) would wake the try at once. A due time, and
/// a try whose row this page does not hold, wake as `waking` says.
// TRIAL[gate-j2-15]: Run's `waking` does not compare an entry's commit with the commit of the wait it wakes; a signal written before the park woke the parked try in the same tick; built: the tick drops such a wake.
fn signalled_after_park(entries: &[core_rows::store::FeedEntry], try_id: TryId, signal: &core_run::WaitFor) -> bool {
    let try_row = core_run::try_key(try_id);
    let Some(parked) = entries.iter().filter(|e| e.key == try_row).map(|e| e.seq).max() else { return true };
    entries.iter().filter(|e| e.seq > parked).any(|e| match signal {
        core_run::WaitFor::Row(key) => &e.key == key,
        core_run::WaitFor::Kind(kind) => &e.kind == kind,
        _ => true,
    })
}

/// The reader's cursor put at the newest commit (ST-8, `Op::Resync`), in a commit of its own.
fn resync(gate: &mut Gate, pass: &mut Pass<'_>) {
    let through = gate.seq();
    let mut c = CoreCommit::new(gate, VERB_TICK, FEED_READER);
    c.arrived.push(Op::Resync { reader: FEED_READER.to_vec(), through, at: pass.times.recording });
    match land(gate, c, pass.times) {
        Ok(done) => pass.landed(done),
        Err(r) => pass.refuse(r),
    }
}

/// The tries of this machine, as stored.
pub(super) fn tries_here(gate: &Gate) -> Vec<TryRow> {
    let me = MachineId(gate.machine);
    gate.store
        .snapshot()
        .scan(&core_run::TABLE_TRY, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<TryRow>())
        .filter(|tr| tr.machine() == me)
        .collect()
}

/// Step 5. Run's moves for claims that lapsed: a claimed or running try whose lease ran out by
/// this machine's clock is reclaimed (closed as lapsed) when its kind may be taken again or it
/// never started, and marked unconfirmed otherwise (RN-4, RN-5, run-2). An unconfirmed try has
/// no lease, so it is never picked up here again: "an attempt nobody can confirm is never started
/// again by itself". Before them, the open tries whose Grant was taken back are closed as revoked
/// (`grants_rechecked`). Then the tries of a fence that no longer stands here are stood down (RN-12).
pub(super) fn lapsed_claims(gate: &mut Gate, pass: &mut Pass<'_>) {
    let now = pass.now();
    earlier_boots(gate, pass);
    let open: Vec<TryRow> = tries_here(gate).into_iter().filter(|tr| tr.state().is_open()).collect();
    let revoked = grants_rechecked(gate, pass, &open);
    let lapsed: Vec<TryId> = open
        .iter()
        .filter(|tr| !revoked.contains(&tr.id()) && tr.lease_end().is_some_and(|end| end <= now))
        .map(|tr| tr.id())
        .collect();
    for try_id in lapsed {
        if !pass.take() {
            return;
        }
        let here = run_here(gate, now);
        let lapsed = core_run::lease_over(&gate.store.snapshot(), &here, try_id);
        let batch = match lapsed {
            Ok((_, batch)) => batch,
            Err(r) => {
                pass.refuse(r);
                continue;
            }
        };
        let c = CoreCommit::new(gate, core_run::KIND_TRY, &try_id.0.to_stored()).batch(batch);
        match land(gate, c, pass.times) {
            Ok(done) => pass.landed(done),
            Err(r) => pass.refuse(r),
        }
    }
    stand_down(gate, pass, now);
}

/// The ruling "a Grant taken back ends a reserved job and a running job" (RN-10: who the starter
/// is was proved once; whether the Grant stands is live). For every claimed, running or parked try
/// of this machine whose record names a Grant, the Gate looks the Grant up and hands Run's
/// `grant_rechecked` the answer: while it stands nothing changes; taken back, the try is closed as
/// revoked in a commit of its own (a stop is asked of a running one, `owed::stops_asked`). Gives
/// the tries it closed. A Grant that ran out by time is no take-back: its try goes on (RN-16 lands
/// the result under the Owner who gave it). The tries of the Run kind `gate.send` are G7-effect's,
/// which looks their Grants up again before each send and ends the intent with the try.
fn grants_rechecked(gate: &mut Gate, pass: &mut Pass<'_>, open: &[TryRow]) -> Vec<TryId> {
    let now = pass.now();
    let mut revoked = Vec::new();
    for tr in open {
        let Some(grant) = tr.record().grant.map(GrantId) else { continue };
        if !matches!(tr.state(), TryState::Claimed | TryState::Running | TryState::Parked) || grant_stands(gate, &grant, now) {
            continue;
        }
        let view = gate.store.snapshot();
        if core_run::read_work(&view, tr.work()).is_some_and(|w| w.kind().name == crate::effect::rows::KIND_SEND_WORK) {
            continue;
        }
        if !pass.take() {
            break;
        }
        let here = run_here(gate, now);
        let batch = core_run::grant_rechecked(&view, &here, tr.id(), false);
        drop(view);
        match batch.and_then(|batch| land(gate, CoreCommit::new(gate, core_run::KIND_TRY, &tr.id().0.to_stored()).batch(batch), pass.times)) {
            Ok(done) => {
                pass.landed(done);
                revoked.push(tr.id());
            }
            Err(r) => pass.refuse(r),
        }
    }
    revoked
}

/// False once the Grant was taken back. A Grant that still stands, one that ended at its own end
/// by time, and one this machine's fold does not hold all count as standing here: only a take-back
/// stops work that is open.
fn grant_stands(gate: &Gate, grant: &GrantId, now: core_rows::scope::Moment) -> bool {
    let part = &gate.folded.grant;
    let found = part
        .grant(grant)
        .map(|(g, state)| (state, g.kind.ends()))
        .or_else(|| part.own_data_grant(grant).map(|(_, state)| (state, None)));
    !matches!(found, Some((GrantState::Ended, ends)) if !ends.is_some_and(|end| now >= end))
}

/// RN-9 at the first tick after an `open`: every claimed or running try of this machine held by
/// an earlier process ends as Run's `after_restart` says (closed as lapsed when its kind may be
/// taken again, so the Schedule fires the occurrence again after its back-off; unconfirmed when
/// it may not), without waiting for its lease. The tries of the Run kind `gate.send` are
/// G7-effect's, which settles them itself.
// TRIAL[gate-j2-11]: `open` does not call Run's `after_restart` (G6-open's notes ask it of `open`); built: the tick's lapsed step calls it, one commit per try.
fn earlier_boots(gate: &mut Gate, pass: &mut Pass<'_>) {
    let here = run_here(gate, pass.now());
    let view = gate.store.snapshot();
    let send_kind = crate::effect::rows::KIND_SEND_WORK;
    let ended: Vec<(TryId, Batch)> = core_run::after_restart(&view, &here, gate.boot)
        .into_iter()
        .filter(|(t, _)| {
            core_run::read_try(&view, *t)
                .and_then(|tr| core_run::read_work(&view, tr.work()))
                .is_none_or(|w| w.kind().name != send_kind)
        })
        .filter_map(|(t, r)| match r {
            Ok((_, batch)) => Some((t, batch)),
            Err(refusal) => {
                pass.refuse(refusal);
                None
            }
        })
        .collect();
    drop(view);
    for (try_id, batch) in ended {
        if !pass.take() {
            return;
        }
        let c = CoreCommit::new(gate, core_run::KIND_TRY, &try_id.0.to_stored()).batch(batch);
        match land(gate, c, pass.times) {
            Ok(done) => pass.landed(done),
            Err(r) => pass.refuse(r),
        }
    }
}

fn stand_down(gate: &mut Gate, pass: &mut Pass<'_>, now: core_rows::scope::Moment) {
    let stood_down = core_run::stood_down(&gate.store.snapshot(), MachineId(gate.machine));
    for try_id in stood_down {
        if !pass.take() {
            return;
        }
        let here = run_here(gate, now);
        let batch = match core_run::stand_down(&gate.store.snapshot(), &here, try_id) {
            Ok(batch) => batch,
            Err(r) => {
                pass.refuse(r);
                continue;
            }
        };
        let c = CoreCommit::new(gate, core_run::KIND_TRY, &try_id.0.to_stored()).batch(batch);
        match land(gate, c, pass.times) {
            Ok(done) => pass.landed(done),
            Err(r) => pass.refuse(r),
        }
    }
}
