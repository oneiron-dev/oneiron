//! A pack's queued work and its owed outcomes share Run's claim and start
//! protocol. Work ends in the entry's commit. Delivery ends in a separate
//! commit and reuses its call id after a crash.

use super::due::{run_here, worker};
use super::{CoreCommit, Pass, land};
use crate::Gate;
use crate::types::{CallAnswer, CallId, CallReq, Origin};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_run::{PackTryEnd, PackWorkRow, TryState, WorkId};

/// The verb on the receipts of the tick's own commits for a pack's work.
const PACK_WORK: Name = Name::new("gate.pack_work");
const OUTCOME_TOLD: Name = Name::new("gate.outcome_told");

/// The first bytes of every id made from a piece of a pack's work: a try's own act (`(prefix, work, try number)`)
/// and the inner calls of a try (`call::nested`'s `slot_base`, `prefix ++ work ++ request`, ruling R3).
pub(crate) const CALL_PREFIX: &[u8] = b"pack work";

#[derive(Clone, Copy)]
pub(super) enum Delivery<'a> {
    Work(WorkId),
    Outcome(WorkId, &'a [u8]),
}

pub(super) enum Start {
    NoBudget,
    Waiting,
    Running {
        at: core_run::TryRef,
        number: u32,
        holder: core_run::Holder,
    },
}

impl Delivery<'_> {
    pub(super) fn commit(self, gate: &Gate, step: &[u8]) -> CoreCommit {
        match self {
            Self::Work(work) => {
                let subject = [work.0.to_stored().as_slice(), step].concat();
                CoreCommit::new(gate, PACK_WORK, &subject)
            }
            Self::Outcome(_, key) => CoreCommit::new(gate, OUTCOME_TOLD, &[key, step].concat()),
        }
    }

    /// Each restart, claim and start is its own durable move. Re-read the
    /// try after each commit and leave any other boot's try to Run.
    pub(super) fn begin(
        self,
        gate: &mut Gate,
        pass: &mut Pass<'_>,
        view: core_store::Snapshot,
        lease_ms: u64,
        mut latest: Option<core_run::TryId>,
        closed: bool,
    ) -> Result<Start, Refusal> {
        let here = run_here(gate, pass.now());
        let holder = worker(gate);
        let next = if closed {
            let (Self::Work(work) | Self::Outcome(work, _)) = self;
            match core_run::next_try(&view, &here, work, core_run::Asker::Core) {
                // Run decides whether a retry is safe. Waiting for a person spends no step.
                Err(r) if r.word == core_run::words::NEEDS_A_PERSON => return Ok(Start::Waiting),
                result => Some(result?),
            }
        } else {
            None
        };
        drop(view);
        if !pass.take() {
            return Ok(Start::NoBudget);
        }
        if let Some((next, batch)) = next {
            pass.landed(land(
                gate,
                self.commit(gate, b"next try").batch(batch),
                pass.times,
            )?);
            latest = Some(next);
        }
        let Some(id) = latest else {
            return Ok(Start::Waiting);
        };
        let read = |gate: &Gate| core_run::read_try(&gate.store.snapshot(), id);
        if read(gate).is_some_and(|t| t.state() == TryState::Ready) {
            let batch = core_run::claim_under_grant(
                &gate.store.snapshot(),
                &here,
                id,
                holder,
                lease_ms,
                true,
                None,
            )?;
            pass.landed(land(
                gate,
                self.commit(gate, b"claim").batch(batch),
                pass.times,
            )?);
        }
        if let Some(tr) = read(gate)
            && tr.state() == TryState::Claimed
            && tr.holder() == Some(holder)
        {
            let started = core_run::start(
                &gate.store.snapshot(),
                &here,
                tr.reference(),
                &holder,
                true,
                None,
            )?;
            let batch = match started {
                core_run::Started::Running(batch) | core_run::Started::Revoked(batch) => batch,
            };
            pass.landed(land(
                gate,
                self.commit(gate, b"start").batch(batch),
                pass.times,
            )?);
        }
        if matches!(self, Self::Work(_)) && pass.stops_after(b"work started") {
            return Ok(Start::Waiting);
        }
        match read(gate) {
            Some(tr) if tr.state() == TryState::Running && tr.holder() == Some(holder) => {
                Ok(Start::Running {
                    at: tr.reference(),
                    number: tr.number(),
                    holder,
                })
            }
            _ => Ok(Start::Waiting),
        }
    }
}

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
    let delivery = Delivery::Work(work);
    // The work is over and its queued row is still here (the end arrived from the machine that ran it).
    if let Some(batch) = core_run::pack_work_left_behind(&view, work) {
        if !pass.take() {
            return Ok(false);
        }
        drop(view);
        pass.landed(land(
            gate,
            delivery.commit(gate, b"over").batch(batch),
            pass.times,
        )?);
        return Ok(true);
    }
    let owned_here = run.executor().is_some_and(|e| e.machine == here.machine);
    let latest = run.latest().map(|t| t.id);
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
            delivery.commit(gate, step).batch(batch),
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
                // Even a first claim on Home must wait for replay of peer changes.
                core_run::Home::ThisMachine => false,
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
            delivery.commit(gate, b"take over").batch(taken),
            pass.times,
        )?);
        return one(gate, pass, work, place, row);
    }
    if row.not_before.is_some_and(|at| pass.now() < at) {
        return Ok(true);
    }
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
            delivery.commit(gate, b"take again").batch(taken),
            pass.times,
        )?);
        return one(gate, pass, work, place, row);
    }
    let closed = last_try.is_some_and(|tr| tr.state() == TryState::Closed);
    let start = delivery.begin(gate, pass, view, lease_ms, latest, closed)?;
    let (at, number, holder) = match start {
        Start::NoBudget => return Ok(false),
        Start::Waiting => return Ok(true),
        Start::Running { at, number, holder } => (at, number, holder),
    };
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
                delivery.commit(gate, b"refused").batch(batch),
                pass.times,
            )?);
        }
    }
    Ok(true)
}
