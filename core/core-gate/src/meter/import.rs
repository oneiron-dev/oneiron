//! Operations another writer's book or a provider started, kept as the issuer's own records (row
//! seat-one-book-across-the-switch). They hold and spend through Line's own moves, so every limit
//! that counts a reservation counts them. No call reserved them: nothing here can be dispatched,
//! and they end through the meter's one settlement and replay path.
use super::*;
use crate::core_body::part_b::line::{Group, SpendEntry};
use core_line::{HoldRequest, LineRow};
use std::collections::{BTreeMap, BTreeSet};

/// A share of one billing interval, half-open, in the provider's time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    pub from: Moment,
    pub until: Moment,
    pub amount: u64,
}

/// What a provider or the old book attests of an operation, beside the hold it stands on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Attested {
    /// True: this copy never reserved it, so it never sends it either.
    pub imported: bool,
    /// Nobody is named for it: the Owner alone reads it.
    pub nobody: bool,
    /// The provider's own ids of what ran.
    pub resources: Vec<String>,
    /// When it ran, in the provider's time; with no end while it may still run.
    pub from: Moment,
    pub until: Option<Moment>,
    /// The split over billing intervals, once the provider attested one.
    pub shares: Vec<Share>,
}

/// An operation to bring in. The caller has joined and checked it.
pub(crate) struct Incoming {
    pub line: LineRow,
    pub effect: Id,
    /// The lasting id of the operation: its hold is this act's.
    pub event: Id,
    /// What proves the money that is out.
    pub evidence: Id,
    pub provider: String,
    pub account: String,
    pub person: Id,
    pub parents: Vec<Id>,
    pub mode: Mode,
    /// What was reserved for it, or what it may cost at most.
    pub amount: u64,
    /// What it cost, where the money is out already. Else the whole amount may still be charged.
    pub paid: Option<u64>,
    /// The hold it stood on from the start, where its row is here: a line that came from another
    /// issuer brings its holds and its count along, and nothing is held twice.
    pub original: Option<HoldRow>,
    pub policy: Id,
    pub revision: u64,
    pub period: (String, Moment, Moment),
    pub attested: Attested,
}

/// What a switch adds to the one commit that changes an operation: what is attested of it, and the
/// evidence row, which names the receipt of that commit.
pub(crate) struct Beside<'a> {
    pub attested: &'a Attested,
    pub evidence: &'a dyn Fn(&Gate, ReceiptId) -> Result<Batch, Refusal>,
    /// What it cost over its reservation is on the line already, charged under the evidence that
    /// is named: that charge is linked to the operation, and never made a second time.
    pub charged: bool,
}

/// An operation of a line as the issuer's record has it.
pub(crate) struct Operation {
    pub lease: Lease,
    /// The lasting id it was brought in by; none for what this issuer reserved itself.
    pub event: Option<Id>,
    pub provider: String,
    pub account: String,
    pub person: Id,
    pub parents: Vec<Id>,
    pub mode: Mode,
    pub policy: Id,
    pub amount: u64,
    pub reserved: Moment,
    /// What it cost, once it ended.
    pub spent: Option<u64>,
    /// The line's own entry for what it cost over its reservation, once that was charged.
    pub excess: Option<HoldId>,
    pub returned: bool,
    /// Its request may have left this machine.
    pub left: bool,
    pub attested: Option<Attested>,
}

