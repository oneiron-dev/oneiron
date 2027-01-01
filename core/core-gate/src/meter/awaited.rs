//! Awaited sends are authorized twice. Dispatch must still match the reservation
//! and must pass today's issuer policy, counting the send's own hold only once.

use super::*;
use crate::ReadState;
use crate::host::named::{ActiveUse, Facts, IssuerFacts, Line, Verified};
use EgressOutcome::{Denied, Held};
use core_decls::grant::Holder;
use core_line::{Cap, LineRow};
use decision::Assessment;

impl Quote {
    fn issuer_line(&self, payer: Id, cap: Option<u64>) -> Line {
        let unit = &self.request.hold.unit;
        Line {
            provider: self.provider.clone(),
            payer,
            class: unit.class,
            unit: unit.name.clone(),
            cap,
        }
    }

    /// Named and ordinary sends see the same active uses, identity tree and time.
    pub(crate) fn issuer_facts(
        &self,
        read: &ReadState,
        verified: &Verified,
        place: Place,
        payer: Id,
        cap: Option<u64>,
    ) -> Result<(IssuerFacts, Option<u64>), Refusal> {
        let at = read.times.authority;
        let active_uses = active_uses(&read.snapshot, self.effect)?;
        let (room, _) = period::policy_room_and_shortfall(
            &verified.bytes,
            self,
            place,
            payer,
            at,
            cap,
            &active_uses,
            None,
            None,
        );
        let facts = IssuerFacts {
            line: self.issuer_line(payer, cap),
            place,
            account: Some(self.account.clone()),
            person: Some(self.person),
            tree: Some(self.person),
            project: None,
            purpose: None,
            ancestors: self.parents.clone(),
            at,
            active_uses,
            amount: self.request.hold.amount,
        };
        Ok((facts, room))
    }
}

fn active_uses(view: &dyn View, exclude: Id) -> Result<Vec<ActiveUse>, Refusal> {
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
        let current;
        let hold = if let Some(hold) = meter.terminal() {
            hold
        } else {
            let Ok(held) = meter.current(view) else {
                continue;
            };
            current = held;
            &current
        };
        let occupied = hold.stage == HoldStage::Held;
        uses.push(ActiveUse {
            key: q.effect,
            line: q.issuer_line(hold.payer, None),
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
    Ok(uses)
}

fn cap_value(cap: Cap) -> Option<u64> {
    match cap {
        Cap::AtMost(n) => Some(n),
        Cap::Uncapped => None,
    }
}

fn line_room(view: &dyn View, id: &LineId, cap: Option<u64>, reserved: u64) -> Option<u64> {
    let limit = cap?;
    let count = core_line::read_line_count(view, id).ok()?;
    let other = count
        .held
        .saturating_sub(reserved)
        .saturating_add(count.spent);
    Some(limit.saturating_sub(other))
}

struct AwaitedRequest<'a> {
    actor: Holder,
    for_whom: Holder,
    port: &'a Name,
    digest: Id,
}

impl AwaitedRequest<'_> {
    fn authorize(
        &self,
        review: &mut Assessment<'_>,
        quote: &Quote,
        line: &LineRow,
        cap: Option<u64>,
        on_refusal: EgressOutcome,
    ) -> Result<(), (Refusal, Option<EgressDecision>)> {
        let Some(issuer) = &review.gate.ports.named_issuer else {
            if line.unit.class == UnitClass::Cash && quote.restrictions.is_empty() && cap.is_none()
            {
                review.room = Some(0);
                return Err(review.refused(on_refusal, unavailable()));
            }
            return Ok(());
        };
        let effect = review.key.sent_under();
        let verified = effect::verified_limits(
            review.read,
            self.actor,
            self.for_whom,
            effect,
            issuer.reads(),
        )
        .map_err(|r| review.refused(on_refusal, r))?;
        let (context, policy_room) = quote
            .issuer_facts(review.read, &verified, review.place, line.payer, cap)
            .map_err(|r| review.refused(on_refusal, r))?;
        review.room = match (policy_room, review.room) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let facts = Facts {
            sent_under: effect,
            key: self.port.clone(),
            name: quote.provider.clone(),
            digest: self.digest,
            transport: core_pack_api::outside::named::Transport::Json,
            quote: Default::default(),
            reported: Default::default(),
        };
        let issued = issuer
            .issue(&verified, &facts, &context)
            .map_err(|r| review.refused(on_refusal, r))?;
        if issued.scope != review.place
            || issued.unit != line.unit
            || issued.amount != context.amount
            || (line.unit.class == UnitClass::Cash && issued.amount == 0)
        {
            return Err(review.refused(Denied, conflict()));
        }
        Ok(())
    }
}

