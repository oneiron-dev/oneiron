//! A named wait owns one launch. A covered wait uses the issuer's lease for
//! all three moves. An uncovered one still records its quote, start and report,
//! but never fabricates a zero-sized Line take.
use super::*;
use crate::effect::rows::{Pending, Released};
use crate::host::named::{End, Facts, Issued, IssuerFacts, Line, Verified};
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

fn verified(read: &ReadState, row: &IntentRow, name: Name) -> Result<Verified, Refusal> {
    verified_limits(read, row.actor, row.for_whom, row.key.sent_under(), name)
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

fn line_of(q: &meter::Quote, payer: Id, cap: Option<u64>) -> Line {
    let unit = &q.request.hold.unit;
    Line {
        provider: q.provider.clone(),
        payer,
        class: unit.class,
        unit: unit.name.clone(),
        cap,
    }
}

pub(in crate::effect) fn quote_for(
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

pub(in crate::effect) fn issue(
    gate: &Gate,
    read: &ReadState,
    row: &IntentRow,
    checked: &broker::named::Checked,
    quote: &meter::Quote,
) -> Result<(Facts, IssuerFacts, Issued), Refusal> {
    issue_with_decision(gate, read, row, checked, quote)
        .map(|(facts, context, issued, _)| (facts, context, issued))
        .map_err(|(r, _)| r)
}

#[allow(clippy::type_complexity)]
fn issue_with_decision(
    gate: &Gate,
    read: &ReadState,
    row: &IntentRow,
    checked: &broker::named::Checked,
    quote: &meter::Quote,
) -> Result<
    (Facts, IssuerFacts, Issued, (Option<u64>, Option<u64>)),
    (Refusal, Option<meter::EgressDecision>),
> {
    let view = &read.snapshot;
    let hold = &quote.request.hold;
    let (policy_version, policy_digest) =
        meter::decision::policy_stamp(gate, view, Some(hold.line));
    let mk_decision = |outcome: meter::EgressOutcome,
                       word: Option<Name>,
                       room: Option<u64>,
                       shortfall: Option<u64>| meter::EgressDecision {
        effect: row.key.sent_under(),
        call: row.key.call,
        verb: row.verb.clone(),
        place: row.place,
        person: row.for_whom.person_id(),
        provider: Some(quote.provider.clone()),
        account: Some(quote.account.clone()),
        line: Some(hold.line),
        hold: row.hold,
        quote_amount: Some(hold.amount),
        room,
        shortfall,
        policy_version,
        policy_digest,
        outcome,
        word,
        at: read.times.authority,
    };
    let issuer = match gate.ports.named_issuer.as_ref() {
        Some(issuer) => issuer,
        None => {
            let r = budget::unavailable();
            return Err((
                r.clone(),
                Some(mk_decision(
                    meter::EgressOutcome::Held,
                    Some(r.word),
                    None,
                    None,
                )),
            ));
        }
    };
    let verified = match verified(read, row, issuer.reads()) {
        Ok(v) => v,
        Err(r) => {
            return Err((
                r.clone(),
                Some(mk_decision(
                    meter::EgressOutcome::Held,
                    Some(r.word),
                    None,
                    None,
                )),
            ));
        }
    };
    let line = match core_line::read_line(view, &hold.line) {
        Some(line) => line,
        None => {
            let r = budget::unavailable();
            return Err((
                r.clone(),
                Some(mk_decision(
                    meter::EgressOutcome::Held,
                    Some(r.word),
                    None,
                    None,
                )),
            ));
        }
    };
    if line.unit.class == UnitClass::Cash
        || line.unit != hold.unit
        || line.issuer != quote.request.issuer
        || line.generation != quote.request.generation
        || quote.mode != meter::Mode::Measured
        || hold.held_for != HeldFor::Act(row.key.call.0)
        || quote.effect != row.key.sent_under()
        || Some(quote.person) != row.for_whom.person_id()
    {
        let r = budget::unavailable();
        let (room, shortfall) = if line.unit.class == UnitClass::Cash {
            (Some(0), Some(hold.amount))
        } else {
            (None, None)
        };
        return Err((
            r.clone(),
            Some(mk_decision(
                meter::EgressOutcome::Held,
                Some(r.word),
                room,
                shortfall,
            )),
        ));
    }
    if let Err(r) = core_line::check_issuer(view, &line.line, line.generation, &this_machine(gate))
    {
        return Err((
            r.clone(),
            Some(mk_decision(
                meter::EgressOutcome::Held,
                Some(r.word),
                None,
                None,
            )),
        ));
    }
    let cap = match budget::limit_in(gate, view, &line) {
        Ok(Cap::AtMost(n)) => Some(n),
        Ok(Cap::Uncapped) => None,
        Err(r) => {
            return Err((
                r.clone(),
                Some(mk_decision(
                    meter::EgressOutcome::Held,
                    Some(r.word),
                    None,
                    None,
                )),
            ));
        }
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
    let uses = match meter::active_uses_for_issuer(gate, read, quote.effect) {
        Ok(u) => u,
        Err(r) => {
            return Err((
                r.clone(),
                Some(mk_decision(
                    meter::EgressOutcome::Held,
                    Some(r.word),
                    None,
                    None,
                )),
            ));
        }
    };
    let (room, shortfall) = meter::decision::room_and_shortfall(
        &verified.bytes,
        quote,
        row.place,
        line.payer,
        read.times.authority,
        cap,
        &uses,
        None,
        None,
    );
    let context = IssuerFacts {
        line: line_of(quote, line.payer, cap),
        place: row.place,
        account: Some(quote.account.clone()),
        person: Some(quote.person),
        tree: Some(quote.person),
        project: None,
        purpose: None,
        ancestors: quote.parents.clone(),
        at: read.times.authority,
        active_uses: uses,
        amount: hold.amount,
    };
    let issued = match issuer.issue(&verified, &facts, &context) {
        Ok(issued) => issued,
        Err(r) => {
            return Err((
                r.clone(),
                Some(mk_decision(
                    meter::EgressOutcome::Held,
                    Some(r.word),
                    room,
                    shortfall,
                )),
            ));
        }
    };
    if issued.scope != row.place || issued.unit != line.unit {
        let r = meter::conflict();
        return Err((
            r.clone(),
            Some(mk_decision(
                meter::EgressOutcome::Denied,
                Some(r.word),
                room,
                shortfall,
            )),
        ));
    }
    Ok((facts, context, issued, (room, shortfall)))
}

fn named_decision_for_row(
    gate: &Gate,
    view: &dyn View,
    row: &IntentRow,
    attempt: Option<&Attempt>,
    outcome: meter::EgressOutcome,
    word: Option<Name>,
    at: Moment,
) -> meter::EgressDecision {
    let line = attempt.map(|a| a.quote.request.hold.line);
    let (policy_version, policy_digest) = meter::decision::policy_stamp(gate, view, line);
    meter::EgressDecision {
        effect: row.key.sent_under(),
        call: row.key.call,
        verb: row.verb.clone(),
        place: row.place,
        person: row.for_whom.person_id(),
        provider: attempt.map(|a| a.quote.provider.clone()),
        account: attempt.map(|a| a.quote.account.clone()),
        line,
        hold: row.hold,
        quote_amount: attempt.map(|a| a.amount),
        room: None,
        shortfall: None,
        policy_version,
        policy_digest,
        outcome,
        word,
        at,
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
        let draft_index = batch
            .wants
            .iter()
            .position(|w| matches!(w, Want::Put(d) if d.key == key.row_key()))
            .ok_or_else(|| PrepareError::Policy(meter::conflict(), None))?;
        let mut row: IntentRow = match &batch.wants[draft_index] {
            Want::Put(d) => core_rows::form::decode(&d.body)
                .map_err(|_| PrepareError::Policy(meter::conflict(), None))?,
            _ => return Err(PrepareError::Policy(meter::conflict(), None)),
        };
        let is_duplex = core_pack_api::outside::duplex::Frame::has_tag(&row.request);
        let (checked, duplex_plan) = if is_duplex {
            let (checked_duplex, plan) =
                crate::effect::duplex::plan_of(self, view, &row).map_err(PrepareError::Refuse)?;
            (checked_duplex.named, Some(Box::new(plan)))
        } else {
            match broker::named::check_named(self, view, &row) {
                Ok(c) => (c, None),
                Err(r) => {
                    let dec = named_decision_for_row(
                        self,
                        view,
                        &row,
                        None,
                        meter::EgressOutcome::Held,
                        Some(r.word.clone()),
                        judged.times.authority,
                    );
                    return Err(PrepareError::Policy(r, Some(dec)));
                }
            }
        };
        let port = match self.ports.outside.get(&row.port).cloned() {
            Some(p) => p,
            None => {
                let r = budget::unavailable();
                let dec = named_decision_for_row(
                    self,
                    view,
                    &row,
                    None,
                    meter::EgressOutcome::Held,
                    Some(r.word.clone()),
                    judged.times.authority,
                );
                return Err(PrepareError::Policy(r, Some(dec)));
            }
        };
        let quote = match quote_for(port.as_ref(), &read, &row, &checked) {
            Ok(q) => q,
            Err(r) => {
                let dec = named_decision_for_row(
                    self,
                    view,
                    &row,
                    None,
                    meter::EgressOutcome::Held,
                    Some(r.word.clone()),
                    judged.times.authority,
                );
                return Err(PrepareError::Policy(r, Some(dec)));
            }
        };
        let (facts, mut context, issued, (room, _)) =
            issue_with_decision(self, &read, &row, &checked, &quote)
                .map_err(|(r, dec)| PrepareError::Policy(r, dec))?;
        let (policy_version, policy_digest) =
            meter::decision::policy_stamp(self, view, Some(quote.request.hold.line));
        let reservation = if issued.amount > 0 {
            context.amount = issued.amount;
            let mut reservation = quote.clone();
            reservation.request.hold.amount = issued.amount;
            let (take, admission) = match meter::named::prepare(
                self,
                judged,
                &reservation,
                key,
                &facts,
                &context,
                &issued,
            ) {
                Ok(ok) => ok,
                Err(r) => {
                    let dec = meter::EgressDecision {
                        effect: key.sent_under(),
                        call: key.call,
                        verb: row.verb.clone(),
                        place: row.place,
                        person: Some(quote.person),
                        provider: Some(quote.provider.clone()),
                        account: Some(quote.account.clone()),
                        line: Some(quote.request.hold.line),
                        hold: None,
                        quote_amount: Some(issued.amount),
                        room,
                        shortfall: room.map(|rm| issued.amount.saturating_sub(rm)),
                        policy_version,
                        policy_digest,
                        outcome: meter::EgressOutcome::Held,
                        word: Some(r.word.clone()),
                        at: judged.times.authority,
                    };
                    return Err(PrepareError::Policy(r, Some(dec)));
                }
            };
            row.hold = Some(admission.lease.hold);
            if let Want::Put(draft) = &mut batch.wants[draft_index] {
                *draft = super::super::rows::intent_draft(&row);
            }
            take
        } else {
            Batch::new()
        };
        let attempt = Attempt {
            quote: quote.clone(),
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
        let admitted_decision = meter::EgressDecision {
            effect: key.sent_under(),
            call: key.call,
            verb: row.verb.clone(),
            place: row.place,
            person: Some(quote.person),
            provider: Some(quote.provider.clone()),
            account: Some(quote.account.clone()),
            line: Some(quote.request.hold.line),
            hold: row.hold,
            quote_amount: Some(issued.amount),
            room,
            shortfall: Some(0),
            policy_version,
            policy_digest,
            outcome: if after_hold {
                meter::EgressOutcome::ApprovedAfterHold
            } else {
                meter::EgressOutcome::Admitted
            },
            word: None,
            at: judged.times.authority,
        };
        let decision_batch = meter::decision::record_batch(self, &read, admitted_decision)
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
    let since = awaited_since(view, &row.key).ok_or_else(meter::conflict)?;
    let end = since.saturating_add(crate::tables::awaited_send_wait_ms(view, &gate.tables.keys));
    if times.authority.0.max(times.recording.0) >= row.until.map_or(end, |u| end.max(u.0)) {
        return Err(Refusal::new(
            words::SEND_PAST_DEADLINE,
            "the named wait expired",
        ));
    }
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
    // Re-read both halves at the actual dispatch time. The reservation is
    // for this exact quote, but only the current issuer can authorize it.
    let mut authorize = || -> Result<(), (Refusal, Option<meter::EgressDecision>)> {
        let quote = quote_for(port.as_ref(), &read, row, &checked).map_err(|r| (r, None))?;
        let (_, _, fresh, _) = issue_with_decision(gate, &read, row, &checked, &quote)?;
        if quote != attempt.quote || fresh.amount != attempt.amount {
            return Err((budget::unavailable(), None));
        }
        if let Some(lease) = lease {
            meter::named::fence(gate, lease, times).map_err(|r| (r, None))?;
        }
        Ok(())
    };
    if let Err((r, dec)) = authorize() {
        gate.sessions.denied = Some((row.key, r.word.clone()));
        return Err((r, dec));
    }
    if lease.is_none() {
        // An uncovered send also consumes its one launch durably before the
        // port is called. A lost job is never permission to make another.
        let mut started = row.clone();
        started.tries = 1;
        let batch = put_intent(gate, &started).map_err(|r| (r, None))?;
        let clear = marker_of(&read.snapshot, &row.key).into_iter().collect();
        report.receipts.push(
            land(
                gate,
                row,
                ReceiptEnd::IntentWritten,
                None,
                batch,
                clear,
                None,
                times,
            )
            .map_err(|r| (r, None))?,
        );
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
    let meter = gate.read_metered(effect, times)?;
    if row.tries != 0
        || row.state != IntentState::IntentWritten
        || meter
            .as_ref()
            .is_some_and(|m| m.stage != meter::Stage::Intended)
    {
        return Err(meter::conflict());
    }
    let lease = meter.as_ref().map(|m| &m.admission.lease);
    if (attempt.amount != 0) != lease.is_some() || lease.map(|l| l.hold) != row.hold {
        return Err(meter::conflict());
    }
    let started = match start(gate, &row, &attempt, lease, times, report) {
        Ok(started) => started,
        Err((r, dec)) => {
            let read_now = gate.read_state(times);
            let mut decision = dec.unwrap_or_else(|| {
                named_decision_for_row(
                    gate,
                    &read_now.snapshot,
                    &row,
                    Some(&attempt),
                    meter::EgressOutcome::Denied,
                    Some(r.word.clone()),
                    times.authority,
                )
            });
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
        let dec = named_decision_for_row(
            gate,
            &read_now.snapshot,
            &row,
            Some(&attempt),
            meter::EgressOutcome::Error,
            Some(word),
            times.authority,
        );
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