fn overlaps(a: (Moment, Moment), b: (Moment, Moment)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

impl Attested {
    fn shared(&self) -> u64 {
        self.shares
            .iter()
            .fold(0, |n, s| n.saturating_add(s.amount))
    }
    fn shared_in(&self, window: (Moment, Moment)) -> u64 {
        self.shares
            .iter()
            .filter(|s| overlaps((s.from, s.until), window))
            .fold(0, |n, s| n.saturating_add(s.amount))
    }
}

impl Meter {
    pub(super) fn imported(&self) -> bool {
        self.attested.as_ref().is_some_and(|a| a.imported)
    }

    pub(super) fn attest(&mut self, told: &Attested) {
        let imported = self.imported();
        self.attested = Some(Attested {
            imported,
            nobody: told.nobody && imported,
            ..told.clone()
        });
    }

    /// The last moment the operation may still run at: its own bound, or none is known.
    fn bound(&self) -> Moment {
        match self.quote.mode {
            Mode::Turn { until, .. } => until,
            Mode::Job { maximum_ms, .. } => {
                let start = self.started.unwrap_or(self.reserved);
                Moment(start.0.saturating_add(maximum_ms))
            }
            Mode::Measured => Moment(u64::MAX),
        }
    }

    /// When it ran or may still run, in the provider's time where that is attested.
    fn span(&self) -> (Moment, Moment) {
        let (from, until) = match (&self.closed, &self.attested) {
            (Some((End::Measured { start, empty, .. }, _)), None) => (*start, *empty),
            (_, Some(a)) => (a.from, a.until.unwrap_or_else(|| self.bound())),
            _ => (self.started.unwrap_or(self.reserved), self.bound()),
        };
        // A fee has a moment and no length. It still falls into the interval of that moment.
        (from, Moment(until.0.max(from.0.saturating_add(1))))
    }

    /// What the operation takes of one billing interval. Until the provider attests a split, all
    /// of it stands in every interval it could reach; what is attested of an interval replaces it
    /// there. The Line itself counts the one hold, never a sum of intervals.
    pub(super) fn within(&self, window: (Moment, Moment)) -> LineCount {
        let told = self.attested.as_ref().filter(|a| !a.shares.is_empty());
        let (all, here) = told.map_or((0, 0), |a| (a.shared(), a.shared_in(window)));
        let reached = overlaps(self.span(), window);
        let whole = |amount: u64| if reached { amount } else { 0 };
        match self.spent() {
            Some(spent) if told.is_some() && all == spent => LineCount {
                held: 0,
                spent: here,
            },
            Some(spent) => LineCount {
                held: 0,
                spent: whole(spent),
            },
            None => {
                let rest = self.quote.request.hold.amount.saturating_sub(all);
                LineCount {
                    held: here.saturating_add(whole(rest)),
                    spent: 0,
                }
            }
        }
    }
}

/// The batch of one operation brought in: Line's count, the issuer's record, its receipt in the
/// spend history and the links that keep its hold and its evidence from being used again.
pub(crate) fn bring_in(
    gate: &Gate,
    view: &dyn View,
    op: Incoming,
    receipt: ReceiptId,
    times: Times,
) -> Result<Batch, Refusal> {
    if find(view, op.effect)?.is_some() {
        return Err(conflict());
    }
    let here = effect::this_machine(gate);
    let line = op.line.line;
    let (batch, row, paid) = match op.original {
        Some(row) => {
            let paid = (row.stage == HoldStage::Spent).then_some(row.charged);
            if row.line != line || paid.is_none() && row.stage != HoldStage::Held {
                return Err(conflict());
            }
            (budget::pin(view, core_line::hold_key(&row.hold)), row, paid)
        }
        None => {
            let batch = match op.paid {
                Some(paid) => core_line::record_charge(view, &here, &line, paid, op.event)?,
                None => core_line::import_exposure(view, &here, &line, op.amount, op.event)?,
            };
            let row = binding::held_in(&batch)?;
            (batch, row, op.paid)
        }
    };
    let lease = Lease {
        line,
        generation: row.generation,
        hold: row.hold,
        take: row.take,
        effect: op.effect,
    };
    let closed = paid.map(|amount| {
        let evidence = op.evidence;
        (End::Invoiced { evidence, amount }, row.clone())
    });
    let cash = op.line.unit.class == UnitClass::Cash;
    let (label, from, until) = op.period;
    let meter = Meter {
        admission: Admission { lease, receipt },
        quote: Quote {
            request: IssuerRequest {
                issuer: op.line.issuer,
                generation: row.generation,
                hold: HoldRequest {
                    line,
                    amount: op.amount,
                    unit: op.line.unit,
                    held_for: row.held_for.clone(),
                },
            },
            effect: op.effect,
            client: op.line.issuer,
            person: op.person,
            provider: op.provider,
            account: op.account,
            parents: op.parents,
            mode: op.mode,
            quantum_ms: 1,
            units: 1,
            restrictions: vec![],
        },
        call: CallId(op.event),
        // No call was ever judged for it, so no request can answer to it.
        request: op.event,
        explicit_beneficiary: false,
        cash: paid.filter(|_| cash),
        bill: None,
        payer: op.line.payer,
        place: op.line.place,
        reserved: op.attested.from,
        // What a provider bills or runs has started: no proof gives its hold back as never sent.
        started: (!op.attested.resources.is_empty()).then_some(op.attested.from),
        intent: None,
        closed,
        receipts: vec![receipt],
        booking: Some(period::Booking {
            under: vec![],
            policy: op.policy,
            revision: op.revision,
            label,
            from,
            until,
        }),
        dispute: None,
        authorizer_verb: None,
        bound_row: None,
        attested: Some(op.attested),
        auto_settle: false,
        absolute_end: None,
        price_bound: None,
        unit_divisor: None,
    };
    let (transition, proof) = if paid.is_some() {
        (
            Transition::Settled,
            meter.claim_evidence(view, op.evidence)?,
        )
    } else {
        (Transition::Reserved, Batch::new())
    };
    let stamp = (meter.call, receipt, times.recording);
    let mut batch = batch.and(proof).and(meter.append(view, stamp, transition)?);
    for k in [key(b'c', op.event), key(b'h', lease_hold(&meter))] {
        batch = batch.and(binding::claim(view, &meter, k)?);
    }
    Ok(batch.and(meter.write(Expected::Absent)?))
}

fn lease_hold(meter: &Meter) -> Id {
    meter.admission.lease.hold.0
}

/// The record with what the provider attests of it, no money moved.
pub(crate) fn attested(view: &dyn View, effect: Id, told: &Attested) -> Result<Batch, Refusal> {
    let (mut meter, version) = load(view, effect)?;
    meter.attest(told);
    let window = match meter.terminal() {
        Some(_) => limits::closed(view, &meter)?,
        None => Batch::new(),
    };
    Ok(window.and(meter.write(Expected::Version(version))?))
}

pub(crate) fn operation(view: &dyn View, effect: Id) -> Result<Option<Operation>, Refusal> {
    find(view, effect)?
        .map(|(m, _)| m.operation_of(view))
        .transpose()
}

/// Every operation of a line, whatever its generation, in the order of its effect.
pub(crate) fn operations(view: &dyn View, line: &LineId) -> Result<Vec<Operation>, Refusal> {
    let mut all = Vec::new();
    for (_, row) in view.scan(&TABLE, b"e") {
        let meter: Meter = row.read_in_form().map_err(|_| unavailable())?;
        if meter.admission.lease.line == *line {
            all.push(meter.operation_of(view)?);
        }
    }
    all.sort_by_key(|op| op.lease.effect);
    Ok(all)
}

impl Meter {
    fn operation_of(self, view: &dyn View) -> Result<Operation, Refusal> {
        let intent = self.intent(view)?;
        let left = !matches!(self.stage(intent.as_ref()), Stage::Held | Stage::Intended);
        let charged = self.dispute.as_ref().filter(|d| d.adjustment.is_some());
        Ok(Operation {
            spent: self.spent(),
            excess: charged.map(|d| HeldFor::Act(d.evidence).hold_id()),
            returned: matches!(self.closed, Some((End::NotSent { .. }, _))),
            left: left || self.started.is_some(),
            policy: self.booking.as_ref().map_or(self.request, |b| b.policy),
            lease: self.admission.lease,
            event: self
                .attested
                .as_ref()
                .filter(|a| a.imported)
                .map(|_| self.call.0),
            provider: self.quote.provider,
            account: self.quote.account,
            person: self.quote.person,
            parents: self.quote.parents,
            mode: self.quote.mode,
            amount: self.quote.request.hold.amount,
            reserved: self.reserved,
            attested: self.attested,
        })
    }
}

/// Every fact of the spend history of a line, whoever may read it and whatever its interval.
pub(crate) fn facts(view: &dyn View, line: &LineId) -> Result<Vec<SpendEntry>, Refusal> {
    type Fact = (SpendEntry, Vec<(Group, u64)>, Vec<(Id, u64)>);
    let mut all = Vec::new();
    for (_, row) in view.scan(&TABLE, b"t") {
        let (entry, _, _): Fact = row.read_in_form().map_err(|_| unavailable())?;
        if entry.line == *line {
            all.push(entry);
        }
    }
    Ok(all)
}

/// What a line's operations take of one billing interval, by provider and account. It is a
/// reading of one restriction: two intervals that overlap are never added up.
pub(crate) fn usage(
    view: &dyn View,
    line: &LineId,
    window: (Moment, Moment),
) -> Result<BTreeMap<(String, String), LineCount>, Refusal> {
    let mut all: BTreeMap<_, LineCount> = BTreeMap::new();
    for (_, row) in view.scan(&TABLE, b"e") {
        let meter: Meter = row.read_in_form().map_err(|_| unavailable())?;
        if meter.admission.lease.line != *line {
            continue;
        }
        let took = meter.within(window);
        let of = (meter.quote.provider, meter.quote.account);
        let count = all.entry(of).or_default();
        count.held = count.held.checked_add(took.held).ok_or_else(no_room)?;
        count.spent = count.spent.checked_add(took.spent).ok_or_else(no_room)?;
    }
    Ok(all)
}

/// The intervals the operations of a line are booked under.
pub(crate) fn intervals(
    view: &dyn View,
    line: &LineId,
) -> Result<BTreeSet<(Moment, Moment)>, Refusal> {
    let facts = facts(view, line)?;
    Ok(facts.iter().map(|e| (e.from, e.until)).collect())
}
