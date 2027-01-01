//! A send is allowed to leave only after the try has been durably started.
//! Inspect one snapshot per move, then let the send fence check a fresh one.

use super::*;
use core_line::HoldSummary;
use core_run::{Asker, ExecutorState, WorkOutcome, WorkRow};
use core_store::Snapshot;

pub(super) fn advance(
    gate: &mut Gate,
    row: IntentRow,
    times: Times,
    sent_now: &mut bool,
    report: &mut EffectReport,
) -> Result<Next, Refusal> {
    let view = gate.store.snapshot();
    let work = core_run::read_work(&view, row.work);
    if work.is_none()
        && row.tries == 0
        && let Some(refusal) = sender_handoff(gate, &view, &row)?
    {
        refuse_unsent_on_sender_handoff(gate, &view, row, refusal, times, report)?;
        return Ok(Next::Stop);
    }
    let Some(port) = gate.ports.outside.get(&row.port).cloned() else {
        return not_here(gate, row, times, report);
    };
    match crate::meter::release(&view, &row)? {
        crate::meter::Release::Go => {}
        crate::meter::Release::Wait => {
            report.waiting.push(row.key);
            return Ok(Next::Stop);
        }
        crate::meter::Release::Refuse(refusal) => {
            let at = current_try(gate, &view, &row);
            return refused_before_send(gate, row, at, Batch::new(), refusal, times, report);
        }
    }
    let here = run_here(gate, times);
    // A switched book stops new sends. Existing sends can still be looked up or lapse.
    let muted = crate::switch::dispatches(gate, &view, row.hold, times.authority).err();
    let step = Step {
        gate,
        view,
        here,
        row,
        port,
        times,
        sent_now,
        report,
    };
    let Some(work) = work else {
        if let Some(refusal) = muted {
            return Ok(kept_back(&step.row, refusal, step.report));
        }
        if step.row.tries > 0 {
            // A travelling intent can arrive ahead of its work.
            return wait_for_proof(step.gate, step.row, times, step.report);
        }
        return step.enqueue();
    };
    if work
        .executor()
        .is_none_or(|e| e.machine != step.here.machine)
    {
        step.report.fenced.push(step.row.key);
        return Ok(Next::Stop);
    }
    match work.open_try() {
        Some(id) => step.open(id, muted),
        None => step.retry(&work, muted),
    }
}

struct Step<'a> {
    gate: &'a mut Gate,
    view: Snapshot,
    here: RunHere,
    row: IntentRow,
    port: Port,
    times: Times,
    sent_now: &'a mut bool,
    report: &'a mut EffectReport,
}

