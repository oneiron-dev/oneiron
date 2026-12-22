//! Append one fact alongside the receipt it describes. The small scope rows
//! point at it by their receipt stamp. Their final eight bytes order commits,
//! independently of recording clock ties or the order of receipt hashes.
use super::*;
use crate::core_body::part_b::line::{Group, SpendEntry, SpendOperation};
use std::collections::BTreeSet;

impl Meter {
    fn operation(&self) -> SpendOperation {
        match self.quote.mode {
            Mode::Measured => SpendOperation::Act(self.bill.unwrap_or(self.call)),
            Mode::Turn { .. } => SpendOperation::Turn(self.quote.effect),
            Mode::Job { .. } => SpendOperation::Job {
                order: self.quote.request.hold.held_for.id(),
                attempt: 1,
            },
        }
    }
    fn fact(
        &self,
        b: &period::Booking,
        call: CallId,
        receipt: ReceiptId,
        at: Moment,
        transition: Transition,
    ) -> SpendEntry {
        let q = &self.quote;
        let h = &q.request.hold;
        let lease = &self.admission.lease;
        let live = self.terminal().is_none();
        let mut entry = SpendEntry {
            at,
            receipt,
            call,
            place: self.place,
            under: b.under.clone(),
            line: lease.line,
            generation: lease.generation,
            hold: lease.hold,
            take: lease.take,
            held_for: h.held_for.clone(),
            effect: lease.effect,
            operation: self.operation(),
            provider: q.provider.clone(),
            account: q.account.clone(),
            payer: self.payer,
            person: q.person,
            parents: q.parents.clone(),
            period: b.label.clone(),
            from: b.from,
            until: b.until,
            unit: h.unit.clone(),
            policy: b.policy,
            policy_revision: b.revision,
            quote: self.admission.receipt.0,
            quantum_ms: q.quantum_ms,
            units: q.units,
            transition,
            amount: h.amount,
            charged: 0,
            reported: None,
            returned: 0,
            exposure: if live { h.amount } else { 0 },
            occupied: live && !matches!(q.mode, Mode::Measured),
            occupied_ms: None,
            cash: None,
            evidence: None,
            corrects: None,
            suspended: self.suspended(),
        };
        self.outcome(&mut entry);
        entry.cash = match h.unit.class {
            UnitClass::Cash => Some(entry.charged),
            _ => self.cash,
        };
        entry
    }
    fn outcome(&self, e: &mut SpendEntry) {
        match (&e.transition, &self.dispute) {
            (Transition::Adjusted, Some(d)) => {
                e.corrects = Some(d.settlement);
                e.evidence = Some(d.evidence);
                e.reported = Some(d.reported);
                e.charged = d.difference;
            }
            (Transition::Resolved, Some(d)) => {
                e.corrects = d.adjustment;
                e.evidence = d.resolution.map(|(id, _)| id);
            }
            (Transition::Settled, Some(d)) => {
                e.evidence = Some(d.evidence);
                e.reported = Some(d.reported);
                e.charged = e.amount;
            }
            _ => self.measured(e),
        }
    }
    fn measured(&self, e: &mut SpendEntry) {
        let Some((end, h)) = &self.closed else { return };
        e.charged = h.charged;
        e.returned = e.amount - h.charged;
        e.reported = h.reported;
        e.evidence = Some(match *end {
            End::Measured {
                evidence,
                start,
                empty,
            } => {
                e.occupied_ms = Some(empty.0 - start.0);
                evidence
            }
            End::NotSent { evidence } | End::Invoiced { evidence, .. } => evidence,
        });
    }
    pub(super) fn append(
        &self,
        view: &dyn View,
        (call, receipt, at): (CallId, ReceiptId, Moment),
        transition: Transition,
    ) -> Result<Batch, Refusal> {
        let Some(b) = &self.booking else {
            return Ok(Batch::new());
        };
        let e = self.fact(b, call, receipt, at, transition);
        // Use that nobody is named for is the Owner's to read, and no one else's.
        let mut readers = BTreeSet::from([None]);
        if !self.attested.as_ref().is_some_and(|a| a.nobody) {
            readers.insert(Some(e.person));
        }
        let mut limits = Vec::new();
        let mut trees = Vec::new();
        for r in &self.quote.restrictions {
            let group = match r.scope {
                Scope::Provider => Group::Provider(e.provider.clone()),
                Scope::Account => Group::Account {
                    provider: e.provider.clone(),
                    account: e.account.clone(),
                },
                Scope::Person(p) => Group::Person(p),
                Scope::Tree(p) => {
                    // A parent name alone never delegates a subtree. The pinned
                    // restriction must bind that root on this very operation.
                    readers.insert(Some(p));
                    trees.push((p, r.cap));
                    continue;
                }
            };
            limits.push((group, r.cap));
        }
        let fact = key(b't', receipt.0);
        let draft = Draft::in_form(fact.clone(), TABLE, e.place, &(&e, limits, trees))
            .map_err(|_| unavailable())?;
        let mut batch = Batch::new().expect(fact, Expected::Absent).put(draft);
        // Select the Grant before decoding any evidence. A receipt appears
        // once in the unfiltered stream and once per distinct Grant basis.
        let mut grants = BTreeSet::from([None]);
        grants.extend(e.under.iter().copied().map(Some));
        for reader in readers {
            for grant in &grants {
                let scope = (b's', e.line, e.from, e.until, reader, grant);
                let mut bytes = postcard::to_allocvec(&scope).map_err(|_| unavailable())?;
                bytes.extend_from_slice(&view.seq().to_be_bytes());
                let k = RowKey::new(TABLE, bytes);
                let index = Draft::in_form(k.clone(), TABLE, e.place, &receipt)
                    .map_err(|_| unavailable())?;
                batch = batch.expect(k, Expected::Absent).put(index);
            }
        }
        Ok(batch)
    }
}
