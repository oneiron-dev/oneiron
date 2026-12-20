//! Issuer-local metering. A reservation authorizes one start, never a charge.
//! Policy facts in Quote and evidence in End are supplied only by the trusted host.
mod binding;
mod limits;

use crate::budget::{self, Draw};
use crate::effect::{IntentKey, IntentState};
use crate::effect::{IntentOutcome, IntentRow};
use crate::{CallAnswer, CallReq, Gate, Receipt, ReceiptId, Times};
use crate::{CallId, CommitPlan, Origin, ReceiptEnd, call, commit, effect, judge};
pub(crate) use binding::{at_entry, attach, before_send, continuation, metered_hold, transition};
use core_base::register::Name;
use core_base::{Id, register::Refusal};
use core_line::{HeldFor, HoldStage, NotHappened, UnitClass};
use core_line::{HoldId, HoldRow, IssuerRequest, LineCount, LineId};
use core_machine::MachineId;
use core_rows::{scope::Moment, store::RowKey};
use core_rows::{
    scope::Place,
    store::{Batch, Draft, Expected, View},
};
pub(crate) use limits::{
    active_period, bound_window, lookup_period, parse_window, periods_key, window_count,
    window_keys,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    pub line: LineId,
    pub generation: u64,
    pub hold: HoldId,
    pub take: u32,
    pub effect: Id,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Measured,
    Turn { until: Moment, slots: u32 },
    Job { maximum_ms: u64, slots: u32 },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    Provider,
    Account,
    Person(Id),
    Tree(Id),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restriction {
    pub scope: Scope,
    pub row: RowKey,
    pub version: Id,
    pub cap: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub request: IssuerRequest,
    pub effect: Id,
    pub client: MachineId,
    pub person: Id,
    pub provider: String,
    pub account: String,
    pub parents: Vec<Id>,
    pub mode: Mode,
    pub quantum_ms: u64,
    pub units: u64,
    pub restrictions: Vec<Restriction>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Admission {
    pub lease: Lease,
    pub receipt: ReceiptId,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    Measured {
        evidence: Id,
        start: Moment,
        empty: Moment,
    },
    NotSent {
        evidence: Id,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Held,
    Intended,
    Unknown,
    Accepted,
    Settled,
    Returned,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub admission: Admission,
    pub stage: Stage,
    pub hold: HoldRow,
    pub count: LineCount,
    pub intents: Vec<(IntentKey, IntentState)>,
    pub indexed: bool,
    pub slots_used: u32,
    pub cash: Option<u64>,
    pub receipts: Vec<Receipt>,
}

pub(crate) const TABLE: Name = Name::new("gate.meter");

pub(crate) fn conflict() -> Refusal {
    Refusal::new(
        Name::new("gate.meter_conflict"),
        "the request, take or outcome differs from the issuer's record",
    )
}
fn unavailable() -> Refusal {
    Refusal::new(
        Name::new("gate.meter_unavailable"),
        "the quote or its authority does not stand here",
    )
}
fn no_room() -> Refusal {
    Refusal::new(
        Name::new("gate.meter_no_room"),
        "the full quote and slot must fit every limit",
    )
}
fn invalid_end() -> Refusal {
    Refusal::new(
        Name::new("gate.meter_invalid_end"),
        "the evidence does not close this exposure",
    )
}

// Keep the last Line image too: a returned take can be superseded under the same hold id.
#[derive(Serialize, Deserialize)]
struct Meter {
    admission: Admission,
    quote: Quote,
    call: CallId,
    request: Id,
    explicit_beneficiary: bool,
    cash: Option<u64>,
    bill: Option<CallId>,
    payer: Id,
    place: Place,
    reserved: Moment,
    started: Option<Moment>,
    intent: Option<IntentKey>,
    closed: Option<(End, HoldRow)>,
    receipts: Vec<ReceiptId>,
}

fn key(prefix: u8, id: Id) -> RowKey {
    RowKey::new(TABLE, [&[prefix][..], &id.to_stored()].concat())
}
fn find(view: &dyn View, effect: Id) -> Result<Option<(Meter, Id)>, Refusal> {
    view.get(&key(b'e', effect))
        .map(|row| {
            let meter = row.read_in_form().map_err(|_| unavailable())?;
            Ok((meter, row.version()))
        })
        .transpose()
}
fn load(view: &dyn View, effect: Id) -> Result<(Meter, Id), Refusal> {
    find(view, effect)?.ok_or_else(conflict)
}
fn pointer(view: &dyn View, key: &RowKey) -> Result<Option<Id>, Refusal> {
    view.get(key)
        .map(|r| r.read().ok_or_else(unavailable))
        .transpose()
}
fn stored(view: &dyn View, id: &ReceiptId) -> Result<Receipt, Refusal> {
    commit::read_receipt(view, id).ok_or_else(unavailable)
}

impl Meter {
    fn write(&self, expected: Expected) -> Result<Batch, Refusal> {
        let k = key(b'e', self.quote.effect);
        let draft =
            Draft::in_form(k.clone(), TABLE, self.place, self).map_err(|_| unavailable())?;
        Ok(Batch::new().expect(k, expected).put(draft))
    }
    fn link(&self, k: RowKey) -> Draft {
        Draft::of(k, TABLE, self.place, &self.quote.effect)
    }
    fn current(&self, view: &dyn View) -> Result<HoldRow, Refusal> {
        let l = &self.admission.lease;
        let h = core_line::read_hold_row(view, &l.hold).ok_or_else(unavailable)?;
        if (h.line, h.generation, h.take, h.stage)
            != (l.line, l.generation, l.take, HoldStage::Held)
            || self.closed.is_some()
        {
            return Err(conflict());
        }
        Ok(h)
    }
    fn intent(&self, view: &dyn View) -> Result<Option<IntentRow>, Refusal> {
        self.intent
            .map(|k| effect::rows::read_intent(view, &k)?.ok_or_else(unavailable))
            .transpose()
    }
    fn stage(&self, intent: Option<&IntentRow>) -> Stage {
        if let Some((end, _)) = &self.closed {
            return match end {
                End::Measured { .. } => Stage::Settled,
                End::NotSent { .. } => Stage::Returned,
            };
        }
        match intent {
            Some(i) if matches!(i.outcome, Some(IntentOutcome::Sent { .. })) => Stage::Accepted,
            Some(i) if i.tries == 0 && i.state == IntentState::IntentWritten => Stage::Intended,
            Some(_) => Stage::Unknown,
            None if self.started.is_some() => Stage::Accepted,
            None => Stage::Held,
        }
    }
    fn authenticated(
        &self,
        gate: &Gate,
        req: &CallReq,
        q: &Quote,
        times: Times,
    ) -> Result<Times, Refusal> {
        if &self.quote != q
            || self.call != req.call
            || self.explicit_beneficiary != req.for_whom.is_some()
        {
            return Err(conflict());
        }
        let view = gate.store.snapshot();
        let receipt = stored(&view, &self.admission.receipt)?;
        if receipt.machine != gate.machine
            || receipt.call != self.call
            || !receipt
                .changed
                .contains(&core_line::hold_key(&self.admission.lease.hold))
        {
            return Err(conflict());
        }
        // The original challenge is still good for this exact call, as in call_asked_at.
        // Prove it against today's people, not those at the time of the reservation.
        let read = gate.read_state(times);
        let prove = |at| {
            judge::prove_actor(&read, req, &Origin::Host, &gate.challenge_for(req.call, at))
                .map(|a| (a, at))
        };
        let (actor, asked) = prove(times).or_else(|_| {
            prove(Times {
                authority: self.reserved,
                ..times
            })
        })?;
        if commit::request_digest(req, &actor.holder()) != self.request {
            return Err(conflict());
        }
        Ok(asked)
    }
}

impl Gate {
    /// Reserve at the issuer. This doesn't write a kept call or spend the proof nonce.
    pub fn reserve_metered(
        &mut self,
        req: &CallReq,
        quote: &Quote,
        times: Times,
    ) -> Result<Admission, Refusal> {
        match self.reserve_once(req, quote, times) {
            Err(r) if r.word == crate::words::STALE => self.reserve_once(req, quote, times),
            result => result,
        }
    }

    fn reserve_once(
        &mut self,
        req: &CallReq,
        quote: &Quote,
        times: Times,
    ) -> Result<Admission, Refusal> {
        self.serves()?;
        let read = self.read_state(times);
        let view = &read.snapshot;
        if let Some((meter, _)) = find(view, quote.effect)? {
            meter.authenticated(self, req, quote, times)?;
            return Ok(meter.admission);
        }
        let (header, request, judged) = call::for_meter(self, &read, req, times)?;
        let line = limits::authorize(self, view, quote, &judged)?;
        let (mut checks, room) = limits::reservation(view, quote, self, &line, req.call, times)?;
        let permission = judge::payer_permission(&judged.power);
        let caller = judge::payer_caller(header.actor.id, &permission, &judged.power);
        let draw = budget::draw(
            self,
            &header,
            &caller,
            &quote.request.hold,
            Some(room),
            times,
        )
        .map_err(limits::hold_error)?;
        let batch = match draw {
            Draw::Held(batch, _) => batch,
            Draw::Exists(_) => return Err(conflict()),
            Draw::Blocked(batch) => {
                let reason = no_room();
                let suspended = limits::suspend(self, quote, times)?;
                let plan = CommitPlan {
                    header,
                    end: ReceiptEnd::Refused,
                    word: Some(reason.word.clone()),
                    batch: batch.and(checks).and(suspended),
                    arrived: vec![],
                    acts: vec![],
                    clear: vec![],
                    keep_answer: None,
                };
                commit::commit_at(self, plan, times)?;
                return Err(reason);
            }
        };
        let row = binding::held_in(&batch)?;
        let lease = Lease {
            line: row.line,
            generation: row.generation,
            hold: row.hold,
            take: row.take,
            effect: quote.effect,
        };
        let end = ReceiptEnd::Applied;
        let receipt = ReceiptId(commit::basis_of_next(self, &req.call, end));
        let admission = Admission { lease, receipt };
        let cash = (!matches!(quote.mode, Mode::Measured)).then_some(0);
        let meter = Meter {
            admission,
            quote: quote.clone(),
            call: req.call,
            request,
            explicit_beneficiary: req.for_whom.is_some(),
            cash,
            bill: None,
            payer: line.payer,
            place: header.place,
            reserved: times.authority,
            started: None,
            intent: None,
            closed: None,
            receipts: vec![receipt],
        };
        for k in [key(b'c', req.call.0), key(b'h', row.hold.0)] {
            checks = checks.and(binding::claim(view, &meter, k)?);
        }
        let exposure = limits::opened(view, &line, &meter, room.period)?;
        let batch = batch
            .and(checks)
            .and(meter.write(Expected::Absent)?)
            .and(exposure);
        let plan = CommitPlan {
            header,
            end,
            word: None,
            batch,
            arrived: vec![],
            acts: vec![],
            clear: vec![],
            keep_answer: None,
        };
        commit::commit_at(self, plan, times)?;
        Ok(meter.admission)
    }

    /// Execute only on the Gate that wrote the admission, through the normal call door.
    pub fn call_metered(
        &mut self,
        req: CallReq,
        quote: &Quote,
        admission: &Admission,
        times: Times,
    ) -> CallAnswer {
        let validate = || {
            let view = self.store.snapshot();
            let (meter, _) = load(&view, quote.effect)?;
            if &meter.admission != admission
                || pointer(&view, &key(b'c', req.call.0))? != Some(quote.effect)
            {
                return Err(conflict());
            }
            if matches!(meter.closed, Some((End::NotSent { .. }, _))) {
                return Err(conflict());
            }
            meter.authenticated(self, &req, quote, times)
        };
        let asked = match validate() {
            Ok(t) => t,
            Err(refusal) => {
                return CallAnswer::Refused {
                    refusal,
                    receipt: None,
                };
            }
        };
        self.metered = Some(quote.effect);
        let answer = self.call_asked_at(req, asked, times);
        self.metered = None;
        answer
    }

    pub fn read_metered(&self, effect: Id, _times: Times) -> Result<Option<Reading>, Refusal> {
        self.serves()?;
        let view = self.store.snapshot();
        let Some((meter, _)) = find(&view, effect)? else {
            return Ok(None);
        };
        let intent = meter.intent(&view)?;
        let stage = meter.stage(intent.as_ref());
        let hold = match &meter.closed {
            Some((_, h)) => h.clone(),
            None => meter.current(&view)?,
        };
        let count = core_line::read_line_count(&view, &hold.line)?;
        let indexed = core_run::tries_with_a_hold(&view)
            .iter()
            .any(|tr| tr.record().hold == Some(hold.hold));
        let slots_used = limits::slots(&view, &meter.quote, meter.payer)?;
        let cash = meter.cash;
        let intents = intent.into_iter().map(|i| (i.key, i.state)).collect();
        let receipts = meter
            .receipts
            .iter()
            .map(|id| stored(&view, id))
            .collect::<Result<_, _>>()?;
        Ok(Some(Reading {
            admission: meter.admission,
            stage,
            hold,
            count,
            intents,
            indexed,
            slots_used,
            cash,
            receipts,
        }))
    }

    /// The host has authenticated the evidence. Bind its id once, including the measured bracket.
    pub fn finish_metered(
        &mut self,
        lease: &Lease,
        end: &End,
        times: Times,
    ) -> Result<Receipt, Refusal> {
        self.serves()?;
        let view = self.store.snapshot();
        let (mut meter, version) = load(&view, lease.effect)?;
        if &meter.admission.lease != lease {
            return Err(conflict());
        }
        if let Some((prior, _)) = &meter.closed {
            if end != prior {
                return Err(conflict());
            }
            return stored(&view, meter.receipts.last().ok_or_else(unavailable)?);
        }
        meter.current(&view)?;
        let intent = meter.intent(&view)?;
        let stage = meter.stage(intent.as_ref());
        let here = effect::this_machine(self);
        let (evidence, batch) = match *end {
            End::Measured {
                evidence,
                start,
                empty,
            } => {
                let cost = meter.price(stage, start, empty, times.authority)?;
                if meter.quote.request.hold.unit.class == UnitClass::Cash {
                    meter.cash = Some(cost)
                }
                (
                    evidence,
                    core_line::settle(&view, &here, &lease.hold, Some(cost))?,
                )
            }
            End::NotSent { evidence } => {
                if stage == Stage::Accepted
                    || times.authority < meter.started.unwrap_or(meter.reserved)
                {
                    return Err(invalid_end());
                }
                (
                    evidence,
                    core_line::give_back_take(
                        &view,
                        &here,
                        &lease.hold,
                        lease.take,
                        NotHappened::SurelyNotSent,
                    )?,
                )
            }
        };
        let proof = key(b'p', evidence);
        if view.get(&proof).is_some() || evidence.as_bytes() == &[0; 32] {
            return Err(invalid_end());
        }
        let open = intent.filter(|i| i.state != IntentState::Closed);
        let call = open.as_ref().map_or(meter.call, |i| i.key.call);
        let outcome = ReceiptEnd::OutcomeRecorded;
        let receipt = ReceiptId(commit::basis_of_next(self, &call, outcome));
        meter.closed = Some((end.clone(), binding::held_in(&batch)?));
        meter.receipts.push(receipt);
        let batch = batch
            .expect(proof.clone(), Expected::Absent)
            .put(meter.link(proof))
            .and(meter.write(Expected::Version(version))?);
        let batch = batch.and(limits::closed(&view, &meter)?);
        let batch = core_run::settled_in(&view, lease.hold, batch);
        if let Some(row) = open {
            effect::proved_unsent(self, row, batch, times)?;
        } else {
            let first = stored(&view, &meter.admission.receipt)?;
            let header = crate::ActHeader {
                call,
                actor: first.actor,
                for_whom: first.for_whom,
                verb: first.verb,
                place: first.place,
                origin: Origin::Host,
                under: first.under,
                proved: None,
            };
            commit::commit_at(
                self,
                CommitPlan {
                    header,
                    end: outcome,
                    word: None,
                    batch,
                    arrived: vec![],
                    acts: vec![],
                    clear: vec![],
                    keep_answer: None,
                },
                times,
            )?;
        }
        stored(&self.store.snapshot(), &receipt)
    }
}

impl Meter {
    fn price(
        &self,
        stage: Stage,
        start: Moment,
        empty: Moment,
        now: Moment,
    ) -> Result<u64, Refusal> {
        if stage != Stage::Accepted || start < self.started.ok_or_else(invalid_end)? || empty > now
        {
            return Err(invalid_end());
        }
        let elapsed = empty.0.checked_sub(start.0).ok_or_else(invalid_end)?;
        match self.quote.mode {
            Mode::Job { maximum_ms, .. } if elapsed > maximum_ms => return Err(invalid_end()),
            Mode::Turn { until, .. } if empty > until => return Err(invalid_end()),
            _ => {}
        }
        elapsed
            .div_ceil(self.quote.quantum_ms)
            .checked_mul(self.quote.units)
            .filter(|n| *n <= self.quote.request.hold.amount)
            .ok_or_else(invalid_end)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SettledMeasure {
    pub evidence: Id,
    pub start: Moment,
    pub empty: Moment,
    pub charged: u64,
    pub receipt: Id,
    pub cash: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MeterSettlement {
    pub line: Id,
    pub generation: u64,
    pub hold: Id,
    pub take: u32,
    pub effect: Id,
    pub unit: String,
    pub compute_seconds: bool,
    pub quantum_ms: u64,
    pub units: u64,
    pub settled: Option<SettledMeasure>,
}

pub(crate) fn read_settlement(
    gate: &Gate,
    effect: Id,
    place: Place,
) -> Result<Option<MeterSettlement>, Refusal> {
    gate.serves()?;
    let view = gate.store.snapshot();
    let Some((meter, _)) = find(&view, effect)? else {
        return Ok(None);
    };
    if meter.quote.request.issuer != MachineId(gate.machine) {
        return Ok(None);
    }
    let Some(line) = core_line::read_line(&view, &meter.admission.lease.line) else {
        return Ok(None);
    };
    if !place.is_inside(&line.place) && line.place != core_vault::log::log_place() {
        return Ok(None);
    }
    let lease = &meter.admission.lease;
    let settled = match &meter.closed {
        Some((
            End::Measured {
                evidence,
                start,
                empty,
            },
            hold,
        )) if hold.stage == HoldStage::Spent => {
            let receipt_id = meter.receipts.last().ok_or_else(unavailable)?;
            let receipt = stored(&view, receipt_id)?;
            if receipt.end == ReceiptEnd::OutcomeRecorded
                && receipt.machine == gate.machine
                && receipt.changed.contains(&core_line::hold_key(&lease.hold))
            {
                Some(SettledMeasure {
                    evidence: *evidence,
                    start: *start,
                    empty: *empty,
                    charged: hold.charged,
                    receipt: receipt.id.0,
                    cash: meter.cash,
                })
            } else {
                None
            }
        }
        _ => None,
    };
    Ok(Some(MeterSettlement {
        line: lease.line.0,
        generation: lease.generation,
        hold: lease.hold.0,
        take: lease.take,
        effect: lease.effect,
        unit: meter.quote.request.hold.unit.name.as_str().to_string(),
        compute_seconds: meter.quote.request.hold.unit.class == UnitClass::ComputeSeconds,
        quantum_ms: meter.quote.quantum_ms,
        units: meter.quote.units,
        settled,
    }))
}
