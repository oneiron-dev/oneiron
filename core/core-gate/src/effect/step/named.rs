//! A named wait owns one launch. A covered wait uses the issuer's lease for
//! all three moves. An uncovered one still records its quote, start and report,
//! but never fabricates a zero-sized Line take.
use super::*;
use crate::effect::rows::{Pending, Released};
use crate::host::named::{End, Facts, Issued, IssuerFacts, Verified};
use crate::meter::EgressOutcome::{Denied, Held};
use crate::meter::decision::Assessment;
use crate::{CallId, ReadState, budget, call, judge, live, meter};
use core_line::{Cap, HeldFor, UnitClass};
use core_pack_api::outside::named::{Finished, Frame, Outcome, Reported};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall,
};
use core_rows::{
    scope::{Moment, Place},
    store::{BlobHash, ByteRange, Draft, RowKey, Want},
};
use serde::{Deserialize, Serialize};

// The runtime read receives no caller bytes and cannot launch another act or
// stage a write. Only a plain answer from the installed read reaches the issuer.
struct ReadOnly<'a> {
    memory: crate::memory_door::ActMemory<'a>,
    read: &'a ReadState,
    reader: crate::view::Reader,
}
impl CoreCalls for ReadOnly<'_> {
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Ok(self.read.folded.owners().iter().map(|p| p.0).collect())
    }
    fn readers_cover_place(&self, place: &Place) -> bool {
        judge::effective_readers_cover_place(std::slice::from_ref(&self.reader), &[], place)
    }
    fn memory(&self) -> &dyn core_rows::memory::MemoryCalls {
        &self.memory
    }
    fn signature_stands(&self, key: &[u8], message: &[u8], signature: &[u8]) -> Option<bool> {
        Some(core_secret::signing::verify_ed25519_raw(
            key, message, signature,
        ))
    }
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(budget::unavailable())
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(budget::unavailable())
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(budget::unavailable())
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(budget::unavailable())
    }
}

pub(crate) fn verified_limits(
    read: &ReadState,
    actor: core_decls::grant::Holder,
    for_whom: core_decls::grant::Holder,
    act: Id,
    name: Name,
) -> Result<Verified, Refusal> {
    let verb = read.verbs.get(&name).ok_or_else(budget::unavailable)?;
    let crate::verbs::VerbBody::Pack(body) = &verb.body else {
        return Err(budget::unavailable());
    };
    if name.as_str() != "budget.limits.read"
        || verb.entry.decl.is_write()
        || !read.verbs.runs_here(&verb.owner)
    {
        return Err(budget::unavailable());
    }
    let place = core_vault::log::log_place();
    let reader = judge::reader_at(read, &actor, &place).ok_or_else(budget::unavailable)?;
    let view = crate::view::NarrowedView::new(
        read,
        crate::view::BodyOf::Pack(verb.owner.clone()),
        reader.clone(),
        vec![],
    )
    .kept_rows_from(place);
    // A narrowed or unreadable history is not an empty policy.
    let table = Name::new("budget.limits");
    if view.scan(&table, &[]).len() != read.snapshot.scan(&table, &[]).len() {
        return Err(budget::unavailable());
    }
    let context = ActContext {
        actor,
        for_whom,
        place,
        at: read.times.recording,
        act,
        scope: judge::scope_now(read, &actor, &place).ok_or_else(budget::unavailable)?,
        settings: judge::settings_in_force(
            read,
            &verb.owner,
            &judge::parent_chain_of(read, &place)?,
            for_whom.person_id(),
        )?,
    };
    let calls = ReadOnly {
        memory: view.memory(),
        read,
        reader,
    };
    let mut answer = body.call(
        &name,
        &context,
        &view,
        &ActInput::default().encode(),
        &calls,
    )?;
    let bytes = std::mem::take(&mut answer.output);
    if answer != Answer::default() {
        return Err(budget::unavailable());
    }
    Ok(Verified { read: name, bytes })
}

