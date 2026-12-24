//! The tick's half of an erase (step 3, 1.5, the rows after the purge; ME-5, ME-6, ME-12; step 2,
//! seam 8: "Memory says what must go, the Store destroys, Replica carries the erase on and says who
//! holds it, Secret retires the keys, the Gate puts it together", CHOICE C30).
//!
//! The purge (`markers::erase_purges`) owes two markers in its commit. They are drained here in
//! the order G7-receive's notes give, `carry_erase`, then `sweep_done`, then the confirmations:
//! 1. `memory.erase.carry` ([`carry_erases`]): Replica's `who_else_holds` and `carry_erase` (the
//!    carrier's record, whom it waits for, this machine included); the erase marks sent to every
//!    other machine that has not confirmed, through the path port; once this machine has swept,
//!    Memory's case folded one confirmation per commit (`next_memory_confirmation`); the marker
//!    cleared once Replica's record is complete and Memory says "complete in the vault".
//! 2. `memory.erase.sweep` ([`arm_sweeps`]): "the core, at `tick` (a Schedule row, taken as a
//!    Run)". The drain arms a one-time due row of [`JOB_ERASE_SWEEP`] about the erase; the due
//!    step claims and runs it; its move ([`sweep`]) compacts the Store's log, then lands
//!    `sweep_done` and this machine's confirmation (`confirm_here`) and clears the marker.

use super::due::{CoreMove, arm_once, marker_of, row_key_of, subject_of};
use super::{CoreCommit, Pass, land};
use crate::types::Times;
use crate::Gate;
use core_machine::MachineId;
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
    send_marks(gate, pass, &asked, this, units);
    // 2. Memory's case, one confirmation per commit, once this machine has swept (Memory refuses a
    //    confirmation before its own sweep).
    if stage_of(gate, &asked).is_some_and(|s| s != S::ErasedSweepOwed && s != S::EraseBegun) {
        loop {
            let next = core_replica::next_memory_confirmation(&gate.store.snapshot(), &writer(gate, pass.times), &asked)?;
            let Some(batch) = next else { break };
            let c = CoreCommit::new(gate, core_memory::words::WORK_ERASE_CARRY, &marker.key).batch(batch);
            pass.landed(land(gate, c, pass.times)?);
            // A confirmation folded into Memory's case is work this pass did, as the record above is.
            pass.drained(1);
        }
    }
    // 3. Complete in the vault: every machine that held the bytes has confirmed (ME-6).
    let progress = core_replica::carry_progress(&gate.store.snapshot(), &asked);
    let complete = progress.is_some_and(|p| p.complete)
        && stage_of(gate, &asked).is_some_and(|s| matches!(s, S::ErasedCompleteInVault | S::ErasedClosedWithRemovedMachine));
    if !complete {
        return Ok(false);
    }
    let c = CoreCommit::new(gate, core_memory::words::WORK_ERASE_CARRY, &marker.key).clear(marker.clone());
    pass.landed(land(gate, c, pass.times)?);
    Ok(true)
}

/// True when a carried erase has a confirmation for Memory's case to fold now, or is complete and
/// its marker is to be cleared (for `Gate::owes_work`; a carry that waits for other machines is
/// not work owed now).
pub(super) fn confirmations_to_fold(gate: &Gate) -> bool {
    let view = gate.store.snapshot();
    let cx = writer(gate, Times { recording: Moment(0), authority: Moment(0) });
    gate.store.markers(&core_memory::words::WORK_ERASE_CARRY).into_iter().any(|m| {
        let Ok(asked) = row_key_of(&m) else { return false };
        match core_memory::erase_case(&view, &asked).map(|(stage, _)| stage) {
            Some(S::ErasedCompleteInVault | S::ErasedClosedWithRemovedMachine) => {
                core_replica::carry_progress(&view, &asked).is_some_and(|p| p.complete)
            }
            Some(S::ErasedCompleteOnMachine) => core_replica::next_memory_confirmation(&view, &cx, &asked).is_ok_and(|b| b.is_some()),
            _ => false,
        }
    })
}

