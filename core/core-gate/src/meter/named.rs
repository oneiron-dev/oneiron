//! One named attempt uses the ordinary issuer lease. Only the frozen endpoint,
//! issuer context and report live beside it, never a second balance or an offer lookup.
use super::*;
use crate::host::named::{End as SendEnd, Facts, Issued, IssuerFacts};
use core_base::Purpose;
use core_pack_api::outside::named::{Quote as RequestQuote, Reported, Transport};
use core_rows::form;

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize)]
struct Record {
    key: Name,
    name: String,
    digest: Id,
    transport: Transport,
    quote: RequestQuote,
    reported: Reported,
    uncertain: bool,
    cap: Option<u64>,
    account: Option<String>,
    tree: Option<Id>,
    project: Option<String>,
    purpose: Option<String>,
    #[serde(with = "core_rows::form::bytes")]
    evidence: Vec<u8>,
}

fn record_key(effect: Id) -> RowKey {
    key(b'n', effect)
}

pub(super) fn exists(view: &dyn View, effect: Id) -> bool {
    view.get(&record_key(effect)).is_some()
}

impl Record {
    fn freeze(facts: &Facts, issuer: &IssuerFacts, issued: &Issued) -> Self {
        Self {
            key: facts.key.clone(),
            name: facts.name.clone(),
            digest: facts.digest,
            transport: facts.transport,
            quote: facts.quote.clone(),
            reported: facts.reported.clone(),
            uncertain: false,
            cap: issuer.line.cap,
            account: issuer.account.clone(),
            tree: issuer.tree,
            project: issuer.project.clone(),
            purpose: issuer.purpose.clone(),
            evidence: issued.evidence.clone(),
        }
    }

    fn write(&self, view: &dyn View, effect: Id, place: Place) -> Result<Batch, Refusal> {
        let k = record_key(effect);
        let draft = Draft::in_form(k.clone(), TABLE, place, self).map_err(|_| unavailable())?;
        Ok(budget::pin(view, k).put(draft))
    }

    // A late answer can add evidence, never replace what was already reported.
    fn report(&mut self, reported: &Reported) -> Result<(), Refusal> {
        if self.reported.usage.is_some() && self.reported.usage != reported.usage {
            return Err(conflict());
        }
        if self.reported.price.is_some() && self.reported.price != reported.price {
            return Err(conflict());
        }
        self.reported = reported.clone();
        Ok(())
    }

    fn facts(self, sent_under: Id) -> Facts {
        Facts {
            sent_under,
            key: self.key,
            name: self.name,
            digest: self.digest,
            transport: self.transport,
            quote: self.quote,
            reported: self.reported,
        }
    }
}

fn check_issue(
    line: &core_line::LineRow,
    quote: &Quote,
    issuer: &IssuerFacts,
    issued: &Issued,
) -> Result<(), Refusal> {
    let stated = &issuer.line;
    if (&stated.provider, stated.payer) != (&quote.provider, line.payer)
        || (stated.class, &stated.unit) != (line.unit.class, &line.unit.name)
        || issued.unit != line.unit
        || issued.scope != issuer.place
    {
        return Err(unavailable());
    }
    if issuer.amount != issued.amount
        || quote.request.hold.amount != issued.amount
        || issuer.person != Some(quote.person)
        || issuer.ancestors != quote.parents
        || issuer.account.as_ref().is_some_and(|a| *a != quote.account)
    {
        return Err(conflict());
    }
    Ok(())
}

// Bind the judgement to the caller's actual commit. Pinning the read sequence
// also covers a new exposure absent from the policy scan (even on another line).
fn request(header: &ActHeader, seq: u64) -> Result<Id, Refusal> {
    let bytes = form::encode(&(
        header.call,
        &header.verb,
        header.actor,
        header.for_whom,
        header.place,
        &header.under,
        seq,
    ))
    .map_err(|_| unavailable())?;
    Ok(form::pin_of_stored(
        Purpose::new("gate.named_reservation"),
        &bytes,
    ))
}