// Local issuer scope for subsequent decisions. There is deliberately no
// balance here: held/spent and the take number come from the existing meter.
#[derive(Serialize, Deserialize)]
pub(in crate::effect) struct Attempt {
    pub(in crate::effect) quote: meter::Quote,
    pub(in crate::effect) place: Place,
    pub(in crate::effect) at: Moment,
    pub(in crate::effect) amount: u64,
    pub(in crate::effect) reported: Reported,
    pub(in crate::effect) proof: Option<call::waiting::SendProof>,
    pub(in crate::effect) denied: Option<Name>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::effect) duplex: Option<Box<crate::effect::duplex::DuplexPlan>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::effect) duplex_end: Option<crate::effect::duplex::DuplexEndRecord>,
}
pub(super) fn handover(
    gate: &Gate,
    view: &dyn View,
    key: IntentKey,
    batch: &mut Batch,
) -> Result<Option<call::waiting::SendProof>, Refusal> {
    let mut attempt = Attempt::get(view, key.sent_under())?;
    let proof = attempt.proof.take();
    let mut changed = false;
    if let Some((_, reason)) = gate.sessions.denied.as_ref().filter(|(k, _)| *k == key) {
        // Record the policy decision with the non-send and the Line return.
        // A reopen between here and resuming the wait must not offer a fallback.
        attempt.denied = Some(reason.clone());
        changed = true;
    }
    if let Some((_, end)) = gate.sessions.duplex_end.as_ref().filter(|(k, _)| *k == key) {
        attempt.duplex_end = Some(end.clone());
        changed = true;
    }
    if changed {
        *batch = std::mem::take(batch).and(attempt.write(view)?);
    }
    Ok(proof)
}
impl Attempt {
    pub(in crate::effect) fn key(effect: Id) -> RowKey {
        budget::key(meter::TABLE, b'i', &effect.to_stored())
    }
    pub(in crate::effect) fn get(view: &dyn View, effect: Id) -> Result<Self, Refusal> {
        view.get(&Self::key(effect))
            .ok_or_else(meter::conflict)?
            .read_in_form()
            .map_err(|_| budget::unavailable())
    }
    pub(in crate::effect) fn write(&self, view: &dyn View) -> Result<Batch, Refusal> {
        let k = Self::key(self.quote.effect);
        let draft = Draft::in_form(k.clone(), meter::TABLE, self.place, self)
            .map_err(|_| budget::unavailable())?;
        Ok(budget::pin(view, k).put(draft))
    }
}

fn quote_for(
    port: &dyn OutsidePort,
    read: &ReadState,
    row: &IntentRow,
    checked: &broker::named::Checked,
) -> Result<meter::Quote, Refusal> {
    let person = row.for_whom.person_id().ok_or_else(budget::unavailable)?;
    let named_bytes;
    let request_bytes: &[u8] = if core_pack_api::outside::duplex::Frame::has_tag(&row.request) {
        named_bytes = checked.frame.encode();
        &named_bytes
    } else {
        &row.request
    };
    let mut quote = port.meter_quote(
        read,
        row.key.call,
        person,
        row.place,
        row.operation.as_ref(),
        request_bytes,
        read.times.authority,
    )?;
    quote.person = person;
    Ok(quote)
}

struct Authorization {
    facts: Facts,
    context: IssuerFacts,
    issued: Issued,
    room: Option<u64>,
}

fn issue(
    gate: &Gate,
    read: &ReadState,
    row: &IntentRow,
    checked: &broker::named::Checked,
    quote: &meter::Quote,
) -> Result<Authorization, (Refusal, Option<meter::EgressDecision>)> {
    let view = &read.snapshot;
    let hold = &quote.request.hold;
    let mut review = Assessment::for_row(gate, read, row).quoted(quote);
    let held = |r| review.refused(Held, r);
    let issuer = gate
        .ports
        .named_issuer
        .as_ref()
        .ok_or_else(|| held(budget::unavailable()))?;
    let verified = verified_limits(
        read,
        row.actor,
        row.for_whom,
        row.key.sent_under(),
        issuer.reads(),
    )
    .map_err(held)?;
    let line = core_line::read_line(view, &hold.line).ok_or_else(|| held(budget::unavailable()))?;
    if line.unit.class == UnitClass::Cash
        || line.unit != hold.unit
        || line.issuer != quote.request.issuer
        || line.generation != quote.request.generation
        || quote.mode != meter::Mode::Measured
        || hold.held_for != HeldFor::Act(row.key.call.0)
        || quote.effect != row.key.sent_under()
        || Some(quote.person) != row.for_whom.person_id()
    {
        if line.unit.class == UnitClass::Cash {
            review.room = Some(0);
        }
        return Err(review.refused(Held, budget::unavailable()));
    }
    core_line::check_issuer(view, &line.line, line.generation, &this_machine(gate))
        .map_err(held)?;
    let cap = match budget::limit_in(gate, view, &line).map_err(held)? {
        Cap::AtMost(n) => Some(n),
        Cap::Uncapped => None,
    };
    let frame = &checked.frame;
    let facts = Facts {
        sent_under: checked.sent_under,
        key: frame.key.clone(),
        name: frame.name.clone(),
        digest: frame.digest,
        transport: frame.transport,
        quote: frame.quote.clone(),
        reported: Reported::default(),
    };
    let (context, room) = quote
        .issuer_facts(read, &verified, row.place, line.payer, cap)
        .map_err(held)?;
    review.room = room;
    let issued = issuer
        .issue(&verified, &facts, &context)
        .map_err(|r| review.refused(Held, r))?;
    if issued.scope != row.place || issued.unit != line.unit {
        return Err(review.refused(Denied, meter::conflict()));
    }
    Ok(Authorization {
        facts,
        context,
        issued,
        room,
    })
}

