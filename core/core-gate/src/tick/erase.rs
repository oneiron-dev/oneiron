//! The tick's half of an erase (step 3, 1.5, the rows after the purge; ME-5, ME-6, ME-12; step 2,
//! seam 8: "Memory says what must go, the Store destroys, Replica carries the erase on and says who
//! holds it, Secret retires the keys, the Gate puts it together", CHOICE C30).
//!
//! The purge (`markers::erase_purges`) owes two markers in its commit. They are drained here in
//! the order G7-receive's notes give, `carry_erase`, then `sweep_done`, then the confirmations:
//! 1. `memory.erase.carry` ([`carry_erases`]): Replica's `who_else_holds` and `carry_erase` (the
//!    carrier's record, whom it waits for, this machine included); the erase marks sent to every
//!    other machine that has not confirmed, through the path port; once this machine has swept,
//!    Memory folds confirmations and closes with the missing holders named if all were removed.
//! 2. `memory.erase.sweep` and `memory.erase.sweep_arrived`: the tick arms a one-time
//!    [`JOB_ERASE_SWEEP`] about the erase. Its move scrubs the Store, then records the sweep,
//!    confirms here (if joined) and clears the marker in one commit.

use super::due::{CoreMove, arm_once, marker_of, row_key_of, subject_of};
use super::{CoreCommit, Pass, land};
use crate::types::Times;
use crate::Gate;
use core_machine::{MachineId, MachineStanding};
use core_memory::words::{WORK_ERASE_SWEEP, WORK_ERASE_SWEEP_ARRIVED};
use core_memory::PresenceState as S;
use core_base::register::{Name, Refusal};
use core_schedule::DueItem;
use core_rows::scope::Moment;
use core_rows::store::{Marker, RowKey, View};
use std::collections::BTreeSet;

/// Memory's sweep of the old carriers, as a job of the core (Memory sits below Schedule and
/// declares none: memory-7).
pub(crate) const JOB_ERASE_SWEEP: Name = Name::new("memory.erase_sweep");

/// The writer of the core's own upkeep of an erase (Memory's `WriteContext`).
// TRIAL[gate-g7-tick-5]: Memory's writer has the classes human, agent and outside, none for the core's own upkeep; the sweep and the confirmations are written by this machine as `Outside`, as the purge is.
fn writer(gate: &Gate, times: Times) -> core_rows::memory::WriteContext {
    core_rows::memory::WriteContext {
        writer: core_rows::memory::Writer { id: gate.machine, class: core_rows::memory::WriterClass::Outside },
        at: times.recording,
    }
}

fn stage_of(gate: &Gate, asked: &RowKey) -> Option<S> {
    core_memory::erase_case(&gate.store.snapshot(), asked).map(|(stage, _)| stage)
}

/// Drops held/waiting acts bound to erased or redacted rows with `gate.in_erase_sweep` raised so
/// their commits draw from the Store's reserve at a full place.
fn drop_acts_during_sweep(
    gate: &mut Gate,
    times: Times,
) -> Result<Vec<crate::types::Receipt>, Refusal> {
    let was = gate.in_erase_sweep;
    gate.in_erase_sweep = true;
    let done = crate::call::drop_acts_of_rows_gone(gate, times);
    gate.in_erase_sweep = was;
    done
}

// ---------------------------------------------------------------------------------------------
// memory.erase.carry
// ---------------------------------------------------------------------------------------------

/// Every marker of `memory.erase.carry`, one step of the budget each.
pub(super) fn carry_erases(gate: &mut Gate, pass: &mut Pass<'_>) {
    for marker in gate.store.markers(&core_memory::words::WORK_ERASE_CARRY) {
        if !pass.take() {
            return;
        }
        match carry_one(gate, &marker, pass) {
            Ok(true) => pass.drained(1),
            Ok(false) => {}
            Err(r) => pass.refuse(r),
        }
    }
}

