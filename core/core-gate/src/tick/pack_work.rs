//! Need G4, the tick's step for the queued work of packs' own kinds (Run's index, `core_run::pack_work_queued`):
//! on the machine that is the work's executor, Run's ready try is claimed and started, each in its commit, and
//! the kind's entry is called as the pack's own act with the try in its input. The entry's batch and the end of
//! the try are ONE commit (`call::work`). An entry that refuses lands nothing: its try is ended failed here, with
//! the refusal's word, and Run's own rule decides whether the core makes a next try.
//!
//! Work waits, with no try spent, while its pack is off or has no body here, before the moment its last try
//! named, while a try is unconfirmed (work that is not safe to repeat), and after a failure the core does not
//! try again by itself. It ends with no further try when its pack was removed and when the pack's own Grant no
//! longer gives the entry's power.

use super::due::{run_here, worker};
use super::{CoreCommit, Pass, land};
use crate::Gate;
use crate::types::{CallAnswer, CallId, CallReq, Origin};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_run::{PackTryEnd, PackWorkRow, TryState, WorkId};

/// The verb on the receipts of the tick's own commits for a pack's work.
const PACK_WORK: Name = Name::new("gate.pack_work");

/// The first bytes of every id made from a piece of a pack's work: a try's own act (`(prefix, work, try number)`)
/// and the inner calls of a try (`call::nested`'s `slot_base`, `prefix ++ work ++ request`, ruling R3).
pub(crate) const CALL_PREFIX: &[u8] = b"pack work";

pub(super) fn run_queued(gate: &mut Gate, pass: &mut Pass<'_>) {
    for (work, place, row) in core_run::pack_work_queued(&gate.store.snapshot()) {
        match one(gate, pass, work, place, &row) {
            Ok(true) if !pass.stopped => {}
            Ok(_) => return,
            Err(r) => pass.refuse(r),
        }
    }
}