impl Attempt {
    /// A named or duplex launch consumes one attempt. A zero-cost
    /// attempt must have no lease and a charged one must match its hold.
    pub(in crate::effect) fn launch_lease(
        &self,
        gate: &Gate,
        row: &IntentRow,
        times: Times,
    ) -> Result<Option<meter::Lease>, Refusal> {
        let meter = gate.read_metered(row.key.sent_under(), times)?;
        if row.tries != 0
            || row.state != IntentState::IntentWritten
            || meter
                .as_ref()
                .is_some_and(|m| m.stage != meter::Stage::Intended)
        {
            return Err(meter::conflict());
        }
        let lease = meter.map(|m| m.admission.lease);
        if (self.amount != 0) != lease.is_some() || lease.as_ref().map(|l| l.hold) != row.hold {
            return Err(meter::conflict());
        }
        Ok(lease)
    }

    fn decision(
        &self,
        gate: &Gate,
        read: &ReadState,
        row: &IntentRow,
        outcome: meter::EgressOutcome,
        word: Name,
    ) -> meter::EgressDecision {
        let mut review = Assessment::for_row(gate, read, row).quoted(&self.quote);
        review.amount = Some(self.amount);
        review.decision(outcome, Some(word))
    }
}

/// Why preparing a named or duplex awaited send failed before committing its intent.
pub(crate) enum PrepareError {
    /// Policy / issuer / meter denial: opens a policy hold (no HTTP detour).
    Policy(Refusal, Option<meter::EgressDecision>),
    /// Structural / broker / binding / descriptor / revocation failure on a duplex send:
    /// refuses immediately before any intent or I/O (no policy hold, no HTTP detour).
    Refuse(Refusal),
}

impl Gate {
    #[inline(never)]
    pub(crate) fn prepare_named(
        &mut self,
        judged: &judge::Judged,
        key: IntentKey,
        batch: &mut Batch,
        proof: call::waiting::SendProof,
        after_hold: bool,
    ) -> Result<(), PrepareError> {
        let read = self.read_state(judged.times);
        let view = &read.snapshot;
        if judged.seq != view.seq() || view.get(&Attempt::key(key.sent_under())).is_some() {
            return Err(PrepareError::Policy(meter::conflict(), None));
        }
        let row_key = key.row_key();
        let draft = batch
            .wants
            .iter_mut()
            .find_map(|want| match want {
                Want::Put(d) if d.key == row_key => Some(d),
                _ => None,
            })
            .ok_or_else(|| PrepareError::Policy(meter::conflict(), None))?;
        let mut row: IntentRow = core_rows::form::decode(&draft.body)
            .map_err(|_| PrepareError::Policy(meter::conflict(), None))?;
        let policy_error = |review: &Assessment<'_>, r| {
            let (r, decision) = review.refused(Held, r);
            PrepareError::Policy(r, decision)
        };
        let held = |r| policy_error(&Assessment::for_row(self, &read, &row), r);
        let (checked, duplex_plan) = if core_pack_api::outside::duplex::Frame::has_tag(&row.request)
        {
            let (checked, plan) =
                crate::effect::duplex::plan_of(self, view, &row).map_err(PrepareError::Refuse)?;
            (checked.named, Some(Box::new(plan)))
        } else {
            (
                broker::named::check_named(self, view, &row).map_err(held)?,
                None,
            )
        };
        let port = self
            .ports
            .outside
            .get(&row.port)
            .ok_or_else(|| held(budget::unavailable()))?;
        let quote = quote_for(port.as_ref(), &read, &row, &checked).map_err(held)?;
        let Authorization {
            facts,
            mut context,
            issued,
            room,
        } = issue(self, &read, &row, &checked, &quote)
            .map_err(|(r, dec)| PrepareError::Policy(r, dec))?;

