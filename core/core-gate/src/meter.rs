//! Issuer-local metering. A reservation authorizes one start, never a charge.
//! Policy facts in Quote and evidence in End are supplied only by the trusted host.
mod binding;
mod checkin;
pub(crate) mod decision;
mod history;
mod import;
mod limits;
pub(crate) mod named;
mod period;
mod reconcile;
use crate::core_body::part_b::line::Transition;
use reconcile::Dispute;

use crate::budget::{self, Draw};
use crate::effect::{IntentKey, IntentState};
use crate::effect::{IntentOutcome, IntentRow};
use crate::{ActHeader, CallAnswer, CallReq, Gate, Receipt, ReceiptId, Times};
use crate::{CallId, CommitPlan, Origin, ReceiptEnd, call, commit, effect, judge};
pub(crate) use binding::{
    Release, at_entry, attach, before_send_checked, continuation, given_back, has_entry,
    is_egress_guarded, metered_hold, release, transition,
};
pub(crate) use checkin::{
    ActiveQuote, QuoteHold, block_quoted_shortfall, check_quote_reply, check_quote_room,
    expected_quote_effect_for_held, expired_refusal, is_quote_hold, is_standing_go,
    pending_quote_holds, prepare_quoted_write, put_quote_hold, quote_ask_effect, quote_hold_key,
    quote_preview, read_quote_hold, release_quote_hold, validate_quoted_flight,
};
pub use checkin::{
    CeilingError, QuoteAskSeen, QuotedEffect, checked_ceiling, checked_room, fits_room,
    inputs_digest,
};
pub use decision::{
    EgressDecision, EgressDecisionRef, EgressOutcome, PURPOSE_EGRESS_DECISION,
    PURPOSE_EGRESS_POLICY_DIGEST, egress_decision_key,
};

const PURPOSE_AUTO_END: core_base::fingerprint::Purpose =
    core_base::fingerprint::Purpose::new("gate.meter_auto_end");