fn judged_header(
    view: &dyn View,
    judged: &judge::Judged,
    issuer: &IssuerFacts,
    line: &core_line::LineRow,
) -> Result<ActHeader, Refusal> {
    if judged.seq != view.seq()
        || issuer.at != judged.times.authority
        || issuer.place != judged.input.place
        || (!issuer.place.is_inside(&line.place) && line.place != core_vault::log::log_place())
    {
        return Err(unavailable());
    }
    Ok(ActHeader {
        call: judged.call,
        actor: judged.actor.holder(),
        for_whom: judged.for_whom,
        place: judged.input.place,
        verb: judged.verb.name.clone(),
        under: judged.under(),
        origin: Origin::Host,
        proved: None,
    })
}

pub(crate) fn prepare(
    gate: &Gate,
    judged: &judge::Judged,
    quote: &Quote,
    intent: IntentKey,
    facts: &Facts,
    issuer: &IssuerFacts,
    issued: &Issued,
) -> Result<(Batch, Admission), Refusal> {
    gate.serves()?;
    let view = gate.store.snapshot();
    if intent.call != judged.call
        || intent.sent_under() != quote.effect
        || facts.sent_under != quote.effect
        || quote.mode != Mode::Measured
        || quote.request.hold.held_for != HeldFor::Act(judged.call.0)
        || find(&view, quote.effect)?.is_some()
        || exists(&view, quote.effect)
    {
        return Err(conflict());
    }
    let line = limits::authorize(gate, &view, quote, judged)?;
    check_issue(&line, quote, issuer, issued)?;
    let header = judged_header(&view, judged, issuer, &line)?;
    limits::still_authorized(gate, &header.under, issuer.at)?;
    let reservation = Reservation {
        header: &header,
        quote,
        line,
        request: request(&header, judged.seq)?,
        explicit_beneficiary: header.actor != header.for_whom,
        intent: Some(intent),
        issuer_cap: issuer.line.cap,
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
    let read = gate.read_state(judged.times);
    let Proposal::Reserved(batch, admission) = reservation.propose(gate, &read, &view, judged)?
    else {
        return Err(no_room());
    };
    let record = Record::freeze(facts, issuer, issued);
    Ok((
        batch.and(record.write(&view, quote.effect, header.place)?),
        admission,
    ))
}

/// A detached proposal is not an admission: the same receipt must also write
/// the judged flight's intent with exactly the take that was reserved.
pub(super) fn check_join(
    view: &dyn View,
    plan: &CommitPlan,
    receipt: ReceiptId,
) -> Result<(), Refusal> {
    let drafts = || binding::drafts(&plan.batch);
    let Some(note) = drafts().find(|d| d.kind == TABLE && d.key.key.first() == Some(&b'n')) else {
        return Ok(());
    };
    if view.get(&note.key).is_some() {
        return Ok(());
    }
    let effect = Id::from_stored(&note.key.key[1..]).ok_or_else(conflict)?;
    let body = drafts()
        .find(|d| d.key == key(b'e', effect))
        .ok_or_else(conflict)?;
    let meter: Meter = form::decode(&body.body).map_err(|_| unavailable())?;
    if plan.end != ReceiptEnd::IntentWritten
        || receipt != meter.admission.receipt
        || meter.request != request(&plan.header, view.seq())?
    {
        return Err(conflict());
    }
    check_journal(view, plan, &meter)
}

fn check_journal(view: &dyn View, plan: &CommitPlan, meter: &Meter) -> Result<(), Refusal> {
    let intent = meter.intent.ok_or_else(conflict)?;
    let mut intents = binding::drafts(&plan.batch).filter(|d| d.kind == crate::kinds::KIND_INTENT);
    let draft = intents.next().ok_or_else(conflict)?;
    if intents.next().is_some() || draft.key != intent.row_key() {
        return Err(conflict());
    }
    let row: IntentRow = form::decode(&draft.body).map_err(|_| unavailable())?;
    let outer = match plan.header.origin {
        Origin::Nested { outer, .. } => Some(outer),
        _ => None,
    };
    if row.key != intent
        || row.outer != outer
        || row.hold != Some(meter.admission.lease.hold)
        || request(&header(&row), view.seq())? != meter.request
    {
        return Err(conflict());
    }
    Ok(())
}

pub(crate) fn read(
    gate: &Gate,
    effect: Id,
) -> Result<Option<(Admission, IntentKey, Facts)>, Refusal> {
    gate.serves()?;
    let view = gate.store.snapshot();
    let Some(row) = view.get(&record_key(effect)) else {
        return Ok(None);
    };
    let record: Record = row.read_in_form().map_err(|_| unavailable())?;
    let (meter, _) = load(&view, effect)?;
    let intent = meter.intent.ok_or_else(conflict)?;
    if intent.sent_under() != effect || meter.admission.lease.effect != effect {
        return Err(conflict());
    }
    Ok(Some((meter.admission, intent, record.facts(effect))))
}

fn attempt(view: &dyn View, lease: &Lease) -> Result<(Meter, Id, Record), Refusal> {
    let (meter, version) = load(view, lease.effect)?;
    if &meter.admission.lease != lease {
        return Err(conflict());
    }
    let row = view.get(&record_key(lease.effect)).ok_or_else(conflict)?;
    let record = row.read_in_form().map_err(|_| unavailable())?;
    Ok((meter, version, record))
}

fn header(row: &IntentRow) -> ActHeader {
    ActHeader {
        call: row.key.call,
        actor: row.actor,
        for_whom: row.for_whom,
        verb: row.verb.clone(),
        place: row.place,
        under: row.under.clone(),
        origin: match row.outer {
            Some(outer) => Origin::Nested {
                outer,
                chain: vec![],
                fills: None,
                in_fill: 0,
                audience: vec![],
                bound: vec![],
                read: vec![],
                carried: None,
                ordinal: 0,
            },
            None => Origin::Host,
        },
        proved: None,
    }
}

/// Consume the single start before the caller may release bytes. A crash
/// beyond this commit is not permission for another send.
pub(crate) fn fence(gate: &mut Gate, lease: &Lease, times: Times) -> Result<(), Refusal> {
    gate.serves()?;
    let view = gate.store.snapshot();
    let (mut meter, version, record) = attempt(&view, lease)?;
    let row = meter.intent(&view)?.ok_or_else(conflict)?;
    if meter.stage(Some(&row)) != Stage::Intended
        || row.hold != Some(lease.hold)
        || row.for_whom.person_id() != Some(meter.quote.person)
    {
        return Err(conflict());
    }
    meter.live(gate, &view, times.authority)?;
    limits::still_authorized(gate, &row.under, times.authority)?;
    if let Some(cap) = record.cap {
        let used = core_line::read_line_count(&view, &lease.line)?;
        if (budget::Bound { used, cap }).left() < 0 {
            return Err(no_room());
        }
    }
    let end = ReceiptEnd::IntentWritten;
    meter.started = Some(times.authority);
    meter
        .receipts
        .push(ReceiptId(commit::basis_of_next(gate, &meter.call, end)));
    let mut start = plan(header(&row), end, meter.write(Expected::Version(version))?);
    // The named sender, not the ordinary port worker, owns the attempt now.
    start.clear.extend(effect::rows::marker_of(&view, &row.key));
    commit::commit_at(gate, start, times)?;
    Ok(())
}

fn proof(effect: Id, why: &str) -> Id {
    Id::of(
        Purpose::new("gate.named_end"),
        &[&effect.to_stored(), why.as_bytes()],
    )
}

fn replay(
    meter: &Meter,
    record: &Record,
    end: &SendEnd,
    reported: &Reported,
) -> Result<bool, Refusal> {
    let same = match (&meter.closed, end) {
        (Some((End::Measured { .. }, _)), SendEnd::Answered) => true,
        (Some((End::NotSent { evidence }, _)), SendEnd::BeforeBytes { why }) => {
            *evidence == proof(meter.quote.effect, why)
        }
        (Some(_), _) => false,
        (None, SendEnd::Unknown) if record.uncertain => true,
        (None, _) => return Ok(false),
    };
    if !same || record.reported != *reported {
        return Err(conflict());
    }
    Ok(true)
}

fn can_return(row: &IntentRow) -> bool {
    matches!(
        row.outcome,
        Some(IntentOutcome::Failed {
            before_send: true,
            ..
        })
    ) || (row.state == IntentState::IntentWritten && row.outcome.is_none() && row.tries == 0)
}

fn close(
    gate: &Gate,
    view: &dyn View,
    meter: &mut Meter,
    end: &SendEnd,
    uncertain: bool,
    now: Moment,
) -> Result<Batch, Refusal> {
    let lease = &meter.admission.lease;
    let here = effect::this_machine(gate);
    let (terminal, batch) = match end {
        SendEnd::BeforeBytes { why } if !uncertain => {
            let batch = core_line::give_back_take(
                view,
                &here,
                &lease.hold,
                lease.take,
                NotHappened::SurelyNotSent,
            )?;
            (
                End::NotSent {
                    evidence: proof(lease.effect, why),
                },
                batch,
            )
        }
        SendEnd::Answered => {
            let start = meter.started.ok_or_else(invalid_end)?;
            // No conversion from a report to a Line cost. None pays the full issued amount.
            let settle = if uncertain {
                core_line::settle_late
            } else {
                core_line::settle
            };
            let batch = settle(view, &here, &lease.hold, None)?;
            if meter.quote.request.hold.unit.class == UnitClass::Cash {
                meter.cash = Some(meter.quote.request.hold.amount);
            }
            (
                End::Measured {
                    evidence: proof(lease.effect, "answered"),
                    start,
                    empty: now,
                },
                batch,
            )
        }
        _ => return Err(invalid_end()),
    };
    meter.closed = Some((terminal, binding::held_in(&batch)?));
    let batch = batch.and(limits::closed(view, meter)?);
    Ok(core_run::settled_in(view, lease.hold, batch))
}

pub(crate) fn finish(
    gate: &mut Gate,
    lease: &Lease,
    end: &SendEnd,
    reported: &Reported,
    times: Times,
) -> Result<(), Refusal> {
    finish_with(gate, lease, end, reported, Batch::new(), times)
}

pub(crate) fn finish_with(
    gate: &mut Gate,
    lease: &Lease,
    end: &SendEnd,
    reported: &Reported,
    extra: Batch,
    times: Times,
) -> Result<(), Refusal> {
    gate.serves()?;
    let view = gate.store.snapshot();
    let (mut meter, version, mut record) = attempt(&view, lease)?;
    if replay(&meter, &record, end, reported)? {
        return Ok(());
    }
    meter.current(&view)?;
    let row = meter.intent(&view)?.ok_or_else(conflict)?;
    if times.authority < meter.started.unwrap_or(meter.reserved) || row.hold != Some(lease.hold) {
        return Err(invalid_end());
    }
    if matches!(end, SendEnd::BeforeBytes { .. }) && !can_return(&row) {
        return Err(invalid_end());
    }
    let (outcome, batch) = if end == &SendEnd::Unknown {
        meter.started.ok_or_else(invalid_end)?;
        core_line::on_unknown_outcome(&view, &lease.hold)?;
        record.uncertain = true;
        (ReceiptEnd::Held, Batch::new())
    } else {
        let batch = close(
            gate,
            &view,
            &mut meter,
            end,
            record.uncertain,
            times.authority,
        )?;
        (ReceiptEnd::OutcomeRecorded, batch)
    };
    record.report(reported)?;
    meter
        .receipts
        .push(ReceiptId(commit::basis_of_next(gate, &meter.call, outcome)));
    let batch = batch
        .and(record.write(&view, lease.effect, meter.place)?)
        .and(meter.write(Expected::Version(version))?)
        .and(extra);
    if matches!(end, SendEnd::BeforeBytes { .. }) && row.state != IntentState::Closed {
        effect::proved_unsent(gate, row, batch, times)?;
    } else {
        commit::commit_at(gate, plan(header(&row), outcome, batch), times)?;
    }
    Ok(())
}