/// One queued piece of work. False when the budget ran out.
fn one(
    gate: &mut Gate,
    pass: &mut Pass<'_>,
    work: WorkId,
    place: Place,
    row: &PackWorkRow,
) -> Result<bool, Refusal> {
    let view = gate.store.snapshot();
    let here = run_here(gate, pass.now());
    let Some(run) = core_run::read_work(&view, work) else {
        return Ok(true);
    };
    let subject = |step: &[u8]| [work.0.to_stored().as_slice(), step].concat();
    // The work is over and its queued row is still here (the end arrived from the machine that ran it).
    if let Some(batch) = core_run::pack_work_left_behind(&view, work) {
        if !pass.take() {
            return Ok(false);
        }
        drop(view);
        pass.landed(land(
            gate,
            CoreCommit::new(gate, PACK_WORK, &subject(b"over")).batch(batch),
            pass.times,
        )?);
        return Ok(true);
    }
    let owned_here = run.executor().is_some_and(|e| e.machine == here.machine);
    let mut latest = run.latest().map(|t| t.id);
    let last_try = latest.and_then(|id| core_run::read_try(&view, id));
    let earlier_boot = last_try
        .as_ref()
        .and_then(|tr| tr.holder())
        .is_some_and(|by| by.boot != gate.boot);
    let removed = match core_pack::catalogue::read_row(&view, &row.pack)? {
        Some((_, pack)) => pack.state == core_pack::catalogue::PackState::Removed,
        // Absence here is not evidence of removal for another executor or a fenced worker.
        None => owned_here && (!earlier_boot || gate.reconnected()),
    };
    // Need MQ-N2: work an erase of a row it was about marked (`PackWorkRow::erased`) is ended before its entry runs.
    if removed || row.erased() {
        if !pass.take() {
            return Ok(false);
        }
        let batch = core_run::pack_work_ended(&view, &here, work)?;
        drop(view);
        let step: &[u8] = if removed {
            b"pack removed"
        } else {
            b"about an erased row"
        };
        pass.landed(land(
            gate,
            CoreCommit::new(gate, PACK_WORK, &subject(step)).batch(batch),
            pass.times,
        )?);
        return Ok(true);
    }
    // Off, no body here, or a version that no longer declares the kind: the work waits.
    if gate.verbs.get(&row.kind).is_none() || !gate.tables.work.contains_key(&row.kind) {
        return Ok(true);
    }
    let home = super::due::run_home(gate, &view);
    let executor_only = match gate.may_act_now(pass.times, None) {
        Ok(()) => false,
        Err(r) => {
            if !owned_here
                || earlier_boot
                || !here.copy.joined
                || !gate.folded.machine.is_in(&here.machine)
                || core_run::executor_state(&run, here.now) != core_run::ExecutorState::Held
            {
                return Ok(true);
            }
            let local = match home {
                // Only Run's lack of a Home lane is immaterial to a peer's own live try.
                // Gate's reconnect refusal shares its word, so compare the full Run verdict.
                core_run::Home::NotThisMachine => {
                    core_run::may_act_here(&view, &here, home, None, pass.times.authority, None)
                        == Err(r)
                }
                // RN-9: a ready try with no holder has never belonged to a boot. Home can
                // claim it for the first time if no other executor can take this kind over.
                core_run::Home::ThisMachine => {
                    !run.kind().may_be_taken_again
                        && last_try.as_ref().is_some_and(|tr| {
                            tr.state() == TryState::Ready && tr.holder().is_none() && !tr.started()
                        })
                        && gate.reconnect_state().reason
                            == Some(crate::ReconnectBlockReason::RestartFenced)
                }
            };
            if !local {
                return Ok(true);
            }
            true
        }
    };
    let lease_ms = super::lease_ms(gate)?;
    // RN-13: only the executor's machine makes and runs tries of the work.
    // When another machine is the executor and its lease has expired past this machine's handover
    // wait (`take_over_wait`: 0 for the home machine, `run.take_over_wait_ms` for peers), take
    // the work over under `fence + 1` so multi-step runs continue from their last finished step.
    if !owned_here {
        if !here.copy.joined
            || !run.kind().may_be_taken_again
            || run.outcome().is_some()
            || !run.named().contains(&here.machine)
        {
            return Ok(true);
        }
        let wait_ms = core_run::take_over_wait(home, super::take_over_wait_ms(gate)?);
        let judged_at = Moment(here.now.0.saturating_sub(wait_ms));
        if core_run::executor_state(&run, judged_at) != core_run::ExecutorState::Free {
            return Ok(true);
        }
        let taken = match core_run::take_over_as(
            &view,
            &here,
            home,
            work,
            &gate.folded.machine,
            wait_ms,
            lease_ms,
        ) {
            Ok((_, batch)) => batch,
            Err(r)
                if [
                    core_run::words::LEASE_LIVE,
                    core_run::words::UNCONFIRMED,
                    core_run::words::NEEDS_A_PERSON,
                    core_run::words::NOT_NAMED,
                    core_run::words::HOME_MACHINE_ONLY,
                    core_run::words::HAS_OUTCOME,
                    core_run::words::CANCELLED,
                    core_run::words::ALREADY_THE_EXECUTOR,
                ]
                .contains(&r.word) =>
            {
                return Ok(true);
            }
            Err(r) => return Err(r),
        };
        drop(view);
        if !pass.take() {
            return Ok(false);
        }
        pass.landed(land(
            gate,
            CoreCommit::new(gate, PACK_WORK, &subject(b"take over")).batch(taken),
            pass.times,
        )?);
        return one(gate, pass, work, place, row);
    }
    if row.not_before.is_some_and(|at| pass.now() < at) {
        return Ok(true);
    }
    let holder = worker(gate);
    // The executor's own lease ran out while the work waited (the machine was closed, the pack was off, a wait
    // between two tries): Run's "take again" first, under the next fence number. It closes a try that never
    // started and makes the next; a try that started is Run's to settle (unconfirmed, or lapsed), not this step's.
    if core_run::executor_state(&run, here.now) == core_run::ExecutorState::Free {
        // On a multi-machine vault, a non-home machine whose lease expired waits the handover
        // grace before re-claiming so the home machine can take over and a woken peer stands down
        // on return instead of running the wake a second time.
        if home != core_run::Home::ThisMachine && run.named().len() > 1 {
            let others_wait = super::take_over_wait_ms(gate)?;
            let judged_at = Moment(here.now.0.saturating_sub(others_wait));
            if core_run::executor_state(&run, judged_at) != core_run::ExecutorState::Free {
                return Ok(true);
            }
        }
        let taken = match core_run::take_again_as(&view, &here, home, work, lease_ms) {
            Ok((_, batch)) => batch,
            Err(r)
                if [
                    core_run::words::NEEDS_A_PERSON,
                    core_run::words::UNCONFIRMED,
                ]
                .contains(&r.word) =>
            {
                return Ok(true);
            }
            Err(r) => return Err(r),
        };
        drop(view);
        if !pass.take() {
            return Ok(false);
        }
        pass.landed(land(
            gate,
            CoreCommit::new(gate, PACK_WORK, &subject(b"take again")).batch(taken),
            pass.times,
        )?);
        return one(gate, pass, work, place, row);
    }
    let closed = last_try.is_some_and(|tr| tr.state() == TryState::Closed);
    let next = match closed.then(|| core_run::next_try(&view, &here, work, core_run::Asker::Core)) {
        // Run gives the core no next try: the kind may not be taken again, or not after this cause. A person asks.
        Some(Err(r)) if r.word == core_run::words::NEEDS_A_PERSON => return Ok(true),
        Some(Err(r)) => return Err(r),
        Some(Ok(next)) => Some(next),
        None => None,
    };
    drop(view);
    if !pass.take() {
        return Ok(false);
    }
    if let Some((next, batch)) = next {
        pass.landed(land(
            gate,
            CoreCommit::new(gate, PACK_WORK, &subject(b"next try")).batch(batch),
            pass.times,
        )?);
        latest = Some(next);
    }
    let Some(try_id) = latest else {
        return Ok(true);
    };
    let state = |gate: &Gate| {
        core_run::read_try(&gate.store.snapshot(), try_id)
            .map(|t| (t.state(), t.holder(), t.reference(), t.number()))
    };
    if matches!(state(gate), Some((TryState::Ready, ..))) {
        let batch = core_run::claim_under_grant(
            &gate.store.snapshot(),
            &here,
            try_id,
            holder,
            lease_ms,
            true,
            None,
        )?;
        pass.landed(land(
            gate,
            CoreCommit::new(gate, PACK_WORK, &subject(b"claim")).batch(batch),
            pass.times,
        )?);
    }
    if let Some((TryState::Claimed, Some(by), at, _)) = state(gate)
        && by == holder
    {
        let batch = match core_run::start(&gate.store.snapshot(), &here, at, &holder, true, None)? {
            core_run::Started::Running(batch) | core_run::Started::Revoked(batch) => batch,
        };
        pass.landed(land(
            gate,
            CoreCommit::new(gate, PACK_WORK, &subject(b"start")).batch(batch),
            pass.times,
        )?);
    }
    if pass.stops_after(b"work started") {
        return Ok(true);
    }
    // An unconfirmed try, and a running try of an earlier process, are Run's to settle: nothing is called.
    let Some((TryState::Running, Some(by), at, number)) = state(gate) else {
        return Ok(true);
    };
    if by != holder {
        return Ok(true);
    }
    if executor_only {
        core_run::fence_check(&gate.store.snapshot(), &here, at)?;
    } else {
        gate.may_act_now(pass.times, Some(at))?;
    }
    let reads_place = gate
        .verbs
        .get(&row.kind)
        .is_some_and(|v| v.entry.decl.place == core_pack_api::PlaceFrom::Input);
    let handed = core_pack_api::WorkTry {
        key: row.key().to_vec(),
        bytes: row.bytes().to_vec(),
        number,
        left: row.left().map(<[u8]>::to_vec),
    };
    let req = CallReq {
        // One act for each try: a try that was cut short landed nothing, and its next try is a new act.
        call: CallId::of(&[CALL_PREFIX, &work.0.to_stored(), &number.to_be_bytes()]),
        verb: row.kind.clone(),
        input: core_pack_api::ActInput {
            args: postcard::to_allocvec(&handed).expect("a try encodes: plain data"),
            place: reads_place.then_some(place),
            ..Default::default()
        }
        .encode(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place,
    };
    let (answer, body_began) = crate::call::run_clearing_pack_work(
        gate,
        req,
        Origin::Work {
            pack: row.pack.clone(),
            work: work.0,
        },
        Vec::new(),
        pass.times,
    );
    match answer {
        // The entry's commit ended the try with its next move.
        CallAnswer::Done { receipt, .. } | CallAnswer::Held { receipt, .. } => {
            pass.receipt(receipt)
        }
        CallAnswer::Refused { refusal, .. } => {
            let cause = refusal.word.clone();
            pass.refuse(refusal);
            let view = gate.store.snapshot();
            let batch = if cause == core_grant::words::MISSING_POWER && !body_began {
                // The owner's ruling: a Grant taken back ends reserved and running work.
                core_run::pack_work_ended(&view, &here, work)?
            } else {
                let wait = core_schedule::retry_after(
                    number,
                    core_schedule::RETRY_FIRST_MS,
                    core_schedule::RETRY_CAP_MS,
                );
                core_run::pack_try_ended(
                    &view,
                    &here,
                    work,
                    at,
                    &holder,
                    PackTryEnd::Refused {
                        word: cause,
                        not_before: Moment(pass.now().0.saturating_add(wait)),
                    },
                )?
            };
            drop(view);
            pass.landed(land(
                gate,
                CoreCommit::new(gate, PACK_WORK, &subject(b"refused")).batch(batch),
                pass.times,
            )?);
        }
    }
    Ok(true)
}