impl Step<'_> {
    fn hold(&self) -> Option<HoldSummary> {
        self.row
            .hold
            .and_then(|id| core_line::read_hold(&self.view, &id))
    }

    fn advance(self, batch: Batch) -> Result<Next, Refusal> {
        self.report.receipts.push(land(
            self.gate,
            &self.row,
            ReceiptEnd::IntentWritten,
            None,
            batch,
            Vec::new(),
            None,
            self.times,
        )?);
        Ok(Next::Again)
    }

    fn dispatch(self, open: TryId, left: bool) -> Result<Next, Refusal> {
        drop(self.view);
        send_on_started(
            self.gate,
            self.row,
            open,
            self.port,
            self.times,
            self.sent_now,
            self.report,
            left,
        )
    }

    fn recover(mut self, at: TryAt) -> Result<Next, Refusal> {
        GATE_LIFE.go(S::IntentWritten, M::CrashAfterIntent, S::Unknown)?;
        self.row.state = IntentState::Unknown;
        self.row.last_try_verified_not_there = false;
        look_up(
            self.gate,
            self.row,
            at,
            self.port,
            self.times,
            self.report,
            false,
        )
    }

    fn refuse(self, batch: Batch, refusal: Refusal) -> Result<Next, Refusal> {
        refused_before_send(
            self.gate,
            self.row,
            TryAt::None,
            batch,
            refusal,
            self.times,
            self.report,
        )
    }

    /// A refused retry says nothing about an earlier send. Only a verified
    /// miss lets us return the hold. A slot is free only before the first try.
    fn handoff(
        self,
        batch: Batch,
        refusal: Refusal,
        verified_absent: bool,
    ) -> Result<Next, Refusal> {
        if self.row.tries > 0 && !verified_absent {
            return refused_after_a_send(
                self.gate,
                self.row,
                batch,
                refusal,
                self.times,
                self.report,
            );
        }
        let batch = batch.and(free_unsent_slot(&self.view, &self.row));
        self.refuse(batch, refusal)
    }

    // TRIAL[gate-g7-15]: Run's enqueue_and_start makes the first try in one
    // commit. Further tries need separate claims.
    fn enqueue(mut self) -> Result<Next, Refusal> {
        if let Err(refusal) =
            broker::preflight(self.gate, &self.view, &broker::Leaving::of(&self.row))
        {
            let extra = egress_decision_batch(
                self.gate,
                &self.view,
                &self.row,
                crate::meter::EgressOutcome::Denied,
                Some(refusal.word.clone()),
                self.times,
            )?;
            return self.refuse(extra, refusal);
        }
        if self.row.idempotent_outside.is_none() {
            self.row.idempotent_outside = Some(self.gate.tables.safe_to_repeat(&self.row.verb));
        }
        // A pack's port call already froze the outcome recipient, including None.
        if self.row.told.is_none() && self.row.operation.is_none() {
            self.row.told = told_now(self.gate, &self.row.verb);
        }
        let hold = self.hold();
        let (open, batch) = core_run::enqueue_and_start(
            &self.view,
            &self.here,
            self.work(hold.as_ref()),
            sender(self.gate),
            crate::tick::lease_ms(self.gate)?,
            true,
            hold.as_ref(),
        )?;
        self.started(open, batch, None)
    }

    fn work(&self, hold: Option<&HoldSummary>) -> core_run::NewWork {
        // A fill's sender works under the paying act or try, without a second bill.
        let act = self
            .row
            .hold
            .filter(|h| crate::meter::metered_hold(&self.view, h))
            .and(hold)
            .map_or(self.row.key.call.0, |h| h.held_for);
        core_run::NewWork {
            work: self.row.work,
            kind: core_run::WorkKind::new(KIND_SEND_WORK),
            place: self.row.place,
            paid: self.row.hold.is_some(),
            named: [self.here.machine].into_iter().collect(),
            root: None,
            started_under: core_run::StartedUnder {
                act,
                grant: self.row.under.first().copied(),
            },
            parent: None,
        }
    }

    fn retry(mut self, work: &WorkRow, muted: Option<Refusal>) -> Result<Next, Refusal> {
        let row = &self.row;
        if row.tries > 0 && is_metered(self.gate, row) {
            return wait_for_proof(self.gate, self.row, self.times, self.report);
        }
        if let Some(refusal) = muted {
            return Ok(kept_back(row, refusal, self.report));
        }
        if let Some(outcome @ (WorkOutcome::Cancelled | WorkOutcome::Done)) = work.outcome() {
            self.report.refused.push(Refusal::new(
                words::WORK_OVER,
                format!("the send's work ended as {outcome:?}; nothing is sent"),
            ));
            return Ok(Next::Stop);
        }
        let missed = core_run::ClosedAs::Ended(EndHow::Failed {
            cause: words::SEND_NOT_THERE,
        });
        let proof = read_retry_proof(self.gate, &self.view, row, work);
        let verified_absent = row.last_try_verified_not_there
            || work.latest().and_then(|t| t.closed_as.as_ref()) == Some(&missed)
            || proof == Some(RetryBasis::NotThere);
        if self.gate.reconnected()
            && row.tries > 0
            && row.again_by.is_none()
            && !verified_absent
            && !current_boot_idempotent_retry(self.gate, &self.view, row, work, proof)
            && !can_repeat_after_restart(self.gate, row)
        {
            return self.recover(TryAt::None);
        }
        if let Some(refusal) = sender_handoff(self.gate, &self.view, row)? {
            return self.handoff(Batch::new(), refusal, verified_absent);
        }
        if *self.sent_now {
            return Ok(Next::Stop);
        }
        if let Err(refusal) = broker::preflight(self.gate, &self.view, &broker::Leaving::of(row)) {
            if row.tries > 0 && !verified_absent {
                return refused_after_a_send(
                    self.gate,
                    self.row,
                    Batch::new(),
                    refusal,
                    self.times,
                    self.report,
                );
            }
            return self.refuse(Batch::new(), refusal);
        }
        if row.ask.is_none() && core_run::executor_state(work, self.here.now) == ExecutorState::Free
        {
            let (_, batch) = core_run::take_again(
                &self.view,
                &self.here,
                row.work,
                crate::tick::lease_ms(self.gate)?,
            )?;
            return self.advance(batch);
        }
        let batch = self.next_try()?;
        self.row.again_by = None;
        self.row.ask = None;
        let batch = batch
            .and(clear_retry_proof(&self.view, &self.row.key))
            .and(put_intent(self.gate, &self.row)?);
        self.advance(batch)
    }

    // TRIAL[gate-g7-1]: Run requires a person for manual take-over. Gate
    // retries justified by a lookup or idempotence name the act's starter.
    fn next_try(&self) -> Result<Batch, Refusal> {
        let row = &self.row;
        let (_, batch) = if let (Some(owner), Some(asked)) = (row.again_by, row.ask) {
            let (ask, _) = core_checkin::read_ask(&self.view, asked.ask)?;
            if ask.state != AskState::Spent
                || ask.act.held_act != row.key.id()
                || ask.act.effect != asked_effect(row)
                || !ask
                    .settlement
                    .as_ref()
                    .is_some_and(|s| s.by.contains(&PersonId(owner)))
            {
                return Err(Refusal::new(
                    words::ASK_SETTLED_OTHERWISE,
                    "no matching spent go",
                ));
            }
            let basis = core_run::AfterUnknown::PersonAnswered {
                ask: asked.ask.0,
                owner,
            };
            core_run::next_try_after_unknown(
                &self.view,
                &self.here,
                row.work,
                basis,
                crate::tick::lease_ms(self.gate)?,
            )?
        } else {
            let asker = row.again_by.unwrap_or(row.actor.id);
            core_run::next_try(&self.view, &self.here, row.work, Asker::Person(asker))?
        };
        Ok(batch)
    }

    fn open(self, id: TryId, muted: Option<Refusal>) -> Result<Next, Refusal> {
        let tr = core_run::read_try(&self.view, id).ok_or_else(|| {
            Refusal::new(
                core_run::words::NO_SUCH_TRY,
                "the work's open try is not here",
            )
        })?;
        let ours = tr
            .holder()
            .filter(|h| h.boot == self.gate.boot && h.machine == self.here.machine);
        match (tr.state(), ours) {
            (TryState::Ready, _) | (TryState::Claimed, Some(_)) => {
                if let Some(refusal) = sender_handoff(self.gate, &self.view, &self.row)? {
                    let stop = stop_unstarted(&self.view, &self.here, &self.row, &tr)?;
                    let verified_absent = self.row.last_try_verified_not_there;
                    return self.handoff(stop, refusal, verified_absent);
                }
                if tr.state() == TryState::Ready && *self.sent_now {
                    return Ok(Next::Stop);
                }
                if let Some(refusal) = muted {
                    return Ok(kept_back(&self.row, refusal, self.report));
                }
                if tr.state() == TryState::Claimed {
                    self.start(id)
                } else {
                    self.claim(id)
                }
            }
            (TryState::Claimed | TryState::Running, None) => {
                // RN-9: an earlier boot's unstarted claim can be replaced,
                // but a try it started without an outcome is unconfirmed.
                let (_, batch) =
                    core_run::recover_after_restart(&self.view, &self.here, self.gate.boot)
                        .into_iter()
                        .find(|(key, _)| *key == id)
                        .ok_or_else(|| {
                            Refusal::new(
                                core_run::words::NO_SUCH_TRY,
                                "the try of an earlier boot was not found",
                            )
                        })?
                        .1?;
                self.advance(batch)
            }
            (TryState::Running, Some(_)) => {
                let key = self.row.key.sent_under();
                if self
                    .gate
                    .send_fence
                    .beside
                    .get(&key)
                    .is_some_and(|p| p.invalid(&self.port))
                {
                    return self.dispatch(id, true);
                }
                // A port's live send outlasts the lease. Poll it without
                // sending again, even if committing its answer later fails.
                match self.port.beside(key) {
                    Beside::Answered => return self.dispatch(id, true),
                    Beside::No if tr.lease_end().is_some_and(|end| end <= self.here.now) => {
                        let (_, batch) = core_run::lease_over(&self.view, &self.here, id)?;
                        return self.advance(batch);
                    }
                    Beside::Open | Beside::No => (),
                }
                self.report.waiting.push(self.row.key);
                Ok(Next::Stop)
            }
            (TryState::Unconfirmed, _) => self.recover(TryAt::Unconfirmed(id)),
            (other, _) => {
                self.report.refused.push(Refusal::new(
                    words::TRY_NOT_SENDABLE,
                    format!("the send's try is {other:?}; nothing is sent"),
                ));
                Ok(Next::Stop)
            }
        }
    }

    fn claim(self, open: TryId) -> Result<Next, Refusal> {
        let batch = core_run::claim_under_grant(
            &self.view,
            &self.here,
            open,
            sender(self.gate),
            crate::tick::lease_ms(self.gate)?,
            grants_stand(self.gate, &self.row.under),
            self.hold().as_ref(),
        )
        .map_err(|r| {
            if r.word == core_run::words::GRANT_GONE {
                Refusal::new(crate::words::POWER_ENDED, r.why)
            } else {
                r
            }
        })?;
        self.advance(batch)
    }

    fn start(mut self, open: TryId) -> Result<Next, Refusal> {
        self.view = self.gate.store.snapshot();
        let tr = core_run::read_try(&self.view, open).ok_or_else(|| {
            Refusal::new(core_run::words::NO_SUCH_TRY, "the claimed try is not here")
        })?;
        let holder = tr.holder().ok_or_else(|| {
            Refusal::new(
                core_run::words::NOT_THE_HOLDER,
                "a claimed try names no holder",
            )
        })?;
        let at = tr.reference();
        match core_run::start(
            &self.view,
            &self.here,
            at,
            &holder,
            true,
            self.hold().as_ref(),
        )? {
            Started::Running(batch) => self.started(open, batch, Some((at, holder))),
            Started::Revoked(batch) => {
                let refusal = Refusal::new(
                    core_run::words::GRANT_GONE,
                    "the Grant the act ran under is gone",
                );
                self.refuse(batch, refusal)
            }
        }
    }

    fn started(
        mut self,
        open: TryId,
        batch: Batch,
        claim: Option<(TryRef, RunHolder)>,
    ) -> Result<Next, Refusal> {
        let previous = self.row.last_try_verified_not_there;
        self.row.tries += 1;
        self.row.last_try_verified_not_there = false;
        let batch = batch.and(put_intent(self.gate, &self.row)?);
        match land(
            self.gate,
            &self.row,
            ReceiptEnd::IntentWritten,
            None,
            batch,
            Vec::new(),
            None,
            self.times,
        ) {
            Ok(receipt) => self.report.receipts.push(receipt),
            Err(refusal) if refusal.word == crate::words::POWER_ENDED => {
                // A first start left no work. A separate claim still stands
                // and must be revoked against the current snapshot.
                self.row.tries -= 1;
                let stop = if let Some((at, holder)) = claim {
                    self.row.last_try_verified_not_there = previous;
                    let view = self.gate.store.snapshot();
                    let Started::Revoked(batch) = core_run::start(
                        &view,
                        &self.here,
                        at,
                        &holder,
                        false,
                        self.hold().as_ref(),
                    )?
                    else {
                        return Err(refusal);
                    };
                    batch
                } else {
                    Batch::new()
                };
                return self.refuse(stop, refusal);
            }
            Err(refusal) => return Err(refusal),
        }
        self.dispatch(open, false)
    }
}