/// One erase carried on. True when it is complete in the vault and its marker was cleared.
fn carry_one(gate: &mut Gate, marker: &Marker, pass: &mut Pass<'_>) -> Result<bool, Refusal> {
    let asked = row_key_of(marker)?;
    let this = MachineId(gate.machine);
    let now = pass.times.recording;
    // 1. The carrier's record and the marks to send.
    let view = gate.store.snapshot();
    let place = view.get(&core_memory::mark_key_of(&asked)).map_or_else(crate::open::vault_place, |r| r.place);
    // TRIAL[gate-j2-2]: no port says which machines can be reached now (Replica's `reachable`); built: none, so every other machine of the vault is "unknown" and must confirm (ME-6: "a machine that cannot be reached counts as unknown"); a send that fails says so.
    // TRIAL[gate-j2-3]: no notion keeps the count of saved copies (checkpoints, backups) the statement and the carrier's record need; built: none.
    let who = core_replica::who_else_holds(&view, this, &gate.folded.machine, &place, &BTreeSet::new(), 0);
    let carried = core_replica::carry_erase(&view, &marker.key, &who, this, now);
    drop(view);
    let (units, record) = match carried {
        Ok(carried) => carried,
        // A copy that has not joined carries nothing on until it joins; the marker stays.
        Err(r) if r.word == core_replica::copies::words::WAITS_FOR_JOIN => return Ok(false),
        Err(r) => return Err(r),
    };
    if !record.is_empty() {
        let c = CoreCommit::new(gate, core_memory::words::WORK_ERASE_CARRY, &marker.key).batch(record);
        pass.landed(land(gate, c, pass.times)?);
        // The record is work this pass did: a tick that only carries an erase on is not quiet.
        pass.drained(1);
    }
    let Some(facts) = holder_facts(gate, &asked) else {
        return Ok(false);
    };
    send_marks(gate, pass, &facts, this, units);
    // The holder list is frozen. Only Memory's case changes between these steps.
    let cx = writer(gate, pass.times);
    loop {
        let view = gate.store.snapshot();
        let step = core_memory::carry_step(&view, &cx, marker, &facts)?;
        let clear = step.done && accounted_for(&facts);
        if !clear && step.batch.is_empty() {
            return Ok(false);
        }
        let mut c = CoreCommit::new(gate, marker.work.clone(), &marker.key).batch(step.batch);
        if clear {
            c = c.clear(marker.clone());
        }
        pass.landed(land(gate, c, pass.times)?);
        if clear {
            return Ok(true);
        }
        pass.drained(1);
    }
}

/// A holder absent from this fold is unknown, not proved removed.
fn holder_facts(gate: &Gate, asked: &RowKey) -> Option<core_memory::HolderFacts> {
    let machines = &gate.folded.machine;
    let removed = machines
        .all_machines()
        .into_iter()
        .filter(|m| machines.record(m).is_some_and(|r| r.standing == MachineStanding::Removed))
        .collect();
    core_replica::holder_facts(&gate.store.snapshot(), asked, &removed)
}

/// Even a terminal mark may have arrived from a peer. Check our own frozen list and proofs.
fn accounted_for(facts: &core_memory::HolderFacts) -> bool {
    facts.held_by.difference(&facts.confirmed).all(|m| facts.removed.contains(m))
}

/// A tick can fold a confirmation, close with proved removals or clear a finished carry.
/// Waiting for another machine alone is not work owed now.
pub(super) fn confirmations_to_fold(gate: &Gate) -> bool {
    let view = gate.store.snapshot();
    let cx = writer(gate, Times { recording: Moment(0), authority: Moment(0) });
    gate.store.markers(&core_memory::words::WORK_ERASE_CARRY).into_iter().any(|marker| {
        let Ok(asked) = row_key_of(&marker) else { return false };
        let Some(facts) = holder_facts(gate, &asked) else { return false };
        core_memory::carry_step(&view, &cx, &marker, &facts)
            .is_ok_and(|step| !step.batch.is_empty() || (step.done && accounted_for(&facts)))
    })
}

