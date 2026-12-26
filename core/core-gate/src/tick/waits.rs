//! Steps 4 and 5 of the tick: waits that wake on their signal, and claims whose lease ran out
//! (DESIGN.md 3.15; step 3, 1.14 rows "wake", "reclaim", "mark unconfirmed", "settle"; RN-4,
//! RN-5, RN-8, RN-12, RN-13; ST-8).

use super::due::run_here;
use super::{CoreCommit, Pass, VERB_TICK, land};
use crate::Gate;
use core_grant::{GrantId, GrantState};
use core_machine::MachineId;
use core_run::{TryId, TryRow, TryState};
use core_rows::store::{Batch, Op};
use core_store::FeedPage;

/// The Gate's own reader of the Store's feed, for the waits (ST-8: a cursor per reader).
pub(crate) const FEED_READER: &[u8] = b"gate.tick.waits";

/// At most this many entries of the feed are read in one tick (a page ends at the end of a commit).
// Row m3-notes-reads-flat-in-old-vault: sixteen pages of 256 in one tick, acknowledged by ONE commit. A tick's cost
// behind a fill was the acknowledging commit (5 to 10 ms) for each page of 256 entries (about six commits of
// notes.create) and its look (1 to 1.5 ms): a reader that read one such page a tick fell behind a fill of 50 notes
// a line and paid the backlog off for seconds after it, in each line a caller sent meanwhile. A page of 4096
// entries keeps up with such a fill, and a reader at rest reads only the few new entries of a tick as before.
pub(super) const FEED_PAGE: usize = 4096;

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
    let eligible = gate.may_act_now(pass.times, None).is_ok();
    crate::effect::duplex::sweep_sockets(gate, Some(pass.times.authority.0));
    if eligible && (!gate.sessions.recovered
        || !gate.sessions.named.is_empty()
        || !gate.sessions.duplex.is_empty())
    {
        if pass.take() {
            for result in gate.pump_named(pass.times) {
                match result {
                    Ok(receipt) => pass.receipt(receipt),
                    Err(r) => pass.refuse(r),
                }
            }
            for result in crate::effect::duplex::pump(gate, pass.times) {
                match result {
                    Ok(receipt) => pass.receipt(receipt),
                    Err(r) => pass.refuse(r),
                }
            }
        }
        crate::effect::duplex::sweep_sockets(gate, Some(pass.times.authority.0));
        pass.report.more |=
            !gate.sessions.named.is_empty() || !gate.sessions.duplex.is_empty();
    }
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
    wake_from(gate, pass, page, eligible);
}