        // The issuer may adjust the amount. Reserve that amount but retain the
        // original quote so dispatch can check both independently.
        let mut review = Assessment::new(
            self,
            &read,
            key,
            &row.verb,
            row.place,
            Some(quote.person),
            row.hold,
        )
        .quoted(&quote);
        review.amount = Some(issued.amount);
        review.room = room;
        let reservation = if issued.amount > 0 {
            context.amount = issued.amount;
            let mut reservation = quote.clone();
            reservation.request.hold.amount = issued.amount;
            review.hold = None;
            let (take, admission) =
                meter::named::prepare(self, judged, &reservation, key, &facts, &context, &issued)
                    .map_err(|r| policy_error(&review, r))?;
            row.hold = Some(admission.lease.hold);
            *draft = super::super::rows::intent_draft(&row);
            review.hold = row.hold;
            take
        } else {
            Batch::new()
        };
        let admitted = review.admitted(after_hold);
        let attempt = Attempt {
            quote,
            place: row.place,
            at: context.at,
            amount: issued.amount,
            proof: Some(proof),
            denied: None,
            reported: Reported::default(),
            duplex: duplex_plan,
            duplex_end: None,
        };
        let attempt_batch = attempt
            .write(view)
            .map_err(|r| PrepareError::Policy(r, None))?;
        let decision_batch = meter::decision::record_batch(self, &read, admitted)
            .map_err(|r| PrepareError::Policy(r, None))?;
        *batch = std::mem::take(batch)
            .and(reservation)
            .and(attempt_batch)
            .and(decision_batch);
        Ok(())
    }
}

// The lease binds the send, not a later run of the body. Retire only its
// continuation pointer in the outcome commit. The hold and effect indexes,
// including an unknown exposure, remain owned by the issuer.
pub(super) fn release_call(view: &dyn View, row: &IntentRow) -> Result<Batch, Refusal> {
    if row.hold.is_none() {
        return Ok(Batch::new());
    }
    let key = budget::key(meter::TABLE, b'c', &row.key.call.0.to_stored());
    if view.get(&key).and_then(|r| r.read::<Id>()) != Some(row.key.sent_under()) {
        return Err(meter::conflict());
    }
    Ok(budget::pin(view, key.clone()).delete(key))
}

pub(in crate::effect) fn awaited_remaining_ms(
    gate: &Gate,
    view: &dyn View,
    row: &IntentRow,
    times: Times,
) -> Option<u64> {
    let since = awaited_since(view, &row.key)?;
    let end = since.saturating_add(crate::tables::awaited_send_wait_ms(view, &gate.tables.keys));
    let limit = row.until.map_or(end, |u| end.max(u.0));
    let now = times.authority.0.max(times.recording.0);
    Some(limit.saturating_sub(now))
}

pub(in crate::effect) fn access(gate: &Gate, row: &IntentRow, times: Times) -> Result<(), Refusal> {
    let read = gate.read_state(times);
    let view = &read.snapshot;
    let (wait, _) = call::read_waiting(view, &row.key.awaited()).ok_or_else(meter::conflict)?;
    let verb = read.verbs.get(&row.verb).ok_or_else(budget::unavailable)?;
    let crate::verbs::VerbBody::Pack(body) = &verb.body else {
        return Err(budget::unavailable());
    };
    if !gate.copy.joined
        || wait.call != row.key.call
        || wait.verb != row.verb
        || row.sent_by.as_ref() != Some(&body.pin())
        || !wait.origin.rows_stand(view)
        || row
            .read
            .iter()
            .any(|(k, v)| view.get(k).is_none() || !call::read_stands(view, k, v))
    {
        return Err(call::nested::bound_row_changed());
    }
    if let Some(outer) = row.outer
        && !call::read_waiting(view, &judge::held_of(row.key.call))
            .is_some_and(|(w, _)| w.call == outer)
    {
        return Err(meter::conflict());
    }
    call::nested::port_door_again(gate, &read, &wait.origin.thaw(), &verb.owner)?;
    if let Some(bound) = &row.bound {
        bound.still_holds_for(view, &row.request, &row.key.call, row.bound_call.as_ref())?;
    }
    commit::power_still_stands(&gate.folded, &row.under)?;
    if row.under.iter().any(|id| {
        core_grant::lapse_due(
            &gate.folded.grant,
            &core_grant::GrantId(*id),
            times.authority,
        )
    }) {
        return Err(budget::unavailable());
    }
    if awaited_remaining_ms(gate, view, row, times).ok_or_else(meter::conflict)? == 0 {
        return Err(Refusal::new(
            words::SEND_PAST_DEADLINE,
            "the named wait expired",
        ));
    }
    Ok(())
}

