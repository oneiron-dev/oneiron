//! The capped end and the excess are distinct Line commits. Save the
//! suspension and the evidence claim with the first leg so a retry can
//! complete just the missing debit after a crash.
use super::*;
use core_line::ThisMachine;

#[derive(Serialize, Deserialize)]
pub(super) struct Dispute {
    pub evidence: Id,
    pub reported: u64,
    pub difference: u64,
    pub settlement: ReceiptId,
    // No invented End or elapsed time for independently attested usage.
    capped: Option<HoldRow>,
    pub adjustment: Option<ReceiptId>,
    pub resolution: Option<(Id, ReceiptId)>,
}

impl Meter {
    pub(super) fn terminal(&self) -> Option<&HoldRow> {
        self.closed
            .as_ref()
            .map(|(_, h)| h)
            .or_else(|| self.dispute.as_ref()?.capped.as_ref())
    }
    pub(super) fn suspended(&self) -> bool {
        self.dispute
            .as_ref()
            .is_some_and(|d| d.resolution.is_none())
    }
    pub(super) fn settlement(&self) -> Result<ReceiptId, Refusal> {
        if let Some(d) = &self.dispute {
            return Ok(d.settlement);
        }
        self.receipts.last().copied().ok_or_else(unavailable)
    }
    pub(super) fn claim_evidence(&self, view: &dyn View, id: Id) -> Result<Batch, Refusal> {
        let proof = key(b'p', id);
        if view.get(&proof).is_some() {
            return Err(conflict());
        }
        Ok(Batch::new()
            .expect(proof.clone(), Expected::Absent)
            .put(self.link(proof)))
    }
    pub(super) fn record(
        &mut self,
        view: &dyn View,
        version: Id,
        stamp: (CallId, ReceiptId, Moment),
        transition: Transition,
    ) -> Result<Batch, Refusal> {
        self.receipts.push(stamp.1);
        let window = if transition == Transition::Resolved {
            Batch::new()
        } else {
            limits::closed(view, self)?
        };
        let history = self.append(view, stamp, transition)?;
        Ok(window
            .and(history)
            .and(self.write(Expected::Version(version))?))
    }
    fn resolve(
        mut self,
        gate: &mut Gate,
        version: Id,
        adjustment: ReceiptId,
        evidence: Id,
        times: Times,
    ) -> Result<Receipt, Refusal> {
        let view = gate.store.snapshot();
        let dispute = self.dispute.as_ref().ok_or_else(conflict)?;
        if dispute.adjustment != Some(adjustment) {
            return Err(conflict());
        }
        if let Some((id, receipt)) = dispute.resolution {
            if id != evidence {
                return Err(conflict());
            }
            return stored(&view, &receipt);
        }
        let proof = self.claim_evidence(&view, evidence)?;
        let receipt = next(gate, self.call);
        self.dispute.as_mut().ok_or_else(conflict)?.resolution = Some((evidence, receipt));
        let stamp = (self.call, receipt, times.recording);
        let batch = self.record(&view, version, stamp, Transition::Resolved)?;
        self.commit(gate, batch.and(proof), times)
    }
    fn adjust(
        mut self,
        gate: &mut Gate,
        version: Id,
        mut proof: Batch,
        times: Times,
        beside: Option<&Beside<'_>>,
    ) -> Result<Receipt, Refusal> {
        let view = gate.store.snapshot();
        let d = self.dispute.as_mut().ok_or_else(conflict)?;
        if let Some(id) = d.adjustment {
            return stored(&view, &id);
        }
        let line = self.admission.lease.line;
        let here = effect::this_machine(gate);
        let debit = if linked(beside) {
            already_charged(&view, &here, &line, d)?
        } else {
            check_act(&view, d.evidence)?;
            core_line::record_charge(&view, &here, &line, d.difference, d.evidence)?
        };
        let receipt = next(gate, self.call);
        d.adjustment = Some(receipt);
        if self.quote.request.hold.unit.class == UnitClass::Cash {
            self.cash = Some(d.reported);
        }
        if let Some(told) = beside {
            self.attest(told.attested);
            proof = proof.and((told.evidence)(gate, receipt)?);
        }
        let stamp = (self.call, receipt, times.recording);
        let batch = self.record(&view, version, stamp, Transition::Adjusted)?;
        self.commit(gate, batch.and(proof).and(debit), times)
    }
    fn excess(
        mut self,
        gate: &mut Gate,
        version: Id,
        evidence: Id,
        reported: u64,
        times: Times,
        beside: Option<&Beside<'_>>,
    ) -> Result<Receipt, Refusal> {
        if let Some(d) = &self.dispute {
            if (d.evidence, d.reported) != (evidence, reported) {
                return Err(conflict());
            }
            return self.adjust(gate, version, Batch::new(), times, beside);
        }
        let view = gate.store.snapshot();
        // Reject an already billed act or reused evidence before claiming the
        // report or closing the lease. Otherwise a colliding act could strand a capped debit.
        if !linked(beside) {
            check_act(&view, evidence)?;
        }
        let proof = self.claim_evidence(&view, evidence)?;
        let amount = self.quote.request.hold.amount;
        if reported <= amount {
            return Err(invalid_end());
        }
        if matches!(self.closed, Some((End::NotSent { .. }, _))) {
            return Err(conflict());
        }
        let paid = self.terminal().map_or(amount, |h| h.charged);
        let dispute = Dispute {
            evidence,
            reported,
            difference: reported - paid,
            settlement: self.settlement()?,
            capped: None,
            adjustment: None,
            resolution: None,
        };
        if self.closed.is_some() {
            self.dispute = Some(dispute);
            return self.adjust(gate, version, proof, times, beside);
        }
        let effect = self.quote.effect;
        self.cap(gate, version, dispute, proof, times)?;
        let (meter, version) = load(&gate.store.snapshot(), effect)?;
        meter.adjust(gate, version, Batch::new(), times, beside)
    }
    fn cap(
        mut self,
        gate: &mut Gate,
        version: Id,
        mut dispute: Dispute,
        proof: Batch,
        times: Times,
    ) -> Result<Receipt, Refusal> {
        let view = gate.store.snapshot();
        self.current(&view)?;
        // A verified terminal report can arrive without a recorded start.
        if times.authority < self.started.unwrap_or(self.reserved) {
            return Err(invalid_end());
        }
        let open = self
            .intent(&view)?
            .filter(|i| i.state != IntentState::Closed);
        let call = open.as_ref().map_or(self.call, |i| i.key.call);
        let receipt = next(gate, call);
        let hold = self.admission.lease.hold;
        let here = effect::this_machine(gate);
        let capped = core_line::settle(&view, &here, &hold, Some(dispute.reported))?;
        let row = binding::held_in(&capped)?;
        if self.quote.request.hold.unit.class == UnitClass::Cash {
            self.cash = Some(row.charged);
        }
        dispute.capped = Some(row);
        dispute.settlement = receipt;
        self.dispute = Some(dispute);
        let stamp = (call, receipt, times.recording);
        let batch = self.record(&view, version, stamp, Transition::Settled)?;
        let batch = core_run::settled_in(&view, hold, batch.and(capped).and(proof));
        match open {
            Some(row) => effect::end_unconfirmed(gate, row, batch, times),
            None => self.commit(gate, batch, times),
        }
    }
}