/// The erase marks sent to each machine Replica's record waits for that has not confirmed. No
/// path, or a peer that cannot be reached: the report says so, and the next tick sends again
/// (the marker stays until every holder is accounted for).
// TRIAL[gate-j2-4]: Replica's `carry_erase` gives the marks and says nothing of when to send them again; Replica's retry job (`retry_exchange`) sends `units_for(peer)`, not an erase's marks; built: the marks sent again at every tick while the marker stays.
fn send_marks(
    gate: &mut Gate,
    pass: &mut Pass<'_>,
    facts: &core_memory::HolderFacts,
    this: MachineId,
    units: Vec<core_replica::Unit>,
) {
    if units.is_empty() {
        return;
    }
    let owed: Vec<_> = facts.held_by.difference(&facts.confirmed)
        .filter(|m| **m != this.0 && !facts.removed.contains(*m))
        .copied()
        .map(MachineId)
        .collect();
    if owed.is_empty() {
        return;
    }
    // The marks leave the machine: the commits of plain reads that wait go to the disk first, or none is sent.
    if let Err(r) = gate.drain_waiting() {
        pass.refuse(r);
        return;
    }
    let encoded: Vec<Vec<u8>> = units.iter().map(core_replica::encode).collect();
    let Some(path) = gate.ports.path.as_mut() else {
        pass.refuse(Refusal::new(core_replica::words::PEER_UNREACHABLE, "an erase waits for other machines and this machine has no path to them"));
        return;
    };
    for peer in owed {
        if let Err(r) = path.send(this, peer, encoded.clone()) {
            pass.refuse(r);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// memory.erase.sweep
// ---------------------------------------------------------------------------------------------

/// A reached row's mark can arrive before the asked row's mark. As in Memory's
/// `Needs::AskedRowsMark`, leave its marker pending without scheduling a busy loop.
fn ready(view: &dyn View, marker: &Marker) -> bool {
    marker.work == WORK_ERASE_SWEEP || row_key_of(marker).is_ok_and(|asked| {
        matches!(core_memory::mark_of(view, &asked), Some(core_memory::Mark::Erased { .. }))
    })
}

pub(super) fn sweep_unarmed(view: &core_store::Snapshot) -> bool {
    [WORK_ERASE_SWEEP, WORK_ERASE_SWEEP_ARRIVED].iter().any(|work| {
        view.markers(work).into_iter().any(|marker| {
            let subject = Some(subject_of(&marker.key));
            let key = core_schedule::DueKey::new(JOB_ERASE_SWEEP, subject);
            ready(view, &marker) && view.get(&key.row_key()).is_none()
        })
    })
}

/// Local and arrived debt for the same erase share one due row. The sweep clears
/// the markers, not the arming commit.
pub(super) fn arm_sweeps(gate: &mut Gate, pass: &mut Pass<'_>, work: &Name) {
    let view = gate.store.snapshot();
    for marker in view.markers(work) {
        if !ready(&view, &marker) {
            continue;
        }
        let armed = match arm_once(gate, pass, &JOB_ERASE_SWEEP, subject_of(&marker.key), pass.times.authority) {
            Ok(Some(batch)) => batch,
            Ok(None) => continue,
            Err(r) => {
                pass.refuse(r);
                continue;
            }
        };
        if !pass.take() {
            return;
        }
        let c = CoreCommit::new(gate, JOB_ERASE_SWEEP, &marker.key).batch(armed);
        match land(gate, c, pass.times) {
            Ok(done) => {
                pass.landed(done);
                // Arming the sweep is work this pass did: the sweep itself runs at the next step.
                pass.drained(1);
            }
            Err(r) => pass.refuse(r),
        }
    }
}

/// The travelling case need not list rows derived only on this receiver. Their
/// marks name the same erase, even after the arrival took their lineage out.
fn swept_rows(view: &dyn View, asked: &RowKey, arrived: bool) -> Vec<RowKey> {
    let mut rows = BTreeSet::from([asked.clone()]);
    if let Some((_, case)) = core_memory::erase_case(view, asked) {
        rows.extend(case.reach);
    }
    if arrived {
        let table = core_memory::shapes::TABLE_MARK;
        for (key, row) in view.scan(&table, &[]) {
            if let Some(core_memory::Mark::Erased { case, .. }) = row.read::<core_memory::Mark>()
                && case == *asked
                && let Some(key) = core_memory::row_of_mark_key(&RowKey::new(table.clone(), key))
            {
                rows.insert(key);
            }
        }
    }
    rows.into_iter().collect()
}

/// The local marker advances the case; an arrived marker needs only the mark.
/// Both require the same destruction before this machine can confirm.
pub(super) fn sweep(gate: &mut Gate, item: &DueItem, times: Times) -> Result<CoreMove, Refusal> {
    let clear: Vec<_> = [WORK_ERASE_SWEEP, WORK_ERASE_SWEEP_ARRIVED]
        .iter()
        .filter_map(|work| marker_of(gate, work, item.key.subject))
        .collect();
    let Some(marker) = clear.first() else {
        return Ok(CoreMove::default());
    };
    let asked = row_key_of(marker)?;
    if marker.work == WORK_ERASE_SWEEP {
        match stage_of(gate, &asked) {
            None | Some(S::EraseBegun) => return Err(Refusal::new(
                core_memory::words::NO_SUCH_ERASE,
                "no purged erase for the swept row",
            )),
            _ => {}
        }
    }
    let arrived = clear.iter().any(|m| m.work == WORK_ERASE_SWEEP_ARRIVED);
    let all_erased = swept_rows(&gate.store.snapshot(), &asked, arrived);
    // Card T12: what the Gate kept of a send bound to the erased row (the request and the far side's answer on its
    // intents, the act's kept answer) leaves in a commit of its own BEFORE the log is compacted, so that the
    // compaction below drops the old carriers of these bytes with the erased row's.
    // The packs' need CHAN-R5: a held fill keeps its request, which was made from the row it is bound to. Those whose
    // row no longer stands end here, each in the commit of its own drop, before the log is compacted too. That
    // reaches every bound fill of the vault: a drop that refuses (a fill bound to ANOTHER row) is answered only
    // after this erase's own kept bytes have left and the log is compacted, and the sweep is then tried again at
    // the next tick.
    // The packs' need TAG-N8: the same for every held or waiting act whose request may have been made from a row
    // that was erased, whatever its body named.
    let fills_dropped = drop_acts_during_sweep(gate, times);
    let kept = crate::effect::drop_kept_of_rows(&gate.store.snapshot(), &all_erased);
    if !kept.is_empty() {
        land(gate, CoreCommit::new(gate, JOB_ERASE_SWEEP, &marker.key).batch(kept), times)?;
    }
    // The audit's H14: the hooks' notes and the kept answer of every act that READ a row this erase reached leave
    // too, found by the erased keys their measurement rows name, in a commit of its own before the compaction.
    let now = gate.store.snapshot();
    let read = crate::call::drop_kept_of_rows_read(&now, &all_erased)
        .and(crate::commit::run_measure::sweep_erased_or_redacted(&now, &all_erased));
    drop(now);
    if !read.is_empty() {
        land(gate, CoreCommit::new(gate, JOB_ERASE_SWEEP, &marker.key).batch(read), times)?;
    }
    // Scrub includes compaction. As before, destroy old carriers even if an unrelated
    // drop refused, but never record completion until every drop and the scrub succeeded.
    let scrubbed = gate.writer.handle.scrub()?;
    fills_dropped?;
    let left: Vec<_> = scrubbed.left.iter().map(|carrier| format!("{carrier:?}")).collect();
    let view = gate.store.snapshot();
    let step = core_memory::sweep_step_scrubbed(&view, &writer(gate, times), marker, &left)?;
    if !step.done {
        return Ok(CoreMove::default());
    }
    let here = core_replica::confirm_here(&view, &asked, MachineId(gate.machine), times.recording);
    Ok(CoreMove { batch: step.batch.and(here), acts: Vec::new(), clear })
}

// ---------------------------------------------------------------------------------------------
// gate.redaction_sweep
// ---------------------------------------------------------------------------------------------

/// The marker of `gate.redaction_sweep` (the fan-out's ruling REDACTION-SWEEP: "the commit of a redaction owes
/// the same sweep an erase does"): every held or waiting act that is bound to a row which no longer stands, or
/// whose request may have been made from a row that was redacted since, ends in the commit of its own drop; the
/// log is compacted, so the old carriers of what the Gate kept of them leave as they do after an erase; then the
/// marker is cleared. A drop that refuses keeps the marker: the sweep is tried again at the next tick. The kept
/// request and answer of every intent bound to the redacted row leave too (`effect::drop_kept_of_row`).
/// The same for what the Gate kept of an act that is DONE and had read the redacted row (the marker's key): its
/// measurement row, with the hooks' notes, and the answer kept for a repeat of its call leave in a commit of
/// their own before the compaction, as after an erase ([`crate::call::drop_kept_of_rows_read`]). The limit: an act
/// that read the row AFTER its redaction and before this sweep loses its kept answer too; a repeat of it is
/// answered "done, the answer is not kept".
pub(super) fn sweep_after_redactions(gate: &mut Gate, pass: &mut Pass<'_>) {
    let work = crate::kinds::WORK_REDACTION_SWEEP;
    let mut swept = Vec::new();
    for marker in gate.store.markers(&work) {
        if !pass.take() {
            break;
        }
        // As the erase's sweep: what the Gate kept of the row (the request and answer of an intent bound to it, the
        // kept answer of an act that read it) leaves BEFORE a refused drop is answered.
        let dropped = drop_acts_during_sweep(gate, pass.times);
        let kept = row_key_of(&marker).map_or(Ok(()), |redacted| {
            let sent = crate::effect::drop_kept_of_row(&gate.store.snapshot(), &redacted);
            if !sent.is_empty() {
                land(gate, CoreCommit::new(gate, work.clone(), &marker.key).batch(sent), pass.times)?;
            }
            let snap = gate.store.snapshot();
            let read = crate::call::drop_kept_of_rows_read(&snap, std::slice::from_ref(&redacted))
                .and(crate::commit::run_measure::sweep_erased_or_redacted(
                    &snap,
                    std::slice::from_ref(&redacted),
                ));
            if !read.is_empty() {
                land(gate, CoreCommit::new(gate, work.clone(), &marker.key).batch(read), pass.times)?;
            }
            Ok(())
        });
        swept.push((marker, dropped.and_then(|receipts| kept.map(|()| receipts))));
    }
    if swept.is_empty() {
        return;
    }
    // One compaction for every marker of this tick, also while a drop refuses; a marker is cleared after it.
    let compacted = crate::commit::compact_leaving_no_older(gate).map(|_| ());
    for (marker, dropped) in swept {
        let done = dropped.and_then(|receipts| {
            compacted.clone()?;
            Ok((receipts, land(gate, CoreCommit::new(gate, work.clone(), &marker.key).clear(marker.clone()), pass.times)?))
        });
        match done {
            Ok((receipts, done)) => {
                receipts.into_iter().for_each(|receipt| pass.receipt(receipt));
                pass.landed(done);
                pass.drained(1);
            }
            Err(r) => pass.refuse(r),
        }
    }
}