/// A launch requires a fresh quote and a fresh decision on the exact reservation.
pub(in crate::effect) fn reauthorize(
    gate: &mut Gate,
    read: &ReadState,
    row: &IntentRow,
    attempt: &Attempt,
    lease: Option<&meter::Lease>,
    port: &dyn OutsidePort,
    checked: &broker::named::Checked,
) -> Result<(), (Refusal, Option<meter::EgressDecision>)> {
    let quote = quote_for(port, read, row, checked).map_err(|r| (r, None))?;
    let fresh = issue(gate, read, row, checked, &quote)?;
    if quote != attempt.quote || fresh.issued.amount != attempt.amount {
        return Err((budget::unavailable(), None));
    }
    if let Some(lease) = lease {
        meter::named::fence(gate, lease, read.times).map_err(|r| (r, None))?;
    }
    Ok(())
}

/// Even without a lease the one launch is consumed durably before calling
/// the port. A lost job is never permission to make another.
pub(in crate::effect) fn consume_uncovered(
    gate: &mut Gate,
    read: &ReadState,
    row: &IntentRow,
    report: &mut EffectReport,
) -> Result<(), Refusal> {
    let mut started = row.clone();
    started.tries = 1;
    let batch = put_intent(gate, &started)?;
    let clear = marker_of(&read.snapshot, &row.key).into_iter().collect();
    report.receipts.push(land(
        gate,
        row,
        ReceiptEnd::IntentWritten,
        None,
        batch,
        clear,
        None,
        read.times,
    )?);
    Ok(())
}

fn start(
    gate: &mut Gate,
    row: &IntentRow,
    attempt: &Attempt,
    lease: Option<&meter::Lease>,
    times: Times,
    report: &mut EffectReport,
) -> Result<broker::named::Started, (Refusal, Option<meter::EgressDecision>)> {
    access(gate, row, times).map_err(|r| (r, None))?;
    let port = gate
        .ports
        .outside
        .get(&row.port)
        .cloned()
        .ok_or_else(|| (budget::unavailable(), None))?;
    let read = gate.read_state(times);
    let checked = broker::named::check_named(gate, &read.snapshot, row).map_err(|r| (r, None))?;
    if let Err((r, dec)) = reauthorize(gate, &read, row, attempt, lease, port.as_ref(), &checked) {
        gate.sessions.denied = Some((row.key, r.word.clone()));
        return Err((r, dec));
    }
    if lease.is_none() {
        consume_uncovered(gate, &read, row, report).map_err(|r| (r, None))?;
    }
    if port.observes_vault() {
        port.observe_vault(&gate.read_state(times));
    }
    let remaining = awaited_remaining_ms(gate, &read.snapshot, row, times);
    let permit = broker::intent_permit(gate, row, times, remaining, None).map_err(|r| (r, None))?;
    match permit
        .dispatch(|| {
            broker::named::start_checked(gate, &gate.store.snapshot(), row, &checked, port.as_ref())
        })
        .and_then(|started| started)
    {
        Ok(started) => Ok(started),
        Err(r) => {
            permit.finish(crate::effect::ReservationEnd::ProvedBeforeSend);
            Err((r, None))
        }
    }
}