/// The erase marks sent to each machine Replica's record waits for that has not confirmed. No
/// path, or a peer that cannot be reached: the report says so, and the next tick sends again
/// (the marker stays until every machine has confirmed).
// TRIAL[gate-j2-4]: Replica's `carry_erase` gives the marks and says nothing of when to send them again; Replica's retry job (`retry_exchange`) sends `units_for(peer)`, not an erase's marks; built: the marks sent again at every tick while the marker stays.
fn send_marks(gate: &mut Gate, pass: &mut Pass<'_>, asked: &RowKey, this: MachineId, units: Vec<core_replica::Unit>) {
    if units.is_empty() {
        return;
    }
    let Some(progress) = core_replica::carry_progress(&gate.store.snapshot(), asked) else { return };
    let owed: Vec<MachineId> = progress.holders.iter().filter(|m| **m != this && !progress.confirmed.contains(m)).copied().collect();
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

/// Every marker of `memory.erase.sweep`: a one-time due row of the sweep armed about it, due now,
/// unless one is armed already. The marker stays: it is the record of the work, and the sweep's
/// move clears it.
pub(super) fn arm_sweeps(gate: &mut Gate, pass: &mut Pass<'_>) {
    for marker in gate.store.markers(&core_memory::words::WORK_ERASE_SWEEP) {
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

/// The sweep job's move. The old carriers of the bytes on this machine are the Store's log
/// records written before the purge: the log is compacted (not a commit), then one commit lands
/// Memory's `sweep_done` ("erased, complete on this machine", the second receipt), this machine's
/// confirmation, and the marker's clear. A sweep found done already (a next try after a crash)
/// writes the confirmation if it is missing and clears the marker.
// TRIAL[gate-j2-5]: no notion names the "old carriers" of an erase on one machine (step 3, 1.5: "the list of old carriers still to sweep"; Memory's case holds no such list); built: the Store's log, compacted at the sweep whatever its size.
pub(super) fn sweep(gate: &mut Gate, item: &DueItem, times: Times) -> Result<CoreMove, Refusal> {
    let Some(marker) = marker_of(gate, &core_memory::words::WORK_ERASE_SWEEP, item.key.subject) else {
        // Nothing owed: the marker was cleared by an earlier try.
        return Ok(CoreMove::default());
    };
    let asked = row_key_of(&marker)?;
    let stage = stage_of(gate, &asked).ok_or_else(|| Refusal::new(core_memory::words::NO_SUCH_ERASE, "no erase was begun for the swept row"))?;
    if stage == S::EraseBegun {
        return Err(Refusal::new(core_memory::words::NO_SUCH_ERASE, "the erase is not purged yet; nothing is swept before the purge"));
    }
    let this = MachineId(gate.machine);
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
    let kept = crate::effect::drop_kept_of_row(&gate.store.snapshot(), &asked);
    if !kept.is_empty() {
        land(gate, CoreCommit::new(gate, JOB_ERASE_SWEEP, &marker.key).batch(kept), times)?;
    }
    // The audit's H14: the hooks' notes and the kept answer of every act that READ a row this erase reached leave
    // too, found by the erased keys their measurement rows name, in a commit of its own before the compaction.
    let now = gate.store.snapshot();
    let reached: Vec<RowKey> = core_memory::erase_case(&now, &asked).map(|(_, case)| case.reach.into_iter().collect()).unwrap_or_default();
    let all_erased = [std::slice::from_ref(&asked), &reached[..]].concat();
    let read = crate::call::drop_kept_of_rows_read(&now, &all_erased)
        .and(crate::commit::run_measure::sweep_erased_or_redacted(&now, &all_erased));
    drop(now);
    if !read.is_empty() {
        land(gate, CoreCommit::new(gate, JOB_ERASE_SWEEP, &marker.key).batch(read), times)?;
    }
    // The log is compacted BEFORE a refused drop is answered: this erase's old carriers leave at this tick, also
    // while an act bound to another row will not drop. The sweep is not written done until every drop landed.
    if stage == S::ErasedSweepOwed {
        crate::commit::compact_leaving_no_older(gate)?;
    }
    fills_dropped?;
    let mut batch = core_rows::store::Batch::new();
    if stage == S::ErasedSweepOwed {
        batch = core_memory::sweep_done(&gate.store.snapshot(), &writer(gate, times), &asked)?;
    }
    batch = batch.and(core_replica::confirm_here(&gate.store.snapshot(), &asked, this, times.recording));
    Ok(CoreMove { batch, acts: Vec::new(), clear: vec![marker] })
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