fn check_act(view: &dyn View, evidence: Id) -> Result<(), Refusal> {
    let act = HeldFor::Act(evidence).hold_id();
    if view.get(&core_line::hold_key(&act)).is_some() {
        return Err(conflict());
    }
    Ok(())
}

fn linked(beside: Option<&Beside<'_>>) -> bool {
    beside.is_some_and(|b| b.charged)
}

/// The difference where an issuer before this one charged it: Line knows the act and the amount and
/// writes nothing, and the entry is pinned as it was read. Any other answer is no link.
fn already_charged(
    view: &dyn View,
    here: &ThisMachine,
    line: &LineId,
    d: &Dispute,
) -> Result<Batch, Refusal> {
    let again = core_line::record_charge(view, here, line, d.difference, d.evidence)?;
    if !again.wants.is_empty() {
        return Err(conflict());
    }
    let entry = HeldFor::Act(d.evidence).hold_id();
    Ok(budget::pin(view, core_line::hold_key(&entry)))
}

pub(super) fn next(gate: &Gate, call: CallId) -> ReceiptId {
    let end = ReceiptEnd::OutcomeRecorded;
    ReceiptId(commit::basis_of_next(gate, &call, end))
}

impl Gate {
    /// Trusted issuer only: the host has verified the terminal report or the
    /// independent Owner resolution and supplies its authenticated evidence id.
    pub fn reconcile_metered(
        &mut self,
        lease: &Lease,
        report: &Reconciliation,
        times: Times,
    ) -> Result<Receipt, Refusal> {
        self.reconcile_beside(lease, report, times, None)
    }

    /// [`Gate::reconcile_metered`] with what a switch adds to the commit of the difference.
    pub(crate) fn reconcile_beside(
        &mut self,
        lease: &Lease,
        report: &Reconciliation,
        times: Times,
        beside: Option<&Beside<'_>>,
    ) -> Result<Receipt, Refusal> {
        self.serves()?;
        let view = self.store.snapshot();
        let (meter, version) = load(&view, lease.effect)?;
        if &meter.admission.lease != lease || named::exists(&view, lease.effect) {
            return Err(conflict());
        }
        let evidence = match *report {
            Reconciliation::Excess { evidence, .. } | Reconciliation::Resolve { evidence, .. } => {
                evidence
            }
        };
        if evidence.as_bytes() == &[0; 32] {
            return Err(invalid_end());
        }
        // The lease's own receipts cannot attest an independent invoice or resolution.
        if meter.receipts.contains(&ReceiptId(evidence)) {
            return Err(conflict());
        }
        match *report {
            Reconciliation::Excess { reported, .. } => {
                meter.excess(self, version, evidence, reported, times, beside)
            }
            Reconciliation::Resolve { adjustment, .. } => {
                meter.resolve(self, version, adjustment, evidence, times)
            }
        }
    }
}