pub(super) fn launch(
    gate: &mut Gate,
    row: IntentRow,
    times: Times,
    report: &mut EffectReport,
) -> Result<(), Refusal> {
    let key = row.key;
    let effect = key.sent_under();
    let view = gate.store.snapshot();
    let attempt = Attempt::get(&view, effect)?;
    let lease = attempt.launch_lease(gate, &row, times)?;
    let lease = lease.as_ref();
    let started = match start(gate, &row, &attempt, lease, times, report) {
        Ok(started) => started,
        Err((r, dec)) => {
            let read_now = gate.read_state(times);
            let mut decision = dec
                .unwrap_or_else(|| attempt.decision(gate, &read_now, &row, Denied, r.word.clone()));
            decision.outcome = meter::EgressOutcome::Denied;
            decision.word = Some(r.word.clone());
            let dec_batch = meter::decision::record_batch(gate, &read_now, decision)?;
            if let Some(lease) = lease {
                let end = End::BeforeBytes {
                    why: r.word.to_string(),
                };
                let returned = meter::named::finish_with(
                    gate,
                    lease,
                    &end,
                    &Reported::default(),
                    dec_batch,
                    times,
                );
                gate.sessions.denied = None;
                returned?;
                report.refused.push(r);
            } else {
                let closed =
                    refused_before_send(gate, row, TryAt::None, dec_batch, r, times, report);
                gate.sessions.denied = None;
                closed?;
            }
            return Ok(());
        }
    };
    report.sends += 1;
    let released = Released::default();
    let frame = Frame::read(&row.request)?;
    match live::start(gate, key, &frame, Box::new(released.clone()), None) {
        Ok(stream) => {
            gate.sessions.named.insert(
                key,
                Pending {
                    started,
                    released,
                    stream,
                },
            );
            report.waiting.push(key);
        }
        Err(r) => {
            report.refused.push(r);
            report
                .receipts
                .push(finish(gate, row, Outcome::Unknown, true, times)?);
        }
    }
    Ok(())
}

fn finish(
    gate: &mut Gate,
    mut row: IntentRow,
    outcome: Outcome,
    had_error: bool,
    times: Times,
) -> Result<Receipt, Refusal> {
    let effect = row.key.sent_under();
    let mut attempt = Attempt::get(&gate.store.snapshot(), effect)?;
    let duplex_fallback_end = attempt.duplex.as_ref().map(|_| match &outcome {
        Outcome::Finished(_) => {
            crate::effect::duplex::DuplexEndRecord::Terminal { via_fallback: true }
        }
        Outcome::Failed { word } => {
            crate::effect::duplex::DuplexEndRecord::Unavailable { word: word.clone() }
        }
        Outcome::Unknown => crate::effect::duplex::DuplexEndRecord::Unknown,
    });
    let (end, answer, err_word) = match outcome {
        Outcome::Finished(done) => {
            attempt.reported = done.reported;
            (
                End::Answered,
                IntentOutcome::Sent {
                    answer: done.answer,
                },
                had_error.then_some(words::SEND_FAILED),
            )
        }
        Outcome::Unknown => (
            End::Unknown,
            IntentOutcome::NotConfirmed,
            Some(words::SEND_OUTCOME_UNKNOWN),
        ),
        Outcome::Failed { word } => (
            End::BeforeBytes {
                why: word.to_string(),
            },
            IntentOutcome::Failed {
                word: word.clone(),
                why: "the job ended before sending".into(),
                before_send: true,
            },
            Some(word),
        ),
    };
    let error_batch = if let Some(word) = err_word {
        let read_now = gate.read_state(times);
        let dec = attempt.decision(gate, &read_now, &row, meter::EgressOutcome::Error, word);
        meter::decision::record_batch(gate, &read_now, dec)?
    } else {
        Batch::new()
    };
    let mut carry_error = error_batch;
    if let Some(m) = gate.read_metered(effect, times)? {
        if m.stage != meter::Stage::Settled {
            if matches!(end, End::BeforeBytes { .. }) {
                if let Some(rec) = duplex_fallback_end.clone() {
                    gate.sessions.duplex_end = Some((row.key, rec));
                }
                let extra = std::mem::take(&mut carry_error);
                let res = meter::named::finish_with(
                    gate,
                    &m.admission.lease,
                    &end,
                    &attempt.reported,
                    extra,
                    times,
                );
                gate.sessions.duplex_end = None;
                res?;
                let reading = gate
                    .read_metered(effect, times)?
                    .ok_or_else(meter::conflict)?;
                return reading.receipts.last().cloned().ok_or_else(meter::conflict);
            }
            meter::named::finish(gate, &m.admission.lease, &end, &attempt.reported, times)?;
        }
    }
    row.tries = 1;
    // The named meter has the authoritative report for a covered send.
    if row.hold.is_some() {
        attempt.reported = Reported::default();
    }
    if let Some(rec) = duplex_fallback_end {
        attempt.duplex_end = Some(rec);
    }
    attempt.proof = None;
    let batch = attempt.write(&gate.store.snapshot())?.and(carry_error);
    record(
        gate,
        row,
        TryAt::None,
        answer,
        batch,
        vec![],
        times,
        &mut EffectReport::default(),
    )
}