pub(crate) fn purposes() -> Vec<core_base::fingerprint::Purpose> {
    vec![
        decision::PURPOSE_EGRESS_DECISION,
        decision::PURPOSE_EGRESS_POLICY_DIGEST,
        PURPOSE_AUTO_END,
    ]
}
use core_base::register::Name;
use core_base::{Id, register::Refusal};
use core_line::{HeldFor, HoldStage, NotHappened, UnitClass};
use core_line::{HoldId, HoldRow, IssuerRequest, LineCount, LineId};
pub use core_machine::MachineId;
use core_rows::{scope::Moment, store::RowKey};
use core_rows::{
    scope::Place,
    store::{Batch, Draft, Expected, View},
};
pub use import::Share;
pub(crate) use import::{
    Attested, Beside, Incoming, Operation, attested, bring_in, facts, intervals, operation,
    operations, usage,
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
    /// The provider's terminal invoice, within the reservation: the exact amount, whatever it is
    /// made of (a fee is no time). No elapsed time is read from it. More than was reserved is
    /// [`Reconciliation::Excess`].
    Invoiced {
        evidence: Id,
        amount: u64,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reconciliation {
    Excess { evidence: Id, reported: u64 },
    Resolve { adjustment: ReceiptId, evidence: Id },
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

/// Read-only inspection of a committed `gate.meter` row's closed hold image (no payload/strings).
/// Returns `(effect, hold_row, is_measured)` when the meter row carries a closed real `HoldRow`.
pub(crate) fn inspect_closed(row: &core_rows::store::Row) -> Option<(Id, HoldRow, bool)> {
    if row.kind != TABLE {
        return None;
    }
    let meter: Meter = row.read_in_form().ok()?;
    let (end, hold) = meter.closed?;
    Some((
        meter.quote.effect,
        hold,
        matches!(end, End::Measured { .. }),
    ))
}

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
pub(crate) fn no_room() -> Refusal {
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    booking: Option<period::Booking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dispute: Option<Dispute>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authorizer_verb: Option<Name>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bound_row: Option<(RowKey, Id)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attested: Option<Attested>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    auto_settle: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    absolute_end: Option<Moment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    price_bound: Option<(RowKey, Id)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unit_divisor: Option<u64>,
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
            || self.terminal().is_some()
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
                End::Measured { .. } | End::Invoiced { .. } => Stage::Settled,
                End::NotSent { .. } => Stage::Returned,
            };
        }
        if self.dispute.is_some() {
            return Stage::Settled;
        }
        match intent {
            Some(i) if matches!(i.outcome, Some(IntentOutcome::Sent { .. })) => Stage::Accepted,
            Some(i)
                if self.started.is_none()
                    && i.tries == 0
                    && i.state == IntentState::IntentWritten =>
            {
                Stage::Intended
            }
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
        if self.imported()
            || &self.quote != q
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

/// The caller commits this proposal, either on its own or with the awaited intent.
struct Reservation<'a> {
    header: &'a ActHeader,
    quote: &'a Quote,
    line: core_line::LineRow,
    request: Id,
    explicit_beneficiary: bool,
    intent: Option<IntentKey>,
    issuer_cap: Option<u64>,
    nested_payer: Option<(Id, &'a judge::Power)>,
    authorizer_verb: Option<Name>,
    bound_row: Option<(RowKey, Id)>,
    auto_settle: bool,
    price_at: Option<Moment>,
    extra_checks: Batch,
    absolute_end: Option<Moment>,
    price_bound: Option<(RowKey, Id)>,
    unit_divisor: Option<u64>,
    book_joined: bool,
    mark_started: bool,
}

enum Proposal {
    Reserved(Batch, Admission),
    Blocked(Batch),
}

impl Reservation<'_> {
    fn propose(
        self,
        gate: &Gate,
        read: &crate::ReadState,
        view: &dyn View,
        judged: &judge::Judged,
    ) -> Result<Proposal, Refusal> {
        let call = self.header.call;
        let times = judged.times;
        let price_at = self.price_at.unwrap_or(times.authority);
        let (checks, mut room) =
            limits::reservation_at(view, self.quote, gate, &self.line, call, times, price_at)?;
        let checks = checks.and(self.extra_checks.clone());
        if let Some(cap) = self.issuer_cap {
            let used = core_line::read_line_count(view, &self.line.line)?;
            room.include(budget::Bound { used, cap })
                .map_err(limits::hold_error)?;
        }
        // draw normally records a hit against an Applied receipt. A joined draw
        // must fit now and record the same bound under IntentWritten instead.
        let (end, notify) = if self.intent.is_some() {
            if room.short() {
                return Err(no_room());
            }
            (ReceiptEnd::IntentWritten, room.bound.take())
        } else {
            (ReceiptEnd::Applied, None)
        };
        let (payer_person, permission) = match self.nested_payer {
            Some((person, auth_power)) => {
                (person, judge::payer_permission(read, person, auth_power))
            }
            None => (
                self.header.actor.id,
                judge::payer_permission(read, self.header.actor.id, &judged.power),
            ),
        };
        let caller = judge::payer_caller(payer_person, &permission, &judged.power);
        let draw = budget::draw(
            gate,
            self.header,
            &caller,
            &self.quote.request.hold,
            Some(room),
            times,
        )
        .map_err(limits::hold_error)?;
        let mut batch = match draw {
            Draw::Held(batch, _) => batch.and(checks),
            Draw::Exists(_) => return Err(conflict()),
            Draw::Blocked(batch) => return Ok(Proposal::Blocked(batch.and(checks))),
        };
        let receipt = ReceiptId(commit::basis_of_next(gate, &call, end));
        if let Some(mut bound) = notify {
            // Room checked held + spent + this draw for overflow and capacity.
            bound.used.held += self.quote.request.hold.amount;
            let hit = budget::Transition {
                line: &self.line,
                period: room.period,
                bound,
                trigger: budget::Trigger::Hold,
                receipt,
            };
            batch = batch.and(hit.record(gate, self.header, times)?);
        }
        self.record(gate, view, batch, receipt, times, room.period)
    }

    fn record(
        self,
        gate: &Gate,
        view: &dyn View,
        mut batch: Batch,
        receipt: ReceiptId,
        times: Times,
        period: u64,
    ) -> Result<Proposal, Refusal> {
        let row = binding::held_in(&batch)?;
        let lease = Lease {
            line: row.line,
            generation: row.generation,
            hold: row.hold,
            take: row.take,
            effect: self.quote.effect,
        };
        let call = self.header.call;
        let mut meter = Meter {
            admission: Admission { lease, receipt },
            quote: self.quote.clone(),
            call,
            request: self.request,
            explicit_beneficiary: self.explicit_beneficiary,
            cash: (!matches!(self.quote.mode, Mode::Measured)).then_some(0),
            bill: self.intent.map(|i| i.call),
            payer: self.line.payer,
            place: self.header.place,
            reserved: times.authority,
            started: (self.mark_started && self.intent.is_none()).then_some(times.authority),
            intent: self.intent,
            closed: None,
            receipts: vec![receipt],
            booking: None,
            dispute: None,
            authorizer_verb: self.authorizer_verb,
            bound_row: self.bound_row,
            attested: None,
            auto_settle: self.auto_settle,
            absolute_end: self.absolute_end,
            price_bound: self.price_bound,
            unit_divisor: self.unit_divisor,
        };
        if self.intent.is_none() {
            meter.booking = Some(meter.book(gate, view, self.header.under.clone())?);
            let stamp = (call, receipt, times.recording);
            batch = batch.and(meter.append(view, stamp, Transition::Reserved)?);
        } else if self.book_joined {
            meter.booking = Some(meter.book(gate, view, self.header.under.clone())?);
            let stamp = (call, receipt, times.recording);
            batch = batch.and(meter.append(view, stamp, Transition::Intended)?);
        }
        for k in [key(b'c', call.0), key(b'h', row.hold.0)] {
            batch = batch.and(binding::claim(view, &meter, k)?);
        }
        let exposure = limits::opened(view, &self.line, &meter, period)?;
        let batch = batch.and(meter.write(Expected::Absent)?).and(exposure);
        Ok(Proposal::Reserved(batch, meter.admission))
    }
}

fn plan(header: ActHeader, end: ReceiptEnd, batch: Batch) -> CommitPlan {
    CommitPlan {
        header,
        end,
        word: None,
        batch,
        arrived: vec![],
        acts: vec![],
        clear: vec![],
        keep_answer: None,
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
        let proposal = Reservation {
            header: &header,
            quote,
            line: limits::authorize(self, view, quote, &judged)?,
            request,
            explicit_beneficiary: req.for_whom.is_some(),
            intent: None,
            issuer_cap: None,
            nested_payer: None,
            authorizer_verb: None,
            bound_row: None,
            auto_settle: false,
            price_at: None,
            extra_checks: Batch::new(),
            absolute_end: None,
            price_bound: None,
            unit_divisor: None,
            book_joined: false,
            mark_started: false,
        };
        match proposal.propose(self, &read, view, &judged)? {
            Proposal::Reserved(batch, admission) => {
                commit::commit_at(self, plan(header, ReceiptEnd::Applied, batch), times)?;
                Ok(admission)
            }
            Proposal::Blocked(batch) => {
                let reason = no_room();
                let batch = batch.and(limits::suspend(self, quote, times)?);
                let mut plan = plan(header, ReceiptEnd::Refused, batch);
                plan.word = Some(reason.word.clone());
                commit::commit_at(self, plan, times)?;
                Err(reason)
            }
        }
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
        let hold = match meter.terminal() {
            Some(h) => h.clone(),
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
        self.finish_beside(lease, end, times, None)
    }

    /// [`Gate::finish_metered`] with what a switch adds to the same commit.
    pub(crate) fn finish_beside(
        &mut self,
        lease: &Lease,
        end: &End,
        times: Times,
        beside: Option<&Beside<'_>>,
    ) -> Result<Receipt, Refusal> {
        self.serves()?;
        let view = self.store.snapshot();
        let (mut meter, version) = load(&view, lease.effect)?;
        // A named attempt ends by its own answer. A provider's invoice for it ends it as any other.
        let named = named::exists(&view, lease.effect) && !matches!(end, End::Invoiced { .. });
        if &meter.admission.lease != lease || named {
            return Err(conflict());
        }
        if let Some((prior, _)) = &meter.closed {
            if end != prior {
                return Err(conflict());
            }
            return stored(&view, &meter.settlement()?);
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
            End::Invoiced { evidence, amount } => {
                // The invoice itself proves that the work ran, whatever this copy saw of its start.
                if times.authority < meter.started.unwrap_or(meter.reserved)
                    || amount > meter.quote.request.hold.amount
                {
                    return Err(invalid_end());
                }
                if meter.quote.request.hold.unit.class == UnitClass::Cash {
                    meter.cash = Some(amount)
                }
                (
                    evidence,
                    core_line::settle(&view, &here, &lease.hold, Some(amount))?,
                )
            }
        };
        if evidence.as_bytes() == &[0; 32] {
            return Err(invalid_end());
        }
        let proof = meter
            .claim_evidence(&view, evidence)
            .map_err(|_| invalid_end())?;
        let open = intent.filter(|i| i.state != IntentState::Closed);
        let call = open.as_ref().map_or(meter.call, |i| i.key.call);
        let receipt = reconcile::next(self, call);
        meter.closed = Some((end.clone(), binding::held_in(&batch)?));
        let transition = match end {
            End::Measured { .. } | End::Invoiced { .. } => Transition::Settled,
            End::NotSent { .. } => Transition::Returned,
        };
        let mut proof = proof;
        if let Some(told) = beside {
            meter.attest(told.attested);
            proof = proof.and((told.evidence)(self, receipt)?);
        }
        let stamp = (call, receipt, times.recording);
        let record = meter.record(&view, version, stamp, transition)?;
        let batch = core_run::settled_in(&view, lease.hold, batch.and(proof).and(record));
        match (open, end) {
            // It ran, and nobody here heard its answer: the intent ends as the capped one does.
            (Some(row), End::Invoiced { .. }) => {
                effect::end_unconfirmed(self, row, batch, times)?;
            }
            (Some(row), _) => {
                effect::proved_unsent(self, row, batch, times)?;
            }
            (None, _) => {
                meter.commit(self, batch, times)?;
            }
        }
        stored(&self.store.snapshot(), &receipt)
    }
}

impl Meter {
    fn commit(&self, gate: &mut Gate, batch: Batch, times: Times) -> Result<Receipt, Refusal> {
        let first = stored(&gate.store.snapshot(), &self.admission.receipt)?;
        let header = ActHeader {
            call: self.call,
            actor: first.actor,
            for_whom: first.for_whom,
            verb: first.verb,
            place: first.place,
            origin: Origin::Host,
            under: first.under,
            proved: None,
        };
        let done = commit::commit_at(
            gate,
            plan(header, ReceiptEnd::OutcomeRecorded, batch),
            times,
        )?;
        Ok(done.receipt)
    }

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
        if self.absolute_end.is_some_and(|end| empty > end) {
            return Err(invalid_end());
        }
        match self.quote.mode {
            Mode::Job { maximum_ms, .. } if elapsed > maximum_ms => return Err(invalid_end()),
            Mode::Turn { until, .. } if empty > until => return Err(invalid_end()),
            _ => {}
        }
        let divisor = self.unit_divisor.unwrap_or(1);
        if divisor == 0 {
            return Err(invalid_end());
        }
        let quanta = elapsed.div_ceil(self.quote.quantum_ms);
        let sub = u128::from(quanta)
            .checked_mul(u128::from(self.quote.units))
            .ok_or_else(invalid_end)?;
        let cost = u64::try_from(sub.div_ceil(u128::from(divisor))).map_err(|_| invalid_end())?;
        if cost > self.quote.request.hold.amount {
            return Err(invalid_end());
        }
        Ok(cost)
    }
}

pub(crate) use core_pack_api::gate_facts::{
    EffectMoney, LeaseSeen, MeterSettlement, SettledMeasure,
};

/// Private Gate entry for metering a nested fill whose outside port requires issuer metering.
/// Proves the authorising person solely from the receipt of the fill's unchanged bound row
/// (direct call of a person, verb of the calling pack, same place), re-judges that person's
/// leave on today's state, obtains policy facts from the host port alone, and produces the
/// hold + meter batch to commit atomically with the intent.
#[allow(clippy::type_complexity)]
pub(crate) fn meter_nested_fill(
    gate: &Gate,
    read: &crate::ReadState,
    f: &call::Flight,
    judged: &judge::Judged,
    header: &ActHeader,
    outside: &[effect::OutsideRequest],
    times: Times,
) -> Result<Option<(Batch, HoldId, core_decls::grant::Holder, Vec<Id>)>, Refusal> {
    let mut metered_port = None;
    for req in outside {
        if let Some(port) = gate.ports.outside.get(&req.port)
            && port.meters_operation(req.operation.as_ref())
        {
            if metered_port.is_some() {
                return Err(conflict());
            }
            metered_port = Some((req, port.clone()));
        }
    }
    let Some((req, port)) = metered_port else {
        return Ok(None);
    };
    if outside.len() != 1 || f.hold.is_some() || gate.metered.is_some() {
        return Err(conflict());
    }
    let Origin::Nested {
        fills: Some(fill),
        bound,
        ..
    } = &f.origin
    else {
        return Err(unavailable());
    };
    let Some((bound_key, bound_rev)) = bound.last() else {
        return Err(unavailable());
    };
    let view = &read.snapshot;
    let Some(bound_row) = view.get(bound_key) else {
        return Err(unavailable());
    };
    if bound_row.version() != *bound_rev || bound_row.place != judged.input.place {
        return Err(unavailable());
    }
    let Some(auth_receipt) = commit::read_receipt(view, &ReceiptId(bound_row.stamp.basis)) else {
        return Err(unavailable());
    };
    if auth_receipt.end != ReceiptEnd::Applied
        || auth_receipt.outer.is_some()
        || auth_receipt.carried.is_some()
        || auth_receipt.proved.is_none()
        || auth_receipt.actor.kind != core_decls::grant::HolderKind::Person
        || auth_receipt.for_whom != auth_receipt.actor
        || auth_receipt.place != judged.input.place
        || bound_row.stamp.who != auth_receipt.actor.id
        || !auth_receipt.changed.contains(bound_key)
    {
        return Err(unavailable());
    }
    let Some(order_verb_row) = gate.verbs.get(&auth_receipt.verb) else {
        return Err(unavailable());
    };
    if order_verb_row.owner != fill.by_pack {
        return Err(unavailable());
    }
    let person_id = auth_receipt.actor.id;
    let person = core_people::PersonId(person_id);
    if !read.folded.people.is_in(&person) {
        return Err(unavailable());
    }
    let beneficiary = core_decls::grant::Holder::person(person);
    let beneficiary_actor = judge::ProvedActor::Carried {
        outer: f.call,
        first: beneficiary,
        chain: vec![beneficiary],
        owner_grade: false,
        sign_in_alone: false,
    };
    let authorizer_power = judge::judge_power_under(
        read,
        &order_verb_row.entry.decl,
        &order_verb_row.entry.decl.power,
        core_grant::Reach::At(judged.input.place),
        &beneficiary_actor,
        None,
        &judged.input.place,
    )
    .map_err(|_| unavailable())?;
    let mut quote = port.meter_quote(
        read,
        f.call,
        person_id,
        judged.input.place,
        req.operation.as_ref(),
        &req.request,
        times.authority,
    )?;
    // Gate alone binds quote.person from the proved authorizer receipt.
    quote.person = person_id;
    if quote.mode != Mode::Measured
        || quote.request.hold.held_for != HeldFor::Act(f.call.0)
        || find(view, quote.effect)?.is_some()
    {
        return Err(conflict());
    }
    let extra_under: Vec<Id> = authorizer_power
        .allowed
        .under
        .iter()
        .filter_map(|u| u.basis.grant().map(|g| g.0))
        .collect();
    let mut meter_header = header.clone();
    meter_header.for_whom = beneficiary;
    for g in &extra_under {
        if !meter_header.under.contains(g) {
            meter_header.under.push(*g);
        }
    }
    // Tightest maxima across the authorizer and holders on the way; permission comes ONLY from
    // authorizer_power (never from a pack or holder on the way).
    let mut meter_judged = judged.clone();
    meter_judged.for_whom = beneficiary;
    for (&line_id, &most) in &authorizer_power.allowed.line_maxima {
        meter_judged
            .power
            .allowed
            .line_maxima
            .entry(line_id)
            .and_modify(|m| *m = (*m).min(most))
            .or_insert(most);
    }
    let line = limits::authorize(gate, view, &quote, &meter_judged)?;
    let intent = IntentKey {
        call: f.call,
        number: 0,
    };
    let reservation = Reservation {
        header: &meter_header,
        quote: &quote,
        line,
        request: f.request,
        explicit_beneficiary: true,
        intent: Some(intent),
        issuer_cap: None,
        nested_payer: Some((person_id, &authorizer_power)),
        authorizer_verb: Some(auth_receipt.verb.clone()),
        bound_row: Some((bound_key.clone(), *bound_rev)),
        auto_settle: false,
        price_at: None,
        extra_checks: Batch::new(),
        absolute_end: None,
        price_bound: None,
        unit_divisor: None,
        book_joined: false,
        mark_started: false,
    };
    match reservation.propose(gate, read, view, &meter_judged)? {
        Proposal::Reserved(batch, admission) => Ok(Some((
            batch,
            admission.lease.hold,
            beneficiary,
            extra_under,
        ))),
        Proposal::Blocked(_) => Err(no_room()),
    }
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

/// `effect` as this issuer's record has it, for the act `asking`, at `place` alone.
pub(crate) fn read_effect_money(
    gate: &Gate,
    effect: Id,
    place: Place,
    asking: CallId,
) -> Result<EffectMoney, Refusal> {
    gate.serves()?;
    let view = gate.store.snapshot();
    let Some((meter, _)) = find(&view, effect)? else {
        let refused = view
            .get(&budget::key(budget::FACT, b'x', &effect.to_stored()))
            .is_some();
        return Ok(if refused {
            EffectMoney::NoRoom
        } else {
            EffectMoney::None
        });
    };
    if meter.place != place || meter.quote.request.issuer != MachineId(gate.machine) {
        return Ok(EffectMoney::None);
    }
    let lease = &meter.admission.lease;
    let seen = LeaseSeen {
        line: lease.line.0,
        generation: lease.generation,
        hold: lease.hold.0,
        take: lease.take,
        amount: meter.quote.request.hold.amount,
        unit: meter.quote.request.hold.unit.name.clone(),
        payer: meter.payer,
        person: meter.quote.person,
        account: meter.quote.account.clone(),
        provider: meter.quote.provider.clone(),
        under: stored(&view, &meter.admission.receipt)?.under,
        restrictions: meter
            .quote
            .restrictions
            .iter()
            .map(|r| (r.row.clone(), r.version))
            .collect(),
        own: meter.call == asking,
    };
    Ok(match &meter.closed {
        Some((End::NotSent { .. }, _)) => EffectMoney::Returned,
        Some(_) => EffectMoney::Settled(seen),
        None => EffectMoney::Reserved(seen),
    })
}

/// Returns `(hold_id, booked_seconds)` for a verified home `ComputeSeconds` meter admission
/// covering `place`, retained after settlement. Never infers a booking without a persisted
/// home meter admission.
pub(crate) fn read_booking(
    gate: &Gate,
    effect: Id,
    place: Place,
) -> Result<Option<(Id, u64)>, Refusal> {
    gate.serves()?;
    let view = gate.store.snapshot();
    let Some((meter, _)) = find(&view, effect)? else {
        return Ok(None);
    };
    if meter.quote.request.issuer != MachineId(gate.machine)
        || meter.quote.request.hold.unit.class != UnitClass::ComputeSeconds
        || matches!(meter.closed, Some((End::NotSent { .. }, _)))
    {
        return Ok(None);
    }
    let Some(line) = core_line::read_line(&view, &meter.admission.lease.line) else {
        return Ok(None);
    };
    if !place.is_inside(&line.place) && line.place != core_vault::log::log_place() {
        return Ok(None);
    }
    Ok(Some((
        meter.admission.lease.hold.0,
        meter.quote.request.hold.amount,
    )))
}

/// Verifies that a persisted `NoRoom` row in `budget.fact` belongs to `asking_pack`, `place`,
/// and `beneficiary` via the refused receipt that wrote it.
fn refused_fact_owned_by(
    gate: &Gate,
    view: &dyn View,
    fact_key: &RowKey,
    fact_row: &core_rows::store::Row,
    asking_pack: &Name,
    place: Place,
    beneficiary: core_decls::grant::Holder,
) -> bool {
    let line_covers_place = fact_row.place == place
        || place.is_inside(&fact_row.place)
        || fact_row.place == core_vault::log::log_place();
    if !line_covers_place {
        return false;
    }
    let Some(fact_receipt) = commit::read_receipt(view, &ReceiptId(fact_row.stamp.basis)) else {
        return false;
    };
    if fact_receipt.end != ReceiptEnd::Refused
        || fact_receipt.word.as_ref() != Some(&no_room().word)
        || fact_receipt.place != place
        || fact_receipt.for_whom != beneficiary
        || !fact_receipt.changed.contains(fact_key)
    {
        return false;
    }
    gate.verbs
        .get(&fact_receipt.verb)
        .is_some_and(|verb_row| verb_row.owner == *asking_pack)
}

/// Verifies that a persisted `gate.meter` row for `effect` belongs to `asking_pack`, `place`,
/// and `beneficiary` via its persisting admission receipt and row provenance.
fn meter_owned_by(
    gate: &Gate,
    view: &dyn View,
    effect: Id,
    asking_pack: &Name,
    place: Place,
    beneficiary: core_decls::grant::Holder,
) -> Result<bool, Refusal> {
    let meter_key = key(b'e', effect);
    let Some(meter_row) = view.get(&meter_key) else {
        return Ok(false);
    };
    if meter_row.place != place {
        return Ok(false);
    }
    let meter: Meter = meter_row.read_in_form().map_err(|_| unavailable())?;
    if meter.imported()
        || meter.place != place
        || meter.quote.effect != effect
        || meter.quote.request.issuer != MachineId(gate.machine)
        || beneficiary.person_id() != Some(meter.quote.person)
    {
        return Ok(false);
    }
    let Some(admission_receipt) = commit::read_receipt(view, &meter.admission.receipt) else {
        return Ok(false);
    };
    if !matches!(
        admission_receipt.end,
        ReceiptEnd::Applied | ReceiptEnd::IntentWritten
    ) || admission_receipt.machine != gate.machine
        || admission_receipt.place != place
        || admission_receipt.for_whom != beneficiary
        || !admission_receipt.changed.contains(&meter_key)
    {
        return Ok(false);
    }
    let owner_verb = meter
        .authorizer_verb
        .as_ref()
        .unwrap_or(&admission_receipt.verb);
    Ok(gate
        .verbs
        .get(owner_verb)
        .is_some_and(|verb_row| verb_row.owner == *asking_pack))
}

fn pin_is_active(view: &dyn View, pin: &core_pack_api::Pin) -> bool {
    if pin.name == core_pack::CORE {
        return true;
    }
    let Ok(read) = core_pack::read_row(view, &pin.name) else {
        return false;
    };
    core_pack::route_open(read.as_ref().map(|(_, row)| row), pin).is_ok()
}

/// Confirms that `asking_pack` has an active declaration in `tables.pins` that can reach
/// `(port, operation)` either directly or transitively through active declared port fills.
/// Fails closed (`false`) whenever no active verb in `tables.pins` declares `(port, operation)`.
fn pack_can_reach_outside_op(
    view: &dyn View,
    tables: &core_pack::Tables,
    asking_pack: &Name,
    port: &Name,
    operation: &Name,
) -> bool {
    let active_pins: Vec<&core_pack_api::Pin> = tables
        .pins
        .iter()
        .filter(|pin| pin_is_active(view, pin))
        .collect();
    let matches_line = |call: &core_pack_api::PortCall, p: &Name, op: &Name| {
        call.port == *p && call.operation == *op
    };
    let mut seen_ports: Vec<(Name, Name)> = vec![(port.clone(), operation.clone())];
    let mut work_ports: Vec<(Name, Name)> = vec![(port.clone(), operation.clone())];
    while let Some((line_port, line_op)) = work_ports.pop() {
        for pin in &active_pins {
            for v in tables.verbs_of(&pin.name) {
                if v.decl
                    .ports
                    .iter()
                    .any(|c| matches_line(c, &line_port, &line_op))
                {
                    if pin.name == *asking_pack {
                        return true;
                    }
                    if let Some(fill) = &v.decl.fills {
                        let next = (fill.port.clone(), fill.operation.clone());
                        if !seen_ports.contains(&next) {
                            seen_ports.push(next.clone());
                            work_ports.push(next);
                        }
                    }
                }
            }
        }
    }
    false
}

/// Read-only probe for whether an unbooked bound placement currently hits `gate.meter_no_room`
/// (either already recorded in `budget.fact` for `effect`, or rejected by the live home
/// admission policy). Scoped to orders whose authorizing receipt belongs to a verb of `asking_pack`.
/// Performs zero mutations and takes no holds.
#[allow(clippy::too_many_arguments)]
pub(crate) fn probe_shortage(
    gate: &Gate,
    asking_pack: &Name,
    effect: Id,
    ticket_key: &RowKey,
    place: Place,
    operation: &Name,
    frame: &effect::RequestFrame,
    times: Times,
) -> Result<bool, Refusal> {
    gate.serves()?;
    let read = gate.read_state(times);
    let view: &dyn View = &read.snapshot;
    let Some(bound_row) = view.get(ticket_key) else {
        return Ok(false);
    };
    if bound_row.place != place {
        return Ok(false);
    }
    let Some(auth_receipt) = commit::read_receipt(view, &ReceiptId(bound_row.stamp.basis)) else {
        return Ok(false);
    };
    if auth_receipt.end != ReceiptEnd::Applied
        || auth_receipt.outer.is_some()
        || auth_receipt.carried.is_some()
        || auth_receipt.proved.is_none()
        || auth_receipt.actor.kind != core_decls::grant::HolderKind::Person
        || auth_receipt.for_whom != auth_receipt.actor
        || auth_receipt.place != place
        || bound_row.stamp.who != auth_receipt.actor.id
        || !auth_receipt.changed.contains(ticket_key)
    {
        return Ok(false);
    }
    let Some(order_verb_row) = gate.verbs.get(&auth_receipt.verb) else {
        return Ok(false);
    };
    if order_verb_row.owner != *asking_pack {
        return Ok(false);
    }
    let person_id = auth_receipt.actor.id;
    let person = core_people::PersonId(person_id);
    if !read.folded.people.is_in(&person) {
        return Ok(false);
    }
    if meter_owned_by(gate, view, effect, asking_pack, place, auth_receipt.actor)? {
        return Ok(false);
    }
    let fact_key = limits::refused_effect(effect);
    if let Some(fact_row) = view.get(&fact_key)
        && refused_fact_owned_by(
            gate,
            view,
            &fact_key,
            &fact_row,
            asking_pack,
            place,
            auth_receipt.actor,
        )
    {
        return Ok(true);
    }
    if frame.body.is_empty() {
        return Ok(false);
    }
    let Some((port_name, port)) = gate
        .ports
        .outside
        .iter()
        .find(|(_, p)| p.meters_operation(Some(operation)))
    else {
        return Ok(false);
    };
    if !pack_can_reach_outside_op(view, &gate.tables, asking_pack, port_name, operation) {
        return Ok(false);
    }
    let port = port.clone();
    let probe_call = CallId(Id::of(
        core_base::fingerprint::Purpose::new("gate.meter.probe_shortage"),
        &[effect.as_bytes(), &times.authority.0.to_be_bytes()],
    ));
    let beneficiary = core_decls::grant::Holder::person(person);
    let beneficiary_actor = judge::ProvedActor::Carried {
        outer: probe_call,
        first: beneficiary,
        chain: vec![beneficiary],
        owner_grade: false,
        sign_in_alone: false,
    };
    let Ok(authorizer_power) = judge::judge_power_under(
        &read,
        &order_verb_row.entry.decl,
        &order_verb_row.entry.decl.power,
        core_grant::Reach::At(place),
        &beneficiary_actor,
        None,
        &place,
    ) else {
        return Ok(false);
    };
    let mut quote = match port.meter_quote(
        &read,
        probe_call,
        person_id,
        place,
        Some(operation),
        &frame.encode(),
        times.authority,
    ) {
        Ok(q) => q,
        Err(r) => return Ok(r.word == no_room().word),
    };
    quote.person = person_id;
    if quote.mode != Mode::Measured
        || quote.effect != effect
        || quote.request.hold.held_for != HeldFor::Act(probe_call.0)
        || meter_owned_by(
            gate,
            view,
            quote.effect,
            asking_pack,
            place,
            auth_receipt.actor,
        )?
    {
        return Ok(false);
    }
    if authorizer_power
        .allowed
        .line_maxima
        .get(&quote.request.hold.line.0)
        .is_some_and(|limit| *limit < quote.request.hold.amount)
    {
        return Ok(true);
    }
    let Ok(line) = quote.line(gate, view) else {
        return Ok(false);
    };
    if !place.is_inside(&line.place) && line.place != core_vault::log::log_place() {
        return Ok(false);
    }
    let room = match limits::probe_room(view, &quote, gate, &line, times) {
        Ok(room) => room,
        Err(r) => return Ok(r.word == no_room().word),
    };
    if room.short() {
        return Ok(true);
    }
    let Ok(cap) = budget::limit_in(gate, view, &line) else {
        return Ok(false);
    };
    let permission = judge::payer_permission(&read, person_id, &authorizer_power);
    let caller = judge::payer_caller(person_id, &permission, &authorizer_power);
    match core_line::hold_as(
        view,
        &effect::this_machine(gate),
        &caller,
        &quote.request.hold,
        cap,
    ) {
        Ok(_) => Ok(false),
        Err(r) => Ok(limits::hold_error(r).word == no_room().word),
    }
}

/// All active and settled metered uses across all places for the named/awaited issuer's policy
/// evaluation, including parent-tree identity (`tree: Some(person)` and `ancestors`).
pub(crate) fn active_uses_for_issuer(
    gate: &Gate,
    read: &crate::ReadState,
    exclude: Id,
) -> Result<Vec<crate::host::named::ActiveUse>, Refusal> {
    let view = &read.snapshot;
    let mut uses = Vec::new();
    for (_, row) in view.scan(&TABLE, b"e") {
        let meter: Meter = row.read_in_form().map_err(|_| budget::unavailable())?;
        let q = &meter.quote;
        if q.effect == exclude {
            continue;
        }
        let intent = meter.intent(view)?;
        if meter.stage(intent.as_ref()) == Stage::Returned {
            continue;
        }
        let hold = match meter.terminal() {
            Some(h) => h.clone(),
            None => match meter.current(view) {
                Ok(h) => h,
                Err(_) => continue,
            },
        };
        let occupied = hold.stage == HoldStage::Held;
        let unit = &q.request.hold.unit;
        uses.push(crate::host::named::ActiveUse {
            key: q.effect,
            line: crate::host::named::Line {
                provider: q.provider.clone(),
                payer: hold.payer,
                class: unit.class,
                unit: unit.name.clone(),
                cap: None,
            },
            place: meter.place,
            at: meter.reserved,
            account: Some(q.account.clone()),
            person: Some(q.person),
            tree: Some(q.person),
            project: None,
            purpose: None,
            ancestors: q.parents.clone(),
            held: if occupied { hold.amount } else { 0 },
            spent: hold.charged,
            occupies_slot: occupied,
        });
    }
    let _ = gate;
    Ok(uses)
}

/// Meters a non-named awaited outside send (e.g. `WireBody::send` on `wire_chat.provider.send`)
/// whenever its host port requires metering (`OutsidePort::meters_operation`).
/// Returns `Ok(None)` when no port requires metering, `Ok(Some((batch, hold)))` on admission,
/// or `Err((refusal, decision))` when held/denied before journalling.
#[allow(clippy::too_many_arguments)]
pub(crate) fn meter_awaited_send(
    gate: &mut Gate,
    read: &crate::ReadState,
    f: &call::Flight,
    judged: &judge::Judged,
    header: &ActHeader,
    outside: &[effect::OutsideRequest],
    after_hold: bool,
    times: Times,
) -> Result<Option<(Batch, HoldId)>, (Refusal, Option<EgressDecision>)> {
    let mut metered_port = None;
    for req in outside {
        if let Some(port) = gate.ports.outside.get(&req.port)
            && port.meters_operation(req.operation.as_ref())
        {
            if metered_port.is_some() {
                return Err((conflict(), None));
            }
            metered_port = Some((req, port.clone()));
        }
    }
    let Some((req, port)) = metered_port else {
        return Ok(None);
    };
    if outside.len() != 1 || f.hold.is_some() || gate.metered.is_some() {
        return Err((conflict(), None));
    }
    let intent = IntentKey {
        call: f.call,
        number: 0,
    };
    let effect_id = intent.sent_under();
    let view = &read.snapshot;
    let person_id = match judged.for_whom.person_id() {
        Some(p) => p,
        None => return Err((unavailable(), None)),
    };
    let mut quote = match port.meter_quote(
        read,
        f.call,
        person_id,
        judged.input.place,
        req.operation.as_ref(),
        &req.request,
        times.authority,
    ) {
        Ok(q) => q,
        Err(r) => {
            let (policy_version, policy_digest) = decision::policy_stamp(gate, view, None);
            let dec = EgressDecision {
                effect: effect_id,
                call: f.call,
                verb: header.verb.clone(),
                place: header.place,
                person: Some(person_id),
                provider: None,
                account: None,
                line: None,
                hold: None,
                quote_amount: None,
                room: None,
                shortfall: None,
                policy_version,
                policy_digest,
                outcome: EgressOutcome::Held,
                word: Some(r.word.clone()),
                at: times.authority,
            };
            return Err((r, Some(dec)));
        }
    };
    quote.person = person_id;
    let line_id = quote.request.hold.line;
    let (policy_version, policy_digest) = decision::policy_stamp(gate, view, Some(line_id));
    let base_decision = |outcome: EgressOutcome,
                         word: Option<Name>,
                         hold: Option<HoldId>,
                         room: Option<u64>,
                         shortfall: Option<u64>| EgressDecision {
        effect: effect_id,
        call: f.call,
        verb: header.verb.clone(),
        place: header.place,
        person: Some(person_id),
        provider: Some(quote.provider.clone()),
        account: Some(quote.account.clone()),
        line: Some(line_id),
        hold,
        quote_amount: Some(quote.request.hold.amount),
        room,
        shortfall,
        policy_version,
        policy_digest,
        outcome,
        word,
        at: times.authority,
    };
    if quote.mode != Mode::Measured
        || quote.request.hold.held_for != HeldFor::Act(f.call.0)
        || quote.effect != effect_id
        || find(view, quote.effect).map_err(|r| (r, None))?.is_some()
    {
        return Err((
            conflict(),
            Some(base_decision(
                EgressOutcome::Denied,
                Some(conflict().word),
                None,
                None,
                None,
            )),
        ));
    }
    let line = match limits::authorize(gate, view, &quote, judged) {
        Ok(line) => line,
        Err(r) => {
            return Err((
                r.clone(),
                Some(base_decision(
                    EgressOutcome::Held,
                    Some(r.word),
                    None,
                    None,
                    None,
                )),
            ));
        }
    };
    if let Err(r) = limits::still_authorized(gate, &header.under, times.authority) {
        return Err((
            r.clone(),
            Some(base_decision(
                EgressOutcome::Denied,
                Some(r.word),
                None,
                None,
                None,
            )),
        ));
    }
    let line_cap = match budget::limit_in(gate, view, &line) {
        Ok(core_line::Cap::AtMost(n)) => Some(n),
        Ok(core_line::Cap::Uncapped) => None,
        Err(r) => {
            return Err((
                r.clone(),
                Some(base_decision(
                    EgressOutcome::Held,
                    Some(r.word),
                    None,
                    None,
                    None,
                )),
            ));
        }
    };
    let line_room = line_cap.and_then(|cap| {
        core_line::read_line_count(view, &line.line)
            .ok()
            .map(|c| cap.saturating_sub(c.held.saturating_add(c.spent)))
    });
    let mut room_seen: Option<u64> = line_room;
    let mut shortfall_seen: Option<u64> =
        room_seen.map(|rm| quote.request.hold.amount.saturating_sub(rm));
    if let Some(issuer) = gate.ports.named_issuer.as_ref().cloned() {
        let verified = match effect::verified_limits(
            read,
            header.actor,
            header.for_whom,
            effect_id,
            issuer.reads(),
        ) {
            Ok(v) => v,
            Err(r) => {
                return Err((
                    r.clone(),
                    Some(base_decision(
                        EgressOutcome::Held,
                        Some(r.word),
                        None,
                        room_seen,
                        shortfall_seen,
                    )),
                ));
            }
        };
        let active_uses = match active_uses_for_issuer(gate, read, effect_id) {
            Ok(u) => u,
            Err(r) => {
                return Err((
                    r.clone(),
                    Some(base_decision(
                        EgressOutcome::Held,
                        Some(r.word),
                        None,
                        room_seen,
                        shortfall_seen,
                    )),
                ));
            }
        };
        let (r_val, _) = decision::room_and_shortfall(
            &verified.bytes,
            &quote,
            header.place,
            line.payer,
            times.authority,
            line_cap,
            &active_uses,
            None,
            None,
        );
        room_seen = match (r_val, line_room) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        shortfall_seen = room_seen.map(|rm| quote.request.hold.amount.saturating_sub(rm));
        let facts = crate::host::named::Facts {
            sent_under: effect_id,
            key: req.port.clone(),
            name: quote.provider.clone(),
            digest: effect::rows::request_digest(&req.port, &req.request),
            transport: core_pack_api::outside::named::Transport::Json,
            quote: core_pack_api::outside::named::Quote::default(),
            reported: core_pack_api::outside::named::Reported::default(),
        };
        let context = crate::host::named::IssuerFacts {
            line: crate::host::named::Line {
                provider: quote.provider.clone(),
                payer: line.payer,
                class: line.unit.class,
                unit: line.unit.name.clone(),
                cap: line_cap,
            },
            place: header.place,
            account: Some(quote.account.clone()),
            person: Some(quote.person),
            tree: Some(quote.person),
            project: None,
            purpose: None,
            ancestors: quote.parents.clone(),
            at: times.authority,
            active_uses,
            amount: quote.request.hold.amount,
        };
        match issuer.issue(&verified, &facts, &context) {
            Ok(issued) => {
                if issued.scope != header.place
                    || issued.unit != line.unit
                    || issued.amount != quote.request.hold.amount
                    || (line.unit.class == UnitClass::Cash && issued.amount == 0)
                {
                    let r = conflict();
                    return Err((
                        r.clone(),
                        Some(base_decision(
                            EgressOutcome::Denied,
                            Some(r.word),
                            None,
                            room_seen,
                            shortfall_seen,
                        )),
                    ));
                }
            }
            Err(r) => {
                return Err((
                    r.clone(),
                    Some(base_decision(
                        EgressOutcome::Held,
                        Some(r.word),
                        None,
                        room_seen,
                        shortfall_seen,
                    )),
                ));
            }
        }
    } else if line.unit.class == UnitClass::Cash
        && quote.restrictions.is_empty()
        && line_cap.is_none()
    {
        let r = unavailable();
        return Err((
            r.clone(),
            Some(base_decision(
                EgressOutcome::Held,
                Some(r.word),
                None,
                Some(0),
                Some(quote.request.hold.amount),
            )),
        ));
    }
    let reservation = Reservation {
        header,
        quote: &quote,
        line,
        request: f.request,
        explicit_beneficiary: header.actor != header.for_whom,
        intent: Some(intent),
        issuer_cap: line_cap,
        nested_payer: None,
        authorizer_verb: None,
        bound_row: None,
        auto_settle: true,
        price_at: None,
        extra_checks: Batch::new(),
        absolute_end: None,
        price_bound: None,
        unit_divisor: None,
        book_joined: false,
        mark_started: false,
    };
    match reservation.propose(gate, read, view, judged) {
        Ok(Proposal::Reserved(batch, admission)) => {
            let outcome = if after_hold {
                EgressOutcome::ApprovedAfterHold
            } else {
                EgressOutcome::Admitted
            };
            let dec = base_decision(
                outcome,
                None,
                Some(admission.lease.hold),
                room_seen,
                Some(0),
            );
            let dec_batch = decision::record_batch(gate, read, dec).map_err(|r| (r, None))?;
            Ok(Some((batch.and(dec_batch), admission.lease.hold)))
        }
        Ok(Proposal::Blocked(_)) => {
            let r = no_room();
            Err((
                r.clone(),
                Some(base_decision(
                    EgressOutcome::Held,
                    Some(r.word),
                    None,
                    room_seen,
                    shortfall_seen,
                )),
            ))
        }
        Err(r) => Err((
            r.clone(),
            Some(base_decision(
                EgressOutcome::Held,
                Some(r.word),
                None,
                room_seen,
                shortfall_seen,
            )),
        )),
    }
}

/// Settles or returns an `auto_settle` metered hold when its awaited intent closes in `step::record`,
/// and retires the call continuation pointer so the waiting act can resume cleanly.
pub(crate) fn auto_close(
    gate: &Gate,
    view: &dyn View,
    call: &CallId,
    hold: &HoldId,
    outcomes: &[(u16, IntentOutcome)],
    times: Times,
) -> Result<Batch, Refusal> {
    let Some(effect) = pointer(view, &key(b'h', hold.0))? else {
        return Ok(Batch::new());
    };
    let (mut meter, version) = load(view, effect)?;
    if !meter.auto_settle || meter.terminal().is_some() {
        return Ok(Batch::new());
    }
    let mut extra = Batch::new();
    let call_ptr = key(b'c', call.0);
    if view.get(&call_ptr).and_then(|r| r.read::<Id>()) == Some(effect) {
        extra = extra.and(budget::pin(view, call_ptr.clone()).delete(call_ptr));
    }
    let lease = &meter.admission.lease;
    let here = effect::this_machine(gate);
    if outcomes
        .iter()
        .any(|(_, o)| matches!(o, IntentOutcome::NotConfirmed))
    {
        core_line::on_unknown_outcome(view, hold)?;
        return Ok(extra);
    }
    let (terminal, line_batch) = if outcomes
        .iter()
        .any(|(_, o)| matches!(o, IntentOutcome::Sent { .. }))
    {
        let start = meter.started.unwrap_or(meter.reserved);
        let settled = core_line::settle(view, &here, hold, None)?;
        if meter.quote.request.hold.unit.class == UnitClass::Cash {
            meter.cash = Some(meter.quote.request.hold.amount);
        }
        let evidence = Id::of(PURPOSE_AUTO_END, &[&effect.to_stored(), b"sent"]);
        (
            End::Measured {
                evidence,
                start,
                empty: times.authority.max(start),
            },
            settled,
        )
    } else {
        let before = outcomes.iter().all(|(_, o)| {
            matches!(
                o,
                IntentOutcome::Failed {
                    before_send: true,
                    ..
                }
            )
        });
        let why = if before {
            NotHappened::RefusedBeforeSent
        } else {
            NotHappened::SurelyNotSent
        };
        let returned = core_line::give_back_take(view, &here, hold, lease.take, why)?;
        let evidence = Id::of(PURPOSE_AUTO_END, &[&effect.to_stored(), b"not_sent"]);
        (End::NotSent { evidence }, returned)
    };
    meter.closed = Some((terminal, binding::held_in(&line_batch)?));
    meter.receipts.push(ReceiptId(commit::basis_of_next(
        gate,
        call,
        ReceiptEnd::OutcomeRecorded,
    )));
    let closed_window = limits::closed(view, &meter)?;
    Ok(line_batch
        .and(closed_window)
        .and(meter.write(Expected::Version(version))?)
        .and(extra))
}

/// Builds an `EgressDecision` for a guarded intent on the `step.rs` path, reading line/provider/
/// account/quote facts from any standing meter or hold row and stamping current policy version/digest.
pub(crate) fn decision_for_intent(
    gate: &Gate,
    view: &dyn View,
    row: &IntentRow,
    outcome: EgressOutcome,
    word: Option<Name>,
    times: Times,
) -> EgressDecision {
    let effect_id = row.key.sent_under();
    let meter = row
        .hold
        .and_then(|h| pointer(view, &key(b'h', h.0)).ok().flatten())
        .and_then(|eff| find(view, eff).ok().flatten())
        .map(|(m, _)| m);
    let hold_row = row.hold.and_then(|h| core_line::read_hold_row(view, &h));
    let line = meter
        .as_ref()
        .map(|m| m.admission.lease.line)
        .or_else(|| hold_row.as_ref().map(|h| h.line));
    let (policy_version, policy_digest) = decision::policy_stamp(gate, view, line);
    let quote_amount = meter
        .as_ref()
        .map(|m| m.quote.request.hold.amount)
        .or_else(|| hold_row.as_ref().map(|h| h.amount));
    let (room, shortfall) = if let Some(line_id) = line
        && let Some(line_row) = core_line::read_line(view, &line_id)
        && gate.tables.keys.get(&core_line::KEY_CAP).is_some()
    {
        match budget::limit_in(gate, view, &line_row) {
            Ok(core_line::Cap::AtMost(cap)) => {
                let count = core_line::read_line_count(view, &line_id).unwrap_or_default();
                let left = cap.saturating_sub(count.held.saturating_add(count.spent));
                let sf = quote_amount.map(|q| q.saturating_sub(left));
                (Some(left), sf)
            }
            _ => (None, None),
        }
    } else {
        (None, None)
    };
    EgressDecision {
        effect: effect_id,
        call: row.key.call,
        verb: row.verb.clone(),
        place: row.place,
        person: row.for_whom.person_id(),
        provider: meter.as_ref().map(|m| m.quote.provider.clone()),
        account: meter.as_ref().map(|m| m.quote.account.clone()),
        line,
        hold: row.hold,
        quote_amount,
        room,
        shortfall,
        policy_version,
        policy_digest,
        outcome,
        word,
        at: times.authority,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::{LookUp, OutsidePort, RequestFrame, SendOutcome};
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::tick::{self, CoreCommit};
    use core_base::fingerprint::Purpose;
    use core_line::{HoldRequest, LineSpec, Unit};
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, Pin, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version,
        read_input,
    };
    use core_rows::scope::Axis;
    use core_rows::store::{KindDecl, Shape};
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    const ALPHA: Name = Name::new("alpha");
    const ALPHA_ROW: Name = Name::new("alpha.row");
    const ALPHA_WRITE: Name = Name::new("alpha.write");
    const ALPHA_UNDO: Name = Name::new("alpha.undo");
    const ALPHA_EFF: Name = Name::new("alpha.eff");
    const ALPHA_FORM: Name = Name::new("alpha.form");
    const ALPHA_HOST: Name = Name::new("alpha.host");
    const ALPHA_LAUNCH: Name = Name::new("alpha.host.launch");

    const BETA: Name = Name::new("beta");
    const BETA_ROW: Name = Name::new("beta.row");
    const BETA_WRITE: Name = Name::new("beta.write");
    const BETA_UNDO: Name = Name::new("beta.undo");
    const BETA_EFF: Name = Name::new("beta.eff");
    const BETA_FORM: Name = Name::new("beta.form");

    const GAMMA: Name = Name::new("gamma");
    const GAMMA_ROW: Name = Name::new("gamma.row");
    const GAMMA_WRITE: Name = Name::new("gamma.write");
    const GAMMA_UNDO: Name = Name::new("gamma.undo");
    const GAMMA_EFF: Name = Name::new("gamma.eff");
    const GAMMA_FORM: Name = Name::new("gamma.form");

    const SECONDS: Name = Name::new("alpha.seconds");
    const TEST_P: Purpose = Purpose::new("test.gate.meter.probe_shortage");

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn tid(tag: &str) -> Id {
        Id::of(TEST_P, &[tag.as_bytes()])
    }

    fn place_named(tag: &str) -> Place {
        Place {
            relationship: Axis::One(tid(tag)),
            ..core_vault::log::log_place()
        }
    }

    fn pack_decl(
        pack: Name,
        row: Name,
        write: Name,
        undo: Name,
        eff: Name,
        form: Name,
        with_host: bool,
    ) -> Declaration {
        let mut d = Declaration::new(pack, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(row.clone(), row, Shape::Table)];
        d.effects = vec![EffectDecl {
            name: eff.clone(),
            guarded: false,
        }];
        let mut write_verb = VerbDecl::write(
            write.clone(),
            form.clone(),
            form.clone(),
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::ByVerb { verb: undo.clone() },
            std::slice::from_ref(&eff),
        );
        if with_host {
            d.ports_offered = vec![PortDecl::new(ALPHA_HOST, form.clone(), form.clone()).with(
                PortOperation::new(
                    ALPHA_LAUNCH,
                    Reach::EffectOutside,
                    form.clone(),
                    form.clone(),
                ),
            )];
            write_verb = write_verb.calling(ALPHA_HOST, ALPHA_LAUNCH);
        }
        let undo_verb = VerbDecl::write(
            undo,
            form.clone(),
            form,
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::ByVerb { verb: write },
            &[eff],
        );
        d.verbs = vec![write_verb, undo_verb];
        d
    }

    struct WriteBody {
        decl: Declaration,
        row_kind: Name,
    }

    impl CompiledBody for WriteBody {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let verb = self
                .decl
                .verbs
                .iter()
                .find(|v| &v.name == name)
                .ok_or_else(|| Refusal::new(crate::words::NO_SUCH_VERB, "no verb"))?;
            let read = read_input(verb, &cx.place, input)?;
            let key_id = Id::of(TEST_P, &[&read.args]);
            let rk = RowKey::by_id(self.row_kind.clone(), key_id);
            Ok(Answer {
                batch: Batch::new().put(Draft::of(rk, self.row_kind.clone(), cx.place, &read.args)),
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    struct MeteredTestPort {
        lines: Arc<Mutex<BTreeMap<Place, LineId>>>,
        amount: u64,
        quote_calls: Arc<AtomicUsize>,
    }

    impl OutsidePort for MeteredTestPort {
        fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
            SendOutcome::Failed {
                why: "probe only".into(),
            }
        }

        fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
            LookUp::CannotTell
        }

        fn meters_operation(&self, op: Option<&Name>) -> bool {
            op == Some(&ALPHA_LAUNCH)
        }

        fn meter_quote(
            &self,
            read: &crate::ReadState,
            call: CallId,
            person: Id,
            place: Place,
            _operation: Option<&Name>,
            request: &[u8],
            _now: Moment,
        ) -> Result<Quote, Refusal> {
            self.quote_calls.fetch_add(1, Ordering::SeqCst);
            let frame = RequestFrame::read(request).ok_or_else(unavailable)?;
            if frame.body.is_empty() {
                return Err(unavailable());
            }
            let line_id = *self
                .lines
                .lock()
                .unwrap()
                .get(&place)
                .ok_or_else(unavailable)?;
            let line = core_line::read_line(&read.snapshot, &line_id).ok_or_else(unavailable)?;
            Ok(Quote {
                request: IssuerRequest {
                    issuer: line.issuer,
                    generation: line.generation,
                    hold: HoldRequest {
                        line: line_id,
                        amount: self.amount,
                        unit: line.unit,
                        held_for: HeldFor::Act(call.0),
                    },
                },
                effect: Id::of(TEST_P, &[&frame.body]),
                client: line.issuer,
                person,
                provider: "home".into(),
                account: "local".into(),
                parents: Vec::new(),
                mode: Mode::Measured,
                quantum_ms: 1_000,
                units: 1,
                restrictions: Vec::new(),
            })
        }
    }

    fn call_owner(
        gate: &mut Gate,
        tag: &[u8],
        verb: Name,
        args: Vec<u8>,
        place: Place,
        ms: u64,
    ) -> CallAnswer {
        let call = CallId::of(&[tag]);
        let req = CallReq {
            call,
            verb,
            input: ActInput {
                args,
                ..ActInput::default()
            }
            .encode(),
            presented: gate.present_signing_key(call, at(ms)).unwrap(),
            place,
            for_whom: None,
        };
        gate.call(req, at(ms))
    }

    #[test]
    fn probe_shortage_enforces_ownership_and_binds_refused_fact_to_pack_and_place() {
        let alpha_decl = pack_decl(
            ALPHA,
            ALPHA_ROW,
            ALPHA_WRITE,
            ALPHA_UNDO,
            ALPHA_EFF,
            ALPHA_FORM,
            true,
        );
        let beta_decl = pack_decl(
            BETA, BETA_ROW, BETA_WRITE, BETA_UNDO, BETA_EFF, BETA_FORM, false,
        );
        let shared_lines = Arc::new(Mutex::new(BTreeMap::new()));
        let quote_calls = Arc::new(AtomicUsize::new(0));
        let mut ports = crate::Ports::default();
        ports.outside.insert(
            ALPHA_HOST,
            Arc::new(MeteredTestPort {
                lines: shared_lines.clone(),
                amount: 80,
                quote_calls: quote_calls.clone(),
            }),
        );
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: core_secret::Keystore::in_memory(),
            compiled: vec![alpha_decl.clone(), beta_decl.clone()],
            bodies: vec![
                Arc::new(WriteBody {
                    decl: alpha_decl.clone(),
                    row_kind: ALPHA_ROW,
                }),
                Arc::new(WriteBody {
                    decl: beta_decl.clone(),
                    row_kind: BETA_ROW,
                }),
            ],
            ports,
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: at(1000),
        })
        .unwrap();
        let root = core_vault::log::log_place();
        for (tag, decl, ms) in [
            (b"inst-a".as_slice(), &alpha_decl, 1010),
            (b"inst-b".as_slice(), &beta_decl, 1020),
        ] {
            assert!(matches!(
                call_owner(
                    &mut gate,
                    tag,
                    core_pack::verbs::INSTALL,
                    decl.encode(),
                    root,
                    ms
                ),
                CallAnswer::Done { .. }
            ));
        }
        gate.tick(at(1030), crate::tick::TickBudget::default());

        let place_a = place_named("place-a");
        let place_b = place_named("place-b");
        let owner = gate.first_person().unwrap().0;

        // Write valid direct person-authored rows for alpha and beta at both places.
        for (tag, verb, arg, place, ms) in [
            (
                b"wa".as_slice(),
                ALPHA_WRITE,
                b"alpha-a".as_slice(),
                place_a,
                1040,
            ),
            (
                b"wb".as_slice(),
                ALPHA_WRITE,
                b"alpha-b".as_slice(),
                place_b,
                1050,
            ),
            (
                b"ba".as_slice(),
                BETA_WRITE,
                b"beta-a".as_slice(),
                place_a,
                1060,
            ),
            (
                b"bb".as_slice(),
                BETA_WRITE,
                b"beta-b".as_slice(),
                place_b,
                1070,
            ),
        ] {
            assert!(matches!(
                call_owner(&mut gate, tag, verb, arg.to_vec(), place, ms),
                CallAnswer::Done { .. }
            ));
        }
        let alpha_ticket_a = RowKey::by_id(ALPHA_ROW, Id::of(TEST_P, &[b"alpha-a"]));
        let alpha_ticket_b = RowKey::by_id(ALPHA_ROW, Id::of(TEST_P, &[b"alpha-b"]));
        let beta_row_a = RowKey::by_id(BETA_ROW, Id::of(TEST_P, &[b"beta-a"]));
        let beta_row_b = RowKey::by_id(BETA_ROW, Id::of(TEST_P, &[b"beta-b"]));
        let dummy_key = RowKey::by_id(ALPHA_ROW, tid("nonexistent"));

        // Open a ComputeSeconds line at place_a with cap = 50.
        let spec = LineSpec {
            payer: owner,
            issuer: Some(MachineId(gate.machine)),
            unit: Unit::new(UnitClass::ComputeSeconds, SECONDS),
            place: place_a,
        };
        let (line, open_batch) = core_line::open_line(
            &gate.store.snapshot(),
            &effect::this_machine(&gate),
            &spec,
            owner,
        )
        .unwrap();
        let open_commit = CoreCommit::new(&gate, Name::new("test.line"), b"open").batch(open_batch);
        tick::land(&mut gate, open_commit, at(1080)).unwrap();
        let cap_batch = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &core_line::KEY_CAP,
            core_line::cap_place(&line),
            core_setting::Value::Int(50),
        )
        .unwrap();
        let cap_commit = CoreCommit::new(&gate, Name::new("test.cap"), b"cap").batch(cap_batch);
        tick::land(&mut gate, cap_commit, at(1090)).unwrap();
        shared_lines.lock().unwrap().insert(place_a, line);

        // 1. Persist a genuine NoRoom `budget.fact` row for alpha's `effect_no_room` at place_a.
        let effect_no_room = tid("alpha-no-room-effect");
        let block_call = CallId::of(&[b"alpha-blocked"]);
        let block_req = CallReq {
            call: block_call,
            verb: ALPHA_WRITE,
            input: ActInput::default().encode(),
            presented: gate.present_signing_key(block_call, at(1100)).unwrap(),
            for_whom: None,
            place: place_a,
        };
        let block_quote = Quote {
            request: IssuerRequest {
                issuer: MachineId(gate.machine),
                generation: 1,
                hold: HoldRequest {
                    line,
                    amount: 80,
                    unit: spec.unit.clone(),
                    held_for: HeldFor::Act(block_call.0),
                },
            },
            effect: effect_no_room,
            client: MachineId(gate.machine),
            person: owner,
            provider: "home".into(),
            account: "local".into(),
            parents: Vec::new(),
            mode: Mode::Measured,
            quantum_ms: 1_000,
            units: 1,
            restrictions: Vec::new(),
        };
        let refused = gate
            .reserve_metered(&block_req, &block_quote, at(1100))
            .unwrap_err();
        assert_eq!(refused.word, no_room().word);

        let empty_frame = RequestFrame::default();
        let live_frame = RequestFrame {
            host: ALPHA_HOST.as_str().into(),
            method: "POST".into(),
            path: "/launch".into(),
            body: b"launch-payload".to_vec(),
            ..RequestFrame::default()
        };

        // Positive: alpha sees its own persisted NoRoom fact at place_a (even with empty frame).
        assert!(
            probe_shortage(
                &gate,
                &ALPHA,
                effect_no_room,
                &alpha_ticket_a,
                place_a,
                &ALPHA_LAUNCH,
                &empty_frame,
                at(1110),
            )
            .unwrap()
        );

        // Attack 1: beta with alpha's ticket_key -> false (asking_pack mismatch).
        assert!(
            !probe_shortage(
                &gate,
                &BETA,
                effect_no_room,
                &alpha_ticket_a,
                place_a,
                &ALPHA_LAUNCH,
                &live_frame,
                at(1110),
            )
            .unwrap()
        );

        // Attack 2: beta with dummy ticket_key and empty frame -> false (stopped before budget.fact).
        assert!(
            !probe_shortage(
                &gate,
                &BETA,
                effect_no_room,
                &dummy_key,
                place_a,
                &ALPHA_LAUNCH,
                &empty_frame,
                at(1110),
            )
            .unwrap()
        );

        // Attack 3: beta with beta's OWN valid row key at place_a -> false (NoRoom fact belongs to alpha).
        for frame in [&empty_frame, &live_frame] {
            assert!(
                !probe_shortage(
                    &gate,
                    &BETA,
                    effect_no_room,
                    &beta_row_a,
                    place_a,
                    &ALPHA_LAUNCH,
                    frame,
                    at(1110),
                )
                .unwrap()
            );
        }

        // Cross-place: place_b returns false even for alpha with a valid alpha row at place_b.
        assert!(
            !probe_shortage(
                &gate,
                &ALPHA,
                effect_no_room,
                &alpha_ticket_a,
                place_b,
                &ALPHA_LAUNCH,
                &empty_frame,
                at(1110),
            )
            .unwrap()
        );
        assert!(
            !probe_shortage(
                &gate,
                &ALPHA,
                effect_no_room,
                &alpha_ticket_b,
                place_b,
                &ALPHA_LAUNCH,
                &empty_frame,
                at(1110),
            )
            .unwrap()
        );
        assert!(
            !probe_shortage(
                &gate,
                &BETA,
                effect_no_room,
                &beta_row_b,
                place_b,
                &ALPHA_LAUNCH,
                &empty_frame,
                at(1110),
            )
            .unwrap()
        );

        // 2. Live metered outside port / exhausted cap path (NO budget.fact row for effect_live).
        // `MeteredTestPort` quotes `effect = Id::of(TEST_P, &[&frame.body])`, so `effect_live`
        // matches `live_frame.body` while a mismatched `effect` is rejected by `quote.effect == effect`.
        let effect_live = tid("launch-payload");
        assert!(
            probe_shortage(
                &gate,
                &ALPHA,
                effect_live,
                &alpha_ticket_a,
                place_a,
                &ALPHA_LAUNCH,
                &live_frame,
                at(1120),
            )
            .unwrap()
        );
        assert!(
            !probe_shortage(
                &gate,
                &ALPHA,
                tid("alpha-mismatched-effect"),
                &alpha_ticket_a,
                place_a,
                &ALPHA_LAUNCH,
                &live_frame,
                at(1120),
            )
            .unwrap()
        );
        assert!(
            !probe_shortage(
                &gate,
                &BETA,
                effect_live,
                &alpha_ticket_a,
                place_a,
                &ALPHA_LAUNCH,
                &live_frame,
                at(1120),
            )
            .unwrap()
        );
        assert!(
            !probe_shortage(
                &gate,
                &BETA,
                effect_live,
                &dummy_key,
                place_a,
                &ALPHA_LAUNCH,
                &empty_frame,
                at(1120),
            )
            .unwrap()
        );
        assert!(
            !probe_shortage(
                &gate,
                &BETA,
                effect_live,
                &beta_row_a,
                place_a,
                &ALPHA_LAUNCH,
                &live_frame,
                at(1120),
            )
            .unwrap()
        );
        assert!(
            !probe_shortage(
                &gate,
                &ALPHA,
                effect_live,
                &alpha_ticket_a,
                place_b,
                &ALPHA_LAUNCH,
                &live_frame,
                at(1120),
            )
            .unwrap()
        );
    }

    fn open_line_with_cap(
        gate: &mut Gate,
        owner: Id,
        place: Place,
        cap: i64,
        tag: &[u8],
        ms: u64,
    ) -> LineId {
        let spec = LineSpec {
            payer: owner,
            issuer: Some(MachineId(gate.machine)),
            unit: Unit::new(UnitClass::ComputeSeconds, SECONDS),
            place,
        };
        let (line, open_batch) = core_line::open_line(
            &gate.store.snapshot(),
            &effect::this_machine(gate),
            &spec,
            Id::of(TEST_P, &[tag]),
        )
        .unwrap();
        let open_commit = CoreCommit::new(gate, Name::new("test.line"), tag).batch(open_batch);
        tick::land(gate, open_commit, at(ms)).unwrap();
        let cap_batch = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &core_line::KEY_CAP,
            core_line::cap_place(&line),
            core_setting::Value::Int(cap),
        )
        .unwrap();
        let cap_commit = CoreCommit::new(gate, Name::new("test.cap"), tag).batch(cap_batch);
        tick::land(gate, cap_commit, at(ms + 1)).unwrap();
        line
    }

    fn live_frame_for(tag: &str) -> RequestFrame {
        RequestFrame {
            host: ALPHA_HOST.as_str().into(),
            method: "POST".into(),
            path: "/launch".into(),
            body: tag.as_bytes().to_vec(),
            ..RequestFrame::default()
        }
    }

    #[test]
    fn probe_shortage_fails_closed_when_no_active_pack_declares_outside_op() {
        // Case A: neither installed pack declares `(ALPHA_HOST, ALPHA_LAUNCH)` (`!any_declarer`).
        let alpha_decl = pack_decl(
            ALPHA,
            ALPHA_ROW,
            ALPHA_WRITE,
            ALPHA_UNDO,
            ALPHA_EFF,
            ALPHA_FORM,
            false,
        );
        let beta_decl = pack_decl(
            BETA, BETA_ROW, BETA_WRITE, BETA_UNDO, BETA_EFF, BETA_FORM, false,
        );
        let shared_lines = Arc::new(Mutex::new(BTreeMap::new()));
        let quote_calls = Arc::new(AtomicUsize::new(0));
        let mut ports = crate::Ports::default();
        ports.outside.insert(
            ALPHA_HOST,
            Arc::new(MeteredTestPort {
                lines: shared_lines.clone(),
                amount: 80,
                quote_calls: quote_calls.clone(),
            }),
        );
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: core_secret::Keystore::in_memory(),
            compiled: vec![alpha_decl.clone(), beta_decl.clone()],
            bodies: vec![
                Arc::new(WriteBody {
                    decl: alpha_decl.clone(),
                    row_kind: ALPHA_ROW,
                }),
                Arc::new(WriteBody {
                    decl: beta_decl.clone(),
                    row_kind: BETA_ROW,
                }),
            ],
            ports,
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: at(1000),
        })
        .unwrap();
        let root = core_vault::log::log_place();
        for (tag, decl, ms) in [
            (b"inst-a".as_slice(), &alpha_decl, 1010),
            (b"inst-b".as_slice(), &beta_decl, 1020),
        ] {
            assert!(matches!(
                call_owner(
                    &mut gate,
                    tag,
                    core_pack::verbs::INSTALL,
                    decl.encode(),
                    root,
                    ms
                ),
                CallAnswer::Done { .. }
            ));
        }
        gate.tick(at(1030), crate::tick::TickBudget::default());

        let place_a = place_named("place-a");
        let owner = gate.first_person().unwrap().0;
        for (tag, verb, arg, ms) in [
            (b"wa".as_slice(), ALPHA_WRITE, b"alpha-a".as_slice(), 1040),
            (b"ba".as_slice(), BETA_WRITE, b"beta-a".as_slice(), 1050),
        ] {
            assert!(matches!(
                call_owner(&mut gate, tag, verb, arg.to_vec(), place_a, ms),
                CallAnswer::Done { .. }
            ));
        }
        let alpha_ticket = RowKey::by_id(ALPHA_ROW, Id::of(TEST_P, &[b"alpha-a"]));
        let beta_ticket = RowKey::by_id(BETA_ROW, Id::of(TEST_P, &[b"beta-a"]));
        let line = open_line_with_cap(&mut gate, owner, place_a, 50, b"open-a", 1060);
        shared_lines.lock().unwrap().insert(place_a, line);

        let effect = tid("undeclared-live");
        let frame = live_frame_for("undeclared-live");
        for (pack, ticket) in [(&ALPHA, &alpha_ticket), (&BETA, &beta_ticket)] {
            assert!(
                !probe_shortage(
                    &gate,
                    pack,
                    effect,
                    ticket,
                    place_a,
                    &ALPHA_LAUNCH,
                    &frame,
                    at(1070),
                )
                .unwrap()
            );
        }
        assert_eq!(
            quote_calls.load(Ordering::SeqCst),
            0,
            "fail-closed reachability must never invoke port.meter_quote"
        );

        // Case B: a pack declaring `(ALPHA_HOST, ALPHA_LAUNCH)` is switched off -> still fails closed.
        let alpha_with_host = pack_decl(
            ALPHA,
            ALPHA_ROW,
            ALPHA_WRITE,
            ALPHA_UNDO,
            ALPHA_EFF,
            ALPHA_FORM,
            true,
        );
        let lines_b = Arc::new(Mutex::new(BTreeMap::new()));
        let quotes_b = Arc::new(AtomicUsize::new(0));
        let mut ports_b = crate::Ports::default();
        ports_b.outside.insert(
            ALPHA_HOST,
            Arc::new(MeteredTestPort {
                lines: lines_b.clone(),
                amount: 80,
                quote_calls: quotes_b.clone(),
            }),
        );
        let mut gate_b = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: core_secret::Keystore::in_memory(),
            compiled: vec![alpha_with_host.clone()],
            bodies: vec![Arc::new(WriteBody {
                decl: alpha_with_host.clone(),
                row_kind: ALPHA_ROW,
            })],
            ports: ports_b,
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: at(2000),
        })
        .unwrap();
        assert!(matches!(
            call_owner(
                &mut gate_b,
                b"inst-a-b",
                core_pack::verbs::INSTALL,
                alpha_with_host.encode(),
                root,
                2010
            ),
            CallAnswer::Done { .. }
        ));
        gate_b.tick(at(2020), crate::tick::TickBudget::default());
        assert!(matches!(
            call_owner(
                &mut gate_b,
                b"wa-b",
                ALPHA_WRITE,
                b"alpha-a".to_vec(),
                place_a,
                2030
            ),
            CallAnswer::Done { .. }
        ));
        let owner_b = gate_b.first_person().unwrap().0;
        let line_b = open_line_with_cap(&mut gate_b, owner_b, place_a, 50, b"open-b", 2040);
        lines_b.lock().unwrap().insert(place_a, line_b);
        assert!(matches!(
            call_owner(
                &mut gate_b,
                b"off-a",
                core_pack::verbs::SWITCH_OFF,
                postcard::to_allocvec(&ALPHA).unwrap(),
                root,
                2050
            ),
            CallAnswer::Done { .. }
        ));
        gate_b.tick(at(2060), crate::tick::TickBudget::default());
        assert!(
            !probe_shortage(
                &gate_b,
                &ALPHA,
                effect,
                &alpha_ticket,
                place_a,
                &ALPHA_LAUNCH,
                &frame,
                at(2070),
            )
            .unwrap()
        );
        assert_eq!(quotes_b.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn probe_shortage_has_no_cross_pack_or_cross_place_oracle_and_checks_quote_effect() {
        let alpha_decl = pack_decl(
            ALPHA,
            ALPHA_ROW,
            ALPHA_WRITE,
            ALPHA_UNDO,
            ALPHA_EFF,
            ALPHA_FORM,
            true,
        );
        // `gamma` also declares calling `(ALPHA_HOST, ALPHA_LAUNCH)` so it legitimately reaches
        // the same metered outside port as `alpha`.
        let mut gamma_decl = pack_decl(
            GAMMA,
            GAMMA_ROW,
            GAMMA_WRITE,
            GAMMA_UNDO,
            GAMMA_EFF,
            GAMMA_FORM,
            false,
        );
        gamma_decl.verbs[0] = gamma_decl.verbs[0]
            .clone()
            .calling(ALPHA_HOST, ALPHA_LAUNCH);

        let shared_lines = Arc::new(Mutex::new(BTreeMap::new()));
        let quote_calls = Arc::new(AtomicUsize::new(0));
        let mut ports = crate::Ports::default();
        ports.outside.insert(
            ALPHA_HOST,
            Arc::new(MeteredTestPort {
                lines: shared_lines.clone(),
                amount: 80,
                quote_calls: quote_calls.clone(),
            }),
        );
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: core_secret::Keystore::in_memory(),
            compiled: vec![alpha_decl.clone(), gamma_decl.clone()],
            bodies: vec![
                Arc::new(WriteBody {
                    decl: alpha_decl.clone(),
                    row_kind: ALPHA_ROW,
                }),
                Arc::new(WriteBody {
                    decl: gamma_decl.clone(),
                    row_kind: GAMMA_ROW,
                }),
            ],
            ports,
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: at(1000),
        })
        .unwrap();
        let root = core_vault::log::log_place();
        for (tag, decl, ms) in [
            (b"inst-a".as_slice(), &alpha_decl, 1010),
            (b"inst-g".as_slice(), &gamma_decl, 1020),
        ] {
            assert!(matches!(
                call_owner(
                    &mut gate,
                    tag,
                    core_pack::verbs::INSTALL,
                    decl.encode(),
                    root,
                    ms
                ),
                CallAnswer::Done { .. }
            ));
        }
        gate.tick(at(1030), crate::tick::TickBudget::default());

        let place_a = place_named("place-a");
        let place_b = place_named("place-b");
        let owner = gate.first_person().unwrap().0;
        for (tag, verb, arg, place, ms) in [
            (
                b"wa".as_slice(),
                ALPHA_WRITE,
                b"alpha-a".as_slice(),
                place_a,
                1040,
            ),
            (
                b"wb".as_slice(),
                ALPHA_WRITE,
                b"alpha-b".as_slice(),
                place_b,
                1050,
            ),
            (
                b"ga".as_slice(),
                GAMMA_WRITE,
                b"gamma-a".as_slice(),
                place_a,
                1060,
            ),
            (
                b"gb".as_slice(),
                GAMMA_WRITE,
                b"gamma-b".as_slice(),
                place_b,
                1070,
            ),
        ] {
            assert!(matches!(
                call_owner(&mut gate, tag, verb, arg.to_vec(), place, ms),
                CallAnswer::Done { .. }
            ));
        }
        let alpha_ticket_a = RowKey::by_id(ALPHA_ROW, Id::of(TEST_P, &[b"alpha-a"]));
        let alpha_ticket_b = RowKey::by_id(ALPHA_ROW, Id::of(TEST_P, &[b"alpha-b"]));
        let gamma_ticket_a = RowKey::by_id(GAMMA_ROW, Id::of(TEST_P, &[b"gamma-a"]));

        let line_a = open_line_with_cap(&mut gate, owner, place_a, 50, b"line-a", 1080);
        let line_b = open_line_with_cap(&mut gate, owner, place_b, 50, b"line-b", 1090);
        {
            let mut guard = shared_lines.lock().unwrap();
            guard.insert(place_a, line_a);
            guard.insert(place_b, line_b);
        }

        let unit = Unit::new(UnitClass::ComputeSeconds, SECONDS);
        // 1. Alpha books `alpha-booked` at `place_a` (amount 10 <= cap 50, leaving 40 < 80).
        let booked_tag = "alpha-booked";
        let effect_booked = tid(booked_tag);
        let book_call = CallId::of(&[b"alpha-book"]);
        let book_req = CallReq {
            call: book_call,
            verb: ALPHA_WRITE,
            input: ActInput::default().encode(),
            presented: gate.present_signing_key(book_call, at(1100)).unwrap(),
            for_whom: None,
            place: place_a,
        };
        let book_quote = Quote {
            request: IssuerRequest {
                issuer: MachineId(gate.machine),
                generation: 1,
                hold: HoldRequest {
                    line: line_a,
                    amount: 10,
                    unit: unit.clone(),
                    held_for: HeldFor::Act(book_call.0),
                },
            },
            effect: effect_booked,
            client: MachineId(gate.machine),
            person: owner,
            provider: "home".into(),
            account: "local".into(),
            parents: Vec::new(),
            mode: Mode::Measured,
            quantum_ms: 1_000,
            units: 1,
            restrictions: Vec::new(),
        };
        gate.reserve_metered(&book_req, &book_quote, at(1100))
            .unwrap();

        // 2. Alpha records a `NoRoom` `budget.fact` row for `alpha-no-room` at `place_a` (80 > 40).
        let no_room_tag = "alpha-no-room";
        let effect_no_room = tid(no_room_tag);
        let block_call = CallId::of(&[b"alpha-block"]);
        let block_req = CallReq {
            call: block_call,
            verb: ALPHA_WRITE,
            input: ActInput::default().encode(),
            presented: gate.present_signing_key(block_call, at(1110)).unwrap(),
            for_whom: None,
            place: place_a,
        };
        let block_quote = Quote {
            request: IssuerRequest {
                issuer: MachineId(gate.machine),
                generation: 1,
                hold: HoldRequest {
                    line: line_a,
                    amount: 80,
                    unit,
                    held_for: HeldFor::Act(block_call.0),
                },
            },
            effect: effect_no_room,
            client: MachineId(gate.machine),
            person: owner,
            provider: "home".into(),
            account: "local".into(),
            parents: Vec::new(),
            mode: Mode::Measured,
            quantum_ms: 1_000,
            units: 1,
            restrictions: Vec::new(),
        };
        assert_eq!(
            gate.reserve_metered(&block_req, &block_quote, at(1110))
                .unwrap_err()
                .word,
            no_room().word
        );

        let fresh_tag = "fresh-unrecorded";
        let effect_fresh = tid(fresh_tag);
        let empty_frame = RequestFrame::default();

        // Alpha itself sees its own booked meter row as already booked (`false`), and its own
        // `NoRoom` fact as short (`true`).
        assert!(
            !probe_shortage(
                &gate,
                &ALPHA,
                effect_booked,
                &alpha_ticket_a,
                place_a,
                &ALPHA_LAUNCH,
                &live_frame_for(booked_tag),
                at(1120),
            )
            .unwrap()
        );
        assert!(
            probe_shortage(
                &gate,
                &ALPHA,
                effect_no_room,
                &alpha_ticket_a,
                place_a,
                &ALPHA_LAUNCH,
                &empty_frame,
                at(1120),
            )
            .unwrap()
        );

        // Cross-pack zero oracle: `gamma` (able to reach `ALPHA_LAUNCH`) gets identical answers
        // for alpha's `NoRoom` fact, alpha's booked `meter` row, and a fresh unrecorded effect.
        for (label, tag) in [
            ("foreign NoRoom", no_room_tag),
            ("foreign booked meter", booked_tag),
            ("fresh unrecorded", fresh_tag),
        ] {
            assert!(
                probe_shortage(
                    &gate,
                    &GAMMA,
                    tid(tag),
                    &gamma_ticket_a,
                    place_a,
                    &ALPHA_LAUNCH,
                    &live_frame_for(tag),
                    at(1120),
                )
                .unwrap(),
                "gamma cross-pack live probe must be identical ({label})"
            );
            assert!(
                !probe_shortage(
                    &gate,
                    &GAMMA,
                    tid(tag),
                    &gamma_ticket_a,
                    place_a,
                    &ALPHA_LAUNCH,
                    &empty_frame,
                    at(1120),
                )
                .unwrap(),
                "gamma cross-pack empty probe must be identical ({label})"
            );
        }

        // Cross-place zero oracle: `alpha` itself at `place_b` gets identical answers for its
        // own `place_a` `NoRoom` fact, its own `place_a` booked `meter` row, and a fresh effect.
        for (label, tag) in [
            ("foreign-place NoRoom", no_room_tag),
            ("foreign-place booked meter", booked_tag),
            ("fresh unrecorded", fresh_tag),
        ] {
            assert!(
                probe_shortage(
                    &gate,
                    &ALPHA,
                    tid(tag),
                    &alpha_ticket_b,
                    place_b,
                    &ALPHA_LAUNCH,
                    &live_frame_for(tag),
                    at(1120),
                )
                .unwrap(),
                "alpha cross-place live probe must be identical ({label})"
            );
            assert!(
                !probe_shortage(
                    &gate,
                    &ALPHA,
                    tid(tag),
                    &alpha_ticket_b,
                    place_b,
                    &ALPHA_LAUNCH,
                    &empty_frame,
                    at(1120),
                )
                .unwrap(),
                "alpha cross-place empty probe must be identical ({label})"
            );
        }

        // Mismatched `quote.effect != effect` returns `false`.
        assert!(
            !probe_shortage(
                &gate,
                &GAMMA,
                effect_fresh,
                &gamma_ticket_a,
                place_a,
                &ALPHA_LAUNCH,
                &live_frame_for("different-quoted-effect"),
                at(1120),
            )
            .unwrap()
        );
    }
}