fn wake_from(gate: &mut Gate, pass: &mut Pass<'_>, page: FeedPage, eligible: bool) {
    let view = gate.store.snapshot();
    // Row m3-notes-reads-flat-in-old-vault: the entries an earlier tick looked through whole are not looked at again
    // (a wait wakes only on a change after the commit that wrote its own row, so none of them wakes one now that it
    // did not wake then); a tick costs the entries that are new, not the page left behind the cursor.
    let looked = gate.waits_looked_through;
    let entries: Vec<core_rows::store::FeedEntry> = page.items.iter().filter(|i| i.entry.seq > looked).map(|i| i.entry.clone()).collect();
    let newest = page.items.iter().map(|i| i.entry.seq).max();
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
    // Run's `waking_by_commit` is the one filter: it wakes a wait only on a change that landed after
    // the commit that wrote the wait's own row, read from the Store's whole view. A row written
    // before the try parked on it (a job's held act: the hold's commit, then the park) is not its
    // release, also when the park lies beyond a capped page of the feed.
    for (try_id, signal) in core_run::waking_by_commit(&view, &entries, pass.now()) {
        // Unrelated local feed pages can drain, but a signal cannot be
        // acknowledged until the holder is allowed to wake.
        if !eligible || !pass.take() {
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
    // Need C-3: a page of the Gate's own receipts moves a cursor idle for longer than the feed is kept.
    // Every row of a receipt is the Gate's own, the head and lines of an arrival's receipt too (q20: with those
    // counted as news, two joined machines with no writer fed each other's readers through the path). A FULL page of
    // them (more waits behind it) is passed, as Hear passes one: one commit for a full page cannot feed itself.
    // An access record that left is the Gate's own as well (`standing_access::is_own`).
    let more = page.through < gate.seq();
    let only_own = page.items.iter().all(|i| super::standing_access::is_own(&i.entry)) && !more && !super::upkeep::idle_past_retention(gate, FEED_READER, pass.times.recording);
    if woke == 0 && (!whole || only_own) {
        if whole && let Some(newest) = newest {
            gate.waits_looked_through = gate.waits_looked_through.max(newest);
            gate.standing_access.looked_through(FEED_READER.to_vec(), page.through);
            gate.peer_receipt_lines.looked_through(FEED_READER.to_vec(), page.through);
        }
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
            // Row m3-notes-reads-flat-in-old-vault: a reader left behind the newest commit (a fill of many commits
            // between two turns) owes the next page at once, so the host ticks again before it sleeps and the
            // backlog is read while the door is idle, not one page at each line a caller sends.
            if more {
                pass.report.more = true;
            }
        }
        Err(r) => pass.refuse(r),
    }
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

/// The open tries of this machine, as stored: read through Run's index of open tries.
pub(super) fn tries_here(gate: &Gate) -> Vec<TryRow> {
    let me = MachineId(gate.machine);
    core_run::open_tries(&gate.store.snapshot()).into_iter().filter(|tr| tr.machine() == me).collect()
}

/// Step 5. First, the open tries whose Grant was taken back are closed as revoked
/// (`grants_rechecked`): before anything else of this step, so that at a reopen a try of an earlier
/// process under a Grant taken back ends as revoked and not as lapsed or unconfirmed, and the
/// Schedule is answered for them in this same tick (`due::answer_started`: a revoked claimed or
/// parked try owes no stop, so nothing else would bring the host back before its due row's answer).
/// Then Run's moves for claims that lapsed: the tries of an earlier process (`earlier_boots`), and
/// a claimed or running try whose lease ran out by this machine's clock, reclaimed (closed as
/// lapsed) when its kind may be taken again or it never started, and marked unconfirmed otherwise
/// (RN-4, RN-5, run-2). An unconfirmed try has no lease, so it is never picked up here again: "an
/// attempt nobody can confirm is never started again by itself". Then the tries of a fence that no
/// longer stands here are stood down (RN-12).
pub(super) fn lapsed_claims(gate: &mut Gate, pass: &mut Pass<'_>) {
    let now = pass.now();
    let open: Vec<TryRow> = tries_here(gate).into_iter().filter(|tr| tr.state().is_open()).collect();
    if !grants_rechecked(gate, pass, &open).is_empty() {
        super::due::answer_started(gate, pass);
    }
    // Stand down tries whose fence already lost to a higher fence (RN-12) before `earlier_boots`
    // and `lease_over` so a returning peer closes obsolete tries cleanly as `ClosedAs::StoodDown`.
    stand_down(gate, pass, now);
    if gate.may_act_now(pass.times, None).is_err() {
        return;
    }
    earlier_boots(gate, pass);
    // A send its port runs beside the loop is live while the far side has not answered: its try is the effect step's.
    let beside = crate::effect::beside_now(gate);
    let lapsed: Vec<TryId> = tries_here(gate)
        .iter()
        .filter(|tr| tr.state().is_open() && tr.lease_end().is_some_and(|end| end <= now) && !beside.contains(&tr.work()))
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
}

/// The recheck of the Grants alone, for `open` (`tick::recheck_grants`), which runs it before Run's
/// recovery of an earlier process's tries: a try under a Grant taken back ends as revoked, where
/// the recovery would close it as lapsed or mark it unconfirmed, and the recheck looks at neither.
pub(super) fn recheck_grants(gate: &mut Gate, pass: &mut Pass<'_>) {
    let open: Vec<TryRow> = tries_here(gate).into_iter().filter(|tr| tr.state().is_open()).collect();
    grants_rechecked(gate, pass, &open);
}

/// The ruling "a Grant taken back ends a reserved job and a running job" (RN-10: who the starter
/// is was proved once; whether the Grant stands is live). For every claimed, running or parked try
/// of this machine whose record names a Grant, the Gate looks the Grant up and hands Run's
/// `grant_rechecked` the answer: while it stands nothing changes; taken back, the try is closed as
/// revoked in a commit of its own (a stop is asked of a running one, `owed::stops_asked`; the held
/// act of a parked one is dropped with it). Gives the tries it closed. A Grant that ran out by time is no take-back: its try goes on (RN-16 lands
/// the result under the Owner who gave it). The tries of the Run kind `gate.send` are G7-effect's,
/// which looks their Grants up again before each send and ends the intent with the try.
fn grants_rechecked(gate: &mut Gate, pass: &mut Pass<'_>, open: &[TryRow]) -> Vec<TryId> {
    let mut revoked = Vec::new();
    for tr in open {
        let Some(grant) = tr.record().grant.map(GrantId) else { continue };
        if !matches!(tr.state(), TryState::Claimed | TryState::Running | TryState::Parked) || grant_stands(&gate.folded.grant, &grant) {
            continue;
        }
        let view = gate.store.snapshot();
        if core_run::read_work(&view, tr.work()).is_some_and(|w| w.kind().name == crate::effect::rows::KIND_SEND_WORK) {
            continue;
        }
        if !pass.take() {
            break;
        }
        // Read before the revoke lands: Run drops a parked try's wait with the try.
        let held = held_act_of(&view, tr);
        drop(view);
        if !revoke_try(gate, pass, tr) {
            continue;
        }
        revoked.push(tr.id());
        if let Some(held) = held {
            // The act goes with the try: dropped with Run's word, its ask withdrawn by
            // Check-in, so nobody is asked about an act that can no longer run.
            match crate::call::drop_held_clearing(gate, held, core_run::words::GRANT_GONE, Vec::new(), pass.times) {
                Ok(receipt) => pass.receipt(receipt),
                Err(r) if r.word == crate::words::HELD_ACT_GONE => {}
                Err(r) => pass.refuse(r),
            }
        }
    }
    revoked
}

/// The held act a parked firing's try waits on (`due::fire_one` parks it on the held row), if the
/// try is parked on one.
fn held_act_of(view: &dyn core_rows::store::View, tr: &TryRow) -> Option<crate::types::HeldId> {
    if tr.state() != TryState::Parked {
        return None;
    }
    let core_run::WaitFor::Row(key) = core_run::read_wait(view, tr.id())?.waits_for else { return None };
    core_base::fingerprint::Id::from_stored(&key.key).map(crate::types::HeldId).filter(|h| crate::call::held_key(h) == key)
}

/// True when the firing `work` may not go on: its latest try was closed as revoked, or the Grant
/// its record names was taken back since (the tick's steps run the settled asks before this
/// step's recheck, so a go and a take-back that land between two ticks meet here first). What
/// `markers::settle_one` asks before it resumes a firing's held act. Need G22: also true when the person who armed
/// the firing's row may no longer have it fire, or its job's switch is off where it fires (`due::held_firing_may_go`).
pub(super) fn firing_revoked(gate: &Gate, work: core_run::WorkId, times: crate::types::Times) -> bool {
    let view = gate.store.snapshot();
    let Some(tr) = core_run::read_work(&view, work).and_then(|w| w.latest().map(|t| t.id)).and_then(|t| core_run::read_try(&view, t)) else {
        return false;
    };
    tr.closed_as() == Some(&core_run::ClosedAs::Revoked)
        || tr.record().grant.is_some_and(|grant| !grant_stands(&gate.folded.grant, &GrantId(grant)))
        || !super::due::held_firing_may_go(gate, work, times)
}

/// Why the firing `work` may not run its body again, if it may not, in Run's words: the ruling's
/// check ([`firing_revoked`]), then Run's own fence for a try that may be parked
/// (`core_run::latest_try_stands`, RN-3). What `markers::inner_acts_decided` asks before a waiting
/// act's body runs again.
pub(super) fn firing_stopped(gate: &Gate, work: core_run::WorkId, times: crate::types::Times) -> Option<core_base::register::Name> {
    if firing_revoked(gate, work, times) {
        return Some(core_run::words::GRANT_GONE);
    }
    core_run::latest_try_stands(&gate.store.snapshot(), core_machine::MachineId(gate.machine), work).err().map(|r| r.word)
}

/// The ruling's own end of one try whose Grant was taken back: Run's `grant_rechecked` closes it
/// as REVOKED, in a commit of the try's own; then the rows the view served the try are dropped, as
/// after every close (`due::drop_served_of`: nothing reads them any more). True when the revoke
/// landed.
fn revoke_try(gate: &mut Gate, pass: &mut Pass<'_>, tr: &TryRow) -> bool {
    let batch = core_run::grant_rechecked(&gate.store.snapshot(), &run_here(gate, pass.now()), tr.id(), false);
    match batch.and_then(|batch| land(gate, CoreCommit::new(gate, core_run::KIND_TRY, &tr.id().0.to_stored()).batch(batch), pass.times)) {
        Ok(done) => {
            pass.landed(done);
            super::due::drop_served_of(gate, pass, tr.id());
            true
        }
        Err(r) => {
            pass.refuse(r);
            false
        }
    }
}

/// The ruling's own end of one firing whose armer's Grant was taken back: the work's latest try is
/// closed as REVOKED ([`revoke_try`], as [`grants_rechecked`] does for every open try). A try that
/// is closed already needs nothing.
pub(super) fn revoke_firing(gate: &mut Gate, pass: &mut Pass<'_>, work: core_run::WorkId) {
    let view = gate.store.snapshot();
    let Some(tr) = core_run::read_work(&view, work).and_then(|w| w.latest().map(|t| t.id)).and_then(|t| core_run::read_try(&view, t)) else {
        return;
    };
    drop(view);
    if tr.state() != TryState::Closed {
        revoke_try(gate, pass, &tr);
    }
}

/// False once the Grant was ended by anything but time: taken back, given up by its holder, or
/// reached by the end of another Grant (Grant's `end_of` keeps the cause of each end, so a Grant
/// taken back before its end by time still reads as taken back after that time has passed). A
/// Grant that ran out by time is no take-back: the open work goes on (RN-16). A Grant that still
/// stands and one this machine's fold does not hold count as standing here.
fn grant_stands(part: &core_grant::GrantPart, grant: &GrantId) -> bool {
    match part.end_of(grant) {
        Some(ended) => ended.cause == core_grant::EndCause::RanOut,
        // An own-data Grant keeps no cause of its end: ended, it ends the open work.
        None => part.own_data_grant(grant).is_none_or(|(_, state)| state != GrantState::Ended),
    }
}

/// RN-9 at the first tick after an `open`: every claimed or running try of this machine held by
/// an earlier process ends as Run's `after_restart` says (closed as lapsed when its kind may be
/// taken again, so the Schedule fires the occurrence again after its back-off; unconfirmed when
/// it may not), without waiting for its lease. The tries of the Run kind `gate.send` are
/// G7-effect's, which settles them itself.
// A sole Home may have no exchange. On a reconnected copy this also retries any
// earlier-boot commits left over from recovery under the barrier.
fn earlier_boots(gate: &mut Gate, pass: &mut Pass<'_>) {
    let here = run_here(gate, pass.now());
    let view = gate.store.snapshot();
    let send_kind = crate::effect::rows::KIND_SEND_WORK;
    let ended: Vec<(TryId, Batch)> = core_run::recover_after_restart(&view, &here, gate.boot)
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