impl Gate {
    // A fenced attempt without this boot's live job cannot be replayed.
    fn lost_named(&self, times: Times) -> Result<Vec<IntentRow>, Refusal> {
        let view = self.store.snapshot();
        let mut lost = Vec::new();
        for (_, stored) in view.scan(&meter::TABLE, b"i") {
            let a: Attempt = stored.read_in_form().map_err(|_| budget::unavailable())?;
            let key = IntentKey {
                call: CallId(a.quote.effect),
                number: 0,
            };
            if self.sessions.named.contains_key(&key) || self.sessions.duplex.contains_key(&key) {
                continue;
            }
            let Some(row) = read_intent(&view, &key)? else {
                continue;
            };
            if row.state != IntentState::Closed
                && (row.tries > 0
                    || self
                        .read_metered(key.sent_under(), times)?
                        .is_some_and(|m| {
                            matches!(m.stage, meter::Stage::Unknown | meter::Stage::Settled)
                        }))
            {
                lost.push(row);
            }
        }
        Ok(lost)
    }
    pub(in crate::effect) fn recover_named(
        &self,
        row: &IntentRow,
        times: Times,
    ) -> Option<Finished> {
        let view = self.store.snapshot();
        let epoch = crate::effect::check_sender(self, &view, row).ok()?;
        let port = self.ports.outside.get(&row.port)?;
        let slot = row.key.sent_under();
        let permit = self
            .send_permit(slot, 1, row.request_digest, epoch, times, None, None)
            .ok()?;
        if permit.check_port(port.as_ref()).is_err() {
            permit.finish(crate::effect::ReservationEnd::ProvedBeforeSend);
            return None;
        }
        let Some(mut done) = permit
            .dispatch(|| port.look_up_named(slot, row.request_digest))
            .ok()
            .flatten()
        else {
            permit.finish(crate::effect::ReservationEnd::StartedUnknown);
            return None;
        };
        if !permit.in_flight_valid() || access(self, row, times).is_err() {
            permit.finish(crate::effect::ReservationEnd::StartedUnknown);
            return None;
        }
        let frame = if core_pack_api::outside::duplex::Frame::has_tag(&row.request) {
            core_pack_api::outside::duplex::Frame::read(&row.request)
                .ok()
                .map(|d| d.named)
        } else {
            Frame::read(&row.request).ok()
        };
        let Some(frame) = frame else {
            permit.finish(crate::effect::ReservationEnd::StartedUnknown);
            return None;
        };
        let placed = if frame.request.login.is_some() {
            match broker::named::verify_named_frame(self, &view, row, frame) {
                Ok((_, Some((placed, _)))) => Some(placed),
                _ => {
                    permit.finish(crate::effect::ReservationEnd::StartedUnknown);
                    return None;
                }
            }
        } else {
            None
        };
        let Some(released) = broker::released(self, placed.as_ref(), &done.answer).ok() else {
            permit.finish(crate::effect::ReservationEnd::StartedUnknown);
            return None;
        };
        done.answer = released;
        permit.finish(crate::effect::ReservationEnd::Definitive);
        Some(done)
    }