/// A reservation may be held for policy review. A mismatched quote or lapsed
/// authority is denied outright.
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
    let person = judged
        .for_whom
        .person_id()
        .ok_or_else(|| (unavailable(), None))?;
    let review = Assessment::new(
        gate,
        read,
        intent,
        &header.verb,
        header.place,
        Some(person),
        None,
    );
    let mut quote = port
        .meter_quote(
            read,
            f.call,
            person,
            judged.input.place,
            req.operation.as_ref(),
            &req.request,
            times.authority,
        )
        .map_err(|r| review.refused(Held, r))?;
    quote.person = person;
    let mut review = review.quoted(&quote);
    if quote.mode != Mode::Measured
        || quote.request.hold.held_for != HeldFor::Act(f.call.0)
        || quote.effect != effect_id
        || find(view, quote.effect).map_err(|r| (r, None))?.is_some()
    {
        return Err(review.refused(Denied, conflict()));
    }
    let line =
        limits::authorize(gate, view, &quote, judged).map_err(|r| review.refused(Held, r))?;
    limits::still_authorized(gate, &header.under, times.authority)
        .map_err(|r| review.refused(Denied, r))?;
    let line_cap =
        cap_value(budget::limit_in(gate, view, &line).map_err(|r| review.refused(Held, r))?);
    review.room = line_room(view, &line.line, line_cap, 0);
    AwaitedRequest {
        actor: header.actor,
        for_whom: header.for_whom,
        port: &req.port,
        digest: effect::rows::request_digest(&req.port, &req.request),
    }
    .authorize(&mut review, &quote, &line, line_cap, Held)?;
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
    let Proposal::Reserved(batch, admission) = reservation
        .propose(gate, read, view, judged)
        .map_err(|r| review.refused(Held, r))?
    else {
        return Err(review.refused(Held, no_room()));
    };
    review.hold = Some(admission.lease.hold);
    let decision = review.admitted(after_hold);
    let record = decision::record_batch(gate, read, decision).map_err(|r| (r, None))?;
    Ok(Some((batch.and(record), admission.lease.hold)))
}

#[allow(clippy::result_large_err)]
pub(super) fn verify_dispatch(
    gate: &Gate,
    row: &IntentRow,
    meter: &Meter,
    times: Times,
) -> Result<(), (Refusal, Option<EgressDecision>)> {
    let read = gate.read_state(times);
    let view = &read.snapshot;
    let mut review = Assessment::for_row(gate, &read, row).reserved(meter);
    review.person = Some(meter.quote.person);
    let deny = |r| review.refused(Denied, r);
    meter.current(view).map_err(deny)?;
    let line = meter.quote.line(gate, view).map_err(deny)?;
    if line.payer != meter.payer {
        return Err(deny(unavailable()));
    }
    let limit = gate
        .tables
        .keys
        .get(&core_line::KEY_CAP)
        .map(|_| budget::limit_in(gate, view, &line))
        .transpose()
        .map_err(deny)?;
    let line_cap = limit.and_then(cap_value);
    review.room = line_room(view, &line.line, line_cap, meter.quote.request.hold.amount);

    let deny = |r| review.refused(Denied, r);
    let port = gate
        .ports
        .outside
        .get(&row.port)
        .filter(|port| port.meters_operation(row.operation.as_ref()))
        .ok_or_else(|| deny(unavailable()))?;
    let mut fresh = port
        .meter_quote(
            &read,
            row.key.call,
            meter.quote.person,
            row.place,
            row.operation.as_ref(),
            &row.request,
            times.authority,
        )
        .map_err(deny)?;
    fresh.person = meter.quote.person;
    if fresh != meter.quote {
        review.amount = Some(fresh.request.hold.amount);
        return Err(review.refused(Denied, unavailable()));
    }
    AwaitedRequest {
        actor: row.actor,
        for_whom: row.for_whom,
        port: &row.port,
        digest: row.request_digest,
    }
    .authorize(&mut review, &fresh, &line, line_cap, Denied)?;

    // Issuer facts only count metered uses. Ordinary holds also occupy the line.
    let deny = |r| review.refused(Denied, r);
    if let Some(cap) = limit
        && budget::Room::on_line(view, &line, cap, 0)
            .map_err(|r| deny(limits::hold_error(r)))?
            .short()
    {
        return Err(deny(no_room()));
    }
    meter.live(gate, view, times.authority).map_err(deny)
}