    pub(crate) fn pump_named(&mut self, times: Times) -> Vec<Result<Receipt, Refusal>> {
        // A send starts at the clock's time (`step`), and an answer that is there at once is settled in the tick the
        // send left in. That tick's own time is older than the start, and a meter takes no end before its start.
        let t = super::now(self, times);
        let mut receipts = vec![];
        if !self.sessions.recovered {
            match self.lost_named(t) {
                Ok(rows) => {
                    self.sessions.recovered = true;
                    for row in rows {
                        let done = self.recover_named(&row, t);
                        if core_pack_api::outside::duplex::Frame::has_tag(&row.request) {
                            use crate::effect::duplex::DuplexEndRecord;
                            let end = if done.is_some() {
                                DuplexEndRecord::Terminal {
                                    via_fallback: false,
                                }
                            } else {
                                DuplexEndRecord::Unknown
                            };
                            receipts.push(crate::effect::duplex::finish_duplex(
                                self, row, end, done, true, t,
                            ));
                        } else {
                            let outcome = done.map_or(Outcome::Unknown, Outcome::Finished);
                            receipts.push(finish(self, row, outcome, false, t));
                        }
                    }
                }
                Err(r) => receipts.push(Err(r)),
            }
        }
        for (key, mut pending) in std::mem::take(&mut self.sessions.named) {
            let mut row = match read_intent(&self.store.snapshot(), &key) {
                Ok(Some(row)) if row.state != IntentState::Closed => row,
                Ok(_) => {
                    if let Some(permit) = &pending.started.permit {
                        permit.finish(crate::effect::ReservationEnd::StartedUnknown);
                    }
                    continue;
                }
                Err(r) => {
                    if let Some(permit) = &pending.started.permit {
                        permit.finish(crate::effect::ReservationEnd::StartedUnknown);
                    }
                    receipts.push(Err(r));
                    continue;
                }
            };
            if pending
                .started
                .permit
                .as_ref()
                .is_some_and(|p| !p.authority_valid())
            {
                if let Some(permit) = &pending.started.permit {
                    permit.finish(crate::effect::ReservationEnd::StartedUnknown);
                }
                receipts.push(finish(self, row, Outcome::Unknown, true, t));
                continue;
            }
            let allowed = || access(self, &row, t).is_ok();
            if allowed() {
                let events = pending.started.drain(self);
                *pending.released.0.lock().unwrap() = events;
            }
            if let Some(outcome) = live::pump_with_placed(
                self,
                &mut pending.stream,
                pending.started.placed(),
                &allowed,
            ) {
                if let Some(permit) = &pending.started.permit {
                    use crate::effect::ReservationEnd;
                    permit.finish(match &outcome {
                        Outcome::Finished(_) => ReservationEnd::Definitive,
                        Outcome::Failed { .. } => ReservationEnd::ProvedBeforeSend,
                        Outcome::Unknown => ReservationEnd::StartedUnknown,
                    });
                }
                let had_error = pending.started.had_error();
                row.used = pending.started.used.take();
                receipts.push(finish(self, row, outcome, had_error, t));
            } else {
                self.sessions.named.insert(key, pending);
            }
        }
        if receipts.iter().any(Result::is_err) {
            self.sessions.recovered = false;
        }
        receipts
    }

    #[inline(never)]
    pub(crate) fn named_denial(&self, key: IntentKey) -> Option<Name> {
        Attempt::get(&self.store.snapshot(), key.sent_under())
            .ok()?
            .denied
    }

    pub(crate) fn has_named_attempt(&self, key: IntentKey) -> bool {
        self.store
            .snapshot()
            .get(&Attempt::key(key.sent_under()))
            .is_some()
    }

    #[inline(never)]
    pub(crate) fn named_answer(&self, key: IntentKey, answer: Option<&[u8]>) -> Option<Outcome> {
        let view = self.store.snapshot();
        let row = read_intent(&view, &key).ok()??;
        let attempt = Attempt::get(&view, key.sent_under()).ok()?;
        if attempt.duplex.is_some() {
            return None;
        }
        match row.outcome? {
            IntentOutcome::Sent { .. } => Some(Outcome::Finished(Finished {
                answer: answer?.to_vec(),
                reported: if row.hold.is_some() {
                    let (_, intent, facts) = meter::named::read(self, key.sent_under()).ok()??;
                    (intent == key).then_some(facts.reported)?
                } else {
                    attempt.reported
                },
            })),
            IntentOutcome::Failed { word, .. } => Some(Outcome::Failed { word }),
            IntentOutcome::NotConfirmed => Some(Outcome::Unknown),
        }
    }

    #[inline(never)]
    pub(crate) fn duplex_answer(
        &self,
        key: IntentKey,
        answer: Option<&[u8]>,
    ) -> Option<core_pack_api::outside::duplex::Outcome> {
        crate::effect::duplex::answer_of(self, key, answer)
    }

    #[inline(never)]
    pub(crate) fn attempt_stops_walk(&self, key: IntentKey) -> bool {
        self.named_denial(key).is_some()
            || self.named_answer(key, None) == Some(Outcome::Unknown)
            || matches!(
                self.duplex_answer(key, None),
                Some(
                    core_pack_api::outside::duplex::Outcome::Unknown
                        | core_pack_api::outside::duplex::Outcome::CutAfterSend { .. }
                        | core_pack_api::outside::duplex::Outcome::Cancelled { .. }
                )
            )
    }
}
